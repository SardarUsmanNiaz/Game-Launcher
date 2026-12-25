fn main() {
    println!("cargo:rerun-if-changed=../../assets/arcglow.ico");
    winresource::WindowsResource::new()
        .set_icon_with_id("../../assets/arcglow.ico", "1")
        .set("ProductName", "Arcglow")
        .set("FileDescription", "Arcglow background helper")
        .compile()
        .expect("the Windows resources have to compile");
}
