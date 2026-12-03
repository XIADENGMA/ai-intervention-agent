//! The Web UI listens on this computer only, unless a file or a variable says otherwise.
//!
//! This is the Rust side of `test_bind_interface_defaults_to_loopback_r918.py`. The test groups
//! follow the letters of that file. A is the one default. B reads the file. C is the address that
//! the MCP process picks for the Web UI. D is what mDNS and the Bark link do with the default.
//! F starts the real binary and connects to it from the loopback address and from a LAN address.
//!
//! The documentation checks of group E and the two checks of Python source (no other module spells
//! the wildcard as a value, and every entry point takes its default from one constant) test text,
//! not behavior. They have no Rust form.

use std::fs::{self, File};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use ai_intervention_agent::cli::{Cli, Command as CliCommand};
use ai_intervention_agent::config::model::NetworkSecurityConfig;
use ai_intervention_agent::config::network::{self as net, DEFAULT_BIND_INTERFACE};
use ai_intervention_agent::config::paths::DEFAULT_CONFIG_TEMPLATE;
use ai_intervention_agent::config::{ConfigHandle, ConfigManager, netsec, sections};
use ai_intervention_agent::mcp::settings::WebUiSettings;
use ai_intervention_agent::service::mdns::utils::mdns_enabled;
use ai_intervention_agent::service::spawn::WebUiCommand;
use ai_intervention_agent::web::system_host::base_url::{Sections, resolve_external_base_url};
use clap::Parser;
use serde_json::{Map, Value, json};
use tempfile::TempDir;
use toml_edit::DocumentMut;

const LOOPBACK: &str = "127.0.0.1";
const WILDCARD: &str = "0.0.0.0";
const ENV_HOST: &str = "AI_INTERVENTION_AGENT_WEB_UI_HOST";
const ENV_PORT: &str = "AI_INTERVENTION_AGENT_WEB_UI_PORT";

