use crate::Sidebar;
use crate::orcal_import::{import_workspace, validate_folders};
use anyhow::{Context as _, bail};
use editor::Editor;
use gpui::{Entity, Focusable, PathPromptOptions, Role, ScrollHandle};
use itertools::Itertools as _;
use std::collections::HashMap;
use terminal_view::{TerminalView, terminal_panel::TerminalPanel};
use ui::{ListItem, Tooltip, prelude::*};
use util::ResultExt as _;
use workspace::{Item, MultiWorkspace, OpenMode, Workspace};
use zed_actions::editor::{MoveDown, MoveUp};

gpui::actions!(
    orcal,
    [
        /// Opens the Orcal project sidebar and focuses its filter.
        OpenProjects,
        /// Adds a local folder as a project in the current window.
        AddProjectFolder,
        /// Imports the local folders listed in a VS Code workspace.
        ImportVsCodeWorkspace,
        /// Returns to the most recently used local project.
        PreviousProject,
        /// Opens a terminal tab in the current project's root directory.
        NewProjectTerminal,
    ]
);

pub fn init(cx: &mut App) {
    cx.on_action(|_: &OpenProjects, cx| with_sidebar(cx, Sidebar::open_orcal_projects))
        .on_action(|_: &AddProjectFolder, cx| {
            with_sidebar(cx, |sidebar, window, cx| {
                sidebar.pick_orcal_projects(false, window, cx);
            });
        })
        .on_action(|_: &ImportVsCodeWorkspace, cx| {
            with_sidebar(cx, |sidebar, window, cx| {
                sidebar.pick_orcal_projects(true, window, cx);
            });
        })
        .on_action(|_: &PreviousProject, cx| {
            with_sidebar(cx, |sidebar, window, cx| {
                let Some(multi_workspace) = sidebar.multi_workspace.upgrade() else {
                    return;
                };
                if let Some(previous) = multi_workspace.read(cx).previous_local_workspace(cx) {
                    sidebar.select_orcal_project(previous, window, cx);
                }
            });
        })
        .on_action(|_: &NewProjectTerminal, cx| {
            with_sidebar(cx, Sidebar::new_orcal_terminal);
        });
}

fn with_sidebar(
    cx: &mut App,
    action: impl FnOnce(&mut Sidebar, &mut Window, &mut Context<Sidebar>) + 'static,
) {
    if let Some(window) = cx.active_window() {
        cx.defer(move |cx| {
            window
                .update(cx, |root, window, cx| {
                    let Ok(multi_workspace) = root.downcast::<MultiWorkspace>() else {
                        return;
                    };
                    let sidebar = multi_workspace
                        .read(cx)
                        .sidebar()
                        .and_then(|sidebar| sidebar.to_any().downcast::<Sidebar>().ok());
                    if let Some(sidebar) = sidebar {
                        sidebar.update(cx, |sidebar, cx| action(sidebar, window, cx));
                    }
                })
                .log_err();
        });
    }
}

pub(super) struct Projects {
    pub(super) visible: bool,
    pub(super) filter: Entity<Editor>,
    selection: Option<usize>,
    opening: bool,
    scroll_handle: ScrollHandle,
}

struct ProjectRow {
    workspace: Entity<Workspace>,
    name: String,
    path: String,
    branch: Option<String>,
}

fn project_row(workspace: &Entity<Workspace>, cx: &App) -> Option<ProjectRow> {
    let view = workspace.read(cx);
    let project = view.project().read(cx);
    if !project.is_local() {
        return None;
    }
    let roots = view.root_paths(cx);
    let root = roots.first()?;
    let name = root
        .file_name()
        .unwrap_or(root.as_os_str())
        .to_string_lossy()
        .into_owned();
    let branch = project
        .active_repository(cx)
        .or_else(|| {
            let mut repositories = project.git_store().read(cx).repositories().values();
            let repository = repositories.next()?;
            repositories.next().is_none().then(|| repository.clone())
        })
        .and_then(|repository| {
            repository
                .read(cx)
                .branch
                .as_ref()
                .map(|branch| branch.name().to_string())
        });

    Some(ProjectRow {
        workspace: workspace.clone(),
        name,
        path: roots.iter().map(|path| path.to_string_lossy()).join("\n"),
        branch,
    })
}

