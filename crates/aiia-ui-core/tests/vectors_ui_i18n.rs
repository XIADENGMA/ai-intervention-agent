//! Replays `contract/vectors/ui_i18n.json.gz`, recorded from `i18n.js` by
//! `tools/golden/js/ui_i18n.mjs`.
//!
//! `Intl` is the one thing that Rust cannot run, so the replay answers from the table that the
//! recorder wrote. A page call that asks about a number outside the table fails the test, which
//! shows that the Rust code asks `Intl` the same questions as the old code.
//!
//! The scripts are played by a small stand-in for the page. It owns the document, the storage,
//! the requests that wait for an answer, and the callers that wait for them. It resumes those
//! callers in the order in which they began to wait, as promises do, and that order is part of
//! what the file proves.

mod common;

use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::rc::Rc;
use std::sync::OnceLock;

use aiia_contract::vectors::{self, Replay};
use aiia_ui_core::i18n::{
    self, Answer, DOM_BINDINGS, EnsureDefault, I18nError, InitOptions, InitPlan, Kind, LangApplied,
    LangSources, Load, Options, Params, Target, Translator,
};
use aiia_ui_core::intl::{NoIntl, NumberFormat, PluralCategory, PluralRules};
use aiia_ui_core::jscompat::{self, JsValue};
use common::{canon, canon_f64, cases, js_value, num, text};
use serde_json::{Map, Value, json};

const LANGS: [&str; 4] = ["en", "zh-CN", "zh-TW", "pseudo"];

fn data() -> &'static Value {
    static DATA: OnceLock<Value> = OnceLock::new();
    DATA.get_or_init(|| vectors::load("ui_i18n").expect("load vectors"))
}

fn whole(value: &Value) -> usize {
    usize::try_from(value.as_u64().expect("a whole number")).expect("fits in usize")
}

fn str_of(value: &Value) -> &str {
    value.as_str().expect("a string")
}

// --- Intl, answered from the recorded table

/// What the recorded `Intl` said about the numbers that the file asks about.
struct Tables {
    /// The JavaScript text of each number, with `-0` kept apart from `0`.
    numbers: Vec<String>,
    plural: BTreeMap<(String, bool), Vec<PluralCategory>>,
    format: BTreeMap<String, Vec<String>>,
}

#[derive(Clone)]
struct TableIntl(Rc<Tables>);

fn number_name(n: f64) -> String {
    str_of(&canon_f64(n)["$n"]).to_owned()
}

impl TableIntl {
    fn new() -> Self {
        let intl = &data()["intl"];
        let numbers = cases(intl, "numbers")
            .iter()
            .map(|n| number_name(num(n)))
            .collect();
        let mut plural = BTreeMap::new();
        let mut format = BTreeMap::new();
        for lang in LANGS {
            for (kind, ordinal) in [("cardinal", false), ("ordinal", true)] {
                let names = cases(&intl["plural"][lang], kind)
                    .iter()
                    .map(|name| PluralCategory::from_name(str_of(name)).expect("a plural category"))
                    .collect();
                plural.insert((lang.to_owned(), ordinal), names);
            }
            let texts = cases(&intl["number"], lang)
                .iter()
                .map(|t| str_of(t).to_owned())
                .collect();
            format.insert(lang.to_owned(), texts);
        }
        Self(Rc::new(Tables {
            numbers,
            plural,
            format,
        }))
    }

    fn index(&self, n: f64) -> usize {
        let name = number_name(n);
        self.0
            .numbers
            .iter()
            .position(|known| *known == name)
            .unwrap_or_else(|| panic!("the table has no number {name}"))
    }
}

impl PluralRules for TableIntl {
    fn select(&self, lang: &str, ordinal: bool, n: f64) -> Option<PluralCategory> {
        let table = self
            .0
            .plural
            .get(&(lang.to_owned(), ordinal))
            .unwrap_or_else(|| panic!("the table has no plural rules for {lang}"));
        Some(table[self.index(n)])
    }
}

impl NumberFormat for TableIntl {
    fn format(&self, lang: Option<&str>, n: f64) -> Option<String> {
        let lang = lang.expect("the page names a language when it formats a number");
        let table = self
            .0
            .format
            .get(lang)
            .unwrap_or_else(|| panic!("the table has no number format for {lang}"));
        Some(table[self.index(n)].clone())
    }
}

fn translator() -> Translator<TableIntl> {
    Translator::new(TableIntl::new())
}

// --- recorded values

fn is_tag(map: &Map<String, Value>) -> bool {
    map.len() == 1
        && ["$utf16", "$num", "$undefined"]
            .iter()
            .any(|tag| map.contains_key(*tag))
}

