//! Embeds the Rexuiz icon in the Windows .exe (its file, taskbar and
//! window icon), from packaging/rexuiz-viewer.ico. Other systems take
//! their icon from their packages. A missing resource compiler only
//! warns: the .exe then has the default icon.
fn main() {
    println!("cargo:rerun-if-changed=packaging/rexuiz-viewer.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("packaging/rexuiz-viewer.ico");
        if let Err(e) = res.compile() {
            println!("cargo:warning=the .exe keeps the default icon: {e}");
        }
    }
}
