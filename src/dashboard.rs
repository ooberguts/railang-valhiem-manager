use crate::installer::{Installer, Result};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::path::Path;

pub fn html() -> String {
    include_str!("dashboard.html")
        .replace("/* styles */", include_str!("dashboard.css"))
        .replace("/* script */", include_str!("dashboard.js"))
        .replace("<!-- logo -->", include_str!("../assets/app-icon.svg"))
        .replace(
            "LONGSHIP_IMAGE",
            &STANDARD.encode(include_bytes!("../assets/longship.jpg")),
        )
}

pub fn request(
    action: &str,
    game: &str,
    base: &str,
    key: &str,
    report: &mut dyn FnMut(String),
) -> Result<Value> {
    let mut installer = Installer::defaults()?;
    if action == "defaults" {
        return Ok(json!({
            "game": installer.game,
            "version": env!("CARGO_PKG_VERSION"),
            "mac": cfg!(target_os = "macos"),
        }));
    }
    installer.game = game.into();
    installer.base = base.into();
    match action {
        "snapshot" => {
            let directory = installer.game_directory();
            let folder_error = directory.as_ref().err().map(|error| error.to_string());
            let snapshot = installer.profile_snapshot(directory.ok())?;
            let rows: Vec<_> = snapshot
                .rows
                .into_iter()
                .map(|row| {
                    json!({
                        "key": row.key, "name": row.name, "installed": row.installed,
                        "target": row.target, "source": row.source
                    })
                })
                .collect();
            return Ok(json!({
                "base": snapshot.base, "loader": snapshot.loader_present,
                "rows": rows, "folderError": folder_error,
            }));
        }
        "install" => installer.install_with(report)?,
        "selected" => installer.install_selected_with(key, report)?,
        "import" => {
            crate::import_armory_zip(&installer, Path::new(key))?;
            report("Armory ZIP imported. Install Armory or install all to apply it.".into());
        }
        "packages" => installer.open_packages()?,
        "releases" => {
            #[cfg(windows)]
            let mut opener = crate::windows_tool("rundll32.exe");
            #[cfg(windows)]
            opener.arg("url.dll,FileProtocolHandler");
            #[cfg(target_os = "macos")]
            let mut opener = std::process::Command::new("/usr/bin/open");
            opener
                .arg("https://github.com/ooberguts/railang-valhiem-manager/releases")
                .spawn()?;
        }
        "update" => {
            return Ok(json!({ "restart": crate::update::check_and_apply_with(true, report)? }));
        }
        "modded" | "vanilla" => {
            let modded = action == "modded";
            #[cfg(windows)]
            crate::launch_valheim(modded)?;
            #[cfg(target_os = "macos")]
            crate::macos::launch(&installer.game_directory()?, modded)?;
            report(
                if modded {
                    "Starting Valheim with BepInEx."
                } else {
                    "Starting vanilla Valheim."
                }
                .into(),
            );
        }
        _ => return Err("Unknown manager action".into()),
    }
    Ok(json!({}))
}
