//! Normalize a transcript, then list every difference between two of them.
//!
//! What may differ between two honest runs of the same program: ports, state paths, timestamps,
//! nonces, captured ids, and the numbers a scenario marks as fuzzy. Normalizing replaces these by
//! placeholders, so a golden file stores no machine-specific value and a re-recording changes
//! nothing that did not change in the program. Everything else must be equal.
//!
//! A header that this module has never classified counts as exact. A new security header cannot
//! slip by unnoticed.

use std::collections::BTreeMap;
use std::fmt;

use regex::Regex;
use serde_json::Value;
use similar::{ChangeTag, TextDiff};

use crate::scenario::{Fuzzy, Scenario};
use crate::transcript::{Body, Context, Exchange, Response, SseEvent, Transcript};

/// Headers whose value changes on every run or with the file system. Only their presence counts.
const PRESENCE_ONLY: &[&str] = &[
    "etag",
    "last-modified",
    "set-cookie",
    "expires",
    "x-ratelimit-remaining",
    "x-ratelimit-reset",
];

/// Headers that say nothing about behavior.
const IGNORED: &[&str] = &[
    "date",
    "server",
    "content-length",
    "connection",
    "keep-alive",
    "transfer-encoding",
];

/// Headers that hold a comma-separated set. Order and case do not matter.
const SET_HEADERS: &[&str] = &[
    "vary",
    "cache-control",
    "allow",
    "access-control-allow-methods",
    "access-control-allow-headers",
    "access-control-expose-headers",
    "permissions-policy",
];

/// JSON keys that hold the server's clock, at any depth.
const CLOCK_KEYS: &[&str] = &["server_time", "time_ms", "monotonic_ms"];

#[derive(Debug, Clone)]
pub struct Mismatch {
    pub step: String,
    pub what: String,
    pub detail: String,
}

impl fmt::Display for Mismatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{}] {}", self.step, self.what)?;
        for line in self.detail.lines() {
            write!(f, "\n    {line}")?;
        }
        Ok(())
    }
}

// -------------------------------------------------------------- normalize

/// A copy of `raw` with every run-specific value replaced by a placeholder.
pub fn normalize(raw: &Transcript, scenario: &Scenario) -> Transcript {
    let fuzzies = Fuzzies::new(&scenario.fuzzy);
    let norm = Normalizer::new(&raw.context);
    let rewrites = scenario.text_rewrites();
    Transcript {
        scenario: raw.scenario.clone(),
        recorded_with: raw.recorded_with.clone(),
        context: Context::default(),
        exchanges: raw
            .exchanges
            .iter()
            .map(|e| Exchange {
                step: e.step.clone(),
                request: crate::transcript::SentRequest {
                    method: e.request.method.clone(),
                    path: norm.string(&e.request.path),
                    headers: e
                        .request
                        .headers
                        .iter()
                        .map(|(k, v)| (k.clone(), norm.string(v)))
                        .collect(),
                    body: e.request.body.as_ref().map(|b| norm.json(b)),
                },
                response: normalize_response(&e.response, &norm, &fuzzies, &rewrites),
            })
            .collect(),
        aborted: raw.aborted.clone(),
    }
}

fn normalize_response(
    resp: &Response,
    norm: &Normalizer,
    fuzzies: &Fuzzies,
    rewrites: &[(Regex, &str)],
) -> Response {
    Response {
        status: resp.status,
        headers: normalize_headers(&resp.headers, norm, fuzzies),
        body: match &resp.body {
            Body::Json { value } => Body::Json {
                value: norm.json_fuzzy("$", value, fuzzies),
            },
            Body::Text { text } => Body::Text {
                text: rewrite_text(norm.string(text), rewrites),
            },
            Body::Sse { events, timed_out } => Body::Sse {
                events: events
                    .iter()
                    .map(|e| SseEvent {
                        event: e.event.clone(),
                        id: e.id.as_ref().map(|_| "<id>".to_owned()),
                        data: norm.json_fuzzy("$", &e.data, fuzzies),
                    })
                    .collect(),
                timed_out: *timed_out,
            },
            other => other.clone(),
        },
    }
}

