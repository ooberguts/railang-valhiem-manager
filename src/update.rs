use std::env;
use std::fs;
use std::path::Path;

use serde::Deserialize;

use crate::curl;
use crate::installer::{Result, sha256, unique_stamp};
#[cfg(windows)]
use crate::windows_tool;

#[cfg(windows)]
const ASSET: &str = "railang-valhiem-manager.exe";
#[cfg(target_os = "macos")]
const ASSET: &str = "railang-valhiem-manager-macos-universal.zip";
#[cfg(target_os = "macos")]
const BUNDLE: &str = "Railang Valhiem Manager.app";
#[cfg(target_os = "macos")]
const BUNDLE_ID: &str = "com.ooberguts.railang-valhiem-manager";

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
    let exe_folder = exe.parent().ok_or("Could not locate the app folder")?;
    #[cfg(windows)]
    let config_folder = exe_folder;
    #[cfg(target_os = "macos")]
    let config_dir = crate::macos::data_dir();
    #[cfg(target_os = "macos")]
    let config_folder = config_dir.as_path();
    let repository = update_repository(config_folder)?;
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
    if release.draft
        || release.prerelease
        || parse_version(&release.tag_name)? <= parse_version(env!("CARGO_PKG_VERSION"))?
    {
        report("There is no newer stable release.".into());
        return Ok(false);
    }
    let asset = release
        .assets
        .iter()
        .find(|asset| asset.name == ASSET)
        .ok_or_else(|| format!("GitHub release {} is missing {ASSET}", release.tag_name))?;
    let url = format!(
        "https://github.com/{repository}/releases/download/{}/{ASSET}",
        release.tag_name
    );
    if asset.browser_download_url != url || asset.size == 0 || asset.size > 128 * 1024 * 1024 {
        return Err("The release asset has an unexpected link or size".into());
    }
    let digest = asset
        .digest
        .as_deref()
        .and_then(|value| value.strip_prefix("sha256:"))
        .filter(|value| value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .ok_or("GitHub did not provide a valid SHA-256 for this release asset")?;

    #[cfg(windows)]
    let (current, folder) = (exe.as_path(), exe_folder);
    #[cfg(target_os = "macos")]
    let (current, folder) = installed_bundle(&exe, exe_folder)?;
    let stage = folder.join(format!(".railang-update-{}", unique_stamp()));
    fs::create_dir(&stage).map_err(|error| {
        format!(
            "Could not write to the app's folder {}: {error}",
            folder.display()
        )
    })?;
    let download = stage.join(ASSET);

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
            .arg(asset.size.to_string())
            .arg("--output")
            .arg(&download)
            .arg(url)
            .status()?;
        if !status.success() {
            return Err(format!("The update download failed ({status})").into());
        }
        if fs::metadata(&download)?.len() != asset.size
            || !sha256(&download)?.eq_ignore_ascii_case(digest)
        {
            return Err("The update did not match GitHub's published SHA-256 and size".into());
        }
        apply(current, &stage, &download, &release.tag_name, relaunch)?;
        Ok(())
    })();
    if let Err(error) = prepared {
        let _ = fs::remove_dir_all(&stage);
        return Err(error);
    }
    report(format!(
        "Verified {}. The app will exit to apply the update.",
        release.tag_name
    ));
    Ok(true)
}

#[cfg(windows)]
fn apply(current: &Path, _stage: &Path, download: &Path, _tag: &str, relaunch: bool) -> Result<()> {
    windows_tool(r"WindowsPowerShell\v1.0\powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            include_str!("apply-update.ps1"),
        ])
        .env("RAILANG_UPDATE_PARENT", std::process::id().to_string())
        .env("RAILANG_UPDATE_CURRENT", current)
        .env("RAILANG_UPDATE_FILE", download)
        .env("RAILANG_UPDATE_RELAUNCH", if relaunch { "1" } else { "0" })
        .spawn()?;
    Ok(())
}

#[cfg(target_os = "macos")]
fn installed_bundle<'a>(exe: &'a Path, exe_folder: &'a Path) -> Result<(&'a Path, &'a Path)> {
    let bundle = exe_folder
        .parent()
        .and_then(Path::parent)
        .filter(|path| path.extension().is_some_and(|extension| extension == "app"))
        .filter(|_| exe.ends_with("Contents/MacOS/railang-valhiem-manager"))
        .ok_or("Open the installed .app from Finder to update the Mac version.")?;
    let folder = bundle
        .parent()
        .ok_or("Could not locate the app's containing folder")?;
    Ok((bundle, folder))
}

