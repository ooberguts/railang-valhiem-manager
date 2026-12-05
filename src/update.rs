use std::env;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::Path;

use serde::Deserialize;

use crate::installer::{Result, sha256, unique_stamp};
use crate::{curl, windows_tool};

const ASSET: &str = "railang-valhiem-manager.exe";
const CREATE_NO_WINDOW: u32 = 0x08000000;
const APPLY_SCRIPT: &str = include_str!("apply-update.ps1");

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
    digest: Option<String>,
    size: u64,
}

pub fn check_and_apply(relaunch: bool) -> Result<bool> {
    check_and_apply_with(relaunch, &mut |message| println!("{message}"))
}

pub fn check_and_apply_with(relaunch: bool, report: &mut dyn FnMut(String)) -> Result<bool> {
    let exe = env::current_exe()?;
    let folder = exe.parent().ok_or("Could not locate the app folder")?;
    let repository = update_repository(folder)?;
    let endpoint = format!("https://api.github.com/repos/{repository}/releases/latest");
    report("Checking GitHub Releases for an app update...".into());
    let response = curl()
        .args([
            "--fail",
            "--silent",
            "--show-error",
            "--max-time",
            "30",
            "--max-filesize",
            "2097152",
            "--proto",
            "=https",
            "--header",
            "Accept: application/vnd.github+json",
            "--header",
            "User-Agent: railang-valhiem-manager",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .arg(endpoint)
        .output()?;
    if !response.status.success() {
        return Err(format!(
            "Could not read the latest release for {repository}: {}",
            String::from_utf8_lossy(&response.stderr).trim()
        )
        .into());
    }
    let release: Release = serde_json::from_slice(&response.stdout)?;
    let version = parse_version(&release.tag_name)?;
    if release.draft || release.prerelease || version <= parse_version(env!("CARGO_PKG_VERSION"))? {
        report("There is no newer stable release.".into());
        return Ok(false);
    }
    let asset = release
        .assets
        .iter()
        .find(|asset| asset.name == ASSET)
        .ok_or("The Windows executable is missing from this GitHub release")?;
    let url = format!(
        "https://github.com/{repository}/releases/download/{}/{ASSET}",
        release.tag_name
    );
    if asset.browser_download_url != url || asset.size == 0 || asset.size > 128 * 1024 * 1024 {
        return Err("The Windows asset has an unexpected link or size".into());
    }
    let digest = asset
        .digest
        .as_deref()
        .and_then(|value| value.strip_prefix("sha256:"))
        .filter(|value| value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .ok_or("GitHub did not provide a valid SHA-256 for this release asset")?;

    let stage = folder.join(format!(".railang-update-{}", unique_stamp()));
    fs::create_dir(&stage)?;
    let staged_exe = stage.join(ASSET);
    let mut runner = windows_tool(r"WindowsPowerShell\v1.0\powershell.exe");
    runner
        .args(["-NoProfile", "-NonInteractive", "-Command", APPLY_SCRIPT])
        .env("RAILANG_UPDATE_PARENT", std::process::id().to_string())
        .env("RAILANG_UPDATE_CURRENT", &exe)
        .env("RAILANG_UPDATE_FILE", &staged_exe)
        .env("RAILANG_UPDATE_RELAUNCH", if relaunch { "1" } else { "0" })
        .creation_flags(CREATE_NO_WINDOW);

    let prepared = (|| -> Result<()> {
        report(format!("Downloading {}...", release.tag_name));
        let status = curl()
            .args([
                "--fail",
                "--location",
                "--silent",
                "--show-error",
                "--proto",
                "=https",
                "--proto-redir",
                "=https",
                "--max-time",
                "180",
                "--max-filesize",
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .arg(asset.size.to_string())
            .arg("--output")
            .arg(&staged_exe)
            .arg(url)
            .status()?;
        if !status.success() {
            return Err(format!("The update download failed ({status})").into());
        }
        if fs::metadata(&staged_exe)?.len() != asset.size
            || !sha256(&staged_exe)?.eq_ignore_ascii_case(digest)
        {
            return Err("The update did not match GitHub's published SHA-256 and size".into());
        }
        runner.spawn()?;
        Ok(())
    })();
    if let Err(error) = prepared {
        let _ = fs::remove_file(&staged_exe);
        let _ = fs::remove_dir(&stage);
        return Err(error);
    }
    report(format!(
        "Verified {}. The app will exit to apply the update.",
        release.tag_name
    ));
    Ok(true)
}

fn update_repository(folder: &Path) -> Result<String> {
    let repository = if let Some(repository) = option_env!("RAILANG_GITHUB_REPOSITORY") {
        repository.to_owned()
    } else {
        fs::read_to_string(folder.join("update-source.txt")).map_err(|_| {
            "This local build has no GitHub update source. Use a published release or add owner/railang-valhiem-manager to update-source.txt beside this exe."
        })?
    };
    let repository = repository.trim();
    let (owner, name) = repository
        .split_once('/')
        .ok_or("Expected a GitHub owner/repository")?;
    if owner.is_empty()
        || owner.len() > 39
        || !owner
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        || name != "railang-valhiem-manager"
    {
        return Err("Expected a GitHub owner followed by /railang-valhiem-manager".into());
    }
    Ok(repository.to_owned())
}

fn parse_version(version: &str) -> Result<[u64; 3]> {
    let parsed: Vec<u64> = version
        .trim_start_matches('v')
        .split('.')
        .map(str::parse)
        .collect::<std::result::Result<_, _>>()?;
    parsed
        .try_into()
        .map_err(|_| "Expected a stable release tag in vMAJOR.MINOR.PATCH form".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions_numerically_and_rejects_previews() {
        assert!(parse_version("v0.10.0").unwrap() > parse_version("v0.9.1").unwrap());
        assert!(parse_version("v1.0.0-preview.2").is_err());
        assert!(parse_version("v1.0").is_err());
    }
}
