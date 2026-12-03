//! `flask-compress`, as the Web UI configures it.
//!
//! The Python server registers the extension after CORS and before the rate limiter and the
//! security hooks. Flask runs `after_request` hooks in reverse order, so the extension sees the
//! headers of the later hooks and only CORS runs after it. [`after_request`] is that hook. It adds
//! `Accept-Encoding` to `Vary`, picks an algorithm from the request, and compresses the body when
//! the answer qualifies. The rules are the extension's own, including the ones that look like
//! mistakes:
//!
//! * `gzip;q=0` still counts as a candidate, because only the key `0.0` is looked up.
//! * An answer is streamed when it carries a file. Streamed answers get `zstd`, `br` or
//!   `deflate`, never `gzip`. Answers held in memory, such as pages, may also get `gzip`.
//! * A 206 is compressed like a 200 when it is big enough.
//! * A strong `ETag` gets the algorithm appended inside the quotes, so `"abc"` becomes
//!   `"abc:br"`. Then the extension repeats the conditional check, but only for pages and for
//!   Flask's own `static` endpoint.
//!
//! The compressed bytes differ from Python's. Zstandard comes from `ruzstd`, whose best encoder
//! is the fast one. Every coding decodes to the same bytes, which is what a client sees.

use std::io::Write;

use axum::body::Bytes;
use axum::http::StatusCode;
use flate2::Compression;
use flate2::write::{GzEncoder, ZlibEncoder};
use ruzstd::encoding::{CompressionLevel, compress_to_vec};

use super::http;
use super::serve::{Ask, Sent};
use crate::pycompat;

/// `COMPRESS_MIN_SIZE`: smaller bodies are sent as they are.
pub const MIN_SIZE: u64 = 500;

/// `COMPRESS_MIMETYPES`, as `WebFeedbackUI.__init__` sets it.
pub const MIMETYPES: [&str; 10] = [
    "text/html",
    "text/css",
    "text/xml",
    "text/javascript",
    "application/json",
    "application/javascript",
    "application/x-javascript",
    "application/xml",
    "application/xml+rss",
    "image/svg+xml",
];

/// `COMPRESS_ALGORITHM`: the order is the server's preference.
pub const ENABLED: [&str; 4] = ["zstd", "br", "gzip", "deflate"];

/// `COMPRESS_ALGORITHM_STREAMING`. `gzip` is not part of it.
pub const STREAMING: [&str; 3] = ["zstd", "br", "deflate"];

/// `_choose_algorithm`: the coding for an `Accept-Encoding` header, or `None` for no compression.
///
/// `algorithms` is in server order. Quality factors are read the way the extension reads them,
/// which is not the way RFC 9110 does. `None` also means the client asked for `identity` at the
/// best quality it gave.
pub fn choose_algorithm<'a>(algorithms: &[&'a str], accept_encoding: &str) -> Option<&'a str> {
    let mut fallback_to_any = false;
    // One group per distinct quality. `None` stands for `identity`.
    let mut groups: Vec<(f64, Vec<Option<&'a str>>)> = Vec::new();
    let mut add = |quality: f64, coding: Option<&'a str>| {
        // Equal floats share a key, as dictionary keys do. NaN equals nothing, so it never does.
        match groups.iter_mut().find(|(key, _)| *key == quality) {
            Some((_, members)) => {
                if !members.contains(&coding) {
                    members.push(coding);
                }
            }
            None => groups.push((quality, vec![coding])),
        }
    };

    let lowered = accept_encoding.to_lowercase();
    for part in lowered.split(',') {
        let part = pycompat::strip(part);
        let (algo, quality) = if part.contains(";q=") {
            let algo = pycompat::strip(part.split(';').next().unwrap_or(""));
            // The text after the first `=`, up to the next one. `br;level=1;q=0` reads
            // `1;q`, which is not a number, so the quality stays 1.
            let quality = part
                .split('=')
                .nth(1)
                .map(pycompat::strip)
                .and_then(pycompat::float_from_str)
                .unwrap_or(1.0);
            (algo, quality)
        } else {
            (part, 1.0)
        };
        let quality = if quality.is_nan() { f64::NAN } else { quality };
        if algo == "*" {
            if quality > 0.0 {
                fallback_to_any = true;
            }
        } else if algo == "identity" {
            add(quality, None);
        } else if let Some(server) = algorithms.iter().find(|name| **name == algo) {
            add(quality, Some(*server));
        }
    }

    // Best quality first. `total_cmp` puts NaN above everything, which is where Python's sort
    // leaves a lone NaN key.
    groups.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (_, members) in &groups {
        match members.as_slice() {
            [] => {}
            [only] => return *only,
            _ => {
                for server in algorithms {
                    if members.contains(&Some(*server)) {
                        return Some(*server);
                    }
                }
            }
        }
    }
    if fallback_to_any {
        return algorithms.first().copied();
    }
    None
}

