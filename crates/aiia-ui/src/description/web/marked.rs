//! `marked.js` as the Markdown parser of the page.
//!
//! The shell loads `marked.js`, and the page calls it as the old page did, so the page carries no
//! parser of its own. The old page put three rules on `marked` before it called it. This file puts
//! the same three on it, in one call of `marked.use`:
//!
//! - `configureMarkedSecurity` of `app.js`: a text token is never taken as already escaped, and a
//!   line break in a message is a line break on the page.
//! - `DOMSecurity.rawHtmlAsText` of `dom-security.js`: the HTML that the author typed is shown as
//!   text. `aiia_ui_render::raw_html_as_text` writes it.
//! - `DOMSecurity.cjkFriendlyEmphasis` of `dom-security.js`: emphasis next to Chinese, Japanese and
//!   Korean text, and a limit on the work that emphasis and strike-through may cost.
//!
//! The rules are functions of Rust that `marked` calls. `marked` calls the emphasis rule once for
//! every opener of a paragraph and hands it the rest of the paragraph. So the rule reads the first
//! characters of those texts where they are, in JavaScript, and copies only the one text that it
//! rewrites. A copy for each call would cost the square of the paragraph.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use aiia_ui_render::limits::shorten_space_runs;
use aiia_ui_render::raw_html_as_text;
use js_sys::{Function, JsString, Object, Reflect, RegExp};
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue, throw_val};

use super::js;

/// What emphasis and strike-through may cost for one message, in characters: every call that
/// searches adds the length of what it searched. Past it, `*`, `_` and `~` are plain characters.
/// It is a third of a second on the page that the old limit was measured on.
const SCAN_BUDGET: u64 = 10_000_000;

/// A run of this many characters of one kind, with no space in it, is a blob of base64 or hex and
/// not a sentence. `marked` looks ahead over such a run from every character of it.
const LONG_RUN: u32 = 1024;

/// A run of delimiters is counted in JavaScript, with no call per character, once it is this long.
const SHORT_RUN: u32 = 16;

/// The most masked texts that are kept at a time. A nested run of text asks for its own.
const MASKED_KEPT: usize = 16;

const STAR: u16 = 0x2A;
const UNDERSCORE: u16 = 0x5F;
const TILDE: u16 = 0x7E;

thread_local! {
    static CONFIGURED: Cell<bool> = const { Cell::new(false) };
    static RULES: RefCell<Option<Rc<Rules>>> = const { RefCell::new(None) };
}

/// Parse the text with `marked`. `None` when `marked` is not on the page or when it threw, and the
/// caller then shows the text as one plain block, as the old page did.
pub fn parse(text: &str) -> Option<String> {
    let marked = js::global("marked")?;
    configure(&marked);
    RULES.with(|rules| {
        if let Some(rules) = rules.borrow().as_ref() {
            rules.spent.set(0);
        }
    });
    let text = shorten_space_runs(text);
    match js::call(&marked, "parse", &[&JsValue::from_str(&text)]) {
        Ok(markup) => markup.as_string(),
        Err(error) => {
            js::warn("marked.js parse failed:", &error);
            None
        }
    }
}

