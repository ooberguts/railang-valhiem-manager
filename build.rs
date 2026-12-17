use std::{env, path::PathBuf, process::Command};

fn run(command: &mut Command) {
    let status = command
        .status()
        .expect("Could not start an Xcode build tool");
    assert!(status.success(), "Xcode build tool failed: {command:?}");
}

fn main() {
    let target = env::var("CARGO_CFG_TARGET_OS").unwrap();
    #[cfg(windows)]
    if target == "windows" {
        println!("cargo:rerun-if-changed=assets/app-icon.rc");
        println!("cargo:rerun-if-changed=assets/app-icon.ico");
        embed_resource::compile("assets/app-icon.rc", embed_resource::NONE)
            .manifest_required()
            .expect("Could not embed the Windows app icon");
    }
    if target != "macos" {
        return;
    }
    println!("cargo:rerun-if-changed=src/macos_ui.m");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let object = out.join("macos_ui.o");
    let arch = match env::var("CARGO_CFG_TARGET_ARCH").unwrap().as_str() {
        "aarch64" => "arm64",
        "x86_64" => "x86_64",
        arch => panic!("Unsupported Mac architecture: {arch}"),
    };
    run(Command::new("xcrun")
        .args([
            "clang",
            "-arch",
            arch,
            "-mmacosx-version-min=12.0",
            "-fobjc-arc",
            "-fblocks",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-c",
            "src/macos_ui.m",
            "-o",
        ])
        .arg(&object));
    run(Command::new("xcrun")
        .arg("ar")
        .arg("crs")
        .arg(out.join("librailang_ui.a"))
        .arg(object));
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=railang_ui");
    println!("cargo:rustc-link-lib=framework=AppKit");
    println!("cargo:rustc-link-lib=framework=WebKit");
    println!("cargo:rustc-link-lib=framework=Foundation");
    println!("cargo:rustc-link-lib=framework=Security");
}
