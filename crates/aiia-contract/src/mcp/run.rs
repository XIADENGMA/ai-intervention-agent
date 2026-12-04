//! Run a scenario against one MCP server process and write down what happened.
//!
//! The Web UI is the program that the target names: the Python Web UI for the oracle and the same
//! Rust binary for the candidate. The golden files were recorded with the Python Web UI, and the
//! HTTP contract proves that the Rust one answers as it does. The process under test gets its own
//! state directory, an isolated `HOME` and a config file that points at the Web UI port.
//!
//! This module needs a Unix system: it sends signals and reads exit signals.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, anyhow, bail};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use regex::Regex;
use reqwest::blocking::{Client, multipart};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use serde_json::{Map, Value, json};
use tempfile::TempDir;

use super::scenario::{
    AwaitStep, BurstStep, ExitStep, HttpStep, InspectStep, McpScenario, RawStep, RecvStep,
    RootsAnswer, ScriptedClient, SendStep, SettleStep, SignalStep, Step, WebUi,
};
use super::transcript::{FileState, McpContext, McpExchange, McpTranscript};
use crate::exec::{classify, json_path};
use crate::fake_bark::{Rig, Seen};
use crate::scenario::{BarkLog, Part, Scenario};
use crate::server::{Server, Target, write_config};
use crate::{Layout, source_revision};

const POLL: Duration = Duration::from_millis(20);

/// Largest JSON answer of the Web UI that is parsed and kept whole.
const JSON_LIMIT: usize = 16 * 1024 * 1024;

/// Run a scenario against a fresh MCP server and a fresh Web UI.
///
/// `target` names the MCP server under test: the Python module or the Rust binary.
pub fn run_once(layout: &Layout, target: &Target, scenario: &McpScenario) -> Result<McpTranscript> {
    let label = match target {
        Target::Oracle { src, .. } => format!("python oracle @ {}", source_revision(src)),
        Target::Candidate { .. } => "rust candidate".to_owned(),
    };
    let mut run = start_with_retry(layout, target, scenario)?;
    let aborted = run.play(scenario).err().map(|e| format!("{e:#}"));
    let transcript = run.finish(scenario, &label, aborted);
    Ok(transcript)
}

/// Start the processes of a run. Scenarios run in parallel and pick their ports one after the
/// other, so two of them may pick the same free port. The loser fails to start, and a second try
/// picks another port.
fn start_with_retry(layout: &Layout, target: &Target, scenario: &McpScenario) -> Result<Run> {
    let mut last = None;
    for _ in 0..4 {
        match Run::start(layout, target, scenario) {
            Ok(run) => return Ok(run),
            Err(err) => {
                let text = format!("{err:#}");
                let port_race = text.contains("in use") || text.contains("exited early");
                last = Some(err);
                if !port_race {
                    break;
                }
            }
        }
    }
    Err(last.unwrap_or_else(|| anyhow!("the run did not start")))
}

struct Run {
    session: Session,
    web: Option<Server>,
    foreign: Option<Foreign>,
    /// The fake Bark server of the scenario, when it has one. Both programs push to it.
    bark: Option<Rig>,
    /// Removed at the end of the run. Kept when `AIIA_CONTRACT_KEEP` is set.
    state: Option<TempDir>,
    state_path: PathBuf,
    port: u16,
    http: Client,
    vars: BTreeMap<String, String>,
    exchanges: Vec<McpExchange>,
    placeholder: Regex,
    exited: bool,
}

impl Run {
    fn start(layout: &Layout, target: &Target, scenario: &McpScenario) -> Result<Self> {
        // The fake Bark server comes first: the Web UI and the MCP server read its address from
        // the configuration.
        let bark = scenario
            .bark
            .clone()
            .map(Rig::start)
            .transpose()
            .context("start the fake Bark server")?;
        let filled;
        let scenario = match &bark {
            Some(rig) => {
                filled = scenario.with_start_vars(rig.vars());
                &filled
            }
            None => scenario,
        };
        let template = layout.config_template();

        let (web, foreign, port) = match scenario.web_ui {
            WebUi::Running => {
                let web_scenario = web_scenario(scenario)?;
                let server = Server::start(target, &web_scenario, &template)?;
                let port = server.port;
                (Some(server), None, port)
            }
            WebUi::Absent => (None, None, free_port()?),
            WebUi::Foreign => {
                let listener = TcpListener::bind("127.0.0.1:0").context("bind a foreign port")?;
                let port = listener.local_addr()?.port();
                (None, Some(Foreign::start(listener)?), port)
            }
        };

        let root = short_tmp_root();
        let state = tempfile::Builder::new()
            .prefix(&state_dir_prefix(&root))
            .tempdir_in(&root)
            .context("create state dir")?;
        let state_path = state
            .path()
            .canonicalize()
            .context("canonicalize state dir")?;
        for sub in ["home", "tmp", "data"] {
            std::fs::create_dir_all(state_path.join(sub))?;
        }
        let config_file = state_path.join("config.toml");
        write_config(
            &config_file,
            &template,
            &with_web_port(&scenario.config, port),
        )?;
        place_files(&scenario.files, &state_path, port)?;
        place_blobs(&scenario.blobs, &state_path)?;

        let roots_reply = roots_reply(&scenario.client, &state_path, port);
        let session = Session::spawn(
            layout,
            target,
            scenario,
            &state_path,
            &config_file,
            roots_reply,
        )?;
        let http = Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .user_agent("aiia-contract/1")
            .timeout(Duration::from_secs(30))
            .build()?;
        let vars = bark
            .as_ref()
            .map(|rig| rig.vars().clone())
            .unwrap_or_default();
        Ok(Self {
            session,
            web,
            foreign,
            bark,
            state: Some(state),
            state_path,
            port,
            http,
            vars,
            exchanges: Vec::new(),
            placeholder: Regex::new(r"\{\{\s*([A-Za-z0-9_]+)\s*\}\}")?,
            exited: false,
        })
    }

