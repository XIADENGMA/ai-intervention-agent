//! Run a scenario against a live server and write down what happened.

use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, anyhow, bail};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use regex::Regex;
use reqwest::blocking::{Client, multipart};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::scenario::{Part, RawStep, RequestStep, Scenario, SseCollect, SseOpen, Step};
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

pub fn run_scenario(
    server: &Server,
    scenario: &Scenario,
    recorded_with: &str,
) -> Result<Transcript> {
    let mut runner = Runner::new(server)?;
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
    http: Client,
    vars: BTreeMap<String, String>,
    streams: HashMap<String, Stream>,
    exchanges: Vec<Exchange>,
    placeholder: Regex,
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
    fn new(server: &'a Server) -> Result<Self> {
        let http = Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .user_agent("aiia-contract/1")
            .timeout(Duration::from_secs(30))
            .build()?;
        Ok(Self {
            server,
            http,
            vars: BTreeMap::new(),
            streams: HashMap::new(),
            exchanges: Vec::new(),
            placeholder: Regex::new(r"\{\{\s*([A-Za-z0-9_]+)\s*\}\}")?,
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
        }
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
                response: reply.into_response(),
            };
            let last = n + 1 == times;
            let captures = if last { Some(&step.capture) } else { None };
            let capture_result = match captures {
                Some(wanted) => self.capture(&exchange.response, wanted, &label),
                None => Ok(()),
            };
            self.exchanges.push(exchange);
            capture_result?;
        }
        Ok(())
    }

    fn multipart(&self, parts: &[Part]) -> Result<(multipart::Form, Value)> {
        let mut form = multipart::Form::new();
        let mut shown = Vec::new();
        for part in parts {
            if let Some(b64) = &part.base64 {
                let bytes = B64.decode(b64).context("decode multipart base64")?;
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
    fn into_response(self) -> Response {
        let body = classify(&self.headers, &self.bytes);
        Response {
            status: self.status,
            headers: self.headers,
            body,
        }
    }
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
    let encoded = headers.iter().any(|(k, v)| {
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
    use super::*;

    #[test]
    fn align_stops_just_past_the_next_multiple() {
        assert_eq!(until_next_multiple(10_250, 1_000), 750 + ALIGN_MARGIN_MS);
        assert_eq!(until_next_multiple(10_000, 1_000), 1_000 + ALIGN_MARGIN_MS);
        assert_eq!(until_next_multiple(59_999, 60_000), 1 + ALIGN_MARGIN_MS);
    }
}
