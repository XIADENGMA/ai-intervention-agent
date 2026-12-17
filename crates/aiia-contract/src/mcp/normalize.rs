//! Normalize an MCP transcript, then list every difference between two of them.
//!
//! What may differ between two honest runs of the same program: ports, state paths, pids,
//! timestamps, task ids, captured ids, and the numbers a scenario marks as fuzzy. What may differ
//! between the Python server and the Rust one without a client seeing it: the runtime fields of
//! the info resource, such as the interpreter, the process usage and the build revision.
//! Normalizing replaces these by placeholders. Everything else must be equal, key order included.

use regex::Regex;
use serde_json::Value;
use sha2::{Digest, Sha256};
use similar::{ChangeTag, TextDiff};

use super::scenario::McpScenario;
use super::transcript::{FileState, McpContext, McpExchange, McpTranscript};
use crate::compare::{Mismatch, OWN_VERSION, replace_version, replace_whole_number};
use crate::scenario::Fuzzy;
use crate::transcript::Body;

/// A data URI longer than this is stored as its length and digest. The server icons are in
/// every answer to `initialize`, and the digest still pins their bytes.
const DATA_URI_LIMIT: usize = 512;

/// A string longer than this is stored as its length and digest, so that a message of a million
/// characters does not fill a golden file.
const LONG_STRING_LIMIT: usize = 4096;

/// What follows the prefix in a task id: a dash and a UUID of 36 characters.
const TASK_ID_TAIL: usize = 37;

/// The length of the prefix that a task id has when the directory has no usable name: `task`.
const STANDARD_PREFIX: i64 = 4;

/// JSON keys that hold a clock reading or a duration. A number under one of them is replaced by 0
/// at any depth.
const CLOCK_KEYS: &[&str] = &[
    "server_time",
    "deadline",
    "remaining_time",
    "time_ms",
    "monotonic_ms",
    "duration_ms",
    "elapsed_ms",
];

/// The resource whose text holds the runtime facts of the server.
const INFO_URI: &str = "aiia://server/info";

