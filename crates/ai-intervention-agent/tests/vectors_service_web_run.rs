//! `contract/vectors/service_web_run.json`: how the Web UI process starts and ends.
//!
//! The recorder ran Python over the same inputs: the SSH and WSL probe, the `__main__` block of
//! `web_ui.py`, the default countdown that a config file gives, the debounce of the
//! `config_changed` event, and the text of a port that is in use.

use std::fs;
use std::path::Path;
use std::sync::Arc;

use ai_intervention_agent::cli::{Cli, Command};
use ai_intervention_agent::clock::Clock;
use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::config::env::MapEnv;
use ai_intervention_agent::config::paths::{PathContext, Platform};
use ai_intervention_agent::config::timers::ManualTimers;
use ai_intervention_agent::config::{ConfigHandle, ConfigManager};
use ai_intervention_agent::web::config_sync::{
    ChangedEvent, default_auto_resubmit_timeout, default_timeout_of,
};
use ai_intervention_agent::web::remote_environment::{
    RemoteEnvironment, detect_remote_environment,
};
use ai_intervention_agent::web::run::{
    Plan, bind_failure_lines, listen, print_text, ready_prints, start_prints, summary_prints,
    write_output_file,
};
use ai_intervention_agent::web::single_task::SingleTask;
use ai_intervention_agent::web::sse::bus::EventBus;
use aiia_contract::vectors::{self, Replay};
use clap::Parser;
use serde_json::{Map, Value, json};

fn load() -> Value {
    vectors::load("service_web_run").expect("load the service_web_run vectors")
}

fn list<'a>(data: &'a Value, key: &str) -> &'a [Value] {
    data[key].as_array().expect("a list of cases")
}

fn environment(found: &RemoteEnvironment) -> Value {
    json!({
        "is_ssh": found.is_ssh,
        "is_wsl": found.is_wsl,
        "ssh_source": found.ssh_source,
        "wsl_source": found.wsl_source,
    })
}

/// The recorder wrote `{PROC}` where Python named its temp file.
fn with_proc_path(want: &Value, proc: &Path) -> Value {
    let mut want = want.clone();
    for key in ["ssh_source", "wsl_source"] {
        if want[key] == "{PROC}" {
            want[key] = json!(proc.to_string_lossy());
        }
    }
    want
}

#[test]
fn the_probe_for_ssh_and_wsl_answers_as_python_does() {
    let data = load();
    let mut replay = Replay::new();
    for case in list(&data, "remote") {
        let input = &case["input"];
        let dir = tempfile::tempdir().expect("temp dir");
        let proc = dir.path().join("version");
        match &input["proc"] {
            Value::Null => {}
            proc_case if proc_case["dir"].as_bool() == Some(true) => {
                fs::create_dir(&proc).expect("make the directory");
            }
            proc_case => {
                let bytes = hex_bytes(proc_case["hex"].as_str().expect("hex text"));
                fs::write(&proc, bytes).expect("write the kernel text");
            }
        }
        let pairs: Vec<(String, String)> = input["env"]
            .as_object()
            .expect("an environment")
            .iter()
            .map(|(name, value)| (name.clone(), value.as_str().expect("text").to_owned()))
            .collect();
        let env = MapEnv(pairs.into_iter().collect());

        let got = environment(&detect_remote_environment(&env, &proc));
        replay.check(
            "detect_remote_environment",
            input,
            &got,
            &with_proc_path(&case["output"], &proc),
        );
    }
    replay.finish("service_web_run remote");
}

fn hex_bytes(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&text[at..at + 2], 16).expect("two hex digits"))
        .collect()
}

