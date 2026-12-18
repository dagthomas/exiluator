//! Game icons. The craft window's (every base, currency, omen, bone and essence) are built
//! into the exe from `assets/icons`, fetched by `rust/craft/tools/fetch-icons.mjs`. Any other
//! (a base newer than those) is downloaded the first time it is wanted, through the app's
//! proxy, and kept in `%APPDATA%\poepricecheck\icons`; until then the window draws an empty
//! slot. Their addresses are in the item data built into the exe.

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

/// The app's port: icons are fetched through its proxy, as the trade site is.
pub static PORT: std::sync::atomic::AtomicU16 = std::sync::atomic::AtomicU16::new(0);

mod builtin {
    include!(concat!(env!("OUT_DIR"), "/game_icons.rs"));
}

/// The built-in icon of the item named so, made once and shared, so GPUI decodes it once.
fn builtin(name: &str) -> Option<Arc<gpui::Image>> {
    static INDEX: OnceLock<HashMap<String, String>> = OnceLock::new();
    static IMAGES: OnceLock<Mutex<HashMap<String, Arc<gpui::Image>>>> = OnceLock::new();
    let index = INDEX.get_or_init(|| serde_json::from_str(builtin::GAME_ICON_INDEX).unwrap_or_default());
    let file = index.get(name)?;
    let mut images = IMAGES.get_or_init(Default::default).lock().ok()?;
    if let Some(image) = images.get(file) {
        return Some(image.clone());
    }
    let bytes = builtin::GAME_ICONS.iter().find(|(f, _)| f == file)?.1;
    let image = Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Png, bytes.to_vec()));
    images.insert(file.clone(), image.clone());
    Some(image)
}

/// Counts the icons that arrived: a window that sees it change draws again.
pub static ARRIVED: AtomicU64 = AtomicU64::new(0);

/// Icon address by item name. Items of the `ITEM` namespace win over others of that name.
fn urls() -> &'static HashMap<String, String> {
    static URLS: OnceLock<HashMap<String, String>> = OnceLock::new();
    URLS.get_or_init(|| {
        let mut urls = HashMap::new();
        for line in crate::logic::builtin::ITEMS.lines() {
            let Ok(item) = serde_json::from_str::<serde_json::Value>(line) else { continue };
            let (Some(name), Some(icon)) = (item["name"].as_str(), item["icon"].as_str()) else { continue };
            // Some items carry a placeholder (`%NOT_FOUND%`) instead of an icon.
            if !icon.starts_with("https://") {
                continue;
            }
            if item["namespace"] == "ITEM" {
                urls.insert(name.to_owned(), icon.to_owned());
            } else {
                urls.entry(name.to_owned()).or_insert_with(|| icon.to_owned());
            }
        }
        urls
    })
}

fn dir() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join("poepricecheck").join("icons"))
}

/// The cached file of an icon address: a hash of it, so a changed icon is a new file.
fn file_of(url: &str) -> Option<PathBuf> {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    url.hash(&mut hasher);
    Some(dir()?.join(format!("{:016x}.png", hasher.finish())))
}

/// The icon of the item named so: built in, or on disk. When it is neither, it is fetched,
/// once a run, and `ARRIVED` changes when it is there.
pub fn icon(name: &str) -> Option<gpui::ImageSource> {
    if let Some(image) = builtin(name) {
        return Some(image.into());
    }
    downloaded(name).map(Into::into)
}

fn downloaded(name: &str) -> Option<PathBuf> {
    static READY: OnceLock<Mutex<HashMap<String, PathBuf>>> = OnceLock::new();
    let ready = READY.get_or_init(Default::default);
    if let Some(path) = ready.lock().ok()?.get(name) {
        return Some(path.clone());
    }
    let url = urls().get(name)?;
    let path = file_of(url)?;
    if path.exists() {
        ready.lock().ok()?.insert(name.to_owned(), path.clone());
        return Some(path);
    }
    fetch(url, path);
    None
}

fn fetch(url: &str, path: PathBuf) {
    static ASKED: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    static WORKER: OnceLock<Mutex<Sender<(String, PathBuf)>>> = OnceLock::new();
    let Ok(mut asked) = ASKED.get_or_init(Default::default).lock() else { return };
    if !asked.insert(url.to_owned()) {
        return;
    }
    let worker = WORKER.get_or_init(|| {
        // Four downloads at a time, so a first window fills in quickly.
        let (tx, rx) = channel::<(String, PathBuf)>();
        let rx = std::sync::Arc::new(Mutex::new(rx));
        for _ in 0..4 {
            let rx = rx.clone();
            std::thread::spawn(move || {
                let client = reqwest::blocking::Client::builder().timeout(Duration::from_secs(20)).build();
                let Ok(client) = client else { return };
                loop {
                    let next = rx.lock().ok().and_then(|rx| rx.recv().ok());
                    let Some((url, path)) = next else { return };
                    match download(&client, &url, &path) {
                        Ok(()) => {
                            ARRIVED.fetch_add(1, Ordering::Relaxed);
                        }
                        Err(error) => crate::log(&format!("icon {url}: {error}")),
                    }
                }
            });
        }
        Mutex::new(tx)
    });
    if let Ok(worker) = worker.lock() {
        let _ = worker.send((url.to_owned(), path));
    }
}

fn download(client: &reqwest::blocking::Client, url: &str, path: &std::path::Path) -> anyhow::Result<()> {
    let path_part = url.strip_prefix("https://").unwrap_or(url);
    let proxied = format!("http://127.0.0.1:{}/proxy/{path_part}", PORT.load(Ordering::Relaxed));
    let bytes = client.get(proxied).send()?.error_for_status()?.bytes()?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // Written aside and moved in, so a half-written file is never read as the icon.
    let part = path.with_extension("part");
    std::fs::write(&part, &bytes)?;
    std::fs::rename(&part, path)?;
    Ok(())
}