/// The arguments of a call. A value that is not an object counts as no arguments, which is how
/// the old code reads it too.
fn params_of(value: &Value) -> Option<Params> {
    match value {
        Value::Object(map) if !is_tag(map) => Some(
            map.iter()
                .map(|(name, item)| (name.clone(), js_value(item)))
                .collect(),
        ),
        _ => None,
    }
}

fn options_json(options: &Options) -> Value {
    Value::Object(
        options
            .iter()
            .map(|(name, body)| (name.to_owned(), Value::String(body.to_owned())))
            .collect(),
    )
}

fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Plural => "plural",
        Kind::SelectOrdinal => "selectordinal",
        Kind::Select => "select",
    }
}

/// UTF-16 units before a byte offset. The recorder counts units, and the crate counts bytes.
fn units_before(text: &str, byte: usize) -> usize {
    text[..byte].encode_utf16().count()
}

/// The byte offset of a UTF-16 offset that lies between whole code points.
fn byte_at(text: &str, units: usize) -> usize {
    let mut seen = 0;
    for (index, ch) in text.char_indices() {
        if seen >= units {
            return index;
        }
        seen += ch.len_utf16();
    }
    text.len()
}

fn string_json(text: &str) -> Value {
    Value::String(text.to_owned())
}

/// A value with the keys of every object in sorted order. The order of the options of a block is
/// not behavior: the old code looks an option up by name and never lists them.
fn sorted(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let ordered: BTreeMap<&String, Value> = map
                .iter()
                .map(|(name, item)| (name, sorted(item)))
                .collect();
            Value::Object(
                ordered
                    .into_iter()
                    .map(|(name, item)| (name.clone(), item))
                    .collect(),
            )
        }
        Value::Array(items) => Value::Array(items.iter().map(sorted).collect()),
        other => other.clone(),
    }
}

// --- the table

#[test]
fn the_table_of_intl_holds_one_answer_for_each_number() {
    let intl = &data()["intl"];
    let count = cases(intl, "numbers").len();
    assert!(count > 50, "the table is too small to mean anything");
    for lang in LANGS {
        for kind in ["cardinal", "ordinal"] {
            let names = cases(&intl["plural"][lang], kind);
            assert_eq!(names.len(), count, "{lang} {kind}");
            for name in names {
                let category = PluralCategory::from_name(str_of(name)).expect("a category");
                assert_eq!(category.as_str(), str_of(name));
            }
        }
        assert_eq!(cases(&intl["number"], lang).len(), count, "{lang} numbers");
    }
}

// --- which language the page speaks

#[test]
fn language_names_are_normalized_as_the_page_does() {
    let mut replay = Replay::new();
    for case in cases(data(), "normalize_lang") {
        let got = i18n::normalize_lang(&text(&case["raw"]));
        replay.check(
            "normalize_lang",
            &case["raw"],
            &string_json(got),
            &case["lang"],
        );
    }
    replay.finish("ui_i18n normalize_lang");
}

#[test]
fn the_direction_follows_the_language() {
    let mut replay = Replay::new();
    for case in cases(data(), "lang_to_dir") {
        let got = i18n::lang_to_dir(&text(&case["lang"]));
        replay.check(
            "lang_to_dir",
            &case["lang"],
            &string_json(got),
            &case["dir"],
        );
    }
    replay.finish("ui_i18n lang_to_dir");
}

#[test]
fn the_language_comes_from_the_first_source_that_has_one() {
    let mut replay = Replay::new();
    for case in cases(data(), "detect") {
        let sources = LangSources {
            query: case["query"].as_str(),
            saved: case["saved"].as_str(),
            page_default: case["page"].as_str(),
            navigator: case["navigator"].as_str(),
        };
        let got = i18n::detect_lang(&sources);
        replay.check("detect_lang", case, &string_json(got), &case["lang"]);
    }
    replay.finish("ui_i18n detect");
}

#[test]
fn the_constants_are_the_ones_of_the_file() {
    assert_eq!(i18n::DEFAULT_LANG, "en");
    assert_eq!(i18n::SAVED_LANG_KEY, "aiia_i18n_lang");
    assert_eq!(i18n::PAGE_LANG_KEY, "aiia-page-language");
    assert_eq!(i18n::FSI, '\u{2068}');
    assert_eq!(i18n::PDI, '\u{2069}');
}

// --- the helpers of the message format

#[test]
fn apostrophes_hide_and_return() {
    let mut replay = Replay::new();
    for case in cases(data(), "escape") {
        let got = i18n::escape_apostrophes(&text(&case["in"]));
        replay.check(
            "escape_apostrophes",
            &case["in"],
            &canon(&string_json(&got)),
            &canon(&case["out"]),
        );
    }
    for case in cases(data(), "unescape") {
        let got = i18n::unescape_pua(&text(&case["in"]));
        replay.check(
            "unescape_pua",
            &case["in"],
            &canon(&string_json(&got)),
            &canon(&case["out"]),
        );
    }
    replay.finish("ui_i18n escape");
}

