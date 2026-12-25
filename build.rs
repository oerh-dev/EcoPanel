fn main() {
    slint_build::compile("ui/panel.slint").expect("ui/panel.slint");
    println!("cargo:rerun-if-changed=assets");
    let mut r = winresource::WindowsResource::new();
    r.set_icon_with_id("assets/ecopanel.ico", "1");
    r.set_icon_with_id("assets/ecopanel-saver.ico", "2");
    r.set("ProductName", "EcoPanel");
    r.set("FileDescription", "EcoPanel");
    r.set("CompanyName", "Omar Ernesto Rivera Hernández");
    r.set("LegalCopyright", "© 2026 Omar Ernesto Rivera Hernández");
    r.compile().expect("recursos de Windows");
}
