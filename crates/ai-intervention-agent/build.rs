//! Tell Cargo which directories the embedded files come from.
//!
//! `rust-embed` reads `static/`, `icons/`, `sounds/` and `templates/` of the Python package while
//! the crate compiles. Cargo tracks the files that the macro opens, but it does not see a file that
//! is added or removed. These lines make the crate build again when a directory changes.

fn main() {
    for dir in ["static", "icons", "sounds", "templates"] {
        println!("cargo:rerun-if-changed=../../src/ai_intervention_agent/{dir}");
    }
    println!("cargo:rerun-if-changed=build.rs");
}
