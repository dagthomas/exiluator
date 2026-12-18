//! JS bindings for `renderer/rust-harness/logic.ts`: generated from the signatures in `port.rs` by rust-anything.
//! Regenerate with `rust-anything refresh` after changing them.

use napi_derive::napi;

pub mod js;
pub mod port;
pub mod wire;

#[allow(unused_imports)]
use serde_json::Value;

/// mimalloc: faster than the system allocator per call, and batches on all cores do not
/// serialize on it.
#[cfg(feature = "global-allocator")]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

pub mod utf16;

fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|s| (*s).to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "unknown panic".into())
}

#[allow(dead_code)]
fn run<T>(f: impl FnOnce() -> Result<T, String>) -> napi::Result<T> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(result) => result.map_err(napi::Error::from_reason),
        Err(payload) => Err(napi::Error::from_reason(format!(
            "Rust panic: {}",
            panic_message(&*payload)
        ))),
    }
}

/// `parseItem`.
#[napi(js_name = "parseItem")]
pub fn parse_item(clipboard: String) -> napi::Result<String> {
    crate::run(move || {
        let out = port::parse_item(clipboard)?;
        crate::js::to_json(&out)
    })
}

/// `itemPresets`.
#[napi(js_name = "itemPresets")]
pub fn item_presets(clipboard: String, opts: String) -> napi::Result<String> {
    crate::run(move || {
        let opts = crate::js::from_json(&opts)?;
        let out = port::item_presets(clipboard, opts)?;
        crate::js::to_json(&out)
    })
}

/// `tradeRequest`.
#[napi(js_name = "tradeRequest")]
pub fn trade_request(
    clipboard: String,
    opts: String,
    preset_index: f64,
    tweak: String,
) -> napi::Result<String> {
    crate::run(move || {
        let opts = crate::js::from_json(&opts)?;
        let tweak = crate::js::from_json(&tweak)?;
        let out = port::trade_request(clipboard, opts, preset_index, tweak)?;
        crate::js::to_json(&out)
    })
}

/// `bulkTradeRequest`.
#[napi(js_name = "bulkTradeRequest")]
pub fn bulk_trade_request(
    clipboard: String,
    opts: String,
    have: Vec<String>,
) -> napi::Result<String> {
    crate::run(move || {
        let opts = crate::js::from_json(&opts)?;
        let out = port::bulk_trade_request(clipboard, opts, have)?;
        crate::js::to_json(&out)
    })
}

/// `listingDisplayItem`.
#[napi(js_name = "listingDisplayItem")]
pub fn listing_display_item(listing_json: String) -> napi::Result<String> {
    crate::run(move || {
        let out = port::listing_display_item(listing_json)?;
        crate::js::to_json(&out)
    })
}

// ---- the binary wire ------------------------------------------------------------------------

type WireBuffers = (
    napi::bindgen_prelude::Uint8Array,
    napi::bindgen_prelude::Uint8Array,
    napi::bindgen_prelude::Uint32Array,
);

