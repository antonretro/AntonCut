fn main() {
    println!("cargo:rerun-if-changed=assets/antoncut.ico");
    println!("cargo:rerun-if-changed=assets/antoncut.rc");
    println!("cargo:rerun-if-changed=src");

    let stamp = build_stamp();
    println!("cargo:rustc-env=ANTONCUT_BUILD_STAMP={stamp}");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("assets/antoncut.rc", embed_resource::NONE)
            .manifest_optional()
            .expect("embed AntonCut icon");
    }
}

fn build_stamp() -> String {
    #[cfg(windows)]
    if let Ok(out) = std::process::Command::new("powershell")
        .args(["-NoProfile", "-Command", "Get-Date -Format 'yyyy-MM-dd HH:mm'"])
        .output()
    {
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !s.is_empty() {
                return s;
            }
        }
    }
    "local".into()
}
