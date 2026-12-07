> [!IMPORTANT]
> Remove this line to confirm you've reviewed this PR before submitting.

# Zed

[![Zed](https://img.shields.io/endpoint?url=https://raw.githubusercontent.com/zed-industries/zed/main/assets/badge/v0.json)](https://zed.dev)
[![CI](https://github.com/zed-industries/zed/actions/workflows/run_tests.yml/badge.svg)](https://github.com/zed-industries/zed/actions/workflows/run_tests.yml)

Welcome to Zed, a high-performance, multiplayer code editor from the creators of [Atom](https://github.com/atom/atom) and [Tree-sitter](https://github.com/tree-sitter/tree-sitter).

## Orcal local build

This fork adds a project sidebar for switching between local projects and their terminal tabs in one Zed window.

On Apple Silicon, install Xcode, Rust via rustup, and `cmake`. Build and open the local app with the Orcal icon. The launcher uses a separate data directory.

```sh
script/bundle-orcal-local
open target/debug/Orcal.app
```

Open the Command Palette with `⌘⇧P` and run **orcal: open projects**. Use the folder button to add local directories, or **Import Workspace…** to read a VS Code `.code-workspace` file. The filter accepts names and paths. Use the arrow keys to highlight a result and Enter to select it. **orcal: previous project** returns to the last local project you used.

The Files panel and file finder follow the selected workspace. Use **+** beside **Terminals** to open a terminal tab at the project root. A running shell remains available when you switch projects. To reopen your project list after quitting, use Zed's **Last Session** restore mode. Zed controls which editor and terminal tabs can be restored.

### Orcal releases

Push a tag such as `orcal-v1.31.0` from the commit you want to release. The **Orcal macOS release** workflow builds an Apple Silicon DMG, verifies it, and attaches it with a SHA-256 checksum to a draft GitHub release. Review and publish the draft from the Releases page. The build uses ad hoc signing and has not been notarized by Apple.

```sh
git tag orcal-v1.31.0
git push fork refs/tags/orcal-v1.31.0
```

To package a release locally, run these commands on an Apple Silicon Mac.

```sh
script/bundle-orcal-local --release
script/package-orcal-dmg target/release/Orcal.app target/dist/Orcal-macOS-arm64.dmg
```

---

### Installation

On macOS, Linux, and Windows you can [download Zed directly](https://zed.dev/download) or install Zed via your local package manager ([macOS](https://zed.dev/docs/installation#macos)/[Linux](https://zed.dev/docs/linux#installing-via-a-package-manager)/[Windows](https://zed.dev/docs/windows#package-managers)).

Other platforms are not yet available:

- Web ([tracking discussion](https://github.com/zed-industries/zed/discussions/26195))

### Developing Zed

- [Building Zed for macOS](./docs/src/development/macos.md)
- [Building Zed for Linux](./docs/src/development/linux.md)
- [Building Zed for Windows](./docs/src/development/windows.md)

### Contributing

See [CONTRIBUTING.md](./CONTRIBUTING.md) for ways you can contribute to Zed.

Also... we're hiring! Check out our [jobs](https://zed.dev/jobs) page for open roles.

### Licensing

Zed source code is licensed primarily under GPL-3.0-or-later, with Apache-2.0 components where marked.

License information for third party dependencies must be correctly provided for CI to pass.

We use [`cargo-about`](https://github.com/EmbarkStudios/cargo-about) to automatically comply with open source licenses. If CI is failing, check the following:

- Is it showing a `no license specified` error for a crate you've created? If so, add `publish = false` under `[package]` in your crate's Cargo.toml.
- Is the error `failed to satisfy license requirements` for a dependency? If so, first determine what license the project has and whether this system is sufficient to comply with this license's requirements. If you're unsure, ask a lawyer. Once you've verified that this system is acceptable add the license's SPDX identifier to the `accepted` array in `script/licenses/zed-licenses.toml`.
- Is `cargo-about` unable to find the license for a dependency? If so, add a clarification field at the end of `script/licenses/zed-licenses.toml`, as specified in the [cargo-about book](https://embarkstudios.github.io/cargo-about/cli/generate/config.html#crate-configuration).

## Sponsorship

Zed is developed by **Zed Industries, Inc.**, a for-profit company.

If you’d like to financially support the project, you can do so via GitHub Sponsors.
Sponsorships go directly to Zed Industries and are used as general company revenue.
There are no perks or entitlements associated with sponsorship.
