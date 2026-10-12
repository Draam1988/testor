fn main() {
    // Сайт ученика вшивается в бинарник (rust-embed) — пересобирать при его изменении.
    println!("cargo:rerun-if-changed=../../student/dist");
    tauri_build::build()
}
