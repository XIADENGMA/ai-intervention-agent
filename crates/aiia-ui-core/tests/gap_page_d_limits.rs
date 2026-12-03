//! The size and the count that the page lets through are those that the server lets through.
//!
//! A page that is stricter refuses a file that the server would take. A page that is looser sends
//! a file that the server answers with 413. The old test read two source files and compared the
//! numbers. This test does the same for the Rust page (`image_rules`) and the Rust server
//! (`web/uploads/limits.rs`). The two crates do not depend on each other, so the server file is
//! read as text and its constants are worked out from their products.
//!
//! Python test: `test_feat_image_upload_limits_consistency_r276.py`. The comment that names the
//! front-end constants in `_upload_helpers.py` has no Rust counterpart (`n/a`: a comment).

use std::path::PathBuf;

use aiia_ui_core::image_rules::{MAX_FILE_SIZE, MAX_IMAGE_COUNT};

/// The value of `pub const NAME: type = a * b * c;` in the text of the server limits.
fn server_constant(name: &str) -> u64 {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../ai-intervention-agent/src/web/uploads/limits.rs");
    let source = std::fs::read_to_string(&path).expect("the server limits are readable");
    let head = format!("pub const {name}:");
    let line = source
        .lines()
        .find(|line| line.trim_start().starts_with(&head))
        .unwrap_or_else(|| panic!("no `pub const {name}` in limits.rs"));
    let expression = line
        .split_once('=')
        .and_then(|(_, rest)| rest.split(';').next())
        .expect("a value");
    expression
        .split('*')
        .map(|factor| {
            factor
                .trim()
                .replace('_', "")
                .parse::<u64>()
                .unwrap_or_else(|_| panic!("{name}: `{factor}` is not a whole number"))
        })
        .product()
}

#[test]
fn the_size_a_picture_may_have_is_the_size_the_server_takes() {
    // MAX_IMAGE_SIZE == MAX_FILE_SIZE_BYTES.
    let page = MAX_FILE_SIZE;
    assert_eq!(
        page,
        server_constant("MAX_FILE_SIZE_BYTES") as f64,
        "the page refuses or lets through another size than the server"
    );
}

#[test]
fn the_number_of_pictures_is_the_number_the_server_takes() {
    // MAX_IMAGE_COUNT == MAX_IMAGES_PER_REQUEST.
    assert_eq!(
        MAX_IMAGE_COUNT as u64,
        server_constant("MAX_IMAGES_PER_REQUEST"),
        "the page lets through more or fewer pictures than the server"
    );
}

#[test]
fn a_full_answer_fits_in_the_budget_of_one_request() {
    // MAX_TOTAL_UPLOAD_BYTES >= one file at the limit, as many times as the count allows. Else ten
    // pictures at the limit would end in a 413 and the count would be a number on paper.
    let file = server_constant("MAX_FILE_SIZE_BYTES");
    let count = server_constant("MAX_IMAGES_PER_REQUEST");
    let budget = server_constant("MAX_TOTAL_UPLOAD_BYTES");
    assert!(
        budget >= file * count,
        "{budget} bytes cannot hold {count} files of {file} bytes"
    );
}
