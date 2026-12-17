use std::collections::{BTreeMap, HashSet};
#[cfg(windows)]
use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
#[cfg(target_os = "macos")]
use std::os::unix::fs::PermissionsExt;
#[cfg(windows)]
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::catalog::{self, Package};
use serde_json::json;
use sha2::{Digest, Sha256};
use zip::ZipArchive;

use crate::curl;
#[cfg(target_os = "macos")]
use crate::macos;
#[cfg(windows)]
use crate::windows_tool;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const MAX_ARCHIVE_BYTES: u64 = 1024 * 1024 * 1024;
#[cfg(windows)]
const LOADER_FILES: &[&str] = &["winhttp.dll", "doorstop_config.ini", ".doorstop_version"];
#[cfg(target_os = "macos")]
const LOADER_FILES: &[&str] = &[
    macos::LOADER_SCRIPT,
    macos::LOADER_LIBRARY,
    ".doorstop_version",
];
#[cfg(windows)]
const REQUIRED_LOADER_FILES: &[&str] = &[
    "winhttp.dll",
    "doorstop_config.ini",
    "BepInEx/core/BepInEx.dll",
];
#[cfg(target_os = "macos")]
const REQUIRED_LOADER_FILES: &[&str] = &[
    macos::LOADER_SCRIPT,
    macos::LOADER_LIBRARY,
    "BepInEx/core/BepInEx.dll",
    "BepInEx/core/BepInEx.Preloader.dll",
];

#[derive(Clone)]
pub struct Installer {
    pub game: PathBuf,
    pub packages: PathBuf,
}

type Targets = BTreeMap<String, String>;

struct PlannedFile {
    relative: PathBuf,
    staged: PathBuf,
    existed: bool,
    remove: bool,
}

struct Scratch(PathBuf);

