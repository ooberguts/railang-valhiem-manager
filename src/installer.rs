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

use serde::Deserialize;
use sha2::{Digest, Sha256};
use zip::ZipArchive;

use crate::curl;
#[cfg(target_os = "macos")]
use crate::macos;
#[cfg(windows)]
use crate::windows_tool;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const EMBEDDED_PROFILE: &str = include_str!("../profile.json");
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
    pub base: PathBuf,
    pub packages: PathBuf,
    pub profile: PathBuf,
    pub offline: bool,
}

pub struct Snapshot {
    pub base: String,
    pub loader_present: bool,
    pub rows: Vec<PackageRow>,
}

pub struct PackageRow {
    pub key: String,
    pub name: String,
    pub installed: String,
    pub target: String,
    pub source: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    base_archive: String,
    #[serde(default)]
    base_packages: Vec<Package>,
    mods: Vec<Package>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Package {
    name: String,
    folder: String,
    archive: String,
    url: Option<String>,
    sha256: Option<String>,
    #[serde(default)]
    layout: Option<String>,
    standalone_dll: Option<String>,
}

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
            base: PathBuf::new(),
            packages: app.join("packages"),
            profile: app.join("profile.local.json"),
            offline: false,
        })
    }

    fn read_profile(&self) -> Result<Profile> {
        let profile: Profile = match fs::read_to_string(&self.profile) {
            Ok(content) => serde_json::from_str(&content)?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                if self.profile != Self::defaults()?.profile {
                    return Err(format!("Profile not found: {}", self.profile.display()).into());
                }
                serde_json::from_str(EMBEDDED_PROFILE)?
            }
            Err(error) => return Err(error.into()),
        };
        validate_component(&profile.base_archive)?;
        let mut folders = HashSet::new();
        let mut archives = HashSet::new();
        for package in profile.base_packages.iter().chain(&profile.mods) {
            validate_component(&package.folder)?;
            validate_component(&package.archive)?;
            if let Some(dll) = &package.standalone_dll {
                validate_component(dll)?;
                if !dll.to_ascii_lowercase().ends_with(".dll") || package.sha256.is_none() {
                    return Err(format!(
                        "{} requires a standalone DLL name and SHA-256",
                        package.name
                    )
                    .into());
                }
            }
            if package
                .layout
                .as_deref()
                .is_some_and(|layout| layout != "loader")
            {
                return Err(format!("Unknown package layout for {}", package.name).into());
            }
            if !folders.insert(package.folder.to_ascii_lowercase())
                || !archives.insert(package.archive.to_ascii_lowercase())
            {
                return Err(
                    format!("Duplicate package folder or archive for {}", package.name).into(),
                );
            }
            if let Some(hash) = &package.sha256 {
                if hash.len() != 64 || !hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                    return Err(format!("Invalid SHA-256 for {}", package.name).into());
                }
            }
            if let Some(url) = &package.url {
                if !url.starts_with("https://") || package.sha256.is_none() {
                    return Err(
                        format!("{} requires an HTTPS URL and SHA-256", package.name).into(),
                    );
                }
            }
        }
        Ok(profile)
    }

    fn base_archive(&self, profile: &Profile) -> PathBuf {
        if !self.base.as_os_str().is_empty() {
            return self.base.clone();
        }
        let cached = self.packages.join(&profile.base_archive);
        if cached.is_file() {
            return cached;
        }
        #[cfg(windows)]
        let home = env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .unwrap_or_default();
        #[cfg(target_os = "macos")]
        let home = macos::home();
        home.join("Downloads").join(&profile.base_archive)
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

    pub fn open_packages(&self) -> Result<()> {
        fs::create_dir_all(&self.packages)?;
        #[cfg(windows)]
        let opener = PathBuf::from(
            env::var_os("SystemRoot").ok_or("Windows system directory was not found")?,
        )
        .join("explorer.exe");
        #[cfg(target_os = "macos")]
        let opener = "/usr/bin/open";
        std::process::Command::new(opener)
            .arg(&self.packages)
            .spawn()?;
        Ok(())
    }

    pub fn import_armory_zip(&self, source: &Path) -> Result<()> {
        let profile = self.read_profile()?;
        let armory = profile
            .mods
            .iter()
            .find(|package| package.folder.eq_ignore_ascii_case("FimbulArmory"))
            .ok_or("This mod profile has no Fimbul Armory entry")?;
        let mut archive = ZipArchive::new(File::open(source)?)?;
        let mut contains_plugin = false;
        let mut full_pack = false;
        let mut standalone_size = 0u64;
        let mut armory_entries = Vec::new();
        let mut plugin_folders = HashSet::new();
        for index in 0..archive.len() {
            let entry = archive.by_index(index)?;
            if entry.name().ends_with(['/', '\\']) {
                continue;
            }
            if entry.is_symlink() {
                return Err("The Armory ZIP contains a symbolic link".into());
            }
            let pieces = archive_components(entry.name())?;
            standalone_size = standalone_size
                .checked_add(entry.size())
                .ok_or("ZIP size overflow")?;
            if let Some(index) = pieces
                .iter()
                .position(|part| part.eq_ignore_ascii_case("BepInEx"))
            {
                if pieces
                    .get(index + 1)
                    .is_some_and(|part| part.eq_ignore_ascii_case("core"))
                {
                    full_pack = true;
                }
                if pieces
                    .get(index + 1)
                    .is_some_and(|part| part.eq_ignore_ascii_case("plugins"))
                    && pieces.len() > index + 3
                {
                    plugin_folders.insert(pieces[index + 2].to_ascii_lowercase());
                }
            }
            if pieces
                .last()
                .is_some_and(|part| part.eq_ignore_ascii_case("winhttp.dll"))
            {
                full_pack = true;
            }
            if let Some(path) = armory_subtree(&pieces, &armory.folder) {
                armory_entries.push((index, path));
            }
            contains_plugin |= destination(&pieces, Some(armory)).is_some_and(|path| {
                path.starts_with("BepInEx/plugins")
                    && path
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("dll"))
            });
        }
        full_pack |= plugin_folders.len() > 1 || !armory_entries.is_empty();
        if full_pack && armory_entries.is_empty() {
            return Err("This client ZIP does not contain BepInEx/plugins/FimbulArmory. Ask the server owner for the newer full client ZIP or a standalone FimbulArmory ZIP.".into());
        }
        if !full_pack && !contains_plugin {
            return Err("The Armory ZIP has no BepInEx plugin DLL".into());
        }
        if !full_pack
            && (standalone_size > MAX_ARCHIVE_BYTES
                || fs::metadata(source)?.len() > MAX_ARCHIVE_BYTES)
        {
            return Err("Armory ZIP size limit exceeded".into());
        }
        if full_pack && armory.sha256.is_some() {
            return Err("This profile requires a pinned Armory archive. Import the exact standalone Armory ZIP instead of a full client ZIP.".into());
        }
        if !full_pack {
            verify_hash(source, armory)?;
        }
        fs::create_dir_all(&self.packages)?;
        let target = self.packages.join(&armory.archive);
        let scratch = Scratch::new(&self.packages, "armory-import")?;
        let prepared = scratch.0.join("armory.zip");
        if full_pack {
            let output = File::create(&prepared)?;
            let mut writer = zip::ZipWriter::new(output);
            let mut total = 0u64;
            let mut seen = HashSet::new();
            let mut has_armory_dll = false;
            for (index, path) in armory_entries {
                if !seen.insert(path.to_ascii_lowercase()) {
                    return Err(format!("Duplicate Armory path in client ZIP: {path}").into());
                }
                let mut entry = archive.by_index(index)?;
                total = total.checked_add(entry.size()).ok_or("ZIP size overflow")?;
                if total > MAX_ARCHIVE_BYTES {
                    return Err("Armory ZIP expanded size limit exceeded".into());
                }
                has_armory_dll |= path.to_ascii_lowercase().ends_with(".dll");
                writer.start_file(path, zip::write::SimpleFileOptions::default())?;
                let expected = entry.size();
                if io::copy(&mut io::Read::take(&mut entry, expected + 1), &mut writer)? != expected
                {
                    return Err("Invalid unpacked size in Armory ZIP".into());
                }
            }
            if !has_armory_dll {
                return Err("The client ZIP's FimbulArmory folder has no plugin DLL".into());
            }
            writer.finish()?.sync_all()?;
        } else {
            let mut input = File::open(source)?;
            let mut output = File::create(&prepared)?;
            io::copy(&mut input, &mut output)?;
            output.sync_all()?;
        }
        if metadata_without_links(&target)?.is_some() {
            if sha256(&prepared)? == sha256(&target)? {
                return Ok(());
            }
            return Err(format!(
                "A different package is already cached as {}. Move it out of Packages before importing this ZIP.",
                armory.archive
            )
            .into());
        }
        // Publishing a hard link is atomic and fails if another import created the target.
        fs::hard_link(&prepared, &target)?;
        Ok(())
    }

    pub fn check(&self) -> Result<()> {
        self.check_with(&mut |message| println!("{message}"))
    }

    pub fn snapshot(&self) -> Result<Snapshot> {
        self.profile_snapshot(Some(self.game_directory()?))
    }

    // The dashboard can show the profile targets before a game folder is chosen.
    pub fn profile_snapshot(&self, game: Option<PathBuf>) -> Result<Snapshot> {
        let profile = self.read_profile()?;
        let base = self.base_archive(&profile);
        let base_found = base.is_file();
        let log = game
            .as_ref()
            .and_then(|path| fs::read_to_string(path.join("BepInEx/LogOutput.log")).ok());
        let mut rows = Vec::new();
        for (package, is_base) in profile
            .base_packages
            .iter()
            .map(|p| (p, true))
            .chain(profile.mods.iter().map(|p| (p, false)))
        {
            let (name, target) = package_name_version(&package.name);
            let source = if self.packages.join(&package.archive).is_file() {
                "ZIP cached"
            } else if package.url.is_some() && !self.offline {
                "download available"
            } else if package.url.is_some() {
                "offline; ZIP unavailable"
            } else {
                "local ZIP required"
            };
            let game_state = match &game {
                None => "Unchecked".into(),
                Some(game) => {
                    crate::versions::installed_version(game, &package.folder, name, log.as_deref())
                        .unwrap_or_else(|| {
                            let installed = if is_base {
                                package_installed(game, package)
                            } else {
                                game.join("BepInEx/plugins").join(&package.folder).is_dir()
                            };
                            if installed {
                                "Installed (version unknown)"
                            } else {
                                "Not installed"
                            }
                            .into()
                        })
                }
            };
            rows.push(PackageRow {
                key: package.folder.clone(),
                name: name.into(),
                installed: game_state,
                target: target.into(),
                source: if is_base && base_found {
                    format!("{source}; base ZIP available for install all")
                } else {
                    source.into()
                },
            });
        }
        Ok(Snapshot {
            base: if base_found {
                format!("Base ZIP: {}", base.display())
            } else {
                format!(
                    "Base ZIP absent; using individual base packages (expected {})",
                    base.display()
                )
            },
            loader_present: game.as_deref().is_some_and(loader_present),
            rows,
        })
    }

    pub fn check_with(&self, report: &mut dyn FnMut(String)) -> Result<()> {
        let snapshot = self.snapshot()?;
        report(snapshot.base);
        report(format!(
            "BepInEx files: {}",
            if snapshot.loader_present {
                "present"
            } else {
                "missing"
            }
        ));
        for row in snapshot.rows {
            report(format!(
                "{}: installed {}; target {}; {}",
                row.name, row.installed, row.target, row.source
            ));
        }
        report(format!("Package folder: {}", self.packages.display()));
        Ok(())
    }

    pub fn install(&self) -> Result<()> {
        self.install_with(&mut |message| println!("{message}"))
    }

    pub fn install_with(&self, report: &mut dyn FnMut(String)) -> Result<()> {
        self.install_internal(None, report)
    }

    pub fn install_selected_with(
        &self,
        folder: &str,
        report: &mut dyn FnMut(String),
    ) -> Result<()> {
        self.install_internal(Some(folder), report)
    }

    fn install_internal(
        &self,
        selection: Option<&str>,
        report: &mut dyn FnMut(String),
    ) -> Result<()> {
        macro_rules! progress { ($($args:tt)*) => { report(format!($($args)*)) }; }
        let game = self.game_directory()?;
        let profile = self.read_profile()?;
        let selected = match selection {
            Some(folder) => Some(
                find_package(&profile, folder)
                    .ok_or_else(|| format!("Unknown package: {folder}"))?,
            ),
            None => None,
        };
        let base = self.base_archive(&profile);
        if selected.is_none()
            && !base.is_file()
            && (!self.base.as_os_str().is_empty()
                || profile.base_packages.is_empty() && !loader_present(&game))
        {
            return Err(format!(
                "Base ZIP required at {}. Choose a base ZIP or use --base.",
                base.display()
            )
            .into());
        }

        ensure_game_closed()?;
        let _lock = lock_game(&game)?;
        fs::create_dir_all(&self.packages)?;
        let scratch = Scratch::new(&self.packages, "staging")?;
        let mut files = BTreeMap::new();
        let mut targets = BTreeMap::new();
        let mut missing = Vec::new();
        let mut available = Vec::new();
        if let Some(package) = selected {
            let archive = self
                .package_file(package, &scratch.0, report)?
                .ok_or_else(|| {
                    format!(
                        "{} requires its individual ZIP at {}",
                        package.name,
                        self.packages.join(&package.archive).display()
                    )
                })?;
            progress!("Preparing {}", package.name);
            stage_archive(
                &archive,
                &scratch.0,
                &game,
                Some(package),
                &[],
                &mut files,
                &mut targets,
            )?;
            available.push(&package.name);
        } else {
            for package in profile.base_packages.iter().filter(|package| {
                !base.is_file()
                    || (cfg!(target_os = "macos") && package.layout.as_deref() == Some("loader"))
            }) {
                match self.package_file(package, &scratch.0, report)? {
                    Some(archive) => {
                        progress!("Preparing base {}", package.name);
                        let before = targets.clone();
                        stage_archive(
                            &archive,
                            &scratch.0,
                            &game,
                            Some(package),
                            &[],
                            &mut files,
                            &mut targets,
                        )?;
                        if package.sha256.is_some() {
                            let package_targets = targets
                                .iter()
                                .filter(|(key, _)| !before.contains_key(*key))
                                .map(|(key, path)| (key.clone(), path.clone()))
                                .collect();
                            stage_receipt(
                                &game,
                                &scratch.0,
                                package,
                                &package_targets,
                                &mut files,
                            )?;
                        }
                        available.push(&package.name);
                    }
                    None if package_installed(&game, package) => {
                        progress!("Using installed base {}", package.name);
                    }
                    None => missing.push(package),
                }
            }
            if base.is_file() {
                progress!("Reading base ZIP: {}", base.display());
                stage_archive(
                    &base,
                    &scratch.0,
                    &game,
                    None,
                    &profile.mods,
                    &mut files,
                    &mut targets,
                )?;
            }
        }
        for package in profile.mods.iter().filter(|_| selected.is_none()) {
            let prefix = format!("bepinex/plugins/{}/", package.folder.to_ascii_lowercase());
            if base.is_file()
                && package.standalone_dll.is_none()
                && targets
                    .keys()
                    .any(|target| target.starts_with(&prefix) && target.ends_with(".dll"))
            {
                progress!("Using {} from the client ZIP", package.name);
                available.push(&package.name);
                continue;
            }
            match self.package_file(package, &scratch.0, report)? {
                Some(archive) => {
                    progress!("Preparing {}", package.name);
                    let before = targets.clone();
                    stage_archive(
                        &archive,
                        &scratch.0,
                        &game,
                        Some(package),
                        &[],
                        &mut files,
                        &mut targets,
                    )?;
                    if package.sha256.is_some() {
                        let package_targets = targets
                            .iter()
                            .filter(|(key, _)| !before.contains_key(*key))
                            .map(|(key, path)| (key.clone(), path.clone()))
                            .collect();
                        stage_receipt(&game, &scratch.0, package, &package_targets, &mut files)?;
                    }
                    available.push(&package.name);
                }
                None => missing.push(package),
            }
        }
        if let Some(package) = selected {
            if package.sha256.is_some() {
                stage_receipt(&game, &scratch.0, package, &targets, &mut files)?;
            }
        }
        plan_duplicate_removals(&game, &targets, &mut files)?;
        let changed: Vec<_> = files.into_values().collect();
        if changed.is_empty() {
            progress!("The available files are already in place.");
        } else {
            ensure_game_closed()?;
            let backup = install_files(&game, &self.packages, &changed)?;
            let removed = changed.iter().filter(|file| file.remove).count();
            progress!(
                "Installed {} new or updated files.",
                changed.len() - removed
            );
            if removed > 0 {
                progress!("Moved {removed} conflicting plugin DLL(s) to the installation backup.");
            }
            progress!(
                "Installation record and any replaced files: {}",
                backup.display()
            );
        }
        for name in available {
            progress!("Ready to load: {name}");
        }
        for package in &missing {
            progress!(
                "Still needed: {}. Expected {}",
                package.name,
                self.packages.join(&package.archive).display()
            );
        }
        if selected.is_some() {
            progress!(
                "Selected package processed. Check the other packages before joining the server."
            );
        } else if missing.is_empty() {
            #[cfg(windows)]
            progress!("Launch Valheim from Steam and try joining the server.");
            #[cfg(target_os = "macos")]
            progress!("Start Steam, then choose Play modded in the manager.");
        } else {
            progress!(
                "The server may still reject the connection until the missing packages are installed."
            );
        }
        Ok(())
    }

    fn package_file(
        &self,
        package: &Package,
        scratch: &Path,
        report: &mut dyn FnMut(String),
    ) -> Result<Option<PathBuf>> {
        let archive = self.packages.join(&package.archive);
        if archive.is_file() {
            verify_hash(&archive, package)?;
            return Ok(Some(archive));
        }
        let Some(url) = package.url.as_ref().filter(|_| !self.offline) else {
            return Ok(None);
        };
        report(format!("Downloading {}", package.name));
        let download = scratch.join(&package.archive);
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
                "240",
                "--max-filesize",
                "1073741824",
                "--output",
            ])
            .arg(&download)
            .arg(url)
            .status()?;
        if !status.success() {
            return Err(format!(
                "Download failed for {} ({status}). You can place the ZIP at {}.",
                package.name,
                archive.display()
            )
            .into());
        }
        verify_hash(&download, package)?;
        fs::rename(&download, &archive)?;
        Ok(Some(archive))
    }
}

