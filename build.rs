fn main() {
    println!("cargo:rerun-if-changed=simge.ico");
    // Yazdırma kitaplıkları açılışta değil, ilk kullanımda yüklensin.
    for dll in ["d3d11", "comdlg32", "prntvpt"] {
        println!("cargo:rustc-link-arg-bins=/DELAYLOAD:{dll}.dll");
    }
    println!("cargo:rustc-link-arg-bins=delayimp.lib");
    // Kitaplıklar yalnızca Windows klasöründen aransın (0x800: LOAD_LIBRARY_SEARCH_SYSTEM32).
    println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
    winresource::WindowsResource::new()
        .set_icon("simge.ico")
        .set("FileDescription", "MdOku")
        .set("ProductName", "MdOku")
        .compile()
        .expect("kaynak derlenemedi");
}
