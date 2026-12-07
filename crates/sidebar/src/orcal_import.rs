use anyhow::{Context as _, Result, bail};
use serde::Deserialize;
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

#[derive(Deserialize)]
struct CodeWorkspace {
    folders: Vec<CodeWorkspaceFolder>,
}

#[derive(Deserialize)]
struct CodeWorkspaceFolder {
    path: Option<PathBuf>,
    uri: Option<String>,
}

pub(crate) struct Folders {
    pub paths: Vec<PathBuf>,
    pub issues: Vec<String>,
}

pub(crate) fn import_workspace(file: &Path, source: &str) -> Result<Folders> {
    let parent = file
        .parent()
        .context("Could not resolve the workspace directory")?;
    let workspace: CodeWorkspace =
        serde_json_lenient::from_str(source.trim_start_matches('\u{feff}'))
            .context("Invalid .code-workspace file")?;
    let mut paths = Vec::new();
    let mut issues = Vec::new();
    for (index, folder) in workspace.folders.into_iter().enumerate() {
        match (folder.path, folder.uri) {
            (Some(path), _) if !path.as_os_str().is_empty() => paths.push(parent.join(path)),
            (_, Some(uri)) => issues.push(format!("{uri} — only local folder paths are supported")),
            _ => issues.push(format!("Entry {} has no folder path", index + 1)),
        }
    }

    let mut folders = validate_folders(paths);
    folders.issues.extend(issues);
    if folders.paths.is_empty() && folders.issues.is_empty() {
        bail!("The workspace contains no project folders.");
    }
    Ok(folders)
}

pub(crate) fn validate_folders(paths: Vec<PathBuf>) -> Folders {
    let mut folders = Folders {
        paths: Vec::new(),
        issues: Vec::new(),
    };
    let mut seen = HashSet::new();
    for path in paths {
        let canonical = std::fs::canonicalize(&path).and_then(|path| {
            // Opening the directory detects permission failures that metadata alone misses.
            std::fs::read_dir(&path)?;
            Ok(path)
        });
        match canonical {
            Ok(path) => {
                if seen.insert(path.clone()) {
                    folders.paths.push(path);
                }
            }
            Err(error) => folders.issues.push(format!("{} — {error}", path.display())),
        }
    }
    folders
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(unix)]
    fn imports_local_roots_in_order_and_reports_invalid_entries() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let root = directory.path();
        std::fs::create_dir_all(root.join("first/nested"))?;
        std::fs::create_dir(root.join("second"))?;
        std::os::unix::fs::symlink(root.join("first"), root.join("alias"))?;
        std::fs::write(root.join("file.txt"), "")?;

        let absolute = serde_json::to_string(&root.join("second"))?;
        let source = format!(
            r#"{{
                // Relative paths start next to the workspace file.
                "folders": [
                    {{ "path": "first" }},
                    {{ "path": {absolute} }},
                    {{ "path": "./alias" }},
                    {{ "path": "first/nested" }},
                    {{ "path": "missing" }},
                    {{ "path": "file.txt" }},
                    {{ "uri": "vscode-remote://ssh-remote+server/folder" }},
                    {{ "path": "" }},
                ],
            }}"#
        );

        let folders = import_workspace(&root.join("projects.code-workspace"), &source)?;
        assert_eq!(
            folders.paths,
            ["first", "second", "first/nested"].map(|path| root
                .canonicalize()
                .expect("test directory exists")
                .join(path))
        );
        assert_eq!(folders.issues.len(), 4);
        for value in ["missing", "file.txt", "vscode-remote:", "Entry 8"] {
            assert!(folders.issues.iter().any(|issue| issue.contains(value)));
        }
        Ok(())
    }

    #[test]
    fn rejects_malformed_and_empty_workspace_files() {
        let file = Path::new("/workspace/projects.code-workspace");
        assert!(import_workspace(file, r#"{ "folders": ["#).is_err());
        assert!(import_workspace(file, r#"{ "folders": [] }"#).is_err());
    }
}
