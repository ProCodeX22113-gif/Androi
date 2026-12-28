//! A .tendies wallpaper becomes the one that iOS 18 shows: a ZIP of the folders in which PosterBoard keeps a wallpaper,
//! as Pocket Poster and Nugget read it. It goes to the user's own ones ("configurations") and is chosen in PosterBoard's
//! database, so it can be changed or deleted on the Lock Screen like any other.

use crate::prep::{self, zip};
use std::collections::BTreeMap;
use std::fs::File;
use std::path::{Path, PathBuf};

const STORE: &str = "private/var/mobile/Library/Application Support/PRBPosterExtensionDataStore/61";
pub const MAX: u64 = 500 << 20;

/// PosterBoard's database, there once iOS has run.
pub fn database(root: &Path) -> Option<PathBuf> { Some(root.join(STORE).join("PBFPosterExtensionDataStoreSQLiteDatabase.sqlite3")).filter(|p| p.exists()) }

/// Which wallpaper a file belongs to and where in it: the extension that draws it, its folder in the ZIP, the rest.
fn place(name: &str) -> Option<(String, String, String)> {
    let parts: Vec<&str> = name.split('/').collect();
    if parts.iter().any(|p| matches!(*p, "__MACOSX" | ".DS_Store") || p.starts_with("._")) { return None; }
    let i = parts.iter().position(|p| p.to_lowercase().contains("descriptor"))?;
    let kind = parts[i].to_lowercase();
    // A whole container names the extension itself; its database is left out, it would replace iOS's.
    let ext = if i >= 2 && parts[i - 2] == "Extensions" { parts[i - 1] }
        else if kind.contains("video") || kind.contains("photos") { "com.apple.PhotosUIPrivate.PhotosPosterProvider" }
        else if kind.contains("mercury") { "com.apple.MercuryPoster" }
        else { "com.apple.WallpaperKit.CollectionsPoster" };
    let rest = parts.get(i + 2..)?.join("/");
    (!rest.is_empty()).then(|| (ext.into(), parts[..i + 2].join("/"), rest))
}

pub fn is(all: &[zip::Member]) -> bool { all.iter().any(|m| place(&m.name).is_some()) }

type Found = BTreeMap<(String, String), Vec<(zip::Member, String)>>;

/// The files of each wallpaper in it, by its extension and folder.
fn read(file: &File) -> Result<Found, String> {
    let damaged = || "This wallpaper is damaged".to_string();
    let mut found = Found::new();
    for m in zip::members(file).map_err(|_| damaged())?.into_iter().filter(|m| !m.name.ends_with('/')) {
        let Some((ext, folder, rest)) = place(&m.name) else { continue };
        if m.name.split('/').any(|p| matches!(p, "" | "." | "..")) || !ext.bytes().all(|b| b.is_ascii_alphanumeric() || b"-._".contains(&b)) { return Err(damaged()); }
        found.entry((ext, folder)).or_default().push((m, rest));
    }
    // One without versions/ is no wallpaper.
    found.retain(|_, files| files.iter().any(|f| f.1.starts_with("versions/")));
    if found.is_empty() { return Err(damaged()); }
    if found.values().flatten().map(|f| f.0.size).sum::<u64>() > MAX { return Err("This wallpaper is too large".into()); }
    Ok(found)
}

/// Whether `install` can use it.
pub fn check(file: &File) -> Result<(), String> { read(file).map(|_| ()) }

/// Puts the file's wallpapers beside the user's: their folders, and what to do in the database. iOS must not run.
pub fn install(file: &File, root: &Path) -> Result<(Vec<PathBuf>, Vec<String>), String> {
    let text = |e: std::io::Error| e.to_string();
    let found = read(file)?;
    let mut random = vec![0u8; 16 * found.len() + 2];
    std::io::Read::read_exact(&mut File::open("/dev/urandom").map_err(text)?, &mut random).map_err(text)?;
    // iOS's own are below 9999.
    let first = 10_000 + u16::from_le_bytes([random[0], random[1]]) as usize;
    let (mut made, mut sql) = (Vec::new(), Vec::new());
    let done = found.iter().enumerate().try_for_each(|(n, ((ext, _), files))| {
        let hex: String = random[2 + n * 16..][..16].iter().map(|b| format!("{b:02X}")).collect();
        let id = format!("{}-{}-4{}-A{}-{}", &hex[..8], &hex[8..12], &hex[13..16], &hex[17..20], &hex[20..]);
        let dir = root.join(STORE).join("Extensions").join(ext).join("configurations").join(&id);
        made.push(dir.clone());
        sql.extend(choose(&id, ext));
        files.iter().try_for_each(|(m, rest)| {
            let out = dir.join(rest);
            std::fs::create_dir_all(out.parent().unwrap()).map_err(text)?;
            prep::unpack(file, m, &out, &mut |_, _| {}).map_err(text)?;
            number(&out, first + n)
        })
    });
    if let Err(e) = done { undo(&made); return Err(e); }
    Ok((made, sql))
}

