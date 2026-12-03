//! The rules that clean the options a user ticked, with the exact inputs of the Python tests.
//!
//! The submit routes that apply these rules are replayed in `submit_routes.rs` from
//! `contract/vectors/submit_options.json.gz`. The cases here are the ones that call the helpers
//! of `web_ui_routes/feedback.py` and `server_config.validate_input_with_defaults` directly:
//! `tests/test_cut_option_can_be_ticked_r858.py` and
//! `tests/test_submit_selected_options_validation.py`.

use ai_intervention_agent::mcp::options::{
    MAX_OPTION_LENGTH, MAX_STORED_OPTION_LENGTH, OPTION_TRUNCATION_MARK,
    validate_input_with_defaults,
};
use ai_intervention_agent::web::answers::{sanitize_selected_options, selected_options_from_form};
use serde_json::{Value, json};

const SHORT: &str = "short option";

/// r858 `LENGTHS`: the lengths around the cut and the stored limit.
fn lengths() -> [usize; 7] {
    [
        1,
        MAX_OPTION_LENGTH - 1,
        MAX_OPTION_LENGTH,
        MAX_OPTION_LENGTH + 1,
        MAX_STORED_OPTION_LENGTH,
        MAX_STORED_OPTION_LENGTH + 1,
        3 * MAX_OPTION_LENGTH,
    ]
}

