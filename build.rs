fn main() {
    println!("cargo:rerun-if-changed=assets/gainforge.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new()
            .set_icon("assets/gainforge.ico")
            .set("ProductName", "GainForge")
            .set("FileDescription", "GainForge — band practice recorder")
            .set("LegalCopyright", "MIT")
            .compile()
            .expect("embed GainForge icon");
    }
}
