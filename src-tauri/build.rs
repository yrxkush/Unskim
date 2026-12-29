fn main() {
    #[cfg(target_os = "macos")]
    {
        println!("cargo:rerun-if-changed=macos/pdf_helper.m");
        cc::Build::new()
            .file("macos/pdf_helper.m")
            .flag("-fobjc-arc")
            .compile("md_pdf_helper");
        println!("cargo:rustc-link-lib=framework=WebKit");
        println!("cargo:rustc-link-lib=framework=Foundation");
    }
    tauri_build::build()
}