pub fn undo(made: &[PathBuf]) { for d in made { let _ = std::fs::remove_dir_all(d); } }

/// The rows that iOS writes when the user adds a wallpaper and chooses it. `id` and `ext` have no quotes in them.
fn choose(id: &str, ext: &str) -> [String; 5] {
    const LOCK: &str = "'PRPosterRoleLockScreen'";
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
    let used = format!(r#"{{"creationDate":{now},"extensionAvailable":true,"attributeType":"PRPosterRoleAttributeTypeUsageMetadata","lastActivatedDate":{now},"lastSelectedDate":{now}}}"#);
    let attribute = |name: &str, v: String| format!("INSERT INTO posterAttributes (posterUUID, roleId, attributeIdentifier, attributePayload) VALUES ('{id}', {LOCK}, '{name}', {v})");
    [
        format!("DELETE FROM posterAttributes WHERE roleId = {LOCK} AND attributeIdentifier = 'SELECTED'"),
        format!("INSERT INTO poster (UUID, providerId) VALUES ('{id}', '{ext}')"),
        attribute("SELECTED", "1".into()),
        attribute("PRPosterRoleAttributeTypeUsageMetadata", format!("'{used}'")),
        format!("INSERT INTO posterRoleMembership (posterUUID, roleId, roleSortKey) SELECT '{id}', {LOCK}, COALESCE(MAX(roleSortKey), 0) + 1 FROM posterRoleMembership WHERE roleId = {LOCK}"),
    ]
}

/// The wallpaper's number, a new one: with the same number as another, only one of the two is shown.
fn number(p: &Path, n: usize) -> Result<(), String> {
    let name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    let key = match name {
        "com.apple.posterkit.provider.descriptor.identifier" => return std::fs::write(p, n.to_string()).map_err(|e| e.to_string()),
        "com.apple.posterkit.provider.contents.userInfo" => "wallpaperRepresentingIdentifier",
        _ if name.ends_with("Wallpaper.plist") => "identifier",
        _ => return Ok(()),
    };
    let Ok(plist::Value::Dictionary(mut d)) = plist::Value::from_file(p) else { return Ok(()) };
    d.insert(key.into(), plist::Value::Integer((n as u64).into()));
    plist::Value::Dictionary(d).to_file_binary(p).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ipa::tests::zipped;

    #[test]
    fn wallpapers_go_beside_the_users_own() {
        let root = std::env::temp_dir().join(format!("androi-tendies-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = root.join(STORE).join("Extensions");
        let plist = b"<?xml version=\"1.0\"?><plist version=\"1.0\"><dict><key>identifier</key><integer>1</integer></dict></plist>";
        let id = "com.apple.posterkit.provider.descriptor.identifier";
        let put = |files: &[(&str, &[u8])]| install(&zipped(files), &root);
        let a = format!("My/descriptors/A/{id}");
        let (made, sql) = put(&[(&a, b"1"), ("My/descriptors/A/versions/0/contents/9.wallpaper/Wallpaper.plist", plist), ("My/descriptors/B/versions/0/x", b"x"),
            ("__MACOSX/My/descriptors/A/versions/0/._x", b""), ("My/descriptors/.DS_Store", b"")]).unwrap();
        assert_eq!((made.len(), sql.len()), (2, 10));
        assert!(made[0].starts_with(store.join("com.apple.WallpaperKit.CollectionsPoster/configurations")) && sql[1].contains(made[0].file_name().unwrap().to_str().unwrap()));
        let n: i64 = std::fs::read_to_string(made[0].join(id)).unwrap().parse().unwrap();
        let d = plist::Value::from_file(made[0].join("versions/0/contents/9.wallpaper/Wallpaper.plist")).unwrap();
        assert_eq!(d.as_dictionary().unwrap()["identifier"].as_signed_integer(), Some(n));
        // Of a whole container only the wallpapers.
        let c = "container/Library/Application Support/PRBPosterExtensionDataStore/61/";
        put(&[(&format!("{c}Extensions/com.x/descriptors/A/versions/1/x"), b""), (&format!("{c}PBFPosterExtensionDataStoreSQLiteDatabase.sqlite3"), b"")]).unwrap();
        assert!(store.join("com.x/configurations").exists() && database(&root).is_none());
        for bad in ["descriptors/A/versions/../../../../x", "descriptors/A/readme", "Payload/X.app/X", "Extensions/a'b/descriptors/A/versions/0/x"] {
            assert!(check(&zipped(&[(bad, b"")])).is_err() && put(&[(bad, b"")]).unwrap_err().contains("damaged"), "{bad}");
        }
        undo(&made);
        assert!(!made[0].exists());
        std::fs::remove_dir_all(root).unwrap();
    }
}
