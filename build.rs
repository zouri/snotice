use std::{env, process::Command};
fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    let swift = format!("{}/overlay.o", env::var("OUT_DIR").unwrap());
    let animations = format!(
        "{}/src/platform/macos/AnimationLibrary.swift",
        env!("CARGO_MANIFEST_DIR")
    );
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
    println!("cargo:rerun-if-env-changed=MACOSX_DEPLOYMENT_TARGET");
    let minimum = env::var("MACOSX_DEPLOYMENT_TARGET").unwrap_or_else(|_| "13.0".into());
    let target = env::var("TARGET")
        .unwrap()
        .replace("aarch64", "arm64")
        .replace("-darwin", &format!("-macosx{minimum}"));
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
                "src/platform/macos/Overlay.swift",
                "src/platform/macos/TerminalTarget.swift",
                "src/platform/macos/MediaBridge.swift",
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
    println!("cargo:rerun-if-changed=src/platform/macos/Overlay.swift");
    println!("cargo:rerun-if-changed=src/platform/macos/TerminalTarget.swift");
    println!("cargo:rerun-if-changed=src/platform/macos/MediaBridge.swift");
    println!("cargo:rerun-if-changed=src/platform/macos/AnimationLibrary.swift");
}
