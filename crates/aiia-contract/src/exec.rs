//! Run a scenario against a live server and write down what happened.

use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader, Read as _};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, anyhow, bail};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use regex::Regex;
use reqwest::blocking::{Client, multipart};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::fake_bark::{Rig, Seen};
use crate::scenario::{
    BarkLog, ConfigFileStep, Decode, ExpectExit, Part, RawStep, RequestStep, Scenario, SseCollect,
    SseOpen, Step,
};
use crate::server::Server;
use crate::transcript::{Body, Context, Exchange, Response, SentRequest, SseEvent, Transcript};

/// Bodies larger than this, and all non-text bodies, are stored as a digest.
const TEXT_LIMIT: usize = 256 * 1024;

/// How far past a multiple the `align` step stops, so that the clock of the server has crossed
/// the multiple as well.
const ALIGN_MARGIN_MS: u64 = 30;

fn clock_millis() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| u64::try_from(since.as_millis()).unwrap_or(0))
}

/// The wait that brings `now_ms` just past the next multiple of `period_ms`.
fn until_next_multiple(now_ms: u64, period_ms: u64) -> u64 {
    period_ms - now_ms % period_ms + ALIGN_MARGIN_MS
}

/// The record of a look into the log of the fake Bark server. It is an exchange with the method
/// `BARK`, so a transcript shows pushes next to the requests that caused them.
fn bark_exchange(step: &BarkLog, seen: &[Seen]) -> Exchange {
    let requests: Vec<Value> = seen.iter().map(logged_push).collect();
    Exchange {
        step: step.id.clone(),
        request: SentRequest {
            method: "BARK".to_owned(),
            path: String::new(),
            headers: BTreeMap::new(),
            body: None,
        },
        response: Response {
            status: 200,
            headers: Vec::new(),
            body: Body::Json {
                value: json!({
                    "requests": requests,
                    "timed_out": seen.len() < step.requests,
                }),
            },
        },
    }
}

/// One push as a golden file shows it. A body that is JSON is shown as JSON, which a person can
/// read. White space and the order of keys are lost that way, but the logged `content-length`
/// still says how long the text was.
fn logged_push(push: &Seen) -> Value {
    let mut entry = push.to_value();
    if let Ok(parsed) = serde_json::from_str::<Value>(&push.body) {
        entry["body"] = parsed;
    }
    entry
}

/// Run the steps of `scenario` against `server`. `bark` is the fake Bark server of the scenario,
/// when it has one.
pub fn run_scenario(
    server: &Server,
    scenario: &Scenario,
    recorded_with: &str,
    bark: Option<&Rig>,
) -> Result<Transcript> {
    let mut runner = Runner::new(server, bark)?;
    let mut aborted = None;
    for step in &scenario.steps {
        if let Err(err) = runner.step(step) {
            aborted = Some(format!("{err:#}"));
            break;
        }
    }
    Ok(Transcript {
        scenario: scenario.name.clone(),
        recorded_with: recorded_with.to_owned(),
        context: Context {
            base_url: server.base_url.clone(),
            port: server.port,
            state_dir: server.state_dir().display().to_string(),
            vars: runner.vars,
        },
        exchanges: runner.exchanges,
        aborted,
    })
}

struct Runner<'a> {
    server: &'a Server,
    bark: Option<&'a Rig>,
    http: Client,
    vars: BTreeMap<String, String>,
    streams: HashMap<String, Stream>,
    exchanges: Vec<Exchange>,
    placeholder: Regex,
    /// The round of a `repeat` step that is being sent. `{{repeat}}` reads it.
    repeat_round: Option<u32>,
}

struct Stream {
    events: Arc<Mutex<Vec<SseEvent>>>,
    status: u16,
}

struct Reply {
    status: u16,
    headers: Vec<(String, String)>,
    bytes: Vec<u8>,
}