#[test]
fn blocks_are_found_where_the_page_finds_them() {
    let mut replay = Replay::new();
    for case in cases(data(), "blocks") {
        let template = text(&case["in"]);
        let from = byte_at(&template, whole(&case["from"]));
        let got = match i18n::find_block(&template, from) {
            Some(block) => json!({
                "start": units_before(&template, block.start),
                "end": units_before(&template, block.end),
                "argName": block.arg,
                "kind": kind_name(block.kind),
                "options": options_json(&block.options),
            }),
            None => Value::Null,
        };
        replay.check(
            "find_block",
            case,
            &sorted(&canon(&got)),
            &sorted(&canon(&case["out"])),
        );
    }
    replay.finish("ui_i18n blocks");
}

#[test]
fn options_are_read_as_the_page_reads_them() {
    let mut replay = Replay::new();
    for case in cases(data(), "options") {
        let got = options_json(&i18n::parse_options(&text(&case["in"])));
        replay.check(
            "parse_options",
            &case["in"],
            &sorted(&canon(&got)),
            &sorted(&canon(&case["out"])),
        );
    }
    replay.finish("ui_i18n options");
}

#[test]
fn a_hash_changes_only_outside_braces() {
    let mut replay = Replay::new();
    for case in cases(data(), "hash") {
        let got = i18n::replace_hash_at_depth0(&text(&case["in"]), &text(&case["replacement"]));
        replay.check(
            "replace_hash_at_depth0",
            case,
            &canon(&string_json(&got)),
            &canon(&case["out"]),
        );
    }
    replay.finish("ui_i18n hash");
}

#[test]
fn fillers_are_filled_from_own_names() {
    let mut replay = Replay::new();
    for case in cases(data(), "mustache") {
        let params = params_of(&case["params"]);
        let got = i18n::interpolate_mustache(&text(&case["template"]), params.as_ref());
        replay.check(
            "interpolate_mustache",
            case,
            &canon(&string_json(&got)),
            &canon(&case["out"]),
        );
    }
    replay.finish("ui_i18n mustache");
}

#[test]
fn an_option_is_chosen_by_count_or_by_value() {
    let intl = TableIntl::new();
    let mut replay = Replay::new();
    for case in cases(data(), "select") {
        let options = i18n::parse_options(&text(&case["src"]));
        let got = match str_of(&case["kind"]) {
            "plural" => i18n::select_plural_option(
                &options,
                num(&case["count"]),
                str_of(&case["lang"]),
                case["ordinal"].as_bool().expect("flag"),
                &intl,
            ),
            "select" => i18n::select_select_option(&options, &js_value(&case["value"])),
            other => panic!("unknown kind {other}"),
        };
        replay.check(
            "select option",
            case,
            &canon(&string_json(got)),
            &canon(&case["out"]),
        );
    }
    replay.finish("ui_i18n select");
}

#[test]
fn blocks_are_rendered_with_the_arguments() {
    let intl = TableIntl::new();
    let mut replay = Replay::new();
    for case in cases(data(), "render_blocks") {
        let params = params_of(&case["params"]);
        let got = i18n::render_blocks(
            &text(&case["template"]),
            params.as_ref(),
            str_of(&case["lang"]),
            &intl,
        );
        replay.check(
            "render_blocks",
            case,
            &canon(&string_json(&got)),
            &canon(&case["out"]),
        );
    }
    replay.finish("ui_i18n render_blocks");
}

#[test]
fn a_page_without_intl_uses_its_own_rules() {
    let mut replay = Replay::new();
    for case in cases(data(), "nointl_select") {
        let options = i18n::parse_options(&text(&case["src"]));
        let got = i18n::select_plural_option(
            &options,
            num(&case["count"]),
            str_of(&case["lang"]),
            case["ordinal"].as_bool().expect("flag"),
            &NoIntl,
        );
        replay.check(
            "select option without Intl",
            case,
            &canon(&string_json(got)),
            &canon(&case["out"]),
        );
    }
    for case in cases(data(), "nointl_render") {
        let params = params_of(&case["params"]);
        let got = i18n::render_blocks(
            &text(&case["template"]),
            params.as_ref(),
            str_of(&case["lang"]),
            &NoIntl,
        );
        replay.check(
            "render_blocks without Intl",
            case,
            &canon(&string_json(&got)),
            &canon(&case["out"]),
        );
    }
    replay.finish("ui_i18n without Intl");
}

