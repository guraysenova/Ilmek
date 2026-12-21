fn main() {
    #[cfg(target_os = "macos")]
    if std::env::var("TARGET").unwrap().ends_with("apple-darwin") {
        println!("cargo:rerun-if-changed=src/notifications.m");
        cc::Build::new()
            .file("src/notifications.m")
            .flag("-fobjc-arc")
            .flag("-fblocks")
            .compile("dashboard_notifications");
        println!("cargo:rustc-link-lib=framework=UserNotifications");
        println!("cargo:rustc-link-lib=framework=Foundation");
    }
    println!("cargo:rerun-if-changed=assets/ilmek.res");
    if std::env::var("TARGET").unwrap().ends_with("windows-msvc") {
        let resource = std::fs::canonicalize("assets/ilmek.res").unwrap();
        println!("cargo:rustc-link-arg={}", resource.display());
    }
}
