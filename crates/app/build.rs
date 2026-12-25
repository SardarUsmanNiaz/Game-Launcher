fn main() {
    slint_build::compile("ui/main.slint").expect("the interface has to compile");
    println!("cargo:rerun-if-changed=../../assets/arcglow.ico");
    println!("cargo:rerun-if-changed=arcglow.manifest");
    winresource::WindowsResource::new()
        .set_icon_with_id("../../assets/arcglow.ico", "1")
        .set("ProductName", "Arcglow")
        .set("FileDescription", "Arcglow")
        .set_manifest_file("arcglow.manifest")
        .compile()
        .expect("the Windows resources have to compile");
}
