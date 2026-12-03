//! An unusable `blocked_ips` list makes the whole `network_security` section fail closed, and the
//! error line says so without naming any entry.
//!
//! Locks the parts of `tests/test_unusable_blocked_ips_fails_closed_r920.py` that the golden
//! vectors do not reach. The vectors replay the list judgement and the answers of the reader, and
//! they run with logging off, so they cannot see the `ERROR` line. This file reads that line: its
//! level, its words, and the rule that it carries no entry of the list and no trace. It also runs
//! the flows over the entries: the first load, a reload, a save, a long random sequence and the
//! access decisions that the Web UI makes from the section.
//!
//! The Python tests start a real Web UI process and send requests with chosen peer addresses.
//! Here the access policy is built in process from the configuration that a Web UI reads, and it
//! answers for the same peers.
//!
//! The line that a section which is not a table writes is read too, because the Python file asserts
//! that this check still comes before the one of the list.

use std::collections::BTreeMap;
use std::fmt::Debug;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::config::env::MapEnv;
use ai_intervention_agent::config::network::{
    blocked_ips_problem, normalize_ip_entries, unusable_ip_entries,
};
use ai_intervention_agent::config::paths::{PathContext, Platform};
use ai_intervention_agent::config::timers::ManualTimers;
use ai_intervention_agent::config::{ConfigHandle, ConfigManager};
use ai_intervention_agent::web::access::AccessPolicy;
use serde_json::{Value, json};
use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::{Context, SubscriberExt};

const PORT: i64 = 19920;
const SUFFIX: &str = "R920-SUFFIX";
const SECRET: &str = "tok-0123456789abcdef0123456789abcdef";
const TOKEN: &str = "0123456789abcdef0123456789abcdef";
/// The start of the line that the reader of the section writes when it cannot use the section.
const READER: &str = "读取 network_security 配置失败";
const PEERS: [&str; 6] = [
    "127.0.0.1",
    "192.168.1.50",
    "192.168.1.66",
    "10.1.2.3",
    "10.9.9.9",
    "8.8.8.8",
];

// ---- What the code under test logs --------------------------------------------------------------

/// One logged line with the text of every field, so that a test can look for a word anywhere in it.
#[derive(Clone, Debug)]
struct Line {
    level: Level,
    message: String,
    fields: Vec<(String, String)>,
}

impl Line {
    /// Whether the line carries what Python's `exc_info` carries.
    fn has_trace(&self) -> bool {
        self.fields.iter().any(|(name, _)| name == "exc_info")
    }

    /// The message and the value of each field: everything that a reader of the log can see.
    fn everything(&self) -> String {
        let mut text = self.message.clone();
        for (name, value) in &self.fields {
            text.push_str(&format!(" {name}={value}"));
        }
        text
    }
}

#[derive(Default)]
struct Reader {
    message: String,
    fields: Vec<(String, String)>,
}

impl Visit for Reader {
    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        if field.name() == "message" {
            self.message = format!("{value:?}");
        } else {
            self.fields
                .push((field.name().to_owned(), format!("{value:?}")));
        }
    }
}

struct Keep(Arc<Mutex<Vec<Line>>>);

impl<S: Subscriber> Layer<S> for Keep {
    fn on_event(&self, event: &Event<'_>, _context: Context<'_, S>) {
        let mut reader = Reader::default();
        event.record(&mut reader);
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(Line {
                level: *event.metadata().level(),
                message: reader.message,
                fields: reader.fields,
            });
    }
}

/// Runs `run` and gives back its value with every line that it logged on this thread, at any level.
fn capture<T>(run: impl FnOnce() -> T) -> (T, Vec<Line>) {
    let kept = Arc::new(Mutex::new(Vec::new()));
    let subscriber = tracing_subscriber::registry().with(Keep(kept.clone()));
    let value = tracing::subscriber::with_default(subscriber, run);
    let lines = std::mem::take(&mut *kept.lock().unwrap_or_else(PoisonError::into_inner));
    (value, lines)
}

/// The lines at `ERROR` that the reader of the section wrote.
fn said_by_the_reader(lines: &[Line]) -> Vec<&Line> {
    lines
        .iter()
        .filter(|line| line.level == Level::ERROR && line.message.contains(READER))
        .collect()
}

/// Every line at `WARN` or `ERROR`. Python's old code told this with a `WARNING` per entry.
fn complaints(lines: &[Line]) -> Vec<&Line> {
    lines
        .iter()
        .filter(|line| line.level <= Level::WARN)
        .collect()
}

// ---- The words of the oracle ---------------------------------------------------------------------

/// The line for a section that cannot be read when nothing was ever read.
fn closed_line(path: &Path, tail: &str) -> String {
    format!(
        "{READER}，又没有上一份可用的配置，按最保守的方式运行：只监听本机（127.0.0.1）、只放行本机访问。\
         {} 修好后访问控制自动恢复，监听地址在下次启动服务时恢复: {tail}",
        path.display()
    )
}

/// The line for a section that cannot be read while an earlier good one is in force.
fn kept_line(path: &Path, tail: &str) -> String {
    format!(
        "{READER}，沿用上一次读到的配置，{} 修好后自动恢复: {tail}",
        path.display()
    )
}

