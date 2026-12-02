//! The page that `cargo xtask build-ui` makes, as the binary embeds it.
//!
//! The folder `assets/wasm/` is build output. Git keeps only `.gitkeep`, so the crate compiles
//! without a build. A server that serves the page reads `manifest.json` once at start and checks
//! the files against it: the size and sha256 of the three files and the size of each compressed
//! copy. A folder that mixes two builds stops the server. Otherwise a browser would get a glue
//! file that does not fit its module. The manifest also decides what is served: a copy that an
//! earlier build left in the folder is never sent.
//!
//! `build.rs` names the folder. The embedding macro lists the folder while it expands, and Cargo
//! does not see a file that was added or removed, so a new build needs that line to reach the
//! binary.
//!
//! Python has no route for these files. `/static/js/<filename>` does not match a slash, so the
//! path `/static/js/wasm/<name>` is a 404 there.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fmt;

use rust_embed::RustEmbed;
use serde::Deserialize;
use sha2::{Digest, Sha256};

use super::embedded::{File, Root};
use super::http::parse_accept_encoding;
use super::negotiate::add_vary_accept_encoding;
use super::serve::{Ask, SendError, Sent, send_file};

#[derive(RustEmbed)]
#[folder = "assets/wasm/"]
struct PageFiles;

/// The files that the page loads, with the type each one is sent as. `boot.js` and `app.js` have
/// the type of `/static/js/<file>`. The browser compiles a module while it downloads only when
/// the type is exactly `application/wasm`.
pub const SERVED: [(&str, &str); 3] = [
    ("boot.js", "application/javascript"),
    ("app.js", "application/javascript"),
    ("app_bg.wasm", "application/wasm"),
];

/// The folder as a URL names it, below `static/`.
const URL_DIR: &str = "js/wasm";

/// One file of the folder: its bytes and the second at which it was written.
#[derive(Debug, Clone)]
pub struct Blob {
    pub data: Cow<'static, [u8]>,
    /// Whole seconds since the epoch, as [`File::modified`] holds them.
    pub modified: u64,
}

/// A folder that cannot be served. Every message says how to get a good one.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BuildError {
    #[error(
        "the folder assets/wasm has no manifest.json: run cargo xtask build-ui and build the server again"
    )]
    NoManifest,
    #[error(
        "assets/wasm/manifest.json cannot be used ({reason}): run cargo xtask build-ui and build the server again"
    )]
    BadManifest { reason: String },
    #[error(
        "assets/wasm/{name} does not fit manifest.json ({reason}): run cargo xtask build-ui and build the server again"
    )]
    Mismatch { name: String, reason: String },
}

/// `manifest.json` as `cargo xtask build-ui` writes it. Keys that this reader does not need are
/// left out.
#[derive(Deserialize)]
struct Manifest {
    version: String,
    files: BTreeMap<String, Listed>,
}

#[derive(Deserialize)]
struct Listed {
    bytes: u64,
    sha256: String,
    gzip: Option<u64>,
    brotli: Option<u64>,
}

/// A file that is served, and the copies of it that the manifest lists.
struct Entry {
    mimetype: &'static str,
    plain: File,
    brotli: Option<File>,
    gzip: Option<File>,
}

/// One build of the page, checked against its manifest.
pub struct Build {
    version: String,
    files: BTreeMap<&'static str, Entry>,
}

impl fmt::Debug for Build {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sizes: Vec<(&str, usize)> = self
            .files
            .iter()
            .map(|(name, entry)| (*name, entry.plain.len()))
            .collect();
        f.debug_struct("Build")
            .field("version", &self.version)
            .field("files", &sizes)
            .finish()
    }
}