/// Apply the scenario's `normalize_text` rewrites, in order.
fn rewrite_text(text: String, rewrites: &[(Regex, &str)]) -> String {
    rewrites.iter().fold(text, |text, (pattern, replace)| {
        pattern.replace_all(&text, *replace).into_owned()
    })
}

fn normalize_headers(
    headers: &[(String, String)],
    norm: &Normalizer,
    fuzzies: &Fuzzies,
) -> Vec<(String, String)> {
    let mut grouped: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (k, v) in headers {
        grouped
            .entry(k.to_ascii_lowercase())
            .or_default()
            .push(v.clone());
    }
    let mut out = Vec::new();
    for (name, values) in grouped {
        if IGNORED.contains(&name.as_str()) {
            continue;
        }
        if PRESENCE_ONLY.contains(&name.as_str())
            || matches!(fuzzies.lookup(&format!("header:{name}")), Some(Fuzzy::Any))
        {
            out.push((name, String::new()));
        } else if SET_HEADERS.contains(&name.as_str()) {
            let mut items: Vec<String> = values
                .iter()
                .flat_map(|v| v.split(','))
                .map(|s| s.trim().to_ascii_lowercase())
                .filter(|s| !s.is_empty())
                .collect();
            items.sort();
            items.dedup();
            out.push((name, items.join(", ")));
        } else if name == "content-security-policy" {
            let mut parts: Vec<String> = norm
                .string(&values.join("; "))
                .split(';')
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .collect();
            parts.sort();
            out.push((name, parts.join("; ")));
        } else {
            let mut values: Vec<String> = values.iter().map(|v| norm.string(v)).collect();
            values.sort();
            for v in values {
                out.push((name.clone(), v));
            }
        }
    }
    out
}

/// Replace a port or a pid only when the match is a whole token.
///
/// `\b` treats the dot in `3.59554` as a boundary, so a server port that equals those digits
/// would rewrite the page. A dot belongs to a decimal only when a digit sits on its other side.
/// A sentence period after the port is not a decimal.
pub(crate) fn replace_whole_number(text: &str, pattern: &Regex, placeholder: &str) -> String {
    pattern
        .replace_all(text, |caps: &regex::Captures| {
            let found = caps.get(0).expect("the pattern matches the whole number");
            if part_of_decimal(text, found.start(), found.end()) {
                found.as_str().to_owned()
            } else {
                placeholder.to_owned()
            }
        })
        .into_owned()
}

fn part_of_decimal(text: &str, start: usize, end: usize) -> bool {
    let before = &text[..start];
    let after = &text[end..];
    let before_decimal = before.ends_with('.')
        && before[..before.len() - 1]
            .chars()
            .next_back()
            .is_some_and(|c| c.is_ascii_digit());
    let after_decimal = after.starts_with('.')
        && after[1..]
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_digit());
    before_decimal || after_decimal
}

struct Normalizer {
    replacements: Vec<(String, String)>,
    port: u64,
    port_re: Regex,
    timestamp: Regex,
    nonce_token: Regex,
    nonce_attr: Regex,
}