    fn handshake(&mut self, client: &ScriptedClient) -> Result<()> {
        let hello = json!({
            "jsonrpc": "2.0",
            "id": "handshake",
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-06-18",
                "capabilities": capabilities(client),
                "clientInfo": { "name": "contract", "version": "1" },
            },
        });
        self.session.write_line(&hello.to_string())?;
        let (replies, timed_out, eof) = self
            .session
            .wait_response(&json!("handshake"), Duration::from_secs(30));
        let answered = replies
            .last()
            .is_some_and(|message| message.get("result").is_some());
        if !answered {
            bail!(
                "the handshake got no answer (timed out: {timed_out}, closed: {eof}): {replies:?}"
            );
        }
        self.session
            .write_line(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#)
    }

    fn play(&mut self, scenario: &McpScenario) -> Result<()> {
        if scenario.handshake {
            self.handshake(&scenario.client).context("handshake")?;
        }
        for step in &scenario.steps {
            self.step(step)
                .with_context(|| format!("step {}", step.id().unwrap_or("sleep")))?;
        }
        if !self.exited {
            self.close_stdin(&ExitStep {
                id: "end".to_owned(),
                timeout_ms: 10_000,
                record_stderr: false,
            })?;
        }
        Ok(())
    }

    fn finish(
        mut self,
        scenario: &McpScenario,
        label: &str,
        aborted: Option<String>,
    ) -> McpTranscript {
        let mut pids = vec![self.session.child.id()];
        if let Some(web) = &self.web {
            pids.push(web.pid());
        }
        let aborted = aborted.map(|why| {
            let tail = log_tail(&self.state_path.join("mcp.log"));
            if tail.is_empty() {
                why
            } else {
                format!("{why}\nserver log tail:\n{tail}")
            }
        });
        let transcript = McpTranscript {
            scenario: scenario.name.clone(),
            recorded_with: label.to_owned(),
            context: McpContext {
                web_port: self.port,
                state_dir: self.state_path.display().to_string(),
                web_state_dir: self
                    .web
                    .as_ref()
                    .map(|w| w.state_dir().display().to_string())
                    .unwrap_or_default(),
                pids,
                vars: self.vars.clone(),
            },
            exchanges: std::mem::take(&mut self.exchanges),
            aborted,
        };
        self.stop();
        transcript
    }

    fn stop(&mut self) {
        self.session.kill();
        self.web = None;
        self.foreign = None;
        self.bark = None;
        if let Some(state) = self.state.take()
            && std::env::var_os("AIIA_CONTRACT_KEEP").is_some()
        {
            let kept = state.keep();
            eprintln!("kept state dir: {}", kept.display());
        }
    }

    fn step(&mut self, step: &Step) -> Result<()> {
        match step {
            Step::Send(s) => self.send(s),
            Step::Raw(s) => self.raw(s),
            Step::Recv(s) => self.recv(s),
            Step::Settle(s) => self.settle(s),
            Step::AwaitMessage(s) => self.await_message(s),
            Step::Http(s) => self.http_step(s),
            Step::BarkLog(s) => self.bark_log(s),
            Step::Burst(s) => self.burst(s),
            Step::KillWeb(_) => {
                let web = self
                    .web
                    .as_mut()
                    .ok_or_else(|| anyhow!("this scenario has no Web UI to kill"))?;
                web.kill();
                Ok(())
            }
            Step::CloseStdin(s) => self.close_stdin(s),
            Step::WaitExit(s) => self.wait_exit(s),
            Step::Signal(s) => self.signal(s),
            Step::Inspect(s) => self.inspect(s),
            Step::Sleep { ms } => {
                std::thread::sleep(Duration::from_millis(*ms));
                Ok(())
            }
        }
    }