impl<'a> Runner<'a> {
    fn new(server: &'a Server, bark: Option<&'a Rig>) -> Result<Self> {
        let http = Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .user_agent("aiia-contract/1")
            .timeout(Duration::from_secs(30))
            .build()?;
        Ok(Self {
            server,
            bark,
            http,
            vars: bark.map(|rig| rig.vars().clone()).unwrap_or_default(),
            streams: HashMap::new(),
            exchanges: Vec::new(),
            placeholder: Regex::new(r"\{\{\s*([A-Za-z0-9_]+)\s*\}\}")?,
            repeat_round: None,
        })
    }

    fn step(&mut self, step: &Step) -> Result<()> {
        match step {
            Step::Request(r) => self.request(r),
            Step::SseOpen(o) => self.sse_open(o),
            Step::SseCollect(c) => self.sse_collect(c),
            Step::Sleep { ms } => {
                std::thread::sleep(Duration::from_millis(*ms));
                Ok(())
            }
            Step::Align { period_ms } => {
                std::thread::sleep(Duration::from_millis(until_next_multiple(
                    clock_millis(),
                    *period_ms,
                )));
                Ok(())
            }
            Step::Raw(r) => self.raw(r),
            Step::ExpectExit(e) => self.expect_exit(e),
            Step::BarkLog(log) => self.bark_log(log),
            Step::ConfigFile(c) => self.config_file(c),
        }
    }

    /// Wait for the process to end by itself and record its exit code. A process that is still
    /// running when the time is up is an error: nothing sensible can follow.
    fn expect_exit(&mut self, step: &ExpectExit) -> Result<()> {
        let code = self
            .server
            .wait_for_exit(Duration::from_millis(step.timeout_ms))
            .ok_or_else(|| {
                anyhow!(
                    "step {}: the server was still running after {} ms",
                    step.id,
                    step.timeout_ms
                )
            })?;
        self.exchanges.push(Exchange {
            step: step.id.clone(),
            request: SentRequest {
                method: "EXIT".to_owned(),
                path: String::new(),
                headers: BTreeMap::new(),
                body: None,
            },
            response: Response {
                status: 0,
                headers: Vec::new(),
                body: Body::Json {
                    value: serde_json::json!({ "exited": true, "code": code }),
                },
            },
        });
        Ok(())
    }

    fn bark_log(&mut self, step: &BarkLog) -> Result<()> {
        let rig = self.bark.with_context(|| {
            format!("step {}: the scenario starts no fake Bark server", step.id)
        })?;
        let seen = rig
            .server()
            .wait_for(step.requests, Duration::from_millis(step.timeout_ms));
        self.exchanges.push(bark_exchange(step, &seen));
        Ok(())
    }