impl Normalizer {
    fn new(ctx: &Context) -> Self {
        let mut replacements: Vec<(String, String)> = Vec::new();
        if !ctx.state_dir.is_empty() {
            replacements.push((ctx.state_dir.clone(), "<state>".into()));
            if let Some(stripped) = ctx.state_dir.strip_prefix("/private") {
                replacements.push((stripped.to_owned(), "<state>".into()));
            }
        }
        let mut vars: Vec<(&String, &String)> = ctx.vars.iter().collect();
        vars.sort_by_key(|(_, v)| std::cmp::Reverse(v.len()));
        for (name, value) in vars {
            if value.len() >= 3 {
                replacements.push((value.clone(), format!("<var:{name}>")));
            }
        }
        // `port 0` stands for "no context": nothing matches, nothing is replaced.
        let port = if ctx.port == 0 {
            "NO-PORT".to_owned()
        } else {
            ctx.port.to_string()
        };
        Self {
            replacements,
            port: u64::from(ctx.port),
            port_re: Regex::new(&format!(r"\b{port}\b")).expect("port regex"),
            timestamp: Regex::new(
                r"\d{4}-\d{2}-\d{2}[T ]\d{2}:\d{2}:\d{2}(?:\.\d+)?(?:Z|[+-]\d{2}:?\d{2})?",
            )
            .expect("timestamp regex"),
            nonce_token: Regex::new(r"nonce-[A-Za-z0-9_\-+/=]+").expect("nonce regex"),
            nonce_attr: Regex::new(r#"nonce="[^"]*""#).expect("nonce attr regex"),
        }
    }

    fn string(&self, text: &str) -> String {
        let mut s = text.to_owned();
        for (from, to) in &self.replacements {
            if s.contains(from.as_str()) {
                s = s.replace(from.as_str(), to);
            }
        }
        let s = replace_whole_number(&s, &self.port_re, "<port>");
        let s = self.timestamp.replace_all(&s, "<timestamp>");
        let s = self.nonce_token.replace_all(&s, "nonce-<nonce>");
        let s = self.nonce_attr.replace_all(&s, r#"nonce="<nonce>""#);
        s.into_owned()
    }

    fn json(&self, value: &Value) -> Value {
        self.json_fuzzy("", value, &Fuzzies::default())
    }

    /// Normalize strings and ports. A number that a fuzzy rule calls `any` becomes 0.
    fn json_fuzzy(&self, path: &str, value: &Value, fuzzies: &Fuzzies) -> Value {
        match value {
            Value::String(s) => Value::String(self.string(s)),
            Value::Number(n) if n.as_u64() == Some(self.port) => Value::String("<port>".into()),
            Value::Number(_) if matches!(fuzzies.lookup(path), Some(Fuzzy::Any)) => Value::from(0),
            Value::Array(items) => Value::Array(
                items
                    .iter()
                    .enumerate()
                    .map(|(i, v)| self.json_fuzzy(&format!("{path}[{i}]"), v, fuzzies))
                    .collect(),
            ),
            Value::Object(map) => Value::Object(
                map.iter()
                    .map(|(k, v)| {
                        (
                            k.clone(),
                            self.json_fuzzy(&format!("{path}.{k}"), v, fuzzies),
                        )
                    })
                    .collect(),
            ),
            other => other.clone(),
        }
    }
}

// ---------------------------------------------------------------- compare

/// Compare a normalized golden with a raw run: normalize the run, then diff.
pub fn compare(golden: &Transcript, run: &Transcript, scenario: &Scenario) -> Vec<Mismatch> {
    compare_normalized(golden, &normalize(run, scenario), scenario)
}

/// Diff two transcripts that are both normalized already.
pub fn compare_normalized(
    expected: &Transcript,
    actual: &Transcript,
    scenario: &Scenario,
) -> Vec<Mismatch> {
    let fuzzies = Fuzzies::new(&scenario.fuzzy);
    let mut out = Vec::new();

    for (i, exp) in expected.exchanges.iter().enumerate() {
        let Some(act) = actual.exchanges.get(i) else {
            out.push(Mismatch {
                step: exp.step.clone(),
                what: "step never ran".into(),
                detail: actual
                    .aborted
                    .as_ref()
                    .map(|why| format!("the run stopped: {why}"))
                    .unwrap_or_default(),
            });
            break;
        };
        compare_exchange(exp, act, &fuzzies, &mut out);
        if act.step != exp.step {
            break;
        }
    }
    if actual.exchanges.len() > expected.exchanges.len() {
        out.push(Mismatch {
            step: "-".into(),
            what: format!(
                "the run has {} exchanges, the golden has {}",
                actual.exchanges.len(),
                expected.exchanges.len()
            ),
            detail: String::new(),
        });
    }
    if let Some(why) = &actual.aborted
        && out.is_empty()
    {
        out.push(Mismatch {
            step: "-".into(),
            what: "the run stopped early".into(),
            detail: why.clone(),
        });
    }
    out
}

fn compare_exchange(exp: &Exchange, act: &Exchange, fuzzies: &Fuzzies, out: &mut Vec<Mismatch>) {
    let step = exp.step.clone();
    if exp.step != act.step {
        out.push(Mismatch {
            step,
            what: format!("steps out of order: the run is at {:?}", act.step),
            detail: String::new(),
        });
        return;
    }
    if exp.response.status != act.response.status {
        out.push(Mismatch {
            step: step.clone(),
            what: "status".into(),
            detail: format!(
                "expected {}, actual {}",
                exp.response.status, act.response.status
            ),
        });
    }
    compare_headers(&step, &exp.response.headers, &act.response.headers, out);
    compare_body(&step, &exp.response.body, &act.response.body, fuzzies, out);
}

fn compare_headers(
    step: &str,
    exp: &[(String, String)],
    act: &[(String, String)],
    out: &mut Vec<Mismatch>,
) {
    fn group(list: &[(String, String)]) -> BTreeMap<&str, Vec<&str>> {
        let mut map: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for (k, v) in list {
            map.entry(k.as_str()).or_default().push(v.as_str());
        }
        map
    }
    let e = group(exp);
    let a = group(act);
    for (name, ev) in &e {
        match a.get(name) {
            None => out.push(Mismatch {
                step: step.to_owned(),
                what: format!("header {name} is missing"),
                detail: format!("expected {}", show_values(ev)),
            }),
            Some(av) if av != ev => out.push(Mismatch {
                step: step.to_owned(),
                what: format!("header {name}"),
                detail: format!("expected {}\nactual   {}", show_values(ev), show_values(av)),
            }),
            Some(_) => {}
        }
    }
    for (name, av) in &a {
        if !e.contains_key(name) {
            out.push(Mismatch {
                step: step.to_owned(),
                what: format!("header {name} is extra"),
                detail: format!("actual {}", show_values(av)),
            });
        }
    }
}

fn show_values(values: &[&str]) -> String {
    if values.iter().all(|v| v.is_empty()) {
        return "(present)".to_owned();
    }
    values
        .iter()
        .map(|v| format!("{v:?}"))
        .collect::<Vec<_>>()
        .join(" | ")
}

fn compare_body(step: &str, exp: &Body, act: &Body, fuzzies: &Fuzzies, out: &mut Vec<Mismatch>) {
    match (exp, act) {
        (Body::Empty, Body::Empty) => {}
        (Body::Json { value: e }, Body::Json { value: a }) => {
            let mut lines = Vec::new();
            diff_json("$", e, a, fuzzies, &mut lines);
            if !lines.is_empty() {
                out.push(Mismatch {
                    step: step.to_owned(),
                    what: "json body".into(),
                    detail: cap_lines(lines, 40),
                });
            }
        }
        (Body::Text { text: e }, Body::Text { text: a }) => {
            if e != a {
                out.push(Mismatch {
                    step: step.to_owned(),
                    what: "text body".into(),
                    detail: unified(e, a),
                });
            }
        }
        (
            Body::Digest {
                len: el,
                sha256: es,
            },
            Body::Digest {
                len: al,
                sha256: as_,
            },
        ) => {
            if el != al || es != as_ {
                out.push(Mismatch {
                    step: step.to_owned(),
                    what: "binary body".into(),
                    detail: format!(
                        "expected {el} bytes sha256 {es}\nactual   {al} bytes sha256 {as_}"
                    ),
                });
            }
        }
        (
            Body::Sse {
                events: ee,
                timed_out: et,
            },
            Body::Sse {
                events: ae,
                timed_out: at,
            },
        ) => {
            compare_sse(step, ee, *et, ae, *at, fuzzies, out);
        }
        (e, a) => out.push(Mismatch {
            step: step.to_owned(),
            what: "body kind".into(),
            detail: format!("expected {}, actual {}", kind(e), kind(a)),
        }),
    }
}

fn kind(body: &Body) -> &'static str {
    match body {
        Body::Empty => "empty",
        Body::Json { .. } => "json",
        Body::Text { .. } => "text",
        Body::Digest { .. } => "binary",
        Body::Sse { .. } => "sse",
    }
}

fn compare_sse(
    step: &str,
    exp: &[SseEvent],
    exp_timed_out: bool,
    act: &[SseEvent],
    act_timed_out: bool,
    fuzzies: &Fuzzies,
    out: &mut Vec<Mismatch>,
) {
    if exp_timed_out != act_timed_out || exp.len() != act.len() {
        out.push(Mismatch {
            step: step.to_owned(),
            what: "sse event count".into(),
            detail: format!(
                "expected {} events (timed out: {exp_timed_out}), actual {} (timed out: {act_timed_out})",
                exp.len(),
                act.len()
            ),
        });
    }
    for (i, (e, a)) in exp.iter().zip(act).enumerate() {
        if e.event != a.event || e.id != a.id {
            out.push(Mismatch {
                step: step.to_owned(),
                what: format!("sse event {i} name or id"),
                detail: format!(
                    "expected {:?} id {:?}, actual {:?} id {:?}",
                    e.event, e.id, a.event, a.id
                ),
            });
        }
        let mut lines = Vec::new();
        diff_json("$", &e.data, &a.data, fuzzies, &mut lines);
        if !lines.is_empty() {
            out.push(Mismatch {
                step: step.to_owned(),
                what: format!("sse event {i} data"),
                detail: cap_lines(lines, 20),
            });
        }
    }
}

fn unified(expected: &str, actual: &str) -> String {
    let diff = TextDiff::from_lines(expected, actual);
    let mut lines = Vec::new();
    for change in diff.iter_all_changes() {
        let sign = match change.tag() {
            ChangeTag::Delete => "-",
            ChangeTag::Insert => "+",
            ChangeTag::Equal => continue,
        };
        lines.push(format!("{sign} {}", change.value().trim_end_matches('\n')));
    }
    cap_lines(lines, 40)
}

fn cap_lines(mut lines: Vec<String>, max: usize) -> String {
    if lines.len() > max {
        let more = lines.len() - max;
        lines.truncate(max);
        lines.push(format!("... and {more} more"));
    }
    lines.join("\n")
}

// ------------------------------------------------------------------- json

#[derive(Default)]
struct Fuzzies {
    patterns: Vec<(Regex, Fuzzy)>,
}

impl Fuzzies {
    fn new(scenario: &BTreeMap<String, Fuzzy>) -> Self {
        let patterns = scenario
            .iter()
            .filter_map(|(path, fuzzy)| {
                let escaped = regex::escape(path).replace(r"\[\*\]", r"\[\d+\]");
                Regex::new(&format!("^{escaped}$"))
                    .ok()
                    .map(|re| (re, fuzzy.clone()))
            })
            .collect();
        Self { patterns }
    }

