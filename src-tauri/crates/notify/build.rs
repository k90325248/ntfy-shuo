use std::path::PathBuf;
use std::process::Command;

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        swift_half();
    }
}

fn output(command: &mut Command) -> String {
    let out = command.output().expect("cannot run xcrun");
    assert!(out.status.success(), "{command:?} failed");
    String::from_utf8(out.stdout)
        .expect("xcrun prints UTF-8")
        .trim()
        .to_owned()
}

/// native/Bridge.swift as a static library. UserNotifications is made for Swift and Objective-C;
/// swiftc alone builds the file, without an Xcode project.
fn swift_half() {
    const SOURCE: &str = "native/Bridge.swift";
    const DEPLOYMENT_TARGET: &str = "MACOSX_DEPLOYMENT_TARGET";
    println!("cargo:rerun-if-changed={SOURCE}");
    println!("cargo:rerun-if-env-changed={DEPLOYMENT_TARGET}");
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("cargo sets OUT_DIR"));
    let arch = match std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("aarch64") => "arm64".to_owned(),
        Ok(other) => other.to_owned(),
        Err(_) => panic!("cargo sets CARGO_CFG_TARGET_ARCH"),
    };
    // The same oldest macOS as the Rust half is built for: what the build says (Tauri passes the
    // app's own, from tauri.macos.conf.json), or else rustc's default for Apple Silicon.
    let oldest = std::env::var(DEPLOYMENT_TARGET).unwrap_or_else(|_| "11.0".to_owned());
    let status = Command::new("xcrun")
        .args([
            "swiftc",
            "-emit-library",
            "-static",
            "-parse-as-library",
            "-O",
        ])
        .args(["-swift-version", "5", "-module-name", "ShuoNotify"])
        .args(["-target", &format!("{arch}-apple-macos{oldest}")])
        .arg(SOURCE)
        .arg("-o")
        .arg(out.join("libshuo_notify.a"))
        .status()
        .expect("cannot run swiftc");
    assert!(status.success(), "swiftc failed for {SOURCE}");

    // The Swift runtime the library needs: the system's own, and the toolchain's libraries that
    // make up for what an older system's runtime lacks.
    let sdk = output(Command::new("xcrun").args(["--sdk", "macosx", "--show-sdk-path"]));
    let swiftc = PathBuf::from(output(Command::new("xcrun").args(["--find", "swiftc"])));
    let toolchain = swiftc
        .parent()
        .and_then(|bin| bin.parent())
        .expect("swiftc is in a toolchain's bin folder");
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-search=native={sdk}/usr/lib/swift");
    println!(
        "cargo:rustc-link-search=native={}",
        toolchain.join("lib/swift/macosx").display()
    );
    println!("cargo:rustc-link-search=native=/usr/lib/swift");
    println!("cargo:rustc-link-lib=static=shuo_notify");
    println!("cargo:rustc-link-lib=framework=UserNotifications");
}