/// `_stored`: the option as the server shows it, which is what a tool call stores.
fn stored(option: &str) -> String {
    let cleaned = validate_input_with_defaults(&json!("prompt"), Some(&[json!(option)]))
        .expect("a prompt that is text");
    assert_eq!(
        cleaned.options.len(),
        1,
        "one option goes in, one comes out"
    );
    cleaned.options[0].clone()
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

fn chars(text: &str) -> usize {
    text.chars().count()
}

/// r858 `TestWhatTheServerCanStore`:
/// `test_the_longest_option_it_stores_is_the_cut_one_plus_the_mark`,
/// `test_nothing_it_stores_is_longer_than_that` and `test_the_mark_is_three_dots`.
#[test]
fn the_longest_option_the_server_stores_is_the_cut_one_plus_the_mark() {
    assert_eq!(OPTION_TRUNCATION_MARK, "...");
    assert_eq!(
        MAX_OPTION_LENGTH + OPTION_TRUNCATION_MARK.len(),
        MAX_STORED_OPTION_LENGTH
    );
    let longest = stored(&"x".repeat(5 * MAX_OPTION_LENGTH));
    assert_eq!(chars(&longest), MAX_STORED_OPTION_LENGTH);
    assert_eq!(
        longest,
        format!("{}{OPTION_TRUNCATION_MARK}", "x".repeat(MAX_OPTION_LENGTH))
    );
    for length in lengths() {
        let label = stored(&"o".repeat(length));
        assert!(
            chars(&label) <= MAX_STORED_OPTION_LENGTH,
            "{length} characters went in and {} came out",
            chars(&label)
        );
    }
}

/// r858 `TestTheConstantsAreTheOnesTheServerUses`: `test_the_cut_is_made_with_the_named_mark`
/// and `test_an_option_of_exactly_the_limit_is_not_cut_and_gets_no_mark`.
#[test]
fn a_label_is_cut_with_the_mark_only_when_it_is_over_the_limit() {
    let cut = stored(&"o".repeat(MAX_OPTION_LENGTH + 50));
    assert!(cut.ends_with(OPTION_TRUNCATION_MARK));
    assert_eq!(
        chars(&cut),
        MAX_OPTION_LENGTH + OPTION_TRUNCATION_MARK.len()
    );

    let exact = "o".repeat(MAX_OPTION_LENGTH);
    assert_eq!(stored(&exact), exact);
}

/// r858 `test_the_json_cleaner_keeps_every_option_the_server_stores` and
/// `test_the_form_field_cleaner_keeps_it_too`, at each of the seven lengths.
#[test]
fn both_cleaners_keep_every_option_the_server_stores() {
    for length in lengths() {
        let label = stored(&"o".repeat(length));
        assert_eq!(
            sanitize_selected_options(&json!([label])),
            vec![label.clone()],
            "the JSON cleaner at {length}"
        );
        assert_eq!(
            selected_options_from_form(&json!([label]).to_string()),
            vec![label.clone()],
            "the form field cleaner at {length}"
        );
    }
}

/// r858 `test_the_options_around_it_and_their_order_are_untouched`,
/// `test_a_cut_that_lands_on_a_space_comes_back_whole` and
/// `test_a_cut_through_non_ascii_text_comes_back_whole`.
#[test]
fn a_cut_option_comes_back_whole_next_to_others_and_at_awkward_cuts() {
    let label = stored(&"o".repeat(2 * MAX_OPTION_LENGTH));
    assert_eq!(
        sanitize_selected_options(&json!(["first", label, SHORT])),
        vec!["first".to_owned(), label, SHORT.to_owned()]
    );

    // Character 9 999 of "word " * 5000 is a space, so the cut text ends in a space and only
    // the mark follows it.
    let spaced = stored(&"word ".repeat(5000));
    assert!(spaced.ends_with(&format!(" {OPTION_TRUNCATION_MARK}")));
    assert_eq!(sanitize_selected_options(&json!([spaced])), vec![spaced]);

    let wide = stored(&"选项😀".repeat(9000));
    assert_eq!(chars(&wide), MAX_STORED_OPTION_LENGTH);
    assert_eq!(sanitize_selected_options(&json!([wide])), vec![wide]);
}

/// r858 `TestTheLimitIsStillALimit`: `test_a_string_one_longer_than_anything_stored_is_dropped`,
/// `test_a_string_of_exactly_the_limit_is_kept`,
/// `test_a_huge_string_is_dropped_by_the_form_field_cleaner_too` and
/// `test_the_other_rules_of_the_cleaner_are_unchanged`.
#[test]
fn the_limit_is_still_a_limit() {
    let too_long = "x".repeat(MAX_STORED_OPTION_LENGTH + 1);
    assert_eq!(
        sanitize_selected_options(&json!(["ok", too_long, "also ok"])),
        strings(&["ok", "also ok"])
    );

    let exact = "x".repeat(MAX_STORED_OPTION_LENGTH);
    assert_eq!(sanitize_selected_options(&json!([exact])), vec![exact]);

    let huge = "x".repeat(10 * MAX_STORED_OPTION_LENGTH);
    assert_eq!(
        selected_options_from_form(&json!([huge, SHORT]).to_string()),
        strings(&[SHORT])
    );

    let label = stored(&"o".repeat(2 * MAX_OPTION_LENGTH));
    let padded = format!("  {label}  ");
    let cleaned =
        sanitize_selected_options(&json!([padded, label, "", "  ", null, 5, SHORT, SHORT]));
    assert_eq!(cleaned, vec![label, "5".to_owned(), SHORT.to_owned()]);
    let many: Vec<String> = (0..80).map(|i| format!("o{i}")).collect();
    assert_eq!(sanitize_selected_options(&json!(many)).len(), 50);
}

/// `TestSanitizeSelectedOptions` of `tests/test_submit_selected_options_validation.py`: one row
/// per Python test, with its input.
#[test]
fn the_cleaner_reads_every_shape_like_the_python_helper() {
    let too_long = "x".repeat(MAX_STORED_OPTION_LENGTH + 1);
    let many: Vec<String> = (0..200).map(|i| format!("opt-{i}")).collect();
    let first_fifty: Vec<String> = (0..50).map(|i| format!("opt-{i}")).collect();
    let cases: Vec<(&str, Value, Vec<String>)> = vec![
        ("test_none_returns_empty", Value::Null, vec![]),
        ("test_string_returns_empty", json!("opt1,opt2"), vec![]),
        ("test_dict_returns_empty", json!({"a": "b"}), vec![]),
        ("test_integer_returns_empty", json!(42), vec![]),
        (
            "test_normal_list_kept",
            json!(["alpha", "beta"]),
            strings(&["alpha", "beta"]),
        ),
        (
            "test_non_string_items_coerced",
            json!([1, 2, true]),
            strings(&["1", "2", "True"]),
        ),
        (
            "test_none_items_skipped",
            json!(["a", null, "b", null]),
            strings(&["a", "b"]),
        ),
        (
            "test_empty_and_whitespace_items_skipped",
            json!(["a", "", "  ", "\t\n", "b"]),
            strings(&["a", "b"]),
        ),
        (
            "test_items_are_stripped",
            json!(["  a  ", "\tb\n"]),
            strings(&["a", "b"]),
        ),
        (
            "test_duplicate_items_removed",
            json!(["a", "b", "a", "b", "c"]),
            strings(&["a", "b", "c"]),
        ),
        (
            "test_overlong_items_dropped",
            json!(["ok", too_long, "also-ok"]),
            strings(&["ok", "also-ok"]),
        ),
        ("test_max_50_items", json!(many), first_fifty),
        ("test_empty_list_returns_empty", json!([]), vec![]),
    ];
    for (name, input, want) in cases {
        assert_eq!(sanitize_selected_options(&input), want, "{name}");
    }
}
