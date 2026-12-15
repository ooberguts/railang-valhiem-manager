//! Carefully locate the profile name while leaving the rest of the save untouched.
//! Layout reference: community-valheim-tools/fejdit, PlayerProfile (versions 28–47).
use crate::installer::{Result, unique_stamp};
use sha2::{Digest, Sha512};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self.pos.checked_add(n).ok_or("Invalid save length")?;
        let value = self
            .data
            .get(self.pos..end)
            .ok_or("Truncated character save")?;
        self.pos = end;
        Ok(value)
    }
    fn count(&mut self) -> Result<usize> {
        let bytes: [u8; 4] = self.take(4)?.try_into()?;
        let n = i32::from_le_bytes(bytes);
        if !(0..=1_000_000).contains(&n) {
            return Err("Invalid character save count".into());
        }
        Ok(n as usize)
    }
    fn string(&mut self) -> Result<()> {
        let mut n = 0usize;
        for shift in (0..35).step_by(7) {
            let byte = self.take(1)?[0];
            n |= ((byte & 127) as usize) << shift;
            if byte & 128 == 0 {
                self.take(n)?;
                return Ok(());
            }
        }
        Err("Invalid string length".into())
    }
    fn map(&mut self) -> Result<()> {
        for _ in 0..self.count()? {
            self.string()?;
            self.take(4)?;
        }
        Ok(())
    }
}
fn name_range(payload: &[u8]) -> Result<(usize, usize, String)> {
    let mut r = Reader {
        data: payload,
        pos: 0,
    };
    let version = r.count()?;
    if !(28..=47).contains(&version) {
        return Err(format!("Unsupported character save version {version}").into());
    }
    if version == 44 || version >= 46 {
        let stats = r.count()?;
        let tiers = r.count()?;
        for _ in 0..tiers {
            r.take(stats.checked_mul(4).ok_or("Invalid stats")?)?;
            for _ in 0..3 {
                r.map()?;
            }
            for _ in 0..r.count()? {
                r.map()?;
            }
            for _ in 0..5 {
                r.map()?;
            }
        }
    } else if version >= 38 {
        let count = r.count()?;
        r.take(count.checked_mul(4).ok_or("Invalid stats")?)?;
    } else {
        r.take(16)?;
    }
    if version >= 40 {
        r.take(1)?;
    }
    for _ in 0..r.count()? {
        r.take(8 + 1 + 12 + 1 + 12)?;
        if version >= 30 {
            r.take(1 + 12)?;
        }
        r.take(12)?;
        if version >= 29 && r.take(1)?[0] != 0 {
            let len = i32::from_le_bytes(r.take(4)?.try_into()?);
            let len = usize::try_from(len).map_err(|_| "Invalid map length")?;
            r.take(len)?;
        }
    }
    let start = r.pos;
    r.string()?;
    let end = r.pos;
    let mut name_reader = Reader {
        data: &payload[start..end],
        pos: 0,
    };
    let mut n = 0usize;
    for shift in (0..35).step_by(7) {
        let b = name_reader.take(1)?[0];
        n |= ((b & 127) as usize) << shift;
        if b & 128 == 0 {
            break;
        }
    }
    let name = std::str::from_utf8(name_reader.take(n)?)?.to_owned();
    Ok((start, end, name))
}
fn unpack(bytes: &[u8]) -> Result<&[u8]> {
    let mut r = Reader {
        data: bytes,
        pos: 0,
    };
    let len = i32::from_le_bytes(r.take(4)?.try_into()?);
    let len = usize::try_from(len).map_err(|_| "Invalid save length")?;
    let payload = r.take(len)?;
    let hash_len = r.count()?;
    if hash_len != 64
        || r.take(hash_len)? != Sha512::digest(payload).as_slice()
        || r.pos != bytes.len()
    {
        return Err("Character checksum is invalid; the save was not changed".into());
    }
    Ok(payload)
}
fn read(path: &Path) -> Result<Vec<u8>> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.file_type().is_file()
        || metadata.len() > 128 * 1024 * 1024
        || path
            .extension()
            .is_none_or(|e| !e.eq_ignore_ascii_case("fch"))
    {
        return Err("Choose a regular .fch character save under 128 MB".into());
    }
    Ok(fs::read(path)?)
}
pub fn name(path: &Path) -> Result<String> {
    let bytes = read(path)?;
    Ok(name_range(unpack(&bytes)?)?.2)
}
pub fn rename(path: &Path, new_name: &str, backup_dir: &Path) -> Result<PathBuf> {
    let new_name = new_name.trim();
    if new_name.is_empty() || new_name.len() > 128 || new_name.chars().any(char::is_control) {
        return Err("Enter a name of 1–128 UTF-8 bytes without control characters".into());
    }
    if !path
        .parent()
        .and_then(Path::file_name)
        .is_some_and(|p| p == "characters_local")
    {
        return Err(
            "Move the character to local storage in Valheim and select it from characters_local"
                .into(),
        );
    }
    let bytes = read(path)?;
    let payload = unpack(&bytes)?;
    let (start, end, _) = name_range(payload)?;
    let mut new_payload = Vec::with_capacity(payload.len() + new_name.len());
    new_payload.extend_from_slice(&payload[..start]);
    let mut n = new_name.len();
    while n >= 128 {
        new_payload.push((n as u8 & 127) | 128);
        n >>= 7;
    }
    new_payload.push(n as u8);
    new_payload.extend_from_slice(new_name.as_bytes());
    new_payload.extend_from_slice(&payload[end..]);
    let mut output = Vec::new();
    output.extend_from_slice(&(new_payload.len() as i32).to_le_bytes());
    output.extend_from_slice(&new_payload);
    output.extend_from_slice(&64i32.to_le_bytes());
    output.extend_from_slice(&Sha512::digest(&new_payload));
    fs::create_dir_all(backup_dir)?;
    let backup = backup_dir.join(format!("character-{}.fch.backup", unique_stamp()));
    let mut b = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&backup)?;
    b.write_all(&bytes)?;
    b.sync_all()?;
    // Refuse to replace a save that changed while we prepared the backup.
    if read(path)? != bytes {
        return Err(format!("Save changed during editing. Backup: {}", backup.display()).into());
    }
    let temp = path.with_file_name(format!(".railang-{}.tmp", unique_stamp()));
    let result = (|| -> Result<()> {
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)?;
        f.write_all(&output)?;
        f.sync_all()?;
        fs::rename(&temp, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result?;
    Ok(backup)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample(version: i32) -> Vec<u8> {
        let mut p = Vec::new();
        p.extend_from_slice(&version.to_le_bytes());
        if version == 44 || version >= 46 {
            p.extend_from_slice(&0i32.to_le_bytes());
            p.extend_from_slice(&0i32.to_le_bytes());
        } else if version >= 38 {
            p.extend_from_slice(&0i32.to_le_bytes());
        } else {
            p.extend_from_slice(&[0; 16]);
        }
        if version >= 40 {
            p.push(0);
        }
        p.extend_from_slice(&0i32.to_le_bytes());
        p.extend_from_slice(b"\x04Odin");
        p.extend_from_slice(b"rest of save");
        let mut out = Vec::new();
        out.extend_from_slice(&(p.len() as i32).to_le_bytes());
        out.extend_from_slice(&p);
        out.extend_from_slice(&64i32.to_le_bytes());
        out.extend_from_slice(&Sha512::digest(&p));
        out
    }
    #[test]
    fn recognizes_supported_layouts_and_checks_hash() {
        for v in [28, 38, 40, 44, 46, 47] {
            let data = sample(v);
            assert_eq!(name_range(unpack(&data).unwrap()).unwrap().2, "Odin");
            let mut bad = data;
            bad[8] ^= 1;
            assert!(unpack(&bad).is_err());
        }
    }
    #[test]
    fn reads_tier_maps_and_world_data_before_name() {
        let mut p = Vec::new();
        let int = |out: &mut Vec<u8>, n: i32| out.extend_from_slice(&n.to_le_bytes());
        int(&mut p, 47);
        int(&mut p, 2);
        int(&mut p, 1);
        p.extend_from_slice(&[0; 8]); // two stats
        int(&mut p, 1);
        p.extend_from_slice(b"\x05World");
        p.extend_from_slice(&[0; 4]);
        int(&mut p, 0);
        int(&mut p, 0); // remaining known maps
        int(&mut p, 1);
        int(&mut p, 1);
        p.extend_from_slice(b"\x04Boar");
        p.extend_from_slice(&[0; 4]);
        for _ in 0..5 {
            int(&mut p, 0);
        }
        p.push(0);
        int(&mut p, 1); // first spawn and world count
        p.extend_from_slice(&[0; 8 + 1 + 12 + 1 + 12 + 1 + 12 + 12]);
        p.push(1);
        int(&mut p, 3);
        p.extend_from_slice(b"map");
        p.extend_from_slice(b"\x05Freya");
        p.extend_from_slice(b"remaining player data");
        assert_eq!(name_range(&p).unwrap().2, "Freya");
    }

    #[test]
    fn rename_preserves_payload_and_creates_a_backup() {
        let root = std::env::temp_dir().join(format!("railang-character-test-{}", unique_stamp()));
        let local = root.join("characters_local");
        std::fs::create_dir_all(&local).unwrap();
        let path = local.join("odin.fch");
        let original = sample(47);
        std::fs::write(&path, &original).unwrap();
        let backup = rename(&path, "Freya", &root.join("backups")).unwrap();
        assert_eq!(std::fs::read(backup).unwrap(), original);
        let edited = std::fs::read(&path).unwrap();
        let original_payload = unpack(&original).unwrap();
        let edited_payload = unpack(&edited).unwrap();
        let (old_start, old_end, _) = name_range(original_payload).unwrap();
        let (new_start, new_end, value) = name_range(edited_payload).unwrap();
        assert_eq!(value, "Freya");
        assert_eq!(&original_payload[..old_start], &edited_payload[..new_start]);
        assert_eq!(&original_payload[old_end..], &edited_payload[new_end..]);
        let elsewhere = root.join("cloud.fch");
        std::fs::write(&elsewhere, &original).unwrap();
        assert!(rename(&elsewhere, "No", &root.join("backups")).is_err());
        assert_eq!(std::fs::read(elsewhere).unwrap(), original);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn refuses_future_versions_and_truncation() {
        assert!(name_range(&48i32.to_le_bytes()).is_err());
        assert!(unpack(&[1, 2]).is_err());
    }
}
