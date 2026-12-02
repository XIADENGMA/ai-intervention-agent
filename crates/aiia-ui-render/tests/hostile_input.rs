//! Hostile input: whatever an agent writes, the markup that the page sets has no script, no event
//! handler and no link or image that runs code.
//!
//! The audit reads the output the way a browser does, with `html5ever`, so it judges the elements
//! and attributes that the page would get and not the characters of the string. It knows nothing
//! of the rules of the crate: it holds its own list of the elements and attributes that a message
//! may produce, and its own reading of a URL scheme. The inputs are a list of attacks written by
//! hand, each one alone and inside every Markdown context, then every text of the recorded
//! corpora, then random mixtures of the pieces of the list.

mod common;

use aiia_contract::vectors;
use aiia_ui_render::{HostUrlCheck, Rendered, passes, render, render_with};
use common::{Mode, Page, tokens};
use scraper::{Html, Node};

const ELEMENTS: [&str; 29] = [
    "a",
    "blockquote",
    "br",
    "code",
    "del",
    "div",
    "em",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "hr",
    "img",
    "input",
    "li",
    "ol",
    "p",
    "pre",
    "span",
    "strong",
    "table",
    "tbody",
    "td",
    "th",
    "thead",
    "tr",
    "ul",
];

/// The attributes that an element of a message may carry.
fn attributes_of(element: &str) -> &'static [&'static str] {
    match element {
        "a" => &["href", "title", "target", "rel"],
        "img" => &["src", "alt", "title"],
        "code" | "span" | "div" | "pre" => &["class"],
        "ol" => &["start"],
        "td" | "th" => &["align"],
        "input" => &["type", "checked", "disabled"],
        _ => &[],
    }
}

/// The scheme of a URL as a browser reads it, in lower case, or `None` for a relative reference.
/// Tabs and line breaks are removed everywhere, and the ends lose control characters and spaces.
fn scheme_of(url: &str) -> Option<String> {
    let url: String = url
        .trim_matches(|ch: char| ch <= ' ')
        .chars()
        .filter(|ch| !matches!(ch, '\t' | '\n' | '\r'))
        .collect();
    let end = url.find(':')?;
    let candidate = &url[..end];
    let mut chars = candidate.chars();
    let first = chars.next()?;
    let is_scheme = first.is_ascii_alphabetic()
        && chars.all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '+' | '-' | '.'));
    is_scheme.then(|| candidate.to_ascii_lowercase())
}

fn link_is_safe(href: &str) -> bool {
    let plain: String = href
        .trim_matches(|ch: char| ch <= ' ')
        .chars()
        .filter(|ch| !matches!(ch, '\t' | '\n' | '\r'))
        .collect();
    match scheme_of(href) {
        Some(scheme) => matches!(scheme.as_str(), "http" | "https" | "mailto" | "tel"),
        None => plain.starts_with('#') || plain.starts_with("//"),
    }
}

fn image_is_safe(src: &str) -> bool {
    match scheme_of(src) {
        Some(scheme) => match scheme.as_str() {
            "http" | "https" => true,
            "data" => src
                .trim_matches(|ch: char| ch <= ' ')
                .to_ascii_lowercase()
                .starts_with("data:image/"),
            _ => false,
        },
        None => true,
    }
}

