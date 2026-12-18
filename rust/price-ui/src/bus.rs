//! The app's event socket, joined as its native windows.

use serde_json::Value;

pub enum Incoming {
    /// Item text to price, from the price-check hotkey.
    PriceCheck(String),
    /// Item text to check for crafting, from the craft-check hotkey.
    CraftCheck(String),
    /// The app wants the window gone (the game lost focus, for one).
    Hide,
    /// The app went away: so does this window.
    Closed,
}

/// Reads the app's events: price checks go to `price`, craft checks to `craft`, and what
/// concerns every window to both.
pub fn spawn(port: u16, price: async_channel::Sender<Incoming>, craft: async_channel::Sender<Incoming>) {
    std::thread::spawn(move || {
        let url = format!("ws://127.0.0.1:{port}/events?native=1");
        let both = |make: fn() -> Incoming| price.send_blocking(make()).is_ok() & craft.send_blocking(make()).is_ok();
        match tungstenite::connect(&url) {
            Ok((mut socket, _)) => loop {
                let Ok(message) = socket.read() else { break };
                let tungstenite::Message::Text(text) = message else {
                    if message.is_close() {
                        break;
                    }
                    continue;
                };
                let Ok(event) = serde_json::from_str::<Value>(&text) else { continue };
                let clipboard = || event["payload"]["clipboard"].as_str().unwrap_or_default().to_owned();
                let sent = match event["name"].as_str() {
                    Some("MAIN->NATIVE::price-check") => price.send_blocking(Incoming::PriceCheck(clipboard())).is_ok(),
                    Some("MAIN->NATIVE::craft-check") => craft.send_blocking(Incoming::CraftCheck(clipboard())).is_ok(),
                    Some("MAIN->NATIVE::hide") => both(|| Incoming::Hide),
                    _ => continue,
                };
                if !sent {
                    return;
                }
            },
            Err(error) => eprintln!("price-ui: cannot join {url}: {error}"),
        }
        both(|| Incoming::Closed);
    });
}