impl Scratch {
    fn new(parent: &Path, prefix: &str) -> Result<Self> {
        let directory = parent.join(format!("{prefix}-{}", unique_stamp()));
        fs::create_dir(&directory)?;
        Ok(Self(directory))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Installer {
    pub fn defaults() -> Result<Self> {
        #[cfg(windows)]
        let app = env::current_exe()?
            .parent()
            .ok_or("The app folder could not be found")?
            .to_path_buf();
        #[cfg(target_os = "macos")]
        let app = macos::data_dir();
        Ok(Self {
            game: default_game(),
            packages: app.join("packages"),
        })
    }

    pub fn targets(&self) -> Result<Targets> {
        let path = self.packages.join("targets.json");
        if metadata_without_links(&path)?.is_none() {
            return Ok(Targets::new());
        }
        let targets: Targets = serde_json::from_slice(&fs::read(&path)?)
            .map_err(|e| format!("Could not read {}: {e}", path.display()))?;
        if targets.values().any(|v| catalog::version(v).is_none()) {
            return Err(format!("Invalid version in {}", path.display()).into());
        }
        Ok(targets)
    }

    pub fn save_target(&self, package: &Package, value: &str) -> Result<()> {
        if value != "default" {
            package.release(value)?;
        }
        fs::create_dir_all(&self.packages)?;
        let _lock = lock_file(&self.packages.join(".targets.lock"))?;
        let mut targets = self.targets()?;
        if value == "default" {
            targets.remove(&package.folder);
        } else {
            targets.insert(package.folder.clone(), value.to_owned());
        }
        let scratch = Scratch::new(&self.packages, "target")?;
        let temp = scratch.0.join("targets.json");
        fs::write(&temp, serde_json::to_vec_pretty(&targets)?)?;
        atomic_copy(&temp, &self.packages.join("targets.json"))
    }

    pub fn game_directory(&self) -> Result<PathBuf> {
        #[cfg(windows)]
        let folder = self.game.as_path();
        #[cfg(target_os = "macos")]
        let folder = if self
            .game
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("valheim.app"))
        {
            self.game
                .parent()
                .ok_or("Choose the folder containing Valheim.app")?
        } else {
            self.game.as_path()
        };
        let game = fs::canonicalize(folder).map_err(|error| {
            format!(
                "Could not open Valheim folder {}: {error}",
                self.game.display()
            )
        })?;
        #[cfg(windows)]
        if !game.join("valheim.exe").is_file() {
            return Err(format!("valheim.exe was not found in {}", self.game.display()).into());
        }
        #[cfg(target_os = "macos")]
        if macos::game_executable(&game).is_none() {
            return Err(
                format!("The Steam Valheim app was not found in {}", game.display()).into(),
            );
        }
        Ok(game)
    }

    pub fn open_backups(&self) -> Result<()> {
        let backups = self.packages.join("backups");
        fs::create_dir_all(&backups)?;
        #[cfg(windows)]
        let opener = PathBuf::from(
            env::var_os("SystemRoot").ok_or("Windows system directory was not found")?,
        )
        .join("explorer.exe");
        #[cfg(target_os = "macos")]
        let opener = "/usr/bin/open";
        std::process::Command::new(opener).arg(&backups).spawn()?;
        Ok(())
    }

    pub fn snapshot(&self, refresh: bool) -> Result<serde_json::Value> {
        let profile = catalog::profile(refresh)?;
        let targets = self.targets()?;
        let game = self.game_directory();
        let folder_error = game.as_ref().err().map(|e| e.to_string());
        let game = game.ok();
        let log = game
            .as_ref()
            .and_then(|dir| fs::read_to_string(dir.join("BepInEx/LogOutput.log")).ok());
        let mut rows = Vec::new();
        for p in &profile.mods {
            let target = targets.get(&p.folder);
            let installed = if let Some(dir) = &game {
                crate::versions::installed_version(dir, &p.folder, &p.name, log.as_deref())
                    .unwrap_or_else(|| {
                        if package_installed(dir, p) {
                            "Installed (version unknown)".into()
                        } else {
                            "Not installed".into()
                        }
                    })
            } else {
                "Unchecked".to_owned()
            };
            rows.push(json!({
                "key":p.folder, "name":p.name, "owner":p.owner, "installed":installed,
                "default":p.version, "target":target.unwrap_or(&p.version), "custom":target.is_some(),
                "versions":p.releases, "error":p.error
            }));
        }
        Ok(
            json!({"rows":rows, "warning":profile.warning, "folderError":folder_error,
            "loader":game.as_deref().is_some_and(loader_present)}),
        )
    }

    pub fn check(&self) -> Result<()> {
        self.game_directory()?;
        let snapshot = self.snapshot(true)?;
        if let Some(warning) = snapshot["warning"].as_str() {
            println!("{warning}");
        }
        println!(
            "BepInEx files: {}",
            if snapshot["loader"] == true {
                "present"
            } else {
                "missing"
            }
        );
        for row in snapshot["rows"].as_array().unwrap() {
            println!(
                "{}: installed {}; target {}; default {}; latest {}",
                row["name"].as_str().unwrap(),
                row["installed"].as_str().unwrap(),
                row["target"].as_str().unwrap(),
                row["default"].as_str().unwrap(),
                row["versions"][0]["version_number"]
                    .as_str()
                    .unwrap_or("unavailable")
            );
        }
        Ok(())
    }

    pub fn install(&self, selection: Option<&str>, report: &mut dyn FnMut(String)) -> Result<()> {
        let game = self.game_directory()?;
        let profile = catalog::profile(false)?;
        if let Some(warning) = profile.warning.as_ref() {
            report(warning.clone());
        }
        let overrides = self.targets()?;
        let packages = match selection {
            Some(folder) => vec![profile.package(folder)?],
            None => profile.mods.iter().collect(),
        };
        ensure_game_closed()?;
        let _lock = lock_file(&game.join(".railang-install.lock"))?;
        fs::create_dir_all(&self.packages)?;
        let scratch = Scratch::new(&self.packages, "staging")?;
        let mut files = BTreeMap::new();
        let mut targets = BTreeMap::new();
        let count = packages.len();
        for (index, p) in packages.into_iter().enumerate() {
            let target = overrides.get(&p.folder).unwrap_or(&p.version);
            report(format!(
                "Downloading {} {target} ({} of {count})",
                p.name,
                index + 1
            ));
            let archive = scratch.0.join("download");
            let hash = download(p, target, &archive)?;
            let before = targets.clone();
            stage_archive(&archive, &scratch.0, &game, p, &mut files, &mut targets)?;
            fs::remove_file(&archive)?;
            let added = targets
                .iter()
                .filter(|(key, _)| !before.contains_key(*key))
                .map(|(key, path)| (key.clone(), path.clone()))
                .collect();
            stage_receipt(&game, &scratch.0, p, target, &hash, &added, &mut files)?;
        }
        plan_duplicate_removals(&game, &targets, &mut files)?;
        let changed: Vec<_> = files.into_values().collect();
        if changed.is_empty() {
            report("The available files are already in place.".into());
        } else {
            ensure_game_closed()?;
            let backup = install_files(&game, &self.packages, &changed)?;
            let removed = changed.iter().filter(|file| file.remove).count();
            report(format!(
                "Installed {} new or updated files.",
                changed.len() - removed
            ));
            if removed > 0 {
                report(format!(
                    "Moved {removed} conflicting plugin DLL(s) to the installation backup."
                ));
            }
            report(format!(
                "Installation record and any replaced files: {}",
                backup.display()
            ));
        }
        report(
            if selection.is_some() {
                "Selected mod installed."
            } else {
                "All target versions installed."
            }
            .into(),
        );
        Ok(())
    }
}

fn download(p: &Package, target: &str, destination: &Path) -> Result<String> {
    // Only construct URLs from the compiled package identity and validated version.
    let alternate = if target == p.version {
        None
    } else {
        Some(p.release(target)?)
    };
    let output = curl()
        .args([
            "--fail",
            "--location",
            "--silent",
            "--show-error",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--retry",
            "2",
            "--retry-delay",
            "1",
            "--max-time",
            "240",
            "--max-filesize",
            "1073741824",
            "--output",
        ])
        .arg(destination)
        .arg(p.download_url(target))
        .output()?;
    if !output.status.success() {
        return Err(format!(
            "Download failed for {} {target}. {}",
            p.name,
            String::from_utf8_lossy(&output.stderr).trim()
        )
        .into());
    }
    let hash = sha256(destination)?;
    if let Some(release) = alternate {
        // Thunderstore's per-package listing supplies size and identity, not a SHA-256.
        if fs::metadata(destination)?.len() != release.file_size {
            return Err(format!("Unexpected download size for {} {target}", p.name).into());
        }
        verify_manifest(destination, p, target)?;
    } else if !hash.eq_ignore_ascii_case(&p.sha256) {
        return Err(format!(
            "SHA-256 mismatch for {} {target}. No game files were changed.",
            p.name
        )
        .into());
    }
    Ok(hash)
}

fn verify_manifest(path: &Path, p: &Package, target: &str) -> Result<()> {
    use std::io::Read;
    let mut archive = ZipArchive::new(File::open(path)?)?;
    let mut data = Vec::new();
    archive
        .by_name("manifest.json")?
        .take(1024 * 1024)
        .read_to_end(&mut data)?;
    let manifest: serde_json::Value =
        serde_json::from_slice(data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&data))?;
    if manifest["name"] != p.package || manifest["version_number"] != target {
        return Err(format!("Thunderstore manifest did not match {} {target}", p.name).into());
    }
    Ok(())
}

