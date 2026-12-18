//! Reading the item text the game copies to the clipboard
//! (`main/src/shortcuts/HostClipboard.ts`).

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::Sender;
use std::time::Duration;

use crate::core::Msg;

const POLL_DELAY: u32 = 48;
const POLL_LIMIT: u32 = 500;
/// The game must read the clipboard within this time; after it the old contents come back.
pub const RESTORE_AFTER: Duration = Duration::from_millis(120);

/// How an item's text starts, per game language: its first line, or the first line of an
/// uncut skill gem.
const ITEM_PREFIXES: &[&str] = &[
    "Item Class: ",
    "Rarity: ",
    "Класс предмета: ",
    "Редкость: ",
    "Classe d'objet: ",
    "Rareté: ",
    "Gegenstandsklasse: ",
    "Seltenheit: ",
    "Classe do Item: ",
    "Raridade: ",
    "Clase de objeto: ",
    "Rareza: ",
    "ชนิดไอเทม: ",
    "아이템 종류: ",
    "아이템 희귀도: ",
    "物品種類: ",
    "稀有度: ",
    "物品类别: ",
    "アイテムクラス: ",
    "レアリティ: ",
];

pub fn is_poe_item(text: &str) -> bool {
    ITEM_PREFIXES.iter().any(|prefix| text.starts_with(prefix))
}

pub fn read_text() -> String {
    arboard::Clipboard::new()
        .and_then(|mut clipboard| clipboard.get_text())
        .unwrap_or_default()
}

pub fn write_text(text: &str) {
    if let Ok(mut clipboard) = arboard::Clipboard::new() {
        // Another program may hold the clipboard; the original ignores that too.
        let _ = clipboard.set_text(text);
    }
}

pub struct HostClipboard {
    core: Sender<Msg>,
    /// Milliseconds the running poll has waited; a new request sets it back to zero.
    elapsed: Arc<AtomicU32>,
    is_polling: bool,
    pub should_restore: bool,
    pub initial_delay: u32,
    /// False while a pasted text is waiting to be replaced by the saved clipboard.
    pub is_restored: bool,
}

impl HostClipboard {
    pub fn new(core: Sender<Msg>) -> Self {
        Self {
            core,
            elapsed: Arc::new(AtomicU32::new(0)),
            is_polling: false,
            should_restore: false,
            initial_delay: POLL_DELAY,
            is_restored: true,
        }
    }

    /// Waits for item text to appear on the clipboard and reports it with
    /// [`Msg::ClipboardPolled`]. A request made while a poll runs joins that poll.
    pub fn read_item_text(&mut self) {
        self.elapsed.store(0, Ordering::Relaxed);
        if self.is_polling {
            return;
        }
        self.is_polling = true;

        let mut text_before = read_text();
        if is_poe_item(&text_before) {
            text_before = String::new();
            write_text("");
        }

        let core = self.core.clone();
        let elapsed = Arc::clone(&self.elapsed);
        let should_restore = self.should_restore;
        let initial_delay = u64::from(self.initial_delay);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(initial_delay));
            let result = loop {
                let text_after = read_text();
                if is_poe_item(&text_after) {
                    break Some(text_after);
                }
                let waited = elapsed.fetch_add(POLL_DELAY, Ordering::Relaxed) + POLL_DELAY;
                if waited >= POLL_LIMIT {
                    break None;
                }
                std::thread::sleep(Duration::from_millis(u64::from(POLL_DELAY)));
            };
            if should_restore {
                write_text(&text_before);
            }
            // The core thread ends only when the app is quitting.
            let _ = core.send(Msg::ClipboardPolled(result));
        });
    }

    pub fn poll_finished(&mut self) {
        self.is_polling = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_item_text() {
        assert!(is_poe_item("Item Class: Body Armours\nRarity: Rare"));
        assert!(is_poe_item("Rarity: Currency"));
        assert!(is_poe_item("アイテムクラス: 鎧"));
        assert!(!is_poe_item("some password"));
        assert!(!is_poe_item(""));
    }
}