/// Rewrites of the info resource text. The text is JSON as `json.dumps` writes it, so a rewrite
/// that works on the text keeps the separators and the key order under test.
const INFO_REWRITES: &[(&str, &str)] = &[
    (r#""git_commit": "[^"]*""#, r#""git_commit": "<git>""#),
    (r#""git_branch": "[^"]*""#, r#""git_branch": "<git>""#),
    (r#""git_dirty": "[^"]*""#, r#""git_dirty": "<git>""#),
    (
        r#""python_version": "[^"]*""#,
        r#""python_version": "<runtime>""#,
    ),
    (
        r#""python_executable": "[^"]*""#,
        r#""python_executable": "<runtime>""#,
    ),
    (
        r#""python_implementation": "[^"]*""#,
        r#""python_implementation": "<runtime>""#,
    ),
    (r#""platform": "[^"]*""#, r#""platform": "<platform>""#),
    (
        r#""started_at_unix": [0-9.eE+-]+"#,
        r#""started_at_unix": <number>"#,
    ),
    (
        r#""uptime_seconds": [0-9.eE+-]+"#,
        r#""uptime_seconds": <number>"#,
    ),
    (r#""ts_unix": [0-9.eE+-]+"#, r#""ts_unix": <number>"#),
    (
        r#""cache_age_s": [0-9.eE+-]+"#,
        r#""cache_age_s": <number>"#,
    ),
    (r#""process": \{[^{}]*\}"#, r#""process": "<runtime>""#),
    (r#""fastmcp": \{[^{}]*\}"#, r#""fastmcp": "<runtime>""#),
    (
        r#""logger_name": "__main__""#,
        r#""logger_name": "ai_intervention_agent.server""#,
    ),
    (r" python=\S+", ""),
];

/// A copy of `raw` with every run-specific value replaced by a placeholder.
///
/// `raw` comes from the Rust server of this workspace. A transcript from the oracle goes through
/// [`normalize_as`] with [`ORACLE_VERSION`](crate::ORACLE_VERSION).
pub fn normalize(raw: &McpTranscript, scenario: &McpScenario) -> McpTranscript {
    normalize_as(raw, scenario, OWN_VERSION)
}

/// [`normalize`] for a transcript that a program of `version` made. The number becomes
/// `<version>`, and any other number stays in the text.
pub fn normalize_as(raw: &McpTranscript, scenario: &McpScenario, version: &str) -> McpTranscript {
    let norm = Normalizer::new(&raw.context, scenario, version);
    McpTranscript {
        scenario: raw.scenario.clone(),
        recorded_with: raw.recorded_with.clone(),
        context: McpContext::default(),
        exchanges: raw.exchanges.iter().map(|e| norm.exchange(e)).collect(),
        aborted: raw.aborted.clone(),
    }
}

struct Normalizer {
    replacements: Vec<(String, String)>,
    /// The version of the program that made the transcript.
    version: String,
    port: u64,
    port_re: Regex,
    pid_res: Vec<Regex>,
    timestamp: Regex,
    millis: Regex,
    task_id: Regex,
    info: Vec<(Regex, &'static str)>,
    fuzzy: Vec<Regex>,
}

impl Normalizer {
    fn new(ctx: &McpContext, scenario: &McpScenario, version: &str) -> Self {
        let mut replacements: Vec<(String, String)> = Vec::new();
        for (dir, label) in [
            (&ctx.web_state_dir, "<web-state>"),
            (&ctx.state_dir, "<state>"),
        ] {
            if dir.is_empty() {
                continue;
            }
            replacements.push((dir.clone(), label.to_owned()));
            if let Some(stripped) = dir.strip_prefix("/private") {
                replacements.push((stripped.to_owned(), label.to_owned()));
            }
        }
        let mut vars: Vec<(&String, &String)> = ctx.vars.iter().collect();
        vars.sort_by_key(|(_, v)| std::cmp::Reverse(v.len()));
        for (name, value) in vars {
            if value.len() >= 3 {
                replacements.push((value.clone(), format!("<var:{name}>")));
                // A captured task id has a Bark push id that follows it. Both change with every
                // run, and the placeholder keeps the push tied to its task.
                replacements.push((push_id(value), format!("<push_id:{name}>")));
            }
        }
        let port = if ctx.web_port == 0 {
            "NO-PORT".to_owned()
        } else {
            ctx.web_port.to_string()
        };
        Self {
            replacements,
            version: version.to_owned(),
            port: u64::from(ctx.web_port),
            port_re: Regex::new(&format!(r"\b{port}\b")).expect("port regex is valid"),
            pid_res: ctx
                .pids
                .iter()
                .map(|pid| Regex::new(&format!(r"\b{pid}\b")).expect("pid regex is valid"))
                .collect(),
            timestamp: Regex::new(
                r"\d{4}-\d{2}-\d{2}[T ]\d{2}:\d{2}:\d{2}(?:[.,]\d+)?(?:Z|[+-]\d{2}:?\d{2})?",
            )
            .expect("timestamp regex is valid"),
            millis: Regex::new(r"\b\d+ ms\b").expect("millisecond regex is valid"),
            task_id: Regex::new(
                r"[\p{L}\p{N}\p{M}._-]+-[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}",
            )
            .expect("task id regex is valid"),
            info: INFO_REWRITES
                .iter()
                .map(|(pattern, to)| {
                    (
                        Regex::new(pattern).expect("info rewrite is a valid regex"),
                        *to,
                    )
                })
                .collect(),
            fuzzy: scenario
                .fuzzy
                .iter()
                .filter(|(_, rule)| matches!(rule, Fuzzy::Any))
                .filter_map(|(path, _)| {
                    let escaped = regex::escape(path).replace(r"\[\*\]", r"\[\d+\]");
                    Regex::new(&format!("^{escaped}$")).ok()
                })
                .collect(),
        }
    }

    fn exchange(&self, exchange: &McpExchange) -> McpExchange {
        match exchange {
            McpExchange::Rpc {
                step,
                sent,
                replies,
                timed_out,
                eof,
            } => McpExchange::Rpc {
                step: step.clone(),
                sent: self.json(sent),
                replies: replies.iter().map(|r| self.reply(r)).collect(),
                timed_out: *timed_out,
                eof: *eof,
            },
            McpExchange::Recv {
                step,
                replies,
                timed_out,
                eof,
            } => McpExchange::Recv {
                step: step.clone(),
                replies: replies.iter().map(|r| self.reply(r)).collect(),
                timed_out: *timed_out,
                eof: *eof,
            },
            McpExchange::Raw {
                step,
                sent,
                replies,
            } => McpExchange::Raw {
                step: step.clone(),
                sent: sent.clone(),
                replies: replies.iter().map(|r| self.reply(r)).collect(),
            },
            McpExchange::Http {
                step,
                method,
                path,
                body,
                status,
                response,
            } => McpExchange::Http {
                step: step.clone(),
                method: method.clone(),
                path: self.string(path),
                body: body.as_ref().map(|b| self.json(b)),
                status: *status,
                response: match response {
                    Body::Json { value } if method == "BARK" => Body::Json {
                        value: self.json(&self.bark_lengths(value)),
                    },
                    Body::Json { value } => Body::Json {
                        value: self.json(value),
                    },
                    Body::Text { text } => Body::Text {
                        text: self.string(text),
                    },
                    other => other.clone(),
                },
            },
            McpExchange::Burst {
                step,
                sent,
                answers,
            } => McpExchange::Burst {
                step: step.clone(),
                sent: *sent,
                answers: answers.clone(),
            },
            McpExchange::Files { step, files } => McpExchange::Files {
                step: step.clone(),
                files: files
                    .iter()
                    .map(|(path, state)| {
                        let state = FileState {
                            text: state.text.as_deref().map(|text| self.string(text)),
                            ..state.clone()
                        };
                        (path.clone(), state)
                    })
                    .collect(),
            },
            McpExchange::Exit {
                step,
                code,
                signal,
                replies,
                stderr,
                timed_out,
            } => {
                let (code, signal) = exit_status(*code, *signal, *timed_out);
                McpExchange::Exit {
                    step: step.clone(),
                    code,
                    signal,
                    replies: replies.iter().map(|r| self.reply(r)).collect(),
                    stderr: stderr.iter().map(|l| self.string(l)).collect(),
                    timed_out: *timed_out,
                }
            }
        }
    }

    /// A message from the server. The info resource gets its runtime fields hidden first.
    fn reply(&self, message: &Value) -> Value {
        let mut message = message.clone();
        if let Some(contents) = message
            .pointer_mut("/result/contents")
            .and_then(Value::as_array_mut)
        {
            for entry in contents {
                if entry.get("uri").and_then(Value::as_str) == Some(INFO_URI)
                    && let Some(text) = entry.get_mut("text")
                    && let Some(raw) = text.as_str()
                {
                    *text = Value::String(self.info_text(raw));
                }
            }
        }
        self.json(&message)
    }

    fn info_text(&self, text: &str) -> String {
        let mut text = text.to_owned();
        for (pattern, to) in &self.info {
            text = pattern.replace_all(&text, *to).into_owned();
        }
        text
    }

    /// The `content-length` of each logged push, as if every task id in it had the prefix `task`.
    ///
    /// The prefix of a task id is the name of the working directory (`_task_id_prefix`). A push
    /// that holds a task id, in the link that opens the page of the task, is longer when the
    /// directory has a longer name, so a length that was recorded in one checkout would fail in
    /// another one. The body is compared in full, and the length still pins the bytes of its text.
    fn bark_lengths(&self, value: &Value) -> Value {
        let mut value = value.clone();
        let Some(pushes) = value.get_mut("requests").and_then(Value::as_array_mut) else {
            return value;
        };
        for push in pushes {
            let extra = self.extra_prefix_bytes(&push["body"]);
            let declared = push["headers"]["content-length"]
                .as_str()
                .and_then(|text| text.parse::<i64>().ok());
            if let Some(declared) = declared {
                push["headers"]["content-length"] = Value::String((declared - extra).to_string());
            }
        }
        value
    }

    /// The bytes that the prefixes of the task ids in `value` have beyond `STANDARD_PREFIX`.
    fn extra_prefix_bytes(&self, value: &Value) -> i64 {
        match value {
            Value::String(text) => self
                .task_id
                .find_iter(text)
                .map(|found| {
                    let prefix = found.len().saturating_sub(TASK_ID_TAIL);
                    i64::try_from(prefix).unwrap_or(0) - STANDARD_PREFIX
                })
                .sum(),
            Value::Array(items) => items.iter().map(|item| self.extra_prefix_bytes(item)).sum(),
            Value::Object(map) => map.values().map(|item| self.extra_prefix_bytes(item)).sum(),
            _ => 0,
        }
    }

    fn string(&self, text: &str) -> String {
        // First, so that the length and the digest of a long text do not depend on the version.
        let text = replace_version(text, &self.version);
        let text = text.as_str();
        if text.chars().count() > LONG_STRING_LIMIT && !text.starts_with("data:") {
            return format!(
                "<string of {} characters, sha256 {}>",
                text.chars().count(),
                hex(&Sha256::digest(text.as_bytes()))
            );
        }
        if text.starts_with("data:") && text.len() > DATA_URI_LIMIT {
            return format!(
                "<data uri of {} bytes, sha256 {}>",
                text.len(),
                hex(&Sha256::digest(text.as_bytes()))
            );
        }
        let mut s = text.to_owned();
        for (from, to) in &self.replacements {
            if s.contains(from.as_str()) {
                s = s.replace(from.as_str(), to);
            }
        }
        let s = self.task_id.replace_all(&s, "<task_id>");
        let s = replace_whole_number(&s, &self.port_re, "<port>");
        let s = self.millis.replace_all(&s, "<n> ms");
        let mut s = self.timestamp.replace_all(&s, "<timestamp>").into_owned();
        for pid in &self.pid_res {
            s = replace_whole_number(&s, pid, "<pid>");
        }
        s
    }

    fn json(&self, value: &Value) -> Value {
        self.walk("$", value)
    }

    /// Normalize strings and ports. A number that a clock key or a fuzzy path names becomes 0.
    fn walk(&self, path: &str, value: &Value) -> Value {
        match value {
            Value::String(s) => Value::String(self.string(s)),
            Value::Number(n) if self.port != 0 && n.as_u64() == Some(self.port) => {
                Value::String("<port>".into())
            }
            Value::Number(_) if self.fuzzy.iter().any(|re| re.is_match(path)) => Value::from(0),
            Value::Array(items) => Value::Array(
                items
                    .iter()
                    .enumerate()
                    .map(|(i, v)| self.walk(&format!("{path}[{i}]"), v))
                    .collect(),
            ),
            Value::Object(map) => Value::Object(
                map.iter()
                    .map(|(key, v)| {
                        let clock = v.is_number() && CLOCK_KEYS.contains(&key.as_str());
                        let value = if clock {
                            Value::from(0)
                        } else {
                            self.walk(&format!("{path}.{key}"), v)
                        };
                        (key.clone(), value)
                    })
                    .collect(),
            ),
            other => other.clone(),
        }
    }
}

/// The `id` that the Bark channel gives the push of a task: `aiia-` and the first 32 hex digits of
/// the SHA-256 of the task id (`push_id` in `bark_retract.py`).
///
/// A golden file never holds this id as it is, because it follows the task id of the run. It shows
/// `<push_id:NAME>`, where NAME is the captured variable that holds the task id. A server that
/// computes another id leaves the text in the transcript, and the comparison shows it.
fn push_id(task_id: &str) -> String {
    let digest = hex(&Sha256::digest(task_id.as_bytes()));
    format!("aiia-{}", &digest[..32])
}

/// How the process ended. A shell reports a process that a signal killed as `128 + signal`. The
/// Python server dies by SIGTERM at once, and the Rust server closes its tasks first and exits
/// with that code, so the two count as one outcome. A process that the harness had to kill keeps
/// its signal.
fn exit_status(
    code: Option<i32>,
    signal: Option<i32>,
    timed_out: bool,
) -> (Option<i32>, Option<i32>) {
    match (code, signal) {
        (None, Some(signal)) if !timed_out => (Some(128 + signal), None),
        other => other,
    }
}

/// Compare a normalized golden with a raw run: normalize the run, then diff.
pub fn compare(
    golden: &McpTranscript,
    run: &McpTranscript,
    scenario: &McpScenario,
) -> Vec<Mismatch> {
    compare_normalized(golden, &normalize(run, scenario))
}

/// Diff two transcripts that are both normalized already.
pub fn compare_normalized(expected: &McpTranscript, actual: &McpTranscript) -> Vec<Mismatch> {
    let mut out = Vec::new();
    for (i, exp) in expected.exchanges.iter().enumerate() {
        let Some(act) = actual.exchanges.get(i) else {
            out.push(Mismatch {
                step: exp.step().to_owned(),
                what: "step never ran".into(),
                detail: actual
                    .aborted
                    .as_ref()
                    .map(|why| format!("the run stopped: {why}"))
                    .unwrap_or_default(),
            });
            break;
        };
        if exp.step() != act.step() {
            out.push(Mismatch {
                step: exp.step().to_owned(),
                what: format!("steps out of order: the run is at {:?}", act.step()),
                detail: String::new(),
            });
            break;
        }
        let (e, a) = (pretty(exp), pretty(act));
        if e != a {
            out.push(Mismatch {
                step: exp.step().to_owned(),
                what: "differs from the golden".into(),
                detail: line_diff(&e, &a),
            });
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

fn pretty(exchange: &McpExchange) -> String {
    serde_json::to_string_pretty(exchange).unwrap_or_else(|e| format!("<unprintable: {e}>"))
}

/// The changed lines of two texts with a little context, in `-expected +actual` form.
fn line_diff(expected: &str, actual: &str) -> String {
    let diff = TextDiff::from_lines(expected, actual);
    let mut out = String::new();
    let mut shown = 0usize;
    for group in diff.grouped_ops(2) {
        for op in group {
            for change in diff.iter_changes(&op) {
                let sign = match change.tag() {
                    ChangeTag::Delete => '-',
                    ChangeTag::Insert => '+',
                    ChangeTag::Equal => ' ',
                };
                let line = change.value().trim_end_matches('\n');
                let clipped: String = line.chars().take(400).collect();
                out.push_str(&format!("{sign} {clipped}\n"));
                shown += 1;
                if shown >= 80 {
                    out.push_str("  ... (more lines differ)\n");
                    return out;
                }
            }
        }
        out.push_str("  ...\n");
    }
    out
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::transcript::Body;

    const TASK: &str = "task-0123abcd-0123-0123-0123-0123456789ab";

    fn scenario() -> McpScenario {
        serde_json::from_value(json!({"name": "mcp_x", "steps": []})).expect("a scenario")
    }

    /// The transcript of a run in which the fake Bark server saw `ids` as the `id` of its pushes.
    fn run_with_pushes(ids: &[&str]) -> McpTranscript {
        let requests: Vec<Value> = ids
            .iter()
            .map(|id| {
                json!({
                    "method": "POST",
                    "path": "/push",
                    "headers": {"host": "127.0.0.1:5555"},
                    "body": {"id": id, "title": "T"},
                })
            })
            .collect();
        McpTranscript {
            scenario: "mcp_x".to_owned(),
            recorded_with: "test".to_owned(),
            context: McpContext {
                web_port: 8081,
                state_dir: String::new(),
                web_state_dir: String::new(),
                pids: Vec::new(),
                vars: [
                    ("task_id".to_owned(), TASK.to_owned()),
                    ("bark_host".to_owned(), "127.0.0.1:5555".to_owned()),
                ]
                .into(),
            },
            exchanges: vec![McpExchange::Http {
                step: "pushes".to_owned(),
                method: "BARK".to_owned(),
                path: String::new(),
                body: None,
                status: 200,
                response: Body::Json {
                    value: json!({"requests": requests, "timed_out": false}),
                },
            }],
            aborted: None,
        }
    }

    fn pushed(transcript: &McpTranscript) -> Vec<(String, String)> {
        let McpExchange::Http {
            response: Body::Json { value },
            ..
        } = &transcript.exchanges[0]
        else {
            panic!("not a Bark log");
        };
        value["requests"]
            .as_array()
            .expect("a list")
            .iter()
            .map(|push| {
                (
                    push["headers"]["host"]
                        .as_str()
                        .unwrap_or_default()
                        .to_owned(),
                    push["body"]["id"].as_str().unwrap_or_default().to_owned(),
                )
            })
            .collect()
    }

    #[test]
    fn the_push_id_is_the_prefix_and_the_start_of_the_digest_of_the_task_id() {
        assert_eq!(push_id("t-1"), "aiia-46e9bc3476c92ea24fb17adac6cd9cda");
        assert_eq!(push_id(TASK), "aiia-075e780715a2cf5b42b685862719fc8c");
    }

    #[test]
    fn the_push_id_of_a_captured_task_shows_as_a_placeholder_that_names_the_task() {
        let own = push_id(TASK);
        let normalized = normalize(&run_with_pushes(&[&own, &own]), &scenario());
        assert_eq!(
            pushed(&normalized),
            [
                ("<var:bark_host>".to_owned(), "<push_id:task_id>".to_owned()),
                ("<var:bark_host>".to_owned(), "<push_id:task_id>".to_owned()),
            ]
        );
    }

    #[test]
    fn another_push_id_stays_as_it_is_so_that_the_comparison_shows_it() {
        let other = push_id("task-ffffffff-0123-0123-0123-0123456789ab");
        let normalized = normalize(&run_with_pushes(&[&other]), &scenario());
        assert_eq!(pushed(&normalized)[0].1, other);
    }

    /// A run whose one push holds the link of a task. The id of the task starts with `prefix`, and
    /// the fake server said that the body had `length` bytes.
    fn run_with_link(prefix: &str, length: &str, link: bool) -> McpTranscript {
        let task = format!("{prefix}-0123abcd-0123-0123-0123-0123456789ab");
        let body = if link {
            json!({"url": format!("https://aiia.example.test/?task_id={task}")})
        } else {
            json!({"title": "T"})
        };
        let mut run = run_with_pushes(&[]);
        run.context.vars.insert("task_id".to_owned(), task);
        run.exchanges = vec![McpExchange::Http {
            step: "pushes".to_owned(),
            method: "BARK".to_owned(),
            path: String::new(),
            body: None,
            status: 200,
            response: Body::Json {
                value: json!({
                    "requests": [{
                        "method": "POST",
                        "path": "/push",
                        "headers": {"host": "127.0.0.1:5555", "content-length": length},
                        "body": body,
                    }],
                    "timed_out": false,
                }),
            },
        }];
        run
    }

    fn length_of_first_push(transcript: &McpTranscript) -> String {
        let McpExchange::Http {
            response: Body::Json { value },
            ..
        } = &transcript.exchanges[0]
        else {
            panic!("not a Bark log");
        };
        value["requests"][0]["headers"]["content-length"]
            .as_str()
            .expect("a length")
            .to_owned()
    }

    #[test]
    fn the_length_of_a_push_with_a_task_id_does_not_depend_on_the_name_of_the_directory() {
        // The same body, in a directory with a name of 12 bytes and in one with a name of 26.
        let short = normalize(&run_with_link("mcp-notifier", "272", true), &scenario());
        let long = normalize(
            &run_with_link("ai-intervention-agent-rust", "286", true),
            &scenario(),
        );
        assert_eq!(length_of_first_push(&short), "264");
        assert_eq!(length_of_first_push(&long), "264");
    }

    #[test]
    fn a_prefix_of_the_standard_length_leaves_the_length_as_it_is() {
        let run = normalize(&run_with_link("task", "264", true), &scenario());
        assert_eq!(length_of_first_push(&run), "264");
    }

    #[test]
    fn a_push_without_a_task_id_keeps_the_length_that_the_server_saw() {
        let run = normalize(&run_with_link("mcp-notifier", "133", false), &scenario());
        assert_eq!(length_of_first_push(&run), "133");
    }

    #[test]
    fn a_port_or_a_pid_beside_other_text_becomes_a_placeholder_and_the_same_digits_inside_a_decimal_stay()
     {
        let mut run = run_with_pushes(&[]);
        run.context.web_port = 59554;
        run.context.pids = vec![4321];
        run.exchanges = vec![McpExchange::Files {
            step: "files".to_owned(),
            files: [(
                "note.txt".to_owned(),
                FileState {
                    exists: true,
                    directory: false,
                    mode: None,
                    bytes: None,
                    text: Some(
                        "http://127.0.0.1:59554/ pid 4321 and 3.59554 and 9.4321".to_owned(),
                    ),
                },
            )]
            .into(),
        }];
        let out = normalize(&run, &scenario());
        let McpExchange::Files { files, .. } = &out.exchanges[0] else {
            panic!("a file list");
        };
        assert_eq!(
            files["note.txt"].text.as_deref(),
            Some("http://127.0.0.1:<port>/ pid <pid> and 3.59554 and 9.4321")
        );
    }

    /// A run with one exchange, in which the server sent `replies`.
    fn run_with_replies(replies: Vec<Value>) -> McpTranscript {
        let mut run = run_with_pushes(&[]);
        run.exchanges = vec![McpExchange::Rpc {
            step: "init".to_owned(),
            sent: json!({"method": "initialize"}),
            replies,
            timed_out: false,
            eof: false,
        }];
        run
    }

    fn first_reply(transcript: &McpTranscript) -> &Value {
        let McpExchange::Rpc { replies, .. } = &transcript.exchanges[0] else {
            panic!("not an exchange of requests");
        };
        &replies[0]
    }

    #[test]
    fn the_version_of_the_server_becomes_a_placeholder_in_a_reply_a_log_line_and_the_info_text() {
        let reply = json!({"result": {
            "serverInfo": {"name": "x", "version": "2.0.0"},
            "log": "event=server.boot version=2.0.0 transport=stdio",
            "contents": [{
                "uri": INFO_URI,
                "text": r#"{"version": "2.0.0", "uptime_seconds": 1.5}"#,
            }],
        }});
        let out = normalize_as(&run_with_replies(vec![reply]), &scenario(), "2.0.0");
        assert_eq!(
            first_reply(&out),
            &json!({"result": {
                "serverInfo": {"name": "x", "version": "<version>"},
                "log": "event=server.boot version=<version> transport=stdio",
                "contents": [{
                    "uri": INFO_URI,
                    "text": r#"{"version": "<version>", "uptime_seconds": <number>}"#,
                }],
            }})
        );
    }

    #[test]
    fn a_server_that_reports_another_version_than_its_own_shows_the_number() {
        let reply = json!({"result": {"serverInfo": {"version": "1.9.2"}}});
        let out = normalize_as(&run_with_replies(vec![reply]), &scenario(), "2.0.0");
        assert_eq!(
            first_reply(&out)["result"]["serverInfo"]["version"],
            "1.9.2"
        );
    }

    #[test]
    fn the_digest_of_a_long_text_does_not_depend_on_the_version() {
        let long = |version: &str| format!("{} v{version} {}", "x".repeat(5000), "y".repeat(5000));
        let old = run_with_replies(vec![json!({"result": {"text": long("1.9.2")}})]);
        let new = run_with_replies(vec![json!({"result": {"text": long("2.0.0")}})]);
        assert_eq!(
            first_reply(&normalize_as(&old, &scenario(), "1.9.2")),
            first_reply(&normalize_as(&new, &scenario(), "2.0.0"))
        );
    }
}