/// The media type of a `Content-Type` value, as `response.mimetype` reads it.
fn mimetype(content_type: &str) -> &str {
    pycompat::strip(content_type.split(';').next().unwrap_or(""))
}

/// Compress a whole body with `algorithm`. An unknown name returns the bytes unchanged.
pub fn compress_data(algorithm: &str, data: &[u8]) -> Vec<u8> {
    match algorithm {
        "zstd" => compress_to_vec(data, CompressionLevel::Fastest),
        "gzip" => {
            let mut encoder = GzEncoder::new(Vec::new(), Compression::new(6));
            let _ = encoder.write_all(data);
            encoder.finish().unwrap_or_default()
        }
        "deflate" => {
            let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
            let _ = encoder.write_all(data);
            encoder.finish().unwrap_or_default()
        }
        "br" => {
            // Quality 4 and a 4 MiB window, as `COMPRESS_BR_LEVEL` and `COMPRESS_BR_WINDOW` say.
            let params = brotli::enc::BrotliEncoderParams {
                quality: 4,
                lgwin: 22,
                ..Default::default()
            };
            let mut out = Vec::new();
            let mut input = data;
            let _ = brotli::BrotliCompress(&mut input, &mut out, &params);
            out
        }
        _ => data.to_vec(),
    }
}