fn stage_receipt(
    game: &Path,
    stage: &Path,
    package: &Package,
    version: &str,
    hash: &str,
    targets: &BTreeMap<String, PathBuf>,
    files: &mut BTreeMap<String, PlannedFile>,
) -> Result<()> {
    let relative = if package.layout.as_deref() == Some("loader") {
        PathBuf::from("BepInEx/core/.railang-receipt.json")
    } else {
        PathBuf::from("BepInEx/plugins")
            .join(&package.folder)
            .join(".railang-receipt.json")
    };
    let key = path_key(&relative);
    if targets.contains_key(&key) {
        return Err("Archive contains the reserved installation receipt".into());
    }
    let mut receipt_files = Vec::new();
    for (path, relative) in targets.iter().filter(|(path, _)| {
        path.ends_with(".dll") || cfg!(target_os = "macos") && path.ends_with(".dylib")
    }) {
        let actual = match files.get(path) {
            Some(file) => file.staged.clone(),
            None => checked_target(game, relative)?,
        };
        receipt_files.push(serde_json::json!({ "path": relative, "sha256": sha256(&actual)? }));
    }
    if receipt_files.is_empty() {
        return Err("Package has no DLLs to record".into());
    }
    let target = checked_target(game, &relative)?;
    let existing = metadata_without_links(&target)?;
    if existing.as_ref().is_some_and(|info| !info.is_file()) {
        return Err(format!("Expected a file at {}", target.display()).into());
    }
    if existing.is_some() {
        let prior: serde_json::Value =
            serde_json::from_slice(&fs::read(&target)?).unwrap_or_default();
        if prior["version"] == version
            && version != package.version
            && prior["archiveSha256"]
                .as_str()
                .is_some_and(|old| !old.eq_ignore_ascii_case(hash))
        {
            return Err(format!(
                "The download for {} {version} has changed since its previous installation.",
                package.name
            )
            .into());
        }
        if package.layout.is_none() && prior["version"] != version {
            plan_obsolete_plugins(game, &package.folder, &prior, targets, files)?;
        }
    }
    let staged = stage.join(format!("file-{}", files.len()));
    fs::write(
        &staged,
        serde_json::to_vec_pretty(&serde_json::json!({
            "version": version, "archiveSha256": hash, "files": receipt_files
        }))?,
    )?;
    if existing.is_some() && sha256(&staged)? == sha256(&target)? {
        return Ok(());
    }
    files.insert(
        key,
        PlannedFile {
            relative,
            staged,
            existed: existing.is_some(),
            remove: false,
        },
    );
    Ok(())
}

#[cfg(windows)]
fn default_game() -> PathBuf {
    let mut candidates = vec![PathBuf::from(r"D:\SteamLibrary\steamapps\common\Valheim")];
    if let Some(program_files) = env::var_os("ProgramFiles(x86)") {
        candidates.push(PathBuf::from(program_files).join(r"Steam\steamapps\common\Valheim"));
    }
    candidates
        .iter()
        .find(|path| path.join("valheim.exe").is_file())
        .unwrap_or(&candidates[0])
        .clone()
}

#[cfg(target_os = "macos")]
use macos::{default_game, ensure_game_closed};

pub(crate) fn loader_present(game: &Path) -> bool {
    REQUIRED_LOADER_FILES
        .iter()
        .all(|name| game.join(name).is_file())
}

fn lock_file(path: &Path) -> Result<File> {
    metadata_without_links(path)?;
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(windows)]
    options.share_mode(0);
    let file = options
        .open(path)
        .map_err(|error| format!("Could not lock {}: {error}", path.display()))?;
    #[cfg(target_os = "macos")]
    file.try_lock()
        .map_err(|error| format!("Could not lock {}: {error}", path.display()))?;
    Ok(file)
}