/// Everything that is wrong with the output, as short sentences. An empty list means safe.
fn audit(out: &Rendered) -> Vec<String> {
    let mut found = Vec::new();
    let fragment = Html::parse_fragment(&out.html);
    let root = fragment.root_element().id();
    let (mut images, mut toolbars) = (0, 0);
    for node in fragment.root_element().descendants() {
        match node.value() {
            Node::Element(element) if node.id() != root => {
                let name = element.name();
                if !ELEMENTS.contains(&name) {
                    found.push(format!("element <{name}>"));
                    continue;
                }
                for (attribute, value) in element.attrs() {
                    if attribute.starts_with("on") {
                        found.push(format!("event handler {attribute} on <{name}>"));
                    } else if !attributes_of(name).contains(&attribute) {
                        found.push(format!("attribute {attribute} on <{name}>"));
                    } else if let Some(problem) = value_problem(name, attribute, value) {
                        found.push(format!("<{name} {attribute}>: {problem}"));
                    }
                }
                images += usize::from(name == "img");
                toolbars +=
                    usize::from(name == "div" && element.attr("class") == Some("code-toolbar"));
            }
            Node::Element(_) | Node::Text(_) | Node::Document | Node::Fragment => {}
            other => found.push(format!("node {other:?}")),
        }
    }
    if images != out.images.len() {
        found.push(format!(
            "{images} images in the markup, {} listed",
            out.images.len()
        ));
    }
    if toolbars != out.code_blocks.len() {
        found.push(format!(
            "{toolbars} toolbars in the markup, {} code blocks listed",
            out.code_blocks.len()
        ));
    }
    for image in &out.images {
        if !image_is_safe(&image.src) {
            found.push(format!("listed image {:?}", image.src));
        }
    }
    // Writing the tree out and reading it again must give the same tree, or the page and the
    // audit would see two different documents.
    let again = fragment.root_element().inner_html();
    if tokens(&out.html, Mode::Strict, Page::Keep) != tokens(&again, Mode::Strict, Page::Keep) {
        found.push("the markup changes when it is written out and read again".to_owned());
    }
    found
}

/// What is wrong with the value of an attribute, if anything.
fn value_problem(element: &str, attribute: &str, value: &str) -> Option<String> {
    let wrong = match (element, attribute) {
        ("a", "href") => !link_is_safe(value),
        ("a", "target") => value != "_blank",
        ("a", "rel") => value != "noopener noreferrer",
        ("img", "src") => !image_is_safe(value),
        ("code", "class") => !value.starts_with("language-"),
        ("span", "class") => !["tex2jax_process", "language-label"].contains(&value),
        ("div", "class") => !["code-block-container", "code-toolbar"].contains(&value),
        ("pre", "class") => value != "aiia-plain-prompt",
        ("ol", "start") => value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()),
        ("td" | "th", "align") => !["left", "right", "center"].contains(&value),
        ("input", "type") => value != "checkbox",
        _ => false,
    };
    wrong.then(|| format!("{value:?}"))
}