/// The reason that goes after the colon when the list is the problem.
fn list_tail(problem: &str) -> String {
    format!(
        "network_security.blocked_ips {problem}；读不懂的地址拦不住，这一段先不当成一份能用的配置"
    )
}

/// The reason that goes after the colon when the section is not a table.
fn not_a_table_tail(type_name: &str) -> String {
    format!(
        "network_security 不是表（table），实际类型 {type_name}；要写成 [network_security] 再在下面写各项"
    )
}

fn not_a_list(type_name: &str) -> String {
    format!(
        "不是列表（实际类型 {type_name}），要写成 blocked_ips = [\"10.0.0.5\", \"192.168.9.0/24\"]"
    )
}

fn bad_entries(positions: &str, total: usize) -> String {
    format!("第 {positions} 项不是 IP 地址或网段（名单共 {total} 项）")
}

// ---- The configurations --------------------------------------------------------------------------

fn table_a() -> Value {
    json!({
        "bind_interface": "127.0.0.1",
        "allowed_networks": ["127.0.0.0/8", "192.168.1.0/24"],
        "blocked_ips": ["192.168.1.66"],
        "trusted_hosts": ["a.example"],
        "trusted_proxy_hops": 2,
        "access_control_enabled": true,
        "api_token": TOKEN,
    })
}

fn table_b() -> Value {
    json!({
        "bind_interface": "127.0.0.1",
        "allowed_networks": ["127.0.0.0/8", "10.0.0.0/8"],
        "blocked_ips": ["10.9.9.9"],
        "trusted_hosts": ["b.example"],
        "trusted_proxy_hops": 3,
        "access_control_enabled": true,
        "api_token": "",
    })
}

fn table_c() -> Value {
    json!({
        "bind_interface": "127.0.0.1",
        "allowed_networks": ["127.0.0.0/8", "172.16.0.0/12"],
        "blocked_ips": ["172.16.1.1"],
        "trusted_hosts": ["c.example"],
        "trusted_proxy_hops": 4,
        "access_control_enabled": true,
        "api_token": "",
    })
}

/// What the reader gives for a table that was written: the same items and an empty rotation time.
fn expected(table: &Value) -> Value {
    let mut table = table.clone();
    table["api_token_rotated_at"] = json!("");
    table
}

/// Nothing could be read and nothing was in force: this computer only, the rest as default.
fn fail_closed() -> Value {
    json!({
        "bind_interface": "127.0.0.1",
        "allowed_networks": ["127.0.0.0/8", "::1/128"],
        "blocked_ips": [],
        "trusted_hosts": [],
        "trusted_proxy_hops": 1,
        "access_control_enabled": true,
        "api_token": "",
        "api_token_rotated_at": "",
    })
}

/// No file or no section: the defaults, which let the private networks in.
fn defaults() -> Value {
    json!({
        "bind_interface": "127.0.0.1",
        "allowed_networks": [
            "127.0.0.0/8", "::1/128", "192.168.0.0/16", "10.0.0.0/8", "172.16.0.0/12"
        ],
        "blocked_ips": [],
        "trusted_hosts": [],
        "trusted_proxy_hops": 1,
        "access_control_enabled": true,
        "api_token": "",
        "api_token_rotated_at": "",
    })
}

fn status(rows: [(&'static str, u16); 6]) -> BTreeMap<&'static str, u16> {
    rows.into_iter().collect()
}

/// A allows 127.0.0.0/8 and 192.168.1.0/24 and blocks 192.168.1.66.
fn status_a() -> BTreeMap<&'static str, u16> {
    status([
        ("127.0.0.1", 200),
        ("192.168.1.50", 200),
        ("192.168.1.66", 403),
        ("10.1.2.3", 403),
        ("10.9.9.9", 403),
        ("8.8.8.8", 403),
    ])
}

/// B allows 127.0.0.0/8 and 10.0.0.0/8 and blocks 10.9.9.9.
fn status_b() -> BTreeMap<&'static str, u16> {
    status([
        ("127.0.0.1", 200),
        ("192.168.1.50", 403),
        ("192.168.1.66", 403),
        ("10.1.2.3", 200),
        ("10.9.9.9", 403),
        ("8.8.8.8", 403),
    ])
}

fn status_loopback_only() -> BTreeMap<&'static str, u16> {
    status([
        ("127.0.0.1", 200),
        ("192.168.1.50", 403),
        ("192.168.1.66", 403),
        ("10.1.2.3", 403),
        ("10.9.9.9", 403),
        ("8.8.8.8", 403),
    ])
}

// ---- The unusable lists --------------------------------------------------------------------------

struct Unusable {
    name: &'static str,
    value: Value,
    /// The sentence that `blocked_ips_problem` gives for it.
    problem: String,
}

