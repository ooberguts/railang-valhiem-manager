<p align="center">
  <a href="assets/app-icon.svg"><img src="assets/app-icon.svg" width="128" height="128" alt="Railang Valhiem Manager app icon"></a>
</p>
<h1 align="center">Railang Valhiem Manager</h1>
<p align="center">Install the Fimbulsaga mod set for Valheim on macOS and Windows.</p>

## Download

| Platform | Latest download | Setup |
| --- | --- | --- |
| macOS 12 or later · Apple Silicon and Intel | [Download the Mac ZIP](https://github.com/ooberguts/railang-valhiem-manager/releases/latest/download/railang-valhiem-manager-macos-universal.zip) | Unzip it and move **Railang Valhiem Manager.app** to Applications or another writable folder. |
| Windows · x64 | [Download the Windows EXE](https://github.com/ooberguts/railang-valhiem-manager/releases/latest/download/railang-valhiem-manager.exe) | Save and run the executable from a writable folder. The dashboard uses the [Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/). |

The Mac app supports the Steam edition of Valheim. The build is ad hoc signed, so macOS may ask you to approve it on first launch. [Apple’s first-launch instructions](https://support.apple.com/en-us/102445)

## Install and play

1. Close Valheim. If you have an earlier manager, choose **Update app** to get the online installer.
2. Confirm the **Game folder** contains `valheim.exe` on Windows or `valheim.app` on Mac. Use the folder button to change it.
3. Choose **Install / update all**. Railang downloads each mod from Thunderstore using the [Fimbulsaga defaults](profile.json) and any targets you have saved.
4. With Steam running and signed in, choose **Play modded** or **Play vanilla**.

Railang checks GitHub and Thunderstore when it opens. **Check versions** refreshes both lists without changing game files. **Installed** is the detected version, **Target** is what Railang will install, and **Latest** is the newest available release. A red arrow means a newer release is available. You can be at 100% of your targets while newer releases exist.

![Railang showing the installed, target and latest versions, with all 12 packages at their targets](assets/screenshots/mod-library.png)

## Change one mod

Select a mod to see its author, description, installed version, server default, and latest release. Choose an older or newer **Target version** to see its release date, download size, and declared dependencies.

- **Save target** remembers your choice without installing it. Future full installs use your saved target.
- **Save & install** saves the new target and installs only that mod. If the target is already saved, the button shows **Install** and its version.
- **Use default** selects the server target again. Choose **Save target** or **Save & install** to clear the override.

The example below selects ValheimRAFT 5.1.4 while the server still targets 5.1.3. Changing one mod leaves the other targets alone. Dependencies are listed for review and aren't installed automatically. A different version may prevent you from joining the server.

![ValheimRAFT details with version 5.1.4 selected, its dependency, and controls to save, install or use the server default](assets/screenshots/target-version.png)

## Downloads and backups

Installations require internet access. Railang ignores old client and package ZIPs, leaves them on disk, and removes temporary downloads after staging. You can keep your existing mods and backups. The Mac app still ships as a ZIP for distribution.

**Backups** opens the installation history. When a managed plugin has a duplicate in another folder, Railang backs up the duplicate and leaves unrelated settings in place. Each backup contains a change record and the original paths of replaced or removed files.

Server defaults are checked against the SHA-256 values in [profile.json](profile.json). For another version, Railang checks the active Thunderstore listing, file size, and package manifest. It records the download hash and installed library hashes. These checks do not establish compatibility with the server.

## English and compatibility

Set **Language** to **English** in Valheim's settings. The pinned Warfare and Wizardry packages include English translations, and the installer preserves them along with the other languages. Captain SkillTree and WackyEpicMMOSystem also advertise English support. Some mods, existing configuration, or server-synchronized text may still contain untranslated text. Verify these in game. The manager does not overwrite your game language or existing mod configuration.

The Mac build installs the macOS loader from the pinned BepInEx package. It supports Steam's Mac edition. The Mac App Store edition is not supported. Compatibility of individual mods and a particular server/game version must still be tested in game.

## Saved servers and characters on Mac

**Servers** saves a name and an IP/hostname with port or a join code. Add, edit, or delete entries, then copy the address into Valheim's Join Game screen. An optional password is stored in macOS Keychain, not in the server list. Choose **Copy password** and paste it into Valheim. The copied value remains on the system clipboard until replaced. This client-side address book does not create, configure, or host a dedicated server, or automatically log in.

**Local characters** opens the local character folder when it can find it. Choose a `.fch` file from a `characters_local` folder to read and change its in-game name. Close Valheim first. The manager validates the save checksum and supported format, preserves the rest of the data, and makes a backup in `~/Library/Application Support/Railang Valhiem Manager/character-backups` before writing. It refuses unknown save versions and files outside a `characters_local` folder. For a Steam Cloud character, use Valheim's **Manage saves → Move to local**, close the game, then edit the local copy. Keep your own backup as well, and test with a copy first. Character and server tools are currently available in the Mac interface.

## Update the manager

Choose **Update app** to check for a newer stable version. The manager downloads your platform’s build from GitHub Releases, verifies its published SHA-256, replaces the app, and reopens it. [Release history](https://github.com/ooberguts/railang-valhiem-manager/releases)

## Server defaults and local settings

To change the server target for an existing mod, edit its `version` and `sha256` together in [profile.json](profile.json) on `main`. Use the SHA-256 of the original Thunderstore download. **Check versions** picks up these changes. Package identities and install locations are fixed in each build. If GitHub is unavailable, Railang shows a warning and keeps the current session's defaults or the defaults bundled with the app.

Each player’s choices are stored in `packages/targets.json`, beside the Windows EXE or under `~/Library/Application Support/Railang Valhiem Manager` on Mac. Existing `profile.local.json` files are ignored. The old `--offline`, `--base`, and `--profile` options have been retired.

## Command line

Run the executable without arguments to open the desktop window. On Windows, pipe command output to `Out-String` so PowerShell waits for the GUI executable. These examples list releases, set a target, install just that package, then restore its server target.

```powershell
$manager = ".\railang-valhiem-manager.exe"
& $manager versions --mod JsonDotNET | Out-String
& $manager target --mod JsonDotNET --version 13.0.3 | Out-String
& $manager install --mod JsonDotNET | Out-String
& $manager target --mod JsonDotNET --version default | Out-String
& $manager install --mod JsonDotNET | Out-String
```

On Mac, run the same commands with the executable inside the app.

```sh
manager="./Railang Valhiem Manager.app/Contents/MacOS/railang-valhiem-manager"
"$manager" check
"$manager" versions --mod JsonDotNET
"$manager" install --mod JsonDotNET
```

Use the `folder` value from the profile for `--mod`. Run `install` without a selection to install all targets. Use `--game PATH` to choose a Valheim installation and `--packages PATH` to choose the folder for settings and backups. The `update` command updates Railang itself.

## Build from source

- **Windows** Install the stable Rust MSVC toolchain, then run `cargo test --locked` and `cargo build --release --locked`.
- **macOS** Install Xcode Command Line Tools and stable Rust. Run `rustup target add aarch64-apple-darwin x86_64-apple-darwin`, then `cargo test --locked` and `scripts/package-macos.sh`. The universal app and ZIP are written to `target/macos-release`.

Set `RAILANG_GITHUB_REPOSITORY=OWNER/REPO` at build time to select the GitHub release source. GitHub Actions sets this automatically.

To publish a release, update the app version in `Cargo.toml` and `Cargo.lock`, commit the change, and push a matching `vMAJOR.MINOR.PATCH` tag. The workflow tests both builds and publishes them together.

After publication, run **Verify published Windows update** from GitHub Actions to upgrade a clean v0.2.3 copy, compare the installed EXE with the latest release digest, and test mod installation and duplicate recovery in a temporary game folder.