    fn raw(&mut self, step: &RawStep) -> Result<()> {
        let (bytes, shown) = match (&step.text, &step.base64) {
            (Some(text), None) => {
                let text = self.subst(text)?;
                (text.clone().into_bytes(), Value::String(text))
            }
            (None, Some(b64)) => {
                let bytes = B64.decode(b64).context("decode base64 raw bytes")?;
                let shown = Value::String(format!("<{} bytes>", bytes.len()));
                (bytes, shown)
            }
            _ => bail!("step {:?} needs exactly one of text and base64", step.id),
        };
        let response = crate::raw::talk(
            self.server.port,
            &bytes,
            Duration::from_millis(step.timeout_ms),
        )
        .with_context(|| format!("step {}: raw bytes", step.id))?;
        self.exchanges.push(Exchange {
            step: step.id.clone(),
            request: SentRequest {
                method: "RAW".to_owned(),
                path: String::new(),
                headers: BTreeMap::new(),
                body: Some(shown),
            },
            response,
        });
        Ok(())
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
            "port" => Some(self.server.port.to_string()),
            "base_url" => Some(self.server.base_url.clone()),
            "host" => Some("127.0.0.1".to_owned()),
            "repeat" => self.repeat_round.map(|round| round.to_string()),
            "state_dir" => Some(self.server.state_dir().display().to_string()),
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

    fn headers(
        &self,
        raw: &BTreeMap<String, String>,
    ) -> Result<(HeaderMap, BTreeMap<String, String>)> {
        let mut map = HeaderMap::new();
        let mut shown = BTreeMap::new();
        for (k, v) in raw {
            let v = self.subst(v)?;
            map.insert(
                HeaderName::from_bytes(k.as_bytes())
                    .with_context(|| format!("header name {k:?}"))?,
                HeaderValue::from_str(&v).with_context(|| format!("header value for {k:?}"))?,
            );
            shown.insert(k.clone(), v);
        }
        Ok((map, shown))
    }

    fn request(&mut self, step: &RequestStep) -> Result<()> {
        let times = step.repeat.unwrap_or(1);
        for n in 0..times {
            self.repeat_round = step.repeat.map(|_| n);
            let label = if step.repeat.is_some() {
                format!("{}#{n}", step.id)
            } else {
                step.id.clone()
            };
            let path = self.subst(&step.path)?;
            let (headers, shown_headers) = self.headers(&step.headers)?;
            let method = reqwest::Method::from_bytes(step.method.to_ascii_uppercase().as_bytes())
                .with_context(|| format!("method {:?}", step.method))?;
            let url = format!("{}{}", self.server.base_url, path);
            let mut req = self.http.request(method, &url).headers(headers);
            let mut shown_body: Option<Value> = None;

            if let Some(json) = &step.json {
                let json = self.subst_json(json)?;
                req = req.json(&json);
                shown_body = Some(json);
            } else if let Some(form) = &step.form {
                let form: BTreeMap<String, String> = form
                    .iter()
                    .map(|(k, v)| Ok((k.clone(), self.subst(v)?)))
                    .collect::<Result<_>>()?;
                shown_body = Some(serde_json::to_value(&form)?);
                req = req.form(&form);
            } else if let Some(parts) = &step.multipart {
                let (form, shown) = self.multipart(parts)?;
                req = req.multipart(form);
                shown_body = Some(shown);
            } else if let Some(text) = &step.text {
                let text = self.subst(text)?;
                shown_body = Some(Value::String(text.clone()));
                req = req.body(text);
            } else if let Some(b64) = &step.base64 {
                let bytes = B64.decode(b64).context("decode base64 body")?;
                shown_body = Some(Value::String(format!("<{} bytes>", bytes.len())));
                req = req.body(bytes);
            }

            let reply =
                send(req).with_context(|| format!("step {label}: {} {path}", step.method))?;
            let exchange = Exchange {
                step: label.clone(),
                request: SentRequest {
                    method: step.method.to_ascii_uppercase(),
                    path,
                    headers: shown_headers,
                    body: shown_body,
                },
                response: reply
                    .into_response(step.decode)
                    .with_context(|| format!("step {label}: decode the response"))?,
            };
            let last = n + 1 == times;
            let captures = if last { Some(&step.capture) } else { None };
            let capture_result = match captures {
                Some(wanted) => self.capture(&exchange.response, wanted, &label),
                None => Ok(()),
            };
            if step.keep_last.is_none_or(|keep| times - n <= keep) {
                self.exchanges.push(exchange);
            }
            capture_result?;
        }
        self.repeat_round = None;
        Ok(())
    }

    fn multipart(&self, parts: &[Part]) -> Result<(multipart::Form, Value)> {
        let mut form = multipart::Form::new();
        let mut shown = Vec::new();
        for part in parts {
            if let Some(bytes) = part.file_bytes()? {
                shown.push(serde_json::json!({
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
                shown.push(serde_json::json!({ "name": part.name, "value": value }));
                form = form.text(part.name.clone(), value);
            }
        }
        Ok((form, Value::Array(shown)))
    }

    fn capture(
        &mut self,
        response: &Response,
        wanted: &BTreeMap<String, String>,
        step: &str,
    ) -> Result<()> {
        for (name, source) in wanted {
            let found = if let Some(header) = source.strip_prefix("header:") {
                response
                    .header_values(header)
                    .first()
                    .map(|v| (*v).to_owned())
            } else if let Body::Json { value } = &response.body {
                json_path(value, source).map(|v| match v {
                    Value::String(s) => s.clone(),
                    other => other.to_string(),
                })
            } else {
                None
            };
            match found {
                Some(v) => {
                    self.vars.insert(name.clone(), v);
                }
                None => bail!(
                    "step {step}: capture {name:?} ({source}) found nothing in the response (status {})",
                    response.status
                ),
            }
        }
        Ok(())
    }

    fn sse_open(&mut self, open: &SseOpen) -> Result<()> {
        let path = self.subst(&open.path)?;
        let (mut headers, shown_headers) = self.headers(&open.headers)?;
        headers
            .entry(reqwest::header::ACCEPT)
            .or_insert(HeaderValue::from_static("text/event-stream"));
        let url = format!("{}{}", self.server.base_url, path);
        // No overall timeout: the stream stays open until the server stops.
        let client = Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .user_agent("aiia-contract/1")
            .build()?;
        let response = client
            .get(&url)
            .headers(headers)
            .send()
            .with_context(|| format!("open stream {}", open.id))?;
        let status = response.status().as_u16();
        let header_list = header_pairs(response.headers());
        let events = Arc::new(Mutex::new(Vec::new()));
        let body = if status == 200 {
            let sink = Arc::clone(&events);
            std::thread::spawn(move || read_events(response, &sink));
            Body::Empty
        } else {
            let bytes = response.bytes().map(|b| b.to_vec()).unwrap_or_default();
            classify(&header_list, &bytes)
        };
        self.streams
            .insert(open.id.clone(), Stream { events, status });
        self.exchanges.push(Exchange {
            step: open.id.clone(),
            request: SentRequest {
                method: "GET".into(),
                path,
                headers: shown_headers,
                body: None,
            },
            response: Response {
                status,
                headers: header_list,
                body,
            },
        });
        Ok(())
    }

    fn sse_collect(&mut self, collect: &SseCollect) -> Result<()> {
        let stream = self
            .streams
            .get(&collect.stream)
            .ok_or_else(|| anyhow!("stream {:?} is not open", collect.stream))?;
        let deadline = Instant::now() + Duration::from_millis(collect.timeout_ms);
        let mut timed_out = false;
        loop {
            let have = stream
                .events
                .lock()
                .map_err(|_| anyhow!("stream lock"))?
                .len();
            if have >= collect.events {
                break;
            }
            if Instant::now() >= deadline {
                timed_out = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let taken: Vec<SseEvent> = {
            let mut guard = stream.events.lock().map_err(|_| anyhow!("stream lock"))?;
            let n = guard.len().min(collect.events);
            guard.drain(..n).collect()
        };
        self.exchanges.push(Exchange {
            step: collect.id.clone(),
            request: SentRequest {
                method: "SSE".into(),
                path: collect.stream.clone(),
                headers: BTreeMap::new(),
                body: None,
            },
            response: Response {
                status: stream.status,
                headers: Vec::new(),
                body: Body::Sse {
                    events: taken,
                    timed_out,
                },
            },
        });
        Ok(())
    }

    /// Read `config.toml` from the state directory. A file that is gone is a 404. One that is
    /// not UTF-8 is stored as a digest.
    fn config_file(&mut self, step: &ConfigFileStep) -> Result<()> {
        let path = self.server.state_dir().join("config.toml");
        let (status, body) = match std::fs::read(&path) {
            Ok(bytes) => match String::from_utf8(bytes) {
                Ok(text) => match &step.section {
                    None => (200, Body::Text { text }),
                    Some(name) => match table_text(&text, name) {
                        Some(text) => (200, Body::Text { text }),
                        None => (404, Body::Empty),
                    },
                },
                Err(not_text) => {
                    let bytes = not_text.into_bytes();
                    let sha256 = hex(&Sha256::digest(&bytes));
                    (
                        200,
                        Body::Digest {
                            len: bytes.len(),
                            sha256,
                        },
                    )
                }
            },
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => (404, Body::Empty),
            Err(err) => return Err(err).with_context(|| format!("read {}", path.display())),
        };
        self.exchanges.push(Exchange {
            step: step.id.clone(),
            request: SentRequest {
                method: "FILE".to_owned(),
                path: "config.toml".to_owned(),
                headers: BTreeMap::new(),
                body: None,
            },
            response: Response {
                status,
                headers: Vec::new(),
                body,
            },
        });
        Ok(())
    }
}

/// The lines of the table `[name]`: its header and what follows up to the next table line. The
/// comment lines before the next table belong to it, since they are in the same run of lines.
fn table_text(text: &str, name: &str) -> Option<String> {
    let header = format!("[{name}]");
    let mut lines = text.split_inclusive('\n');
    let mut table = String::from(lines.by_ref().find(|line| line.trim_end() == header)?);
    for line in lines {
        if line.starts_with('[') {
            break;
        }
        table.push_str(line);
    }
    Some(table)
}

fn send(req: reqwest::blocking::RequestBuilder) -> Result<Reply> {
    let response = req.send()?;
    let status = response.status().as_u16();
    let headers = header_pairs(response.headers());
    let bytes = response.bytes()?.to_vec();
    Ok(Reply {
        status,
        headers,
        bytes,
    })
}

impl Reply {
    fn into_response(self, decode: Option<Decode>) -> Result<Response> {
        let (bytes, decoded) = match decode {
            Some(wanted) => decode_body(wanted, &self.headers, self.bytes)?,
            None => (self.bytes, false),
        };
        let body = classify_body(&self.headers, &bytes, decoded);
        Ok(Response {
            status: self.status,
            headers: self.headers,
            body,
        })
    }
}

/// Undo the response's content encoding when the step asks for it.
///
/// Returns the bytes and whether they were decoded. A body without an encoding, or with an
/// encoding the step did not ask for, comes back untouched. A body that claims an encoding it
/// does not hold is an error: the server sent corrupt data.
pub fn decode_body(
    wanted: Decode,
    headers: &[(String, String)],
    bytes: Vec<u8>,
) -> Result<(Vec<u8>, bool)> {
    let encoding = headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("content-encoding"))
        .map(|(_, v)| v.trim().to_ascii_lowercase());
    if bytes.is_empty() {
        return Ok((bytes, false));
    }
    let codec = match (wanted, encoding.as_deref()) {
        (Decode::Auto | Decode::Gzip, Some("gzip" | "x-gzip")) => Decode::Gzip,
        (Decode::Auto | Decode::Deflate, Some("deflate")) => Decode::Deflate,
        (Decode::Auto | Decode::Br, Some("br")) => Decode::Br,
        (Decode::Auto | Decode::Zstd, Some("zstd")) => Decode::Zstd,
        _ => return Ok((bytes, false)),
    };
    let mut out = Vec::new();
    let result = match codec {
        Decode::Gzip => flate2::read::MultiGzDecoder::new(bytes.as_slice()).read_to_end(&mut out),
        Decode::Deflate => {
            // HTTP `deflate` is the zlib format. Some servers send the raw stream instead.
            flate2::read::ZlibDecoder::new(bytes.as_slice())
                .read_to_end(&mut out)
                .or_else(|_| {
                    out.clear();
                    flate2::read::DeflateDecoder::new(bytes.as_slice()).read_to_end(&mut out)
                })
        }
        Decode::Br => brotli::Decompressor::new(bytes.as_slice(), 4096).read_to_end(&mut out),
        Decode::Zstd => match ruzstd::decoding::StreamingDecoder::new(bytes.as_slice()) {
            Ok(mut decoder) => decoder.read_to_end(&mut out),
            Err(err) => Err(std::io::Error::other(err.to_string())),
        },
        Decode::Auto => unreachable!("auto resolves to a codec above"),
    };
    result.with_context(|| {
        format!(
            "the body claims `Content-Encoding: {}` but does not decode",
            encoding.unwrap_or_default()
        )
    })?;
    Ok((out, true))
}

fn header_pairs(map: &HeaderMap) -> Vec<(String, String)> {
    map.iter()
        .map(|(k, v)| {
            (
                k.as_str().to_owned(),
                String::from_utf8_lossy(v.as_bytes()).into_owned(),
            )
        })
        .collect()
}

/// Turn raw bytes into the stored body form.
pub fn classify(headers: &[(String, String)], bytes: &[u8]) -> Body {
    classify_body(headers, bytes, false)
}

/// Like [`classify`]. `decoded` says that `bytes` came out of the content encoding the headers
/// name, so they count as plain.
fn classify_body(headers: &[(String, String)], bytes: &[u8], decoded: bool) -> Body {
    if bytes.is_empty() {
        return Body::Empty;
    }
    let content_type = headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("content-type"))
        .map(|(_, v)| v.to_ascii_lowercase())
        .unwrap_or_default();
    let is_text = content_type.starts_with("text/")
        || content_type.contains("json")
        || content_type.contains("javascript")
        || content_type.contains("xml")
        || content_type.starts_with("application/x-www-form-urlencoded");
    let encoded = !decoded
        && headers.iter().any(|(k, v)| {
            k.eq_ignore_ascii_case("content-encoding") && !v.eq_ignore_ascii_case("identity")
        });
    if is_text
        && !encoded
        && bytes.len() <= TEXT_LIMIT
        && let Ok(text) = std::str::from_utf8(bytes)
    {
        if content_type.contains("json")
            && let Ok(value) = serde_json::from_str::<Value>(text)
        {
            return Body::Json { value };
        }
        return Body::Text {
            text: text.to_owned(),
        };
    }
    Body::Digest {
        len: bytes.len(),
        sha256: hex(&Sha256::digest(bytes)),
    }
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

/// Read `text/event-stream` into events until the connection ends.
fn read_events(response: reqwest::blocking::Response, sink: &Arc<Mutex<Vec<SseEvent>>>) {
    let mut reader = BufReader::new(response);
    let mut event: Option<String> = None;
    let mut id: Option<String> = None;
    let mut data: Vec<String> = Vec::new();
    let mut line = String::new();
    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        let text = line.trim_end_matches(['\r', '\n']);
        if text.is_empty() {
            if !data.is_empty() || event.is_some() {
                let joined = data.join("\n");
                let value = serde_json::from_str::<Value>(&joined).unwrap_or(Value::String(joined));
                if let Ok(mut guard) = sink.lock() {
                    guard.push(SseEvent {
                        event: event.take(),
                        id: id.take(),
                        data: value,
                    });
                }
            }
            event = None;
            id = None;
            data.clear();
        } else if text.starts_with(':') {
            // A comment line: keep-alive. It carries no event.
        } else if let Some((field, value)) = text.split_once(':') {
            let value = value.strip_prefix(' ').unwrap_or(value);
            match field {
                "event" => event = Some(value.to_owned()),
                "id" => id = Some(value.to_owned()),
                "data" => data.push(value.to_owned()),
                _ => {}
            }
        }
    }
}

/// Evaluate `$.a.b[0].c` on a JSON value.
pub fn json_path<'v>(value: &'v Value, path: &str) -> Option<&'v Value> {
    let rest = path.strip_prefix('$')?;
    let mut current = value;
    let mut chars = rest.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '.' => {
                let mut key = String::new();
                while let Some(&n) = chars.peek() {
                    if n == '.' || n == '[' {
                        break;
                    }
                    key.push(n);
                    chars.next();
                }
                current = current.get(&key)?;
            }
            '[' => {
                let mut idx = String::new();
                for n in chars.by_ref() {
                    if n == ']' {
                        break;
                    }
                    idx.push(n);
                }
                current = current.get(idx.parse::<usize>().ok()?)?;
            }
            _ => return None,
        }
    }
    Some(current)
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    use super::*;

