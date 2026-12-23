#[path = "build/icons.rs"]
mod icons;

fn main() {
    // update.rs bakes this in with option_env! (formal vs test build).
    println!("cargo:rerun-if-env-changed=ZOCKET_BUILD_TAG");
    let out = std::env::var("OUT_DIR").expect("OUT_DIR");
    let out = std::path::PathBuf::from(out);

    let sprite_path = "icons/rocketchat-0.74.3-icons.svg";
    println!("cargo:rerun-if-changed={sprite_path}");
    println!("cargo:rerun-if-changed=build/icons.rs");
    let sprite = std::fs::read_to_string(sprite_path).expect("read icon sprite");
    let symbols = icons::parse_sprite(&sprite);
    std::fs::write(out.join("icons.slint"), icons::slint_source(&symbols))
        .expect("write icons.slint");
    std::fs::write(out.join("icons.rs"), icons::rust_source(&symbols)).expect("write icons.rs");
    std::fs::write(out.join("icon_svgs.rs"), icons::svg_source(&symbols))
        .expect("write icon_svgs.rs");

    let config = slint_build::CompilerConfiguration::new().with_include_paths(vec![out.clone()]);
    slint_build::compile_with_config("ui/app.slint", config).expect("compile app.slint");

    let target = std::env::var("TARGET").unwrap_or_default();
    if target.contains("windows") {
        let mut res = winres::WindowsResource::new();
        if target.contains("gnu") {
            res.set_windres_path("x86_64-w64-mingw32-windres");
            res.set_ar_path("x86_64-w64-mingw32-ar");
        }
        res.set_icon("icons/zocket.ico");
        // Task Manager's Apps list shows FileDescription, not the exe name.
        res.set("FileDescription", "Zocket.Chat");
        res.set("ProductName", "Zocket.Chat");
        // The formal version (0.1.0), in both the string table and the
        // fixed file info, even for test builds: the test number lives
        // in the About dialog and the update tag, not here.
        let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.1.0".into());
        res.set("FileVersion", &version);
        res.set("ProductVersion", &version);
        let mut parts = version.split('.').map(|part| part.parse::<u64>().unwrap_or(0));
        let packed = (parts.next().unwrap_or(0) << 48)
            | (parts.next().unwrap_or(0) << 32)
            | (parts.next().unwrap_or(0) << 16);
        res.set_version_info(winres::VersionInfo::FILEVERSION, packed);
        res.set_version_info(winres::VersionInfo::PRODUCTVERSION, packed);
        res.compile().expect("embed Windows icon");
        // The MinGW linker drops libresource.a because nothing references it.
        if target.contains("gnu") {
            println!("cargo:rustc-link-arg={}/resource.o", out.display());
        }
    }
}
