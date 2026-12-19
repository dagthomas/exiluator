//! The native price-check window. The app runs it (as `poepricecheck.exe --price-ui
//! --port=<n>`, or this crate's own `price-ui.exe --port <n>`); it joins the app's event
//! socket, takes the item text of each price check, runs the ported price-check logic, asks
//! the trade site through the app's proxy, and shows the answer.

mod appraise;
mod bus;
mod craft_ui;
mod craft_window;
mod icons;
mod logic;
mod stat_colors;
mod trade;
mod ui;
mod view;
mod win;

use std::borrow::Cow;

use anyhow::{Context as _, Result};
use gpui::{
    App, Bounds, WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions, point, prelude::*, px, size,
};

/// The app's port from `--port=<n>` or `--port <n>` among `args`.
pub fn port_from(args: impl IntoIterator<Item = String>) -> Result<u16> {
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        if let Some(port) = arg.strip_prefix("--port=") {
            return port.parse().context("--port");
        }
        if arg == "--port" {
            return args.next().context("--port needs a value")?.parse().context("--port");
        }
    }
    anyhow::bail!("the price window needs --port <app port>")
}

fn load_fonts(cx: &App) {
    let fonts: Vec<Cow<'static, [u8]>> = vec![
        Cow::Borrowed(include_bytes!("../assets/fonts/archivoblack/ArchivoBlack-Regular.ttf")),
        Cow::Borrowed(include_bytes!("../assets/fonts/instrumentserif/InstrumentSerif-Regular.ttf")),
        Cow::Borrowed(include_bytes!("../assets/fonts/instrumentserif/InstrumentSerif-Italic.ttf")),
        Cow::Borrowed(include_bytes!("../assets/fonts/spacemono/SpaceMono-Regular.ttf")),
        Cow::Borrowed(include_bytes!("../assets/fonts/spacemono/SpaceMono-Bold.ttf")),
    ];
    if let Err(error) = cx.text_system().add_fonts(fonts) {
        log(&format!("fonts: {error:#}"));
    }
    let names = cx.text_system().all_font_names();
    let ours: Vec<&String> = names
        .iter()
        .filter(|n| ["Archivo", "Instrument", "Space Mono"].iter().any(|p| n.contains(p)))
        .collect();
    log(&format!("fonts found: {ours:?}"));
}

/// Appends a line to the file `POEPRICECHECK_UI_LOG` names, when it is set.
pub fn log(line: &str) {
    if let Some(path) = std::env::var_os("POEPRICECHECK_UI_LOG")
        && let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path)
    {
        use std::io::Write;
        let _ = writeln!(file, "{line}");
    }
}

/// With `<flag><item.txt>` among `args`: sends that item to a window shortly after start,
/// as if its hotkey had been pressed.
fn demo(args: &[String], flag: &str, to: &async_channel::Sender<bus::Incoming>, make: fn(String) -> bus::Incoming) -> Result<()> {
    if let Some(file) = args.iter().find_map(|a| a.strip_prefix(flag)) {
        let text = std::fs::read_to_string(file).with_context(|| file.to_owned())?.replace("\r\n", "\n");
        let to = to.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(1500));
            let _ = to.send_blocking(make(text));
        });
    }
    Ok(())
}

/// Runs the price and craft windows until the app goes away. `args` are the process's
/// arguments after the program name: `--port <n>`, `--demo=<item.txt>` to price that item
/// once, as if the hotkey had been pressed, and `--craft-demo=<item.txt>` to check it for
/// crafting.
pub fn run(args: Vec<String>) -> Result<()> {
    let port = port_from(args.iter().cloned())?;
    icons::PORT.store(port, std::sync::atomic::Ordering::Relaxed);
    let client = trade::Client::new(port)?;
    let craft_client = client.clone();
    let (tx, rx) = async_channel::unbounded();
    let (craft_tx, craft_rx) = async_channel::unbounded();
    demo(&args, "--demo=", &tx, bus::Incoming::PriceCheck)?;
    demo(&args, "--craft-demo=", &craft_tx, bus::Incoming::CraftCheck)?;
    bus::spawn(port, tx, craft_tx);

    gpui_platform::application().run(move |cx: &mut App| {
        load_fonts(cx);
        let bounds = Bounds::new(point(px(0.), px(0.)), size(px(view::WIDTH), px(view::HEIGHT)));
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: None,
                kind: WindowKind::PopUp,
                focus: false,
                show: true,
                // Moved by dragging its header (a drag area in the view).
                is_movable: true,
                // Lets the background be see-through; how much is the view's opacity.
                window_background: WindowBackgroundAppearance::Transparent,
                is_resizable: false,
                is_minimizable: false,
                ..Default::default()
            },
            move |window, cx| {
                let hwnd = win::hwnd_of(window);
                if let Some(hwnd) = hwnd {
                    hwnd.make_overlay();
                    hwnd.hide();
                }
                cx.new(|cx| view::PriceWindow::new(hwnd, client, rx, cx))
            },
        )
        .detach();
        let bounds = Bounds::new(point(px(0.), px(0.)), size(px(craft_window::WIDTH), px(craft_window::HEIGHT)));
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: None,
                kind: WindowKind::PopUp,
                focus: false,
                show: true,
                is_movable: true,
                window_background: WindowBackgroundAppearance::Transparent,
                is_resizable: false,
                is_minimizable: false,
                ..Default::default()
            },
            move |window, cx| {
                let hwnd = win::hwnd_of(window);
                if let Some(hwnd) = hwnd {
                    hwnd.make_overlay();
                    hwnd.hide();
                }
                cx.new(|cx| craft_window::CraftWindow::new(hwnd, craft_client, craft_rx, cx))
            },
        )
        .detach();
    });
    Ok(())
}
