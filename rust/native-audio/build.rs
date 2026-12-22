//! Compiles the time stretcher (stretch.cpp and the headers in vendor/) into a
//! static library. It runs the C++ compiler and archiver itself, so the crate
//! takes no build dependency and no lockfile above it changes.
use std::{env, path::PathBuf, process::Command};

fn main() {
    for path in ["build.rs", "stretch.cpp", "vendor"] {
        println!("cargo:rerun-if-changed={path}");
    }
    for name in ["CXX", "AR", "MACOSX_DEPLOYMENT_TARGET"] {
        println!("cargo:rerun-if-env-changed={name}");
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR"));
    let apple = env::var("CARGO_CFG_TARGET_VENDOR").as_deref() == Ok("apple");
    let object = out.join("stretch.o");
    let library = out.join("libnote_stretch.a");

    let mut compile = Command::new(env::var_os("CXX").unwrap_or_else(|| "c++".into()));
    compile.args(["-std=c++14", "-O3", "-fPIC", "-DNDEBUG", "-Ivendor", "-c"]);
    if apple {
        let arch = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
            Ok("aarch64") => "arm64",
            Ok("x86_64") => "x86_64",
            other => panic!("no C++ architecture for {other:?}"),
        };
        // The oldest macOS NOTE ships for, unless the build says otherwise.
        let minimum = env::var("MACOSX_DEPLOYMENT_TARGET").unwrap_or_else(|_| "11.0".into());
        compile.args(["-arch", arch, "-stdlib=libc++"]);
        compile.arg(format!("-mmacosx-version-min={minimum}"));
    }
    run(compile.arg("stretch.cpp").arg("-o").arg(&object));

    let _ = std::fs::remove_file(&library);
    let archiver = env::var_os("AR").unwrap_or_else(|| "ar".into());
    run(Command::new(archiver).arg("crs").arg(&library).arg(&object));

    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=note_stretch");
    println!(
        "cargo:rustc-link-lib={}",
        if apple { "c++" } else { "stdc++" }
    );
}

fn run(command: &mut Command) {
    let status = command
        .status()
        .unwrap_or_else(|e| panic!("could not run {command:?}: {e}"));
    assert!(status.success(), "{command:?} failed");
}
