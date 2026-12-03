//! How a message shows the HTML that its author typed.
//!
//! The old page set a rule on `marked`: every tag, comment and declaration that the author wrote
//! comes out as text, and only `<br>` is a line break (`rawHtmlAsText` of `dom-security.js`). The
//! page keeps `marked` and gives it this function as the writer of its `html` tokens. The host
//! build of the Markdown pipeline uses the same function for the line break test.

use crate::escape::escape_attribute_into;
use crate::jstext;

/// `<br>`, `<br/>` and `<br />` in any case: the pattern `^<br\s*\/?>$` of the old page, whose
/// `\s` is the space set of JavaScript.
pub(crate) fn is_line_break(tag: &str) -> bool {
    if !tag
        .get(..3)
        .is_some_and(|head| head.eq_ignore_ascii_case("<br"))
    {
        return false;
    }
    let Some(inner) = tag.get(3..).and_then(|rest| rest.strip_suffix('>')) else {
        return false;
    };
    let inner = inner.strip_suffix('/').unwrap_or(inner);
    inner.chars().all(jstext::is_space)
}

/// The markup for a piece of HTML that the parser found in a message. A line break stays one.
/// Anything else is shown as typed, escaped. `block` is a piece that the parser read as a block
/// of its own: it becomes a paragraph, with a line break where the author broke the line.
pub fn raw_html_as_text(text: &str, block: bool) -> String {
    if is_line_break(text) {
        return "<br>".to_owned();
    }
    let mut shown = String::with_capacity(text.len() + text.len() / 4);
    escape_attribute_into(&mut shown, text);
    if !block {
        return shown;
    }
    format!("<p>{}</p>\n", shown.replace('\n', "<br>"))
}

#[cfg(test)]
mod tests {
    use super::raw_html_as_text;

    /// Recorded from the renderer that `DOMSecurity.rawHtmlAsText()` returns, run in Node on the
    /// file `dom-security.js` of the baseline: text, block flag, markup.
    const RECORDED: &[(&str, bool, &str)] = &[
        ("<br>", false, "<br>"),
        ("<BR/>", false, "<br>"),
        ("<br  />", false, "<br>"),
        ("<br\t/>", false, "<br>"),
        ("<br\n/>", false, "<br>"),
        ("<br>x", false, "&lt;br&gt;x"),
        ("<b>", false, "&lt;b&gt;"),
        ("</b>", false, "&lt;/b&gt;"),
        ("<!-- note -->", false, "&lt;!-- note --&gt;"),
        (
            "<a href=\"x\" title='y'>",
            false,
            "&lt;a href=&quot;x&quot; title=&#39;y&#39;&gt;",
        ),
        (
            "<div>\nline & <two>\n</div>",
            true,
            "<p>&lt;div&gt;<br>line &amp; &lt;two&gt;<br>&lt;/div&gt;</p>\n",
        ),
        ("<br>", true, "<br>"),
        ("", false, ""),
        (
            "<img src=x onerror=alert(1)>",
            false,
            "&lt;img src=x onerror=alert(1)&gt;",
        ),
    ];

    #[test]
    fn the_markup_is_the_one_of_the_old_renderer() {
        for (text, block, markup) in RECORDED {
            assert_eq!(raw_html_as_text(text, *block), *markup, "{text:?}");
        }
    }
}
