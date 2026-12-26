fn main() {
    // The UI can only load files inside frontendDist, so copy the logo there.
    println!(“cargo:rerun-if-changed=../assets/logo.png”);
    std::fs::copy(“../assets/logo.png”, “../ui/logo.png”).expect(“copy assets/logo.png”);
    tauri_build::build()
}

