//! The page brings its own Markdown parser (`marked`), through `render_using`. These tests run
//! the pipeline around a parser that is a closure, as the page runs it around `marked`.

use std::cell::RefCell;

use aiia_ui_render::{CodeBlock, HostUrlCheck, limits, render_using};

#[test]
fn a_parser_that_gives_nothing_leaves_one_plain_block() {
    // The old page showed the same block when `marked` was missing or threw.
    let rendered = render_using("a *b*", &HostUrlCheck, &|_| None);
    assert_eq!(rendered.html, limits::plain_text_block("a *b*"));
    assert_eq!(
        rendered.code_blocks,
        vec![CodeBlock {
            language: "text".to_owned(),
            text: "a *b*".to_owned(),
        }]
    );
    assert!(!rendered.has_math);
    assert!(rendered.images.is_empty());
}

#[test]
fn a_message_over_the_cap_never_reaches_the_parser() {
    let long = "x".repeat(limits::MARKDOWN_MAX_CHARS + 1);
    let asked = RefCell::new(false);
    let rendered = render_using(&long, &HostUrlCheck, &|_| {
        *asked.borrow_mut() = true;
        Some(String::new())
    });
    assert!(!*asked.borrow());
    assert_eq!(rendered.html, limits::plain_text_block(&long));
}

#[test]
fn the_parser_sees_the_text_with_the_formulas_hidden_and_the_formulas_come_back() {
    let seen = RefCell::new(String::new());
    let rendered = render_using("see $x_1$ here", &HostUrlCheck, &|text| {
        *seen.borrow_mut() = text.to_owned();
        Some(format!("<p>{text}</p>"))
    });
    let seen = seen.borrow();
    assert!(seen.contains("%%AIIA_MATH_SLOT_"), "{seen}");
    assert!(!seen.contains("$x_1$"), "{seen}");
    assert!(rendered.has_math);
    assert!(
        rendered.html.contains("tex2jax_process"),
        "{}",
        rendered.html
    );
}

#[test]
fn the_passes_run_over_what_the_parser_gave() {
    // A script tag and an event handler from a parser are dropped, whatever the parser is.
    let rendered = render_using("x", &HostUrlCheck, &|_| {
        Some("<p onclick=\"x()\">hi</p><script>alert(1)</script>".to_owned())
    });
    assert!(!rendered.html.contains("onclick"), "{}", rendered.html);
    assert!(!rendered.html.contains("script"), "{}", rendered.html);
    assert!(rendered.html.contains("hi"), "{}", rendered.html);
}
