// The app icons are committed under icons/ (the "FL" mark; Windows needs
// icons/icon.ico to build its resource file).
//
// Windows: Tauri needs the Common Controls v6 manifest. tauri-build's default
// puts it in the app's resource file, which only the app binary links, so a
// test binary that uses Tauri's mock runtime fails to start
// (STATUS_ENTRYPOINT_NOT_FOUND). The same manifest (windows-app-manifest.xml,
// tauri-build's own) is instead embedded by the linker into every binary.
fn main() {
    let msvc = std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    let mut windows = tauri_build::WindowsAttributes::new();
    if msvc {
        let manifest = std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap())
            .join("windows-app-manifest.xml");
        println!("cargo:rerun-if-changed={}", manifest.display());
        println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg=/MANIFESTINPUT:{}", manifest.display());
        // A linker warning about the manifest is an error, not a silent omission.
        println!("cargo:rustc-link-arg=/WX");
        windows = tauri_build::WindowsAttributes::new_without_app_manifest();
    }
    tauri_build::try_build(tauri_build::Attributes::new().windows_attributes(windows))
        .expect("tauri-build failed");
}