fn unusable() -> Vec<Unusable> {
    let at = |name, value, problem| Unusable {
        name,
        value,
        problem,
    };
    vec![
        at("a string", json!("10.9.9.9"), not_a_list("str")),
        at("an integer", json!(5), not_a_list("int")),
        at("a float", json!(1.5), not_a_list("float")),
        at("a boolean", json!(true), not_a_list("bool")),
        at("a table", json!({"ip": "10.9.9.9"}), not_a_list("dict")),
        // Written but empty is not the same as not written.
        at("an empty string", json!(""), not_a_list("str")),
        at("zero", json!(0), not_a_list("int")),
        at("false", json!(false), not_a_list("bool")),
        at("an empty table", json!({}), not_a_list("dict")),
        at(
            "a typo in the only entry",
            json!(["10.9.9.999"]),
            bad_entries("1", 1),
        ),
        at(
            "one good entry, one typo",
            json!(["10.9.9.9", "10.9.9.999"]),
            bad_entries("2", 2),
        ),
        at(
            "a number among the addresses",
            json!(["10.9.9.9", 7]),
            bad_entries("2", 2),
        ),
        at(
            "a list among the addresses",
            json!(["10.9.9.9", ["1.2.3.4"]]),
            bad_entries("2", 2),
        ),
        at(
            "a host name",
            json!(["evil.example.com"]),
            bad_entries("1", 1),
        ),
        at(
            "a mask that is too long",
            json!(["10.9.9.9/33"]),
            bad_entries("1", 1),
        ),
        at(
            "a boolean among the addresses",
            json!(["10.9.9.9", true]),
            bad_entries("2", 2),
        ),
        at(
            "a table in the list",
            json!([{"ip": "1.2.3.4"}]),
            bad_entries("1", 1),
        ),
    ]
}

/// One unusable list in one file format.
struct Shape {
    id: String,
    suffix: &'static str,
    value: Value,
    problem: String,
}

/// The 17 lists in a TOML file and in a JSON file.
fn shapes() -> Vec<Shape> {
    let mut shapes = Vec::new();
    for suffix in [".toml", ".json"] {
        for item in unusable() {
            shapes.push(Shape {
                id: format!("{}: {}", &suffix[1..], item.name),
                suffix,
                value: item.value,
                problem: item.problem,
            });
        }
    }
    shapes
}

fn toml_shapes() -> Vec<Shape> {
    shapes()
        .into_iter()
        .filter(|shape| shape.suffix == ".toml")
        .collect()
}

// ---- Files ---------------------------------------------------------------------------------------

/// A value as TOML text. Only the kinds that the tests write.
fn toml_value(value: &Value) -> String {
    match value {
        Value::String(text) => serde_json::to_string(text).expect("a string is text"),
        Value::Array(items) => {
            let items: Vec<String> = items.iter().map(toml_value).collect();
            format!("[{}]", items.join(", "))
        }
        Value::Object(map) if map.is_empty() => "{}".to_owned(),
        Value::Object(map) => {
            let pairs: Vec<String> = map
                .iter()
                .map(|(key, value)| {
                    let key = serde_json::to_string(key).expect("a key is text");
                    format!("{key} = {}", toml_value(value))
                })
                .collect();
            format!("{{ {} }}", pairs.join(", "))
        }
        other => other.to_string(),
    }
}

/// Sections that are not `network_security`. A list that cannot be read must not cost them.
fn other_sections_toml() -> String {
    format!("[web_ui]\nport = {PORT}\n\n[feedback]\nprompt_suffix = \"{SUFFIX}\"\n")
}

/// `[network_security]` and the other sections.
fn file_text(table: &Value, suffix: &str) -> String {
    if suffix == ".json" {
        return serde_json::to_string_pretty(&json!({
            "network_security": table,
            "web_ui": {"port": PORT},
            "feedback": {"prompt_suffix": SUFFIX},
        }))
        .expect("json text");
    }
    let mut text = String::from("[network_security]\n");
    for (key, value) in table.as_object().expect("a table") {
        text.push_str(&format!("{key} = {}\n", toml_value(value)));
    }
    text.push('\n');
    text.push_str(&other_sections_toml());
    text
}

/// Configuration B, with `blocked_ips` replaced by `value`.
fn with_block_list(value: Value, suffix: &str) -> String {
    let mut table = table_b();
    table["blocked_ips"] = value;
    file_text(&table, suffix)
}

/// The file with a section that is not a table, the first line written before every table header.
fn not_a_table_toml(first_line: &str) -> String {
    format!("{first_line}\n\n{}", other_sections_toml())
}

fn string_section() -> String {
    not_a_table_toml("network_security = \"oops\"")
}

fn array_of_tables_section() -> String {
    format!(
        "{}\n[[network_security]]\nbind_interface = \"0.0.0.0\"\n",
        other_sections_toml()
    )
}

const KEY_TWICE: &str =
    "[network_security]\nbind_interface = \"127.0.0.1\"\nbind_interface = \"0.0.0.0\"\n";
const HEADER_NEVER_CLOSED: &[u8] = b"[network_security\nbind_interface = \"127.0.0.1\"\n";
const ARRAY_NEVER_CLOSED: &[u8] = b"[network_security]\nallowed_networks = [\"127.0.0.0/8\"\n";
const NOT_UTF8: &[u8] = b"[network_security]\nbind_interface = \"127.0.0.1\"\n\xff\xfe\x00 junk\n";

/// Replaces the file the way an editor that saves safely does: the new content is complete when
/// the name points at it.
fn put(path: &Path, content: impl AsRef<[u8]>) {
    let name = path.file_name().expect("a file name").to_string_lossy();
    let scratch = path.with_file_name(format!("{name}.part"));
    fs::write(&scratch, content).expect("write the scratch file");
    fs::rename(&scratch, path).expect("replace the file");
}