fn package_installed(game: &Path, package: &Package) -> bool {
    if package.layout.as_deref() == Some("loader") {
        return loader_present(game);
    }
    fn contains_dll(directory: &Path) -> bool {
        let Ok(entries) = fs::read_dir(directory) else {
            return false;
        };
        entries.flatten().any(|entry| {
            let Ok(info) = fs::symlink_metadata(entry.path()) else {
                return false;
            };
            if is_link(&info) {
                return false;
            }
            if info.is_dir() {
                return contains_dll(&entry.path());
            }
            info.is_file()
                && entry
                    .path()
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("dll"))
        })
    }
    contains_dll(&game.join("BepInEx/plugins").join(&package.folder))
}

#[cfg(windows)]
fn ensure_game_closed() -> Result<()> {
    let output = windows_tool("tasklist.exe")
        .args(["/FO", "CSV", "/NH"])
        .output()?;
    if !output.status.success() {
        return Err("Windows could not check whether Valheim is running".into());
    }
    let list = String::from_utf8_lossy(&output.stdout).to_ascii_lowercase();
    if list
        .lines()
        .any(|line| line.starts_with("\"valheim.exe\","))
    {
        return Err("Close Valheim before installing mods".into());
    }
    Ok(())
}

fn validate_component(value: &str) -> Result<()> {
    let stem = value.split('.').next().unwrap_or("").to_ascii_uppercase();
    let device = matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || (stem.starts_with("COM") || stem.starts_with("LPT"))
        && stem.chars().count() == 4
        && stem
            .chars()
            .last()
            .is_some_and(|char| char.is_ascii_digit() || "¹²³".contains(char));
    if value.is_empty()
        || value.ends_with(['.', ' '])
        || device
        || value
            .chars()
            .any(|char| char.is_control() || "<>:\"/\\|?*".contains(char))
    {
        return Err(format!("Unsafe archive path component: {value:?}").into());
    }
    Ok(())
}

fn archive_components(name: &str) -> Result<Vec<&str>> {
    let parts: Vec<_> = name
        .trim_end_matches(['/', '\\'])
        .split(['/', '\\'])
        .collect();
    for part in &parts {
        validate_component(part)?;
    }
    Ok(parts)
}

fn archive_directory(name: &str) -> bool {
    name.ends_with(['/', '\\'])
}

fn destination(parts: &[&str], package: &Package) -> Option<PathBuf> {
    let bepinex = parts
        .iter()
        .position(|part| part.eq_ignore_ascii_case("BepInEx"));
    if package.layout.as_deref() == Some("loader") {
        if let Some(index) = bepinex {
            let payload = &parts[index..];
            if payload.len() >= 3
                && ["config", "core", "patchers", "plugins"]
                    .iter()
                    .any(|area| payload[1].eq_ignore_ascii_case(area))
            {
                return Some(payload.iter().collect());
            }
            return None;
        }
        return LOADER_FILES.iter().find_map(|allowed| {
            let path: Vec<_> = allowed.split('/').collect();
            let suffix = parts.get(parts.len().checked_sub(path.len())?..)?;
            suffix
                .iter()
                .zip(path)
                .all(|(a, b)| a.eq_ignore_ascii_case(b))
                .then(|| PathBuf::from(allowed))
        });
    }
    let filename = parts.last()?;
    if [
        "manifest.json",
        "icon.png",
        "README.md",
        "CHANGELOG.md",
        "LICENSE.md",
        "LICENSE",
    ]
    .iter()
    .any(|metadata| filename.eq_ignore_ascii_case(metadata))
    {
        return None;
    }
    let payload = bepinex.map_or_else(
        || {
            if parts.len() >= 2
                && parts[0].eq_ignore_ascii_case(&package.folder)
                && ["plugins", "config", "patchers"]
                    .iter()
                    .any(|area| parts[1].eq_ignore_ascii_case(area))
            {
                &parts[1..]
            } else {
                parts
            }
        },
        |index| &parts[index + 1..],
    );
    let (area, relative) = match payload {
        [level, contents @ ..] if level.eq_ignore_ascii_case("plugins") => ("plugins", contents),
        [level, contents @ ..] if level.eq_ignore_ascii_case("config") => ("config", contents),
        [level, contents @ ..] if level.eq_ignore_ascii_case("patchers") => ("patchers", contents),
        _ if bepinex.is_some() => return None,
        _ => ("plugins", payload),
    };
    let relative = if area == "plugins"
        && relative.len() >= 2
        && relative[0].eq_ignore_ascii_case(&package.folder)
    {
        &relative[1..]
    } else {
        relative
    };
    if relative.is_empty() {
        return None;
    }
    let mut path = PathBuf::from("BepInEx").join(area);
    if area == "plugins" {
        path.push(&package.folder);
    }
    path.extend(relative);
    Some(path)
}

fn path_key(relative: &Path) -> String {
    relative
        .to_string_lossy()
        .replace('\\', "/")
        .to_ascii_lowercase()
}

