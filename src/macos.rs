use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::installer::Result;

pub const LOADER_SCRIPT: &str = "start_game_bepinex.sh";
pub const LOADER_LIBRARY: &str = "doorstop_libs/libdoorstop_x64.dylib";

pub fn home() -> PathBuf {
    env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
}

pub fn data_dir() -> PathBuf {
    home().join("Library/Application Support/Railang Valhiem Manager")
}

pub fn game_executable(game: &Path) -> Option<PathBuf> {
    ["valheim.app", "Valheim.app"]
        .iter()
        .map(|bundle| game.join(bundle).join("Contents/MacOS/Valheim"))
        .find(|executable| executable.is_file())
}

pub fn default_game() -> PathBuf {
    let steam = home().join("Library/Application Support/Steam");
    let relative = "steamapps/common/Valheim";
    let default = steam.join(relative);
    if game_executable(&default).is_some() {
        return default;
    }
    if let Ok(libraries) = fs::read_to_string(steam.join("steamapps/libraryfolders.vdf")) {
        for line in libraries.lines() {
            if let Some(path) = library_path(line) {
                let game = PathBuf::from(path).join(relative);
                if game_executable(&game).is_some() {
                    return game;
                }
            }
        }
    }
    default
}

fn library_path(line: &str) -> Option<String> {
    let value = line.trim().strip_prefix(r#""path""#)?.trim_start();
    let mut chars = value.strip_prefix('"')?.chars();
    let mut path = String::new();
    while let Some(ch) = chars.next() {
        match ch {
            '"' => return Some(path),
            '\\' => path.push(chars.next()?),
            _ => path.push(ch),
        }
    }
    None
}

pub fn ensure_game_closed() -> Result<()> {
    if process_running("valheim")? {
        return Err("Close Valheim before continuing.".into());
    }
    Ok(())
}

fn process_running(name: &str) -> Result<bool> {
    let output = Command::new("/bin/ps")
        .args(["-ax", "-o", "ucomm="])
        .output()?;
    if !output.status.success() {
        return Err("macOS could not check which games and apps are running.".into());
    }
    Ok(String::from_utf8_lossy(&output.stdout).lines().any(|line| {
        Path::new(line.trim())
            .file_name()
            .is_some_and(|part| part.to_string_lossy().eq_ignore_ascii_case(name))
    }))
}

pub fn launch(game: &Path, modded: bool) -> Result<()> {
    ensure_game_closed()?;
    if !process_running("steam_osx")? && !process_running("steam")? {
        return Err("Start Steam and sign in before launching Valheim.".into());
    }
    let executable =
        game_executable(game).ok_or("The native Steam Valheim app could not be found.")?;
    let mut command = if modded {
        if !crate::installer::loader_present(game) {
            return Err("Install or update BepInEx before launching modded Valheim.".into());
        }
        let mut command = Command::new("/bin/sh");
        command.arg(game.join(LOADER_SCRIPT)).arg(&executable);
        command
    } else {
        Command::new(executable)
    };
    // Set the App ID for Steam integration when the game starts from the selected library.
    fs::create_dir_all(data_dir())?;
    let log = fs::OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(data_dir().join("valheim-launch.log"))?;
    let mut game = command
        .env("SteamAppId", "892970")
        .env("SteamGameId", "892970")
        .env_remove("DYLD_INSERT_LIBRARIES")
        .env_remove("STEAM_DYLD_INSERT_LIBRARIES")
        .current_dir(game)
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log)
        .spawn()?;
    let pid = game.id();
    let _ = std::thread::Builder::new()
        .name(format!("valheim-{pid}"))
        .spawn(move || {
            let _ = game.wait();
        });
    Ok(())
}
