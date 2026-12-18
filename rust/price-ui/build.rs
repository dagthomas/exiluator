//! Gives the exe the Exiluator icon, and builds in the game icons of `assets/icons`
//! (fetched by `rust/craft/tools/fetch-icons.mjs`).
use std::fmt::Write;

fn main() {
    println!("cargo:rerun-if-changed=icon.rc");
    println!("cargo:rerun-if-changed=../assets/exiluator.ico");
    embed_resource::compile("icon.rc", embed_resource::NONE)
        .manifest_optional()
        .expect("the icon resource compiles");

    // `GAME_ICONS`: each icon file's name and bytes; `GAME_ICON_INDEX`: item name → file.
    println!("cargo:rerun-if-changed=assets/icons");
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets").join("icons");
    let mut files: Vec<String> = std::fs::read_dir(&dir)
        .map(|entries| {
            entries
                .filter_map(|e| e.ok()?.file_name().into_string().ok())
                .filter(|name| name.ends_with(".png"))
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    let mut code = String::from("pub static GAME_ICONS: &[(&str, &[u8])] = &[\n");
    for file in &files {
        let path = dir.join(file);
        writeln!(code, "    ({file:?}, include_bytes!({:?})),", path.display().to_string()).unwrap();
    }
    code.push_str("];\n");
    let index = dir.join("index.json");
    if index.exists() {
        writeln!(code, "pub static GAME_ICON_INDEX: &str = include_str!({:?});", index.display().to_string()).unwrap();
    } else {
        code.push_str("pub static GAME_ICON_INDEX: &str = \"{}\";\n");
    }
    let out = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("game_icons.rs");
    std::fs::write(out, code).expect("writing game_icons.rs");
}