fn open(path: &Path) -> ConfigManager {
    let env = MapEnv::default();
    let ctx = PathContext {
        platform: Platform::current(),
        env: &env,
        cwd: std::env::current_dir().ok(),
        exe: std::env::current_exe().ok(),
    };
    ConfigManager::open_in(
        &path.to_string_lossy(),
        &ctx,
        Arc::new(ManualClock::new(1_800_000_000.0)),
        Arc::new(ManualTimers::new()),
    )
}

/// A file with this content, and a manager on it that has read nothing of the section yet.
fn manager_for(dir: &Path, suffix: &str, content: impl AsRef<[u8]>) -> (PathBuf, ConfigManager) {
    let path = dir.join(format!("config{suffix}"));
    put(&path, content);
    let manager = open(&path);
    (path, manager)
}

fn temp_dir() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("aiia-blocked-ips-")
        .tempdir()
        .expect("temp dir")
}

fn network_security(manager: &ConfigManager) -> Value {
    Value::Object(manager.get_network_security_config())
}

/// The answer that the access policy of a Web UI gives for each peer, with the configuration that
/// the Web UI reads from `handle`.
fn statuses(handle: &ConfigHandle) -> BTreeMap<&'static str, u16> {
    let policy = AccessPolicy::from_config(&handle.snapshot().network_security);
    PEERS
        .iter()
        .map(|peer| (*peer, if policy.is_ip_allowed(peer) { 200 } else { 403 }))
        .collect()
}

// ---- A. A first load, with no good configuration before ------------------------------------------

#[test]
fn a_first_load_with_an_unusable_list_lets_only_this_machine_in() {
    for shape in shapes() {
        let dir = temp_dir();
        let (path, manager) = manager_for(
            dir.path(),
            shape.suffix,
            with_block_list(shape.value.clone(), shape.suffix),
        );

        assert_eq!(network_security(&manager), fail_closed(), "{}", shape.id);
        // A second manager, so that the answer of the section reader and the answer of the
        // section getter are each the first one.
        let again = open(&path);
        assert_eq!(
            Value::Object(again.get_section("network_security")),
            fail_closed(),
            "{}",
            shape.id
        );
    }
}

#[test]
fn an_unusable_list_closes_the_listen_address_too() {
    let dir = temp_dir();
    let mut table = table_b();
    table["bind_interface"] = json!("0.0.0.0");
    table["blocked_ips"] = json!("10.9.9.9");
    let (_, manager) = manager_for(dir.path(), ".toml", file_text(&table, ".toml"));

    assert_eq!(network_security(&manager)["bind_interface"], "127.0.0.1");
}

#[test]
fn a_first_load_logs_one_error_with_the_file_the_key_and_the_problem() {
    for shape in shapes() {
        let dir = temp_dir();
        let (path, manager) = manager_for(
            dir.path(),
            shape.suffix,
            with_block_list(shape.value.clone(), shape.suffix),
        );

        let (_, lines) = capture(|| manager.get_network_security_config());

        let said = said_by_the_reader(&lines);
        assert_eq!(said.len(), 1, "{}: {lines:#?}", shape.id);
        assert_eq!(
            said[0].message,
            closed_line(&path, &list_tail(&shape.problem)),
            "{}",
            shape.id
        );
        assert!(
            !said[0].has_trace(),
            "{}: a mistake in the file is one line, the trace waits at DEBUG",
            shape.id
        );
        assert_eq!(
            complaints(&lines).len(),
            1,
            "{}: no second complaint, such as a warning for each entry: {lines:#?}",
            shape.id
        );
        let trace_lines = lines
            .iter()
            .filter(|line| {
                line.level == Level::DEBUG
                    && line.message == "读取 network_security 配置失败的调用栈"
                    && line.has_trace()
            })
            .count();
        assert_eq!(trace_lines, 1, "{}: {lines:#?}", shape.id);
    }
}

#[test]
fn what_was_written_in_the_list_is_never_logged() {
    let values = [
        ("a string", json!(SECRET)),
        ("the only entry", json!([SECRET])),
        ("an entry among addresses", json!(["10.9.9.9", SECRET])),
        ("a table entry", json!([{"token": SECRET}])),
    ];
    for (name, value) in values {
        let dir = temp_dir();
        let (_, manager) = manager_for(dir.path(), ".toml", with_block_list(value, ".toml"));

        let (_, lines) = capture(|| manager.get_network_security_config());

        assert!(!lines.is_empty(), "{name}: the failure is told");
        let leaking: Vec<String> = lines
            .iter()
            .map(Line::everything)
            .filter(|text| text.contains(SECRET))
            .collect();
        assert!(leaking.is_empty(), "{name}: {leaking:?}");
    }
}

#[test]
fn the_other_sections_are_read_when_only_the_list_is_unusable() {
    for shape in shapes() {
        let dir = temp_dir();
        let (_, manager) = manager_for(
            dir.path(),
            shape.suffix,
            with_block_list(shape.value.clone(), shape.suffix),
        );
        manager.get_network_security_config();

        assert_eq!(
            manager.get_section("feedback")["prompt_suffix"],
            SUFFIX,
            "{}",
            shape.id
        );
        assert_eq!(manager.get_section("web_ui")["port"], PORT, "{}", shape.id);
        assert!(!manager.on_disk_config_invalid(), "{}", shape.id);
    }
}

