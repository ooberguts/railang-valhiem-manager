# railang valhiem manager

A Windows and macOS desktop app for the Fimbulsaga Valheim client mod set. It checks the game folder, downloads and installs pinned packages, and updates itself from GitHub Releases.

## Installation

### macOS

1. From [GitHub Releases](https://github.com/ooberguts/railang-valhiem-manager/releases/latest), download `railang-valhiem-manager-macos-universal.zip`. It supports Apple Silicon and Intel Macs running macOS 12 or later.
2. Unzip it and move **Railang Valhiem Manager.app** to Applications or another writable folder. The Mac build is ad hoc signed. If macOS asks you to approve the app on first launch, see [Apple's instructions for opening the app](https://support.apple.com/en-us/102445).
3. Close Valheim and open the manager. It looks in Steam's default and additional libraries. Use **Browse** to select Valheim's installation folder (the one containing `valheim.app`) if needed.
4. Choose **Install / update all** to apply the Fimbulsaga profile, or select a mod and choose **Install / update selected**. The native Mac BepInEx loader comes from the pinned package. You can also select a client ZIP to supply its mods and mod configs.
5. With Steam running and signed in, choose **Play modded** or **Play vanilla** in the manager. Each button starts the selected Steam installation in that mode. Game launch output is saved to `~/Library/Application Support/Railang Valhiem Manager/valheim-launch.log`.

The Mac manager works with the Steam version of Valheim. **Update app** checks GitHub Releases, verifies the Mac ZIP against the release's published SHA-256, replaces the app bundle, and reopens it. The packages, backups, and local profile are stored in `~/Library/Application Support/Railang Valhiem Manager`.

### Windows

1. Download `railang-valhiem-manager.exe` from this repository's Releases and put it in a writable folder.
2. Close Valheim. Open the executable and confirm the folder containing `valheim.exe`. Use **Browse** if you need to change it.
3. Compare the **Installed** and **Target** columns. Choose **Install / update all** to apply the server profile, or select a row and choose **Install / update selected** to change one package. The app downloads public packages directly from Thunderstore without a mod-site login. The all-package action can also use the original client ZIP.

The default profile downloads **Captain SkillTree 3.0.255**, WackyEpicMMOSystem **1.9.78**, **Epic Loot 0.16.1** with JsonDotNET **13.0.4**, **Warfare 1.9.6**, and **Wizardry 1.2.3**. A fresh install also downloads BepInExPack Valheim **5.4.2360**, Jotunn **2.30.3**, Better Archery **2.0.5**, XPortal **1.2.26**, and ValheimRAFT **5.1.3**, which bundles DynamicLocations **1.2.0**. The installer checks each downloadable archive against the profile's SHA-256. The default profile follows the supplied client ZIP.

The **Packages folder** button opens the cache and backups. Keep the folder writable. For app updates, choose **Update app**. The updater checks the release executable against the SHA-256 published by GitHub before it replaces and reopens the app.

Use **Play modded** or **Play vanilla** to start Valheim through Steam. Each button selects the loader mode for that launch. Steam starts the Valheim installation registered to your Steam account.

## Configuration and command line

The embedded `profile.json` is the default. To customize it, save a copy as `profile.local.json` and edit the complete JSON profile. On Windows, put it beside the executable. On macOS, put it in the manager’s Application Support folder. A downloadable mod needs an HTTPS URL and a SHA-256 hash; omit its URL for a manually supplied archive. Local profiles and package files should not be committed.

Run the executable without arguments for the desktop window. On macOS, the CLI is `Railang Valhiem Manager.app/Contents/MacOS/railang-valhiem-manager`. Both platforms use the same commands.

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

On macOS, install Xcode Command Line Tools and a current stable Rust toolchain. Run `rustup target add aarch64-apple-darwin x86_64-apple-darwin`, then `cargo test --locked` and `scripts/package-macos.sh`. The script puts the universal app and distribution ZIP in `target/macos-release`.

For a release, update the version in `Cargo.toml` and in the `railang-valhiem-manager` entry in `Cargo.lock`. Commit the changes and push a matching tag such as `v0.2.0`. The workflow validates the tag against Cargo’s version, tests both platforms, and publishes the Windows executable and universal Mac ZIP together in a single GitHub release.
