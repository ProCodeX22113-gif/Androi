//! The wallpapers of cowabun.ga (github.com/SerStars/nugget-wallpapers), looked through, downloaded and applied in Settings.
//! What is applied goes into iOS while iOS does not run: at once, or at its next start.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

const FROM: &str = "https://raw.githubusercontent.com/SerStars/nugget-wallpapers/main/";
/// A preview as the page draws it.
pub const PIC: (u32, u32) = (320, 682);

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Item { pub id: u32, pub name: String, pub by: String, file: String, preview: String }

#[derive(Default)]
struct Shelf { items: Vec<Item>, loading: bool, failed: bool, asked: Vec<u32>, bad: Vec<u32>, pics: Vec<(u32, Vec<u8>)>, getting: Vec<u32>, news: Option<String> }
static SHELF: Mutex<Shelf> = Mutex::new(Shelf { items: Vec::new(), loading: false, failed: false, asked: Vec::new(), bad: Vec::new(), pics: Vec::new(), getting: Vec::new(), news: None });

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Step { Get, Getting(u64), Ready, Applied }

fn folder() -> PathBuf { crate::data_dir().join("wallpapers") }
/// Each iOS has wallpapers of its own: what waits for one is not there for the other.
fn of_this_ios(name: &str) -> PathBuf {
    let build = crate::firmware::current().build;
    folder().join(if build == "22H124" { name.to_string() } else { format!("{build}-{name}") })
}
fn file(id: u32) -> PathBuf { of_this_ios(&format!("{id}.tendies")) }
fn marker() -> PathBuf { of_this_ios("applied") }
/// The one applied last. Its file is still there while iOS has not got it.
fn applied() -> Option<u32> { std::fs::read_to_string(marker()).ok()?.trim().parse().ok() }

pub fn take_news() -> Option<String> { SHELF.lock().unwrap().news.take() }
/// Something is on its way: the page is drawn on.
pub fn busy() -> bool { let s = SHELF.lock().unwrap(); s.loading || !s.asked.is_empty() || !s.pics.is_empty() || !s.getting.is_empty() }
pub fn failed() -> bool { SHELF.lock().unwrap().failed }
pub fn take_pics() -> Vec<(u32, Vec<u8>)> { std::mem::take(&mut SHELF.lock().unwrap().pics) }

/// Those with `words` in their name or maker's name.
pub fn found(words: &str) -> Vec<Item> {
    let words = words.to_lowercase();
    SHELF.lock().unwrap().items.iter().filter(|i| words.split_whitespace().all(|w| i.name.to_lowercase().contains(w) || i.by.to_lowercase().contains(w))).cloned().collect()
}

pub fn step(id: u32) -> Step {
    if SHELF.lock().unwrap().getting.contains(&id) { return Step::Getting(file(id).with_extension("part").metadata().map_or(0, |m| m.len())); }
    if applied() == Some(id) { Step::Applied } else if file(id).exists() { Step::Ready } else { Step::Get }
}

/// Gets the list; without a network the one from last time.
pub fn open() {
    let mut s = SHELF.lock().unwrap();
    s.bad.clear();
    if s.loading || !s.items.is_empty() { return; }
    (s.loading, s.failed) = (true, false);
    std::thread::spawn(|| {
        let kept = folder().join("list.json");
        let _ = std::fs::create_dir_all(folder());
        let mut items = parse(&String::from_utf8_lossy(&fetch(&format!("{FROM}wallpapers-custom.json")).unwrap_or_default()), &kept);
        if items.is_empty() { items = parse(&std::fs::read_to_string(&kept).unwrap_or_default(), &kept); }
        let mut s = SHELF.lock().unwrap();
        (s.loading, s.failed) = (false, items.is_empty());
        s.items = items;
    });
}

#[cfg(target_os = "android")]
use crate::android::{fetch, fetch_file, preview, sqlite};
#[cfg(not(target_os = "android"))]
fn none() -> std::io::Error { std::io::ErrorKind::Unsupported.into() }
#[cfg(not(target_os = "android"))]
fn fetch(_: &str) -> std::io::Result<Vec<u8>> { Err(none()) }
#[cfg(not(target_os = "android"))]
fn fetch_file(_: &str, _: &Path) -> std::io::Result<()> { Err(none()) }
#[cfg(not(target_os = "android"))]
fn preview(_: &str, _: &Path) -> std::io::Result<()> { Err(none()) }
#[cfg(not(target_os = "android"))]
fn sqlite(_: &Path, _: &[String]) -> std::io::Result<()> { Err(none()) }

