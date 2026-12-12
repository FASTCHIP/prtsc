fn main() {
    println!("cargo:rerun-if-changed=assets/app_icon.ico");
    #[cfg(windows)]
    embed_icon();
}

#[cfg(windows)]
fn embed_icon() {
    let mut res = winres::WindowsResource::new();
    res.set_icon("assets/app_icon.ico")
        .set("ProductName", env!("CARGO_PKG_NAME"))
        .set("InternalName", env!("CARGO_PKG_NAME"))
        .set("OriginalFilename", "prtsc.exe")
        .set("FileDescription", "prtsc")
        .set("CompanyName", "FASTCHIP");
    res.compile().expect("winres compile");
}