/// Put the rules on `marked`, once. A rule that cannot go in is left out, and the others stay.
fn configure(marked: &JsValue) {
    if CONFIGURED.with(|done| done.replace(true)) {
        return;
    }
    let rules = Rules::new(marked).map(Rc::new);
    let options = Object::new();
    js::set(&options, "breaks", &JsValue::TRUE);
    js::set(
        &options,
        "walkTokens",
        &hook(|token, _, _| {
            // After the tag that opens a `<code>`, `<pre>`, `<kbd>` or `<script>` run, `marked`
            // stops escaping the text, because it expects that tag to come out as markup. Here
            // the tag never does, so the text would reach the page as it was typed.
            let is_text = js::get(&token, "type")
                .and_then(|kind| kind.as_string())
                .as_deref()
                == Some("text");
            if is_text && js::get(&token, "escaped").is_some_and(|flag| flag.is_truthy()) {
                js::set(&token, "escaped", &JsValue::FALSE);
            }
            JsValue::UNDEFINED
        }),
    );
    let renderer = Object::new();
    js::set(
        &renderer,
        "html",
        &hook(|token, _, _| {
            let text = js::get(&token, "text")
                .and_then(|text| text.as_string())
                .unwrap_or_default();
            let block = js::get(&token, "block").is_some_and(|flag| flag.is_truthy());
            JsValue::from_str(&raw_html_as_text(&text, block))
        }),
    );
    js::set(&options, "renderer", &renderer);
    let tokenizer = Object::new();
    // A line that starts with a tag is an ordinary line of a paragraph, and the Markdown inside
    // it works. Not `false`, which would hand the line to the tokenizer that is replaced.
    js::set(&tokenizer, "html", &hook(|_, _, _| JsValue::UNDEFINED));
    if let Some(rules) = &rules {
        rules.add_to(&tokenizer);
    }
    js::set(&options, "tokenizer", &tokenizer);
    if let Err(error) = js::call(marked, "use", &[&options]) {
        js::warn("marked security config failed (ignored):", &error);
        return;
    }
    if let Some(rules) = rules {
        // The tokenizer that `marked` built for the rules is the `this` of the functions that
        // they wrap, and it is only there after `use`.
        if let Some(tokenizer) = js::get(marked, "defaults").and_then(|d| js::get(&d, "tokenizer"))
        {
            *rules.tokenizer.borrow_mut() = tokenizer;
        }
        RULES.with(|slot| *slot.borrow_mut() = Some(rules));
    }
}

/// A function for JavaScript that calls `f`. It is `Fn` and not `FnMut`, because the emphasis
/// rule is called again by the tokenizer that it calls. It lives as long as the page.
fn hook(f: impl Fn(JsValue, JsValue, JsValue) -> JsValue + 'static) -> JsValue {
    let closure = Closure::<dyn Fn(JsValue, JsValue, JsValue) -> JsValue>::new(f);
    let function = closure.as_ref().clone();
    closure.forget();
    function
}

/// The UTF-16 unit at `at`, or 0 past the end.
fn unit_at(text: &JsString, at: u32) -> u16 {
    let code = text.char_code_at(at);
    if code.is_nan() { 0 } else { code as u16 }
}

/// The character at `at` in a text of UTF-16 units. `None` for a lone surrogate.
fn char_at(units: &[u16], at: usize) -> Option<char> {
    char::decode_utf16(units.get(at..)?.iter().copied())
        .next()?
        .ok()
}

/// The last character before `at`, as one unit or two: a pair of surrogates counts as one.
fn point_before(units: &[u16], at: usize) -> &[u16] {
    let low = at.checked_sub(1).and_then(|last| units.get(last)).copied();
    if let (Some(0xDC00..=0xDFFF), Some(first)) = (low, at.checked_sub(2))
        && matches!(units.get(first), Some(0xD800..=0xDBFF))
    {
        return units.get(first..at).unwrap_or_default();
    }
    units.get(at.saturating_sub(1)..at).unwrap_or_default()
}

fn text_of(units: &[u16]) -> String {
    String::from_utf16_lossy(units)
}

fn matches_char(rule: &RegExp, ch: char) -> bool {
    let mut buffer = [0; 4];
    rule.test(ch.encode_utf8(&mut buffer))
}

/// One masked text that `marked` gave, with what the emphasis rule makes of it.
struct Masked {
    /// The text as `marked` gave it, to find it again.
    key: JsValue,
    units: Vec<u16>,
    /// The text for the tokenizer that is wrapped: the same text, or the rewritten one.
    shown: JsValue,
}

