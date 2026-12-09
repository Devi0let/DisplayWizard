//! Generates the executable icon and version metadata at build time.
//!
//! The artwork is drawn by `src/icon.rs`, which is included here rather than imported: a build
//! script is its own crate, and this way the icon in the tray and the icon on the shortcut come
//! from the same code with no binary asset checked into the repository.

#[cfg(windows)]
include!("src/icon.rs");

fn main() {
    println!("cargo:rerun-if-changed=src/icon.rs");
    println!("cargo:rerun-if-changed=build.rs");

    #[cfg(windows)]
    embed_icon();
}

#[cfg(windows)]
fn embed_icon() {
    let out_dir = std::env::var("OUT_DIR").expect("OUT_DIR is always set");
    let ico_path = std::path::Path::new(&out_dir).join("DisplayWizard.ico");

    let bytes = ico(&[16, 20, 24, 32, 48, 64, 128, 256], app_rgba);
    if let Err(e) = std::fs::write(&ico_path, &bytes) {
        println!("cargo:warning=could not write the icon: {e}");
        return;
    }

    // Also drop a copy next to the built binaries: the installer script uses it, and it saves
    // anyone packaging DisplayWizard from having to dig it out of OUT_DIR.
    // Cargo uses either build/<pkg>-<hash>/out or build/<pkg>/<hash>/out.
    if let Some(profile_dir) = std::path::Path::new(&out_dir)
        .ancestors()
        .find(|path| path.file_name().is_some_and(|name| name == "build"))
        .and_then(std::path::Path::parent)
    {
        if let Err(e) = std::fs::write(profile_dir.join("DisplayWizard.ico"), &bytes) {
            println!("cargo:warning=could not copy the icon beside the executable: {e}");
        }
    }

    let mut res = winresource::WindowsResource::new();
    res.set_icon(&ico_path.to_string_lossy())
        .set("FileDescription", "DisplayWizard - display profiles")
        .set("ProductName", "DisplayWizard")
        .set("CompanyName", "DV Corporation");

    // Embedding needs a resource compiler (windres on the GNU toolchain, rc.exe on MSVC). If
    // one is missing the build should still succeed - only the icon is lost.
    if let Err(e) = res.compile() {
        println!("cargo:warning=icon not embedded: {e}");
    }
}
