fn main() {
    if std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("wasm32") {
        // The stack stands before the data, so running out of it stops the
        // engine instead of overwriting its memory.
        println!("cargo:rustc-link-arg-cdylib=--stack-first");
        println!("cargo:rustc-link-arg-cdylib=-zstack-size=8388608");
    }
}