fn stage_archive(
    path: &Path,
    stage: &Path,
    game: &Path,
    package: &Package,
    files: &mut BTreeMap<String, PlannedFile>,
    targets: &mut BTreeMap<String, PathBuf>,
) -> Result<()> {
    let mut archive = ZipArchive::new(File::open(path)?)
        .map_err(|error| format!("Could not read {}: {error}", path.display()))?;
    let mut total = 0_u64;
    let mut has_plugin = false;
    let mut loader_files = HashSet::new();
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index)?;
        if archive_directory(entry.name()) {
            continue;
        }
        if entry.is_symlink() {
            return Err(format!("ZIP contains a link: {}", entry.name()).into());
        }
        let parts = archive_components(entry.name())?;
        let Some(relative) = destination(&parts, package) else {
            continue;
        };
        let key = path_key(&relative);
        has_plugin |= relative.starts_with("BepInEx/plugins") && key.ends_with(".dll");
        if targets.insert(key.clone(), relative.clone()).is_some() {
            return Err(format!("Multiple ZIP entries target {}", relative.display()).into());
        }
        if let Some(required) = REQUIRED_LOADER_FILES
            .iter()
            .find(|name| Path::new(name) == relative)
        {
            loader_files.insert(*required);
        }
        total = total.checked_add(entry.size()).ok_or("ZIP size overflow")?;
        if total > MAX_ARCHIVE_BYTES {
            return Err(format!("Expanded size limit exceeded for {}", path.display()).into());
        }
        let target = checked_target(game, &relative)?;
        let existing = metadata_without_links(&target)?;
        if let Some(metadata) = &existing {
            if !metadata.is_file() {
                return Err(format!("Expected a file at {}", target.display()).into());
            }
            if relative.starts_with("BepInEx/config")
                || relative == Path::new("doorstop_config.ini")
            {
                continue;
            }
        }
        if relative.starts_with("BepInEx/plugins") && key.ends_with(".dll") {
            let filename = relative.file_name().unwrap_or_default().to_string_lossy();
            if targets.keys().any(|other| {
                other != &key
                    && other.starts_with("bepinex/plugins/")
                    && other
                        .rsplit('/')
                        .next()
                        .is_some_and(|part| part.eq_ignore_ascii_case(&filename))
            }) {
                return Err(format!("Multiple packages contain plugin DLL {filename}").into());
            }
        }
        let staged = stage.join(format!("file-{}", files.len()));
        let copied = {
            let mut output = File::create(&staged)?;
            let size = entry.size();
            let copied = io::copy(&mut io::Read::take(&mut entry, size + 1), &mut output)?;
            if copied != size {
                return Err(format!("Invalid unpacked size for {}", relative.display()).into());
            }
            copied
        };
        #[cfg(windows)]
        let permissions_match = true;
        #[cfg(target_os = "macos")]
        let permissions_match = if relative == Path::new(macos::LOADER_SCRIPT) {
            fs::set_permissions(&staged, fs::Permissions::from_mode(0o755))?;
            existing
                .as_ref()
                .is_some_and(|info| info.permissions().mode() & 0o100 != 0)
        } else {
            true
        };
        if let Some(metadata) = &existing {
            if permissions_match && metadata.len() == copied && sha256(&staged)? == sha256(&target)?
            {
                continue;
            }
        }
        files.insert(
            key,
            PlannedFile {
                relative,
                staged,
                existed: existing.is_some(),
                remove: false,
            },
        );
    }
    let loader = package.layout.as_deref() == Some("loader");
    if (loader
        && REQUIRED_LOADER_FILES
            .iter()
            .any(|file| !loader_files.contains(file)))
        || (!loader && !has_plugin)
    {
        return Err(format!(
            "{} does not contain the expected Valheim mod files",
            path.display()
        )
        .into());
    }
    Ok(())
}

// Some releases add or retire helper DLLs. Only retire a file owned by the
// previous receipt, in this mod's own directory, with its original contents.
fn plan_obsolete_plugins(
    game: &Path,
    folder: &str,
    previous: &serde_json::Value,
    targets: &BTreeMap<String, PathBuf>,
    files: &mut BTreeMap<String, PlannedFile>,
) -> Result<()> {
    let root = PathBuf::from("BepInEx/plugins").join(folder);
    for item in previous["files"].as_array().into_iter().flatten() {
        let (Some(path), Some(hash)) = (item["path"].as_str(), item["sha256"].as_str()) else {
            continue;
        };
        let Ok(parts) = archive_components(path) else {
            continue;
        };
        let relative = parts.iter().collect::<PathBuf>();
        let key = path_key(&relative);
        if !relative.starts_with(&root) || !key.ends_with(".dll") || targets.contains_key(&key) {
            continue;
        }
        let source = checked_target(game, &relative)?;
        if source.is_file() && sha256(&source)?.eq_ignore_ascii_case(hash) {
            files.insert(
                key,
                PlannedFile {
                    relative,
                    staged: PathBuf::new(),
                    existed: true,
                    remove: true,
                },
            );
        }
    }
    Ok(())
}

