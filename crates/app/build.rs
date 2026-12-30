//! Gives the program its icon and version details. Only on Windows, which has the resource compiler.
fn main() {
    println!("cargo:rerun-if-changed=../../installer/undertone.ico");
    if cfg!(windows) {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("../../installer/undertone.ico");
        resource.set("ProductName", "Undertone");
        resource.set("FileDescription", "Undertone");
        resource.set("LegalCopyright", "GPL-3.0-or-later");
        resource.compile().expect("resource compiler");
    }
}