#[test]
fn fixing_the_file_takes_effect_on_the_next_reload() {
    for shape in shapes() {
        let dir = temp_dir();
        let (path, manager) = manager_for(
            dir.path(),
            shape.suffix,
            with_block_list(shape.value.clone(), shape.suffix),
        );
        manager.get_network_security_config();

        put(&path, file_text(&table_b(), shape.suffix));
        manager.reload();

        assert_eq!(
            network_security(&manager),
            expected(&table_b()),
            "{}",
            shape.id
        );
    }
}

#[test]
fn a_second_failure_still_says_that_nothing_was_ever_read() {
    let dir = temp_dir();
    let (_, manager) = manager_for(
        dir.path(),
        ".toml",
        with_block_list(json!("10.9.9.9"), ".toml"),
    );

    let (_, lines) = capture(|| {
        manager.get_network_security_config();
        manager.reload();
        manager.get_network_security_config()
    });

    let said = said_by_the_reader(&lines);
    assert_eq!(said.len(), 2, "{lines:#?}");
    for line in &said {
        assert!(line.message.contains("又没有上一份可用的配置"));
        assert!(
            !line.message.contains("沿用上一次读到的配置"),
            "the closed answer of the start is not a configuration that was read: {}",
            line.message
        );
    }
}

#[test]
fn the_closed_configuration_is_not_remembered_as_a_good_one() {
    let dir = temp_dir();
    let (path, manager) = manager_for(
        dir.path(),
        ".toml",
        with_block_list(json!("10.9.9.9"), ".toml"),
    );
    assert_eq!(network_security(&manager), fail_closed());
    put(&path, file_text(&table_a(), ".toml"));
    manager.reload();
    assert_eq!(network_security(&manager), expected(&table_a()));

    put(&path, with_block_list(json!(["10.9.9.999"]), ".toml"));
    manager.reload();

    assert_eq!(network_security(&manager), expected(&table_a()));
}

// ---- B. The lists that are still read as before --------------------------------------------------

#[test]
fn a_list_that_can_be_enforced_reads_as_before_and_logs_no_error() {
    let cases = [
        (".toml", json!([]), json!([]), "toml: an empty list"),
        (
            ".toml",
            json!(["10.9.9.9"]),
            json!(["10.9.9.9"]),
            "toml: one address",
        ),
        (
            ".toml",
            json!([" 10.9.9.9 ", ""]),
            json!(["10.9.9.9"]),
            "toml: padded, and a blank one",
        ),
        (".toml", json!(["", "   "]), json!([]), "toml: only blanks"),
        (
            ".toml",
            json!(["::ffff:10.9.9.9"]),
            json!(["10.9.9.9"]),
            "toml: an IPv4-mapped address",
        ),
        (
            ".toml",
            json!(["10.9.9.5/24"]),
            json!(["10.9.9.0/24"]),
            "toml: a network with host bits",
        ),
        (
            ".toml",
            json!(["10.9.9.9", "10.9.9.9"]),
            json!(["10.9.9.9"]),
            "toml: a duplicate",
        ),
        (
            ".toml",
            json!(["2001:db8::/32"]),
            json!(["2001:db8::/32"]),
            "toml: an IPv6 network",
        ),
        (".json", json!([]), json!([]), "json: an empty list"),
        (
            ".json",
            Value::Null,
            json!([]),
            "json: null is the same as not written",
        ),
        (
            ".json",
            json!(["10.9.9.9"]),
            json!(["10.9.9.9"]),
            "json: one address",
        ),
    ];
    for (suffix, value, want, name) in cases {
        let dir = temp_dir();
        let (_, manager) = manager_for(dir.path(), suffix, with_block_list(value, suffix));

        let (got, lines) = capture(|| network_security(&manager));

        let mut want_all = expected(&table_b());
        want_all["blocked_ips"] = want;
        assert_eq!(got, want_all, "{name}");
        let errors: Vec<&Line> = lines
            .iter()
            .filter(|line| line.level == Level::ERROR)
            .collect();
        assert!(errors.is_empty(), "{name}: {errors:?}");
    }
}

#[test]
fn a_missing_list_reads_as_no_block_list() {
    let dir = temp_dir();
    let mut table = table_b();
    table
        .as_object_mut()
        .expect("a table")
        .remove("blocked_ips");
    let (_, manager) = manager_for(dir.path(), ".toml", file_text(&table, ".toml"));

    let mut want = expected(&table_b());
    want["blocked_ips"] = json!([]);
    assert_eq!(network_security(&manager), want);
}

// ---- C. The file gets worse while the program runs -----------------------------------------------

#[test]
fn a_reload_keeps_what_was_in_force() {
    for shape in shapes() {
        let dir = temp_dir();
        let (path, manager) = manager_for(
            dir.path(),
            shape.suffix,
            file_text(&table_a(), shape.suffix),
        );
        assert_eq!(
            network_security(&manager),
            expected(&table_a()),
            "{}",
            shape.id
        );

        put(&path, with_block_list(shape.value.clone(), shape.suffix));
        manager.reload();

        assert_eq!(
            network_security(&manager),
            expected(&table_a()),
            "{}",
            shape.id
        );
        assert_eq!(
            Value::Object(manager.get_section("network_security")),
            expected(&table_a()),
            "{}",
            shape.id
        );
    }
}

