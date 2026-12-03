//! The twins of the tests of `tests/test_local_images_r726.py` that change the module under the
//! call, and that a recorded replay cannot play.
//!
//! Python lowers a limit of the module to a few dozen bytes, patches `_realpath` or `os`, or
//! spies on a call. `local_images_races.rs` holds the twins that replace a call of the system.
//! This file holds the others. A limit is the real one here, so a file of several megabytes
//! stands for a file of a few dozen bytes. Where Python spies on a call that Rust does not make
//! through a seam, the test makes the rule show in the answer: a name that would be read if the
//! guard were missing is one that the guard must refuse.

#![cfg(unix)]

mod local_images_support;

use std::cell::{Cell, RefCell};
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use ai_intervention_agent::config::dirs::normalize_image_dirs;
use ai_intervention_agent::images::{MAX_IMAGE_BYTES, MAX_IMAGES, MAX_TOTAL_BYTES};
use ai_intervention_agent::mcp::local_images::Reason;
use ai_intervention_agent::mcp::local_images::paths::resolve_allowed_dirs;
use ai_intervention_agent::mcp::local_images::places::{NoTempDir, Places, ProcessPlaces};
use ai_intervention_agent::mcp::local_images::prepare::prepare_prompt_images;
use ai_intervention_agent::mcp::local_images::read::{Disk, RealDisk, Stat, read_image};
use ai_intervention_agent::web::uploads::prompt_images::{
    PromptLimits, parse_prompt_images, parse_prompt_images_with,
};
use aiia_types::PromptImage;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use local_images_support::fresh_root;
use serde_json::{Value, json};

const MIB: u64 = 1 << 20;
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n some image bytes";
const PNG_HEAD: &[u8] = b"\x89PNG\r\n\x1a\n";
const JPEG_HEAD: &[u8] = b"\xff\xd8\xff\xe0";
const GIF_HEAD: &[u8] = b"GIF89a";

/// An allowed folder, with a folder beside it that is not allowed.
struct Fence {
    _folder: tempfile::TempDir,
    base: PathBuf,
    inside: PathBuf,
}

fn fence() -> Fence {
    let (folder, base) = fresh_root();
    let inside = base.join("inside");
    fs::create_dir(&inside).expect("inside");
    fs::create_dir(base.join("outside")).expect("outside");
    Fence {
        _folder: folder,
        base,
        inside,
    }
}

/// A file of `size` bytes that starts with `head`. The rest is a hole, which reads as zeros and
/// costs no disk.
fn write_image(path: &Path, head: &[u8], size: u64) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("parent");
    }
    let mut file = File::create(path).expect("create");
    file.write_all(head).expect("head");
    file.set_len(size).expect("length");
}

/// The real system, with the paths that were opened and the bytes that were read.
#[derive(Default)]
struct Watching {
    opened: RefCell<Vec<PathBuf>>,
    bytes: Cell<u64>,
}

impl Disk for Watching {
    fn open(&self, path: &Path) -> io::Result<File> {
        self.opened.borrow_mut().push(path.to_owned());
        RealDisk.open(path)
    }

    fn fstat(&self, file: &File) -> io::Result<Stat> {
        RealDisk.fstat(file)
    }

    fn real_path(&self, path: &Path) -> Option<PathBuf> {
        RealDisk.real_path(path)
    }

    fn stat(&self, path: &Path) -> io::Result<Stat> {
        RealDisk.stat(path)
    }

    fn read(&self, file: &mut File, buffer: &mut [u8]) -> io::Result<usize> {
        let count = RealDisk.read(file, buffer)?;
        self.bytes.set(self.bytes.get() + count as u64);
        Ok(count)
    }
}

/// The real system, except that every path is taken for a resolved one. It stands for a link
/// that is put in place of the file after the path was resolved and before it is opened.
struct TrustsThePath;

impl Disk for TrustsThePath {
    fn open(&self, path: &Path) -> io::Result<File> {
        RealDisk.open(path)
    }

    fn fstat(&self, file: &File) -> io::Result<Stat> {
        RealDisk.fstat(file)
    }

    fn real_path(&self, path: &Path) -> Option<PathBuf> {
        Some(path.to_owned())
    }

    fn stat(&self, path: &Path) -> io::Result<Stat> {
        RealDisk.stat(path)
    }

    fn read(&self, file: &mut File, buffer: &mut [u8]) -> io::Result<usize> {
        RealDisk.read(file, buffer)
    }
}

fn mimes(images: &[PromptImage]) -> Vec<&str> {
    images
        .iter()
        .map(|image| image.mime_type.as_str())
        .collect()
}

