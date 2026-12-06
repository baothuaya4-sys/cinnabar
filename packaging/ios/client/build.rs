//! Links the Go core's C archive into the iOS app, which runs the core in-process, and builds the
//! Objective-C resource import screen; other targets build an empty program.

use std::{env, path::PathBuf, process::Command};

const ARCHIVE_ENV: &str = "CINNABAR_IOS_CORE_ARCHIVE";
const IMPORT_UI_SOURCE: &str = "src/import_ui.m";

fn main() {
    println!("cargo:rerun-if-env-changed={ARCHIVE_ENV}");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("ios") {
        return;
    }
    let Some(archive) = env::var_os(ARCHIVE_ENV).map(PathBuf::from) else {
        panic!(
            "{ARCHIVE_ENV} must name the Go core's libbedrock_core.a; packaging/ios/build-ipa.sh builds it"
        );
    };
    let (Some(directory), Some(name)) = (
        archive.parent(),
        archive
            .file_stem()
            .and_then(|stem| stem.to_str())
            .and_then(|stem| stem.strip_prefix("lib")),
    ) else {
        panic!(
            "{ARCHIVE_ENV} must name a lib<name>.a archive: {}",
            archive.display()
        );
    };
    println!("cargo:rerun-if-changed={}", archive.display());
    println!("cargo:rustc-link-search=native={}", directory.display());
    println!("cargo:rustc-link-lib=static={name}");
    // The Go runtime's TLS roots and DNS resolver.
    println!("cargo:rustc-link-lib=framework=CoreFoundation");
    println!("cargo:rustc-link-lib=framework=Security");
    println!("cargo:rustc-link-lib=resolv");

    build_import_ui();
}

/// Compiles the import screen with the SDK's clang and links it with the frameworks it uses.
fn build_import_ui() {
    println!("cargo:rerun-if-changed={IMPORT_UI_SOURCE}");
    println!("cargo:rerun-if-env-changed=IPHONEOS_DEPLOYMENT_TARGET");
    let simulator = env::var("CARGO_CFG_TARGET_ABI").as_deref() == Ok("sim");
    let sdk = if simulator {
        "iphonesimulator"
    } else {
        "iphoneos"
    };
    let sdk_path = xcrun(&["--sdk", sdk, "--show-sdk-path"]);
    let clang = xcrun(&["--sdk", sdk, "--find", "clang"]);
    let minimum = env::var("IPHONEOS_DEPLOYMENT_TARGET").unwrap_or_else(|_| "17.0".into());
    let target = format!(
        "arm64-apple-ios{minimum}{}",
        if simulator { "-simulator" } else { "" }
    );
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
    let object = out_dir.join("import_ui.o");
    let library = out_dir.join("libcinnabar_import_ui.a");
    run(
        Command::new(&clang)
            .args(["-target", &target, "-isysroot", &sdk_path])
            .args(["-fobjc-arc", "-O2", "-c", IMPORT_UI_SOURCE, "-o"])
            .arg(&object),
        "compile the import screen",
    );
    let _ = std::fs::remove_file(&library);
    run(
        Command::new(xcrun(&["--sdk", sdk, "--find", "libtool"]))
            .args(["-static", "-o"])
            .arg(&library)
            .arg(&object),
        "archive the import screen",
    );
    println!("cargo:rustc-link-search=native={}", out_dir.display());
    println!("cargo:rustc-link-lib=static=cinnabar_import_ui");
    for framework in ["Foundation", "UIKit", "UniformTypeIdentifiers"] {
        println!("cargo:rustc-link-lib=framework={framework}");
    }
}

/// Runs `xcrun` with `args` and returns its trimmed output.
fn xcrun(args: &[&str]) -> String {
    let output = Command::new("xcrun")
        .args(args)
        .output()
        .unwrap_or_else(|error| panic!("run xcrun {args:?}: {error}"));
    assert!(
        output.status.success(),
        "xcrun {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

fn run(command: &mut Command, what: &str) {
    let status = command
        .status()
        .unwrap_or_else(|error| panic!("{what}: {error}"));
    assert!(status.success(), "{what} failed with {status}");
}
