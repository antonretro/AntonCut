fn main() {
    println!("cargo:rerun-if-changed=assets/antoncut.ico");
    println!("cargo:rerun-if-changed=assets/antoncut.rc");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("assets/antoncut.rc", embed_resource::NONE)
            .manifest_optional()
            .expect("embed AntonCut icon");
    }
}
