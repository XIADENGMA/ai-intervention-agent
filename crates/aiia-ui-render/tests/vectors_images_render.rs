//! Replays `contract/vectors/images_render.json`, recorded by `tools/golden/vectors/images_render.py`
//! from `tests/test_html_image_becomes_a_markdown_image_r1062.py`.
//!
//! The Python file draws the Markdown image that an `<img>` tag became with the five renderers of
//! the old page and the panel, and checks that each draws one picture with the address of the image
//! and the label as its alt text. The scripts of the page go away with the port, so this test holds
//! `render` to what the five drew and to what the Python test asserts. The pictures, the links and
//! the visible text are read as the Python test reads them: the visible text is the text of the
//! markup with a space at each side of a block, and white space folded.

use aiia_contract::vectors::{self, Replay};
use aiia_ui_render::render;
use scraper::{Html, Node};
use serde_json::{Value, json};

const BLOCK: [&str; 21] = [
    "p",
    "br",
    "li",
    "ul",
    "ol",
    "blockquote",
    "pre",
    "hr",
    "div",
    "table",
    "thead",
    "tbody",
    "tr",
    "th",
    "td",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
];

/// The two messages whose alt text `render` writes differently from the old renderers, with what
/// `render` writes. `marked` unescapes the label, reads what is left as Markdown once more and keeps
/// the text of it, so `![n](a.png)` becomes `n`. CommonMark keeps the label as written once its
/// escapes are taken off, which is what comrak does. Either way the picture is one picture with no
/// link and no text beside it, which is all that the Python test asserts of these two messages.
const ALT_KEPT_AS_WRITTEN: [(&str, &str); 2] = [
    ("nested_image", "![n](a.png)"),
    ("nested_link", "[x](https://evil.example/)"),
];

fn messages(data: &Value) -> &[Value] {
    data["messages"].as_array().expect("messages")
}

/// The pictures, the links and the visible text of some markup.
fn observed(markup: &str) -> Value {
    let fragment = Html::parse_fragment(markup);
    let mut images = Vec::new();
    let mut links = 0;
    let mut text = String::new();
    let mut stack: Vec<(_, bool)> = fragment
        .root_element()
        .children()
        .rev()
        .map(|child| (child, false))
        .collect();
    while let Some((node, closing)) = stack.pop() {
        match node.value() {
            Node::Text(chunk) => text.push_str(chunk),
            Node::Element(element) => {
                if BLOCK.contains(&element.name()) {
                    text.push(' ');
                }
                if closing {
                    continue;
                }
                match element.name() {
                    "img" => images.push(json!({
                        "src": element.attr("src"),
                        "alt": element.attr("alt"),
                    })),
                    "a" => links += 1,
                    _ => {}
                }
                stack.push((node, true));
                stack.extend(node.children().rev().map(|child| (child, false)));
            }
            _ => {}
        }
    }
    json!({
        "images": images,
        "links": links,
        "text": text.split_whitespace().collect::<Vec<_>>().join(" "),
    })
}

#[test]
fn the_page_draws_each_message_as_the_five_old_renderers_did() {
    let data = vectors::load("images_render").expect("load vectors");
    assert_eq!(
        data["renderers"].as_array().map(Vec::len),
        Some(5),
        "the four scripts of the page and the panel"
    );
    let mut replay = Replay::new();
    let mut differing = 0;
    for message in messages(&data) {
        let prompt = message["prompt"].as_str().expect("prompt");
        let mut want = message["drawn"].clone();
        let name = message["name"].as_str().expect("name");
        if let Some((_, alt)) = ALT_KEPT_AS_WRITTEN.iter().find(|(known, _)| *known == name) {
            assert_ne!(
                want["images"][0]["alt"],
                json!(alt),
                "{name} no longer differs: take it off the list"
            );
            want["images"][0]["alt"] = json!(alt);
            differing += 1;
        }
        replay.check(
            "render",
            &json!({"name": name, "prompt": prompt}),
            &observed(&render(prompt).html),
            &want,
        );
    }
    replay.finish("images_render");
    assert_eq!(differing, ALT_KEPT_AS_WRITTEN.len());
}

#[test]
fn one_picture_and_nothing_else_with_the_label_as_its_alt_text() {
    let data = vectors::load("images_render").expect("load vectors");
    let url = &data["url"];
    let kinds = ["ordinary", "flattened", "document"];
    let mut seen_kinds = [0; 3];
    for message in messages(&data) {
        let name = &message["name"];
        let rendered = render(message["prompt"].as_str().expect("prompt"));
        let seen = observed(&rendered.html);
        let expect = &message["expect"];

        let images = seen["images"].as_array().expect("images");
        assert_eq!(images.len(), 1, "{name}: {}", rendered.html);
        assert_eq!(&images[0]["src"], url, "{name}: {}", rendered.html);
        if !expect["alt"].is_null() {
            assert_eq!(images[0]["alt"], expect["alt"], "{name}: {}", rendered.html);
        }
        assert_eq!(seen["links"], expect["links"], "{name}: {}", rendered.html);
        assert_eq!(seen["text"], expect["text"], "{name}: {}", rendered.html);

        // The page makes a picture open large unless a link wraps it.
        assert_eq!(rendered.images.len(), 1, "{name}");
        assert_eq!(rendered.images[0].zoomable, expect["links"] == 0, "{name}");

        let kind = message["kind"].as_str().expect("kind");
        let at = kinds.iter().position(|k| *k == kind).expect("a known kind");
        seen_kinds[at] += 1;
    }
    assert_eq!(seen_kinds, [14, 5, 3], "the messages of the Python file");
}
