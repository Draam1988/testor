fn main() {
    // Сайт ученика вшивается в бинарник (rust-embed) — пересобирать при его изменении.
    println!("cargo:rerun-if-changed=../../student/dist");

    let mut attributes = tauri_build::Attributes::new();
    let target = |name: &str| std::env::var(name).unwrap_or_default();
    if target("CARGO_CFG_TARGET_OS") == "windows" && target("CARGO_CFG_TARGET_ENV") == "msvc" {
        // Tauri вшивает манифест (Common Controls 6) только в саму программу. Без него exe с тестами
        // не запускается: STATUS_ENTRYPOINT_NOT_FOUND. Поэтому манифест свой и достаётся всем целям.
        attributes = attributes
            .windows_attributes(tauri_build::WindowsAttributes::new_without_app_manifest());
        let manifest = std::path::Path::new(&target("CARGO_MANIFEST_DIR")).join("windows-app-manifest.xml");
        println!("cargo:rerun-if-changed={}", manifest.display());
        println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg=/MANIFESTINPUT:{}", manifest.display());
    }
    tauri_build::try_build(attributes).expect("не удалось подготовить сборку Tauri");
}
