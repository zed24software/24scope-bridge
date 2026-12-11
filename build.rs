fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/icon.ico")
        .set("ProductName", "24Scope Bridge")
        .set("FileDescription", "Bridge application connecting 24scope to Discord")
        .set("LegalCopyright", "Zedruc and awdev_");
    res.compile().expect("failed to embed Windows resources");
}