fn mismatch(name: &str, reason: impl Into<String>) -> BuildError {
    BuildError::Mismatch {
        name: name.to_owned(),
        reason: reason.into(),
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// A file of the folder, as the binary holds it.
fn embedded(name: &str) -> Option<Blob> {
    let file = PageFiles::get(name)?;
    Some(Blob {
        data: file.data,
        modified: file.metadata.last_modified().unwrap_or(0),
    })
}

/// The file as a route serves it: a file of `static/js/wasm/`.
fn as_file(name: &str, blob: Blob) -> File {
    File {
        root: Root::Static,
        path: format!("{URL_DIR}/{name}"),
        data: blob.data,
        modified: blob.modified,
    }
}

impl Entry {
    fn load(
        name: &'static str,
        mimetype: &'static str,
        listed: &Listed,
        read: &dyn Fn(&str) -> Option<Blob>,
    ) -> Result<Self, BuildError> {
        let plain = read(name).ok_or_else(|| mismatch(name, "the file is missing"))?;
        if plain.data.len() as u64 != listed.bytes {
            return Err(mismatch(
                name,
                format!(
                    "it has {} bytes and the manifest says {}",
                    plain.data.len(),
                    listed.bytes
                ),
            ));
        }
        if hex(&Sha256::digest(&plain.data)) != listed.sha256.to_ascii_lowercase() {
            return Err(mismatch(name, "its sha256 is not the one in the manifest"));
        }
        let copy = |suffix: &str, listed_size: Option<u64>| -> Result<Option<File>, BuildError> {
            let Some(size) = listed_size else {
                return Ok(None);
            };
            let copy_name = format!("{name}{suffix}");
            let blob =
                read(&copy_name).ok_or_else(|| mismatch(&copy_name, "the copy is missing"))?;
            if blob.data.len() as u64 != size {
                return Err(mismatch(
                    &copy_name,
                    format!(
                        "it has {} bytes and the manifest says {size}",
                        blob.data.len()
                    ),
                ));
            }
            Ok(Some(as_file(&copy_name, blob)))
        };
        Ok(Self {
            mimetype,
            brotli: copy(".br", listed.brotli)?,
            gzip: copy(".gz", listed.gzip)?,
            plain: as_file(name, plain),
        })
    }

    /// `_send_with_optional_gzip` for files that were built together: the `.br` copy for a client
    /// that accepts `br` or `*`, else the `.gz` copy for one that accepts `gzip` or `*`, else the
    /// file. The type is that of the file. The manifest vouches for the copies, so the freshness
    /// rule of the Python server, which guards against a copy that is older than its source, has
    /// no job here.
    fn send(&self, ask: &Ask) -> Result<Sent, SendError> {
        let accepted = parse_accept_encoding(&ask.accept_encoding);
        let accepts = |coding: &str| accepted.contains(coding) || accepted.contains("*");
        let (file, coding) = if let Some(copy) = self.brotli.as_ref().filter(|_| accepts("br")) {
            (copy, Some("br"))
        } else if let Some(copy) = self.gzip.as_ref().filter(|_| accepts("gzip")) {
            (copy, Some("gzip"))
        } else {
            (&self.plain, None)
        };
        let mut sent = send_file(file, Some(self.mimetype), ask)?;
        if let Some(coding) = coding {
            sent.set("content-encoding", coding);
        }
        add_vary_accept_encoding(&mut sent);
        Ok(sent)
    }
}

impl Build {
    /// The build that this binary holds.
    pub fn embedded() -> Result<Self, BuildError> {
        Self::load(&embedded)
    }

    /// The build that `read` gives: it answers with the file of a folder by its name, as
    /// `boot.js` or `manifest.json`. A test passes a folder of its own.
    pub fn load(read: &dyn Fn(&str) -> Option<Blob>) -> Result<Self, BuildError> {
        let manifest = read("manifest.json").ok_or(BuildError::NoManifest)?;
        let manifest: Manifest =
            serde_json::from_slice(&manifest.data).map_err(|error| BuildError::BadManifest {
                reason: error.to_string(),
            })?;
        if manifest.version.is_empty() || !manifest.version.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(BuildError::BadManifest {
                reason: format!("the version {:?} is not a hex string", manifest.version),
            });
        }
        let mut files = BTreeMap::new();
        for (name, mimetype) in SERVED {
            let listed = manifest
                .files
                .get(name)
                .ok_or_else(|| BuildError::BadManifest {
                    reason: format!("it does not list {name}"),
                })?;
            files.insert(name, Entry::load(name, mimetype, listed, read)?);
        }
        Ok(Self {
            version: manifest.version,
            files,
        })
    }

    /// The `version` of the manifest: the value that the page puts in `?v=`.
    pub fn version(&self) -> &str {
        &self.version
    }

    /// The answer for one of the three files, or `None` for any other name.
    pub fn send(&self, name: &str, ask: &Ask) -> Option<Result<Sent, SendError>> {
        Some(self.files.get(name)?.send(ask))
    }
}

/// A folder that tests write, and the build that it makes. Other modules of the crate use it to
/// get a build without running `cargo xtask build-ui`.
#[cfg(test)]
pub(crate) mod sample {
    use super::*;

    /// The files of a folder as a test writes them: names to bytes, copies included.
    pub type Folder = BTreeMap<String, Vec<u8>>;

    pub const VERSION: &str = "0123456789ab";
    pub const WRITTEN: u64 = 1_700_000_000;

    fn code(length: usize) -> Vec<u8> {
        b"let a = 1;\n"
            .iter()
            .copied()
            .cycle()
            .take(length)
            .collect()
    }

    /// A folder with the three files and a copy of each, the way a build leaves it.
    pub fn folder() -> Folder {
        let mut files = Folder::new();
        for (name, _) in SERVED {
            let plain = code(900 + name.len());
            files.insert(format!("{name}.br"), [b"br:", &plain[..40]].concat());
            files.insert(format!("{name}.gz"), [b"gz:", &plain[..60]].concat());
            files.insert(name.to_owned(), plain);
        }
        files
    }

    /// The `manifest.json` that fits `files`.
    pub fn manifest(files: &Folder) -> Vec<u8> {
        let mut listed = serde_json::Map::new();
        for (name, _) in SERVED {
            let plain = &files[name];
            let mut entry = serde_json::json!({
                "bytes": plain.len(),
                "sha256": hex(&Sha256::digest(plain)),
            });
            for (suffix, key) in [(".gz", "gzip"), (".br", "brotli")] {
                if let Some(copy) = files.get(&format!("{name}{suffix}")) {
                    entry[key] = copy.len().into();
                }
            }
            listed.insert(name.to_owned(), entry);
        }
        serde_json::to_vec(&serde_json::json!({
            "version": VERSION,
            "crate_version": "1.9.2",
            "files": listed,
        }))
        .expect("a manifest is JSON")
    }

    pub fn load(files: &Folder, manifest: Vec<u8>) -> Result<Build, BuildError> {
        Build::load(&|name| {
            let data = if name == "manifest.json" {
                manifest.clone()
            } else {
                files.get(name)?.clone()
            };
            Some(Blob {
                data: Cow::Owned(data),
                modified: WRITTEN,
            })
        })
    }

    /// The build of [`folder`].
    pub fn build() -> Build {
        let files = folder();
        load(&files, manifest(&files)).expect("a whole build loads")
    }
}

#[cfg(test)]
mod tests {
    use axum::http::StatusCode;

    use super::sample::{VERSION, WRITTEN, build, folder, load, manifest};
    use super::*;

    fn ask(accept_encoding: &str) -> Ask {
        Ask {
            accept_encoding: accept_encoding.to_owned(),
            ..Ask::default()
        }
    }

    fn sent(build: &Build, name: &str, accept_encoding: &str) -> Sent {
        build
            .send(name, &ask(accept_encoding))
            .expect("a served name")
            .expect("an answer")
    }

    #[test]
    fn a_whole_build_loads_with_its_version() {
        let build = build();
        assert_eq!(build.version(), VERSION);
        assert!(format!("{build:?}").contains("app_bg.wasm"));
    }

    #[test]
    fn a_folder_without_a_manifest_says_how_to_build_it() {
        let error = Build::load(&|_| None).expect_err("no manifest");
        assert_eq!(error, BuildError::NoManifest);
        assert!(error.to_string().contains("run cargo xtask build-ui"));
    }

    #[test]
    fn every_error_says_how_to_get_a_good_folder() {
        let files = folder();
        let mut broken = vec![b"not json".to_vec()];
        let mut without_version = serde_json::from_slice::<serde_json::Value>(&manifest(&files))
            .expect("the manifest is JSON");
        without_version["version"] = "not hex!".into();
        broken.push(serde_json::to_vec(&without_version).expect("JSON"));
        for text in broken {
            let error = load(&files, text).expect_err("a manifest that cannot be used");
            assert!(matches!(error, BuildError::BadManifest { .. }), "{error}");
            assert!(error.to_string().contains("run cargo xtask build-ui"));
        }
        let mut missing = folder();
        missing.remove("app.js");
        let error = load(&missing, manifest(&files)).expect_err("a file is missing");
        assert!(matches!(error, BuildError::Mismatch { .. }), "{error}");
        assert!(error.to_string().contains("run cargo xtask build-ui"));
    }

    #[test]
    fn a_manifest_must_list_the_three_files() {
        let files = folder();
        let mut value =
            serde_json::from_slice::<serde_json::Value>(&manifest(&files)).expect("JSON");
        value["files"]
            .as_object_mut()
            .expect("files")
            .remove("boot.js");
        let error = load(&files, serde_json::to_vec(&value).expect("JSON")).expect_err("a gap");
        assert!(
            error.to_string().contains("does not list boot.js"),
            "{error}"
        );
    }

    #[test]
    fn a_file_of_another_build_is_refused() {
        let files = folder();
        let manifest = manifest(&files);
        for name in ["boot.js", "app.js", "app_bg.wasm"] {
            let mut other_size = files.clone();
            other_size.get_mut(name).expect("file").push(b'x');
            let error = load(&other_size, manifest.clone()).expect_err("size");
            assert!(error.to_string().contains(name), "{error}");
            assert!(error.to_string().contains("bytes"), "{error}");

            let mut other_bytes = files.clone();
            other_bytes.get_mut(name).expect("file")[0] ^= 1;
            let error = load(&other_bytes, manifest.clone()).expect_err("hash");
            assert!(error.to_string().contains(name), "{error}");
            assert!(error.to_string().contains("sha256"), "{error}");
        }
    }

    #[test]
    fn a_copy_that_the_manifest_lists_must_be_there_with_its_size() {
        let files = folder();
        let manifest = manifest(&files);
        let mut absent = files.clone();
        absent.remove("app.js.br");
        let error = load(&absent, manifest.clone()).expect_err("copy missing");
        assert!(error.to_string().contains("app.js.br"), "{error}");
        let mut other = files.clone();
        other.get_mut("boot.js.gz").expect("copy").push(0);
        let error = load(&other, manifest).expect_err("copy size");
        assert!(error.to_string().contains("boot.js.gz"), "{error}");
    }

    #[test]
    fn a_copy_that_the_manifest_does_not_list_is_never_sent() {
        let mut files = folder();
        files.remove("app.js.br");
        let listed = manifest(&files);
        // An earlier build left a copy that this build did not make.
        files.insert("app.js.br".to_owned(), b"stale".to_vec());
        let build = load(&files, listed).expect("loads");
        let answer = sent(&build, "app.js", "br");
        assert_eq!(answer.get("content-encoding"), None);
        assert_eq!(answer.body.as_ref(), files["app.js"].as_slice());
        let answer = sent(&build, "app.js", "br, gzip");
        assert_eq!(answer.get("content-encoding"), Some("gzip"));
    }

    #[test]
    fn a_build_that_makes_no_copies_serves_the_plain_files() {
        let mut files = folder();
        files.retain(|name, _| SERVED.iter().any(|(served, _)| served == name));
        let build = load(&files, manifest(&files)).expect("loads");
        let answer = sent(&build, "boot.js", "br, gzip");
        assert_eq!(answer.get("content-encoding"), None);
        assert_eq!(answer.body.as_ref(), files["boot.js"].as_slice());
        assert_eq!(answer.get("vary"), Some("Accept-Encoding"));
    }

    #[test]
    fn the_types_are_those_of_the_static_scripts_and_exactly_wasm() {
        let build = build();
        for (name, expected) in [
            ("boot.js", "application/javascript; charset=utf-8"),
            ("app.js", "application/javascript; charset=utf-8"),
            ("app_bg.wasm", "application/wasm"),
        ] {
            for coding in ["", "br", "gzip"] {
                let answer = sent(&build, name, coding);
                assert_eq!(
                    answer.get("content-type"),
                    Some(expected),
                    "{name} {coding}"
                );
            }
        }
    }

    #[test]
    fn the_copy_follows_what_the_client_accepts() {
        let build = build();
        let files = folder();
        let plain = files["app.js"].as_slice();
        for (accept, coding, prefix) in [
            ("", None, None),
            ("identity", None, None),
            ("deflate, zstd", None, None),
            ("gzip", Some("gzip"), Some(&b"gz:"[..])),
            ("br", Some("br"), Some(&b"br:"[..])),
            ("gzip, br", Some("br"), Some(&b"br:"[..])),
            ("*", Some("br"), Some(&b"br:"[..])),
            ("br;q=0, gzip", Some("gzip"), Some(&b"gz:"[..])),
            ("br;q=0, gzip;q=0", None, None),
            ("GZIP", Some("gzip"), Some(&b"gz:"[..])),
        ] {
            let answer = sent(&build, "app.js", accept);
            assert_eq!(answer.get("content-encoding"), coding, "{accept:?}");
            match prefix {
                Some(prefix) => assert!(answer.body.starts_with(prefix), "{accept:?}"),
                None => assert_eq!(answer.body.as_ref(), plain, "{accept:?}"),
            }
            assert_eq!(answer.get("vary"), Some("Accept-Encoding"), "{accept:?}");
            assert_eq!(answer.status, StatusCode::OK);
        }
    }

    #[test]
    fn the_validators_belong_to_the_file_that_was_sent() {
        let build = build();
        let plain = sent(&build, "app.js", "");
        let brotli = sent(&build, "app.js", "br");
        let other = sent(&build, "boot.js", "");
        assert_ne!(plain.get("etag"), brotli.get("etag"));
        assert_ne!(plain.get("etag"), other.get("etag"));
        assert!(
            plain
                .get("etag")
                .is_some_and(|tag| tag.starts_with(&format!("\"{WRITTEN}.0-")))
        );
        assert_eq!(
            plain.get("content-disposition"),
            Some("inline; filename=app.js")
        );
        assert_eq!(
            brotli.get("content-disposition"),
            Some("inline; filename=app.js.br")
        );
        assert_eq!(plain.get("accept-ranges"), Some("bytes"));
    }

    #[test]
    fn a_matching_validator_is_a_304_and_a_head_has_no_body() {
        let build = build();
        let tag = sent(&build, "app_bg.wasm", "br")
            .get("etag")
            .expect("an entity tag")
            .to_owned();
        let revalidate = Ask {
            if_none_match: Some(tag),
            accept_encoding: "br".to_owned(),
            ..Ask::default()
        };
        let answer = build
            .send("app_bg.wasm", &revalidate)
            .expect("served")
            .expect("answer");
        assert_eq!(answer.status, StatusCode::NOT_MODIFIED);

        let head = Ask {
            head: true,
            ..ask("br")
        };
        let answer = build
            .send("boot.js", &head)
            .expect("served")
            .expect("answer");
        let response = answer.into_response();
        assert_eq!(response.status(), StatusCode::OK);
        assert!(response.headers().contains_key("content-length"));
    }

    #[test]
    fn a_name_that_is_not_one_of_the_three_is_not_served() {
        let build = build();
        for name in [
            "manifest.json",
            "boot.js.br",
            "app.js.gz",
            "BOOT.JS",
            "boot.js/",
            "",
            "../app.js",
            "nope.js",
        ] {
            assert!(build.send(name, &Ask::default()).is_none(), "{name:?}");
        }
    }

    #[test]
    fn the_embedded_folder_is_empty_or_one_whole_build() {
        match Build::embedded() {
            Ok(build) => assert_eq!(build.version().len(), 12),
            Err(error) => assert_eq!(error, BuildError::NoManifest),
        }
    }
}
