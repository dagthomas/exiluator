//! Exiled Exchange 2 with its Electron main process replaced by Rust (Windows only).
//!
//! The web UI in `renderer/` is unchanged: it is served from this process over HTTP, shown
//! in a transparent WebView2 window laid over the game, and talks to the code here through
//! the same WebSocket events as before.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bus;
mod clipboard;
mod core;
mod game_config;
mod game_window;
mod input;
/// The gated port of `ipc/`, shared with the crate rust-anything checks.
#[path = "../../ipc-rs/src/port.rs"]
mod ipc_port;
mod keys;
mod overlay_win;
mod server;
mod update;

use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context, Result};
use tao::dpi::PhysicalSize;
use tao::event::{Event, StartCause};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::platform::windows::{WindowBuilderExtWindows, WindowExtWindows};
use tao::window::{Window, WindowBuilder};
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};
use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HWND};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    MB_ICONERROR, MB_ICONINFORMATION, MB_OK, MESSAGEBOX_STYLE, MessageBoxW,
};
use windows::core::{HSTRING, w};
use wry::{WebContext, WebView, WebViewBuilder};

use crate::bus::Bus;
use crate::core::{Core, Msg, UiCmd};

const APP_NAME: &str = "Exiluator";
const ICON: &[u8] = include_bytes!("../../assets/exiluator.png");

const MENU_SETTINGS: &str = "settings";
const MENU_BROWSER: &str = "browser";
const MENU_CONFIG_FOLDER: &str = "config-folder";
const MENU_QUIT: &str = "quit";
const MENU_RESTART: &str = "restart-update";

struct Args {
    no_overlay: bool,
    host: String,
    port: u16,
}

/// `--no-overlay` and `--listen=[host][:port]`, as the original takes them.
fn parse_args() -> Args {
    let mut args = Args {
        no_overlay: false,
        host: "127.0.0.1".to_owned(),
        port: 0,
    };
    for arg in std::env::args().skip(1) {
        if arg == "--no-overlay" {
            args.no_overlay = true;
        } else if let Some(listen) = arg.strip_prefix("--listen=") {
            let (host, port) = listen.split_once(':').unwrap_or((listen, ""));
            if !host.is_empty() {
                args.host = host.to_owned();
            }
            if let Ok(port) = port.parse() {
                args.port = port;
            }
        }
    }
    args
}

fn data_dir() -> Result<PathBuf> {
    Ok(dirs::config_dir()
        .context("no application data folder")?
        .join("poepricecheck")
        .join("apt-data"))
}

/// False when another instance already runs.
fn acquire_single_instance() -> bool {
    // SAFETY: creates a named mutex from a static wide string; the handle is kept for the
    // life of the process on purpose, which is what holds the name.
    unsafe {
        let created = CreateMutexW(None, true, w!("poepricecheck-single-instance"));
        created.is_ok() && GetLastError() != ERROR_ALREADY_EXISTS
    }
}

fn message_box(title: &str, message: &str, style: MESSAGEBOX_STYLE) {
    let title = HSTRING::from(title);
    let message = HSTRING::from(message);
    // A modal box blocks its thread, so it gets one of its own.
    std::thread::spawn(move || {
        // SAFETY: both strings are valid, NUL-terminated and outlive the call.
        unsafe { MessageBoxW(None, &message, &title, style | MB_OK) };
    });
}

/// Opens a folder in Explorer or a URL in the default browser.
fn open_in_shell(target: &str) {
    // Not `explorer <target>`: given a URL it does not parse as one (a space in a league
    // name, quoting), it opens the Documents folder instead. ShellExecute does not.
    let is_url = target.starts_with("http://") || target.starts_with("https://");
    let target = HSTRING::from(if is_url { target.replace(' ', "%20") } else { target.to_owned() });
    // ShellExecute can block for a moment while the program starts: keep it off the loop.
    std::thread::spawn(move || {
        // SAFETY: both strings are valid, NUL-terminated and outlive the call.
        unsafe {
            windows::Win32::UI::Shell::ShellExecuteW(
                None,
                w!("open"),
                &target,
                None,
                None,
                windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL,
            );
        }
    });
}

/// The first argument that makes this exe the price window instead of the app.
const PRICE_UI_FLAG: &str = "--price-ui";

/// Starts the native price window (`rust/price-ui`), which is built into this exe: it runs
/// again with `--price-ui`. `POEPRICECHECK_PRICE_UI=<path>` runs a separately built
/// `price-ui.exe` instead (for working on the window); `POEPRICECHECK_PRICE_UI=off` keeps
/// the price check in the web UI.
fn spawn_price_ui(port: u16) -> Option<std::process::Child> {
    let chosen = std::env::var_os("POEPRICECHECK_PRICE_UI");
    if chosen.as_deref() == Some(std::ffi::OsStr::new("off")) {
        return None;
    }
    let mut command = match chosen {
        Some(path) => std::process::Command::new(path),
        None => {
            let mut own = std::process::Command::new(std::env::current_exe().ok()?);
            own.arg(PRICE_UI_FLAG);
            own
        }
    };
    command.arg(format!("--port={port}")).spawn().ok()
}