    fn subst(&self, text: &str) -> Result<String> {
        let mut missing = None;
        let out = self
            .placeholder
            .replace_all(text, |caps: &regex::Captures<'_>| {
                let name = &caps[1];
                match self.lookup(name) {
                    Some(v) => v,
                    None => {
                        missing = Some(name.to_owned());
                        String::new()
                    }
                }
            });
        match missing {
            Some(name) => bail!("unknown variable {{{{{name}}}}} in {text:?}"),
            None => Ok(out.into_owned()),
        }
    }

    fn lookup(&self, name: &str) -> Option<String> {
        match name {
            "port" => Some(self.port.to_string()),
            "base_url" => Some(format!("http://127.0.0.1:{}", self.port)),
            "host" => Some("127.0.0.1".to_owned()),
            "state_dir" => Some(self.state_path.display().to_string()),
            other => self.vars.get(other).cloned(),
        }
    }

    fn subst_json(&self, value: &Value) -> Result<Value> {
        Ok(match value {
            Value::String(s) => Value::String(self.subst(s)?),
            Value::Array(items) => Value::Array(
                items
                    .iter()
                    .map(|v| self.subst_json(v))
                    .collect::<Result<_>>()?,
            ),
            Value::Object(map) => Value::Object(
                map.iter()
                    .map(|(k, v)| Ok((k.clone(), self.subst_json(v)?)))
                    .collect::<Result<_>>()?,
            ),
            other => other.clone(),
        })
    }

    fn send(&mut self, step: &SendStep) -> Result<()> {
        let message = self.subst_json(&step.message)?;
        self.session.write_line(&serde_json::to_string(&message)?)?;
        let awaited = message
            .get("id")
            .filter(|_| step.wait && message.get("method").is_some())
            .cloned();
        let (replies, timed_out, eof) = match awaited {
            Some(id) => self
                .session
                .wait_response(&id, Duration::from_millis(step.timeout_ms)),
            None => (Vec::new(), false, false),
        };
        self.exchanges.push(McpExchange::Rpc {
            step: step.id.clone(),
            sent: message,
            replies,
            timed_out,
            eof,
        });
        Ok(())
    }

    fn raw(&mut self, step: &RawStep) -> Result<()> {
        self.session.write_line(&step.text)?;
        let replies = self.session.listen(Duration::from_millis(step.settle_ms));
        self.exchanges.push(McpExchange::Raw {
            step: step.id.clone(),
            sent: step.text.clone(),
            replies,
        });
        Ok(())
    }

    fn recv(&mut self, step: &RecvStep) -> Result<()> {
        let id = self.subst_json(&step.response_to)?;
        let (replies, timed_out, eof) = self
            .session
            .wait_response(&id, Duration::from_millis(step.timeout_ms));
        self.exchanges.push(McpExchange::Recv {
            step: step.id.clone(),
            replies,
            timed_out,
            eof,
        });
        Ok(())
    }

    fn settle(&mut self, step: &SettleStep) -> Result<()> {
        let replies = self.session.listen(Duration::from_millis(step.ms));
        self.exchanges.push(McpExchange::Recv {
            step: step.id.clone(),
            replies,
            timed_out: false,
            eof: false,
        });
        Ok(())
    }

    fn await_message(&mut self, step: &AwaitStep) -> Result<()> {
        let deadline = Instant::now() + Duration::from_millis(step.timeout_ms);
        let mut replies = Vec::new();
        let mut found = false;
        while let Some(message) = self.session.next_message(deadline) {
            found = message.to_string().contains(&step.contains);
            replies.push(message);
            if found {
                break;
            }
        }
        if !found {
            bail!("no message with {:?} came; got {replies:?}", step.contains);
        }
        if let Some(awaited) = replies.last() {
            for (name, source) in &step.capture {
                let value = json_path(awaited, source).map(|v| match v {
                    Value::String(s) => s.clone(),
                    other => other.to_string(),
                });
                match value {
                    Some(value) => {
                        self.vars.insert(name.clone(), value);
                    }
                    None => bail!("capture {name:?} ({source}) found nothing in {awaited}"),
                }
            }
        }
        self.exchanges.push(McpExchange::Recv {
            step: step.id.clone(),
            replies,
            timed_out: false,
            eof: false,
        });
        std::thread::sleep(Duration::from_millis(step.after_ms));
        Ok(())
    }

    fn burst(&mut self, step: &BurstStep) -> Result<()> {
        let mut lines = String::new();
        for offset in 0..i64::from(step.count) {
            let mut message = json!({
                "jsonrpc": "2.0",
                "id": step.first_id + offset,
                "method": step.method,
            });
            if let (Some(params), Some(fields)) = (&step.params, message.as_object_mut()) {
                fields.insert("params".to_owned(), params.clone());
            }
            lines.push_str(&serde_json::to_string(&message)?);
            lines.push('\n');
        }
        self.session.write_all(lines.as_bytes())?;
        let mut answered = 0u32;
        let mut tally: BTreeMap<String, u64> = BTreeMap::new();
        let deadline = Instant::now() + Duration::from_secs(10);
        while answered < step.count {
            let Some(message) = self.session.next_message(deadline) else {
                break;
            };
            if message.get("id").is_none() {
                continue;
            }
            answered += 1;
            let key = match message.get("error") {
                Some(error) => format!(
                    "error {}: {}",
                    error
                        .get("code")
                        .map_or("?".to_owned(), ToString::to_string),
                    error
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                ),
                None => "result".to_owned(),
            };
            *tally.entry(key).or_default() += 1;
        }
        let answers = tally
            .into_iter()
            .map(|(key, count)| (key, Value::String(bucket(count).to_owned())))
            .chain([(
                "unanswered".to_owned(),
                Value::String(bucket(u64::from(step.count - answered)).to_owned()),
            )])
            .collect();
        self.exchanges.push(McpExchange::Burst {
            step: step.id.clone(),
            sent: step.count,
            answers,
        });
        Ok(())
    }

    fn close_stdin(&mut self, step: &ExitStep) -> Result<()> {
        self.session.close_stdin();
        self.wait_exit(step)
    }

    fn wait_exit(&mut self, step: &ExitStep) -> Result<()> {
        let (status, timed_out) = self
            .session
            .wait_exit(Duration::from_millis(step.timeout_ms));
        let replies = self.session.listen(Duration::from_millis(300));
        let stderr = if step.record_stderr {
            std::fs::read_to_string(self.state_path.join("mcp.log"))
                .unwrap_or_default()
                .lines()
                .map(str::to_owned)
                .collect()
        } else {
            Vec::new()
        };
        self.exited = true;
        self.exchanges.push(McpExchange::Exit {
            step: step.id.clone(),
            code: status.and_then(|s| s.code()),
            signal: status.and_then(|s| s.signal()),
            replies,
            stderr,
            timed_out,
        });
        Ok(())
    }

    fn signal(&mut self, step: &SignalStep) -> Result<()> {
        let status = Command::new("kill")
            .arg(format!("-{}", step.signal))
            .arg(self.session.child.id().to_string())
            .status()
            .context("run kill")?;
        if !status.success() {
            bail!("kill -{} failed", step.signal);
        }
        self.wait_exit(&ExitStep {
            id: step.id.clone(),
            timeout_ms: step.timeout_ms,
            record_stderr: false,
        })
    }

    fn inspect(&mut self, step: &InspectStep) -> Result<()> {
        let mut files = BTreeMap::new();
        for relative in &step.paths {
            let state = file_state(&self.state_path.join(relative))
                .with_context(|| format!("inspect {relative}"))?;
            files.insert(relative.clone(), state);
        }
        self.exchanges.push(McpExchange::Files {
            step: step.id.clone(),
            files,
        });
        Ok(())
    }

    fn bark_log(&mut self, step: &BarkLog) -> Result<()> {
        let rig = self.bark.as_ref().with_context(|| {
            format!("step {}: the scenario starts no fake Bark server", step.id)
        })?;
        let seen = rig
            .server()
            .wait_for(step.requests, Duration::from_millis(step.timeout_ms));
        self.exchanges.push(bark_record(step, &seen));
        Ok(())
    }

    fn http_step(&mut self, step: &HttpStep) -> Result<()> {
        let deadline = step
            .until
            .as_ref()
            .map(|u| Instant::now() + Duration::from_millis(u.timeout_ms));
        let path = self.subst(&step.path)?;
        let (reply, shown_body) = loop {
            let attempt = self.http_once(step, &path);
            let Some(until) = &step.until else {
                break attempt?;
            };
            // The server under test may not have started the Web UI yet, so a refused
            // connection is one more reason to ask again.
            let last = match attempt {
                Ok((reply, shown_body)) => {
                    if until.is_met(&reply.response, reply.status) {
                        break (reply, shown_body);
                    }
                    format!("last status {}", reply.status)
                }
                Err(err) => format!("last error: {err:#}"),
            };
            if deadline.is_some_and(|d| Instant::now() >= d) {
                bail!(
                    "{} {path}: the awaited answer never came ({last})",
                    step.method
                );
            }
            std::thread::sleep(Duration::from_millis(150));
        };
        self.capture(&reply, &step.capture)?;
        if step.record {
            self.exchanges.push(McpExchange::Http {
                step: step.id.clone(),
                method: step.method.to_ascii_uppercase(),
                path,
                body: shown_body,
                status: reply.status,
                response: reply.response,
            });
        }
        Ok(())
    }

    fn http_once(&self, step: &HttpStep, path: &str) -> Result<(HttpReply, Option<Value>)> {
        let method = reqwest::Method::from_bytes(step.method.to_ascii_uppercase().as_bytes())
            .with_context(|| format!("method {:?}", step.method))?;
        let mut headers = HeaderMap::new();
        for (k, v) in &step.headers {
            headers.insert(
                HeaderName::from_bytes(k.as_bytes())
                    .with_context(|| format!("header name {k:?}"))?,
                HeaderValue::from_str(&self.subst(v)?)
                    .with_context(|| format!("header value for {k:?}"))?,
            );
        }
        let url = format!("http://127.0.0.1:{}{path}", self.port);
        let mut request = self.http.request(method, &url).headers(headers);
        let mut shown = None;
        if let Some(json) = &step.json {
            let json = self.subst_json(json)?;
            request = request.json(&json);
            shown = Some(json);
        } else if let Some(form) = &step.form {
            let form: BTreeMap<String, String> = form
                .iter()
                .map(|(k, v)| Ok((k.clone(), self.subst(v)?)))
                .collect::<Result<_>>()?;
            shown = Some(serde_json::to_value(&form)?);
            request = request.form(&form);
        } else if let Some(parts) = &step.multipart {
            let (form, summary) = self.multipart(parts)?;
            request = request.multipart(form);
            shown = Some(summary);
        } else if let Some(text) = &step.text {
            let text = self.subst(text)?;
            shown = Some(Value::String(text.clone()));
            request = request.body(text);
        } else if let Some(b64) = &step.base64 {
            let bytes = B64.decode(b64).context("decode base64 body")?;
            shown = Some(Value::String(format!("<{} bytes>", bytes.len())));
            request = request.body(bytes);
        }
        let response = request
            .send()
            .with_context(|| format!("{} {path}", step.method))?;
        let status = response.status().as_u16();
        let header_list: Vec<(String, String)> = response
            .headers()
            .iter()
            .map(|(k, v)| {
                (
                    k.as_str().to_owned(),
                    String::from_utf8_lossy(v.as_bytes()).into_owned(),
                )
            })
            .collect();
        let bytes = response.bytes()?.to_vec();
        let json_body = header_list.iter().any(|(k, v)| {
            k.eq_ignore_ascii_case("content-type") && v.to_ascii_lowercase().contains("json")
        });
        // A message of a million characters makes a body that `classify` would only digest, and
        // the digest would change with every timestamp in it.
        let parsed = if json_body && bytes.len() <= JSON_LIMIT {
            serde_json::from_slice::<Value>(&bytes).ok()
        } else {
            None
        };
        Ok((
            HttpReply {
                status,
                response: match parsed {
                    Some(value) => crate::transcript::Body::Json { value },
                    None => classify(&header_list, &bytes),
                },
            },
            shown,
        ))
    }

    fn multipart(&self, parts: &[Part]) -> Result<(multipart::Form, Value)> {
        let mut form = multipart::Form::new();
        let mut shown = Vec::new();
        for part in parts {
            if let Some(bytes) = part.file_bytes()? {
                shown.push(json!({
                    "name": part.name,
                    "filename": part.filename,
                    "content_type": part.content_type,
                    "bytes": bytes.len(),
                }));
                let mut p = multipart::Part::bytes(bytes);
                if let Some(name) = &part.filename {
                    p = p.file_name(name.clone());
                }
                if let Some(ct) = &part.content_type {
                    p = p.mime_str(ct)?;
                }
                form = form.part(part.name.clone(), p);
            } else {
                let value = self.subst(part.value.as_deref().unwrap_or_default())?;
                shown.push(json!({ "name": part.name, "value": value }));
                form = form.text(part.name.clone(), value);
            }
        }
        Ok((form, Value::Array(shown)))
    }

    fn capture(&mut self, reply: &HttpReply, wanted: &BTreeMap<String, String>) -> Result<()> {
        for (name, source) in wanted {
            let found = match &reply.response {
                crate::transcript::Body::Json { value } => {
                    json_path(value, source).map(|v| match v {
                        Value::String(s) => s.clone(),
                        other => other.to_string(),
                    })
                }
                _ => None,
            };
            match found {
                Some(value) => {
                    self.vars.insert(name.clone(), value);
                }
                None => bail!(
                    "capture {name:?} ({source}) found nothing in the answer (status {})",
                    reply.status
                ),
            }
        }
        Ok(())
    }
}