struct Rules {
    /// `Tokenizer.prototype.emStrong` and `.del`: the rules that are wrapped. Neither is called
    /// by name, because the call has to pass other arguments than the ones `marked` passed.
    em_strong: Function,
    del: Option<Function>,
    /// Whether `Tokenizer.prototype.inlineText` is there.
    inline_text: bool,
    /// The tokenizer that `marked` uses. The two rules above need it as `this`.
    tokenizer: RefCell<JsValue>,
    /// The work done on the message that is parsed now.
    spent: Cell<u64>,
    cjk: RegExp,
    punctuation: RegExp,
    alphanumeric: RegExp,
    blank: RegExp,
    blob: RegExp,
    stars: RegExp,
    underscores: RegExp,
    masked: RefCell<Vec<Rc<Masked>>>,
}

impl Rules {
    /// The rules, or `None` for a `marked` that has no `emStrong` tokenizer to build on.
    fn new(marked: &JsValue) -> Option<Self> {
        let prototype = js::get(&js::get(marked, "Tokenizer")?, "prototype")?;
        let em_strong = js::get(&prototype, "emStrong")?
            .dyn_into::<Function>()
            .ok()?;
        let del = js::get(&prototype, "del").and_then(|rule| rule.dyn_into::<Function>().ok());
        let inline_text = js::get(&prototype, "inlineText").is_some_and(|rule| rule.is_function());
        Some(Self {
            em_strong,
            del,
            inline_text,
            tokenizer: RefCell::new(JsValue::UNDEFINED),
            spent: Cell::new(0),
            cjk: RegExp::new(
                "[\\p{Script=Han}\\p{Script=Hiragana}\\p{Script=Katakana}\\p{Script=Hangul}\\p{Script=Bopomofo}\\u30FC]",
                "u",
            ),
            punctuation: RegExp::new("^[\\p{P}\\p{S}]$", "u"),
            alphanumeric: RegExp::new("^[\\p{L}\\p{N}]$", "u"),
            blank: RegExp::new("^\\s$", "u"),
            blob: RegExp::new("[A-Za-z0-9.!#$%&'*+\\/=?_`{|}~-]{1024,}", "y"),
            stars: RegExp::new("\\*+", "y"),
            underscores: RegExp::new("_+", "y"),
            masked: RefCell::new(Vec::new()),
        })
    }

    /// Add the rules to the `tokenizer` object that goes to `marked.use`.
    fn add_to(self: &Rc<Self>, tokenizer: &Object) {
        let rules = Rc::clone(self);
        js::set(
            tokenizer,
            "emStrong",
            &hook(move |src, masked, previous| rules.emphasis(&src, &masked, &previous)),
        );
        if self.del.is_some() {
            let rules = Rc::clone(self);
            js::set(
                tokenizer,
                "del",
                &hook(move |src, masked, previous| rules.strike(&src, &masked, &previous)),
            );
        }
        if self.inline_text {
            let rules = Rc::clone(self);
            js::set(
                tokenizer,
                "inlineText",
                &hook(move |src, _, _| rules.blob_text(&src)),
            );
        }
    }

    /// `emStrong(src, maskedSrc, prevChar)`. A run of `*` closes next to Chinese, Japanese and
    /// Korean text as it does next to a space: the CJK-friendly amendment to CommonMark.
    ///  - Opening: a letter of those scripts before the run counts as a space, so the run may open
    ///    when punctuation follows it.
    ///  - Closing: punctuation before a run that a letter of those scripts follows is shown to
    ///    `marked` as a letter, so the run may close. The letter has as many units as the character
    ///    it replaces, because `emStrong` cuts the masked text from its end.
    ///
    /// Only the masked text and the previous character that go to `emStrong` change. The text that
    /// the lexer keeps is the one that the author wrote, so links and code see that.
    fn emphasis(&self, src: &JsValue, masked: &JsValue, previous: &JsValue) -> JsValue {
        let (Some(src), Some(masked)) = (src.dyn_ref::<JsString>(), masked.dyn_ref::<JsString>())
        else {
            return JsValue::FALSE;
        };
        let delimiter = unit_at(src, 0);
        if delimiter != STAR && delimiter != UNDERSCORE {
            return JsValue::FALSE;
        }
        // The work is spent: no more emphasis in this text. `undefined` is not a token, and
        // `marked` does not ask the tokenizer that this one replaces.
        if self.spent.get() > SCAN_BUDGET {
            return JsValue::UNDEFINED;
        }
        let mut before = previous.clone();
        let mut shown: JsValue = masked.clone().into();
        if delimiter == STAR {
            let entry = self.masked_entry(masked);
            let index = entry.units.len().saturating_sub(src.length() as usize);
            if index > 0 && self.cjk.test(&text_of(point_before(&entry.units, index))) {
                before = JsValue::from_str(" ");
            }
            shown = entry.shown.clone();
        }
        self.measured(&self.em_strong, src, &shown, &before, delimiter)
    }