    fn lookup(&self, path: &str) -> Option<Fuzzy> {
        let last = path.rsplit(['.', ']']).next().unwrap_or_default();
        if CLOCK_KEYS.contains(&last) {
            return Some(Fuzzy::Any);
        }
        self.patterns
            .iter()
            .find(|(re, _)| re.is_match(path))
            .map(|(_, f)| f.clone())
    }
}

fn diff_json(path: &str, exp: &Value, act: &Value, fuzzies: &Fuzzies, out: &mut Vec<String>) {
    match (exp, act) {
        (Value::Object(e), Value::Object(a)) => {
            for (k, ev) in e {
                let child = format!("{path}.{k}");
                match a.get(k) {
                    Some(av) => diff_json(&child, ev, av, fuzzies, out),
                    None => out.push(format!("{child}: missing, expected {}", short(ev))),
                }
            }
            for (k, av) in a {
                if !e.contains_key(k) {
                    out.push(format!("{path}.{k}: unexpected, actual {}", short(av)));
                }
            }
        }
        (Value::Array(e), Value::Array(a)) => {
            if e.len() != a.len() {
                out.push(format!(
                    "{path}: expected {} items, actual {}",
                    e.len(),
                    a.len()
                ));
            }
            for (i, (ev, av)) in e.iter().zip(a).enumerate() {
                diff_json(&format!("{path}[{i}]"), ev, av, fuzzies, out);
            }
        }
        (Value::Number(e), Value::Number(a)) => {
            let equal = match (e.as_f64(), a.as_f64()) {
                (Some(x), Some(y)) => match fuzzies.lookup(path) {
                    Some(Fuzzy::Any) => true,
                    Some(Fuzzy::Abs(d)) => (x - y).abs() <= d,
                    None => x == y,
                },
                _ => e == a,
            };
            if !equal {
                out.push(format!("{path}: expected {e}, actual {a}"));
            }
        }
        _ => {
            if exp != act {
                out.push(format!(
                    "{path}: expected {}, actual {}",
                    short(exp),
                    short(act)
                ));
            }
        }
    }
}

fn short(value: &Value) -> String {
    let text = value.to_string();
    if text.chars().count() > 160 {
        let head: String = text.chars().take(160).collect();
        format!("{head}...")
    } else {
        text
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::transcript::{Body, Response, SentRequest};

    fn rewriting(rewrites: Value) -> Scenario {
        serde_json::from_value(json!({
            "name": "t",
            "normalize_text": rewrites,
            "steps": [],
        }))
        .expect("scenario")
    }

    fn transcript(bodies: &[Body]) -> Transcript {
        Transcript {
            scenario: "t".into(),
            recorded_with: "test".into(),
            context: Context::default(),
            exchanges: bodies
                .iter()
                .enumerate()
                .map(|(i, body)| Exchange {
                    step: format!("s{i}"),
                    request: SentRequest {
                        method: "GET".into(),
                        path: "/".into(),
                        headers: BTreeMap::new(),
                        body: None,
                    },
                    response: Response {
                        status: 200,
                        headers: Vec::new(),
                        body: body.clone(),
                    },
                })
                .collect(),
            aborted: None,
        }
    }

    fn limited(retry_after: &str) -> Transcript {
        Transcript {
            scenario: "t".to_owned(),
            recorded_with: String::new(),
            context: Context::default(),
            exchanges: vec![Exchange {
                step: "limited".to_owned(),
                request: SentRequest {
                    method: "GET".to_owned(),
                    path: "/".to_owned(),
                    headers: BTreeMap::new(),
                    body: None,
                },
                response: Response {
                    status: 429,
                    headers: vec![("Retry-After".to_owned(), retry_after.to_owned())],
                    body: Body::Empty,
                },
            }],
            aborted: None,
        }
    }

    fn text(value: &str) -> Body {
        Body::Text {
            text: value.to_owned(),
        }
    }

    #[test]
    fn rewrites_hide_values_that_follow_the_machine() {
        let scenario = rewriting(json!([{ "pattern": r"\?v=\d{8}\b", "replace": "?v=<mtime>" }]));
        let golden = normalize(
            &transcript(&[text(
                "<a href=\"/x.js?v=12345678\"> <b href=\"/y.js?v=1.9.2\">",
            )]),
            &scenario,
        );
        let run = transcript(&[text(
            "<a href=\"/x.js?v=87654321\"> <b href=\"/y.js?v=1.9.2\">",
        )]);
        assert_eq!(compare(&golden, &run, &scenario).len(), 0);
        let Body::Text { text } = &golden.exchanges[0].response.body else {
            panic!("a text body")
        };
        assert_eq!(
            text,
            "<a href=\"/x.js?v=<mtime>\"> <b href=\"/y.js?v=1.9.2\">"
        );
    }

    #[test]
    fn a_difference_outside_the_pattern_still_fails() {
        let scenario = rewriting(json!([{ "pattern": r"\?v=\d{8}\b", "replace": "?v=<mtime>" }]));
        let golden = normalize(&transcript(&[text("a ?v=12345678 b")]), &scenario);
        let run = transcript(&[text("a ?v=87654321 c")]);
        assert_eq!(compare(&golden, &run, &scenario).len(), 1);
    }

    #[test]
    fn without_rewrites_the_numbers_are_compared() {
        let scenario = rewriting(json!([]));
        let golden = normalize(&transcript(&[text("a ?v=12345678")]), &scenario);
        let run = transcript(&[text("a ?v=87654321")]);
        assert_eq!(compare(&golden, &run, &scenario).len(), 1);
    }

    #[test]
    fn rewrites_run_in_order_and_use_groups() {
        let scenario = rewriting(json!([
            { "pattern": r"(\w+)@(\w+)", "replace": "$2:$1" },
            { "pattern": "host", "replace": "H" },
        ]));
        let out = normalize(&transcript(&[text("user@host")]), &scenario);
        assert_eq!(out.exchanges[0].response.body, text("H:user"));
    }

    #[test]
    fn binary_digests_are_left_alone() {
        let digest = Body::Digest {
            len: 3,
            sha256: "ab".into(),
        };
        let scenario = rewriting(json!([{ "pattern": "ab", "replace": "cd" }]));
        let out = normalize(&transcript(std::slice::from_ref(&digest)), &scenario);
        assert_eq!(out.exchanges[0].response.body, digest);
    }

    #[test]
    fn a_bad_pattern_is_refused_when_the_scenario_loads() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("t.json");
        std::fs::write(
            &path,
            r#"{"name":"t","normalize_text":[{"pattern":"(","replace":""}],"steps":[]}"#,
        )
        .expect("write");
        let err = Scenario::load(&path).expect_err("pattern does not compile");
        assert!(format!("{err:#}").contains("normalize_text"), "{err:#}");
    }

    fn scenario(fuzzy: &str) -> Scenario {
        serde_json::from_str(&format!(
            r#"{{"name": "t", "fuzzy": {fuzzy}, "steps": []}}"#
        ))
        .expect("a scenario with no steps")
    }

    #[test]
    fn a_header_value_must_match_unless_the_scenario_calls_it_fuzzy() {
        let exact = scenario("{}");
        let golden = normalize(&limited("10"), &exact);
        assert!(compare(&golden, &limited("10"), &exact).is_empty());
        assert_eq!(compare(&golden, &limited("11"), &exact).len(), 1);

        let fuzzy = scenario(r#"{"header:retry-after": "any"}"#);
        let golden = normalize(&limited("10"), &fuzzy);
        assert!(compare(&golden, &limited("11"), &fuzzy).is_empty());
    }

    #[test]
    fn a_port_beside_a_colon_becomes_a_placeholder_and_the_same_digits_inside_a_decimal_stay() {
        let scenario = rewriting(json!([]));
        let mut run = transcript(&[text("http://127.0.0.1:59554/ and the coordinate 3.59554")]);
        run.context.port = 59554;
        let out = normalize(&run, &scenario);
        assert_eq!(
            out.exchanges[0].response.body,
            text("http://127.0.0.1:<port>/ and the coordinate 3.59554")
        );
    }

    #[test]
    fn a_port_followed_by_a_sentence_period_still_becomes_a_placeholder() {
        let scenario = rewriting(json!([]));
        let mut run = transcript(&[text("listening on 59554. version 59554.25")]);
        run.context.port = 59554;
        let out = normalize(&run, &scenario);
        assert_eq!(
            out.exchanges[0].response.body,
            text("listening on <port>. version 59554.25")
        );
    }

    #[test]
    fn a_fuzzy_header_must_still_be_there() {
        let fuzzy = scenario(r#"{"header:retry-after": "any"}"#);
        let golden = normalize(&limited("10"), &fuzzy);
        let mut without = limited("10");
        without.exchanges[0].response.headers.clear();
        assert_eq!(compare(&golden, &without, &fuzzy).len(), 1);
    }
}
