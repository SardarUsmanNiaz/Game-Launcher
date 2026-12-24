fn main() {
    println!("cargo:rerun-if-changed=../../assets/marquee.ico");
    winresource::WindowsResource::new()
        .set_icon_with_id("../../assets/marquee.ico", "1")
        .set("ProductName", "Marquee")
        .set("FileDescription", "Marquee background helper")
        .compile()
        .expect("the Windows resources have to compile");
}
