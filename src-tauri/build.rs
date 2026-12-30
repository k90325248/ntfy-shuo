use std::path::PathBuf;
use std::process::Command;

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        swift_bridge();
    }
    tauri_build::build()
}

fn output(command: &mut Command) -> String {
    let out = command.output().expect("cannot run xcrun");
    assert!(out.status.success(), "{command:?} failed");
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

/// native/macos/Bridge.swift as a static library: UserNotifications and WidgetKit calls that have
/// no convenient C or Objective-C form. swiftc alone builds it, without an Xcode project.
fn swift_bridge() {
    const SOURCE: &str = "native/macos/Bridge.swift";
    println!("cargo:rerun-if-changed={SOURCE}");
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let arch = match std::env::var("CARGO_CFG_TARGET_ARCH").unwrap().as_str() {
        "aarch64" => "arm64".to_owned(),
        other => other.to_owned(),
    };
    let status = Command::new("xcrun")
        .args([
            "swiftc",
            "-emit-library",
            "-static",
            "-parse-as-library",
            "-O",
        ])
        .args(["-swift-version", "5", "-module-name", "ShuoBridge"])
        .args(["-target", &format!("{arch}-apple-macos11.0")])
        .arg(SOURCE)
        .arg("-o")
        .arg(out.join("libshuo_bridge.a"))
        .status()
        .expect("cannot run swiftc");
    assert!(status.success(), "swiftc failed for {SOURCE}");
    // The Swift runtime the library links against: the system's, and the toolchain's
    // compatibility libraries.
    let sdk = output(Command::new("xcrun").args(["--sdk", "macosx", "--show-sdk-path"]));
    let swiftc = PathBuf::from(output(Command::new("xcrun").args(["--find", "swiftc"])));
    let toolchain = swiftc.parent().unwrap().parent().unwrap();
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-search=native={sdk}/usr/lib/swift");
    println!(
        "cargo:rustc-link-search=native={}",
        toolchain.join("lib/swift/macosx").display()
    );
    println!("cargo:rustc-link-search=native=/usr/lib/swift");
    println!("cargo:rustc-link-lib=static=shuo_bridge");
    println!("cargo:rustc-link-lib=framework=UserNotifications");
    println!("cargo:rustc-link-lib=framework=WidgetKit");
}