/// `test_the_file_is_opened_without_following_a_symlink_or_waiting`, the first half. Python
/// spies on the flags that reach `os.open`. Rust has no such seam, so the test makes the flag
/// show in the answer. A resolver that agrees with every path leaves the open as the only guard,
/// and a link that was put in place late must still be refused. The same name as a plain file
/// is read, which shows that the resolver is not what refuses the link. Python gives the same
/// two answers when `_realpath` returns its argument.
#[test]
fn the_open_itself_does_not_follow_a_link() {
    let fence = fence();
    let real = fence.inside.join("ok.png");
    fs::write(&real, PNG).expect("ok.png");
    let link = fence.inside.join("late.png");
    std::os::unix::fs::symlink(&real, &link).expect("link");

    let read = read_image(&real, MAX_TOTAL_BYTES, &TrustsThePath).expect("a plain file is read");
    let refused = read_image(&link, MAX_TOTAL_BYTES, &TrustsThePath).expect_err("a link is not");

    assert_eq!(read.data, PNG);
    assert_eq!(refused, Reason::Unreadable);
}

/// `test_a_file_outside_the_allowed_folders_is_not_read` of `test_local_images_mcp_r726.py`.
/// Python spies on `os.open` and wants no call for the file. Here the disk records the paths
/// that are opened.
#[test]
fn a_file_outside_the_allowed_folders_is_never_opened() {
    let fence = fence();
    let secret = fence.base.join("outside").join("secret.png");
    fs::write(&secret, PNG).expect("secret.png");
    let disk = Watching::default();
    let roots = vec![fence.inside.clone()];
    let prompt = format!("![s]({})", secret.display());

    let prepared = prepare_prompt_images(&prompt, "t", &roots, None, &disk);

    assert!(prepared.images.is_empty());
    assert!(
        prepared.prompt.contains("image not shown"),
        "{}",
        prepared.prompt
    );
    assert!(
        disk.opened
            .borrow()
            .iter()
            .all(|path| !path.ends_with("secret.png")),
        "the file was opened: {:?}",
        disk.opened.borrow()
    );
}

/// `test_a_malformed_setting_falls_back_to_the_default` of `test_local_images_mcp_r726.py`.
/// Python hands the raw value of the setting to the server code. The configuration of Rust is
/// typed, so a value reaches the job after `normalize_image_dirs`. The four settings of the test
/// go through it, and a relative image is then read from the root of the client, which only the
/// default setting allows.
#[test]
fn a_malformed_setting_falls_back_to_the_default() {
    let fence = fence();
    fs::write(fence.inside.join("shot.png"), PNG).expect("shot.png");
    let settings = [json!(null), json!("auto"), json!(5), json!({"auto": true})];

    for setting in settings {
        let normalized = json!(normalize_image_dirs(&setting));
        let dirs = resolve_allowed_dirs(
            &normalized,
            std::slice::from_ref(&fence.inside),
            &ProcessPlaces,
        )
        .expect("the process has a temporary folder");
        let prepared = prepare_prompt_images("![x](shot.png)", "t", &dirs, None, &RealDisk);

        let data: Vec<&[u8]> = prepared
            .images
            .iter()
            .map(|image| image.data.as_slice())
            .collect();
        assert_eq!(data, [PNG], "{setting}");
    }
}

/// `test_oversize_files_are_refused_without_being_read`. Python lowers `MAX_IMAGE_BYTES` to 100
/// and the file is 200 bytes over. Here the file is one byte over the real limit.
#[test]
fn oversize_files_are_refused_without_being_read() {
    let fence = fence();
    write_image(&fence.inside.join("big.png"), PNG_HEAD, MAX_IMAGE_BYTES + 1);
    fs::write(fence.inside.join("a.png"), PNG).expect("a.png");
    let disk = Watching::default();
    let roots = vec![fence.inside.clone()];

    let prepared = prepare_prompt_images("![x](big.png) ![y](a.png)", "t", &roots, None, &disk);

    let skipped: Vec<(&str, Reason)> = prepared
        .skipped
        .iter()
        .map(|item| (item.reference.as_str(), item.reason))
        .collect();
    assert_eq!(skipped, [("big.png", Reason::TooLarge)]);
    assert_eq!(
        prepared.images,
        [PromptImage {
            mime_type: "image/png".to_owned(),
            data: PNG.to_vec()
        }]
    );
    assert_eq!(
        disk.bytes.get(),
        PNG.len() as u64,
        "only a.png may have been read"
    );
}

