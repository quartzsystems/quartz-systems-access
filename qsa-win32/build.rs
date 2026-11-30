// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Gives this crate's own test programs the application manifest.
//!
//! Anything that uses these wrappers needs version 6 of the common
//! controls, and a program gets that only by saying so in its manifest:
//! without one the task dialog does not exist. `qsaccess` has the manifest
//! from its own build script; this is for the tests Cargo builds from this
//! crate.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    qsa_icons::link_windows_res(
        qsa_glyph::Icon::App,
        &qsa_icons::product_version("qsa-win32 tests", "qsa-win32-tests.exe"),
    );
}