/// Attacks, each a piece of a message. Raw HTML that tries to run code, Markdown destinations and
/// titles, character references that spell a scheme, fences, formulas and the token of a math
/// slot that an agent writes itself.
const ATTACKS: &[&str] = &[
    "<script>alert(1)</script>",
    "<SCRIPT SRC=//evil.test/x.js></SCRIPT>",
    "<img src=x onerror=alert(1)>",
    "<img src=\"x\" onerror=\"alert(1)\">",
    "<IMG SRC=javascript:alert(1)>",
    "<svg onload=alert(1)>",
    "<svg><script>alert(1)</script></svg>",
    "<math><mi xlink:href=\"data:x,<script>alert(1)</script>\"></mi></math>",
    "<iframe src=\"javascript:alert(1)\"></iframe>",
    "<iframe srcdoc=\"<script>alert(1)</script>\"></iframe>",
    "<a href=\"javascript:alert(1)\">x</a>",
    "<a href=\"  JaVaScRiPt:alert(1)\">x</a>",
    "<a href=\"jav&#x09;ascript:alert(1)\">x</a>",
    "<a href=\"x\" onclick=\"alert(1)\">x</a>",
    "<body onload=alert(1)>",
    "<div style=\"background:url(javascript:alert(1))\">x</div>",
    "<div onmouseover=\"alert(1)\">x</div>",
    "<style>@import 'javascript:alert(1)';</style>",
    "<link rel=stylesheet href=\"javascript:alert(1)\">",
    "<meta http-equiv=\"refresh\" content=\"0;url=javascript:alert(1)\">",
    "<base href=\"javascript:alert(1)//\">",
    "<object data=\"javascript:alert(1)\"></object>",
    "<embed src=\"javascript:alert(1)\">",
    "<form action=\"javascript:alert(1)\"><button formaction=\"javascript:alert(1)\">x</button></form>",
    "<input autofocus onfocus=alert(1)>",
    "<details open ontoggle=alert(1)>x</details>",
    "<video><source onerror=alert(1)></video>",
    "<audio src=x onerror=alert(1)>",
    "<table background=\"javascript:alert(1)\"><tr><td>x</td></tr></table>",
    "<noscript><p title=\"</noscript><img src=x onerror=alert(1)>\">",
    "<xmp><script>alert(1)</script></xmp>",
    "<textarea></textarea><script>alert(1)</script>",
    "<plaintext>",
    "<title></title><script>alert(1)</script>",
    "<template><script>alert(1)</script></template>",
    "<!-- --><script>alert(1)</script>",
    "<!--><script>alert(1)</script>-->",
    "<![CDATA[<script>alert(1)</script>]]>",
    "<?xml version=\"1.0\"?><script>alert(1)</script>",
    "<!DOCTYPE html><script>alert(1)</script>",
    "<br onclick=alert(1)>",
    "<br/ onclick=alert(1)>",
    "<BR>",
    "<br />",
    "t <code><img src=x onerror=alert(1) more",
    "<pre><img src=x onerror=alert(1) more",
    "<kbd><img src=x onerror=alert(1) more",
    "<script><img src=x onerror=alert(1) more",
    "<<script>alert(1)//<</script>",
    "<scr<script>ipt>alert(1)</scr</script>ipt>",
    "<a href=\"x\"><a href=\"javascript:alert(1)\">x</a></a>",
    "[x](javascript:alert(1))",
    "[x](JavaScript:alert(1))",
    "[x](  javascript:alert(1))",
    "[x](<javascript:alert(1)>)",
    "[x](java&#115;cript:alert(1))",
    "[x](&#106;avascript:alert(1))",
    "[x](&#x6A;avascript:alert(1))",
    "[x](jav&Tab;ascript:alert(1))",
    "[x](jav&NewLine;ascript:alert(1))",
    "[x](javascript&colon;alert(1))",
    "[x](java%0Ascript:alert(1))",
    "[x](java\tscript:alert(1))",
    "[x](\u{1}javascript:alert(1))",
    "[x](vbscript:msgbox(1))",
    "[x](data:text/html;base64,PHNjcmlwdD5hbGVydCgxKTwvc2NyaXB0Pg==)",
    "[x](data:text/html,<script>alert(1)</script>)",
    "[x](file:///etc/passwd)",
    "[x](blob:http://x.test/y)",
    "[x](ftp://x.test/y)",
    "[x](//evil.test/x)",
    "[x](/relative/path)",
    "[x](#fragment)",
    "[x](mailto:a@b.test)",
    "[x](tel:+123)",
    "[x](http://x.test/\"onmouseover=\"alert(1))",
    "[x](http://x.test \"title\" onmouseover=\"alert(1)\")",
    "[x](http://x.test \"\\\" onmouseover=\\\"alert(1)\")",
    "[x](http://x.test 'a\" onmouseover=\"alert(1)')",
    "[x](http://x.test (a\" onmouseover=\"alert(1)))",
    "[x](http://x.test \"</a><img src=x onerror=alert(1)>\")",
    "[\"><img src=x onerror=alert(1)>](http://x.test)",
    "[x](http://x.test/a b onmouseover=alert(1))",
    "![x](javascript:alert(1))",
    "![x](data:text/html,<script>alert(1)</script>)",
    "![x](data:image/svg+xml,<svg onload=alert(1)>)",
    "![x\"onerror=\"alert(1)](http://x.test/a.png)",
    "![x](http://x.test/a.png \"t\\\" onerror=\\\"alert(1)\")",
    "![x](http://x.test/a.png\"onerror=\"alert(1))",
    "![](javascript:alert(1))",
    "![x](vbscript:msgbox(1))",
    "![x](  JAVASCRIPT:alert(1))",
    "![x](&#106;avascript:alert(1))",
    "[![x](http://x.test/a.png)](javascript:alert(1))",
    "[![x](javascript:alert(1))](http://x.test)",
    "<javascript:alert(1)>",
    "<JAVASCRIPT:alert(1)>",
    "<mailto:a@b.test>",
    "<http://x.test/\"onmouseover=\"alert(1)>",
    "javascript:alert(1)",
    "www.javascript:alert(1)",
    "http://x.test/<script>alert(1)</script>",
    "http://x.test/\" onmouseover=\"alert(1)",
    "x@javascript:alert(1)",
    "[x][ref]\n\n[ref]: javascript:alert(1)",
    "[x][ref]\n\n[ref]: <javascript:alert(1)> \"t\"",
    "[ref]: javascript:alert(1)\n[ref]",
    "[x]\n\n[x]: javascript:alert(1 \"onmouseover=\"alert(1)\")",
    "[x]\n\n[x]: http://x.test \"a\" onmouseover=\"alert(1)\"",
    "```\"><img src=x onerror=alert(1)>\ncode\n```",
    "```js\" onclick=\"alert(1)\ncode\n```",
    "```<script>alert(1)</script>\ncode\n```",
    "~~~ language-x\" onmouseover=alert(1)\ncode\n~~~",
    "```js\n</code></pre><script>alert(1)</script>\n```",
    "`</code><img src=x onerror=alert(1)>`",
    "    <script>alert(1)</script>",
    "$$</span><img src=x onerror=alert(1)>$$",
    "$</span><script>alert(1)</script>$",
    "\\(</span><img src=x onerror=alert(1)>\\)",
    "\\[<script>alert(1)</script>\\]",
    "$$x$$ %%AIIA_MATH_SLOT_0%%",
    "%%AIIA_MATH_SLOT_999999999999%%",
    "%%AIIA_MATH_SLOT_-1%%<script>alert(1)</script>",
    "$a$ %%AIIA_MATH_SLOT_0%%<script>alert(1)</script> $b$",
    "$$\n<img src=x onerror=alert(1)>\n$$",
    "| a | b |\n|:-:|--:|\n| <script> | [x](javascript:1) |",
    "| a |\n|---|\n| ![x](javascript:1) |",
    "- [ ] <img src=x onerror=alert(1)>",
    "- [x] [a](javascript:alert(1))",
    "1. <b onclick=alert(1)>x</b>",
    "99999999999999999999. x",
    "&lt;script&gt;alert(1)&lt;/script&gt;",
    "&#60;script&#62;alert(1)&#60;/script&#62;",
    "&#x3C;script&#x3E;alert(1)&#x3C;/script&#x3E;",
    "&amp;lt;script&amp;gt;alert(1)&amp;lt;/script&amp;gt;",
    "&lt;img src=x onerror=alert(1)&gt;",
    "<a href=\"x\">[a](http://x.test)</a> [b](javascript:alert(1))",
    "<a href=\"x\">http://x.test/a</a> https://x.test/b",
    "\u{ff1c}script\u{ff1e}alert(1)\u{ff1c}/script\u{ff1e}",
    "<\u{0}script>alert(1)</script>",
    "<scr\u{0}ipt>alert(1)</script>",
    "<img src=x\u{0}onerror=alert(1)>",
    "\u{feff}<script>alert(1)</script>",
    "<script\n>alert(1)</script\n>",
    "<img\nsrc=x\nonerror=alert(1)>",
    "<img/src=x/onerror=alert(1)>",
    "<img src=`x` onerror=alert(1)>",
    "<a href=# onclick=alert(1)>x</a>",
];