#[test]
fn the_default_countdown_of_a_config_file_is_the_one_python_reads() {
    let data = load();
    let mut replay = Replay::new();
    for case in list(&data, "timeouts") {
        let text = case["input"].as_str().expect("config text");
        let dir = tempfile::tempdir().expect("temp dir");
        let file = dir.path().join("config.toml");
        fs::write(&file, text).expect("write the config");
        let env = MapEnv::default();
        let ctx = PathContext {
            platform: Platform::current(),
            env: &env,
            cwd: std::env::current_dir().ok(),
            exe: std::env::current_exe().ok(),
        };
        let manager = ConfigManager::open_in(
            &file.to_string_lossy(),
            &ctx,
            Arc::new(ManualClock::new(1_800_000_000.0)),
            Arc::new(ManualTimers::new()),
        );
        let handle = ConfigHandle::with_manager(manager.clone());

        let got = json!(default_auto_resubmit_timeout(&handle));
        manager.shutdown();
        replay.check(
            "_get_default_auto_resubmit_timeout_from_config",
            &case["input"],
            &got,
            &case["output"],
        );
    }
    replay.finish("service_web_run timeouts");
}

#[test]
fn the_countdown_of_a_table_made_by_hand_is_the_one_python_reads() {
    let data = load();
    let mut replay = Replay::new();
    for case in list(&data, "sections") {
        let section = case["input"].as_object().expect("a table");
        replay.check(
            "_get_default_auto_resubmit_timeout_from_config",
            &case["input"],
            &json!(default_timeout_of(section)),
            &case["output"],
        );
    }
    replay.finish("service_web_run sections");
}

#[test]
fn the_config_changed_event_is_debounced_as_python_does() {
    let data = load();
    let mut replay = Replay::new();
    for case in list(&data, "changes") {
        let clock = Arc::new(ManualClock::new(1_800_000_000.0));
        let events = EventBus::new(clock.clone());
        let changed = ChangedEvent::new(events.clone(), clock.clone());

        // Every time is a whole number of 1/1024 seconds after 1000, so the sums are exact.
        let mut now = 0.0;
        let mut emitted = Vec::new();
        for tick in case["input"].as_array().expect("a list of times") {
            let at = 1000.0 + tick.as_f64().expect("a number") / 1024.0;
            clock.advance(at - now);
            now = at;
            assert_eq!(clock.monotonic_seconds(), at);
            let before = events.latest_event_id();
            changed.emit();
            emitted.push(events.latest_event_id() > before);
        }
        let ring: Vec<Value> = events
            .history_snapshot()
            .iter()
            .map(|event| json!([event.id, event.event_type, event.serialized]))
            .collect();

        replay.check(
            "_emit_config_changed_to_sse_bus",
            &case["input"],
            &json!({ "emitted": emitted, "ring": ring }),
            &case["output"],
        );
    }
    replay.finish("service_web_run changes");
}

