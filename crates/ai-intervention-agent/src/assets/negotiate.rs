//! Minified sources and precompressed copies, chosen as `static.py` chooses them.
//!
//! A client that accepts `br` gets the `.br` copy of a file when one exists and is fresh. Failing
//! that, a client that accepts `gzip` gets the `.gz` copy. Everyone else gets the file itself.
//! A `.min` file stands in for its source in the same way.
//!
//! Freshness uses the modification times that the files had when the binary was built. Python reads
//! them from the disk on every request. Python keeps fractions of a second and the binary keeps
//! whole seconds, so a copy that is older than its source by a margin within a second of ten
//! seconds can be judged differently.

use super::embedded::{File, Root};
use super::http;
use super::serve::{self, Ask, SendError, Sent};

/// How much older than its source a copy may be and still count as fresh.
///
/// An installer writes the files of a wheel one by one, so a copy can be a few milliseconds older
/// than its source without the source having changed.
pub const COPY_MTIME_SLACK_SECONDS: f64 = 10.0;

/// `copy_is_stale`: the copy is older than its source by more than the slack.
pub fn copy_is_stale(copy_mtime: f64, source_mtime: f64) -> bool {
    source_mtime - copy_mtime > COPY_MTIME_SLACK_SECONDS
}

/// The file `directory/name`, without any path cleaning. This is `directory / name` of pathlib.
fn plain(root: Root, directory: &str, name: &str) -> Option<File> {
    if directory.is_empty() {
        root.get(name)
    } else {
        root.get(&format!("{directory}/{name}"))
    }
}

/// `_get_minified_file`: the `.min` name when that file exists and is not stale, else the name.
///
/// A name that already holds `.min.<ext>` is left alone. Python removes every `<ext>` from the
/// name to find the base, so `main` and `main.css.css` both reach `main.min.css`. A source that
/// does not exist counts as modified at time zero, so it never makes the `.min` file stale.
pub fn get_minified_file(root: Root, directory: &str, filename: &str, extension: &str) -> String {
    if filename.contains(&format!(".min{extension}")) {
        return filename.to_owned();
    }
    let base = filename.replace(extension, "");
    let minified = format!("{base}.min{extension}");
    let Some(min_file) = plain(root, directory, &minified) else {
        return filename.to_owned();
    };
    let source_mtime = plain(root, directory, filename).map_or(0.0, |f| f.modified as f64);
    if copy_is_stale(min_file.modified as f64, source_mtime) {
        return filename.to_owned();
    }
    minified
}

/// `_send_with_optional_gzip`: send `filename`, or a fresh `.br` or `.gz` copy of it.
///
/// `mimetype` is the type of the original. A copy goes out with that type and a `Content-Encoding`.
/// Every answer varies on `Accept-Encoding`.
pub fn send_with_optional_gzip(
    root: Root,
    directory: &str,
    filename: &str,
    mimetype: Option<&str>,
    ask: &Ask,
) -> Result<Sent, SendError> {
    let accepted = http::parse_accept_encoding(&ask.accept_encoding);
    let accepts_brotli = accepted.contains("br") || accepted.contains("*");
    let accepts_gzip = accepted.contains("gzip") || accepted.contains("*");
    let source = plain(root, directory, filename);
    let fresh = |copy: &File| {
        source
            .as_ref()
            .is_some_and(|source| !copy_is_stale(copy.modified as f64, source.modified as f64))
    };

    let mut sent = None;
    for (accepts, suffix, coding) in [(accepts_brotli, ".br", "br"), (accepts_gzip, ".gz", "gzip")]
    {
        if !accepts {
            continue;
        }
        let name = format!("{filename}{suffix}");
        let Some(copy) = plain(root, directory, &name) else {
            continue;
        };
        if !fresh(&copy) {
            continue;
        }
        let mut answer = send_named(root, directory, &name, mimetype, ask)?;
        answer.set("content-encoding", coding);
        sent = Some(answer);
        break;
    }
    let mut sent = match sent {
        Some(sent) => sent,
        None => send_named(root, directory, filename, mimetype, ask)?,
    };
    add_vary_accept_encoding(&mut sent);
    Ok(sent)
}

