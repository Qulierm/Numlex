use std::path::Path;
use std::{env, fs};

fn main() {
    embed_plugin();
    tauri_build::build();
}

/// Puts the built Obsidian plugin into the app. Without one the app still builds,
/// unless `NUMLEX_REQUIRE_PLUGIN` is set, as it is for releases.
fn embed_plugin() {
    let source = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../obsidian/dist");
    // The manifest comes last: Obsidian looks for it to find a plugin.
    let files = ["main.js", "styles.css", "manifest.json"].map(|name| (name, source.join(name)));
    println!("cargo:rerun-if-env-changed=NUMLEX_REQUIRE_PLUGIN");
    for (_, path) in &files {
        println!("cargo:rerun-if-changed={}", path.display());
    }
    let code = if files.iter().all(|(_, path)| path.is_file()) {
        let entries: String =
            files.iter().map(|(name, path)| format!("({name:?}, include_bytes!({path:?})),")).collect();
        format!("&[{entries}]")
    } else if env::var_os("NUMLEX_REQUIRE_PLUGIN").is_some() {
        panic!("No Obsidian plugin in {}: run its engine and build scripts first", source.display());
    } else {
        "&[]".into()
    };
    fs::write(Path::new(&env::var("OUT_DIR").unwrap()).join("plugin.rs"), code).unwrap();
}
