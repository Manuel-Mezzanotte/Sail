//! On Windows, sail.exe carries its icon and its version
//! (`windows/sail.rc`; the manifest is GPUI's); on the Mac the app bundle
//! has them instead.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    #[cfg(windows)]
    windows_resources();
}

#[cfg(windows)]
fn windows_resources() {
    println!("cargo:rerun-if-changed=windows/sail.rc");
    println!("cargo:rerun-if-changed=../../assets/brand/sail.ico");
    let version = env!("CARGO_PKG_VERSION");
    let mut numbers: Vec<String> = version.split(['.', '-']).take(3).map(str::to_string).collect();
    numbers.resize(4, "0".into());
    let numbers = format!("SAIL_VERSION_NUMBERS={}", numbers.join(","));
    let text = format!("SAIL_VERSION_TEXT=\"{version}\"");
    embed_resource::compile("windows/sail.rc", [numbers.as_str(), text.as_str()]).manifest_optional().expect("the resources of sail.exe");
}