fn armory_subtree(parts: &[&str], folder: &str) -> Option<String> {
    let index = parts
        .iter()
        .position(|part| part.eq_ignore_ascii_case("BepInEx"))?;
    if parts.get(index + 1)?.eq_ignore_ascii_case("plugins")
        && parts.get(index + 2)?.eq_ignore_ascii_case(folder)
        && parts.len() > index + 3
    {
        Some(parts[index + 3..].join("/"))
    } else {
        None
    }
}

fn find_package<'a>(profile: &'a Profile, folder: &str) -> Option<&'a Package> {
    profile
        .base_packages
        .iter()
        .chain(&profile.mods)
        .find(|package| package.folder.eq_ignore_ascii_case(folder))
}

fn stage_receipt(
    game: &Path,
    stage: &Path,
    package: &Package,
    targets: &BTreeMap<String, PathBuf>,
    files: &mut BTreeMap<String, PlannedFile>,
) -> Result<()> {
    let (_, version) = package_name_version(&package.name);
    if version == "Unknown" {
        return Ok(());
    }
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
    let staged = stage.join(format!("file-{}", files.len()));
    fs::write(
        &staged,
        serde_json::to_vec_pretty(&serde_json::json!({
            "version": version, "files": receipt_files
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

fn package_name_version(name: &str) -> (&str, &str) {
    if let Some((display, version)) = name.rsplit_once(' ') {
        if !display.is_empty()
            && version.contains('.')
            && version.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        {
            return (display, version);
        }
    }
    (name, "Unknown")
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

fn lock_game(game: &Path) -> Result<File> {
    let path = game.join(".railang-install.lock");
    metadata_without_links(&path)?;
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(windows)]
    options.share_mode(0);
    let file = options
        .open(path)
        .map_err(|error| format!("Could not lock the game folder for installation: {error}"))?;
    #[cfg(target_os = "macos")]
    file.try_lock()
        .map_err(|error| format!("Could not lock the game folder for installation: {error}"))?;
    Ok(file)
}

// Offline fallback trusts a managed base plugin folder only when it contains a DLL.
// It does not claim that the installed version matches the pinned archive.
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

fn destination(parts: &[&str], package: Option<&Package>) -> Option<PathBuf> {
    #[cfg(windows)]
    let first = parts[0];
    let bepinex = parts
        .iter()
        .position(|part| part.eq_ignore_ascii_case("BepInEx"));
    if package.is_none()
        || package.is_some_and(|package| package.layout.as_deref() == Some("loader"))
    {
        if package.is_some() {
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
        return match (bepinex, parts.len()) {
            (Some(0), 3..) if ["config", "core", "patchers", "plugins"].contains(&parts[1]) => {
                // Mac installs the native loader and its default config from the pinned package.
                if cfg!(target_os = "macos")
                    && (parts[1] == "core"
                        || parts[1] == "config" && parts[2].eq_ignore_ascii_case("BepInEx.cfg"))
                {
                    return None;
                }
                Some(parts.iter().collect())
            }
            #[cfg(windows)]
            (_, 1) if LOADER_FILES.contains(&first) => Some(PathBuf::from(first)),
            _ => None,
        };
    }
    let package = package.unwrap();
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
    package: Option<&Package>,
    standalone_mods: &[Package],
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
        let Some(mut relative) = destination(&parts, package) else {
            continue;
        };
        if package.is_none()
            && parts.len() >= 4
            && parts[0].eq_ignore_ascii_case("BepInEx")
            && parts[1].eq_ignore_ascii_case("plugins")
            && parts[2].eq_ignore_ascii_case("EpicMMOSystem")
        {
            relative = PathBuf::from("BepInEx/plugins/WackyEpicMMOSystem");
            relative.extend(&parts[3..]);
        }
        let key = path_key(&relative);
        has_plugin |= relative.starts_with("BepInEx/plugins") && key.ends_with(".dll");
        if client_zip_has_standalone_mod(&parts, standalone_mods) {
            continue;
        }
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
        if package.is_some() && relative.starts_with("BepInEx/plugins") && key.ends_with(".dll") {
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
    let loader = package.is_some_and(|package| package.layout.as_deref() == Some("loader"));
    let needs_loader = loader || cfg!(windows) && package.is_none();
    if (needs_loader
        && REQUIRED_LOADER_FILES.iter().any(|file| {
            // Existing Windows client ZIPs can omit Doorstop's configuration.
            *file != "doorstop_config.ini" && !loader_files.contains(file)
        }))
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

fn client_zip_has_standalone_mod(parts: &[&str], mods: &[Package]) -> bool {
    let [root, area, path @ ..] = parts else {
        return false;
    };
    if !root.eq_ignore_ascii_case("BepInEx") || !area.eq_ignore_ascii_case("plugins") {
        return false;
    }
    let Some(filename) = path.last() else {
        return false;
    };
    mods.iter().any(|package| {
        package.standalone_dll.as_deref().is_some_and(|dll| {
            filename.eq_ignore_ascii_case(dll)
                || (path.len() > 1 && path[0].eq_ignore_ascii_case(&package.folder))
        })
    })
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

fn verify_hash(archive: &Path, package: &Package) -> Result<()> {
    if let Some(expected) = &package.sha256 {
        if !sha256(archive)?.eq_ignore_ascii_case(expected) {
            return Err(format!(
                "SHA-256 mismatch for {}. Replace the cached ZIP with the exact release.",
                archive.display()
            )
            .into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn full_pack_armory_selection_preserves_only_its_subtree() {
        assert_eq!(
            armory_subtree(
                &["BepInEx", "plugins", "FimbulArmory", "assets", "icon.png"],
                "FimbulArmory"
            ),
            Some("assets/icon.png".into())
        );
        assert_eq!(
            armory_subtree(
                &[
                    "Wrapper",
                    "BepInEx",
                    "plugins",
                    "fimbularmory",
                    "Armory.dll"
                ],
                "FimbulArmory"
            ),
            Some("Armory.dll".into())
        );
        assert_eq!(
            armory_subtree(
                &["BepInEx", "plugins", "Jotunn", "Jotunn.dll"],
                "FimbulArmory"
            ),
            None
        );
        assert_eq!(
            armory_subtree(
                &["BepInEx", "core", "FimbulArmory", "Armory.dll"],
                "FimbulArmory"
            ),
            None
        );
    }

    #[test]
    fn selects_only_the_requested_package_and_splits_versions() {
        let profile: Profile = serde_json::from_str(EMBEDDED_PROFILE).unwrap();
        assert_eq!(find_package(&profile, "jotunn").unwrap().folder, "Jotunn");
        assert_eq!(
            find_package(&profile, "EpicLoot").unwrap().folder,
            "EpicLoot"
        );
        assert!(find_package(&profile, "../Jotunn").is_none());
        assert_eq!(
            package_name_version("Captain SkillTree 3.0.255"),
            ("Captain SkillTree", "3.0.255")
        );
        assert_eq!(
            package_name_version("Custom Mod"),
            ("Custom Mod", "Unknown")
        );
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
        let profile: Profile = serde_json::from_str(EMBEDDED_PROFILE).unwrap();
        let captain = &profile.mods[2];
        let epic = &profile.mods[3];
        let armory = Package {
            name: "Fimbul Armory 1.0.0".into(),
            folder: "FimbulArmory".into(),
            archive: "FimbulArmory.zip".into(),
            url: None,
            sha256: None,
            layout: None,
            standalone_dll: None,
        };
        assert_eq!(
            destination(&["CaptainSkillTree.dll"], Some(captain)).unwrap(),
            PathBuf::from("BepInEx/plugins/CaptainSkillTree/CaptainSkillTree.dll")
        );
        assert_eq!(
            destination(&["plugins", "EpicLoot.dll"], Some(epic)).unwrap(),
            PathBuf::from("BepInEx/plugins/EpicLoot/EpicLoot.dll")
        );
        assert_eq!(
            destination(
                &["ServerMod", "BepInEx", "plugins", "Armory.dll"],
                Some(&armory)
            )
            .unwrap(),
            PathBuf::from("BepInEx/plugins/FimbulArmory/Armory.dll")
        );
        assert!(destination(&["valheim.exe"], None).is_none());
        let loader = Package {
            name: "loader".into(),
            folder: "loader".into(),
            archive: "loader.zip".into(),
            url: None,
            sha256: None,
            layout: Some("loader".into()),
            standalone_dll: None,
        };
        assert_eq!(
            destination(
                &["BepInExPack_Valheim", "BepInEx", "core", "BepInEx.dll"],
                Some(&loader)
            )
            .unwrap(),
            PathBuf::from("BepInEx/core/BepInEx.dll")
        );
        #[cfg(windows)]
        assert_eq!(
            destination(&["BepInExPack_Valheim", "winhttp.dll"], Some(&loader)).unwrap(),
            PathBuf::from("winhttp.dll")
        );
        assert!(destination(&["BepInExPack_Valheim", "valheim.exe"], Some(&loader)).is_none());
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
            let package = Package {
                name: folder.into(),
                folder: folder.into(),
                archive: "test.zip".into(),
                url: None,
                sha256: None,
                layout: None,
                standalone_dll: None,
            };
            let parts = archive_components(archive_path).unwrap();
            assert_eq!(
                destination(&parts, Some(&package)).unwrap(),
                PathBuf::from(expected)
            );
        }
    }
}
