//! Icon and version of `mahcode-launcher.exe`, which the Start menu, the taskbar
//! and Settings > Apps show.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=mahcode.ico");
    println!("cargo:rerun-if-changed=../VERSION");
    // The resource compiler is part of the Windows SDK.
    if !cfg!(windows) || std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let version = std::fs::read_to_string("../VERSION").expect("../VERSION");
    let mut resource = winresource::WindowsResource::new();
    resource
        .set_icon("mahcode.ico")
        .set("ProductName", "mahcode")
        .set("FileDescription", "mahcode")
        .set("ProductVersion", version.trim())
        .set("FileVersion", version.trim());
    resource.compile().expect("cannot compile the Windows resource");
}