#[test]
fn a_message_goes_through_t() {
    let mut replay = Replay::new();
    for case in cases(data(), "messages") {
        let template = text(&case["template"]);
        let lang = str_of(&case["lang"]);
        let mut tr = translator();
        tr.register_locale(lang, json!({ "m": template }));
        tr.set_lang(lang);
        // Without arguments the text comes back as it is.
        assert_eq!(tr.t("m", None).expect("no strict mode"), template);
        let params = params_of(&case["params"]);
        let got = tr.t("m", params.as_ref()).expect("no strict mode");
        replay.check(
            "t with a template",
            case,
            &canon(&string_json(&got)),
            &canon(&case["out"]),
        );
    }
    replay.finish("ui_i18n messages");
}

// --- the locale files

#[test]
fn every_key_of_the_locale_files_reads_as_the_page_reads_it() {
    let real = &data()["real"];
    let std_params = params_of(&real["std"]).expect("the standard arguments");
    let keys: Vec<String> = cases(real, "keys").iter().map(text).collect();
    let mut all = translator();
    for lang in LANGS {
        all.register_locale(lang, real["locales"][lang].clone());
    }
    let mut alone: Option<Translator<TableIntl>> = None;
    let mut replay = Replay::new();
    for case in cases(real, "cases") {
        let lang = str_of(&case["lang"]);
        let variant = str_of(&case["variant"]);
        let tr = if variant == "alone" {
            let mut only = translator();
            only.register_locale(lang, real["locales"][lang].clone());
            alone.insert(only)
        } else {
            &mut all
        };
        tr.set_lang(lang);
        let outs = cases(case, "outs");
        assert_eq!(outs.len(), keys.len());
        for (key, want) in keys.iter().zip(outs) {
            let params = (variant == "std").then_some(&std_params);
            let got = tr.t(key, params).expect("no strict mode");
            replay.check(
                &format!("t {lang} {variant}"),
                &json!(key),
                &canon(&string_json(&got)),
                &canon(want),
            );
        }
    }
    replay.finish("ui_i18n real keys");
}

#[test]
fn every_plural_text_of_the_locale_files_takes_every_kind_of_count() {
    let real = &data()["real"];
    let counts = &real["counts"];
    let keys: Vec<String> = cases(counts, "keys").iter().map(text).collect();
    let values: Vec<JsValue> = cases(counts, "values").iter().map(js_value).collect();
    let mut tr = translator();
    for lang in LANGS {
        tr.register_locale(lang, real["locales"][lang].clone());
    }
    let recorded = cases(counts, "cases");
    let mut at = 0;
    let mut replay = Replay::new();
    for lang in LANGS {
        tr.set_lang(lang);
        for value in &values {
            let params: Params = ["count", "seconds", "number"]
                .into_iter()
                .map(|name| (name.to_owned(), value.clone()))
                .collect();
            let case = &recorded[at];
            at += 1;
            assert_eq!(str_of(&case["lang"]), lang);
            for (key, want) in keys.iter().zip(cases(case, "outs")) {
                let got = tr.t(key, Some(&params)).expect("no strict mode");
                replay.check(
                    &format!("t {lang} {value:?}"),
                    &json!(key),
                    &canon(&string_json(&got)),
                    &canon(want),
                );
            }
        }
    }
    assert_eq!(at, recorded.len());
    replay.finish("ui_i18n counts");
}

// --- translateDOM

fn target_name(target: Target) -> String {
    match target {
        Target::TextContent => "prop:textContent".to_owned(),
        Target::InnerHtml => "prop:innerHTML".to_owned(),
        Target::Property(name) => format!("prop:{name}"),
        Target::Attribute(name) => format!("attr:{name}"),
    }
}

/// What `translateDOM` does over a fake page. `spec` maps a selector to the attributes of its
/// elements. The walk asks the selectors in the order of `DOM_BINDINGS` and stops at the first
/// failure of `translate`, as the old code does in strict mode.
fn walk_dom(
    spec: &Value,
    translate: &mut dyn FnMut(&str) -> Result<Option<String>, I18nError>,
    queries: &mut Vec<String>,
    ops: &mut Vec<Value>,
) -> Result<(), I18nError> {
    for binding in DOM_BINDINGS {
        queries.push(binding.selector.to_owned());
        let Some(elements) = spec[binding.selector].as_array() else {
            continue;
        };
        for (index, attrs) in elements.iter().enumerate() {
            let Some(key) = attrs[binding.attribute].as_str() else {
                continue;
            };
            if let Some(translated) = translate(key)? {
                ops.push(json!([
                    binding.selector,
                    index,
                    target_name(binding.target),
                    translated
                ]));
            }
        }
    }
    Ok(())
}

fn stats_json(tr: &Translator<TableIntl>) -> Vec<Value> {
    tr.missing_key_stats()
        .iter()
        .map(|(key, count)| json!([key, count]))
        .collect()
}