/// Its picture comes with `take_pics`, from the phone's storage or the network. Four at a time.
pub fn want(item: &Item) {
    let mut s = SHELF.lock().unwrap();
    if s.asked.len() >= 4 || s.asked.contains(&item.id) || s.bad.contains(&item.id) || s.pics.iter().any(|p| p.0 == item.id) { return; }
    s.asked.push(item.id);
    let (id, url) = (item.id, item.preview.clone());
    std::thread::spawn(move || {
        let at = folder().join(format!("{id}.png"));
        let pic = picture(&at).or_else(|| { preview(&url, &at).ok()?; picture(&at) });
        let mut s = SHELF.lock().unwrap();
        s.asked.retain(|a| *a != id);
        match pic { Some(p) => s.pics.push((id, p)), None => s.bad.push(id) }
    });
}

fn picture(at: &Path) -> Option<Vec<u8>> {
    let mut d = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(at).ok()?));
    d.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
    let mut r = d.read_info().ok()?;
    if (r.info().width, r.info().height) != PIC { return None; }
    let mut px = vec![0; r.output_buffer_size()];
    let i = r.next_frame(&mut px).ok()?;
    (i.color_type == png::ColorType::Rgba && px.len() == (PIC.0 * PIC.1 * 4) as usize).then_some(px)
}

pub fn download(item: &Item) {
    let mut s = SHELF.lock().unwrap();
    if s.getting.contains(&item.id) { return; }
    s.getting.push(item.id);
    let (id, url, to) = (item.id, item.file.clone(), file(item.id));
    std::thread::spawn(move || {
        let part = to.with_extension("part");
        let end = fetch_file(&url, &part).and_then(|()| std::fs::rename(&part, &to));
        if let Err(e) = &end { log::warn!("wallpaper {id}: {e}"); let _ = std::fs::remove_file(&part); }
        let mut s = SHELF.lock().unwrap();
        s.getting.retain(|g| *g != id);
        if end.is_err() { s.news = Some("The download failed. Check your internet.".into()); }
    });
}

/// A file of the user's own, applied at once. It has the number 0, which none in the list has.
pub fn import(from: std::fs::File, root: PathBuf) {
    {
        let mut s = SHELF.lock().unwrap();
        if s.getting.contains(&0) { return; }
        s.getting.push(0);
    }
    std::thread::spawn(move || {
        let part = file(0).with_extension("part");
        let end = copy(from, &part).and_then(|()| std::fs::rename(&part, file(0)).map_err(|e| e.to_string()));
        SHELF.lock().unwrap().getting.retain(|g| *g != 0);
        match end {
            Ok(()) => apply(0, root),
            Err(e) => { let _ = std::fs::remove_file(&part); SHELF.lock().unwrap().news = Some(e); }
        }
    });
}

fn copy(from: std::fs::File, to: &Path) -> Result<(), String> {
    use std::io::Read;
    let text = |e: std::io::Error| e.to_string();
    std::fs::create_dir_all(folder()).map_err(text)?;
    let n = std::io::copy(&mut from.take(crate::tendies::MAX + 1), &mut std::fs::File::create(to).map_err(text)?).map_err(text)?;
    if n > crate::tendies::MAX { return Err("This wallpaper is too large".into()); }
    crate::tendies::check(&std::fs::File::open(to).map_err(text)?)
}

/// Forgets that it was applied: one that was deleted in iOS can be had again.
pub fn forget() { let _ = std::fs::remove_file(marker()); }

pub fn apply(id: u32, root: PathBuf) {
    if std::fs::write(marker(), id.to_string()).is_err() { return; }
    if crate::ios::running() || crate::ios::busy() || crate::tendies::database(&root).is_none() {
        SHELF.lock().unwrap().news = Some("iOS shows it from its next start".into());
        return;
    }
    std::thread::spawn(move || settle(&root));
}

