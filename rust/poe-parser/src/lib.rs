//! Path of Exile 2 clipboard item parser: a port of the renderer's TypeScript
//! parser (`renderer/src/parser`) that returns what the original returns.
#![forbid(unsafe_code)]

pub mod data;
pub mod item;
pub mod js;
pub mod meta;
pub mod parser;
pub mod stats;

pub use data::{Data, Sources};
pub use item::ParsedItem;
pub use parser::parse_clipboard;

use serde_json::{Map, Value};

/// Something the original would have thrown; `parseClipboard` catches it and
/// answers `item.parse_error`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Thrown;

/// A result of code that can throw in the original.
pub type R<T> = Result<T, Thrown>;

/// `config` has the shape of `defaultHarnessConfig()` in renderer/rust-harness/stubs/config.ts.
/// Returns `{"ok": item}` or `{"err": message}` exactly as `parseItem` in renderer/rust-harness/logic.ts.
pub fn parse_item(data: &Data, config: &Value, clipboard: &str) -> Value {
    let mut out = Map::new();
    match parse_clipboard(data, config, clipboard) {
        Ok(item) => out.insert("ok".into(), item.to_value()),
        Err(message) => out.insert("err".into(), Value::from(message)),
    };
    Value::Object(out)
}