struct HttpReply {
    status: u16,
    response: crate::transcript::Body,
}

/// A count as a class: the exact number depends on timing, the class does not.
fn bucket(count: u64) -> &'static str {
    match count {
        0 => "none",
        _ => "some",
    }
}

/// `{{state_dir}}` and `{{port}}` in a text that is needed before the run exists.
fn fill_state(text: &str, state: &Path, port: u16) -> String {
    text.replace("{{state_dir}}", &state.display().to_string())
        .replace("{{port}}", &port.to_string())
}

/// Put the files of a scenario into the state directory. A path was checked to lie below it.
fn place_files(files: &BTreeMap<String, Option<String>>, state: &Path, port: u16) -> Result<()> {
    for (relative, content) in files {
        let path = state.join(relative);
        match content {
            None => match std::fs::remove_file(&path) {
                Ok(()) => {}
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                Err(err) => return Err(err).with_context(|| format!("remove {relative}")),
            },
            Some(text) => {
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent)
                        .with_context(|| format!("create the directory of {relative}"))?;
                }
                std::fs::write(&path, fill_state(text, state, port))
                    .with_context(|| format!("write {relative}"))?;
                // The umask of the person who runs the harness must not show in a golden file.
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644))
                    .with_context(|| format!("set the mode of {relative}"))?;
            }
        }
    }
    Ok(())
}

