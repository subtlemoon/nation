// Embeds the app icon and version info (shown in Explorer, Task Manager and Apps & features)
// into the Windows executable.
fn main() {
    println!("cargo:rerun-if-changed=icons/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("icons/icon.ico")
            .set("ProductName", "Nation")
            .set("FileDescription", "Nation")
            .set("CompanyName", "subtlemoon")
            .set("LegalCopyright", "© subtlemoon");
        res.compile().expect("failed to embed Windows resources");
    }
}
