fn main() {
    // The Mac crate's Swift bridges load Swift's concurrency library, which macOS keeps in /usr/lib/swift.
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rustc-link-arg-bins=-Wl,-rpath,/usr/lib/swift");
    println!("cargo:rustc-link-arg-tests=-Wl,-rpath,/usr/lib/swift");
}