#[test]
fn translate_dom_reads_the_attributes_of_the_page() {
    let data = data();
    let mut replay = Replay::new();
    for case in cases(data, "dom") {
        let mut tr = translator();
        for (name, locale) in data["dom_catalog"].as_object().expect("the catalog") {
            tr.register_locale(name, locale.clone());
        }
        tr.set_lang(str_of(&case["lang"]));
        let (mut queries, mut ops) = (Vec::new(), Vec::new());
        walk_dom(
            &case["dom"],
            &mut |key| tr.translate_key(key),
            &mut queries,
            &mut ops,
        )
        .expect("no strict mode");
        let got = json!({ "queries": queries, "ops": ops, "stats": stats_json(&tr) });
        let want =
            json!({ "queries": case["queries"], "ops": case["ops"], "stats": case["stats"] });
        replay.check("translate_dom", case, &canon(&got), &canon(&want));
    }
    replay.finish("ui_i18n dom");
}

#[test]
fn the_rows_of_translate_dom_are_the_ones_of_the_file() {
    let selectors: Vec<&str> = DOM_BINDINGS.iter().map(|b| b.selector).collect();
    assert_eq!(
        selectors,
        [
            "[data-i18n]",
            "[data-i18n-html]",
            "[data-i18n-title]",
            "[data-i18n-placeholder]",
            "[data-i18n-alt]",
            "[data-i18n-aria-label]",
            "[data-i18n-value]",
        ]
    );
    for binding in DOM_BINDINGS {
        assert_eq!(binding.selector, format!("[{}]", binding.attribute));
    }
}

// --- the formats that need no Intl

#[test]
fn a_distance_in_time_becomes_a_number_and_a_unit() {
    let mut replay = Replay::new();
    for case in cases(data(), "relative") {
        let (value, unit) = i18n::relative_from_now(num(&case["diff"]));
        let got = i18n::relative_time_text(value, unit);
        replay.check(
            "relative_from_now",
            case,
            &canon(&string_json(&got)),
            &canon(&case["out"]),
        );
    }
    for case in cases(data(), "relative_time") {
        let value = js_value(&case["value"]).to_number();
        let got = i18n::relative_time_text(value, str_of(&case["unit"]));
        replay.check(
            "relative_time_text",
            case,
            &canon(&string_json(&got)),
            &canon(&case["out"]),
        );
    }
    replay.finish("ui_i18n relative");
}

#[test]
fn the_number_handed_to_the_browser_keeps_the_sign_of_zero() {
    let mut replay = Replay::new();
    for case in cases(data(), "relative_rtf") {
        let (value, unit) = i18n::relative_from_now(num(&case["diff"]));
        let n = i18n::relative_time_number(value);
        replay.check(
            "relative_from_now",
            case,
            &json!([[canon_f64(n), unit]]),
            &canon(&case["calls"]),
        );
    }
    for case in cases(data(), "relative_time_rtf") {
        let n = i18n::relative_time_number(js_value(&case["value"]).to_number());
        replay.check(
            "relative_time_number",
            case,
            &json!([[canon_f64(n), str_of(&case["unit"])]]),
            &canon(&case["calls"]),
        );
    }
    replay.finish("ui_i18n relative values");
}

#[test]
fn a_list_is_joined_by_language() {
    let mut replay = Replay::new();
    for case in cases(data(), "list") {
        let values: Vec<JsValue> = cases(case, "values").iter().map(js_value).collect();
        let got = i18n::list_text(&values, str_of(&case["lang"]));
        replay.check(
            "list_text",
            case,
            &canon(&string_json(&got)),
            &canon(&case["out"]),
        );
    }
    replay.finish("ui_i18n list");
}

#[test]
fn bidi_isolates_wrap_a_text_once() {
    let mut replay = Replay::new();
    for case in cases(data(), "bidi") {
        let got = i18n::wrap_bidi(&js_value(&case["value"]));
        replay.check(
            "wrap_bidi",
            case,
            &canon(&string_json(&got)),
            &canon(&case["out"]),
        );
    }
    replay.finish("ui_i18n bidi");
}

#[test]
fn an_address_part_is_escaped_as_encode_uri_component_does() {
    let mut replay = Replay::new();
    for case in cases(data(), "uri") {
        let got = jscompat::encode_uri_component(&text(&case["in"]));
        replay.check(
            "encode_uri_component",
            &case["in"],
            &canon(&string_json(&got)),
            &canon(&case["out"]),
        );
    }
    replay.finish("ui_i18n uri");
}

// --- scripts

/// What the page of a script holds: the sources of the language, and the elements.
struct Config {
    search: String,
    saved: Option<String>,
    page_default: Option<String>,
    navigator: Option<String>,
    get_throws: bool,
    set_throws: bool,
    dom: Value,
}