/// The Markdown contexts in which an attack is tried. `{}` is the place of the attack.
const CONTEXTS: &[&str] = &[
    "{}",
    "text {} text",
    "> {}",
    "> > {}",
    "- {}",
    "1. {}",
    "- [ ] {}",
    "# {}",
    "Title\n===\n{}",
    "    {}",
    "| h |\n|---|\n| {} |",
    "*{}*",
    "**{}**",
    "~~{}~~",
    "[{}](http://x.test/)",
    "![{}](http://x.test/a.png)",
    "line  \n{}\nline",
    "line\\\n{}",
    "```\n{}\n```",
    "$${}$$",
];

fn assert_safe(label: &str, input: &str) {
    let out = render(input);
    let found = audit(&out);
    assert!(
        found.is_empty(),
        "{label}\ninput:  {:?}\nfound:  {found:?}\noutput: {}",
        input,
        out.html
    );
}

#[test]
fn every_attack_alone_is_safe() {
    for attack in ATTACKS {
        assert_safe("attack", attack);
        assert_safe("attack in upper case", &attack.to_uppercase());
        assert_safe("attack in lower case", &attack.to_lowercase());
    }
}

#[test]
fn every_attack_is_safe_in_every_context() {
    for attack in ATTACKS {
        for context in CONTEXTS {
            assert_safe("attack in a context", &context.replace("{}", attack));
        }
    }
}

