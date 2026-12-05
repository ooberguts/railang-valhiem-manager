# railang valhiem manager

A Windows console installer for the Fimbulsaga Valheim client mod set. It checks the game folder, downloads and installs pinned packages, and updates itself from GitHub Releases. Run the prebuilt executable directly from a writable folder.

## Installation

1. Download `railang-valhiem-manager.exe` from this repository's Releases and put it in a writable folder.
2. Close Valheim. Open the executable, confirm the game folder containing `valheim.exe`, and choose **Install available mods**.
3. If you have the original `Fimbulsaga-ClientMods.zip`, the app can use it from Downloads, its own `packages` folder, or a location you select. When the ZIP is absent, the app downloads the original base packages individually.
4. Place the server's Fimbul Armory package in `packages` beside the executable as `FimbulArmory-1.0.0.zip`, then install again. Its download source is unresolved, so it currently requires a local archive.

The default profile downloads **Captain SkillTree 3.0.255** with WackyEpicMMOSystem **1.9.66**, and **Epic Loot 0.16.1** with JsonDotNET **13.0.4**. A fresh install also downloads BepInExPack Valheim **5.4.2360**, Jotunn **2.30.3**, Better Archery **2.0.5**, XPortal **1.2.26**, and ValheimRAFT **5.1.3**, which bundles DynamicLocations **1.2.0**. The installer checks each downloadable archive against the profile's SHA-256. The server may reject connections until all required packages, including Armory, are installed.

The `packages` folder stores cached ZIPs and backups of files replaced during installation. Keep it writable. For app updates, choose **Update app from GitHub**. The updater checks the release executable against the SHA-256 published by GitHub before replacing the running app.

## Configuration and command line

The embedded `profile.json` is the default. To customize it, copy that file beside the executable as `profile.local.json` and edit the complete JSON profile. A downloadable mod needs an HTTPS URL and a SHA-256 hash; omit its URL for a manually supplied archive. Local profiles and package files should not be committed.

Run without arguments for the menu, or use:

```powershell
.\railang-valhiem-manager.exe check
.\railang-valhiem-manager.exe install
.\railang-valhiem-manager.exe install --offline
.\railang-valhiem-manager.exe update
.\railang-valhiem-manager.exe --help
.\railang-valhiem-manager.exe --version
```

`--game PATH`, `--base PATH`, `--packages PATH`, and `--profile PATH` override the corresponding paths for `check` and `install`. Offline mode uses local archives only. The menu can also select a game folder or base ZIP for the current session.

## Build and release

On Windows, install a current stable Rust MSVC toolchain and run `cargo test --locked` and `cargo build --release --locked`. Set `RAILANG_GITHUB_REPOSITORY=OWNER/REPO` at build time to enable the GitHub release updater; the GitHub Actions build sets this automatically.

For a release, update the version in `Cargo.toml` and in the `railang-valhiem-manager` entry in `Cargo.lock`. Commit the changes and push a matching tag such as `v0.1.2`. The Windows workflow tests and builds the executable, validates the tag against Cargo's version, and publishes it under Releases. For version-only changes, you can edit both files directly and leave the compilation to GitHub.
