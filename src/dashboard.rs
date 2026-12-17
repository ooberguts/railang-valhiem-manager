use crate::installer::{Installer, Result};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};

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
    target: &str,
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
    match action {
        "snapshot" | "refresh" => {
            if action == "refresh" {
                report("Checking GitHub defaults and Thunderstore versions…".into());
            }
            return installer.snapshot(action == "refresh");
        }
        "install" => installer.install(None, report)?,
        "selected" => installer.install(Some(key), report)?,
        "target" => {
            let profile = crate::catalog::profile(false)?;
            installer.save_target(profile.package(key)?, target)?;
            report("Target saved.".into());
        }
        "backups" => installer.open_backups()?,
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