#[test]
fn the_log_says_that_the_previous_configuration_is_kept() {
    for shape in toml_shapes() {
        let dir = temp_dir();
        let (path, manager) = manager_for(
            dir.path(),
            shape.suffix,
            file_text(&table_a(), shape.suffix),
        );
        manager.get_network_security_config();
        put(&path, with_block_list(shape.value.clone(), shape.suffix));

        let (_, lines) = capture(|| {
            manager.reload();
            manager.get_network_security_config()
        });

        let said = said_by_the_reader(&lines);
        assert_eq!(said.len(), 1, "{}: {lines:#?}", shape.id);
        assert_eq!(
            said[0].message,
            kept_line(&path, &list_tail(&shape.problem)),
            "{}",
            shape.id
        );
        assert!(!said[0].has_trace(), "{}", shape.id);
    }
}

#[test]
fn the_configuration_follows_the_latest_good_file() {
    let dir = temp_dir();
    let (path, manager) = manager_for(dir.path(), ".toml", file_text(&table_a(), ".toml"));
    assert_eq!(network_security(&manager), expected(&table_a()));
    let mut seen = Vec::new();

    let steps: Vec<Vec<u8>> = vec![
        with_block_list(json!("10.9.9.9"), ".toml").into_bytes(),
        file_text(&table_b(), ".toml").into_bytes(),
        with_block_list(json!(["10.9.9.9", "10.9.9.999"]), ".toml").into_bytes(),
        KEY_TWICE.as_bytes().to_vec(),
        file_text(&table_a(), ".toml").into_bytes(),
        string_section().into_bytes(),
    ];
    for content in steps {
        put(&path, content);
        manager.reload();
        seen.push(network_security(&manager));
    }

    assert_eq!(
        seen,
        vec![
            expected(&table_a()),
            expected(&table_b()),
            expected(&table_b()),
            expected(&table_b()),
            expected(&table_a()),
            expected(&table_a()),
        ]
    );
}

#[test]
fn a_manager_that_never_read_the_section_has_nothing_to_keep() {
    let dir = temp_dir();
    let (path, manager) = manager_for(dir.path(), ".toml", file_text(&table_a(), ".toml"));

    put(&path, with_block_list(json!("10.9.9.9"), ".toml"));
    manager.reload();

    assert_eq!(network_security(&manager), fail_closed());
}

// ---- D. Saving -----------------------------------------------------------------------------------

#[test]
fn a_save_replaces_the_list_and_keeps_the_other_sections() {
    for shape in toml_shapes() {
        let dir = temp_dir();
        let (path, manager) = manager_for(
            dir.path(),
            shape.suffix,
            with_block_list(shape.value.clone(), shape.suffix),
        );

        manager
            .set_network_security_config(&table_a(), true, true)
            .expect("the save");

        assert_eq!(
            network_security(&manager),
            expected(&table_a()),
            "{}",
            shape.id
        );
        let reopened = open(&path);
        assert_eq!(
            network_security(&reopened),
            expected(&table_a()),
            "{}",
            shape.id
        );
        assert_eq!(reopened.get_section("web_ui")["port"], PORT, "{}", shape.id);
    }
}

#[test]
fn an_update_starts_from_what_is_in_force() {
    let dir = temp_dir();
    let (path, manager) = manager_for(
        dir.path(),
        ".toml",
        with_block_list(json!("10.9.9.9"), ".toml"),
    );

    let updates = json!({"blocked_ips": ["1.2.3.4"]});
    manager
        .update_network_security_config(updates.as_object().expect("a table"), true, true)
        .expect("the update");

    let mut want = fail_closed();
    want["blocked_ips"] = json!(["1.2.3.4"]);
    assert_eq!(network_security(&manager), want);
    assert_eq!(network_security(&open(&path)), want);
}

#[test]
fn an_update_over_a_running_configuration_keeps_it() {
    let dir = temp_dir();
    let (path, manager) = manager_for(dir.path(), ".toml", file_text(&table_a(), ".toml"));
    manager.get_network_security_config();
    put(&path, with_block_list(json!("10.9.9.9"), ".toml"));
    manager.reload();

    let updates = json!({"trusted_proxy_hops": 5});
    manager
        .update_network_security_config(updates.as_object().expect("a table"), true, true)
        .expect("the update");

    let mut want = expected(&table_a());
    want["trusted_proxy_hops"] = json!(5);
    assert_eq!(network_security(&manager), want);
    assert_eq!(network_security(&open(&path)), want);
}

// ---- E. A model that remembers only the latest good configuration --------------------------------

/// A small generator, so that every run walks the same sequences.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, count: usize) -> usize {
        let count = u64::try_from(count).expect("a count fits");
        usize::try_from(self.next() % count).expect("an index fits")
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }
}

/// What the file holds, as the model sees it.
enum FileState {
    Good(Value),
    NoSection,
    Broken,
}