fn hwnd(window: &Window) -> HWND {
    HWND(window.hwnd() as *mut std::ffi::c_void)
}

fn build_tray(proxy: &EventLoopProxy<UiCmd>) -> Result<(TrayIcon, Menu)> {
    let menu = Menu::new();
    menu.append_items(&[
        &MenuItem::with_id(MENU_SETTINGS, "Settings/League", true, None),
        &MenuItem::with_id(MENU_BROWSER, "Open in Browser", true, None),
        &PredefinedMenuItem::separator(),
        &MenuItem::with_id(MENU_CONFIG_FOLDER, "Open config folder", true, None),
        &MenuItem::with_id(MENU_QUIT, "Quit", true, None),
    ])?;

    let proxy = proxy.clone();
    MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
        let _ = proxy.send_event(UiCmd::Tray(format!("menu:{}", event.id.0)));
    })));

    let image = decode_png(ICON).context("icon.png is not a readable PNG")?;
    let icon = TrayIconBuilder::new()
        .with_menu(Box::new(menu.clone()))
        .with_tooltip(format!("{APP_NAME} v{} build {}", env!("CARGO_PKG_VERSION"), update::BUILD.trim()))
        .with_icon(Icon::from_rgba(image.rgba, image.width, image.height)?)
        .build()?;
    Ok((icon, menu))
}

struct Image {
    rgba: Vec<u8>,
    width: u32,
    height: u32,
}

fn decode_png(bytes: &[u8]) -> Option<Image> {
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut reader = decoder.read_info().ok()?;
    let mut buffer = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buffer).ok()?;
    buffer.truncate(info.buffer_size());
    let rgba = match info.color_type {
        png::ColorType::Rgba => buffer,
        png::ColorType::Rgb => buffer
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect(),
        _ => return None,
    };
    Some(Image {
        rgba,
        width: info.width,
        height: info.height,
    })
}