    /// `del(src, maskedSrc, prevChar)`: the same count for `~`.
    fn strike(&self, src: &JsValue, masked: &JsValue, previous: &JsValue) -> JsValue {
        let (Some(del), Some(src)) = (&self.del, src.dyn_ref::<JsString>()) else {
            return JsValue::FALSE;
        };
        if unit_at(src, 0) != TILDE {
            return JsValue::FALSE;
        }
        if self.spent.get() > SCAN_BUDGET {
            return JsValue::UNDEFINED;
        }
        self.measured(del, src, masked, previous, TILDE)
    }

    /// `inlineText(src)`: a run of 1,024 characters or more with no space in it, that nothing else
    /// took, is text as a whole. Inside it nothing is Markdown. `marked` looks ahead over the run
    /// from every character that it takes, and stops at each `*`, `_` and `!`, so a long run of
    /// those costs the square of its length: 128,000 asterisks took ten seconds.
    fn blob_text(&self, src: &JsValue) -> JsValue {
        let Some(text) = src.dyn_ref::<JsString>() else {
            return JsValue::FALSE;
        };
        if text.length() < LONG_RUN {
            return JsValue::FALSE;
        }
        self.blob.set_last_index(0);
        let Some(found) = js::call(&self.blob, "exec", &[src])
            .ok()
            .and_then(|found| Reflect::get_u32(&found, 0).ok())
            .filter(|found| found.is_string())
        else {
            return JsValue::FALSE;
        };
        let token = Object::new();
        js::set(&token, "type", &JsValue::from_str("text"));
        js::set(&token, "raw", &found);
        js::set(&token, "text", &found);
        token.into()
    }

    /// Call the tokenizer that is wrapped for the delimiter that starts `src`, and count what it
    /// costs. `false` when `marked` would stop at once, so that it goes on as it always did.
    fn measured(
        &self,
        tokenize: &Function,
        src: &JsString,
        masked: &JsValue,
        before: &JsValue,
        delimiter: u16,
    ) -> JsValue {
        let longest = if delimiter == TILDE { 3 } else { src.length() };
        let run = self.run_length(src, delimiter, longest);
        self.spent.set(self.spent.get() + u64::from(run));
        let before_text = before.as_string().unwrap_or_default();
        if !self.searches(src, run, delimiter, &before_text) {
            return JsValue::FALSE;
        }
        let this = self.tokenizer.borrow().clone();
        let token = match tokenize.call3(&this, src, masked, before) {
            Ok(token) => token,
            // A throw of the tokenizer goes on to `marked.parse`, which the page catches.
            Err(error) => throw_val(error),
        };
        let cost = if token.is_truthy() {
            js::get(&token, "raw")
                .and_then(|raw| raw.dyn_ref::<JsString>().map(JsString::length))
                .unwrap_or(0)
        } else {
            src.length()
        };
        self.spent.set(self.spent.get() + u64::from(cost));
        token
    }

