//! A small build of the WebAssembly page for the tests that need `GET /` to answer with the page.
//!
//! The real build comes from `cargo xtask build-ui`, and a test run does not need it. A server
//! that holds no build answers a plain page, so a test that reads the page gives its server this
//! one. The files are short marked texts, and each has a marked copy for `br` and `gzip`.

// Every test target includes this module and uses a part of it, so each target sees the rest as
// unused. The items are all used by some target.
#![allow(dead_code)]

use std::borrow::Cow;
use std::collections::BTreeMap;

use ai_intervention_agent::assets::wasm::{Blob, Build};
use ai_intervention_agent::web::wasm_ui::WasmUi;
use sha2::{Digest, Sha256};

/// The version in the manifest, which is the `?v=` of the loader in the page.
pub const VERSION: &str = "a1b2c3d4e5f6";
/// The three files of a build.
pub const NAMES: [&str; 3] = ["boot.js", "app.js", "app_bg.wasm"];

/// The files of a build as a test writes them, with a marked copy of each for `br` and `gzip`.
pub fn folder() -> BTreeMap<String, Vec<u8>> {
    let mut files = BTreeMap::new();
    for name in NAMES {
        let mut plain = if name.ends_with(".wasm") {
            b"\0asm\x01\0\0\0".to_vec()
        } else {
            b"export const marker = 1;\n".to_vec()
        };
        plain.extend(format!("// {name}\n").repeat(60).bytes());
        files.insert(format!("{name}.br"), [b"br:", &plain[..80]].concat());
        files.insert(format!("{name}.gz"), [b"gz:", &plain[..120]].concat());
        files.insert(name.to_owned(), plain);
    }
    files
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn manifest(files: &BTreeMap<String, Vec<u8>>) -> Vec<u8> {
    let mut listed = serde_json::Map::new();
    for name in NAMES {
        listed.insert(
            name.to_owned(),
            serde_json::json!({
                "bytes": files[name].len(),
                "sha256": hex(&Sha256::digest(&files[name])),
                "gzip": files[&format!("{name}.gz")].len(),
                "brotli": files[&format!("{name}.br")].len(),
            }),
        );
    }
    serde_json::to_vec(&serde_json::json!({"version": VERSION, "files": listed}))
        .expect("a manifest is JSON")
}

/// The build of these files.
pub fn build(files: &BTreeMap<String, Vec<u8>>) -> Build {
    let manifest = manifest(files);
    Build::load(&|name| {
        let data = if name == "manifest.json" {
            manifest.clone()
        } else {
            files.get(name)?.clone()
        };
        Some(Blob {
            data: Cow::Owned(data),
            modified: 1_700_000_000,
        })
    })
    .expect("a whole build loads")
}

/// A server that serves the build of [`folder`].
pub fn ui() -> WasmUi {
    WasmUi::with_build(build(&folder()))
}
