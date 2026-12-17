#![cfg_attr(windows, windows_subsystem = "windows")]

mod catalog;
#[cfg(target_os = "macos")]
mod characters;
mod dashboard;
#[cfg(windows)]
mod gui;
mod installer;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
mod macos_ui;
mod update;
mod versions;

use std::env;
#[cfg(windows)]
use std::ffi::c_void;
#[cfg(windows)]
use std::os::windows::process::CommandExt;
#[cfg(windows)]
use std::path::PathBuf;
use std::process::{Command, ExitCode};

use installer::{Installer, Result};

const HELP: &str = "railang valhiem manager

  check      Compare installed, target, server and latest versions
  versions   Show available Thunderstore releases for --mod FOLDER
  target     Set --mod FOLDER --version X.Y.Z (or default)
  install    Download and install all targets, or only --mod FOLDER
  update     Download and apply a newer GitHub release

Options
  --game PATH       Valheim installation folder
  --packages PATH   Override the folder for target settings and backups
  --mod FOLDER      Package folder in the GitHub profile
  --help            Show this help
  --version         Show the installed manager version

With no arguments, the app opens the desktop interface.";

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetStdHandle(kind: u32) -> *mut c_void;
    fn AttachConsole(process_id: u32) -> i32;
}

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let graphical = args.is_empty();
    let result = if graphical {
        run_gui()
    } else {
        #[cfg(windows)]
        attach_cli_console();
        cli(args)
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            #[cfg(windows)]
            if graphical {
                native_windows_gui::error_message("Railang startup error", &error.to_string());
                return ExitCode::FAILURE;
            }
            eprintln!("Error: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(windows)]
fn run_gui() -> Result<()> {
    gui::run()
}

#[cfg(target_os = "macos")]
fn run_gui() -> Result<()> {
    macos_ui::run()
}

#[cfg(windows)]
fn attach_cli_console() {
    const STD_OUTPUT_HANDLE: u32 = (-11i32) as u32;
    const ATTACH_PARENT_PROCESS: u32 = u32::MAX;
    // Keep inherited stdout pipes and files intact when automated callers capture output.
    unsafe {
        let output = GetStdHandle(STD_OUTPUT_HANDLE);
        if output.is_null() || output as isize == -1 {
            AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}

fn cli(args: Vec<std::ffi::OsString>) -> Result<()> {
    let mut args = args.into_iter();
    let action = args.next().unwrap_or_default();
    if action == "--help" || action == "-h" {
        println!("{HELP}");
        return Ok(());
    }
    if action == "--version" || action == "-V" {
        println!("railang valhiem manager {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if action == "update" && args.len() == 0 {
        update::check_and_apply(false)?;
        return Ok(());
    }
    let mut installer = Installer::defaults()?;
    let mut selected = None;
    let mut version = None;
    while let Some(flag) = args.next() {
        let value = args.next().ok_or_else(|| {
            format!(
                "{} needs a value. Use --help for online install options.",
                flag.to_string_lossy()
            )
        })?;
        match flag.to_str() {
            Some("--game") => installer.game = value.into(),
            Some("--packages") => installer.packages = value.into(),
            Some("--mod") if action != "check" => {
                selected = Some(value.into_string().map_err(|_| "Invalid mod name")?)
            }
            Some("--version") if action == "target" => {
                version = Some(value.into_string().map_err(|_| "Invalid version")?)
            }
            _ => {
                return Err(format!(
                    "Unknown option {}. Use --help for online install options.",
                    flag.to_string_lossy()
                )
                .into());
            }
        }
    }
    match action.to_str() {
        Some("check") => installer.check(),
        Some("install") => installer.install(selected.as_deref(), &mut |line| println!("{line}")),
        Some("versions" | "target") => {
            let profile = catalog::profile(false)?;
            let package = profile.package(selected.as_deref().ok_or("Provide --mod FOLDER")?)?;
            if action == "target" {
                let value = version
                    .as_deref()
                    .ok_or("Provide --version X.Y.Z or default")?;
                installer.save_target(package, value)?;
                println!("{} target saved: {value}", package.name);
            } else {
                let targets = installer.targets()?;
                println!(
                    "{}: target {}; default {}",
                    package.name,
                    targets.get(&package.folder).unwrap_or(&package.version),
                    package.version
                );
                for release in package.fetch()? {
                    println!("{} {}", release.version_number, release.date_created);
                }
            }
            Ok(())
        }
        _ => Err("Choose check, install, versions, target or update. Run with --help.".into()),
    }
}

fn curl() -> Command {
    #[cfg(windows)]
    return windows_tool("curl.exe");

    #[cfg(target_os = "macos")]
    Command::new("/usr/bin/curl")
}

#[cfg(windows)]
fn launch_valheim(modded: bool) -> Result<()> {
    let output = windows_tool("reg.exe")
        .args(["query", r"HKCU\Software\Valve\Steam", "/v", "SteamPath"])
        .output()?;
    let registry = String::from_utf8_lossy(&output.stdout);
    let steam = registry
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once("REG_SZ")?;
            (name.trim() == "SteamPath").then(|| PathBuf::from(value.trim()).join("steam.exe"))
        })
        .or_else(|| {
            env::var_os("ProgramFiles(x86)").map(|path| PathBuf::from(path).join("Steam/steam.exe"))
        })
        .ok_or("Steam could not be located. Start Steam and try again.")?;
    if !steam.is_file() {
        return Err("Steam could not be located. Start Steam and try again.".into());
    }
    let mut command = Command::new(steam);
    command.args(["-applaunch", "892970", "--doorstop-enabled"]);
    command.arg(if modded { "true" } else { "false" });
    command.spawn()?;
    Ok(())
}

#[cfg(windows)]
fn windows_tool(name: &str) -> Command {
    let path = env::var_os("SystemRoot")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let mut command = Command::new(path.join("System32").join(name));
    command.creation_flags(0x08000000);
    command
}
