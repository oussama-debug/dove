fn main() {
    // Speech links Swift's concurrency library, which macOS keeps in /usr/lib/swift.
    println!("cargo:rustc-link-arg-bins=-Wl,-rpath,/usr/lib/swift");
    println!("cargo:rustc-link-arg-tests=-Wl,-rpath,/usr/lib/swift");
    tauri_build::build();
}