/// A look into the log of the fake Bark server, written as the scenarios of the Web UI write it:
/// an exchange with the method `BARK`, whose JSON answer lists every request in the order of
/// arrival and says whether fewer than the awaited number had come when the wait ended. A body
/// that is JSON is shown as JSON, which a person can read. White space is lost that way, but the
/// logged `content-length` still says how long the text was.
fn bark_record(step: &BarkLog, seen: &[Seen]) -> McpExchange {
    let requests: Vec<Value> = seen
        .iter()
        .map(|push| {
            let mut entry = push.to_value();
            if let Ok(parsed) = serde_json::from_str::<Value>(&push.body) {
                entry["body"] = parsed;
            }
            entry
        })
        .collect();
    McpExchange::Http {
        step: step.id.clone(),
        method: "BARK".to_owned(),
        path: String::new(),
        body: None,
        status: 200,
        response: crate::transcript::Body::Json {
            value: json!({
                "requests": requests,
                "timed_out": seen.len() < step.requests,
            }),
        },
    }
}

/// Write the files that hold bytes. A path was checked to lie below the state directory, and the
/// content to be base64.
fn place_blobs(blobs: &BTreeMap<String, String>, state: &Path) -> Result<()> {
    for (relative, content) in blobs {
        let path = state.join(relative);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("create the directory of {relative}"))?;
        }
        let bytes = B64
            .decode(content)
            .with_context(|| format!("decode {relative}"))?;
        std::fs::write(&path, bytes).with_context(|| format!("write {relative}"))?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644))
            .with_context(|| format!("set the mode of {relative}"))?;
    }
    Ok(())
}

/// What a path of the state directory is now.
fn file_state(path: &Path) -> Result<FileState> {
    let meta = match std::fs::metadata(path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Ok(FileState {
                exists: false,
                directory: false,
                mode: None,
                bytes: None,
                text: None,
            });
        }
        Err(err) => return Err(err).context("read the metadata"),
    };
    let text = if meta.is_file() {
        let bytes = std::fs::read(path).context("read the file")?;
        Some(String::from_utf8_lossy(&bytes).into_owned())
    } else {
        None
    };
    Ok(FileState {
        exists: true,
        directory: meta.is_dir(),
        mode: Some(format!("{:04o}", meta.permissions().mode() & 0o7777)),
        bytes: meta.is_file().then_some(meta.len()),
        text,
    })
}

/// The scenario of the Web UI that runs next to the MCP server.
fn web_scenario(scenario: &McpScenario) -> Result<Scenario> {
    serde_json::from_value(json!({
        "name": scenario.name,
        "config": scenario.config,
        "steps": [],
    }))
    .context("build the Web UI scenario")
}

/// The overlay with the Web UI address for the MCP server added.
fn with_web_port(overlay: &Map<String, Value>, port: u16) -> Map<String, Value> {
    let mut merged = overlay.clone();
    let table = merged
        .entry("web_ui".to_owned())
        .or_insert_with(|| Value::Object(Map::new()));
    if let Value::Object(entries) = table {
        entries.insert("host".to_owned(), json!("127.0.0.1"));
        entries.insert("port".to_owned(), json!(port));
    }
    merged
}

fn free_port() -> Result<u16> {
    let listener = TcpListener::bind("127.0.0.1:0").context("find a free port")?;
    Ok(listener.local_addr()?.port())
}

/// The root under which the goldens were recorded, on macOS. The length of the state directory is in
/// the goldens: a prompt that names a file under it has that many more characters, and the server
/// writes the length of the prompt to its log (`message_len`).
const RECORDED_ROOT: &str = "/private/tmp";

/// The start of the name of the state directory. On a system whose short temporary root is shorter
/// than the recorded one (`/tmp` on Linux), the name is padded by the difference, so that the path
/// has the length that the goldens have. A longer root cannot be shortened and gets no padding.
fn state_dir_prefix(root: &Path) -> String {
    let length = root
        .canonicalize()
        .unwrap_or_else(|_| root.to_path_buf())
        .as_os_str()
        .len();
    format!(
        "aiia-mcp-contract-{}",
        "_".repeat(RECORDED_ROOT.len().saturating_sub(length))
    )
}

fn short_tmp_root() -> PathBuf {
    for candidate in ["/private/tmp", "/tmp"] {
        let p = Path::new(candidate);
        if p.is_dir() {
            return p.to_path_buf();
        }
    }
    std::env::temp_dir()
}

fn log_tail(path: &Path) -> String {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(30);
    lines[start..].join("\n")
}

/// Every process below `pid`, children first. The Python server starts a Web UI of its own
/// when none runs, and killing the server must not leave that one behind.
fn descendants(pid: u32) -> Vec<u32> {
    let Ok(output) = Command::new("pgrep")
        .args(["-P", &pid.to_string()])
        .output()
    else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for child in String::from_utf8_lossy(&output.stdout)
        .split_whitespace()
        .filter_map(|word| word.parse::<u32>().ok())
    {
        found.extend(descendants(child));
        found.push(child);
    }
    found
}