/// `test_the_total_budget_applies_across_images`. Python lowers `MAX_TOTAL_BYTES` to the size of
/// two images and a byte. Here three files of 7 MiB meet the budget of 16 MiB: the third does
/// not fit in what is left of it, though it is under the limit of one image.
#[test]
fn the_total_budget_applies_across_images() {
    let fence = fence();
    let size = 7 * MIB;
    assert!(size < MAX_IMAGE_BYTES && 2 * size <= MAX_TOTAL_BYTES && 3 * size > MAX_TOTAL_BYTES);
    write_image(&fence.inside.join("a.png"), PNG_HEAD, size);
    write_image(&fence.inside.join("b.JPG"), JPEG_HEAD, size);
    write_image(&fence.inside.join("sub/c d.gif"), GIF_HEAD, size);
    let roots = vec![fence.inside.clone()];

    let prepared = prepare_prompt_images(
        "![1](a.png) ![2](b.JPG) ![3](sub/c%20d.gif)",
        "t",
        &roots,
        None,
        &RealDisk,
    );

    assert_eq!(mimes(&prepared.images), ["image/png", "image/jpeg"]);
    let skipped: Vec<(&str, Reason)> = prepared
        .skipped
        .iter()
        .map(|item| (item.reference.as_str(), item.reason))
        .collect();
    assert_eq!(skipped, [("sub/c%20d.gif", Reason::TooLarge)]);
}

/// `test_a_repeated_image_does_not_count_twice`. Python lowers `MAX_TOTAL_BYTES` to the size of
/// the one image. Here the image is 6 MiB and three references would be 18 MiB.
#[test]
fn a_repeated_image_does_not_count_twice() {
    let fence = fence();
    let size = 6 * MIB;
    assert!(size < MAX_IMAGE_BYTES && 3 * size > MAX_TOTAL_BYTES);
    write_image(&fence.inside.join("a.png"), PNG_HEAD, size);
    let roots = vec![fence.inside.clone()];
    let disk = Watching::default();

    let prepared = prepare_prompt_images(
        "![1](a.png) ![2](./a.png) ![3](a.png)",
        "t",
        &roots,
        None,
        &disk,
    );

    assert_eq!(prepared.images.len(), 1);
    assert!(prepared.skipped.is_empty(), "{:?}", prepared.skipped);
    assert_eq!(disk.bytes.get(), size, "the file is read once");
}

/// A reader that is asked for a file that is over the limit does not read a byte of it.
#[test]
fn the_reader_measures_a_file_before_it_reads_it() {
    let fence = fence();
    let big = fence.inside.join("big.png");
    write_image(&big, PNG_HEAD, MAX_IMAGE_BYTES + 1);
    let disk = Watching::default();

    let refusal = read_image(&big, MAX_TOTAL_BYTES, &disk).expect_err("over the limit");

    assert_eq!(refusal, Reason::TooLarge);
    assert_eq!(disk.bytes.get(), 0);
}

/// The destinations of `test_unc_and_remote_hosts_are_never_touched`, as the test writes them,
/// with the reason that Python gives. A Markdown destination reads `\\` as one backslash, so the
/// third and fourth are not UNC paths after that. The fifth is one only after its escapes are
/// decoded. Its first spelling names a file that is missing inside the folder, and that decides.
const REMOTE_DESTINATIONS: [(&str, Reason); 7] = [
    (r"\\\\attacker\\share\\x.png", Reason::Outside),
    (r"<\\\\attacker\\share\\x.png>", Reason::Outside),
    (r"\\attacker\share\x.png", Reason::NotFound),
    (r"<\\attacker\share\x.png>", Reason::NotFound),
    ("%5C%5Cattacker%5Cshare%5Cx.png", Reason::NotFound),
    ("file://attacker/share/x.png", Reason::Outside),
    ("file:////attacker/share/x.png", Reason::Outside),
];

/// `test_unc_and_remote_hosts_are_never_touched`. On Windows, resolving a UNC path makes the
/// system contact the server. Python spies on `_realpath`. Rust does not resolve through a seam
/// here, so the rule shows in two answers. Nothing is opened, and a name that two slashes make a
/// path of this machine is refused as a remote host and not read.
#[test]
fn unc_and_remote_hosts_are_never_touched() {
    let fence = fence();
    fs::write(fence.inside.join("ok.png"), PNG).expect("ok.png");
    let roots = vec![fence.inside.clone()];
    let behind_two_slashes = format!(
        "file:////{}/ok.png",
        fence.inside.to_string_lossy().trim_start_matches('/')
    );
    let mut table: Vec<(String, Reason)> = REMOTE_DESTINATIONS
        .iter()
        .map(|(dest, reason)| ((*dest).to_owned(), *reason))
        .collect();
    table.push((behind_two_slashes, Reason::Outside));
    for (dest, want) in table {
        let disk = Watching::default();
        let prepared = prepare_prompt_images(&format!("![x]({dest})"), "t", &roots, None, &disk);
        assert!(prepared.images.is_empty(), "{dest}: {:?}", prepared.images);
        let reasons: Vec<Reason> = prepared.skipped.iter().map(|item| item.reason).collect();
        assert_eq!(reasons, [want], "{dest}");
        assert!(
            disk.opened.borrow().is_empty(),
            "{dest}: opened {:?}",
            disk.opened.borrow()
        );
    }
}

