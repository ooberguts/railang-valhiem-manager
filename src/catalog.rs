use crate::{curl, installer::Result};
use serde::{Deserialize, Serialize};
use std::{cmp::Reverse, collections::HashSet, sync::Mutex};

const EMBEDDED: &str = include_str!("../profile.json");
static SESSION: Mutex<Option<Profile>> = Mutex::new(None);

#[derive(Clone, Deserialize)]
pub struct Profile {
    pub mods: Vec<Package>,
    #[serde(skip)]
    pub warning: Option<String>,
}

#[derive(Clone, Deserialize)]
pub struct Package {
    pub name: String,
    pub folder: String,
    pub owner: String,
    pub package: String,
    pub uuid: String,
    pub version: String,
    pub sha256: String,
    pub layout: Option<String>,
    #[serde(skip)]
    pub releases: Vec<Release>,
    #[serde(skip)]
    pub error: Option<String>,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Release {
    pub version_number: String,
    pub description: String,
    pub date_created: String,
    pub dependencies: Vec<String>,
    pub file_size: u64,
    #[serde(skip_serializing)]
    is_active: bool,
}

#[derive(Deserialize)]
struct Listing {
    uuid4: String,
    owner: String,
    name: String,
    versions: Vec<Release>,
}

pub fn version(value: &str) -> Option<[u32; 3]> {
    let mut parts = value.split('.');
    let mut result = [0; 3];
    for n in &mut result {
        let part = parts.next()?;
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        *n = part.parse().ok()?;
    }
    parts.next().is_none().then_some(result)
}

fn get(url: &str) -> Result<Vec<u8>> {
    let response = curl()
        .args([
            "--fail",
            "--silent",
            "--show-error",
            "--proto",
            "=https",
            "--max-time",
            "8",
            "--max-filesize",
            "4194304",
            "--user-agent",
            "railang-valhiem-manager",
            url,
        ])
        .output()?;
    if !response.status.success() {
        return Err(String::from_utf8_lossy(&response.stderr)
            .trim()
            .to_string()
            .into());
    }
    Ok(response.stdout)
}

impl Package {
    pub fn download_url(&self, target: &str) -> String {
        format!(
            "https://thunderstore.io/package/download/{}/{}/{target}/",
            self.owner, self.package
        )
    }

    fn parse_listing(&self, data: &[u8]) -> Result<Vec<Release>> {
        let mut listing: Listing = serde_json::from_slice(data)?;
        if listing.uuid4 != self.uuid || listing.owner != self.owner || listing.name != self.package
        {
            return Err("Thunderstore returned a different package".into());
        }
        let mut seen = HashSet::new();
        listing.versions.retain(|v| {
            v.is_active
                && version(&v.version_number).is_some()
                && v.file_size > 0
                && seen.insert(v.version_number.clone())
        });
        listing
            .versions
            .sort_by_key(|v| Reverse(version(&v.version_number)));
        if listing.versions.is_empty() {
            return Err("No active releases found".into());
        }
        Ok(listing.versions)
    }

    pub fn fetch(&self) -> Result<Vec<Release>> {
        let url = format!(
            "https://thunderstore.io/c/valheim/api/v1/package/{}/",
            self.uuid
        );
        self.parse_listing(&get(&url)?)
    }

    pub fn release(&self, target: &str) -> Result<Release> {
        if version(target).is_none() {
            return Err("Choose a valid listed version".into());
        }
        let available = if self.releases.is_empty() {
            self.fetch()?
        } else {
            self.releases.clone()
        };
        available
            .into_iter()
            .find(|v| v.version_number == target)
            .ok_or_else(|| {
                format!(
                    "{} {target} is unavailable. Check versions or switch to the server default.",
                    self.name
                )
                .into()
            })
    }
}

impl Profile {
    pub fn package(&self, key: &str) -> Result<&Package> {
        self.mods
            .iter()
            .find(|p| p.folder.eq_ignore_ascii_case(key))
            .ok_or_else(|| format!("Unknown mod: {key}").into())
    }

