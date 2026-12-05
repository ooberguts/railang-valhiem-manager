mod installer;
mod update;

use std::env;
use std::io::{self, Write};
use std::path::PathBuf;
use std::process::{Command, ExitCode};

use installer::{Installer, Result};

const HELP: &str = "railang valhiem manager

  check      Inspect the game folder and package cache without downloading or installing
  install    Download pinned packages and install available mods
  update     Download and apply a newer GitHub release

Options
  --game PATH       Valheim folder containing valheim.exe
  --base PATH       Override the original client ZIP location
  --packages PATH   Override the package cache
  --profile PATH    Override the mod list JSON
  --offline         Use local archives only
  --help            Show this help
  --version         Show the installed manager version

With no arguments, the app opens an interactive menu.";

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let result = if args.is_empty() { menu() } else { cli(args) };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Error: {error}");
            ExitCode::FAILURE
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
    if action != "check" && action != "install" {
        return Err("Choose check, install, or update. Run with --help for options.".into());
    }
    let mut installer = Installer::defaults()?;
    while let Some(flag) = args.next() {
        if flag == "--offline" {
            installer.offline = true;
            continue;
        }
        let destination = match flag.to_str() {
            Some("--game") => &mut installer.game,
            Some("--base") => &mut installer.base,
            Some("--packages") => &mut installer.packages,
            Some("--profile") => &mut installer.profile,
            _ => return Err(format!("Unknown option {}", flag.to_string_lossy()).into()),
        };
        *destination = args
            .next()
            .ok_or_else(|| format!("{} needs a path", flag.to_string_lossy()))?
            .into();
    }
    if action == "check" {
        installer.check()
    } else {
        installer.install()
    }
}

fn menu() -> Result<()> {
    let mut installer = Installer::defaults()?;
    println!("railang valhiem manager {}\n", env!("CARGO_PKG_VERSION"));
    loop {
        println!("Game: {}", installer.game.display());
        println!("1. Check mods");
        println!("2. Install available mods");
        println!("3. Set Valheim folder");
        println!("4. Set base ZIP");
        println!("5. Open package folder");
        println!("6. Update app from GitHub");
        println!("Q. Exit");
        let Some(choice) = prompt("Choose an option")? else {
            return Ok(());
        };
        let status = match choice.to_ascii_lowercase().as_str() {
            "1" => installer.check(),
            "2" => installer.install(),
            "3" => set_path("Valheim folder", &mut installer.game),
            "4" => set_path("Base ZIP", &mut installer.base),
            "5" => installer.open_packages(),
            "6" => match update::check_and_apply(true) {
                Ok(true) => return Ok(()),
                Ok(false) => Ok(()),
                Err(error) => Err(error),
            },
            "q" => return Ok(()),
            _ => {
                println!("Choose 1–6 or Q.");
                Ok(())
            }
        };
        if let Err(error) = status {
            eprintln!("Error: {error}");
        }
        println!();
    }
}

fn set_path(label: &str, target: &mut PathBuf) -> Result<()> {
    if let Some(path) = prompt(label)?.filter(|path| !path.is_empty()) {
        *target = path.trim_matches('"').into();
    }
    Ok(())
}

fn prompt(label: &str) -> Result<Option<String>> {
    print!("{label}: ");
    io::stdout().flush()?;
    let mut line = String::new();
    if io::stdin().read_line(&mut line)? == 0 {
        return Ok(None);
    }
    Ok(Some(line.trim().to_owned()))
}

fn curl() -> Command {
    windows_tool("curl.exe")
}

fn windows_tool(name: &str) -> Command {
    let path = env::var_os("SystemRoot")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    Command::new(path.join("System32").join(name))
}