#[cfg(target_os = "macos")]
fn bundle_value(bundle: &Path, key: &str) -> Result<String> {
    let output = std::process::Command::new("/usr/bin/plutil")
        .args(["-extract", key, "raw", "-o", "-"])
        .arg(bundle.join("Contents/Info.plist"))
        .output()?;
    if !output.status.success() {
        return Err(format!("Could not read {key} from {}", bundle.display()).into());
    }
    Ok(String::from_utf8(output.stdout)?.trim().to_owned())
}

#[cfg(target_os = "macos")]
fn apply(current: &Path, stage: &Path, download: &Path, tag: &str, relaunch: bool) -> Result<()> {
    use std::process::{Command, Stdio};

    // The stager is private and on the same filesystem as the application.
    if !Command::new("/usr/bin/ditto")
        .args(["-x", "-k"])
        .arg(download)
        .arg(stage)
        .status()?
        .success()
    {
        return Err("Could not unpack the macOS update.".into());
    }
    let incoming = stage.join(BUNDLE);
    let version = tag
        .strip_prefix('v')
        .ok_or("Expected a version tag beginning with v")?;
    if bundle_value(&incoming, "CFBundleIdentifier")? != BUNDLE_ID
        || bundle_value(&incoming, "CFBundleShortVersionString")? != version
        || bundle_value(&incoming, "CFBundleExecutable")? != "railang-valhiem-manager"
        || !Command::new("/usr/bin/codesign")
            .args(["--verify", "--strict"])
            .arg(&incoming)
            .status()?
            .success()
    {
        return Err(
            "The Mac update has unexpected bundle metadata or an invalid code signature.".into(),
        );
    }

    // Lock the installed bundle, then verify that the path still contains the running version.
    let lock = fs::File::open(current.join("Contents/Info.plist"))?;
    lock.try_lock()
        .map_err(|_| "Another instance is applying a Mac update.")?;
    if bundle_value(current, "CFBundleShortVersionString")? != env!("CARGO_PKG_VERSION") {
        return Err(
            "The Mac app changed during the update. Close it and reopen it from Finder.".into(),
        );
    }
    exchange(current, &incoming)?;
    if relaunch {
        let helper = Command::new("/bin/sh")
            .args([
                "-c",
                r#"while kill -0 "$1" 2>/dev/null; do /bin/sleep 0.2; done
exec /usr/bin/open -n "$2""#,
                "railang-relaunch",
            ])
            .arg(std::process::id().to_string())
            .arg(current)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        if let Err(error) = helper {
            // The bundle swap succeeded. Keep the installed update if rollback itself fails.
            return match exchange(current, &incoming) {
                Ok(()) => Err(error.into()),
                Err(rollback) => Err(format!("The update was installed, but could not relaunch ({error}) or restore the previous version ({rollback}). Reopen it from Finder.").into()),
            };
        }
    }
    let _ = fs::remove_dir_all(stage);
    Ok(())
}

#[cfg(target_os = "macos")]
fn exchange(current: &Path, incoming: &Path) -> Result<()> {
    use std::ffi::{CString, c_char, c_int, c_uint};
    use std::os::unix::ffi::OsStrExt;

    unsafe extern "C" {
        fn renamex_np(old: *const c_char, new: *const c_char, flags: c_uint) -> c_int;
    }
    const RENAME_SWAP: c_uint = 0x00000002;
    let old = CString::new(current.as_os_str().as_bytes())?;
    let new = CString::new(incoming.as_os_str().as_bytes())?;
    if unsafe { renamex_np(old.as_ptr(), new.as_ptr(), RENAME_SWAP) } != 0 {
        return Err(format!(
            "Could not replace the Mac app bundle: {}",
            std::io::Error::last_os_error()
        )
        .into());
    }
    Ok(())
}

fn update_repository(folder: &Path) -> Result<String> {
    let repository = if let Some(repository) = option_env!("RAILANG_GITHUB_REPOSITORY") {
        repository.to_owned()
    } else {
        fs::read_to_string(folder.join("update-source.txt")).map_err(|_| {
            "This local build has no GitHub update source. Use a published release or set RAILANG_GITHUB_REPOSITORY when building."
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