    const TEXT: &str = "The quick brown fox jumps over the lazy dog. The quick brown fox again.";

    fn headers(encoding: Option<&str>) -> Vec<(String, String)> {
        let mut list = vec![(
            "content-type".to_owned(),
            "text/plain; charset=utf-8".to_owned(),
        )];
        if let Some(encoding) = encoding {
            list.push(("content-encoding".to_owned(), encoding.to_owned()));
        }
        list
    }

    fn gzip(data: &[u8]) -> Vec<u8> {
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(data).expect("gzip write");
        encoder.finish().expect("gzip finish")
    }

    fn zlib(data: &[u8]) -> Vec<u8> {
        let mut encoder =
            flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(data).expect("zlib write");
        encoder.finish().expect("zlib finish")
    }

    fn raw_deflate(data: &[u8]) -> Vec<u8> {
        let mut encoder =
            flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(data).expect("deflate write");
        encoder.finish().expect("deflate finish")
    }

    fn brotli(data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut writer = brotli::CompressorWriter::new(&mut out, 4096, 5, 22);
            writer.write_all(data).expect("brotli write");
        }
        out
    }

    fn zstd(data: &[u8]) -> Vec<u8> {
        ruzstd::encoding::compress_to_vec(data, ruzstd::encoding::CompressionLevel::Fastest)
    }

    #[test]
    fn auto_decodes_every_codec() {
        let cases: [(&str, Vec<u8>); 5] = [
            ("gzip", gzip(TEXT.as_bytes())),
            ("deflate", zlib(TEXT.as_bytes())),
            ("br", brotli(TEXT.as_bytes())),
            ("zstd", zstd(TEXT.as_bytes())),
            ("x-gzip", gzip(TEXT.as_bytes())),
        ];
        for (name, encoded) in cases {
            let (bytes, decoded) =
                decode_body(Decode::Auto, &headers(Some(name)), encoded).expect(name);
            assert!(decoded, "{name} is decoded");
            assert_eq!(bytes, TEXT.as_bytes(), "{name} round trip");
        }
    }

    #[test]
    fn deflate_accepts_a_raw_stream() {
        let (bytes, decoded) = decode_body(
            Decode::Deflate,
            &headers(Some("deflate")),
            raw_deflate(TEXT.as_bytes()),
        )
        .expect("raw deflate");
        assert!(decoded);
        assert_eq!(bytes, TEXT.as_bytes());
    }

    #[test]
    fn a_named_codec_decodes_only_its_own_encoding() {
        let encoded = brotli(TEXT.as_bytes());
        let (bytes, decoded) =
            decode_body(Decode::Gzip, &headers(Some("br")), encoded.clone()).expect("gzip asked");
        assert!(!decoded, "a gzip step leaves a br body alone");
        assert_eq!(bytes, encoded);
        let (_, decoded) = decode_body(Decode::Br, &headers(Some("br")), encoded).expect("br");
        assert!(decoded);
    }

    #[test]
    fn a_body_without_an_encoding_is_not_touched() {
        for list in [headers(None), headers(Some("identity"))] {
            let (bytes, decoded) =
                decode_body(Decode::Auto, &list, TEXT.as_bytes().to_vec()).expect("plain");
            assert!(!decoded);
            assert_eq!(bytes, TEXT.as_bytes());
        }
    }

    #[test]
    fn a_body_that_does_not_hold_its_encoding_is_an_error() {
        for name in ["gzip", "deflate", "br", "zstd"] {
            let err = decode_body(Decode::Auto, &headers(Some(name)), b"plain text".to_vec())
                .expect_err(name);
            assert!(
                format!("{err:#}").contains(name),
                "{name} error names the encoding: {err:#}"
            );
        }
    }

    #[test]
    fn a_decoded_body_is_stored_as_plain_text() {
        let reply = |decode| {
            Reply {
                status: 200,
                headers: headers(Some("gzip")),
                bytes: gzip(TEXT.as_bytes()),
            }
            .into_response(decode)
            .expect("response")
            .body
        };
        assert_eq!(
            reply(Some(Decode::Auto)),
            Body::Text {
                text: TEXT.to_owned()
            }
        );
        assert!(matches!(reply(None), Body::Digest { .. }));
    }

    #[test]
    fn an_empty_body_stays_empty() {
        let response = Reply {
            status: 304,
            headers: headers(Some("gzip")),
            bytes: Vec::new(),
        }
        .into_response(Some(Decode::Auto))
        .expect("response");
        assert_eq!(response.body, Body::Empty);
    }

    const CONFIG: &str = "# top\n[a]\nx = 1\n# about b\n[b]\ny = 2\n\n[[c]]\nz = 3\n";

    #[test]
    fn a_table_runs_to_the_next_table_line() {
        assert_eq!(
            table_text(CONFIG, "a").as_deref(),
            Some("[a]\nx = 1\n# about b\n")
        );
        assert_eq!(table_text(CONFIG, "b").as_deref(), Some("[b]\ny = 2\n\n"));
    }

    #[test]
    fn a_table_that_is_not_there_is_none() {
        assert_eq!(table_text(CONFIG, "missing"), None);
        assert_eq!(table_text(CONFIG, "c"), None, "[[c]] is another thing");
    }

    #[test]
    fn the_last_table_runs_to_the_end_of_the_text() {
        assert_eq!(table_text("[a]\nx = 1", "a").as_deref(), Some("[a]\nx = 1"));
    }

    #[test]
    fn align_stops_just_past_the_next_multiple() {
        assert_eq!(until_next_multiple(10_250, 1_000), 750 + ALIGN_MARGIN_MS);
        assert_eq!(until_next_multiple(10_000, 1_000), 1_000 + ALIGN_MARGIN_MS);
        assert_eq!(until_next_multiple(59_999, 60_000), 1 + ALIGN_MARGIN_MS);
    }

    fn push(body: &str) -> Seen {
        Seen {
            method: "POST".to_owned(),
            path: "/push".to_owned(),
            headers: vec![("host".to_owned(), "127.0.0.1:1".to_owned())],
            body: body.to_owned(),
        }
    }

    fn log(requests: usize) -> BarkLog {
        BarkLog {
            id: "pushes".to_owned(),
            requests,
            timeout_ms: 100,
        }
    }

    #[test]
    fn a_look_into_the_bark_log_is_an_exchange_with_the_method_bark() {
        let exchange = bark_exchange(
            &log(2),
            &[push("{\"title\":\"a\",\"n\":1}"), push("not json")],
        );
        assert_eq!(exchange.step, "pushes");
        assert_eq!(exchange.request.method, "BARK");
        assert_eq!(exchange.response.status, 200);
        let Body::Json { value } = exchange.response.body else {
            panic!("not a JSON body");
        };
        assert_eq!(value["timed_out"], false);
        assert_eq!(value["requests"][0]["body"], json!({"title": "a", "n": 1}));
        assert_eq!(
            value["requests"][0]["headers"],
            json!({"host": "127.0.0.1:1"})
        );
        assert_eq!(value["requests"][1]["body"], "not json");
    }

    #[test]
    fn fewer_pushes_than_awaited_is_a_timeout_and_more_is_not() {
        let timed_out = |exchange: Exchange| match exchange.response.body {
            Body::Json { value } => value["timed_out"].as_bool(),
            other => panic!("not a JSON body: {other:?}"),
        };
        assert_eq!(timed_out(bark_exchange(&log(1), &[])), Some(true));
        assert_eq!(timed_out(bark_exchange(&log(0), &[])), Some(false));
        assert_eq!(
            timed_out(bark_exchange(&log(1), &[push("1"), push("2")])),
            Some(false)
        );
    }
}
