fn main() {
    assert!(cfg!(all(windows, target_arch="x86_64", target_env="msvc")));
    let _builder = tauri::Builder::default();
    println!("Tauri {} x64", tauri::VERSION);
}
#[test]
fn builder() { main(); }