fn main() -> Result<()> {
    // The price window is this same exe started again with `--price-ui`: one file to ship,
    // two processes, as its window and the overlay each want their own UI thread.
    let mut rest = std::env::args().skip(1);
    if rest.next().as_deref() == Some(PRICE_UI_FLAG) {
        return price_ui::run(rest.collect());
    }
    // The restart after an update: the old process is still closing.
    if let Some(pid) = std::env::args().find_map(|a| a.strip_prefix("--wait-for=").and_then(|p| p.parse().ok())) {
        update::wait_for(pid);
    }
    if !acquire_single_instance() {
        return Ok(());
    }
    update::clean_up();
    let args = parse_args();
    let data_dir = data_dir()?;

    let event_loop = EventLoopBuilder::<UiCmd>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    // The overlay window: frameless, transparent, above everything, never in the taskbar.
    let window = if args.no_overlay {
        None
    } else {
        Some(
            WindowBuilder::new()
                .with_title(format!("{APP_NAME} overlay"))
                .with_decorations(false)
                .with_transparent(true)
                .with_always_on_top(true)
                .with_visible(false)
                .with_focused(false)
                .with_skip_taskbar(true)
                .with_undecorated_shadow(false)
                .with_inner_size(PhysicalSize::new(800, 600))
                .build(&event_loop)?,
        )
    };
    if let Some(window) = &window {
        overlay_win::strip_frame(hwnd(window));
        overlay_win::suppress_caption_painting(hwnd(window));
    }
    let overlay = window.as_ref().map_or(0, WindowExtWindows::hwnd);
    let scale = window.as_ref().map_or(1.0, |window| {
        // SAFETY: takes a handle of a window this thread owns.
        f64::from(unsafe { GetDpiForWindow(hwnd(window)) }.max(96)) / 96.0
    });

    // The server, the logic thread and the input hooks.
    let listener = TcpListener::bind((args.host.as_str(), args.port))
        .with_context(|| format!("cannot listen on {}:{}", args.host, args.port))?;
    listener.set_nonblocking(true)?;
    let port = listener.local_addr()?.port();

    let bus = Arc::new(Bus::default());
    let (core_tx, core_rx) = std::sync::mpsc::channel::<Msg>();
    let state = server::AppState {
        bus: Arc::clone(&bus),
        core: core_tx.clone(),
        data_dir: data_dir.clone(),
        http: server::http_client()?,
    };

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    runtime.spawn(async move {
        let served = async {
            let listener = tokio::net::TcpListener::from_std(listener)?;
            axum::serve(listener, server::router(state)).await
        }
        .await;
        if let Err(error) = served {
            eprintln!("server stopped: {error}");
        }
    });

    update::spawn(&runtime, server::http_client()?, Arc::clone(&bus), proxy.clone());

    let core = Core::new(
        Arc::clone(&bus),
        proxy.clone(),
        core_tx.clone(),
        data_dir.clone(),
        overlay,
        scale,
    );
    std::thread::Builder::new()
        .name("core".to_owned())
        .spawn(move || core.run(core_rx))?;
    input::spawn(core_tx);
    // It ends by itself when this process closes its socket.
    let _price_ui = spawn_price_ui(port);

    bus.log(&format!(
        "info Windows / v{} (Rust shell)",
        env!("CARGO_PKG_VERSION")
    ));

    // The web UI. It checks the user agent for "Electron" to know it runs as the overlay.
    let url = format!("http://localhost:{port}/index.html");
    let mut web_context = WebContext::new(Some(data_dir.join("webview")));
    let webview: Option<WebView> = match &window {
        Some(window) => Some(
            WebViewBuilder::new_with_web_context(&mut web_context)
                .with_transparent(true)
                .with_user_agent(format!(
                    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like \
                     Gecko) poepricecheck/{} Chrome/144.0.0.0 Electron/40.0.0 Safari/537.36",
                    env!("CARGO_PKG_VERSION")
                ))
                .with_new_window_req_handler(|url, _features| {
                    open_in_shell(&url);
                    wry::NewWindowResponse::Deny
                })
                .with_navigation_handler(move |target| {
                    let local = target.starts_with(&format!("http://localhost:{port}/"));
                    if !local {
                        open_in_shell(&target);
                    }
                    local
                })
                .with_url(&url)
                .build(window)?,
        ),
        None => {
            open_in_shell(&url);
            None
        }
    };

    let mut tray: Option<TrayIcon> = None;
    let mut tray_menu: Option<Menu> = None;
    let mut overlay_key = "Shift + Space".to_owned();

    event_loop.run(move |event, _target, control_flow| {
        *control_flow = ControlFlow::Wait;
        // Held here so the runtime and the webview live as long as the event loop.
        let _keep = (&runtime, &webview);

        match event {
            Event::NewEvents(StartCause::Init) => match build_tray(&proxy) {
                Ok((icon, menu)) => {
                    tray = Some(icon);
                    tray_menu = Some(menu);
                }
                Err(error) => bus.log(&format!("error [Tray] {error}")),
            },
            Event::UserEvent(cmd) => match cmd {
                UiCmd::SetBounds(bounds) => {
                    if let Some(window) = &window {
                        overlay_win::set_bounds(hwnd(window), bounds);
                    }
                }
                UiCmd::ShowInactive => {
                    if let Some(window) = &window {
                        overlay_win::show_inactive(hwnd(window));
                    }
                }
                UiCmd::Hide => {
                    if let Some(window) = &window {
                        overlay_win::hide(hwnd(window));
                    }
                }
                UiCmd::IgnoreMouse(ignore) => {
                    if let Some(window) = &window {
                        overlay_win::set_ignore_mouse(hwnd(window), ignore);
                    }
                }
                UiCmd::FocusOverlay => {
                    if let Some(window) = &window {
                        overlay_win::focus(hwnd(window));
                    }
                    if let Some(webview) = &webview {
                        let _ = webview.focus();
                    }
                }
                UiCmd::ErrorBox { title, message } => {
                    message_box(&title, &message, MB_ICONERROR);
                }
                UiCmd::Tray(action) => match action.strip_prefix("menu:") {
                    Some(MENU_SETTINGS) => message_box(
                        "Settings",
                        &format!(
                            "Open Path of Exile 2 and press \"{overlay_key}\". Click on the button with cog icon there."
                        ),
                        MB_ICONINFORMATION,
                    ),
                    Some(MENU_BROWSER) => open_in_shell(&format!("http://localhost:{port}")),
                    Some(MENU_CONFIG_FOLDER) => {
                        let _ = std::fs::create_dir_all(&data_dir);
                        open_in_shell(&data_dir.to_string_lossy());
                    }
                    Some(MENU_QUIT) => *control_flow = ControlFlow::Exit,
                    Some(MENU_RESTART) => {
                        update::restart();
                        *control_flow = ControlFlow::Exit;
                    }
                    Some(_) => {}
                    // Not a menu click: the overlay key changed, for the settings hint.
                    None => overlay_key = action,
                },
                UiCmd::Quit => *control_flow = ControlFlow::Exit,
                UiCmd::UpdateReady(build) => {
                    // Quietly: a box would pull the game out of fullscreen.
                    if let Some(menu) = &tray_menu {
                        let item = MenuItem::with_id(MENU_RESTART, format!("Restart to update (build {build})"), true, None);
                        let _ = menu.insert(&item, 0);
                    }
                    if let Some(tray) = &tray {
                        let _ = tray.set_tooltip(Some(format!("{APP_NAME}: build {build} is ready, restart from this menu")));
                    }
                }
            },
            Event::LoopDestroyed => {
                // Removes the icon from the notification area.
                tray.take();
            }
            _ => {}
        }
    });
}