/// The `[network_security]` that a config nobody wrote to gets. Only the listen address moved.
fn default_section() -> Value {
    json!({
        "bind_interface": LOOPBACK,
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

/// Seven ways to leave the listen address unset.
const NOT_SET: [(&str, Option<&str>); 7] = [
    ("no file", None),
    ("empty file", Some("")),
    ("only a comment", Some("# nothing here\n")),
    (
        "no [network_security] at all",
        Some("[web_ui]\nport = 18918\n"),
    ),
    ("an empty [network_security]", Some("[network_security]\n")),
    (
        "the section without the key",
        Some("[network_security]\nblocked_ips = [\"203.0.113.7\"]\n"),
    ),
    (
        "other keys written, this one not",
        Some(
            "[network_security]\nallowed_networks = [\"10.0.0.0/8\"]\n\
             trusted_hosts = [\"a.example\"]\n",
        ),
    ),
];

/// Seven values that are no listen address.
const NOT_AN_ADDRESS: [(&str, &str); 7] = [
    ("empty string", "bind_interface = \"\""),
    ("blanks", "bind_interface = \"   \""),
    ("a word", "bind_interface = \"not-an-address\""),
    ("an impossible address", "bind_interface = \"300.1.1.1\""),
    ("an integer", "bind_interface = 5"),
    ("a boolean", "bind_interface = true"),
    ("a list", "bind_interface = [\"0.0.0.0\"]"),
];

/// Seven addresses that a person may write, and that are kept.
const WRITTEN: [&str; 7] = [
    "0.0.0.0",
    "192.168.1.5",
    "10.1.2.3",
    "::",
    "::1",
    "localhost",
    "127.0.0.1",
];

/// A config file with `text` in a new directory. `None` writes no file.
fn config_file(dir: &TempDir, text: Option<&str>) -> PathBuf {
    let path = dir.path().join("config.toml");
    if let Some(text) = text {
        fs::write(&path, text).expect("write the config");
    }
    path
}

fn new_dir() -> TempDir {
    tempfile::Builder::new()
        .prefix("aiia-bind-")
        .tempdir()
        .expect("temp dir")
}

fn manager_of(dir: &TempDir, text: Option<&str>) -> ConfigManager {
    ConfigManager::open(&config_file(dir, text).to_string_lossy())
}

fn text_of(section: &Map<String, Value>, key: &str) -> Value {
    section.get(key).cloned().unwrap_or(Value::Null)
}

// ---- A. one default, one home -----------------------------------------------------------------

#[test]
fn the_default_is_this_computer_only() {
    assert_eq!(DEFAULT_BIND_INTERFACE, LOOPBACK);
}

#[test]
fn the_section_model_carries_it() {
    assert_eq!(NetworkSecurityConfig::default().bind_interface, LOOPBACK);
}

#[test]
fn the_default_config_comes_from_the_model() {
    let defaults = sections::default_config();
    assert_eq!(defaults["network_security"], default_section());
    // The typed section and the map that the manager hands out say the same.
    let typed = NetworkSecurityConfig::default();
    assert_eq!(
        json!(typed.bind_interface),
        defaults["network_security"]["bind_interface"]
    );
}

#[test]
fn the_web_ui_validator_falls_back_to_it() {
    for input in [json!({}), Value::Null, json!({"blocked_ips": []})] {
        assert_eq!(
            net::validate_network_security_config(&input)["bind_interface"],
            json!(LOOPBACK),
            "input {input}"
        );
    }
}

#[test]
fn the_manager_falls_back_to_it() {
    assert_eq!(
        netsec::validate_network_security(&json!({}))["bind_interface"],
        json!(LOOPBACK)
    );
}

#[test]
fn the_template_ships_it() {
    let shipped: DocumentMut = DEFAULT_CONFIG_TEMPLATE
        .parse()
        .expect("the template is TOML");
    assert_eq!(
        shipped["network_security"]["bind_interface"].as_str(),
        Some(LOOPBACK)
    );
}

#[test]
fn the_web_command_defaults_to_the_loopback_address() {
    // The one entry point of the Web UI is the `web` subcommand. Python had three default
    // values to keep in step: the constructor, the function and the command line.
    let cli = Cli::try_parse_from(["ai-intervention-agent", "web"]).expect("web parses");
    let Some(CliCommand::Web(args)) = cli.command else {
        panic!("web is a subcommand");
    };
    assert_eq!(args.host, LOOPBACK);
    let cli = Cli::try_parse_from(["ai-intervention-agent", "web", "--host", WILDCARD])
        .expect("web --host parses");
    let Some(CliCommand::Web(args)) = cli.command else {
        panic!("web is a subcommand");
    };
    assert_eq!(args.host, WILDCARD);
}

// ---- B. reading the configuration -------------------------------------------------------------

/// What the manager says for `bind_interface`, from both of its readers.
fn read_bind(manager: &ConfigManager) -> (Value, Value) {
    (
        text_of(&manager.get_network_security_config(), "bind_interface"),
        text_of(&manager.get_section("network_security"), "bind_interface"),
    )
}

#[test]
fn not_set_means_this_computer_only() {
    for (name, text) in NOT_SET {
        let dir = new_dir();
        let (config, section) = read_bind(&manager_of(&dir, text));
        assert_eq!(
            config,
            json!(LOOPBACK),
            "{name}: get_network_security_config"
        );
        assert_eq!(section, json!(LOOPBACK), "{name}: get_section");
    }
}

#[test]
fn a_value_that_is_not_an_address_means_this_computer_only() {
    for (name, line) in NOT_AN_ADDRESS {
        let dir = new_dir();
        let text = format!("[network_security]\n{line}\n");
        let (config, _) = read_bind(&manager_of(&dir, Some(&text)));
        assert_eq!(config, json!(LOOPBACK), "{name}");
    }
}

#[test]
fn an_address_that_is_written_is_kept() {
    for address in WRITTEN {
        let dir = new_dir();
        let text = format!("[network_security]\nbind_interface = \"{address}\"\n");
        let (config, section) = read_bind(&manager_of(&dir, Some(&text)));
        assert_eq!(config, json!(address), "get_network_security_config");
        assert_eq!(section, json!(address), "get_section");
    }
}

#[test]
fn only_the_listen_address_changed() {
    let dir = new_dir();
    let manager = manager_of(&dir, Some("[web_ui]\nport = 18918\n"));
    let mut section = manager.get_network_security_config();
    section.remove("bind_interface");
    let mut expected = default_section().as_object().cloned().unwrap_or_default();
    expected.remove("bind_interface");
    assert_eq!(section, expected);
}

#[test]
fn a_fresh_install_writes_the_loopback_address_into_the_file() {
    let dir = new_dir();
    let path = config_file(&dir, None);
    assert!(!path.exists());

    let manager = ConfigManager::open(&path.to_string_lossy());

    let written: DocumentMut = fs::read_to_string(&path)
        .expect("the manager wrote a file")
        .parse()
        .expect("the file is TOML");
    assert_eq!(
        written["network_security"]["bind_interface"].as_str(),
        Some(LOOPBACK)
    );
    assert_eq!(read_bind(&manager).0, json!(LOOPBACK));
}

#[test]
fn a_file_from_an_earlier_version_keeps_what_it_says() {
    let old = DEFAULT_CONFIG_TEMPLATE.replace(
        &format!("bind_interface = \"{LOOPBACK}\""),
        &format!("bind_interface = \"{WILDCARD}\""),
    );
    assert!(old.contains(&format!("bind_interface = \"{WILDCARD}\"")));
    let dir = new_dir();
    assert_eq!(read_bind(&manager_of(&dir, Some(&old))).0, json!(WILDCARD));
}

// ---- C. where the MCP process starts the Web UI -----------------------------------------------

/// The settings that the MCP process builds for `text`, with `host` as the value of the variable.
fn started_on(text: Option<&str>, host: Option<&str>) -> String {
    let dir = new_dir();
    let handle = ConfigHandle::open(&config_file(&dir, text).to_string_lossy());
    let env = |name: &str| {
        (name == ENV_HOST)
            .then(|| host.map(str::to_owned))
            .flatten()
    };
    let (settings, _) = WebUiSettings::from_config(&handle.snapshot(), &env).expect("settings");
    settings.host
}

#[test]
fn not_set_means_loopback_for_the_mcp_process() {
    for (name, text) in NOT_SET {
        assert_eq!(started_on(text, None), LOOPBACK, "{name}");
    }
}

#[test]
fn the_file_wins_over_the_default() {
    let text = format!("[network_security]\nbind_interface = \"{WILDCARD}\"\n");
    assert_eq!(started_on(Some(&text), None), WILDCARD);
}

#[test]
fn the_env_var_wins_over_both() {
    assert_eq!(started_on(None, Some(WILDCARD)), WILDCARD);
    let text = format!("[network_security]\nbind_interface = \"{WILDCARD}\"\n");
    assert_eq!(started_on(Some(&text), Some(LOOPBACK)), LOOPBACK);
}

// ---- D. mDNS and the Bark link follow the default ---------------------------------------------

#[test]
fn mdns_auto_does_not_publish_on_the_default_address() {
    assert!(!mdns_enabled(&json!("auto"), DEFAULT_BIND_INTERFACE));
}

#[test]
fn mdns_auto_publishes_on_a_lan_address() {
    for host in [WILDCARD, "192.168.1.5"] {
        assert!(mdns_enabled(&json!("auto"), host), "{host}");
    }
}

/// The address that a Bark click link carries (`for_external_use`: an empty text for a loopback
/// address, since a phone cannot use it).
fn external_base_url(text: Option<&str>) -> String {
    let dir = new_dir();
    let manager = manager_of(&dir, text);
    let (web_ui, mdns, network_security) = (
        manager.get_section("web_ui"),
        manager.get_section("mdns"),
        manager.get_section("network_security"),
    );
    resolve_external_base_url(
        None,
        &Sections {
            web_ui: &web_ui,
            mdns: &mdns,
            network_security: &network_security,
        },
        true,
    )
}

#[test]
fn not_set_means_no_address_for_a_phone() {
    for (name, text) in NOT_SET {
        assert_eq!(external_base_url(text), "", "{name}");
    }
}

#[test]
fn a_written_address_brings_the_link_back() {
    for (name, address, port_section, expected) in [
        ("all interfaces", WILDCARD, "", "http://ai.local:8080"),
        ("a LAN address", "192.168.1.5", "", "http://ai.local:8080"),
        (
            "another port",
            WILDCARD,
            "[web_ui]\nport = 18918\n",
            "http://ai.local:18918",
        ),
    ] {
        let text = format!("{port_section}[network_security]\nbind_interface = \"{address}\"\n");
        assert_eq!(external_base_url(Some(&text)), expected, "{name}");
    }
}

#[test]
fn external_base_url_brings_the_link_back() {
    let text = "[web_ui]\nexternal_base_url = \"https://agent.example.test\"\n";
    assert_eq!(external_base_url(Some(text)), "https://agent.example.test");
}

// ---- F. real processes ------------------------------------------------------------------------

/// A non-loopback IPv4 address of this computer: the one the routing table picks for an address
/// that nobody owns. Nothing is sent. `None` when the computer has no such address.
fn lan_address() -> Option<IpAddr> {
    let probe = UdpSocket::bind("0.0.0.0:0").ok()?;
    probe.connect("192.0.2.1:9").ok()?;
    let address = probe.local_addr().ok()?.ip();
    (!address.is_loopback() && !address.is_unspecified()).then_some(address)
}

fn free_port() -> u16 {
    TcpListener::bind((LOOPBACK, 0))
        .and_then(|probe| probe.local_addr())
        .map(|addr| addr.port())
        .expect("a free port")
}

fn accepts(address: IpAddr, port: u16) -> bool {
    TcpStream::connect_timeout(&SocketAddr::new(address, port), Duration::from_secs(3)).is_ok()
}

/// A Web UI process of this binary. It ends with the guard.
struct WebUi {
    child: Child,
    log: PathBuf,
}

impl Drop for WebUi {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl WebUi {
    /// `web` with `flags`, on a clean environment and the configuration file `config`. The
    /// process lives in `dir`, so that nothing lands in the real home directory.
    fn start(dir: &Path, config: &Path, flags: &[String]) -> Self {
        for sub in ["home", "tmp"] {
            fs::create_dir_all(dir.join(sub)).expect("state subdirectory");
        }
        let log = dir.join("web_ui.log");
        let out = File::create(&log).expect("log file");
        let child = Command::new(env!("CARGO_BIN_EXE_ai-intervention-agent"))
            .env_clear()
            .env("PATH", std::env::var("PATH").unwrap_or_default())
            .env("HOME", dir.join("home"))
            .env("TMPDIR", dir.join("tmp"))
            .env("NO_COLOR", "1")
            .env("AI_INTERVENTION_AGENT_CONFIG_FILE", config)
            .current_dir(dir)
            .arg("web")
            .args(flags)
            .stdin(Stdio::null())
            .stdout(Stdio::from(out.try_clone().expect("log handle")))
            .stderr(Stdio::from(out))
            .spawn()
            .expect("spawn the Web UI");
        Self { child, log }
    }

    /// Wait until the loopback address takes connections. A process that ended says why.
    fn wait_for_loopback(&mut self, port: u16) {
        let deadline = Instant::now() + Duration::from_secs(60);
        let loopback = IpAddr::from([127, 0, 0, 1]);
        while !accepts(loopback, port) {
            if let Ok(Some(status)) = self.child.try_wait() {
                panic!("the Web UI ended with {status}\n{}", self.log_text());
            }
            assert!(
                Instant::now() < deadline,
                "the Web UI did not start\n{}",
                self.log_text()
            );
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    fn log_text(&self) -> String {
        fs::read_to_string(&self.log).unwrap_or_default()
    }
}

/// The flags that the MCP process gives the Web UI for `text`, with the port of the test. The
/// MCP process also passes `--exit-when-unused`. That flag ends a Web UI that no MCP process
/// holds a lease on, which this test does not start, so it is left out.
fn flags_of_the_start_path(dir: &TempDir, text: Option<&str>, port: u16) -> (PathBuf, Vec<String>) {
    let text = text.map(|text| text.replace("PORT", &port.to_string()));
    let path = config_file(dir, text.as_deref());
    let handle = ConfigHandle::open(&path.to_string_lossy());
    let env = |name: &str| (name == ENV_PORT).then(|| port.to_string());
    let (settings, _) = WebUiSettings::from_config(&handle.snapshot(), &env).expect("settings");
    let flags = WebUiCommand::flags(&settings)
        .into_iter()
        .map(|flag| flag.to_string_lossy().into_owned())
        .filter(|flag| flag != "--exit-when-unused")
        .collect();
    (path, flags)
}

const QUIET_MDNS: &str = "[mdns]\nenabled = false\n";

#[test]
fn the_command_line_without_host_listens_on_this_computer_only() {
    let Some(lan) = lan_address() else {
        eprintln!("skipped: this computer has no address besides loopback");
        return;
    };
    let dir = new_dir();
    let config = config_file(&dir, Some(QUIET_MDNS));
    let port = free_port();
    let mut web = WebUi::start(
        dir.path(),
        &config,
        &[
            "--prompt".into(),
            "x".into(),
            "--port".into(),
            port.to_string(),
        ],
    );
    web.wait_for_loopback(port);
    assert!(!accepts(lan, port), "reachable on {lan}");
}

#[test]
fn the_mcp_process_start_path_listens_on_this_computer_only() {
    let Some(lan) = lan_address() else {
        eprintln!("skipped: this computer has no address besides loopback");
        return;
    };
    for (name, text) in [
        ("fresh install: no file", None),
        (
            "a file without the key",
            Some(format!("[web_ui]\nport = PORT\n\n{QUIET_MDNS}")),
        ),
    ] {
        let dir = new_dir();
        let port = free_port();
        let (config, flags) = flags_of_the_start_path(&dir, text.as_deref(), port);
        let host = flags
            .iter()
            .position(|flag| flag == "--host")
            .and_then(|at| flags.get(at + 1))
            .cloned();
        assert_eq!(host.as_deref(), Some(LOOPBACK), "{name}: the host flag");
        let mut web = WebUi::start(dir.path(), &config, &flags);
        web.wait_for_loopback(port);
        assert!(!accepts(lan, port), "{name}: reachable on {lan}");
    }
}

#[test]
fn control_a_written_wildcard_is_reachable_from_the_lan_address() {
    let Some(lan) = lan_address() else {
        eprintln!("skipped: this computer has no address besides loopback");
        return;
    };
    let dir = new_dir();
    let port = free_port();
    let text = format!(
        "[web_ui]\nport = PORT\n\n{QUIET_MDNS}\n[network_security]\nbind_interface = \"{WILDCARD}\"\n"
    );
    let (config, flags) = flags_of_the_start_path(&dir, Some(&text), port);
    let mut web = WebUi::start(dir.path(), &config, &flags);
    web.wait_for_loopback(port);
    assert!(accepts(lan, port), "not reachable on {lan}");
}