impl Sidebar {
    pub fn enable_orcal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let filter = cx.new(|cx| {
            let mut editor = Editor::single_line(window, cx);
            editor.set_placeholder_text("Filter projects…", window, cx);
            editor
        });
        cx.subscribe(&filter, |this, _, event, cx| {
            if matches!(event, editor::EditorEvent::BufferEdited) {
                if let Some(projects) = &mut this.orcal {
                    projects.selection = None;
                    projects.scroll_handle.scroll_to_top_of_item(0);
                }
                cx.notify();
            }
        })
        .detach();
        self.orcal = Some(Projects {
            visible: true,
            filter,
            selection: None,
            opening: false,
            scroll_handle: ScrollHandle::new(),
        });
    }

    pub(super) fn showing_projects(&self, cx: &App) -> bool {
        self.orcal
            .as_ref()
            .is_some_and(|projects| projects.visible || !MultiWorkspace::agent_sidebar_enabled(cx))
    }

    pub(super) fn open_orcal_projects(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(projects) = &mut self.orcal else {
            return;
        };
        projects.visible = true;
        projects.selection = None;
        let filter = projects.filter.clone();
        let multi_workspace = self.multi_workspace.clone();
        window.defer(cx, move |window, cx| {
            multi_workspace
                .update(cx, |multi_workspace, cx| {
                    if !multi_workspace.sidebar_open() {
                        multi_workspace.open_sidebar(cx);
                    }
                })
                .log_err();
            filter.focus_handle(cx).focus(window, cx);
        });
        self.serialize(cx);
        cx.notify();
    }

    fn project_rows(&self, filter: bool, cx: &App) -> Vec<ProjectRow> {
        let Some(multi_workspace) = self.multi_workspace.upgrade() else {
            return Vec::new();
        };
        let query = self
            .orcal
            .as_ref()
            .filter(|_| filter)
            .map(|projects| projects.filter.read(cx).text(cx).trim().to_lowercase())
            .unwrap_or_default();
        multi_workspace
            .read(cx)
            .workspaces()
            .filter_map(|workspace| project_row(workspace, cx))
            .filter(|row| {
                query.is_empty()
                    || row.name.to_lowercase().contains(&query)
                    || row.path.to_lowercase().contains(&query)
            })
            .collect()
    }

    fn select_orcal_project(
        &mut self,
        workspace: Entity<Workspace>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(projects) = &mut self.orcal {
            projects.selection = None;
        }
        if let Some(multi_workspace) = self.multi_workspace.upgrade() {
            multi_workspace.update(cx, |multi_workspace, cx| {
                multi_workspace.activate(workspace, None, window, cx);
            });
        }
        cx.notify();
    }

    pub(super) fn cycle_orcal_project(
        &mut self,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rows = self.project_rows(false, cx);
        let Some(active) = self.active_workspace(cx) else {
            return;
        };
        let index = rows.iter().position(|row| row.workspace == active);
        let row = match (index, forward) {
            (Some(index), true) => rows.get(index + 1).or_else(|| rows.first()),
            (Some(index), false) => index
                .checked_sub(1)
                .and_then(|index| rows.get(index))
                .or_else(|| rows.last()),
            (None, true) => rows.first(),
            (None, false) => rows.last(),
        };
        if let Some(row) = row {
            self.select_orcal_project(row.workspace.clone(), window, cx);
        }
    }

    fn move_orcal_selection(&mut self, forward: bool, cx: &mut Context<Self>) {
        let count = self.project_rows(true, cx).len();
        if let Some(projects) = &mut self.orcal {
            projects.selection = match (projects.selection, count, forward) {
                (_, 0, _) => None,
                (None, _, true) => Some(0),
                (None, _, false) => Some(count - 1),
                (Some(index), _, true) => Some((index + 1) % count),
                (Some(index), _, false) => Some(
                    index
                        .checked_sub(1)
                        .filter(|index| *index < count)
                        .unwrap_or(count - 1),
                ),
            };
            if let Some(index) = projects.selection {
                projects.scroll_handle.scroll_to_item(index);
            }
        }
        cx.notify();
    }

    fn confirm_orcal_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selected = self
            .orcal
            .as_ref()
            .and_then(|projects| projects.selection)
            .unwrap_or(0);
        if let Some(row) = self.project_rows(true, cx).into_iter().nth(selected) {
            self.select_orcal_project(row.workspace, window, cx);
        }
    }

    pub(super) fn render_orcal_projects(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let Some(projects) = &self.orcal else {
            return div().into_any_element();
        };
        let rows = self.project_rows(true, cx);
        let active = self.active_workspace(cx);
        let active_project = active
            .as_ref()
            .and_then(|workspace| project_row(workspace, cx));
        let selected = projects.selection;
        let filter = projects.filter.clone();
        let opening = projects.opening;
        let scroll_handle = projects.scroll_handle.clone();
        let empty_projects = rows.is_empty();
        let terminals = active_project
            .as_ref()
            .map(|project| {
                project
                    .workspace
                    .read(cx)
                    .items_of_type::<TerminalView>(cx)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();

        v_flex()
            .flex_1()
            .min_h_0()
            .child(
                v_flex()
                    .px_2()
                    .gap_2()
                    .pb_2()
                    .child(
                        h_flex()
                            .justify_between()
                            .child(Label::new("Projects").weight(gpui::FontWeight::SEMIBOLD))
                            .child(
                                IconButton::new("orcal-add-project", IconName::FolderAdd)
                                    .disabled(opening)
                                    .tooltip(Tooltip::text("Add Project Folder"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.pick_orcal_projects(false, window, cx)
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .bg(cx.theme().colors().editor_background)
                            .capture_action(cx.listener(
                                |this, _: &editor::actions::Newline, window, cx| {
                                    this.confirm_orcal_selection(window, cx);
                                },
                            ))
                            .capture_action(cx.listener(|this, _: &MoveDown, _, cx| {
                                this.move_orcal_selection(true, cx)
                            }))
                            .capture_action(cx.listener(|this, _: &MoveUp, _, cx| {
                                this.move_orcal_selection(false, cx)
                            }))
                            .capture_action(cx.listener(|this, _: &menu::SelectNext, _, cx| {
                                this.move_orcal_selection(true, cx)
                            }))
                            .capture_action(cx.listener(|this, _: &menu::SelectPrevious, _, cx| {
                                this.move_orcal_selection(false, cx)
                            }))
                            .capture_action(cx.listener(|this, _: &menu::Confirm, window, cx| {
                                this.confirm_orcal_selection(window, cx)
                            }))
                            .child(filter),
                    ),
            )
            .child(
                v_flex()
                    .id("orcal-project-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&scroll_handle)
                    .px_2()
                    .when(empty_projects, |this| {
                        let message = if self.project_rows(false, cx).is_empty() {
                            "Add a folder to get started."
                        } else {
                            "No matching projects."
                        };
                        this.child(
                            Label::new(message)
                                .color(Color::Muted)
                                .size(LabelSize::Small),
                        )
                    })
                    .children(rows.into_iter().enumerate().map(|(index, row)| {
                        let is_active = active.as_ref() == Some(&row.workspace);
                        ListItem::new(("orcal-project", row.workspace.entity_id()))
                            .rounded()
                            .focused(selected == Some(index))
                            .toggle_state(is_active)
                            .aria_role(Role::Button)
                            .aria_label(row.name.clone())
                            .start_slot(
                                Icon::new(if is_active {
                                    IconName::FolderOpen
                                } else {
                                    IconName::Folder
                                })
                                .size(IconSize::Small),
                            )
                            .child(
                                v_flex()
                                    .min_w_0()
                                    .child(Label::new(row.name).truncate())
                                    .when_some(row.branch, |this, branch| {
                                        this.child(
                                            h_flex()
                                                .gap_1()
                                                .min_w_0()
                                                .child(
                                                    Icon::new(IconName::GitBranch)
                                                        .size(IconSize::XSmall)
                                                        .color(Color::Muted),
                                                )
                                                .child(
                                                    Label::new(branch)
                                                        .size(LabelSize::Small)
                                                        .color(Color::Muted)
                                                        .truncate(),
                                                ),
                                        )
                                    }),
                            )
                            .tooltip(Tooltip::text(row.path))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.select_orcal_project(row.workspace.clone(), window, cx);
                            }))
                    })),
            )
            .when_some(active_project, |this, project| {
                let current_item = project
                    .workspace
                    .read(cx)
                    .active_item(cx)
                    .map(|item| item.item_id());
                this.child(
                    v_flex()
                        .px_2()
                        .pt_1()
                        .min_h_0()
                        .max_h(gpui::relative(0.4))
                        .border_t_1()
                        .border_color(cx.theme().colors().border)
                        .child(
                            h_flex()
                                .justify_between()
                                .child(Label::new("Terminals").color(Color::Muted))
                                .child(
                                    IconButton::new("orcal-add-terminal", IconName::Plus)
                                        .tooltip(Tooltip::text("New Project Terminal"))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.new_orcal_terminal(window, cx)
                                        })),
                                ),
                        )
                        .child(
                            v_flex()
                                .id("orcal-terminal-list")
                                .min_h_0()
                                .overflow_y_scroll()
                                .children(terminals.into_iter().map(|terminal| {
                                    let title = terminal.read(cx).tab_content_text(0, cx);
                                    let workspace = project.workspace.downgrade();
                                    ListItem::new(("orcal-terminal", terminal.entity_id()))
                                        .rounded()
                                        .toggle_state(current_item == Some(terminal.entity_id()))
                                        .aria_role(Role::Button)
                                        .aria_label(title.clone())
                                        .start_slot(
                                            Icon::new(IconName::Terminal).size(IconSize::Small),
                                        )
                                        .child(Label::new(title).truncate())
                                        .on_click(move |_, window, cx| {
                                            workspace
                                                .update(cx, |workspace, cx| {
                                                    workspace.activate_item(
                                                        &terminal, true, true, window, cx,
                                                    );
                                                })
                                                .log_err();
                                        })
                                })),
                        ),
                )
            })
            .child(
                h_flex()
                    .p_1()
                    .gap_1()
                    .border_t_1()
                    .border_color(cx.theme().colors().border)
                    .child(self.render_sidebar_toggle_button(cx))
                    .child(
                        Button::new("orcal-import-workspace", "Import Workspace…")
                            .disabled(opening)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.pick_orcal_projects(true, window, cx)
                            })),
                    )
                    .when(MultiWorkspace::agent_sidebar_enabled(cx), |this| {
                        this.child(
                            IconButton::new("orcal-agent-threads", IconName::Chat)
                                .tooltip(Tooltip::text("Show Agent Threads"))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    if let Some(projects) = &mut this.orcal {
                                        projects.visible = false;
                                    }
                                    this.show_thread_list(window, cx);
                                    this.update_entries(cx);
                                    this.serialize(cx);
                                })),
                        )
                    }),
            )
            .into_any_element()
    }

    fn new_orcal_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(workspace) = self.active_workspace(cx) else {
            return;
        };
        let Some(project) = project_row(&workspace, cx) else {
            workspace.update(cx, |workspace, cx| {
                workspace.show_error(
                    "Open a local project folder before creating a terminal.",
                    cx,
                );
            });
            return;
        };
        let working_directory = project
            .workspace
            .read(cx)
            .root_paths(cx)
            .first()
            .map(|path| path.to_path_buf());
        let terminal = workspace.update(cx, |workspace, cx| {
            TerminalPanel::add_center_terminal(workspace, window, cx, move |project, cx| {
                project.create_terminal_shell(working_directory, cx)
            })
        });
        cx.spawn(async move |_, cx| {
            if let Err(error) = terminal.await {
                workspace.update(cx, |workspace, cx| workspace.show_error(error, cx));
            }
        })
        .detach();
    }

    fn pick_orcal_projects(&mut self, import: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(projects) = &mut self.orcal else {
            return;
        };
        if projects.opening {
            return;
        }
        projects.opening = true;
        cx.notify();

        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: import,
            directories: !import,
            multiple: !import,
            prompt: Some(
                if import {
                    "Import VS Code Workspace"
                } else {
                    "Add Project Folders"
                }
                .into(),
            ),
        });
        let multi_workspace = self.multi_workspace.clone();
        let existing_roots = multi_workspace
            .read_with(cx, |multi_workspace, cx| {
                multi_workspace
                    .workspaces()
                    .filter_map(|workspace| {
                        let workspace = workspace.read(cx);
                        let roots = workspace.root_paths(cx);
                        match roots.as_slice() {
                            [root] if workspace.project().read(cx).is_local() => {
                                Some(root.to_path_buf())
                            }
                            _ => None,
                        }
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        cx.spawn_in(window, async move |this, cx| {
            let result = async {
                let Some(paths) = picker.await?? else {
                    return Ok::<_, anyhow::Error>((false, Vec::new()));
                };
                let mut folders = cx
                    .background_spawn(async move {
                        let mut folders = if import {
                            let Some(file) = paths.first() else {
                                bail!("Choose a .code-workspace file.");
                            };
                            let source = std::fs::read_to_string(file)
                                .with_context(|| format!("Could not read {}", file.display()))?;
                            import_workspace(file, &source)?
                        } else {
                            validate_folders(paths)
                        };
                        let existing_roots: HashMap<_, _> = existing_roots
                            .into_iter()
                            .filter_map(|root| {
                                std::fs::canonicalize(&root)
                                    .ok()
                                    .map(|canonical| (canonical, root))
                            })
                            .collect();
                        for path in &mut folders.paths {
                            if let Some(root) = existing_roots.get(path) {
                                *path = root.clone();
                            }
                        }
                        Ok::<_, anyhow::Error>(folders)
                    })
                    .await?;

                let mut opened = false;
                for path in folders.paths {
                    let task = multi_workspace.update_in(cx, |multi_workspace, window, cx| {
                        multi_workspace.open_project(
                            vec![path.clone()],
                            OpenMode::Activate,
                            window,
                            cx,
                        )
                    })?;
                    match task.await {
                        Ok(workspace)
                            if workspace.read_with(cx, |workspace, cx| {
                                workspace.root_paths(cx).is_empty()
                            }) =>
                        {
                            break;
                        }
                        Ok(_) => opened = true,
                        Err(error) => folders
                            .issues
                            .push(format!("{} — {error:#}", path.display())),
                    }
                }

                Ok((opened, folders.issues))
            }
            .await;

            this.update_in(cx, |this, window, cx| {
                if let Some(projects) = &mut this.orcal {
                    projects.opening = false;
                }
                let message = match result {
                    Ok((opened, issues)) => {
                        if opened {
                            this.open_orcal_projects(window, cx);
                        }
                        (!issues.is_empty()).then(|| {
                            format!(
                                "Some project folders could not be opened:\n{}",
                                issues.join("\n")
                            )
                        })
                    }
                    Err(error) => Some(format!("{error:#}")),
                };
                if let Some(message) = message
                    && let Some(workspace) = this.active_workspace(cx)
                {
                    workspace.update(cx, |workspace, cx| workspace.show_error(message, cx));
                }
                cx.notify();
            })
            .log_err();
        })
        .detach();
    }
}
