//! The price window on its own: `price-ui.exe --port <app port>`. The app normally runs
//! the same code from its own exe (`poepricecheck.exe --price-ui`); this one is for working
//! on the window without rebuilding the app.

#![windows_subsystem = "windows"]

fn main() -> anyhow::Result<()> {
    price_ui::run(std::env::args().skip(1).collect())
}