    // GitHub controls version pins. Package identity, destinations and loader rules
    // are fixed by the application, never taken from a download link or UI input.
    fn apply_defaults(&mut self, data: &[u8]) -> Result<()> {
        let remote: Profile = serde_json::from_slice(data)?;
        if remote.mods.len() != self.mods.len() {
            return Err("Server profile has changed".into());
        }
        for local in &self.mods {
            let p = remote.package(&local.folder)?;
            if local.owner != p.owner
                || local.package != p.package
                || local.uuid != p.uuid
                || local.layout != p.layout
                || version(&p.version).is_none()
                || p.sha256.len() != 64
                || !p.sha256.bytes().all(|b| b.is_ascii_hexdigit())
                || (p.version == local.version && !local.sha256.eq_ignore_ascii_case(&p.sha256))
            {
                return Err(format!("Invalid server pin for {}", local.name).into());
            }
        }
        for local in &mut self.mods {
            let p = remote.package(&local.folder)?;
            local.version.clone_from(&p.version);
            local.sha256.clone_from(&p.sha256);
        }
        Ok(())
    }

    fn check_versions(&mut self) {
        // Bound parallel requests and keep a failed lookup local to its row.
        for group in self.mods.chunks_mut(4) {
            std::thread::scope(|scope| {
                for p in group {
                    scope.spawn(move || match p.fetch() {
                        Ok(releases) => p.releases = releases,
                        Err(error) => p.error = Some(error.to_string()),
                    });
                }
            });
        }
    }
}

// Use exactly the server pins shown in this session until the next explicit check.
pub fn profile(refresh: bool) -> Result<Profile> {
    let mut session = SESSION
        .lock()
        .map_err(|_| "Could not read current profile")?;
    if !refresh && let Some(current) = session.as_ref() {
        return Ok(current.clone());
    }
    let mut profile: Profile = serde_json::from_str(EMBEDDED)?;
    let repo =
        option_env!("RAILANG_GITHUB_REPOSITORY").unwrap_or("ooberguts/railang-valhiem-manager");
    let url = format!("https://raw.githubusercontent.com/{repo}/main/profile.json");
    if get(&url)
        .and_then(|data| profile.apply_defaults(&data))
        .is_err()
    {
        if let Some(previous) = session.as_ref() {
            profile = previous.clone();
        }
        profile.warning =
            Some("Could not refresh GitHub defaults. Using the last known profile.".into());
    }
    if refresh {
        for p in &mut profile.mods {
            p.error = None;
            p.releases.clear();
        }
        profile.check_versions();
    }
    *session = Some(profile.clone());
    Ok(profile)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn github_only_changes_valid_pins() {
        let mut profile: Profile = serde_json::from_str(EMBEDDED).unwrap();
        profile.apply_defaults(EMBEDDED.as_bytes()).unwrap();
        let mut data: serde_json::Value = serde_json::from_str(EMBEDDED).unwrap();
        data["mods"][0]["version"] = json!("5.5.0");
        data["mods"][0]["sha256"] = json!("a".repeat(64));
        data["mods"][1]["owner"] = json!("another");
        assert!(profile.apply_defaults(data.to_string().as_bytes()).is_err());
        assert_ne!(profile.mods[0].version, "5.5.0");
        data["mods"][1]["owner"] = json!(profile.mods[1].owner);
        profile.apply_defaults(data.to_string().as_bytes()).unwrap();
        assert_eq!(profile.mods[0].version, "5.5.0");
    }

    #[test]
    fn active_versions_are_sorted_and_bound_to_the_package() {
        let profile: Profile = serde_json::from_str(EMBEDDED).unwrap();
        let p = profile.package("Jotunn").unwrap();
        let release = |number: &str, active| {
            json!({"version_number":number,"is_active":active,
            "description":"Test","date_created":"2026-01-01","dependencies":[],"file_size":10})
        };
        let data = json!({"name":p.package,"owner":p.owner,"uuid4":p.uuid,
            "versions":[release("1.2.0",true),release("1.10.0",true),release("1.10.0",true),
            release("1.11.0",false),release("../x",true)]})
        .to_string();
        let result = p.parse_listing(data.as_bytes()).unwrap();
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].version_number, "1.10.0");
        assert!(profile.mods[0].parse_listing(data.as_bytes()).is_err());
        assert!(profile.package("../Jotunn").is_err());
    }
}