/// The MCP server process and the lines it writes.
struct Session {
    child: Child,
    /// Shared with the thread that reads the output, which answers `roots/list`.
    stdin: Arc<Mutex<Option<ChildStdin>>>,
    lines: Receiver<String>,
}

impl Session {
    fn spawn(
        layout: &Layout,
        target: &Target,
        scenario: &McpScenario,
        state: &Path,
        config_file: &Path,
        roots_reply: Option<Value>,
    ) -> Result<Self> {
        let (mut cmd, start_dir) = match target {
            Target::Oracle { python, root, .. } => {
                let mut c = Command::new(python);
                c.args(["-m", "ai_intervention_agent.server"]);
                (c, root.as_path())
            }
            Target::Candidate { binary } => (Command::new(binary), layout.root.as_path()),
        };
        cmd.args(&scenario.args)
            .current_dir(start_dir)
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("HOME", state.join("home"))
            .env("TMPDIR", state.join("tmp"))
            .env("LANG", "en_US.UTF-8")
            .env("NO_COLOR", "1")
            .env("AI_INTERVENTION_AGENT_CONFIG_FILE", config_file);
        if let Target::Oracle { src, .. } = target {
            cmd.env("PYTHONPATH", src)
                .env("PYTHONUNBUFFERED", "1")
                .env("PYTHONDONTWRITEBYTECODE", "1");
        }
        for (k, v) in &scenario.env {
            cmd.env(k, v.replace("{{state_dir}}", &state.display().to_string()));
        }
        let log = std::fs::File::create(state.join("mcp.log"))?;
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::from(log))
            .spawn()
            .with_context(|| format!("start the MCP server: {cmd:?}"))?;
        let stdin = Arc::new(Mutex::new(child.stdin.take()));
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| anyhow!("the MCP server has no stdout"))?;
        let (tx, lines) = mpsc::channel();
        let answering = Arc::clone(&stdin);
        // Detached: a Web UI that the Python server started can keep the pipe open after the
        // server is gone, and the run must not wait for that.
        std::thread::spawn(move || pump(stdout, &tx, roots_reply.as_ref(), &answering));
        Ok(Self {
            child,
            stdin,
            lines,
        })
    }

    fn write_line(&mut self, line: &str) -> Result<()> {
        self.write_all(format!("{line}\n").as_bytes())
    }

    fn write_all(&mut self, bytes: &[u8]) -> Result<()> {
        let mut guard = self.stdin.lock().unwrap_or_else(PoisonError::into_inner);
        let stdin = guard
            .as_mut()
            .ok_or_else(|| anyhow!("the input of the MCP server is closed"))?;
        stdin
            .write_all(bytes)
            .and_then(|()| stdin.flush())
            .context("write to the MCP server (did it exit?)")
    }

    fn close_stdin(&mut self) {
        *self.stdin.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }

    /// The next line as a JSON value, or as a string when it is not JSON. `None` on timeout and
    /// at the end of the output.
    fn next_message(&self, deadline: Instant) -> Option<Value> {
        self.next_line(deadline).map(parse_line)
    }

    fn next_line(&self, deadline: Instant) -> Option<String> {
        let wait = deadline.saturating_duration_since(Instant::now());
        self.lines.recv_timeout(wait).ok()
    }

    /// Collect messages until the answer to `id` comes. Returns the messages, whether time ran
    /// out, and whether the output ended first.
    fn wait_response(&self, id: &Value, timeout: Duration) -> (Vec<Value>, bool, bool) {
        let deadline = Instant::now() + timeout;
        let mut replies = Vec::new();
        loop {
            let wait = deadline.saturating_duration_since(Instant::now());
            match self.lines.recv_timeout(wait) {
                Ok(line) => {
                    let message = parse_line(line);
                    let answers = message.get("id") == Some(id)
                        && (message.get("result").is_some() || message.get("error").is_some());
                    replies.push(message);
                    if answers {
                        return (replies, false, false);
                    }
                }
                Err(RecvTimeoutError::Timeout) => return (replies, true, false),
                Err(RecvTimeoutError::Disconnected) => return (replies, false, true),
            }
        }
    }

    /// Collect everything the server writes for `duration`.
    fn listen(&self, duration: Duration) -> Vec<Value> {
        let deadline = Instant::now() + duration;
        let mut replies = Vec::new();
        while let Some(message) = self.next_message(deadline) {
            replies.push(message);
        }
        replies
    }

    fn wait_exit(&mut self, timeout: Duration) -> (Option<std::process::ExitStatus>, bool) {
        let deadline = Instant::now() + timeout;
        loop {
            if let Ok(Some(status)) = self.child.try_wait() {
                return (Some(status), false);
            }
            if Instant::now() >= deadline {
                self.kill();
                return (self.child.try_wait().ok().flatten(), true);
            }
            std::thread::sleep(POLL);
        }
    }

    fn kill(&mut self) {
        let below = descendants(self.child.id());
        let _ = self.child.kill();
        let _ = self.child.wait();
        for pid in below {
            let _ = Command::new("kill")
                .args(["-KILL", &pid.to_string()])
                .status();
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.kill();
    }
}

fn parse_line(line: String) -> Value {
    serde_json::from_str(&line).unwrap_or(Value::String(line))
}

/// What the client of a scenario says about itself in `initialize`.
fn capabilities(client: &ScriptedClient) -> Value {
    if client.roots {
        json!({"roots": {"listChanged": true}})
    } else {
        json!({})
    }
}

/// The part of the answer to `roots/list` that does not depend on the request: `result` or
/// `error`. `None` for a client that never answers.
fn roots_reply(client: &ScriptedClient, state: &Path, port: u16) -> Option<Value> {
    match &client.roots_answer {
        RootsAnswer::Silent => None,
        RootsAnswer::List { roots } => {
            let roots: Vec<Value> = roots
                .iter()
                .map(|root| fill_json(root, state, port))
                .collect();
            Some(json!({"result": {"roots": roots}}))
        }
        RootsAnswer::Error { code, message } => {
            Some(json!({"error": {"code": code, "message": message}}))
        }
    }
}

