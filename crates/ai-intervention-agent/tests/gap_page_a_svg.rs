//! `test_image_mime_whitelist_r122.py::TestBackendFileValidatorRejectsSvg` (slice `gap-page-a`).
//!
//! The backend knows an image by its first bytes, and the table of those bytes holds no SVG. An
//! SVG can carry script, so showing one needs a sanitizer that the port does not have. The
//! recorded table (`vector:uploads_validator`, test `the_tables_are_those_of_python`) says the
//! same by equality with the Python table. This test says it for the property that the Python
//! test names, so that a new recording could not change it without notice.

use ai_intervention_agent::images::sniff_image_mime;
use ai_intervention_agent::web::uploads::validator::{IMAGE_MAGIC_NUMBERS, validate_uploaded_file};

const SVGS: [&[u8]; 3] = [
    b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"1\" height=\"1\"></svg>",
    b"<?xml version=\"1.0\"?><svg xmlns=\"http://www.w3.org/2000/svg\"><script>alert(1)</script></svg>",
    b"\xef\xbb\xbf<svg onload=\"alert(1)\"></svg>",
];

// `test_image_magic_numbers_table_excludes_svg`.
#[test]
fn the_magic_number_table_of_the_backend_has_no_svg() {
    assert!(!IMAGE_MAGIC_NUMBERS.is_empty());
    for entry in IMAGE_MAGIC_NUMBERS {
        assert!(
            !entry.mime_type.to_lowercase().contains("svg"),
            "{} is an SVG entry",
            entry.mime_type
        );
        assert!(!entry.extension.to_lowercase().contains("svg"));
    }
}

#[test]
fn svg_data_is_not_sniffed_and_not_accepted_as_an_image() {
    for svg in SVGS {
        assert_eq!(sniff_image_mime(svg), None);
        for (name, mime) in [
            ("a.svg", Some("image/svg+xml")),
            ("a.png", Some("image/png")),
            ("a.png", None),
        ] {
            let result = validate_uploaded_file(Some(svg), name, mime);
            assert!(!result.valid, "{name} {mime:?} {:?}", result.errors);
        }
    }
}
