//! The Swift bridges of `speech` and `axuielement` link the Swift compatibility libraries, which only the
//! Swift driver knows where to find, and load Swift concurrency, which macOS keeps in `/usr/lib/swift`.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let info = std::process::Command::new("swift")
        .arg("-print-target-info")
        .output()
        .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
        .unwrap_or_default();
    let paths = info
        .split("\"runtimeLibraryPaths\"")
        .nth(1)
        .and_then(|rest| rest.split(']').next())
        .into_iter()
        .flat_map(|list| list.split('"').skip(1).step_by(2));
    println!("cargo:rustc-link-arg=-Wl,-rpath,/usr/lib/swift");
    for path in paths {
        println!("cargo:rustc-link-search=native={path}");
    }
}
