#![allow(
    dead_code,
    non_camel_case_types,
    non_snake_case,
    non_upper_case_globals,
    // The stand-in binding takes every argument and uses none of them, which is
    // what "answers with the empty value" means; the real binding uses them all.
    unused_variables
)]

// One of these three is the binding. `build.rs` decides which: the SDK is
// licensed rather than vendored, so a checkout can have no Core to link, and a
// build that links nothing has to answer from somewhere. See `stub.rs` for what
// that answer is and why it is an empty one rather than a panic.
#[cfg(all(cubism_core_present, target_os = "macos"))]
include!("macos.rs");

#[cfg(all(cubism_core_present, target_os = "windows"))]
include!("windows.rs");

#[cfg(not(cubism_core_present))]
include!("stub.rs");
