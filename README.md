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

1. Close Valheim and open the manager. In **Installation**, confirm the game folder or use the folder icon to select the folder containing `valheim.app` on Mac or `valheim.exe` on Windows. On Mac, the manager looks in Steam’s default and additional libraries.
2. Compare **Installed** and **Target**. Choose **Install / update all** to apply the server profile, or select a mod and choose **Install / update selected** to change just that package.
3. With Steam running and signed in, choose **Play modded** to start with BepInEx or **Play vanilla** to start without loading mods.

The manager downloads pinned packages from Thunderstore and verifies each archive against its SHA-256 in the [default profile](profile.json). To install from the original Fimbulsaga client ZIP, select it in the manager and choose **Install / update all**. Epic Loot and Quick Stack always use their pinned standalone archives. On Mac, the manager obtains the native BepInEx loader from the pinned BepInEx package.

**Profile status** shows the percentage of packages matching their target versions. Select a mod to see its version source and available ZIPs. **Packages** opens the cache and backups. When installing a package, the manager moves matching plugin DLLs from other folders into an installation backup to prevent duplicate loading. Other files in those folders are left in place; the backup contains the original DLL paths and a change record.

<details>
<summary>Packages in the default Fimbulsaga profile</summary>

| Package | Pinned version |
| --- | --- |
| BepInExPack Valheim | 5.4.2360 |
| Jotunn | 2.30.3 |
| Better Archery | 2.0.5 |
| XPortal | 1.2.26 |
| ValheimRAFT | 5.1.3, includes DynamicLocations 1.2.0 |
| WackyEpicMMOSystem | 1.9.78 |
| JsonDotNET | 13.0.4 |
| Captain SkillTree | 3.0.255 |
| Epic Loot | 0.16.2 |
| Quick Stack Store Sort Trash Restock | 1.4.16 |
| Warfare | 1.9.6 |
| Wizardry | 1.2.3 |

</details>

## English and compatibility

Set **Language** to **English** in Valheim's settings. The pinned Warfare and Wizardry packages include English translations, and the installer preserves them along with the other languages. Captain SkillTree and WackyEpicMMOSystem also advertise English support. Some mods, custom client ZIPs, existing configuration, or server-synchronized text may still contain untranslated text; verify these in game. The manager does not overwrite your game language or existing mod configuration.

The Mac build installs the macOS loader from the pinned BepInEx package. It supports Steam's Mac edition; the Mac App Store edition is not supported. Compatibility of individual mods and a particular server/game version must still be tested in game.

## Mac: saved servers and characters

**Servers…** saves a name and an IP/hostname with port or a join code. Add, edit, or delete entries, then copy the address into Valheim's Join Game screen. An optional password is stored in macOS Keychain, not in the server list. Choose **Copy password** to paste it into Valheim; the copied value remains on the system clipboard until replaced. This feature is a client-side address book: it does not create, configure, or host a dedicated server, or automatically log in.

**Local characters…** opens the local character folder when it can find it. Choose a `.fch` file from a `characters_local` folder to read and change its in-game name. Close Valheim first. The manager validates the save checksum and supported format, preserves the rest of the data, and makes a backup in `~/Library/Application Support/Railang Valhiem Manager/character-backups` before writing. It refuses unknown save versions and files outside a `characters_local` folder. For a Steam Cloud character, use Valheim's **Manage saves → Move to local**, close the game, then edit the local copy. Keep your own backup as well, and test with a copy first. Character and server tools are currently available in the Mac interface.

## Update the manager

Choose **Update app** to check for a newer stable version. The manager downloads your platform’s build from GitHub Releases, verifies its published SHA-256, replaces the app, and reopens it. [Release history](https://github.com/ooberguts/railang-valhiem-manager/releases)

## Configuration and command line

To customize the mod list, copy [`profile.json`](profile.json) to `profile.local.json` and edit the complete profile. The file belongs beside the executable on Windows and in `~/Library/Application Support/Railang Valhiem Manager` on Mac. A downloadable package needs an HTTPS URL and a SHA-256 hash. Leave the URL unset for a ZIP you provide yourself.

The Mac manager also keeps the package cache, backups, and `valheim-launch.log` in its Application Support folder. Keep local profiles and downloaded packages out of Git.

Run the executable without arguments to open the desktop window. Both platforms support the same commands.

**macOS** (from the folder containing the app bundle)

```sh
"./Railang Valhiem Manager.app/Contents/MacOS/railang-valhiem-manager" check
"./Railang Valhiem Manager.app/Contents/MacOS/railang-valhiem-manager" install --offline
```

**Windows** (PowerShell)

```powershell
.\railang-valhiem-manager.exe check
.\railang-valhiem-manager.exe install --mod Warfare
```

Use `install` to apply the full profile, `update` to update the manager from the command line, and `--help` or `--version` for details about the installed build. The `check` and `install` commands accept `--game PATH`, `--base PATH`, `--packages PATH`, and `--profile PATH` to override defaults. `--offline` uses local archives only.

## Build from source

- **Windows** Install the stable Rust MSVC toolchain, then run `cargo test --locked` and `cargo build --release --locked`.
- **macOS** Install Xcode Command Line Tools and stable Rust. Run `rustup target add aarch64-apple-darwin x86_64-apple-darwin`, then `cargo test --locked` and `scripts/package-macos.sh`. The universal app and ZIP are written to `target/macos-release`.

Set `RAILANG_GITHUB_REPOSITORY=OWNER/REPO` at build time to select the GitHub release source. GitHub Actions sets this automatically.

To publish a release, update the app version in `Cargo.toml` and `Cargo.lock`, commit the change, and push a matching `vMAJOR.MINOR.PATCH` tag. The workflow tests both builds and publishes them together.

After publication, run **Verify published Windows update** from GitHub Actions to upgrade a clean v0.2.2 copy, compare the installed EXE with the latest release digest, and test mod installation and duplicate recovery in a temporary game folder.
