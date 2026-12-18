//! The event pipe between this process and the web clients (`main/src/server.ts`), with the
//! log that is replayed to each new client (`main/src/RemoteLogger.ts`).

use std::sync::Mutex;

use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedSender;
use windows::Win32::System::SystemInformation::GetLocalTime;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// The client that connected last or reported itself as used most recently.
    LastActive,
    Broadcast,
}

struct Client {
    id: u64,
    tx: UnboundedSender<String>,
}

#[derive(Default)]
struct Inner {
    clients: Vec<Client>,
    /// The native price window (`rust/price-ui`), apart from the web clients.
    native: Option<Client>,
    last_active: Option<u64>,
    next_id: u64,
    log_history: String,
}

#[derive(Default)]
pub struct Bus {
    inner: Mutex<Inner>,
}

impl Bus {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        // A panic while holding the lock leaves plain data behind, which stays usable.
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Adds a client, makes it the last active one, and sends it the log so far.
    pub fn connect(&self, tx: UnboundedSender<String>) -> u64 {
        let mut inner = self.lock();
        let id = inner.next_id;
        inner.next_id += 1;
        let history = event_text(
            "MAIN->CLIENT::log-entry",
            &json!({ "message": inner.log_history }),
        );
        // The receiver lives as long as the connection; a failed send means it just closed.
        let _ = tx.send(history);
        inner.clients.push(Client { id, tx });
        inner.last_active = Some(id);
        id
    }

    /// Removes a client. Returns true when exactly one client is left, which then becomes
    /// the last active one.
    pub fn disconnect(&self, id: u64) -> bool {
        let mut inner = self.lock();
        inner.clients.retain(|client| client.id != id);
        if inner.clients.len() == 1 {
            inner.last_active = Some(inner.clients[0].id);
            true
        } else {
            false
        }
    }

    /// Adds the native price window. It gets only the events meant for it.
    pub fn connect_native(&self, tx: UnboundedSender<String>) -> u64 {
        let mut inner = self.lock();
        let id = inner.next_id;
        inner.next_id += 1;
        inner.native = Some(Client { id, tx });
        id
    }

    pub fn disconnect_native(&self, id: u64) {
        let mut inner = self.lock();
        if inner.native.as_ref().is_some_and(|native| native.id == id) {
            inner.native = None;
        }
    }

    pub fn has_native(&self) -> bool {
        self.lock().native.is_some()
    }

    pub fn send_native(&self, name: &str, payload: &Value) {
        if let Some(native) = &self.lock().native {
            let _ = native.tx.send(event_text(name, payload));
        }
    }

    pub fn mark_active(&self, id: u64) {
        self.lock().last_active = Some(id);
    }

    pub fn send(&self, target: Target, name: &str, payload: &Value) {
        let text = event_text(name, payload);
        let inner = self.lock();
        match target {
            Target::Broadcast => {
                for client in &inner.clients {
                    let _ = client.tx.send(text.clone());
                }
            }
            Target::LastActive => {
                let client = inner
                    .clients
                    .iter()
                    .find(|client| Some(client.id) == inner.last_active);
                if let Some(client) = client {
                    let _ = client.tx.send(text);
                }
            }
        }
    }

    /// Appends a line to the log and sends it to every client.
    pub fn log(&self, message: &str) {
        // SAFETY: no arguments; returns the time by value.
        let time = unsafe { GetLocalTime() };
        let line = format!(
            "[{:02}:{:02}:{:02}] {message}\n",
            time.wHour, time.wMinute, time.wSecond
        );
        self.lock().log_history.push_str(&line);
        // For diagnosing a running app: POEPRICECHECK_LOG names a file that gets every line.
        if let Some(path) = std::env::var_os("POEPRICECHECK_LOG")
            && let Ok(mut file) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
        {
            use std::io::Write;
            let _ = file.write_all(line.as_bytes());
        }
        self.send(
            Target::Broadcast,
            "MAIN->CLIENT::log-entry",
            &json!({ "message": line }),
        );
    }
}

fn event_text(name: &str, payload: &Value) -> String {
    json!({ "name": name, "payload": payload }).to_string()
}
