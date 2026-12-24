use std::{env, fs, path::Path, process::Command};
fn main() {
    let version = env::var("IPTVCRAFT_VERSION").expect("IPTVCRAFT_VERSION");
    let out = env::var("OUT_DIR").unwrap();
    let root = env::var("CARGO_MANIFEST_DIR").unwrap();
    let setup = env::var_os("CARGO_FEATURE_PAYLOAD").is_some();
    let (what, name) = if setup { ("IPTVCraft Setup", "setup.exe") } else { ("IPTVCraft Uninstall", "Uninstall.exe") };
    let manifest = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
<dependency><dependentAssembly><assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/></dependentAssembly></dependency>
<trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges><requestedExecutionLevel level="asInvoker" uiAccess="false"/></requestedPrivileges></security></trustInfo>
<compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1"><application><supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/></application></compatibility>
<application xmlns="urn:schemas-microsoft-com:asm.v3"><windowsSettings><dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness><longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware></windowsSettings></application>
</assembly>"#;
    fs::write(Path::new(&out).join("app.manifest"), manifest).unwrap();
    let icon = Path::new(&root).join("../shell/icons/icon.ico").display().to_string().replace('\\', "/");
    let numbers = version.replace('.', ",") + ",0";
    let rc = format!("1 ICON \"{icon}\"\n1 24 \"app.manifest\"\n1 VERSIONINFO\nFILEVERSION {numbers}\nPRODUCTVERSION {numbers}\nBEGIN\nBLOCK \"StringFileInfo\"\nBEGIN\nBLOCK \"040904b0\"\nBEGIN\nVALUE \"FileDescription\",\"{what}\"\nVALUE \"FileVersion\",\"{version}\"\nVALUE \"ProductName\",\"IPTVCraft\"\nVALUE \"ProductVersion\",\"{version}\"\nVALUE \"OriginalFilename\",\"{name}\"\nEND\nEND\nBLOCK \"VarFileInfo\"\nBEGIN\nVALUE \"Translation\",0x409,1200\nEND\nEND\n");
    fs::write(Path::new(&out).join("app.rc"), rc).unwrap();
    assert!(Command::new("rc.exe").args(["/nologo", "/fo", "app.res", "app.rc"]).current_dir(&out).status().unwrap().success());
    println!("cargo:rustc-link-arg={out}/app.res");
    println!("cargo:rustc-link-arg=/MANIFEST:NO");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=IPTVCRAFT_VERSION");
    println!("cargo:rerun-if-env-changed=IPTVCRAFT_PAYLOAD");
}
