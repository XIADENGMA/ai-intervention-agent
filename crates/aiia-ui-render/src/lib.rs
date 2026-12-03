//! The Markdown pipeline of the page. Its string logic builds and tests on the host.
//!
//! [`render`] takes the text of an agent message and returns the markup for the page, with the
//! facts that the page needs to finish the job in the DOM: the code blocks that get a copy
//! button, the images that open large, and whether MathJax has work. The order is the one of
//! the old page: the size cap, the math slots, the Markdown parser, the math restore, then the
//! passes that clean the markup. Highlighting, copy buttons, zoom and MathJax stay in the page.
//!
//! The parser is a part that the caller can bring ([`render_using`]). The page brings `marked`,
//! as the old page did, and so carries no parser. The host build and its tests use `comrak`
//! ([`render_with`]), which the recorded vectors of the old page replay against.

mod escape;
mod html;
mod jstext;
pub mod limits;
pub mod links;
mod markdown;
pub mod math_slots;
pub mod passes;
mod prepass;
mod raw_html;
pub mod strike;
pub mod url_check;

pub use raw_html::raw_html_as_text;
pub use url_check::{HostUrlCheck, ImageUrlCheck};

/// A code block of the markup, for the copy button of its toolbar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeBlock {
    /// The language of the block, `text` when the fence names none. The label of the toolbar is
    /// this in upper case, unless it is `text`.
    pub language: String,
    /// The text of the block, which is what the copy button puts on the clipboard.
    pub text: String,
}

/// An image that stays in the markup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptImage {
    /// The address, as the page reads it from the `src` attribute.
    pub src: String,
    /// The alternative text, as written. The page trims it for the label of the zoom button.
    pub alt: String,
    /// Whether the image opens large when it is clicked. An image inside a link keeps doing
    /// what its link does.
    pub zoomable: bool,
}

/// A message turned into markup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rendered {
    /// The markup to set as the content of the message element.
    pub html: String,
    /// Whether the markup holds a formula. The page loads MathJax and typesets it.
    pub has_math: bool,
    /// One entry for every `code-toolbar` in the markup, in order. The page puts a copy button
    /// in each toolbar and copies the text of its entry.
    pub code_blocks: Vec<CodeBlock>,
    /// One entry for every `<img>` in the markup, in order. The page makes the ones that are
    /// `zoomable` open large.
    pub images: Vec<PromptImage>,
}

/// Render a message. An image address is judged with the rules of a page on the local host.
pub fn render(markdown: &str) -> Rendered {
    render_with(markdown, &HostUrlCheck)
}

/// Render a message with `comrak`, the parser of the host build. `urls` tells whether the browser
/// would read an image address as a web address, which only the page can say.
pub fn render_with(markdown: &str, urls: &dyn ImageUrlCheck) -> Rendered {
    render_using(markdown, urls, &|text| Some(markdown::to_html(text)))
}

/// Render a message with a parser that the caller brings. The page brings `marked`, which the old
/// page used, so that the page does not carry a parser of its own. `parse` gets the text with its
/// formulas hidden and gives the markup. It gives `None` when the parser is missing or failed,
/// and the message is then shown as one plain block, as the old page did.
pub fn render_using(
    markdown: &str,
    urls: &dyn ImageUrlCheck,
    parse: &dyn Fn(&str) -> Option<String>,
) -> Rendered {
    if limits::exceeds_markdown_limit(markdown) {
        return plain_block(markdown);
    }
    let guard = math_slots::protect(markdown);
    let Some(parsed) = parse(&guard.text) else {
        return plain_block(markdown);
    };
    let (restored, spans) = if guard.segments.is_empty() {
        (parsed, 0)
    } else {
        let restored = math_slots::restore(&parsed, &guard.segments);
        (restored.html, restored.spans)
    };
    let passed = passes::apply(&restored, urls);
    Rendered {
        html: passed.html,
        has_math: spans > 0,
        code_blocks: passed.code_blocks,
        images: passed.images,
    }
}

/// The message as one block of plain text with no Markdown: what a message over the size cap
/// shows, and what the page shows when the parser is not there.
fn plain_block(markdown: &str) -> Rendered {
    Rendered {
        html: limits::plain_text_block(markdown),
        has_math: false,
        code_blocks: vec![CodeBlock {
            language: "text".to_owned(),
            text: markdown.to_owned(),
        }],
        images: Vec::new(),
    }
}
