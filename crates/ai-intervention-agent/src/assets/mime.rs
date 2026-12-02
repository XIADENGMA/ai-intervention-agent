//! Content types, as Flask and Python's `mimetypes` module give them.
//!
//! `send_from_directory` asks `mimetypes.guess_type` for the type of a file. The answer comes
//! from a built-in table and from the host's `mime.types` files, so it differs between hosts.
//! This table holds what the Python 3.13 oracle answered on the recording host for every
//! extension that the shipped files and the route whitelists use. The font types are what
//! `static.py` registers, so they do not depend on the host.
//!
//! `.ico` is the one extension where the host matters: the built-in table says
//! `image/vnd.microsoft.icon`, and the Apache `mime.types` on macOS says `image/x-icon`. The
//! favicon route sets `image/x-icon` by hand, so this table uses it too.

/// What `mimetypes.guess_type(name)` returns: a content type and a content encoding.
///
/// The steps are those of `MimeTypes._guess_file_type` in Python 3.13. A suffix alias such as
/// `.svgz` expands first. An encoding suffix (`.gz`, `.br`) is cut off and reported next.
/// The extension that is left is looked up in lower case.
pub fn guess_type(name: &str) -> (Option<&'static str>, Option<&'static str>) {
    let mut path = name.to_owned();
    loop {
        let (base, ext) = split_ext(&path);
        if ext.to_lowercase() == ".svgz" {
            path = format!("{base}.svg.gz");
        } else {
            break;
        }
    }
    let (base, ext) = split_ext(&path);
    let (ext, encoding) = match encoding_of(ext) {
        Some(encoding) => (split_ext(base).1, Some(encoding)),
        None => (ext, None),
    };
    (type_of(&ext.to_lowercase()), encoding)
}

/// `posixpath.splitext`: the extension starts at the last dot of the last segment, and a name
/// made only of leading dots has none.
fn split_ext(name: &str) -> (&str, &str) {
    let slash = name.rfind('/').map_or(0, |i| i + 1);
    let Some(dot) = name[slash..].rfind('.').map(|i| i + slash) else {
        return (name, "");
    };
    if name[slash..dot].chars().all(|c| c == '.') {
        return (name, "");
    }
    (&name[..dot], &name[dot..])
}

/// `encodings_map`. The key is matched as written, as Python does.
fn encoding_of(ext: &str) -> Option<&'static str> {
    match ext {
        ".gz" => Some("gzip"),
        ".Z" => Some("compress"),
        ".bz2" => Some("bzip2"),
        ".xz" => Some("xz"),
        ".br" => Some("br"),
        _ => None,
    }
}

/// `types_map`, for an extension in lower case.
fn type_of(ext: &str) -> Option<&'static str> {
    Some(match ext {
        ".css" => "text/css",
        ".html" | ".htm" => "text/html",
        ".js" | ".mjs" => "text/javascript",
        ".json" => "application/json",
        ".webmanifest" => "application/manifest+json",
        ".txt" => "text/plain",
        ".png" => "image/png",
        ".jpg" | ".jpeg" => "image/jpeg",
        ".gif" => "image/gif",
        ".svg" => "image/svg+xml",
        ".ico" => "image/x-icon",
        ".webp" => "image/webp",
        ".avif" => "image/avif",
        ".mp3" => "audio/mpeg",
        ".wav" => "audio/x-wav",
        ".ogg" => "audio/ogg",
        ".woff" => "font/woff",
        ".woff2" => "font/woff2",
        ".ttf" => "font/ttf",
        ".otf" => "font/otf",
        ".eot" => "application/vnd.ms-fontobject",
        ".ttc" => "font/collection",
        ".wasm" => "application/wasm",
        _ => return None,
    })
}

/// `werkzeug.utils.get_content_type`: text types and a few XML-like types carry a charset.
pub fn content_type(mimetype: &str) -> String {
    const WITH_CHARSET: &[&str] = &[
        "application/ecmascript",
        "application/javascript",
        "application/sql",
        "application/xml",
        "application/xml-dtd",
        "application/xml-external-parsed-entity",
    ];
    if mimetype.starts_with("text/")
        || WITH_CHARSET.contains(&mimetype)
        || mimetype.ends_with("+xml")
    {
        format!("{mimetype}; charset=utf-8")
    } else {
        mimetype.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_like_posixpath() {
        assert_eq!(split_ext("a.js"), ("a", ".js"));
        assert_eq!(split_ext("a.min.js.br"), ("a.min.js", ".br"));
        assert_eq!(split_ext(".hidden"), (".hidden", ""));
        assert_eq!(split_ext("..js"), ("..js", ""));
        assert_eq!(split_ext("a."), ("a", "."));
        assert_eq!(split_ext("noext"), ("noext", ""));
        assert_eq!(split_ext("dir.d/file"), ("dir.d/file", ""));
    }

    #[test]
    fn an_encoding_suffix_is_cut_off_and_reported() {
        assert_eq!(guess_type("main.css.br"), (Some("text/css"), Some("br")));
        assert_eq!(
            guess_type("app.js.gz"),
            (Some("text/javascript"), Some("gzip"))
        );
        assert_eq!(
            guess_type("a.json.gz"),
            (Some("application/json"), Some("gzip"))
        );
        assert_eq!(guess_type("deng[噔].mp3"), (Some("audio/mpeg"), None));
        assert_eq!(guess_type("icon.ICO"), (Some("image/x-icon"), None));
        assert_eq!(guess_type("x.svgz"), (Some("image/svg+xml"), Some("gzip")));
        assert_eq!(guess_type("noext"), (None, None));
        assert_eq!(guess_type("x.gz"), (None, Some("gzip")));
    }

    #[test]
    fn charsets_follow_werkzeug() {
        assert_eq!(content_type("text/css"), "text/css; charset=utf-8");
        assert_eq!(
            content_type("application/javascript"),
            "application/javascript; charset=utf-8"
        );
        assert_eq!(
            content_type("image/svg+xml"),
            "image/svg+xml; charset=utf-8"
        );
        assert_eq!(content_type("application/json"), "application/json");
        assert_eq!(
            content_type("application/manifest+json"),
            "application/manifest+json"
        );
        assert_eq!(content_type("font/woff"), "font/woff");
        assert_eq!(content_type("audio/mpeg"), "audio/mpeg");
    }
}