// Move conflicting plugin DLLs into the ordinary installation backup. Other files
// in the original package directory (including user data) are left untouched.
fn plan_duplicate_removals(
    game: &Path,
    targets: &BTreeMap<String, PathBuf>,
    files: &mut BTreeMap<String, PlannedFile>,
) -> Result<()> {
    let mut names = BTreeMap::new();
    for key in targets.keys() {
        if key.starts_with("bepinex/plugins/") && key.ends_with(".dll") {
            let name = key.rsplit('/').next().unwrap_or_default();
            if names.insert(name.to_owned(), key).is_some() {
                return Err(format!("Multiple packages contain plugin DLL {name}").into());
            }
        }
    }
    fn visit(
        game: &Path,
        directory: &Path,
        names: &BTreeMap<String, &String>,
        files: &mut BTreeMap<String, PlannedFile>,
    ) -> Result<()> {
        if metadata_without_links(directory)?.is_none() {
            return Ok(());
        }
        for entry in fs::read_dir(directory)? {
            let entry = entry?;
            let info = fs::symlink_metadata(entry.path())?;
            if is_link(&info) {
                continue;
            }
            if info.is_dir() {
                visit(game, &entry.path(), names, files)?;
            } else if info.is_file() {
                let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
                if let Some(target) = names.get(&name) {
                    let relative = entry.path().strip_prefix(game)?.to_path_buf();
                    let key = path_key(&relative);
                    if key.as_str() != target.as_str() {
                        checked_target(game, &relative)?;
                        files.insert(
                            key,
                            PlannedFile {
                                relative,
                                staged: PathBuf::new(),
                                existed: true,
                                remove: true,
                            },
                        );
                    }
                }
            }
        }
        Ok(())
    }
    visit(game, &game.join("BepInEx/plugins"), &names, files)
}

fn checked_target(game: &Path, relative: &Path) -> Result<PathBuf> {
    let mut path = game.to_owned();
    let mut components = relative.components().peekable();
    while let Some(component) = components.next() {
        path.push(component);
        if let Some(metadata) = metadata_without_links(&path)? {
            if components.peek().is_some() && !metadata.is_dir() {
                return Err(format!("Expected a directory at {}", path.display()).into());
            }
        }
    }
    Ok(path)
}

pub(crate) fn is_link(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    return metadata.file_attributes() & 0x400 != 0;
    #[cfg(target_os = "macos")]
    metadata.file_type().is_symlink()
}