/// `{{state_dir}}` and `{{port}}` inside the strings of a JSON value.
fn fill_json(value: &Value, state: &Path, port: u16) -> Value {
    match value {
        Value::String(text) => Value::String(fill_state(text, state, port)),
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|item| fill_json(item, state, port))
                .collect(),
        ),
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, item)| (key.clone(), fill_json(item, state, port)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// The line that answers `message`, when `message` is the `roots/list` request of the server.
fn roots_answer_line(message: &Value, reply: &Value) -> Option<String> {
    let request = message.as_object()?;
    if request.get("method").and_then(Value::as_str) != Some("roots/list") {
        return None;
    }
    let mut answer = Map::new();
    answer.insert("jsonrpc".to_owned(), json!("2.0"));
    answer.insert("id".to_owned(), request.get("id")?.clone());
    answer.extend(reply.as_object()?.clone());
    Some(Value::Object(answer).to_string())
}

/// Read the lines of the server until its output ends, and pass each one on. A `roots/list`
/// request is answered first, on this thread: the call that asked waits for the answer, and the
/// script may be busy elsewhere, with the Web UI say, and read nothing for seconds.
fn pump<R: Read, W: Write>(
    source: R,
    lines: &Sender<String>,
    reply: Option<&Value>,
    stdin: &Mutex<Option<W>>,
) {
    let mut reader = BufReader::new(source);
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match reader.read_until(b'\n', &mut buf) {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        let text = String::from_utf8_lossy(&buf);
        let line = text.trim_end_matches(['\r', '\n']).to_owned();
        if let Some(reply) = reply
            && let Ok(message) = serde_json::from_str::<Value>(&line)
            && let Some(answer) = roots_answer_line(&message, reply)
        {
            let mut guard = stdin.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(input) = guard.as_mut() {
                // A server that is gone cannot read the answer, and the run notices that itself.
                let _ = input
                    .write_all(format!("{answer}\n").as_bytes())
                    .and_then(|()| input.flush());
            }
        }
        if lines.send(line).is_err() {
            return;
        }
    }
}

/// A listener that answers every request with something that is not the Web UI.
struct Foreign {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Foreign {
    fn start(listener: TcpListener) -> Result<Self> {
        listener.set_nonblocking(true)?;
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        let thread = std::thread::spawn(move || {
            while !flag.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_millis(200)));
                        let mut scratch = [0u8; 4096];
                        let _ = stream.read(&mut scratch);
                        let _ = stream.write_all(
                            b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 7\r\nConnection: close\r\n\r\nforeign",
                        );
                    }
                    Err(_) => std::thread::sleep(POLL),
                }
            }
        });
        Ok(Self {
            stop,
            thread: Some(thread),
        })
    }
}

impl Drop for Foreign {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_placed_filled_in_and_removed() {
        let dir = tempfile::tempdir().expect("temp dir");
        std::fs::write(dir.path().join("config.toml"), "old").expect("write");
        let files: BTreeMap<String, Option<String>> = [
            ("config.toml".to_owned(), None),
            ("gone.toml".to_owned(), None),
            (
                "nested/dir/legacy.jsonc".to_owned(),
                Some("{\"port\": {{port}}, \"at\": \"{{state_dir}}\"}".to_owned()),
            ),
        ]
        .into();
        place_files(&files, dir.path(), 4242).expect("place the files");