/// What `python -m ai_intervention_agent.web_ui <argv>` did with the stub in place of the server:
/// the answer of the stub goes through the same steps as the answer of a browser.
fn run_once(input: &Value) -> Value {
    let root = tempfile::tempdir().expect("temp dir");
    let argv: Vec<String> = input["argv"]
        .as_array()
        .expect("arguments")
        .iter()
        .map(|part| {
            let part = part.as_str().expect("text");
            match part.strip_prefix("{OUT}/") {
                Some(name) => root.path().join(name).to_string_lossy().into_owned(),
                None => part.to_owned(),
            }
        })
        .collect();
    let command = ["ai-intervention-agent", "web"]
        .into_iter()
        .map(str::to_owned)
        .chain(argv);
    // argparse ends a bad command line with a message and status 2, before anything starts.
    let Ok(cli) = Cli::try_parse_from(command) else {
        return json!({ "stdout": "", "code": 2, "ui": null, "served": null, "files": {} });
    };
    let Some(Command::Web(args)) = cli.command else {
        panic!("the web subcommand");
    };

    let plan = Plan::from_args(&args);
    let single = SingleTask::new(&plan.settings.seed);
    let ui = {
        let single = single.lock();
        json!({
            "prompt": single.prompt,
            "options": single.options,
            "task_id": single.task_id,
            "auto_resubmit_timeout": single.auto_resubmit_timeout,
            "has_content": single.has_content,
            "initial_empty": single.initial_empty,
            "host": plan.host,
            "port": plan.port,
            "external_base_url": plan.settings.external_base_url,
            "mdns_hostname": plan.settings.mdns_hostname,
            "trusted_hosts": plan.settings.trusted_hosts,
            "exit_when_unused": plan.settings.exit_when_unused,
        })
    };
    single.lock().feedback_result = input["answer"].as_object().cloned();

    let remote = match &input["remote"] {
        Value::Null => RemoteEnvironment {
            is_ssh: false,
            is_wsl: false,
            ssh_source: None,
            wsl_source: None,
        },
        found => RemoteEnvironment {
            is_ssh: found["is_ssh"].as_bool().expect("flag"),
            is_wsl: found["is_wsl"].as_bool().expect("flag"),
            ssh_source: found["ssh_source"].as_str().map(str::to_owned),
            wsl_source: found["wsl_source"].as_str().map(str::to_owned),
        },
    };
    let mut prints = start_prints(&plan.host, plan.port, Some(&remote));
    prints.extend(ready_prints());
    let result = single.result_or_empty();
    match &plan.output_file {
        // `~` led to the temp directory, which the recorder made the home of the process.
        Some(path) => {
            write_output_file(path, &result, Some(root.path())).expect("write the answer")
        }
        None => prints.extend(summary_prints(&result)),
    }

    let mut files = Map::new();
    collect_json_files(root.path(), root.path(), &mut files);
    json!({
        "stdout": print_text(&prints),
        "code": 0,
        "ui": ui,
        "served": { "host": plan.host, "port": plan.port },
        "files": files,
    })
}

fn collect_json_files(root: &Path, dir: &Path, found: &mut Map<String, Value>) {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .expect("read the directory")
        .map(|entry| entry.expect("an entry").path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            collect_json_files(root, &path, found);
        } else if path
            .extension()
            .is_some_and(|extension| extension == "json")
        {
            let name = path.strip_prefix(root).expect("below the root");
            found.insert(
                name.to_string_lossy().into_owned(),
                json!(fs::read_to_string(&path).expect("read the file")),
            );
        }
    }
}

#[test]
fn the_process_starts_prints_and_ends_as_the_main_block_of_python_does() {
    let data = load();
    let mut replay = Replay::new();
    for case in list(&data, "runs") {
        // The stub of Flask saw the host and the port, and three flags that this server has no
        // counterpart for: it has no debug mode, no reloader and no `.env` file to load.
        let mut want = case["output"].clone();
        if let Value::Object(served) = &want["served"] {
            let host_and_port = json!({ "host": served["host"], "port": served["port"] });
            want["served"] = host_and_port;
        }
        replay.check(
            "web_ui __main__",
            &case["input"],
            &run_once(&case["input"]),
            &want,
        );
    }
    replay.finish("service_web_run runs");
}

#[tokio::test]
async fn a_port_that_is_in_use_is_reported_as_werkzeug_reports_it() {
    let data = load();
    let mut replay = Replay::new();
    for case in list(&data, "binds") {
        let host = case["input"]["host"].as_str().expect("a host");
        let holder = std::net::TcpListener::bind((
            if host == "localhost" {
                "127.0.0.1"
            } else {
                host
            },
            0,
        ))
        .expect("hold a port");
        let port = holder.local_addr().expect("its address").port();

        let error = listen(host, port).await.expect_err("the port is held");
        // The recorder ran on a port other than 5000, where macOS adds a line.
        let stderr = print_text(&bind_failure_lines(port, &error, cfg!(target_os = "macos")))
            .replace(&port.to_string(), "{PORT}");
        replay.check(
            "Flask.run on a port in use",
            &case["input"],
            &json!({ "stderr": stderr }),
            &json!({ "stderr": case["output"]["stderr"] }),
        );
    }
    replay.finish("service_web_run binds");
}
