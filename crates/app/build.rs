fn main() {
    slint_build::compile("ui/main.slint").expect("the interface has to compile");
    println!("cargo:rerun-if-changed=../../assets/marquee.ico");
    println!("cargo:rerun-if-changed=marquee.manifest");
    winresource::WindowsResource::new()
        .set_icon_with_id("../../assets/marquee.ico", "1")
        .set("ProductName", "Marquee")
        .set("FileDescription", "Marquee")
        .set_manifest_file("marquee.manifest")
        .compile()
        .expect("the Windows resources have to compile");
}
