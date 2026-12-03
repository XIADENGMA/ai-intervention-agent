//! The code block that goes into the answer box, with the inputs of the Python test
//! `test_programmatic_textarea_writes_notify_r734.py`.
//!
//! The vector `ui_code_paste` records 551 inserts of the old script. These are the seven boxes of
//! that Python test, with the values that the test states in its own table, and the three blank
//! texts that change nothing. The browser script `tools/browser/g_page_b.mjs` runs the same
//! insert in a real page.

use aiia_ui_core::code_paste::{AnswerCursor, InsertPlan, plan_insert};

/// The cursor of a box as the page reads it: the text before the caret ends with a newline or
/// not, and text follows the caret or not.
fn cursor_of(value: &str, caret: usize) -> AnswerCursor {
    let units: Vec<u16> = value.encode_utf16().collect();
    AnswerCursor {
        cursor: caret,
        before_ends_with_newline: caret > 0 && units[caret - 1] == 10,
        after_len: units.len() - caret,
        after_starts_with_newline: units.get(caret) == Some(&10),
    }
}

fn apply(value: &str, plan: &InsertPlan) -> String {
    let units: Vec<u16> = value.encode_utf16().collect();
    let mut out = units[..plan.cursor].to_vec();
    out.extend(plan.block().encode_utf16());
    out.extend_from_slice(&units[plan.cursor..]);
    String::from_utf16(&out).expect("the box stays text")
}

/// `(box before, caret, pasted text, box after)`: the block needs a newline in front when the
/// caret follows other text on its line, and one behind it when text follows the caret on its
/// line.
const INSERT_CASES: [(&str, usize, &str, &str); 7] = [
    ("", 0, "x = 1", "```\nx = 1\n```\n"),
    ("abc", 3, "x = 1", "abc\n```\nx = 1\n```\n"),
    ("abc\n", 4, "x = 1", "abc\n```\nx = 1\n```\n"),
    ("abcd", 2, "x = 1", "ab\n```\nx = 1\n```\n\ncd"),
    ("ab\ncd", 2, "x = 1", "ab\n```\nx = 1\n```\n\ncd"),
    ("ab\ncd", 3, "x = 1\n", "ab\n```\nx = 1\n```\n\ncd"),
    ("abc", 3, "a ``` b", "abc\n````\na ``` b\n````\n"),
];

#[test]
fn the_box_after_an_insert_and_the_caret_are_the_ones_of_the_python_table() {
    for (value, caret, text, expected) in INSERT_CASES {
        let plan = plan_insert(text, &cursor_of(value, caret))
            .unwrap_or_else(|| panic!("a plan for {value:?} at {caret}"));
        let after = apply(value, &plan);
        assert_eq!(after, expected, "{value:?} at {caret}");
        // The caret ends where the text that followed it starts: the whole box less the rest.
        let rest = value.encode_utf16().count() - caret;
        let want = expected.encode_utf16().count() - rest;
        assert_eq!(plan.new_cursor(), want, "{value:?} at {caret}");
    }
}

#[test]
fn a_blank_text_changes_nothing() {
    for blank in ["", "   ", "\n\t \r\n"] {
        assert!(
            plan_insert(blank, &cursor_of("keep me", 7)).is_none(),
            "{blank:?}"
        );
    }
}