fn metadata_without_links(path: &Path) -> Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if is_link(&metadata) => Err(format!(
            "The installation path contains a symbolic link or reparse point: {}",
            path.display()
        )
        .into()),
        Ok(metadata) => Ok(Some(metadata)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn install_files(game: &Path, packages: &Path, files: &[PlannedFile]) -> Result<PathBuf> {
    let backups = packages.join("backups");
    fs::create_dir_all(&backups)?;
    let backup = backups.join(unique_stamp());
    fs::create_dir(&backup)?;
    let mut record = File::create(backup.join("changes.txt"))?;
    for file in files {
        let source = checked_target(game, &file.relative)?;
        if metadata_without_links(&source)?.is_some() != file.existed {
            return Err(format!(
                "{} changed during preparation. Run the installer again.",
                source.display()
            )
            .into());
        }
        if file.existed {
            let saved = backup.join(&file.relative);
            fs::create_dir_all(saved.parent().ok_or("Missing backup directory")?)?;
            fs::copy(&source, saved)?;
        }
        writeln!(
            record,
            "{} {}",
            if file.remove {
                "removed"
            } else if file.existed {
                "backup"
            } else {
                "new"
            },
            file.relative.display()
        )?;
    }
    record.sync_all()?;
    let mut applied: Vec<&PlannedFile> = Vec::new();
    for file in files {
        let result = checked_target(game, &file.relative).and_then(|path| {
            if file.remove {
                Ok(fs::remove_file(path)?)
            } else {
                atomic_copy(&file.staged, &path)
            }
        });
        if let Err(error) = result {
            let mut rollback_errors = Vec::new();
            for previous in applied.into_iter().rev() {
                let restored = checked_target(game, &previous.relative).and_then(|destination| {
                    if previous.existed {
                        atomic_copy(&backup.join(&previous.relative), &destination)
                    } else {
                        Ok(fs::remove_file(destination)?)
                    }
                });
                if let Err(error) = restored {
                    rollback_errors.push(error.to_string());
                }
            }
            if rollback_errors.is_empty() {
                return Err(format!(
                    "Install failed for {}: {error}. Earlier file changes were rolled back.",
                    file.relative.display()
                )
                .into());
            }
            return Err(format!(
                "Install failed for {}: {error}. Rollback also reported {}. Backups: {}",
                file.relative.display(),
                rollback_errors.join(" / "),
                backup.display()
            )
            .into());
        }
        applied.push(file);
    }
    Ok(backup)
}

fn atomic_copy(source: &Path, target: &Path) -> Result<()> {
    let parent = target.parent().ok_or("Missing target directory")?;
    fs::create_dir_all(parent)?;
    let temporary = parent.join(format!(".railang-{}.tmp", unique_stamp()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)?;
    let written = (|| -> Result<()> {
        let mut input = File::open(source)?;
        io::copy(&mut input, &mut file)?;
        #[cfg(target_os = "macos")]
        file.set_permissions(input.metadata()?.permissions())?;
        file.sync_all()?;
        Ok(())
    })();
    drop(file);
    let result = written.and_then(|()| Ok(fs::rename(&temporary, target)?));
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

pub(crate) fn unique_stamp() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!("{}-{nanos}", std::process::id())
}

pub(crate) fn sha256(path: &Path) -> Result<String> {
    let mut hasher = Sha256::new();
    io::copy(&mut File::open(path)?, &mut hasher)?;
    Ok(format!("{:x}", hasher.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn target_changes_are_persistent_and_independent() {
        let scratch = Scratch::new(&std::env::temp_dir(), "railang-targets").unwrap();
        let app = Installer {
            game: scratch.0.join("game"),
            packages: scratch.0.join("packages"),
        };
        let mut profile: catalog::Profile =
            serde_json::from_str(include_str!("../profile.json")).unwrap();
        for p in &mut profile.mods {
            p.releases =
                serde_json::from_value(json!([{"version_number":"1.0.5","description":"test",
                "date_created":"2026-01-01","file_size":10,"dependencies":[],"is_active":true}]))
                .unwrap();
        }
        let a = profile.package("Jotunn").unwrap();
        let b = profile.package("ValheimRAFT").unwrap();
        app.save_target(a, "1.0.5").unwrap();
        app.save_target(b, "1.0.5").unwrap();
        assert!(app.save_target(a, "9.9.9").is_err());
        assert!(app.save_target(b, "../file").is_err());
        assert_eq!(app.targets().unwrap().len(), 2);
        app.save_target(a, "default").unwrap();
        assert_eq!(
            app.targets().unwrap(),
            BTreeMap::from([(b.folder.clone(), "1.0.5".into())])
        );
        assert!(!app.game.exists());
    }

    #[test]
    fn obsolete_dll_cleanup_only_matches_unchanged_files_owned_by_the_mod() {
        let scratch = Scratch::new(&std::env::temp_dir(), "railang-prior").unwrap();
        let game = &scratch.0;
        let old = "BepInEx/plugins/One/Old.dll";
        let keep = "BepInEx/plugins/One/StillNeeded.dll";
        let changed = "BepInEx/plugins/One/Edited.dll";
        let other = "BepInEx/plugins/Two/Other.dll";
        let config = "BepInEx/plugins/One/User.cfg";
        let paths = [old, keep, changed, other, config];
        for path in paths {
            fs::create_dir_all(game.join(path).parent().unwrap()).unwrap();
            fs::write(game.join(path), b"original").unwrap();
        }
        let hash = sha256(&game.join(old)).unwrap();
        fs::write(game.join(changed), b"custom").unwrap();
        let prior = json!({"files":paths.into_iter().chain(["BepInEx/plugins/One/../Two/Other.dll"])
            .map(|path|json!({"path":path,"sha256":hash})).collect::<Vec<_>>()});
        let targets = BTreeMap::from([(path_key(Path::new(keep)), PathBuf::from(keep))]);
        let mut files = BTreeMap::new();
        plan_obsolete_plugins(game, "One", &prior, &targets, &mut files).unwrap();
        assert_eq!(files.len(), 1);
        assert!(files[&path_key(Path::new(old))].remove);
    }

    #[test]
    fn alternate_download_must_match_the_expected_mod_and_version() {
        let scratch = Scratch::new(&std::env::temp_dir(), "railang-manifest").unwrap();
        let path = scratch.0.join("download");
        let mut data = zip::ZipWriter::new(File::create(&path).unwrap());
        data.start_file("manifest.json", zip::write::SimpleFileOptions::default())
            .unwrap();
        data.write_all(b"\xef\xbb\xbf{\"name\":\"Jotunn\",\"version_number\":\"2.4.5\"}")
            .unwrap();
        data.finish().unwrap();
        let profile: catalog::Profile =
            serde_json::from_str(include_str!("../profile.json")).unwrap();
        let p = profile.package("Jotunn").unwrap();
        assert!(verify_manifest(&path, p, "2.4.5").is_ok());
        assert!(verify_manifest(&path, p, "3.0.0").is_err());
        assert!(verify_manifest(&path, profile.package("ValheimRAFT").unwrap(), "2.4.5").is_err());
    }

    #[test]
    fn duplicate_plugin_is_backed_up_and_removed_even_if_target_is_unchanged() {
        let scratch = Scratch::new(&std::env::temp_dir(), "railang-duplicate-test").unwrap();
        let game = scratch.0.join("game");
        let packages = scratch.0.join("packages");
        let target = PathBuf::from("BepInEx/plugins/WackyEpicMMOSystem/EpicMMOSystem.dll");
        let old = PathBuf::from("BepInEx/plugins/WackyMole-WackyEpicMMOSystem/EpicMMOSystem.dll");
        fs::create_dir_all(game.join(target.parent().unwrap())).unwrap();
        fs::create_dir_all(game.join(old.parent().unwrap())).unwrap();
        fs::write(game.join(&target), b"managed").unwrap();
        fs::write(game.join(&old), b"old").unwrap();
        fs::write(
            game.join(old.parent().unwrap()).join("settings.json"),
            b"settings",
        )
        .unwrap();
        let targets = BTreeMap::from([(path_key(&target), target.clone())]);
        let mut files = BTreeMap::new();
        plan_duplicate_removals(&game, &targets, &mut files).unwrap();
        let changes: Vec<_> = files.into_values().collect();
        assert_eq!(changes.len(), 1);
        let backup = install_files(&game, &packages, &changes).unwrap();
        assert!(!game.join(&old).exists());
        assert_eq!(fs::read(backup.join(&old)).unwrap(), b"old");
        assert_eq!(fs::read(game.join(&target)).unwrap(), b"managed");
        assert!(
            game.join(old.parent().unwrap())
                .join("settings.json")
                .exists()
        );
        let mut again = BTreeMap::new();
        plan_duplicate_removals(&game, &targets, &mut again).unwrap();
        assert!(again.is_empty());
    }

    #[test]
    fn duplicate_removal_is_rolled_back_if_install_fails() {
        let scratch = Scratch::new(&std::env::temp_dir(), "railang-rollback-test").unwrap();
        let game = scratch.0.join("game");
        let old = PathBuf::from("BepInEx/plugins/old/mod.dll");
        fs::create_dir_all(game.join(old.parent().unwrap())).unwrap();
        fs::write(game.join(&old), b"old").unwrap();
        let changes = vec![
            PlannedFile {
                relative: old.clone(),
                staged: PathBuf::new(),
                existed: true,
                remove: true,
            },
            PlannedFile {
                relative: PathBuf::from("BepInEx/plugins/new/mod.dll"),
                staged: scratch.0.join("missing"),
                existed: false,
                remove: false,
            },
        ];
        assert!(install_files(&game, &scratch.0.join("packages"), &changes).is_err());
        assert_eq!(fs::read(game.join(old)).unwrap(), b"old");
    }

    #[test]
    fn blocks_escaping_paths_and_windows_device_names() {
        for name in [
            "../bad.dll",
            "BepInEx\\..\\bad.dll",
            "C:/bad.dll",
            "//bad.dll",
            "Plugins/CON.dll",
            "Plugins/file.dll:stream",
            "Plugins/bad. /a",
        ] {
            assert!(archive_components(name).is_err(), "{name}");
        }
        assert_eq!(
            archive_components(r"BepInEx\plugins\good.dll").unwrap(),
            ["BepInEx", "plugins", "good.dll"]
        );
        assert!(archive_directory(r"BepInEx\plugins\"));
        assert!(archive_directory("plugins/"));
        assert!(!archive_directory(r"BepInEx\plugins\good.dll"));
    }

    #[test]
    fn maps_the_real_package_layouts_into_bepinex() {
        let profile: catalog::Profile =
            serde_json::from_str(include_str!("../profile.json")).unwrap();
        let captain = profile.package("CaptainSkillTree").unwrap();
        let epic = profile.package("EpicLoot").unwrap();
        let loader = profile.package("BepInExPack_Valheim").unwrap();
        assert_eq!(
            destination(&["CaptainSkillTree.dll"], captain).unwrap(),
            PathBuf::from("BepInEx/plugins/CaptainSkillTree/CaptainSkillTree.dll")
        );
        assert_eq!(
            destination(&["plugins", "EpicLoot.dll"], epic).unwrap(),
            PathBuf::from("BepInEx/plugins/EpicLoot/EpicLoot.dll")
        );
        assert_eq!(
            destination(
                &["BepInExPack_Valheim", "BepInEx", "core", "BepInEx.dll"],
                loader
            )
            .unwrap(),
            PathBuf::from("BepInEx/core/BepInEx.dll")
        );
        #[cfg(windows)]
        assert_eq!(
            destination(&["BepInExPack_Valheim", "winhttp.dll"], loader).unwrap(),
            PathBuf::from("winhttp.dll")
        );
        assert!(destination(&["BepInExPack_Valheim", "valheim.exe"], loader).is_none());
        for (folder, archive_path, expected) in [
            (
                "BetterArchery",
                "BetterArchery/plugins/BetterArchery.dll",
                "BepInEx/plugins/BetterArchery/BetterArchery.dll",
            ),
            (
                "BetterArchery",
                "BetterArchery/plugins/SFX/exhale.wav",
                "BepInEx/plugins/BetterArchery/SFX/exhale.wav",
            ),
            (
                "XPortal",
                "plugins/XPortal/XPortal.dll",
                "BepInEx/plugins/XPortal/XPortal.dll",
            ),
            (
                "XPortal",
                "plugins/XPortal/translations/en.json",
                "BepInEx/plugins/XPortal/translations/en.json",
            ),
            (
                "Jotunn",
                "plugins/Jotunn.dll",
                "BepInEx/plugins/Jotunn/Jotunn.dll",
            ),
            (
                "ValheimRAFT",
                r"plugins\ValheimRAFT.dll",
                "BepInEx/plugins/ValheimRAFT/ValheimRAFT.dll",
            ),
        ] {
            let package = profile.package(folder).unwrap();
            let parts = archive_components(archive_path).unwrap();
            assert_eq!(
                destination(&parts, package).unwrap(),
                PathBuf::from(expected)
            );
        }
    }
}