    /// The length of the run of `delimiter` that starts `src`, up to `longest`.
    fn run_length(&self, src: &JsString, delimiter: u16, longest: u32) -> u32 {
        let mut run = 1;
        while run < longest.min(SHORT_RUN) && unit_at(src, run) == delimiter {
            run += 1;
        }
        if run < SHORT_RUN || run >= longest {
            return run;
        }
        // A long run: JavaScript counts it, in one call.
        let rule = if delimiter == STAR {
            &self.stars
        } else {
            &self.underscores
        };
        rule.set_last_index(0);
        let counted = js::call(rule, "exec", &[src])
            .ok()
            .and_then(|found| Reflect::get_u32(&found, 0).ok())
            .and_then(|found| found.dyn_ref::<JsString>().map(JsString::length));
        counted.map_or(run, |length| length.min(longest))
    }

    /// Whether `marked` goes on to search for a closer, which is the part that takes time, after
    /// the run of `run` delimiters that starts `src`. It decides from the character after the run
    /// and the one before it, and only the calls that surely stop at once say no here.
    fn searches(&self, src: &JsString, run: u32, delimiter: u16, before: &str) -> bool {
        if delimiter == TILDE && run > 2 {
            return false;
        }
        if run >= src.length() {
            return false;
        }
        let next = src
            .code_point_at(run)
            .as_f64()
            .and_then(|code| char::from_u32(code as u32));
        if next.is_some_and(|next| matches_char(&self.blank, next)) {
            return false;
        }
        // Underscore inside a word does not start emphasis.
        if delimiter == UNDERSCORE && self.alphanumeric.test(before) {
            return false;
        }
        // Punctuation after the run and a letter before it: the run cannot open.
        let cannot_open = next
            .is_some_and(|next| next != '~' && matches_char(&self.punctuation, next))
            && self.alphanumeric.test(before);
        !cannot_open
    }

    /// The masked text with the rewrite of the emphasis rule, from the few that are kept.
    fn masked_entry(&self, masked: &JsString) -> Rc<Masked> {
        let key: &JsValue = masked.as_ref();
        if let Some(found) = self.masked.borrow().iter().find(|entry| &entry.key == key) {
            return Rc::clone(found);
        }
        let units: Vec<u16> = String::from(masked).encode_utf16().collect();
        let shown = match self.rewrite(&units) {
            Some(rewritten) => JsValue::from_str(&text_of(&rewritten)),
            None => key.clone(),
        };
        let entry = Rc::new(Masked {
            key: key.clone(),
            units,
            shown,
        });
        let mut kept = self.masked.borrow_mut();
        if kept.len() >= MASKED_KEPT {
            kept.clear();
        }
        kept.push(Rc::clone(&entry));
        entry
    }

    /// The masked text with a letter in place of the punctuation that stands before a run of `*`
    /// that a letter of CJK scripts follows. `None` when no run needs it.
    fn rewrite(&self, units: &[u16]) -> Option<Vec<u16>> {
        let mut out: Option<Vec<u16>> = None;
        let mut copied = 0;
        let mut at = units.iter().position(|unit| *unit == STAR);
        while let Some(start) = at {
            let mut end = start + 1;
            while units.get(end) == Some(&STAR) {
                end += 1;
            }
            let follows_cjk = char_at(units, end).is_some_and(|ch| matches_char(&self.cjk, ch));
            if start > 0 && follows_cjk {
                let before = point_before(units, start);
                if self.punctuation.test(&text_of(before)) {
                    let out = out.get_or_insert_with(Vec::new);
                    out.extend_from_slice(
                        units
                            .get(copied..start.saturating_sub(before.len()))
                            .unwrap_or_default(),
                    );
                    // A letter with as many units as the punctuation that it replaces.
                    if before.len() == 1 {
                        out.push(u16::from(b'a'));
                    } else {
                        out.extend_from_slice(&[0xD835, 0xDC1A]);
                    }
                    copied = start;
                }
            }
            at = units
                .get(end..)
                .and_then(|rest| rest.iter().position(|unit| *unit == STAR))
                .map(|offset| end + offset);
        }
        let mut out = out?;
        out.extend_from_slice(units.get(copied..).unwrap_or_default());
        Some(out)
    }
}