        assert!(!dir.path().join("config.toml").exists());
        let legacy = dir.path().join("nested/dir/legacy.jsonc");
        let mode = std::fs::metadata(&legacy)
            .expect("metadata")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o644);
        let written = std::fs::read_to_string(&legacy).expect("read the file");
        assert_eq!(
            written,
            format!("{{\"port\": 4242, \"at\": \"{}\"}}", dir.path().display())
        );
    }

    fn push(body: &str) -> Seen {
        Seen {
            method: "POST".to_owned(),
            path: "/push".to_owned(),
            headers: vec![("host".to_owned(), "127.0.0.1:9".to_owned())],
            body: body.to_owned(),
        }
    }

    fn log(requests: usize) -> BarkLog {
        BarkLog {
            id: "pushes".to_owned(),
            requests,
            timeout_ms: 10,
        }
    }

    fn answer(exchange: McpExchange) -> Value {
        let McpExchange::Http {
            step,
            method,
            path,
            body,
            status,
            response: crate::transcript::Body::Json { value },
        } = exchange
        else {
            panic!("not an HTTP exchange with a JSON answer");
        };
        assert_eq!(step, "pushes");
        assert_eq!((method.as_str(), path.as_str(), status), ("BARK", "", 200));
        assert!(body.is_none());
        value
    }

    #[test]
    fn a_look_into_the_bark_log_is_an_exchange_with_the_method_bark() {
        let value = answer(bark_record(
            &log(2),
            &[push(r#"{"id":"a","delete":"1"}"#), push("not json")],
        ));
        assert_eq!(value["timed_out"], false);
        let requests = value["requests"].as_array().expect("a list");
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[0]["method"], "POST");
        assert_eq!(requests[0]["headers"]["host"], "127.0.0.1:9");
        // A body that is JSON is shown as JSON, any other body as the text it is.
        assert_eq!(requests[0]["body"], json!({"id": "a", "delete": "1"}));
        assert_eq!(requests[1]["body"], "not json");
    }

    #[test]
    fn a_bark_log_says_when_fewer_pushes_came_than_awaited() {
        assert_eq!(
            answer(bark_record(&log(2), &[push("{}")]))["timed_out"],
            true
        );
        assert_eq!(answer(bark_record(&log(0), &[]))["timed_out"], false);
        assert_eq!(
            answer(bark_record(&log(1), &[push("{}"), push("{}")]))["timed_out"],
            false,
            "a push too many is in the list, and the golden shows it"
        );
    }

    #[test]
    fn blobs_are_written_from_base64_with_a_fixed_mode() {
        let dir = tempfile::tempdir().expect("temp dir");
        let blobs: BTreeMap<String, String> = [(
            "tmp/deep/a.png".to_owned(),
            "iVBORw0KGgo=".to_owned(), // the eight bytes that open a PNG file
        )]
        .into();
        place_blobs(&blobs, dir.path()).expect("place the blobs");
        let path = dir.path().join("tmp/deep/a.png");
        assert_eq!(
            std::fs::read(&path).expect("read"),
            b"\x89PNG\r\n\x1a\n".to_vec()
        );
        let mode = std::fs::metadata(&path)
            .expect("metadata")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o644);
    }

    fn client(roots: bool, answer: RootsAnswer) -> ScriptedClient {
        serde_json::from_value(json!({"roots": roots, "roots_answer": answer}))
            .expect("a scripted client")
    }

    #[test]
    fn a_client_declares_roots_only_when_the_scenario_says_so() {
        assert_eq!(capabilities(&ScriptedClient::default()), json!({}));
        assert_eq!(
            capabilities(&client(true, RootsAnswer::Silent)),
            json!({"roots": {"listChanged": true}})
        );
    }

    #[test]
    fn the_answer_to_roots_list_follows_the_scenario() {
        let state = Path::new("/tmp/state");
        assert_eq!(
            roots_reply(&client(true, RootsAnswer::Silent), state, 80),
            None
        );
        let listed = RootsAnswer::List {
            roots: vec![
                json!({"uri": "file://{{state_dir}}/work", "name": "w"}),
                json!({"uri": "http://127.0.0.1:{{port}}/x"}),
            ],
        };
        assert_eq!(
            roots_reply(&client(true, listed), state, 8080),
            Some(json!({"result": {"roots": [
                {"uri": "file:///tmp/state/work", "name": "w"},
                {"uri": "http://127.0.0.1:8080/x"},
            ]}}))
        );
        let failing = RootsAnswer::Error {
            code: -32601,
            message: "no".to_owned(),
        };
        assert_eq!(
            roots_reply(&client(true, failing), state, 80),
            Some(json!({"error": {"code": -32601, "message": "no"}}))
        );
    }

    #[test]
    fn only_a_roots_list_request_gets_an_answer_with_its_own_id() {
        let reply = json!({"result": {"roots": []}});
        for id in [json!(1), json!("a"), json!(0)] {
            let request = json!({"jsonrpc": "2.0", "id": id, "method": "roots/list"});
            let line = roots_answer_line(&request, &reply).expect("an answer");
            assert_eq!(
                serde_json::from_str::<Value>(&line).expect("json"),
                json!({"jsonrpc": "2.0", "id": id, "result": {"roots": []}})
            );
        }
        for other in [
            json!({"jsonrpc": "2.0", "id": 1, "method": "ping"}),
            json!({"jsonrpc": "2.0", "method": "roots/list"}),
            json!({"jsonrpc": "2.0", "method": "notifications/message", "params": {}}),
            json!({"jsonrpc": "2.0", "id": 1, "result": {}}),
            json!("roots/list"),
        ] {
            assert_eq!(roots_answer_line(&other, &reply), None, "{other}");
        }
    }

    #[test]
    fn the_reader_answers_roots_list_at_once_and_still_passes_every_line_on() {
        let output = concat!(
            "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/message\",\"params\":{}}\n",
            "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"roots/list\"}\n",
            "not json at all\n",
            "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"roots/list\"}",
        );
        let (tx, rx) = mpsc::channel();
        let sink: Mutex<Option<Vec<u8>>> = Mutex::new(Some(Vec::new()));
        let reply = json!({"error": {"code": -1, "message": "x"}});
        pump(output.as_bytes(), &tx, Some(&reply), &sink);
        drop(tx);

        let passed: Vec<String> = rx.iter().collect();
        assert_eq!(passed.len(), 4);
        assert_eq!(passed[2], "not json at all");
        let written = sink.lock().expect("lock").take().expect("sink");
        let answers: Vec<Value> = String::from_utf8(written)
            .expect("utf-8")
            .lines()
            .map(|line| serde_json::from_str(line).expect("json"))
            .collect();
        assert_eq!(
            answers,
            [
                json!({"jsonrpc": "2.0", "id": 1, "error": {"code": -1, "message": "x"}}),
                json!({"jsonrpc": "2.0", "id": 2, "error": {"code": -1, "message": "x"}}),
            ]
        );
    }

    #[test]
    fn a_silent_client_writes_nothing_and_a_closed_input_is_not_an_error() {
        let output = "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"roots/list\"}\n";
        let (tx, rx) = mpsc::channel();
        let sink: Mutex<Option<Vec<u8>>> = Mutex::new(Some(Vec::new()));
        pump(output.as_bytes(), &tx, None, &sink);
        assert_eq!(rx.try_iter().count(), 1);
        assert_eq!(sink.lock().expect("lock").as_deref(), Some(&[][..]));

        let closed: Mutex<Option<Vec<u8>>> = Mutex::new(None);
        let reply = json!({"result": {"roots": []}});
        pump(output.as_bytes(), &tx, Some(&reply), &closed);
        assert_eq!(rx.try_iter().count(), 1);
    }

    #[test]
    fn a_file_is_described_by_its_kind_mode_size_and_text() {
        let dir = tempfile::tempdir().expect("temp dir");
        let file = dir.path().join("config.toml");
        std::fs::write(&file, "a = 1\n").expect("write");
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600))
            .expect("set the mode");

        let state = file_state(&file).expect("a file");
        assert!(state.exists && !state.directory);
        assert_eq!(state.mode.as_deref(), Some("0600"));
        assert_eq!(state.bytes, Some(6));
        assert_eq!(state.text.as_deref(), Some("a = 1\n"));

        let folder = file_state(dir.path()).expect("a directory");
        assert!(folder.exists && folder.directory);
        assert_eq!((folder.bytes, folder.text), (None, None));

        let missing = file_state(&dir.path().join("missing")).expect("a missing path");
        assert!(!missing.exists);
        assert_eq!(missing.mode, None);
    }
}