#[test]
fn random_sequences_end_on_the_latest_good_configuration() {
    let good_tables = [table_a(), table_b(), table_c()];
    let bad_block_lists: Vec<Vec<u8>> = unusable()
        .into_iter()
        .map(|item| with_block_list(item.value, ".toml").into_bytes())
        .collect();
    let not_tables: Vec<Vec<u8>> = vec![
        string_section().into_bytes(),
        not_a_table_toml("network_security = 5").into_bytes(),
        not_a_table_toml("network_security = 1.5").into_bytes(),
        not_a_table_toml("network_security = true").into_bytes(),
        not_a_table_toml("network_security = 2026-10-28T10:00:00").into_bytes(),
        not_a_table_toml("network_security = [1, 2]").into_bytes(),
        not_a_table_toml("network_security = []").into_bytes(),
        array_of_tables_section().into_bytes(),
    ];
    let unreadable: Vec<Vec<u8>> = vec![
        HEADER_NEVER_CLOSED.to_vec(),
        ARRAY_NEVER_CLOSED.to_vec(),
        KEY_TWICE.as_bytes().to_vec(),
        NOT_UTF8.to_vec(),
    ];
    let no_section: Vec<Vec<u8>> = vec![
        other_sections_toml().into_bytes(),
        Vec::new(),
        b"# nothing here\n".to_vec(),
    ];
    let kinds = [
        "good",
        "good",
        "bad block list",
        "bad block list",
        "bad block list",
        "not a table",
        "unreadable",
        "no section",
        "restart",
    ];
    let dir = temp_dir();
    let mut checks: BTreeMap<&str, usize> = BTreeMap::new();

    for seed in 0..24_u64 {
        let mut rng = Rng(seed);
        let path = dir.path().join(format!("seed{seed}.toml"));
        let table = rng.pick(&good_tables).clone();
        put(&path, file_text(&table, ".toml"));
        let mut file_state = FileState::Good(table);
        let mut manager = open(&path);
        let mut in_force: Option<Value> = None;

        for step in 0..100 {
            let kind = *rng.pick(&kinds);
            if kind == "restart" {
                manager = open(&path);
                in_force = None;
                *checks.entry("restart").or_default() += 1;
            } else {
                match kind {
                    "good" => {
                        let table = rng.pick(&good_tables).clone();
                        put(&path, file_text(&table, ".toml"));
                        file_state = FileState::Good(table);
                    }
                    "no section" => {
                        put(&path, rng.pick(&no_section));
                        file_state = FileState::NoSection;
                    }
                    "bad block list" => {
                        put(&path, rng.pick(&bad_block_lists));
                        file_state = FileState::Broken;
                    }
                    "not a table" => {
                        put(&path, rng.pick(&not_tables));
                        file_state = FileState::Broken;
                    }
                    _ => {
                        put(&path, rng.pick(&unreadable));
                        file_state = FileState::Broken;
                    }
                }
                manager.reload();
            }

            let want = match &file_state {
                FileState::Good(table) => expected(table),
                FileState::NoSection => defaults(),
                FileState::Broken => {
                    let key = if in_force.is_some() {
                        "broken, a configuration in force"
                    } else {
                        "broken, nothing in force"
                    };
                    *checks.entry(key).or_default() += 1;
                    if kind == "bad block list" {
                        *checks.entry("bad block list").or_default() += 1;
                    }
                    in_force.clone().unwrap_or_else(fail_closed)
                }
            };

            let got = network_security(&manager);

            assert_eq!(got, want, "seed {seed}, step {step}, {kind}");
            if !matches!(file_state, FileState::Broken) {
                in_force = Some(got);
            }
        }
    }

    let count = |key: &str| checks.get(key).copied().unwrap_or(0);
    assert!(
        count("broken, a configuration in force") >= 600,
        "{checks:?}"
    );
    assert!(count("broken, nothing in force") >= 150, "{checks:?}");
    assert!(count("bad block list") >= 600, "{checks:?}");
    assert!(count("restart") >= 200, "{checks:?}");
}

// ---- F. The Web UI reads the section from the same reader ----------------------------------------

#[test]
fn a_fresh_web_ui_with_an_unusable_list_lets_only_this_machine_in() {
    for shape in toml_shapes() {
        let dir = temp_dir();
        let path = dir.path().join("config.toml");
        put(&path, with_block_list(shape.value.clone(), ".toml"));

        let handle = ConfigHandle::open(&path.to_string_lossy());

        assert_eq!(
            handle.snapshot().network_security.bind_interface,
            "127.0.0.1",
            "{}",
            shape.id
        );
        assert_eq!(statuses(&handle), status_loopback_only(), "{}", shape.id);
    }
}

#[test]
fn a_good_list_still_blocks_its_address() {
    let dir = temp_dir();
    let path = dir.path().join("config.toml");
    put(&path, with_block_list(json!(["10.9.9.9"]), ".toml"));

    let handle = ConfigHandle::open(&path.to_string_lossy());

    assert_eq!(statuses(&handle), status_b());
}

#[test]
fn a_running_web_ui_keeps_enforcing_the_latest_good_configuration() {
    let dir = temp_dir();
    let path = dir.path().join("config.toml");
    put(&path, file_text(&table_a(), ".toml"));
    let handle = ConfigHandle::open(&path.to_string_lossy());
    let mut seen = vec![statuses(&handle)];

    let steps = [
        with_block_list(json!("10.9.9.9"), ".toml"),
        file_text(&table_b(), ".toml"),
        with_block_list(json!(["10.9.9.999"]), ".toml"),
        file_text(&table_a(), ".toml"),
    ];
    for content in steps {
        put(&path, content);
        handle.reload();
        seen.push(statuses(&handle));
    }

    assert_eq!(
        seen,
        vec![
            status_a(), // the start
            status_a(), // the list is a string: A stays
            status_b(), // another good file: at once
            status_b(), // the list has a typo: B stays and 10.9.9.9 stays blocked
            status_a(), // fixed: back to A
        ]
    );
}