/// `Compress.after_request`, for an answer that no later hook will change.
pub fn after_request(mut sent: Sent, ask: &Ask) -> Sent {
    // `Vary` first, on every answer.
    match sent.get("vary").map(str::to_owned) {
        None => sent.set("vary", "Accept-Encoding"),
        Some(vary) if vary.is_empty() => sent.set("vary", "Accept-Encoding"),
        Some(vary) if !vary.to_lowercase().contains("accept-encoding") => {
            sent.set("vary", &format!("{vary}, Accept-Encoding"));
        }
        Some(_) => {}
    }

    let streamed = sent.streamed;
    let streaming_conditional = streamed && sent.endpoint_static;
    let algorithms: &[&str] = if streamed { &STREAMING } else { &ENABLED };
    let Some(chosen) = choose_algorithm(algorithms, &ask.accept_encoding) else {
        return sent;
    };
    let big_enough = sent
        .content_length()
        .is_none_or(|length| length >= MIN_SIZE);
    let compressible = sent
        .get("content-type")
        .is_some_and(|value| MIMETYPES.contains(&mimetype(value)));
    let success = (200..300).contains(&sent.status.as_u16());
    if !compressible || !success || sent.headers.contains_key("content-encoding") || !big_enough {
        return sent;
    }

    sent.set("content-encoding", chosen);
    sent.body = Bytes::from(compress_data(chosen, &sent.body));
    if streamed {
        sent.headers.remove("content-length");
    } else {
        sent.set("content-length", &sent.body.len().to_string());
    }

    // "123456789" becomes "123456789:gzip". A weak tag is left alone.
    if let Some((tag, false)) = sent.get("etag").and_then(http::unquote_etag) {
        sent.set("etag", &format!("\"{tag}:{chosen}\""));
    }

    // The extension repeats `make_conditional` for pages and for the `static` endpoint. The new
    // tag no longer matches what the client holds, so a 304 now needs the tag of the coded copy.
    if !streamed || streaming_conditional {
        let conditions = ask.conditions();
        let etag = sent.get("etag").map(str::to_owned);
        let last_modified = sent.get("last-modified").and_then(http::parse_date);
        if !http::is_resource_modified(&conditions, etag.as_deref(), last_modified, true) {
            sent.status = if http::parse_etags(conditions.if_match).is_set() {
                StatusCode::PRECONDITION_FAILED
            } else {
                StatusCode::NOT_MODIFIED
            };
        }
        if streamed {
            // `calculate_content_length` reads the stream and sets the length.
            sent.set("content-length", &sent.body.len().to_string());
        }
    }
    sent
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use axum::http::HeaderMap;

    use super::*;

    fn sent(content_type: &str, body: &[u8], streamed: bool) -> Sent {
        let mut headers = HeaderMap::new();
        headers.insert("content-type", content_type.parse().unwrap());
        headers.insert("content-length", body.len().to_string().parse().unwrap());
        Sent {
            status: StatusCode::OK,
            headers,
            body: Bytes::copy_from_slice(body),
            head: false,
            streamed,
            endpoint_static: false,
            wasm_page: false,
        }
    }

    fn ask(accept: &str) -> Ask {
        Ask {
            accept_encoding: accept.to_owned(),
            ..Ask::default()
        }
    }

    fn big_text() -> Vec<u8> {
        "body { color: red; }\n".repeat(100).into_bytes()
    }

    #[test]
    fn the_server_order_breaks_ties() {
        assert_eq!(
            choose_algorithm(&ENABLED, "gzip, deflate, br, zstd"),
            Some("zstd")
        );
        assert_eq!(choose_algorithm(&ENABLED, "gzip, deflate"), Some("gzip"));
        assert_eq!(choose_algorithm(&STREAMING, "gzip"), None);
        assert_eq!(
            choose_algorithm(&STREAMING, "gzip, deflate"),
            Some("deflate")
        );
    }

    #[test]
    fn a_higher_quality_wins() {
        assert_eq!(
            choose_algorithm(&ENABLED, "br;q=0.5, gzip;q=0.9"),
            Some("gzip")
        );
        assert_eq!(choose_algorithm(&ENABLED, "identity;q=0.9, br;q=0.5"), None);
        assert_eq!(
            choose_algorithm(&ENABLED, "identity;q=0.4, br;q=0.5"),
            Some("br")
        );
    }

    #[test]
    fn a_zero_quality_still_counts_as_a_candidate() {
        assert_eq!(choose_algorithm(&ENABLED, "gzip;q=0"), Some("gzip"));
        assert_eq!(choose_algorithm(&ENABLED, "gzip;q=0, br"), Some("br"));
        assert_eq!(choose_algorithm(&ENABLED, "*;q=0"), None);
        assert_eq!(choose_algorithm(&ENABLED, "*"), Some("zstd"));
        assert_eq!(choose_algorithm(&STREAMING, "*"), Some("zstd"));
        assert_eq!(choose_algorithm(&ENABLED, "identity"), None);
    }

    #[test]
    fn a_quality_that_is_not_a_number_counts_as_one() {
        assert_eq!(
            choose_algorithm(&ENABLED, "br;q=abc, gzip;q=0.9"),
            Some("br")
        );
        assert_eq!(
            choose_algorithm(&ENABLED, "br;level=1;q=0, gzip;q=0.9"),
            Some("br")
        );
    }

    #[test]
    fn nothing_is_chosen_without_a_match() {
        assert_eq!(choose_algorithm(&ENABLED, ""), None);
        assert_eq!(choose_algorithm(&ENABLED, "compress, x-gzip"), None);
    }

    #[test]
    fn every_coding_round_trips() {
        let data = big_text();
        for algorithm in ENABLED {
            let packed = compress_data(algorithm, &data);
            assert!(
                packed.len() < data.len(),
                "{algorithm} did not shrink the text"
            );
            let unpacked = match algorithm {
                "gzip" => {
                    let mut out = Vec::new();
                    flate2::read::GzDecoder::new(&packed[..])
                        .read_to_end(&mut out)
                        .unwrap();
                    out
                }
                "deflate" => {
                    let mut out = Vec::new();
                    flate2::read::ZlibDecoder::new(&packed[..])
                        .read_to_end(&mut out)
                        .unwrap();
                    out
                }
                "br" => {
                    let mut out = Vec::new();
                    brotli::BrotliDecompress(&mut &packed[..], &mut out).unwrap();
                    out
                }
                _ => {
                    let mut out = Vec::new();
                    ruzstd::decoding::StreamingDecoder::new(&packed[..])
                        .unwrap()
                        .read_to_end(&mut out)
                        .unwrap();
                    out
                }
            };
            assert_eq!(unpacked, data, "{algorithm}");
        }
    }

    #[test]
    fn a_page_in_memory_may_be_gzipped_and_a_file_may_not() {
        let page = after_request(
            sent("text/html; charset=utf-8", &big_text(), false),
            &ask("gzip"),
        );
        assert_eq!(page.get("content-encoding"), Some("gzip"));
        assert_eq!(page.get("vary"), Some("Accept-Encoding"));
        let declared: usize = page.get("content-length").unwrap().parse().unwrap();
        assert_eq!(declared, page.body.len());
        let file = after_request(
            sent("text/css; charset=utf-8", &big_text(), true),
            &ask("gzip"),
        );
        assert!(file.get("content-encoding").is_none());
        assert_eq!(file.get("vary"), Some("Accept-Encoding"));
    }

    #[test]
    fn small_bodies_other_types_and_errors_are_left_alone() {
        let small = after_request(sent("text/html", b"tiny", false), &ask("br"));
        assert!(small.get("content-encoding").is_none());
        let audio = after_request(sent("audio/mpeg", &big_text(), true), &ask("br"));
        assert!(audio.get("content-encoding").is_none());
        let mut missing = sent("text/html", &big_text(), false);
        missing.status = StatusCode::NOT_FOUND;
        assert!(
            after_request(missing, &ask("br"))
                .get("content-encoding")
                .is_none()
        );
        let mut already = sent("text/css", &big_text(), true);
        already.set("content-encoding", "br");
        let kept = after_request(already, &ask("zstd"));
        assert_eq!(kept.get("content-encoding"), Some("br"));
    }

    #[test]
    fn the_manifest_type_is_not_in_the_list() {
        let manifest = after_request(
            sent("application/manifest+json", &big_text(), true),
            &ask("br"),
        );
        assert!(manifest.get("content-encoding").is_none());
    }

    #[test]
    fn a_strong_tag_gains_the_coding_and_a_weak_one_does_not() {
        let mut strong = sent("text/css", &big_text(), true);
        strong.set("etag", "\"abc\"");
        let strong = after_request(strong, &ask("br"));
        assert_eq!(strong.get("etag"), Some("\"abc:br\""));
        assert!(strong.get("content-length").is_none());
        let mut weak = sent("text/css", &big_text(), true);
        weak.set("etag", "W/\"abc\"");
        let weak = after_request(weak, &ask("br"));
        assert_eq!(weak.get("etag"), Some("W/\"abc\""));
    }

    #[test]
    fn the_static_endpoint_answers_the_tag_of_the_coded_copy_with_a_304() {
        let mut file = sent("text/css", &big_text(), true);
        file.endpoint_static = true;
        file.set("etag", "\"abc\"");
        let mut request = ask("br");
        request.if_none_match = Some("\"abc:br\"".to_owned());
        assert_eq!(
            after_request(file.clone(), &request).status,
            StatusCode::NOT_MODIFIED
        );
        // The old tag no longer matches the coded copy.
        request.if_none_match = Some("\"abc\"".to_owned());
        assert_eq!(after_request(file.clone(), &request).status, StatusCode::OK);
        // Another endpoint does not repeat the check.
        file.endpoint_static = false;
        request.if_none_match = Some("\"abc:br\"".to_owned());
        assert_eq!(after_request(file, &request).status, StatusCode::OK);
    }

    #[test]
    fn vary_keeps_what_is_there() {
        let mut page = sent("text/html", b"tiny", false);
        page.set("vary", "Origin");
        assert_eq!(
            after_request(page, &ask("")).get("vary"),
            Some("Origin, Accept-Encoding")
        );
        let mut again = sent("text/html", b"tiny", false);
        again.set("vary", "accept-encoding");
        assert_eq!(
            after_request(again, &ask("")).get("vary"),
            Some("accept-encoding")
        );
    }
}