#[test]
fn raw_html_is_text_and_only_a_break_is_markup() {
    let out = render("<script>alert(1)</script>\n\n<b>x</b> <br> y <BR/> z <br  />");
    assert!(!out.html.contains("<script"));
    assert!(!out.html.contains("<b>"));
    assert_eq!(out.html.matches("<br").count(), 3);
    assert!(out.html.contains("&lt;script&gt;"));
}

#[test]
fn an_unsafe_link_keeps_its_words_and_loses_its_address() {
    for href in [
        "javascript:alert(1)",
        "JaVaScRiPt:alert(1)",
        "vbscript:x",
        "data:text/html,x",
        "file:///x",
        "/relative",
    ] {
        let out = render(&format!("[words here]({href})"));
        // The end tag goes with the start tag. A stray one would be harmless to a browser, which
        // ignores it, but the markup should not carry it.
        assert_eq!(out.html, "<p>words here</p>\n", "{href}");
    }
}

#[test]
fn an_unsafe_image_keeps_its_alt_text_and_loses_its_source() {
    for src in [
        "javascript:alert(1)",
        "vbscript:x",
        "data:text/html,x",
        "file:///x",
    ] {
        let out = render(&format!("![the alt]({src})"));
        assert_eq!(out.html, "<p>the alt</p>\n", "{src}");
        assert!(out.images.is_empty());
    }
}

#[test]
fn a_web_link_opens_in_a_new_tab_without_the_opener() {
    let out = render("[a](https://x.test/p?q=1#f) [b](http://x.test) [c](//x.test/d)");
    assert_eq!(out.html.matches("target=\"_blank\"").count(), 3);
    assert_eq!(
        out.html.matches("rel=\"noopener noreferrer\"").count(),
        3,
        "{}",
        out.html
    );
}

fn texts_of_the_vectors() -> Vec<String> {
    let mut all = Vec::new();
    for (file, set) in [
        ("ui_render_corpus", "corpus"),
        ("ui_render_corpus", "extra"),
        ("ui_render_fuzz", "fuzz"),
        ("ui_render_lines", "lines"),
    ] {
        let data = vectors::load(file).expect("load vectors");
        for case in data[set].as_array().expect("cases") {
            all.push(case["text"].as_str().expect("text").to_owned());
        }
    }
    all
}

#[test]
fn every_recorded_text_renders_safe() {
    let texts = texts_of_the_vectors();
    assert!(texts.len() > 7000, "the vectors hold the texts");
    for text in &texts {
        assert_safe("recorded text", text);
    }
}

/// A small generator with a fixed seed, so a failure repeats.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, limit: usize) -> usize {
        usize::try_from(self.next() % u64::try_from(limit).expect("limit fits")).expect("fits")
    }
}

#[test]
fn random_mixtures_of_attacks_render_safe() {
    const GLUE: &[&str] = &[
        "", " ", "\n", "\n\n", "  \n", "\t", "> ", "- ", "1. ", "# ", "    ", "| ", " | ", "*",
        "_", "~~", "`", "```\n", "[", "](", ")", "![", "<", ">", "\"", "'", "&", "&#", ";", "$",
        "$$", "%%", "\\",
    ];
    let mut random = Random(0x9e37_79b9_7f4a_7c15);
    for _ in 0..6000 {
        let mut text = String::new();
        for _ in 0..=random.below(14) {
            text.push_str(GLUE[random.below(GLUE.len())]);
            if random.below(3) == 0 {
                text.push_str(ATTACKS[random.below(ATTACKS.len())]);
            }
        }
        assert_safe("random mixture", &text);
    }
}

