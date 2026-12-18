//! Gives the exe the Exiluator icon, and its build number (`BUILD`) for the updater.
fn main() {
    println!("cargo:rerun-if-changed=BUILD");
    println!("cargo:rerun-if-changed=update-key.pub");
    let build = std::fs::read_to_string("BUILD").unwrap_or_default();
    println!("cargo:rustc-env=EXILUATOR_BUILD={}", build.trim());
    println!("cargo:rerun-if-changed=icon.rc");
    println!("cargo:rerun-if-changed=../assets/exiluator.ico");
    embed_resource::compile("icon.rc", embed_resource::NONE)
        .manifest_optional()
        .expect("the icon resource compiles");
}