/// Puts the applied wallpaper into iOS, which does not run. Before its very first start there is no place for it: the next one.
pub fn settle(root: &Path) {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock();
    let Some((id, db)) = applied().zip(crate::tendies::database(root)) else { return };
    let Ok(f) = std::fs::File::open(file(id)) else { return };
    let end = crate::tendies::install(&f, root).and_then(|(made, sql)| sqlite(&db, &sql).map_err(|e| {
        crate::tendies::undo(&made);
        log::warn!("wallpaper {id}: {e}");
        "iOS did not take the wallpaper".to_string()
    }));
    // iOS has its own copy now; a file that is of no use can be downloaded again.
    let _ = std::fs::remove_file(file(id));
    if end.is_err() { let _ = std::fs::remove_file(marker()); }
    let news = end.err().unwrap_or_else(|| "The wallpaper is on iOS's Lock Screen".into());
    log::info!("wallpaper {id}: {news}");
    SHELF.lock().unwrap().news = Some(news);
}

/// The list is an array of flat objects. A good one is kept for days without a network.
fn parse(json: &str, kept: &Path) -> Vec<Item> {
    let (mut items, mut item, mut key, mut c) = (Vec::new(), Item::default(), None::<String>, json.chars().peekable());
    while let Some(ch) = c.next() {
        let value = match ch {
            '{' => { item = Item::default(); key = None; continue }
            '}' => { if item.id > 0 && !item.file.is_empty() && !item.preview.is_empty() { items.push(std::mem::take(&mut item)); } continue }
            ',' => { key = None; continue }
            '"' => {
                let mut s = String::new();
                loop {
                    match c.next() {
                        None => return items,
                        Some('"') => break,
                        Some('\\') => match c.next() {
                            Some('u') => { // a pair of halves is an emoji, for which there is no glyph
                                let n: String = c.by_ref().take(4).collect();
                                s.extend(u32::from_str_radix(&n, 16).ok().and_then(char::from_u32));
                            }
                            Some('n' | 't' | 'r') => s.push(' '),
                            Some(o) => s.push(o),
                            None => return items,
                        },
                        Some(o) => s.push(o),
                    }
                }
                s
            }
            '0'..='9' => { let mut s = String::from(ch); while let Some(d) = c.next_if(char::is_ascii_digit) { s.push(d); } s }
            _ => continue,
        };
        match key.as_deref() {
            None => key = Some(value),
            Some("id") => item.id = value.parse().unwrap_or(0),
            Some("name") => item.name = value,
            Some("authors") => item.by = value,
            Some("url") => item.file = address(&value, "wallpapers/"),
            Some("preview") => item.preview = address(&value, "previews/"),
            _ => {}
        }
    }
    if !items.is_empty() { let _ = std::fs::write(kept, json); }
    items
}

/// A path in the repository as a web address, or nothing for one that leads elsewhere.
fn address(path: &str, below: &str) -> String {
    if !path.starts_with(below) || path.split('/').any(|p| p == "..") { return String::new(); }
    path.bytes().fold(FROM.to_string(), |s, b| if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) { s + &(b as char).to_string() } else { s + &format!("%{b:02X}") })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_is_read() {
        let kept = std::env::temp_dir().join(format!("androi-list-{}", std::process::id()));
        let l = parse(r#"[ {"id": 7, "name": "A \"b\", {c}\u00e9", "authors": "@x", "url": "wallpapers/custom/A$ b.tendies", "preview": "previews/a.gif", "contest": "1"},
            {"id": 8, "name": "Out", "url": "https://x/y", "preview": "previews/b.gif"}, {"id": 9, "url": "wallpapers/../../x", "preview": "previews/c.gif"} ]"#, &kept);
        assert_eq!(l.len(), 1);
        assert_eq!((l[0].id, l[0].name.as_str(), l[0].by.as_str(), l[0].file.as_str()), (7, "A \"b\", {c}é", "@x", &*format!("{FROM}wallpapers/custom/A%24%20b.tendies")));
        assert_eq!(parse(&std::fs::read_to_string(&kept).unwrap(), &kept), l);
        std::fs::remove_file(kept).unwrap();
        assert!(parse("404: Not Found", Path::new("/none")).is_empty() && parse("[{\"id\": 1, \"name\": \"x", Path::new("/none")).is_empty());
    }
}