fn config_of(value: &Value) -> Config {
    let string = |name: &str| value[name].as_str().map(str::to_owned);
    Config {
        search: string("search").unwrap_or_default(),
        saved: value["stored"]["aiia_i18n_lang"]
            .as_str()
            .map(str::to_owned),
        page_default: string("page_lang"),
        navigator: string("navigator"),
        get_throws: value["get_throws"].as_bool().unwrap_or(false),
        set_throws: value["set_throws"].as_bool().unwrap_or(false),
        dom: value["dom"].clone(),
    }
}

/// `new URLSearchParams(search).get("lang")` for the plain searches of the scripts.
fn query_lang(search: &str) -> Option<String> {
    search
        .strip_prefix('?')
        .unwrap_or(search)
        .split('&')
        .find_map(|pair| {
            let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
            (name == "lang").then(|| value.to_owned())
        })
}

/// `window.AIIA_LOCALE_VERSIONS`: a version of any falsy kind but the empty text (zero, null,
/// false) is none, and the others are text. The empty text goes through, because the translator
/// reads it as none itself.
fn versions_of(value: &Value) -> BTreeMap<String, String> {
    match value {
        Value::Object(map) if !is_tag(map) => map
            .iter()
            .filter_map(|(lang, item)| {
                let version = js_value(item);
                let empty_text = matches!(&version, JsValue::String(text) if text.is_empty());
                (version.is_truthy() || empty_text).then(|| (lang.clone(), version.to_js_string()))
            })
            .collect(),
        _ => BTreeMap::new(),
    }
}

/// Somebody who waits for a locale file.
enum Wait {
    /// A call of `loadLocale`.
    Load(u64),
    /// An `init` that waits for the file of its language.
    Init(u64, InitPlan),
    /// The step that translates the page when the default locale arrives.
    Hook,
    /// A call of `ensureDefaultLocale` that waits for the same file.
    Ensure(u64),
}

struct Waiter {
    /// The language of the file, normalized.
    lang: String,
    kind: Wait,
}

struct World {
    tr: Translator<TableIntl>,
    config: Config,
    handler_calls: Rc<RefCell<Vec<(String, String)>>>,
    warns: Vec<String>,
    fetches: Vec<String>,
    /// The language of each request that has no answer yet, oldest first.
    waiting: VecDeque<String>,
    waiters: Vec<Waiter>,
    settled: Vec<(u64, Value)>,
    dom_queries: usize,
    dom_ops: Vec<Value>,
    doc: (String, String),
    saved: Option<String>,
    next_id: u64,
    /// How the load of the default locale ended, once it did.
    default_result: Option<bool>,
}

impl World {
    fn new(config: &Value) -> Self {
        let mut tr = translator();
        tr.set_locale_versions(versions_of(&config["versions"]));
        World {
            tr,
            config: config_of(config),
            handler_calls: Rc::new(RefCell::new(Vec::new())),
            warns: Vec::new(),
            fetches: Vec::new(),
            waiting: VecDeque::new(),
            waiters: Vec::new(),
            settled: Vec::new(),
            dom_queries: 0,
            dom_ops: Vec::new(),
            doc: (String::new(), String::new()),
            saved: None,
            next_id: 1,
            default_result: None,
        }
    }

    fn new_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    /// A call of the translator, and what the page does about its side effects: the console
    /// lines, the requests, and the step that waits for the default locale.
    fn with_effects<R>(&mut self, call: impl FnOnce(&mut Translator<TableIntl>) -> R) -> R {
        let hook_before = self.tr.default_hook_pending();
        let out = call(&mut self.tr);
        for line in self.tr.take_diagnostics() {
            self.warns.push(line.console_text());
        }
        for request in self.tr.take_requests() {
            self.fetches.push(request.url);
            self.waiting.push_back(request.lang);
        }
        if !hook_before && self.tr.default_hook_pending() {
            self.waiters.push(Waiter {
                lang: "en".to_owned(),
                kind: Wait::Hook,
            });
        }
        out
    }

    fn apply(&mut self, applied: LangApplied) {
        self.doc = (applied.lang.to_owned(), applied.dir.to_owned());
        if !self.config.set_throws {
            self.saved = Some(applied.lang.to_owned());
        }
    }

    fn translate_dom(&mut self) -> Result<(), I18nError> {
        let spec = self.config.dom.clone();
        let (mut queries, mut ops) = (Vec::new(), Vec::new());
        let result = walk_dom(
            &spec,
            &mut |key| self.with_effects(|tr| tr.translate_key(key)),
            &mut queries,
            &mut ops,
        );
        self.dom_queries += queries.len();
        self.dom_ops.extend(ops);
        result
    }

