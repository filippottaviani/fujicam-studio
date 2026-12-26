fn main() {
    println!("cargo:rerun-if-changed=src/dshow_filter.cpp");

    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "windows" {
        return;
    }

    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    let mut build = cc::Build::new();
    build.cpp(true).file("src/dshow_filter.cpp");

    if target_env == "gnu" {
        build
            .flag("-std=c++20")
            .flag("-fno-exceptions")
            .flag("-fno-rtti")
            .flag("-Wno-non-virtual-dtor")
            .flag("-O2");
        println!("cargo:rustc-cdylib-link-arg=-static-libgcc");
        println!("cargo:rustc-cdylib-link-arg=-static-libstdc++");
    } else {
        build.flag("/std:c++20").flag("/EHsc-").flag("/GR-").flag("/O2");
    }

    build.compile("fujicam_dshow_cpp");

    println!("cargo:rustc-link-lib=strmiids");
    println!("cargo:rustc-link-lib=uuid");
    println!("cargo:rustc-link-lib=ole32");
    println!("cargo:rustc-link-lib=oleaut32");
    println!("cargo:rustc-link-lib=advapi32");
    println!("cargo:rustc-link-lib=user32");
    println!("cargo:rustc-link-lib=gdi32");
}