// ---- G. The judgement of the list ----------------------------------------------------------------

#[test]
fn a_list_that_can_be_enforced_is_no_problem() {
    let values = [
        Value::Null,
        json!([]),
        json!(["10.9.9.9"]),
        json!([" 10.9.9.9 ", ""]),
        json!(["", "   ", "\t"]),
        json!(["::ffff:10.9.9.9"]),
        json!(["10.9.9.5/24"]),
        json!(["10.9.9.9", "10.9.9.9"]),
        json!(["2001:db8::/32", "::1"]),
    ];
    for value in values {
        assert_eq!(blocked_ips_problem(&value), None, "{value}");
    }
}

#[test]
fn the_problem_is_described_with_types_and_positions() {
    for item in unusable() {
        assert_eq!(
            blocked_ips_problem(&item.value),
            Some(item.problem),
            "{}",
            item.name
        );
    }
}

#[test]
fn up_to_five_positions_are_listed_and_then_a_count() {
    let mut five = vec![json!("x"); 5];
    five.push(json!("10.0.0.1"));
    let mut seven = vec![json!("x"); 7];
    seven.push(json!("10.0.0.1"));

    assert_eq!(
        blocked_ips_problem(&Value::Array(five)).as_deref(),
        Some("第 1、2、3、4、5 项不是 IP 地址或网段（名单共 6 项）")
    );
    assert_eq!(
        blocked_ips_problem(&Value::Array(seven)).as_deref(),
        Some("第 1、2、3、4、5 项等共 7 项不是 IP 地址或网段（名单共 8 项）")
    );
}

#[test]
fn the_positions_count_from_one_in_the_list_as_written() {
    // A blank entry and a duplicate also take a place: the number that the user counts in the file.
    let list = json!(["10.0.0.1", "", "10.0.0.1", "bad", "  ", "worse"]);

    assert_eq!(
        blocked_ips_problem(&list).as_deref(),
        Some("第 4、6 项不是 IP 地址或网段（名单共 6 项）")
    );
}

#[test]
fn the_description_never_contains_what_was_written() {
    let values = [
        json!(SECRET),
        json!([SECRET]),
        json!(["10.9.9.9", SECRET]),
        json!([{"token": SECRET}]),
        json!({"k": SECRET}),
    ];
    for value in values {
        let problem = blocked_ips_problem(&value).expect("a problem");

        assert!(!problem.contains(SECRET), "{problem}");
    }
}

#[test]
fn the_unusable_entries_are_the_ones_the_normaliser_drops() {
    let pool = [
        json!("10.0.0.1"),
        json!(" 10.0.0.2 "),
        json!(""),
        json!("   "),
        json!("::ffff:10.0.0.3"),
        json!("10.0.0.0/8"),
        json!("10.0.0.5/24"),
        json!("nope"),
        json!("10.0.0.999"),
        json!("10.0.0.1/33"),
        json!(7),
        Value::Null,
        json!(true),
        json!(["10.0.0.1"]),
        json!({"ip": "10.0.0.1"}),
    ];
    // Blank text is skipped without a word, so it is not an entry that cannot be read.
    let dropped = |item: &Value| -> bool {
        if item.as_str().is_some_and(|text| text.trim().is_empty()) {
            return false;
        }
        normalize_ip_entries(std::slice::from_ref(item), "x").is_empty()
    };
    let mut rng = Rng(920);

    for _ in 0..300 {
        let length = rng.below(9);
        let items: Vec<Value> = (0..length).map(|_| rng.pick(&pool).clone()).collect();

        let want: Vec<usize> = items
            .iter()
            .enumerate()
            .filter(|(_, item)| dropped(item))
            .map(|(index, _)| index)
            .collect();

        assert_eq!(unusable_ip_entries(&items), want, "{items:?}");
    }
}

// ---- I. The earlier rule is still the first check ------------------------------------------------

#[test]
fn a_section_that_is_not_a_table_is_reported_as_such_and_not_as_a_list_problem() {
    let cases = [
        ("a string", string_section(), "str"),
        (
            "an integer",
            not_a_table_toml("network_security = 5"),
            "int",
        ),
        (
            "a float",
            not_a_table_toml("network_security = 1.5"),
            "float",
        ),
        (
            "a boolean",
            not_a_table_toml("network_security = true"),
            "bool",
        ),
        (
            "an array",
            not_a_table_toml("network_security = [1, 2]"),
            "list",
        ),
        ("an array of tables", array_of_tables_section(), "list"),
    ];
    for (name, content, type_name) in cases {
        let dir = temp_dir();
        let (path, manager) = manager_for(dir.path(), ".toml", content);

        let (got, lines) = capture(|| network_security(&manager));

        assert_eq!(got, fail_closed(), "{name}");
        let said = said_by_the_reader(&lines);
        assert_eq!(said.len(), 1, "{name}: {lines:#?}");
        assert_eq!(
            said[0].message,
            closed_line(&path, &not_a_table_tail(type_name)),
            "{name}"
        );
        assert!(!said[0].message.contains("blocked_ips"), "{name}");
        assert!(!said[0].has_trace(), "{name}");
    }
}