    /// The end of `init`, once the file of its language is there or was not needed.
    fn finish_init(&mut self, id: u64, plan: &InitPlan) {
        let done = self.with_effects(|tr| tr.init_finish(plan));
        self.apply(done.applied);
        let value = if done.translate_dom {
            match self.translate_dom() {
                Ok(()) => Value::Null,
                Err(error) => json!({ "rejected": error.to_string() }),
            }
        } else {
            Value::Null
        };
        self.settled.push((id, value));
    }

    fn settle_next(&mut self, result: &Value) -> Value {
        let Some(lang) = self.waiting.pop_front() else {
            return json!({ "skipped": true });
        };
        let answer = match str_of(&result["kind"]) {
            "ok" => Answer::Json(result["payload"].clone()),
            _ => Answer::Failed,
        };
        let done = self.tr.finish_load(&lang, answer);
        let (mine, others): (Vec<Waiter>, Vec<Waiter>) = std::mem::take(&mut self.waiters)
            .into_iter()
            .partition(|waiter| waiter.lang == lang);
        self.waiters = others;
        // The step that translates the page runs once: when the answer is a locale and the step
        // was waiting for it. A translator that reports it twice makes a page that translates
        // twice, and no waiter would show that, so the report itself is checked.
        let step_waits = mine.iter().any(|waiter| matches!(waiter.kind, Wait::Hook));
        assert_eq!(
            done.translate_dom,
            step_waits && done.ok,
            "translate_dom after the answer for {lang}"
        );
        for waiter in mine {
            match waiter.kind {
                Wait::Load(id) | Wait::Ensure(id) => self.settled.push((id, json!(done.ok))),
                Wait::Init(id, plan) => self.finish_init(id, &plan),
                Wait::Hook => {
                    self.default_result = Some(done.ok);
                    if done.translate_dom {
                        // The old step ignores a failure of its own.
                        let _ = self.translate_dom();
                    }
                }
            }
        }
        json!({})
    }

    fn perform(&mut self, op: &Value) -> Value {
        match str_of(&op["op"]) {
            "register" => {
                let lang = text(&op["lang"]);
                let locale = op["data"].clone();
                self.with_effects(|tr| tr.register_locale(&lang, locale));
                json!({})
            }
            "set_lang" => {
                let lang = text(&op["lang"]);
                let applied = self.with_effects(|tr| tr.set_lang(&lang));
                self.apply(applied);
                json!({})
            }
            "t" => {
                let key = text(&op["key"]);
                let params = params_of(&op["params"]);
                match self.with_effects(|tr| tr.t(&key, params.as_ref())) {
                    Ok(got) => json!({ "ret": got }),
                    Err(error) => json!({ "threw": error.to_string() }),
                }
            }
            "strict" => {
                self.tr.set_strict(op["on"].as_bool().expect("a flag"));
                json!({})
            }
            "handler" => {
                let mode = str_of(&op["mode"]);
                if mode == "none" {
                    self.tr.set_missing_key_handler(None);
                } else {
                    let calls = Rc::clone(&self.handler_calls);
                    let throws = mode == "throw";
                    self.tr
                        .set_missing_key_handler(Some(Box::new(move |key, lang| {
                            calls.borrow_mut().push((key.to_owned(), lang.to_owned()));
                            if throws {
                                Err("boom".to_owned())
                            } else {
                                Ok(())
                            }
                        })));
                }
                json!({})
            }
            "reset_stats" => {
                self.tr.reset_missing_key_stats();
                json!({})
            }
            "reset_hits" => {
                self.tr.reset_non_string_hits();
                json!({})
            }
            "versions" => {
                self.tr.set_locale_versions(versions_of(&op["map"]));
                json!({})
            }
            "init" => {
                let id = self.new_id();
                let opts = &op["opts"];
                let options = InitOptions {
                    locales: opts["locales"]
                        .as_array()
                        .map(|pairs| {
                            pairs
                                .iter()
                                .map(|pair| (str_of(&pair[0]).to_owned(), pair[1].clone()))
                                .collect()
                        })
                        .unwrap_or_default(),
                    lang: opts["lang"].as_str().map(str::to_owned),
                    locale_base_url: opts["localeBaseUrl"].as_str().map(str::to_owned),
                    translate_dom: opts["translateDOM"].as_bool() != Some(false),
                };
                let query = query_lang(&self.config.search);
                let (saved, page_default, navigator) = (
                    (!self.config.get_throws)
                        .then(|| self.config.saved.clone())
                        .flatten(),
                    self.config.page_default.clone(),
                    self.config.navigator.clone(),
                );
                let sources = LangSources {
                    query: query.as_deref(),
                    saved: saved.as_deref(),
                    page_default: page_default.as_deref(),
                    navigator: navigator.as_deref(),
                };
                let plan = self.with_effects(|tr| tr.init_start(&options, &sources));
                if plan.waits_for_load {
                    self.waiters.push(Waiter {
                        lang: plan.lang.to_owned(),
                        kind: Wait::Init(id, plan),
                    });
                } else {
                    self.finish_init(id, &plan);
                }
                json!({ "id": id })
            }
            "load" => {
                let id = self.new_id();
                let lang = text(&op["lang"]);
                let url = op["url"].as_str().map(str::to_owned);
                match self.with_effects(|tr| tr.begin_load(&lang, url.as_deref())) {
                    Load::Skipped => self.settled.push((id, json!(false))),
                    Load::Joined | Load::Started => self.waiters.push(Waiter {
                        lang: i18n::normalize_lang(&lang).to_owned(),
                        kind: Wait::Load(id),
                    }),
                }
                json!({ "id": id })
            }
            "ensure_default" => {
                let id = self.new_id();
                match self.with_effects(|tr| tr.ensure_default_locale()) {
                    EnsureDefault::Ready => self.settled.push((id, json!(true))),
                    EnsureDefault::NoBase => self.settled.push((id, json!(false))),
                    EnsureDefault::Asked => match self.default_result {
                        Some(ok) => self.settled.push((id, json!(ok))),
                        None => self.waiters.push(Waiter {
                            lang: "en".to_owned(),
                            kind: Wait::Ensure(id),
                        }),
                    },
                    EnsureDefault::Started => self.waiters.push(Waiter {
                        lang: "en".to_owned(),
                        kind: Wait::Ensure(id),
                    }),
                }
                json!({ "id": id })
            }
            "settle" => self.settle_next(&op["result"]),
            "translate_dom" => match self.translate_dom() {
                Ok(()) => json!({}),
                Err(error) => json!({ "threw": error.to_string() }),
            },
            other => panic!("unknown op {other}"),
        }
    }