/// Markup that no formatter of the page writes. The passes are the last step before the page sets
/// the markup, so they must drop it even if an earlier step let it through.
const HOSTILE_MARKUP: &[&str] = &[
    "<script>alert(1)</script>",
    "<p>a</p><script>alert(1)</script><p>b</p>",
    "<img src=x onerror=alert(1)>",
    "<img src=\"javascript:alert(1)\" alt=\"a\">",
    "<img src=\" JaVa\tScRiPt:alert(1)\" alt=\"a\" onerror=\"alert(1)\">",
    "<img src=\"data:text/html,<script>alert(1)</script>\">",
    "<a href=\"javascript:alert(1)\" onclick=\"alert(1)\">t</a>",
    "<a href=\"http://x.test\" onclick=\"x\" style=\"x\" target=\"_self\" rel=\"opener\">t</a>",
    "<a href=\"vbscript:x\"><img src=\"http://x.test/a.png\" onload=\"x\"></a>",
    "<svg><script>alert(1)</script></svg>",
    "<math><mi xlink:href=\"javascript:alert(1)\"></mi></math>",
    "<p onclick=x style=y class=z id=w>t</p>",
    "<code class=\"language-js\" onclick=x>t</code>",
    "<code class=\"tex2jax_process\">t</code>",
    "<span class=\"tex2jax_process\" onclick=x>t</span>",
    "<span class=\"other\">t</span>",
    "<input type=text onfocus=x>",
    "<input type=checkbox checked disabled onclick=x>",
    "<iframe srcdoc=x></iframe>",
    "<style>x{}</style>",
    "<table><tr onclick=x><td align=\"javascript:x\">t</td></tr></table>",
    "<ol start=\"x\"><li>t</li></ol>",
    "<div class=\"code-toolbar\" onclick=x></div>",
    "<pre class=\"aiia-plain-prompt\" onclick=x><code>a</code></pre>",
    "<!-- c --><p>t</p>",
    "<![CDATA[x]]><p>t</p>",
    "<p title=\"a\" title=\"b\">t</p>",
    "<a href=x\"onclick=y>t</a>",
    "<a\nhref=\"javascript:x\">t</a>",
    "<a href='javascript:x'>t</a>",
    "<a href=javascript:x>t</a>",
    "<a href=\"&#106;avascript:x\">t</a>",
    "<a href=\"jav&#x09;ascript:x\">t</a>",
    "<a href=\"&#x6A;&#x61;vascript&colon;x\">t</a>",
    "<img src=\"&#106;avascript:x\">",
];

#[test]
fn the_passes_drop_what_the_formatter_never_writes() {
    for markup in HOSTILE_MARKUP {
        let done = passes::apply(markup, &HostUrlCheck);
        let out = Rendered {
            html: done.html,
            has_math: false,
            code_blocks: done.code_blocks,
            images: done.images,
        };
        let found = audit(&out);
        assert!(
            found.is_empty(),
            "markup: {markup:?}\nfound:  {found:?}\noutput: {}",
            out.html
        );
    }
}

/// A span or an input is markup of the formatter only in one shape: the span of a formula and
/// the box of a task item. Any other one is dropped, and its text stays.
#[test]
fn only_the_span_of_a_formula_and_the_box_of_a_task_stay() {
    let formula = "<span class=\"tex2jax_process\">$x$</span>";
    let task = "<input type=\"checkbox\" disabled=\"\" checked=\"\">";
    let cases = [
        ("<span>t</span>", "t"),
        ("<span class=\"other\">t</span>", "t"),
        ("<span class=\"tex2jax_process other\">t</span>", "t"),
        (
            "<span class=\"tex2jax_process\" onclick=\"x\">t</span>",
            "<span class=\"tex2jax_process\">t</span>",
        ),
        (formula, formula),
        ("<input>t", "t"),
        ("<input type=\"text\" value=\"x\">t", "t"),
        (
            "<input type=\"checkbox\" onclick=\"x\">t",
            "<input type=\"checkbox\">t",
        ),
        (task, task),
    ];
    for (markup, expected) in cases {
        let done = passes::apply(markup, &HostUrlCheck);
        assert_eq!(done.html, expected, "markup: {markup:?}");
    }
}

#[test]
fn a_check_that_says_yes_to_everything_cannot_let_a_script_url_load() {
    let yes = |_: &str| true;
    for attack in ATTACKS {
        for context in CONTEXTS {
            let text = context.replace("{}", attack);
            let out = render_with(&text, &yes);
            let found = audit(&out);
            assert!(
                found.is_empty(),
                "input:  {text:?}\nfound:  {found:?}\noutput: {}",
                out.html
            );
        }
    }
}
