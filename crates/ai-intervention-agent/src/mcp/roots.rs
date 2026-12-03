//! The workspace folders of the client, from the answer to `roots/list`.
//!
//! The server asks only when the client declared the `roots` capability in `initialize`. It waits
//! for the call that it is part of: the caller sets the deadline, and a call that gives up sends
//! `notifications/cancelled` with the reason `caller cancelled`, as the SDK does. Whatever goes
//! wrong gives no roots, and the prompt is then read against the other allowed folders.
//!
//! The SDK checks the answer twice: against the schema of the protocol, and against its own model
//! of `ListRootsResult`, whose `uri` is a `FileUrl`. A flaw in any root, a `uri` that is no
//! string, a `name` that is no string, or an address that is not a valid `file:` URL, loses all of
//! them. A root that passes but is not a local file, such as `file://host/share`, is left out
//! alone by `file_uri_to_path`.

use std::path::PathBuf;

use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedSender;

use super::backchannel::{Answer, BackChannel};
use super::local_images::paths::file_uri_to_path;

/// `str(FileUrl(uri))`: the address as the `url` crate writes it, or `None` when it is no valid
/// URL or its scheme is not `file`. Pydantic uses the same crate, so the spelling is the same:
/// `file:/x` becomes `file:///x`, `localhost` goes, `..` and `.` are resolved, and a space or a
/// character outside ASCII is escaped.
pub fn normalize_file_url(uri: &str) -> Option<String> {
    let url = url::Url::parse(uri).ok()?;
    (url.scheme() == "file").then(|| without_host_before_drive(&url))
}

/// pydantic-core 2.50 embeds `url` 2.5.8. That version removes the host of a file URL whose path
/// starts with a Windows drive letter, so `file://host/C:/x` is `file:///C:/x`. Version 2.5.9
/// keeps the host. This port uses 2.5.9 and removes the host itself, to spell the address as the
/// SDK does. The parser has rewritten `C|` to `C:` by now, so one form is enough.
fn without_host_before_drive(url: &url::Url) -> String {
    let text = url.as_str().to_owned();
    let first_is_drive = url
        .path_segments()
        .and_then(|mut segments| segments.next())
        .is_some_and(|segment| {
            let bytes = segment.as_bytes();
            bytes.len() == 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
        });
    let host = url.host_str().unwrap_or_default();
    if !first_is_drive || host.is_empty() {
        return text;
    }
    // A file URL has no user name and no port, so the host follows `file://` at once.
    match text.get("file://".len() + host.len()..) {
        Some(rest) => format!("file://{rest}"),
        None => text,
    }
}

fn is_null_or_object(value: Option<&Value>) -> bool {
    matches!(value, None | Some(Value::Null | Value::Object(_)))
}

fn is_null_or_string(value: Option<&Value>) -> bool {
    matches!(value, None | Some(Value::Null | Value::String(_)))
}

/// The addresses of the roots of a valid answer, or `None` when the SDK would refuse it.
fn valid_addresses(result: &Value) -> Option<Vec<String>> {
    let result = result.as_object()?;
    if !is_null_or_object(result.get("_meta")) {
        return None;
    }
    let mut addresses = Vec::new();
    for root in result.get("roots")?.as_array()? {
        let root = root.as_object()?;
        let uri = root.get("uri")?.as_str()?;
        if !is_null_or_string(root.get("name")) || !is_null_or_object(root.get("_meta")) {
            return None;
        }
        addresses.push(normalize_file_url(uri)?);
    }
    Some(addresses)
}

/// The folders of an answer: those roots that name a local path, in the order of the answer.
pub fn roots_from_result(result: &Value) -> Vec<PathBuf> {
    valid_addresses(result)
        .unwrap_or_default()
        .iter()
        .filter_map(|address| file_uri_to_path(address))
        .collect()
}

/// Cancels the request when the call that waits for its answer is dropped before the answer came.
struct Abandon<'a> {
    back: &'a BackChannel,
    out: &'a UnboundedSender<Value>,
    id: i64,
    armed: bool,
}

impl Drop for Abandon<'_> {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        self.back.forget(self.id);
        // The input ends first, and the calls are cancelled after it. The SDK fails the request
        // with a closed connection then, and it sends no cancel. Whether the call sees the closed
        // connection or the cancel first is a race that must not show on the wire.
        if self.back.is_closed() {
            return;
        }
        let _ = self.out.send(json!({
            "jsonrpc": "2.0",
            "method": "notifications/cancelled",
            "params": {"requestId": self.id, "reason": "caller cancelled"},
        }));
    }
}

