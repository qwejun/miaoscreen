use std::{env, path::PathBuf};

fn main() {
    // The binding the script selects is a `cfg`, so the crate has to be told the
    // name is expected — otherwise every build of it warns about an unknown one.
    println!("cargo::rustc-check-cfg=cfg(cubism_core_present)");
    println!("cargo:rerun-if-changed=build.rs");

    let core = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("manifest directory"))
        .join("../../vendor/cubism/5-r.5/Core");

    // Watch the SDK only when it is actually there. Cargo treats a
    // `rerun-if-changed` path that does not exist as changed on every build, and
    // a checkout without the commercial SDK never has it: watching it
    // unconditionally re-runs this script — and recompiles this crate plus every
    // crate above it — on every single build. Dropping the SDK in afterwards
    // needs a `cargo clean -p bongocat-live2d`, which is a one-time step against
    // an every-build cost.
    if core.join("include/Live2DCubismCore.h").exists() {
        println!("cargo:rerun-if-changed=../../vendor/cubism/5-r.5/Core/include/Live2DCubismCore.h");
    }
    println!("cargo:rerun-if-env-changed={LIVE2D_STUB_ENV}");

    let target = env::var("TARGET").expect("Cargo must provide TARGET");
    let vendor = core;

    // Windows and macOS are the only targets the product ships, and the SDK is
    // the only vendor binary the project allows; anything else declares nothing
    // and links nothing.
    let (directory, library) = match target.as_str() {
        "aarch64-apple-darwin" => (vendor.join("lib/macos/arm64"), "Live2DCubismCore"),
        "x86_64-apple-darwin" => (vendor.join("lib/macos/x86_64"), "Live2DCubismCore"),
        "x86_64-pc-windows-msvc" => (
            vendor.join("lib/windows/x86_64/143"),
            "Live2DCubismCore_MD",
        ),
        _ => return,
    };

    // The SDK is licensed rather than vendored, so a checkout can be missing it —
    // a fresh clone always is. Linking a library that is not there fails at the
    // very end of the build, after every crate compiled, which is the worst
    // possible moment to learn it. Say so here instead, and say how to build
    // without it: there is a whole model in this product that needs no Core at
    // all, and working on that one should not require the SDK.
    //
    // The stand-in is opt-in rather than automatic. A release build that
    // silently linked no Core would produce a package that cannot load a single
    // shipped model, and a warning buried in the build log is not a guard
    // against that; an environment variable nobody sets in CI is.
    if !has_core_archive(&directory) {
        if env::var_os(LIVE2D_STUB_ENV).is_none() {
            println!(
                "cargo::error=Live2D Cubism Core 5-r.5 was not found in {}. Put the SDK back \
                 at vendor/cubism/5-r.5/Core/ to build the shipping configuration, or set \
                 {LIVE2D_STUB_ENV}=1 to build without it. A build without the Core cannot load \
                 model packages; it exists so the rest of the product, including the procedural \
                 model, can be built and tested without the SDK.",
                directory.display()
            );
            std::process::exit(1);
        }
        println!("cargo:warning=Live2D Cubism Core 5-r.5 is not in {}; this build links the stand-in binding. Model packages will fail to load, the procedural model is unaffected.", directory.display());
        return;
    }

    println!("cargo:rustc-cfg=cubism_core_present");
    println!("cargo:rustc-link-search=native={}", directory.display());
    println!("cargo:rustc-link-lib=static={library}");
}

/// The environment variable that opts a build out of linking the Core.
const LIVE2D_STUB_ENV: &str = "BONGCAT_LIVE2D_STUB";

/// Whether the SDK's own archive is where this target expects it.
///
/// Matched by prefix rather than by exact name: the Core ships `lib…a` on macOS
/// and `…_MD.lib` on Windows, and a build script hard-coding either would
/// silently decide the SDK is absent on the other platform.
fn has_core_archive(directory: &std::path::Path) -> bool {
    std::fs::read_dir(directory)
        .map(|entries| {
            entries.flatten().any(|entry| {
                let name = entry.file_name();
                let name = name.to_string_lossy();
                name.starts_with("libLive2DCubismCore") || name.starts_with("Live2DCubismCore")
            })
        })
        .unwrap_or(false)
}