thread_local! {
    static WIRE: std::cell::RefCell<Option<WireBuffers>> = const { std::cell::RefCell::new(None) };
    static PENDING: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
    static SCRATCH: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Registers the argument, result and argument-length buffers `index.cjs` uses.
#[napi(js_name = "rustAnythingWireInit")]
pub fn rust_anything_wire_init(
    input: napi::bindgen_prelude::Uint8Array,
    output: napi::bindgen_prelude::Uint8Array,
    mut len: napi::bindgen_prelude::Uint32Array,
) {
    WIRE.with(|w| {
        let mut w = w.borrow_mut();
        if let Some((_, _, old)) = w.as_mut() {
            // SAFETY: the call is synchronous; JS does not touch `wLen` until it returns.
            let old = unsafe { old.as_mut() };
            if let Some(owner) = old.get_mut(1) {
                *owner = 0;
            }
        }
        // SAFETY: the call is synchronous; JS does not touch `wLen` until it returns.
        if let Some(owner) = unsafe { len.as_mut() }.get_mut(1) {
            *owner = 1;
        }
        *w = Some((input, output, len));
    });
}

/// Copies a result that did not fit into the (now larger) result buffer.
#[napi(js_name = "rustAnythingWireFlush")]
pub fn rust_anything_wire_flush() -> f64 {
    let bytes = PENDING.with(|p| std::mem::take(&mut *p.borrow_mut()));
    WIRE.with(|w| {
        let mut w = w.borrow_mut();
        let Some((_, output, _)) = w.as_mut() else {
            return -1.0;
        };
        // SAFETY: the call is synchronous; JS does not touch `output` until it returns.
        let out = unsafe { output.as_mut() };
        let n = bytes.len().min(out.len());
        out[..n].copy_from_slice(&bytes[..n]);
        n as f64
    })
}

/// Reads the argument bytes (`wLen[0]` of them), runs `f`, and writes its result; a negative
/// return is the size of a result that did not fit, kept for `rustAnythingWireFlush`.
fn wire_io(
    f: impl FnOnce(&mut wire::Reader, &mut wire::Writer) -> Result<(), String>,
) -> napi::Result<f64> {
    WIRE.with(|cell| {
        let mut guard = cell.borrow_mut();
        let Some((input, output, len)) = guard.as_mut() else {
            return Err(napi::Error::from_reason(
                "rust-anything: the wire buffers are not registered",
            ));
        };
        let len = (len.first().copied().unwrap_or(0) as usize).min(input.len());
        let mut w = wire::Writer(SCRATCH.with(|s| std::mem::take(&mut *s.borrow_mut())));
        w.0.clear();
        let result = run(|| f(&mut wire::Reader::new(&input[..len]), &mut w));
        let keep = |w: wire::Writer| SCRATCH.with(|s| *s.borrow_mut() = w.0);
        match result {
            // A result of another shape than the TS type: JS runs the call through JSON.
            Err(e) if e.reason.starts_with(wire::MISMATCH) => {
                keep(w);
                return Ok(f64::NAN);
            }
            Err(e) => {
                keep(w);
                let mut m = wire::Writer::default();
                m.string16(&e.reason);
                // SAFETY: the call is synchronous; JS does not touch `output` until it returns.
                let out = unsafe { output.as_mut() };
                if m.0.len() > out.len() {
                    return Err(e);
                }
                out[..m.0.len()].copy_from_slice(&m.0);
                return Ok(f64::INFINITY);
            }
            Ok(()) => {}
        }
        // SAFETY: the call is synchronous; JS does not touch `output` until it returns.
        let out = unsafe { output.as_mut() };
        let n = w.0.len();
        if n > out.len() {
            PENDING.with(|p| *p.borrow_mut() = w.0);
            return Ok(-(n as f64));
        }
        out[..n].copy_from_slice(&w.0);
        keep(w);
        Ok(n as f64)
    })
}

static S_PARSE_ITEM_OUT: wire::Schema = wire::Schema::Dyn;

/// `parseItem` over the binary wire.
#[napi(js_name = "parseItemWire")]
pub fn parse_item_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let clipboard: String = r.string16()?;
        let out = &port::parse_item(clipboard)?;
        wire::write_value(w, out, &S_PARSE_ITEM_OUT)?;
        Ok(())
    })
}

static S_ITEM_PRESETS_1: wire::Schema = wire::Schema::Dyn;
static S_ITEM_PRESETS_OUT: wire::Schema = wire::Schema::Dyn;

/// `itemPresets` over the binary wire.
#[napi(js_name = "itemPresetsWire")]
pub fn item_presets_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let clipboard: String = r.string16()?;
        let opts: serde_json::Value = wire::read_value(r, &S_ITEM_PRESETS_1)?;
        let out = &port::item_presets(clipboard, opts)?;
        wire::write_value(w, out, &S_ITEM_PRESETS_OUT)?;
        Ok(())
    })
}

static S_TRADE_REQUEST_1: wire::Schema = wire::Schema::Dyn;
static S_TRADE_REQUEST_3: wire::Schema = wire::Schema::Dyn;
static S_TRADE_REQUEST_OUT: wire::Schema = wire::Schema::Dyn;

/// `tradeRequest` over the binary wire.
#[napi(js_name = "tradeRequestWire")]
pub fn trade_request_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let clipboard: String = r.string16()?;
        let opts: serde_json::Value = wire::read_value(r, &S_TRADE_REQUEST_1)?;
        let preset_index: f64 = r.f64()?;
        let tweak: serde_json::Value = wire::read_value(r, &S_TRADE_REQUEST_3)?;
        let out = &port::trade_request(clipboard, opts, preset_index, tweak)?;
        wire::write_value(w, out, &S_TRADE_REQUEST_OUT)?;
        Ok(())
    })
}

static S_BULK_TRADE_REQUEST_1: wire::Schema = wire::Schema::Dyn;
static S_BULK_TRADE_REQUEST_OUT: wire::Schema = wire::Schema::Dyn;

/// `bulkTradeRequest` over the binary wire.
#[napi(js_name = "bulkTradeRequestWire")]
pub fn bulk_trade_request_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let clipboard: String = r.string16()?;
        let opts: serde_json::Value = wire::read_value(r, &S_BULK_TRADE_REQUEST_1)?;
        let have: Vec<String> = r.list(|r| r.string16())?;
        let out = &port::bulk_trade_request(clipboard, opts, have)?;
        wire::write_value(w, out, &S_BULK_TRADE_REQUEST_OUT)?;
        Ok(())
    })
}

static S_LISTING_DISPLAY_ITEM_OUT: wire::Schema = wire::Schema::Dyn;

/// `listingDisplayItem` over the binary wire.
#[napi(js_name = "listingDisplayItemWire")]
pub fn listing_display_item_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let listing_json: String = r.string16()?;
        let out = &port::listing_display_item(listing_json)?;
        wire::write_value(w, out, &S_LISTING_DISPLAY_ITEM_OUT)?;
        Ok(())
    })
}
