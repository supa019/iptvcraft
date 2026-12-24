fn main() {
    // resources.ps1 copies the icon, version and manifest of the pinned mpv.exe afterwards.
    println!("cargo:rustc-link-arg=/MANIFEST:NO");
    println!("cargo:rerun-if-changed=build.rs");
}