/// Ask the client for its roots. There is no deadline here. The caller drops the future when it
/// has waited long enough.
pub async fn list(back: &BackChannel, out: &UnboundedSender<Value>) -> Vec<PathBuf> {
    if !back.roots_declared() {
        return Vec::new();
    }
    let (id, answer) = back.register();
    let mut answer = answer;
    if let Ok(Answer::Closed) = answer.try_recv() {
        return Vec::new();
    }
    let mut abandon = Abandon {
        back,
        out,
        id,
        armed: true,
    };
    let _ = out.send(json!({"jsonrpc": "2.0", "id": id, "method": "roots/list"}));
    let outcome = answer.await;
    abandon.armed = false;
    match outcome {
        Ok(Answer::Result(result)) => roots_from_result(&result),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use tokio::sync::mpsc;

    use super::*;

    #[test]
    fn an_address_is_normalized_and_only_file_urls_pass() {
        assert_eq!(
            normalize_file_url("file:///a/b"),
            Some("file:///a/b".to_owned())
        );
        assert_eq!(normalize_file_url("file:/a"), Some("file:///a".to_owned()));
        assert_eq!(
            normalize_file_url("FILE://localhost/a/../b"),
            Some("file:///b".to_owned())
        );
        assert_eq!(
            normalize_file_url("file:///a b"),
            Some("file:///a%20b".to_owned())
        );
        assert_eq!(
            normalize_file_url("file://host/C:/a"),
            Some("file:///C:/a".to_owned())
        );
        assert_eq!(
            normalize_file_url("file://host/c|/a"),
            Some("file:///c:/a".to_owned())
        );
        assert_eq!(
            normalize_file_url("file://host/%43:/a"),
            Some("file://host/%43:/a".to_owned())
        );
        assert_eq!(normalize_file_url("http://x/a"), None);
        assert_eq!(normalize_file_url("/a/b"), None);
        assert_eq!(normalize_file_url(""), None);
    }

    #[test]
    fn one_flaw_loses_every_root_and_a_remote_root_loses_only_itself() {
        let good = json!({"roots": [{"uri": "file:///a", "name": "A"}, {"uri": "file:///b"}]});
        assert_eq!(
            roots_from_result(&good),
            [PathBuf::from("/a"), PathBuf::from("/b")]
        );
        let remote = json!({"roots": [{"uri": "file://host/share"}, {"uri": "file:///b"}]});
        assert_eq!(roots_from_result(&remote), [PathBuf::from("/b")]);
        for flawed in [
            json!({"roots": [{"uri": "file:///a"}, {"uri": "http://x"}]}),
            json!({"roots": [{"uri": "file:///a"}, {"uri": 5}]}),
            json!({"roots": [{"uri": "file:///a", "name": 5}]}),
            json!({"roots": [{"uri": "file:///a", "_meta": []}]}),
            json!({"roots": [{"uri": "file:///a"}, "x"]}),
            json!({"roots": {}}),
            json!({"_meta": 1, "roots": []}),
            json!({}),
        ] {
            assert_eq!(
                roots_from_result(&flawed),
                Vec::<PathBuf>::new(),
                "{flawed}"
            );
        }
    }

    #[tokio::test(start_paused = true)]
    async fn no_request_leaves_when_the_client_declared_no_roots() {
        let back = BackChannel::default();
        let (out, mut sent) = mpsc::unbounded_channel();
        // A client that declared nothing is never asked. If that rule broke, `list` would wait for
        // an answer that never comes, and the deadline turns the hang into a failure.
        let roots = tokio::time::timeout(std::time::Duration::from_secs(60), list(&back, &out))
            .await
            .expect("the list ends at once");
        assert!(roots.is_empty());
        assert!(sent.try_recv().is_err());
    }

    #[tokio::test]
    async fn the_answer_of_the_client_is_the_list() {
        let back = BackChannel::default();
        back.declare_roots(true);
        let (out, mut sent) = mpsc::unbounded_channel();
        let ask = list(&back, &out);
        let answer = async {
            let request = sent.recv().await.expect("the request");
            assert_eq!(
                request,
                json!({"jsonrpc": "2.0", "id": 1, "method": "roots/list"})
            );
            back.resolve(
                &json!(1),
                Answer::Result(json!({"roots": [{"uri": "file:///w"}]})),
            );
        };
        let (roots, ()) = tokio::join!(ask, answer);
        assert_eq!(roots, [PathBuf::from("/w")]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_call_that_gives_up_cancels_its_request() {
        let back = BackChannel::default();
        back.declare_roots(true);
        let (out, mut sent) = mpsc::unbounded_channel();
        let waited =
            tokio::time::timeout(std::time::Duration::from_secs(3), list(&back, &out)).await;
        assert!(waited.is_err());
        assert_eq!(
            sent.recv().await,
            Some(json!({"jsonrpc": "2.0", "id": 1, "method": "roots/list"}))
        );
        assert_eq!(
            sent.recv().await,
            Some(json!({
                "jsonrpc": "2.0",
                "method": "notifications/cancelled",
                "params": {"requestId": 1, "reason": "caller cancelled"},
            }))
        );
        back.resolve(&json!(1), Answer::Error);
    }

    #[tokio::test]
    async fn a_call_dropped_after_the_input_ended_sends_no_cancel() {
        let back = BackChannel::default();
        back.declare_roots(true);
        let (out, mut sent) = mpsc::unbounded_channel();
        {
            let mut ask = std::pin::pin!(list(&back, &out));
            // One poll lets the request leave, and the future waits for the answer.
            tokio::select! {
                biased;
                _ = &mut ask => panic!("nobody answered"),
                () = tokio::task::yield_now() => {}
            }
            // The input ends, and the call is dropped before it reads the closed answer.
            back.close();
        }
        assert_eq!(
            sent.try_recv().ok(),
            Some(json!({"jsonrpc": "2.0", "id": 1, "method": "roots/list"}))
        );
        assert!(sent.try_recv().is_err());
    }

    #[tokio::test]
    async fn an_error_answer_and_a_closed_connection_give_no_roots_and_no_cancel() {
        let back = BackChannel::default();
        back.declare_roots(true);
        let (out, mut sent) = mpsc::unbounded_channel();
        let ask = list(&back, &out);
        let answer = async {
            sent.recv().await.expect("the request");
            back.resolve(&json!(1), Answer::Error);
        };
        let (roots, ()) = tokio::join!(ask, answer);
        assert!(roots.is_empty());
        assert!(sent.try_recv().is_err());

        back.close();
        assert!(list(&back, &out).await.is_empty());
        assert!(sent.try_recv().is_err());
    }
}
