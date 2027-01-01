use std::{env, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=packaging/apple/legacy_servers.m");
    let os = env::var("CARGO_CFG_TARGET_OS").expect("target OS");
    if !matches!(os.as_str(), "ios" | "macos") {
        return;
    }
    let arch = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("aarch64") => "arm64",
        Ok("x86_64") => "x86_64",
        _ => panic!("unsupported Apple architecture"),
    };
    let target = env::var("TARGET").expect("target");
    let (sdk, platform) = if os == "macos" {
        ("macosx", "macos13.0")
    } else if target.ends_with("-sim") || arch == "x86_64" {
        ("iphonesimulator", "ios15.0-simulator")
    } else {
        ("iphoneos", "ios15.0")
    };
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("output directory"));
    let object = out.join("legacy_servers.o");
    run(Command::new("xcrun")
        .args([
            "--sdk",
            sdk,
            "clang",
            "-target",
            &format!("{arch}-apple-{platform}"),
            "-fobjc-arc",
            "-c",
            "packaging/apple/legacy_servers.m",
            "-o",
        ])
        .arg(&object));
    run(Command::new("xcrun")
        .args(["--sdk", sdk, "ar", "crs"])
        .arg(out.join("liblegacy_servers.a"))
        .arg(object));
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=legacy_servers");
    for framework in ["Foundation", "WebKit", "Security"] {
        println!("cargo:rustc-link-lib=framework={framework}");
    }
}

fn run(command: &mut Command) {
    assert!(
        command.status().expect("launch Apple toolchain").success(),
        "Apple migration bridge compilation failed"
    );
}
