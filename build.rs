fn main() {
    println!("cargo:rerun-if-changed=assets");
    println!("cargo:rerun-if-changed=rigly.manifest");
    let mut r = winresource::WindowsResource::new();
    r.set_icon("assets/rigly.ico").set("ProductName", "Rigly").set("FileDescription", "Rigly").set("CompanyName", "Jakob Traxler").set("LegalCopyright", "Jakob Traxler").set_language(0x0C07);
    r.set_manifest_file("rigly.manifest");
    r.compile().expect("Windows-Ressourcen");
}