/// The places of a call, with the temporary folder given.
struct Placed {
    cwd: PathBuf,
    home: PathBuf,
    temp: Vec<PathBuf>,
}

impl Places for Placed {
    fn cwd(&self) -> Option<PathBuf> {
        Some(self.cwd.clone())
    }

    fn home(&self) -> Option<PathBuf> {
        Some(self.home.clone())
    }

    fn temp_dirs(&self) -> Result<Vec<PathBuf>, NoTempDir> {
        Ok(self.temp.clone())
    }
}

/// `test_auto_always_includes_slash_tmp`. Python patches `tempfile.gettempdir` to a folder
/// elsewhere and wants both that folder and `/tmp` in the roots. A test cannot set `TMPDIR`
/// here, so the temporary folder is given to `resolve_allowed_dirs` through its places, and the
/// places of the process are asked for `/tmp`.
#[test]
fn auto_includes_the_temporary_folder_wherever_it_is_and_slash_tmp() {
    let fence = fence();
    let elsewhere = fence.base.join("elsewhere");
    fs::create_dir(&elsewhere).expect("elsewhere");
    let slash_tmp = ProcessPlaces
        .temp_dirs()
        .expect("temporary folders")
        .into_iter()
        .last()
        .expect("at least one folder");
    assert_eq!(slash_tmp, Path::new("/tmp"));
    let places = Placed {
        cwd: PathBuf::from("/"),
        home: fence.base.clone(),
        temp: vec![elsewhere.clone(), slash_tmp.clone()],
    };

    let roots = resolve_allowed_dirs(&json!(["auto"]), &[], &places).expect("folders");

    let real = |path: &Path| fs::canonicalize(path).expect("real path");
    assert!(roots.contains(&real(&slash_tmp)), "{roots:?}");
    assert!(roots.contains(&real(&elsewhere)), "{roots:?}");
}

fn encoded(data: &[u8]) -> Value {
    json!({"data": STANDARD.encode(data)})
}

/// `test_parse_enforces_the_count_and_size_limits`. The limits are the ones of `PromptLimits`,
/// which the test sets to the size of the image as Python sets the constants.
#[test]
fn parse_enforces_the_count_and_size_limits() {
    let many = Value::Array(vec![encoded(PNG); MAX_IMAGES + 3]);
    assert_eq!(parse_prompt_images(&many).len(), MAX_IMAGES);

    let limits = PromptLimits {
        max_images: MAX_IMAGES,
        max_image_bytes: PNG.len() as u64,
        max_total_bytes: PNG.len() as u64 * 2,
    };
    let mut longer = PNG.to_vec();
    longer.push(0);
    let raw = Value::Array(vec![
        encoded(PNG),
        encoded(&longer),
        encoded(PNG),
        encoded(PNG),
    ]);
    let parsed = parse_prompt_images_with(&raw, limits);
    let taken: Vec<bool> = parsed.iter().map(Option::is_some).collect();
    assert_eq!(taken, [true, false, true, false]);

    // With these numbers the limit of one image and the room that is left are the same for the
    // second entry, so the case above cannot tell them apart. A larger total can.
    let roomy = PromptLimits {
        max_total_bytes: PNG.len() as u64 * 10,
        ..limits
    };
    let pair = Value::Array(vec![encoded(PNG), encoded(&longer)]);
    let taken: Vec<bool> = parse_prompt_images_with(&pair, roomy)
        .iter()
        .map(Option::is_some)
        .collect();
    assert_eq!(taken, [true, false]);
}

/// `test_parse_does_not_decode_an_absurdly_long_string`. Python spies on `b64decode` and wants
/// no call. Rust has no such seam, and the answer is the same whether the text is decoded or
/// not, so the test holds the answer: no image, and the entry keeps its place.
#[test]
fn parse_refuses_an_absurdly_long_string() {
    let limits = PromptLimits {
        max_images: MAX_IMAGES,
        max_image_bytes: 10,
        max_total_bytes: MAX_TOTAL_BYTES,
    };
    let raw = json!([{"data": "A".repeat(10_000)}]);
    let parsed = parse_prompt_images_with(&raw, limits);
    assert_eq!(parsed, [None]);
}