    fn snapshot(&self) -> Value {
        let mut settled = self.settled.clone();
        settled.sort_by_key(|(id, _)| *id);
        json!({
            "lang": self.tr.lang(),
            "langs": self.tr.available_langs(),
            "stats": stats_json(&self.tr),
            "hits": self.tr.non_string_hits().iter()
                .map(|hit| json!([hit.lang, hit.key, hit.node_type]))
                .collect::<Vec<_>>(),
            "warns": self.warns,
            "handler_calls": self.handler_calls.borrow().iter()
                .map(|(key, lang)| json!([key, lang]))
                .collect::<Vec<_>>(),
            "fetches": self.fetches,
            "waiting": self.waiting.len(),
            "doc": [self.doc.0, self.doc.1],
            "saved": self.saved,
            "dom": self.dom_ops,
            "dom_queries": self.dom_queries,
            "settled": settled.iter()
                .map(|(id, value)| json!({ "id": id, "value": value }))
                .collect::<Vec<_>>(),
        })
    }
}

#[test]
fn scripts_leave_the_page_in_the_recorded_state() {
    let mut replay = Replay::new();
    let scripts = cases(data(), "scripts");
    assert!(scripts.len() > 60, "too few scripts");
    for script in scripts {
        let name = str_of(&script["name"]);
        let mut world = World::new(&script["config"]);
        for (index, step) in cases(script, "steps").iter().enumerate() {
            let result = world.perform(&step["op"]);
            let mut got = result.as_object().cloned().expect("an object");
            got.insert("after".to_owned(), world.snapshot());
            let mut want = Map::new();
            for field in ["ret", "threw", "id", "skipped"] {
                if let Some(value) = step.get(field) {
                    want.insert(field.to_owned(), value.clone());
                }
            }
            want.insert("after".to_owned(), step["after"].clone());
            let (got, want) = (canon(&Value::Object(got)), canon(&Value::Object(want)));
            // One check for each part, so that a failure names the part that differs.
            let (got_parts, want_parts) = (
                got.as_object().expect("an object"),
                want.as_object().expect("an object"),
            );
            for (part, want_part) in want_parts {
                if part == "after" {
                    for (field, want_field) in want_part.as_object().expect("an object") {
                        replay.check(
                            &format!("{name} step {index}: {field}"),
                            &step["op"],
                            &got["after"][field.as_str()],
                            want_field,
                        );
                    }
                } else {
                    replay.check(
                        &format!("{name} step {index}: {part}"),
                        &step["op"],
                        &got[part.as_str()],
                        want_part,
                    );
                }
            }
            let extra: Vec<&String> = got_parts
                .keys()
                .filter(|part| !want_parts.contains_key(*part))
                .collect();
            replay.check(
                &format!("{name} step {index}: extra fields"),
                &step["op"],
                &json!(extra),
                &json!([]),
            );
        }
    }
    replay.finish("ui_i18n scripts");
}
