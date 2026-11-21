fn main() {
    slint_build::compile("ui/app.slint").expect("compile app.slint");
    let target = std::env::var("TARGET").unwrap_or_default();
    if target.contains("windows") {
        let mut res = winres::WindowsResource::new();
        res.set_windres_path("x86_64-w64-mingw32-windres");
        res.set_ar_path("x86_64-w64-mingw32-ar");
        res.set_icon("icons/zocket.ico");
        res.compile().expect("embed Windows icon");
        // The MinGW linker drops libresource.a because nothing references it.
        let out = std::env::var("OUT_DIR").unwrap_or_default();
        println!("cargo:rustc-link-arg={out}/resource.o");
    }
}
