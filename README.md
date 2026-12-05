# railang valhiem manager

A Windows desktop app for the Fimbulsaga Valheim client mod set. It checks the game folder, downloads and installs pinned packages, and updates itself from GitHub Releases. Run the prebuilt executable from a writable folder.

## Installation

1. Download `railang-valhiem-manager.exe` from this repository's Releases and put it in a writable folder.
2. Close Valheim. Open the executable and confirm the folder containing `valheim.exe`. Use **Browse** if you need to change it.
3. Compare the **Installed** and **Target** columns. Choose **Install / update all** to apply the server profile, or select a row and choose **Install / update selected** to change one package. The app downloads public packages directly from Thunderstore without a mod-site login. The all-package action can also use the original client ZIP.
4. Use **Import Armory ZIP** to select either the standalone Fimbul Armory 1.0.0 ZIP or a server-provided client ZIP that contains `BepInEx/plugins/FimbulArmory`. Then install the Armory row. The r2modman profile holds only public mod references and cannot supply the custom Armory files.

The default profile downloads **Captain SkillTree 3.0.255**, WackyEpicMMOSystem **1.9.78**, **Epic Loot 0.16.1** with JsonDotNET **13.0.4**, **Warfare 1.9.6**, and **Wizardry 1.2.3**. A fresh install also downloads BepInExPack Valheim **5.4.2360**, Jotunn **2.30.3**, Better Archery **2.0.5**, XPortal **1.2.26**, and ValheimRAFT **5.1.3**, which bundles DynamicLocations **1.2.0**. The installer checks each downloadable archive against the profile's SHA-256. The server may reject connections until all required packages, including Armory, are installed.

The **Packages folder** button opens the cache and backups. Keep the folder writable. For app updates, choose **Update app**. The updater checks the release executable against the SHA-256 published by GitHub before it replaces and reopens the app.

## Configuration and command line

The embedded `profile.json` is the default. To customize it, copy that file beside the executable as `profile.local.json` and edit the complete JSON profile. A downloadable mod needs an HTTPS URL and a SHA-256 hash; omit its URL for a manually supplied archive. Local profiles and package files should not be committed.

Run the executable without arguments for the desktop window. Commands are also available for scripts and automation.

```powershell
.\railang-valhiem-manager.exe check
.\railang-valhiem-manager.exe install
.\railang-valhiem-manager.exe install --offline
.\railang-valhiem-manager.exe install --mod Warfare
.\railang-valhiem-manager.exe update
.\railang-valhiem-manager.exe --help
.\railang-valhiem-manager.exe --version
```

`--game PATH`, `--base PATH`, `--packages PATH`, and `--profile PATH` override the corresponding paths for `check` and `install`. Offline mode uses local archives only. The Installed column uses verified package files or the last BepInEx startup log. It shows an unknown state when there is insufficient version evidence.

## Build and release

On Windows, install a current stable Rust MSVC toolchain and run `cargo test --locked` and `cargo build --release --locked`. Set `RAILANG_GITHUB_REPOSITORY=OWNER/REPO` at build time to enable the GitHub release updater; the GitHub Actions build sets this automatically.

For a release, update the version in `Cargo.toml` and in the `railang-valhiem-manager` entry in `Cargo.lock`. Commit the changes and push a matching tag such as `v0.1.3`. The Windows workflow tests and builds the executable, validates the tag against Cargo's version, and publishes it under Releases. For version-only changes, you can edit both files directly and leave the compilation to GitHub.
