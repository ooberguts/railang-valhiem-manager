use serde::Deserialize;
use std::fs;
use std::path::{Component, Path};

#[derive(Deserialize)]
struct Receipt {
    version: String,
    files: Vec<ReceiptFile>,
}
#[derive(Deserialize)]
struct ReceiptFile {
    path: String,
    sha256: String,
}

fn version(s: &str) -> bool {
    let mut count = 0;
    for part in s.split('.') {
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
            return false;
        }
        count += 1;
    }
    (2..=4).contains(&count)
}

fn receipt(game: &Path, folder: &str) -> Option<String> {
    let root = if folder.eq_ignore_ascii_case("BepInExPack_Valheim") {
        game.join("BepInEx/core")
    } else {
        game.join("BepInEx/plugins").join(folder)
    };
    let receipt: Receipt =
        serde_json::from_slice(&fs::read(root.join(".railang-receipt.json")).ok()?).ok()?;
    if !version(&receipt.version) || receipt.files.is_empty() {
        return None;
    }
    let mut dll = false;
    for file in &receipt.files {
        let relative = Path::new(&file.path);
        if relative
            .components()
            .any(|c| !matches!(c, Component::Normal(_)))
        {
            return None;
        }
        let path = game.join(relative);
        let key = file.path.replace('/', "\\").to_ascii_lowercase();
        let plugin_prefix = format!("bepinex\\plugins\\{}\\", folder.to_ascii_lowercase());
        let allowed = if folder.eq_ignore_ascii_case("BepInExPack_Valheim") {
            key.starts_with("bepinex\\")
                || matches!(
                    key.as_str(),
                    "winhttp.dll" | "doorstop_libs\\libdoorstop_x64.dylib"
                )
        } else {
            key.starts_with(&plugin_prefix)
                || key.starts_with("bepinex\\patchers\\")
                || key.starts_with("bepinex\\config\\")
        };
        if !allowed {
            return None;
        }
        let mut checked = game.to_path_buf();
        for component in relative.components() {
            checked.push(component);
            if crate::installer::is_link(&fs::symlink_metadata(&checked).ok()?) {
                return None;
            }
        }
        if file.sha256.len() != 64 || !file.sha256.bytes().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        if !crate::installer::sha256(&path)
            .ok()?
            .eq_ignore_ascii_case(&file.sha256)
        {
            return None;
        }
        dll |= path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("dll"));
    }
    if dll { Some(receipt.version) } else { None }
}

fn identity(folder: &str) -> Option<(&'static str, &'static str, &'static str)> {
    match folder.to_ascii_lowercase().as_str() {
        "wackyepicmmosystem" => Some((
            "EpicMMOSystem",
            "WackyMole.EpicMMOSystem",
            "EpicMMOSystem.dll",
        )),
        "captainskilltree" => Some((
            "Captain SkillTree Mod",
            "CaptainSkillTree.SkillTreeMod",
            "CaptainSkillTree.dll",
        )),
        "epicloot" => Some(("Epic Loot", "randyknapp.mods.epicloot", "EpicLoot.dll")),
        "quickstackstore" => Some((
            "Quick Stack - Store - Sort - Trash - Restock",
            "goldenrevolver.quick_stack_store",
            "QuickStackStore.dll",
        )),
        "betterarchery" => Some((
            "Better Archery",
            "ishid4.mods.betterarchery",
            "BetterArchery.dll",
        )),
        "jotunn" => Some(("Jotunn", "com.jotunn.jotunn", "Jotunn.dll")),
        "xportal" => Some(("XPortal", "yay.spikehimself.xportal", "XPortal.dll")),
        "valheimraft" => Some(("ValheimRAFT", "zolantris.ValheimRAFT", "ValheimRAFT.dll")),
        // Name is exact; IDs for locally supplied packages need not be fixed.
        "warfare" => Some(("Warfare", "Therzie.Warfare", "Warfare.dll")),
        "wizardry" => Some(("Wizardry", "Therzie.Wizardry", "Wizardry.dll")),
        "fimbularmory" => Some(("Fimbul Armory", "", "Armory.dll")),
        _ => None,
    }
}

fn logged_version(log: &str, name: &str, id: &str) -> Option<String> {
    log.lines()
        .filter_map(|line| {
            let tail = line.split_once("Loading [")?.1;
            let (entry, after) = tail.split_once(']')?;
            let (actual, ver) = entry.rsplit_once(' ')?;
            if !actual.eq_ignore_ascii_case(name) || !version(ver) {
                return None;
            }
            if !id.is_empty() && !after.trim().eq_ignore_ascii_case(&format!("({id})")) {
                return None;
            }
            Some(ver.to_owned())
        })
        .last()
}

pub(crate) fn installed_version(
    game: &Path,
    folder: &str,
    _display_name: &str,
    log: Option<&str>,
) -> Option<String> {
    if let Some(v) = receipt(game, folder) {
        return Some(format!("{v} (verified package)"));
    }
    let log = log?;
    let log_modified = fs::metadata(game.join("BepInEx/LogOutput.log"))
        .ok()?
        .modified()
        .ok()?;
    if folder.eq_ignore_ascii_case("BepInExPack_Valheim") {
        let dll = game.join("BepInEx/core/BepInEx.dll");
        if fs::metadata(dll).ok()?.modified().ok()? > log_modified {
            return None;
        }
        let v = log.lines().find_map(|line| {
            let text = line.split_once("] BepInEx ")?.1;
            let v = text.split_whitespace().next()?;
            version(v).then(|| v.to_owned())
        })?;
        return Some(format!("{v} (runtime)"));
    }
    let (name, id, dll) = identity(folder)?;
    let plugin = game.join("BepInEx/plugins").join(folder);
    let mut dll = plugin.join(dll);
    if !dll.is_file() && folder.eq_ignore_ascii_case("FimbulArmory") {
        dll = plugin.join("FimbulArmory.dll");
    }
    if fs::metadata(dll).ok()?.modified().ok()? > log_modified {
        return None;
    }
    logged_version(log, name, id).map(|v| format!("{v} (last launch)"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_log_identities_and_versions() {
        let log = "[Info   :   BepInEx] Loading [EpicMMOSystem 1.9.66] (WackyMole.EpicMMOSystem)\n[Info   :   BepInEx] Loading [EpicMMOSystemUI 9.9.9] (WackyMole.EpicMMOSystemUI)\n[Info   :   BepInEx] Loading [Captain SkillTree Mod 3.0.255] (CaptainSkillTree.SkillTreeMod)\n[Info   :   BepInEx] Loading [Epic Loot 0.16.1] (randyknapp.mods.epicloot)";
        assert_eq!(
            logged_version(log, "EpicMMOSystem", "WackyMole.EpicMMOSystem").as_deref(),
            Some("1.9.66")
        );
        assert_eq!(
            logged_version(
                log,
                "Captain SkillTree Mod",
                "CaptainSkillTree.SkillTreeMod"
            )
            .as_deref(),
            Some("3.0.255")
        );
        assert_eq!(
            logged_version(log, "Epic Loot", "randyknapp.mods.epicloot").as_deref(),
            Some("0.16.1")
        );
        assert_eq!(logged_version(log, "Epic", ""), None);
        assert_eq!(logged_version(log, "Epic Loot", "wrong.id"), None);
    }
}
