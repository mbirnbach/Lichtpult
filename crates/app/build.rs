//! Gives the Windows program its icon and the details Windows shows about it.

fn main() {
    println!("cargo:rerun-if-changed=../../assets/Lichtwerk.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut r = winresource::WindowsResource::new();
        r.set_icon("../../assets/Lichtwerk.ico")
            .set("ProductName", "Lichtwerk")
            .set("FileDescription", "Lichtwerk")
            .set("OriginalFilename", "Lichtwerk.exe")
            .set("LegalCopyright", "GPL 3 or later");
        r.compile().expect("the icon goes into the program");
    }
}
