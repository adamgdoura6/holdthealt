//! Gives the program its icon and version details. Only on Windows, which has the resource compiler.
fn main() {
    println!("cargo:rerun-if-changed=../../installer/holdthealt.ico");
    if cfg!(windows) {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("../../installer/holdthealt.ico");
        resource.set("ProductName", "HoldTheAlt");
        resource.set("FileDescription", "HoldTheAlt");
        resource.set("LegalCopyright", "GPL-3.0-or-later");
        resource.compile().expect("resource compiler");
    }
}
