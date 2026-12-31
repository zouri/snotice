use std::{env, process::Command};
fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        panic!("SNotice currently requires macOS and Xcode");
    }
    let swift = format!("{}/overlay.o", env::var("OUT_DIR").unwrap());
    let animations = format!("{}/src/AnimationLibrary.swift", env!("CARGO_MANIFEST_DIR"));
    let compiler = Command::new("xcrun")
        .args(["--find", "swiftc"])
        .output()
        .unwrap();
    let path = String::from_utf8(compiler.stdout).unwrap();
    let usr = std::path::Path::new(path.trim())
        .ancestors()
        .nth(2)
        .unwrap();
    println!(
        "cargo:rustc-link-search=native={}/lib/swift/macosx",
        usr.display()
    );
    let target = env::var("TARGET")
        .unwrap()
        .replace("aarch64", "arm64")
        .replace("-darwin", "-macosx13.0");
    assert!(
        Command::new("xcrun")
            .args([
                "swiftc",
                "-parse-as-library",
                "-whole-module-optimization",
                "-O",
                "-target",
                &target,
                "-emit-object",
                "src/Overlay.swift",
                "src/SoundLibrary.swift",
                &animations,
                "-o",
                &swift
            ])
            .status()
            .unwrap()
            .success()
    );
    let sdk = Command::new("xcrun")
        .arg("--show-sdk-path")
        .output()
        .unwrap();
    println!(
        "cargo:rustc-link-search=native={}/usr/lib/swift",
        String::from_utf8(sdk.stdout).unwrap().trim()
    );
    println!("cargo:rustc-link-arg={swift}");
    println!("cargo:rustc-link-arg=-Wl,-rpath,/usr/lib/swift");
    println!("cargo:rerun-if-changed=src/Overlay.swift");
    println!("cargo:rerun-if-changed=src/SoundLibrary.swift");
    println!("cargo:rerun-if-changed=src/AnimationLibrary.swift");
    let obj = format!("{}/tray.o", env::var("OUT_DIR").unwrap());
    assert!(
        Command::new("clang")
            .args([
                "-mmacosx-version-min=13.0",
                "-fobjc-arc",
                "-O2",
                "-c",
                "src/tray.m",
                "-o",
                &obj
            ])
            .status()
            .unwrap()
            .success()
    );
    println!("cargo:rustc-link-arg={obj}");
    println!("cargo:rustc-link-lib=framework=AppKit");
    println!("cargo:rustc-link-lib=framework=Carbon");
    println!("cargo:rerun-if-changed=src/tray.m");
}