/// `send_from_directory(directory, name, mimetype=...)`.
pub fn send_named(
    root: Root,
    directory: &str,
    name: &str,
    mimetype: Option<&str>,
    ask: &Ask,
) -> Result<Sent, SendError> {
    let file = serve::find(root, directory, name).ok_or(SendError::NotFound)?;
    serve::send_file(&file, mimetype, ask)
}

/// Add `Accept-Encoding` to `Vary` unless it is there.
pub fn add_vary_accept_encoding(sent: &mut Sent) {
    let existing = sent.get("vary").unwrap_or("").to_owned();
    if existing.contains("Accept-Encoding") {
        return;
    }
    let value = if existing.is_empty() {
        "Accept-Encoding".to_owned()
    } else {
        format!("{existing}, Accept-Encoding")
            .trim_start_matches([',', ' '])
            .to_owned()
    };
    sent.set("vary", &value);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(accept: &str) -> Ask {
        Ask {
            accept_encoding: accept.to_owned(),
            ..Ask::default()
        }
    }

    #[test]
    fn staleness_has_ten_seconds_of_slack() {
        assert!(!copy_is_stale(100.0, 100.0));
        assert!(!copy_is_stale(100.0, 110.0));
        assert!(copy_is_stale(100.0, 110.5));
        assert!(!copy_is_stale(200.0, 100.0));
    }

    #[test]
    fn a_min_file_replaces_its_source() {
        assert_eq!(
            get_minified_file(Root::Static, "css", "main.css", ".css"),
            "main.min.css"
        );
        assert_eq!(
            get_minified_file(Root::Static, "css", "main.min.css", ".css"),
            "main.min.css"
        );
        assert_eq!(
            get_minified_file(Root::Static, "css", "missing.css", ".css"),
            "missing.css"
        );
        // Python removes every ".css" and so reaches the min file from odd names.
        assert_eq!(
            get_minified_file(Root::Static, "css", "main", ".css"),
            "main.min.css"
        );
        assert_eq!(
            get_minified_file(Root::Static, "css", "main.css.css", ".css"),
            "main.min.css"
        );
        assert_eq!(
            get_minified_file(Root::Static, "js", "code-highlight.js", ".js"),
            "code-highlight.min.js"
        );
    }

    #[test]
    fn the_best_copy_wins() {
        let br = send_with_optional_gzip(
            Root::Static,
            "css",
            "main.min.css",
            Some("text/css"),
            &ask("gzip, br"),
        )
        .expect("br");
        assert_eq!(br.get("content-encoding"), Some("br"));
        assert_eq!(br.get("content-type"), Some("text/css; charset=utf-8"));
        assert_eq!(br.get("vary"), Some("Accept-Encoding"));
        assert_eq!(
            br.get("content-disposition"),
            Some("inline; filename=main.min.css.br")
        );
        let gz = send_with_optional_gzip(
            Root::Static,
            "css",
            "main.min.css",
            Some("text/css"),
            &ask("gzip"),
        )
        .expect("gz");
        assert_eq!(gz.get("content-encoding"), Some("gzip"));
        let star = send_with_optional_gzip(
            Root::Static,
            "css",
            "main.min.css",
            Some("text/css"),
            &ask("*"),
        )
        .expect("star");
        assert_eq!(star.get("content-encoding"), Some("br"));
        for accept in ["", "identity", "deflate", "br;q=0, gzip;q=0", "zstd"] {
            let plain = send_with_optional_gzip(
                Root::Static,
                "css",
                "main.min.css",
                Some("text/css"),
                &ask(accept),
            )
            .expect("plain");
            assert!(plain.get("content-encoding").is_none(), "{accept:?}");
            assert_eq!(plain.get("vary"), Some("Accept-Encoding"));
        }
    }

    #[test]
    fn a_missing_file_is_a_404() {
        let err = send_with_optional_gzip(
            Root::Static,
            "css",
            "nope.css",
            Some("text/css"),
            &ask("br"),
        )
        .unwrap_err();
        assert_eq!(err, SendError::NotFound);
    }

    #[test]
    fn asking_for_the_copy_itself_gives_the_raw_bytes_without_an_encoding_header() {
        let sent = send_with_optional_gzip(
            Root::Static,
            "css",
            "main.min.css.br",
            Some("text/css"),
            &ask("br"),
        )
        .expect("sent");
        assert!(sent.get("content-encoding").is_none());
        assert_eq!(sent.get("content-type"), Some("text/css; charset=utf-8"));
    }
}
