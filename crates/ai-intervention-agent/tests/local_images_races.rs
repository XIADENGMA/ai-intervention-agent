//! The checks that the reader makes after it holds a file open, and what a hostile or unlucky
//! file system can do to it.
//!
//! These are the twins of the `OsProxy` tests of `tests/test_local_images_r726.py`. The Python
//! tests replace `os` inside the module. Here a `Disk` replaces one call of the system and
//! passes the others to the real one. The vectors cannot play a race, so these tests do.

#![cfg(unix)]

use std::cell::{Cell, RefCell};
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use ai_intervention_agent::images::MAX_TOTAL_BYTES;
use ai_intervention_agent::mcp::local_images::Reason;
use ai_intervention_agent::mcp::local_images::paths::is_inside;
use ai_intervention_agent::mcp::local_images::prepare::prepare_prompt_images;
use ai_intervention_agent::mcp::local_images::read::{Disk, RealDisk, Stat, read_image};
use aiia_types::PromptImage;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n some image bytes";

/// A fence: a folder that is allowed and a folder that is not, each holding one image.
struct Fence {
    _folder: tempfile::TempDir,
    inside: PathBuf,
    outside: PathBuf,
}

fn fence() -> Fence {
    let folder = tempfile::Builder::new()
        .prefix("li-")
        .tempdir_in("/tmp")
        .expect("temp dir in /tmp");
    let base = fs::canonicalize(folder.path()).expect("real path");
    let inside = base.join("inside");
    let outside = base.join("outside");
    fs::create_dir(&inside).expect("inside");
    fs::create_dir(&outside).expect("outside");
    fs::write(inside.join("ok.png"), PNG).expect("ok.png");
    fs::write(outside.join("secret.png"), PNG).expect("secret.png");
    Fence {
        _folder: folder,
        inside,
        outside,
    }
}

type Resolver<'a> = Box<dyn Fn(&Path) -> Option<PathBuf> + 'a>;
type Measure<'a> = Box<dyn Fn(&File) -> io::Result<Stat> + 'a>;

/// The real system with at most two calls replaced, and a count of the reads.
#[derive(Default)]
struct Tweaked<'a> {
    real_path: Option<Resolver<'a>>,
    fstat: Option<Measure<'a>>,
    reads: Cell<usize>,
    opened: RefCell<Vec<PathBuf>>,
}

impl Disk for Tweaked<'_> {
    fn open(&self, path: &Path) -> io::Result<File> {
        self.opened.borrow_mut().push(path.to_owned());
        RealDisk.open(path)
    }

    fn fstat(&self, file: &File) -> io::Result<Stat> {
        match &self.fstat {
            Some(replacement) => replacement(file),
            None => RealDisk.fstat(file),
        }
    }

    fn real_path(&self, path: &Path) -> Option<PathBuf> {
        match &self.real_path {
            Some(replacement) => replacement(path),
            None => RealDisk.real_path(path),
        }
    }

    fn stat(&self, path: &Path) -> io::Result<Stat> {
        RealDisk.stat(path)
    }

    fn read(&self, file: &mut File, buffer: &mut [u8]) -> io::Result<usize> {
        self.reads.set(self.reads.get() + 1);
        RealDisk.read(file, buffer)
    }
}

fn refusal(path: &Path, budget: u64, disk: &dyn Disk) -> Reason {
    read_image(path, budget, disk).expect_err("the reader should refuse")
}

/// Run `work` on a thread and give it five seconds. A call that blocks fails the test instead of
/// hanging it.
fn within_five_seconds<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
    unblock: impl FnOnce(),
) -> T {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let _ = sender.send(work());
    });
    match receiver.recv_timeout(Duration::from_secs(5)) {
        Ok(value) => value,
        Err(_) => {
            unblock();
            panic!("the call blocked");
        }
    }
}

fn make_fifo(path: &Path) {
    let status = Command::new("mkfifo").arg(path).status().expect("mkfifo");
    assert!(status.success(), "mkfifo failed");
}

#[test]
fn the_reader_returns_what_the_file_holds() {
    let fence = fence();
    let image = read_image(&fence.inside.join("ok.png"), MAX_TOTAL_BYTES, &RealDisk).expect("read");
    assert_eq!(
        image,
        PromptImage {
            mime_type: "image/png".to_owned(),
            data: PNG.to_vec()
        }
    );
}

#[test]
fn a_path_that_now_resolves_elsewhere_is_refused_even_for_the_same_file() {
    // The check of the inode cannot see this: both paths lead to one file.
    let fence = fence();
    let twin = fence.outside.join("twin.png");
    fs::hard_link(fence.inside.join("ok.png"), &twin).expect("hard link");
    let disk = Tweaked {
        real_path: Some(Box::new(move |_| Some(twin.clone()))),
        ..Tweaked::default()
    };
    assert_eq!(
        refusal(&fence.inside.join("ok.png"), MAX_TOTAL_BYTES, &disk),
        Reason::Unreadable
    );
}

#[test]
fn a_path_that_cannot_be_resolved_again_is_refused() {
    let fence = fence();
    let disk = Tweaked {
        real_path: Some(Box::new(|_| None)),
        ..Tweaked::default()
    };
    assert_eq!(
        refusal(&fence.inside.join("ok.png"), MAX_TOTAL_BYTES, &disk),
        Reason::Unreadable
    );
}

#[test]
fn a_file_replaced_while_it_is_open_is_refused() {
    // The same path before and after and another file behind it: only the inode shows it.
    let fence = fence();
    let target = fence.inside.join("ok.png");
    let replacement = fence.inside.join("replacement.png");
    let swap = {
        let target = target.clone();
        move |path: &Path| {
            let mut other = PNG.to_vec();
            other.extend_from_slice(b"other");
            fs::write(&replacement, other).expect("replacement");
            fs::rename(&replacement, &target).expect("replace");
            RealDisk.real_path(path)
        }
    };
    let disk = Tweaked {
        real_path: Some(Box::new(swap)),
        ..Tweaked::default()
    };
    assert_eq!(refusal(&target, MAX_TOTAL_BYTES, &disk), Reason::Unreadable);
}

#[test]
fn a_link_is_not_followed() {
    // A path that is a link is refused, though its target is an image. Two checks refuse it: the
    // open (`O_NOFOLLOW`) and the second resolution of the path. This test cannot tell which one
    // did. The next test can.
    let fence = fence();
    let link = fence.inside.join("link.png");
    std::os::unix::fs::symlink(fence.outside.join("secret.png"), &link).expect("symlink");
    assert_eq!(
        refusal(&link, MAX_TOTAL_BYTES, &RealDisk),
        Reason::Unreadable
    );
}

#[test]
fn the_open_alone_refuses_a_link() {
    // `O_NOFOLLOW` is the first line of defence, and the later checks of the reader refuse a
    // link as well. A test that leaves them in place passes without the flag. So this one looks
    // at the open on its own, and then at the reader with the second resolution made to agree
    // with the path, which leaves the open as the only check that can refuse the link.
    let fence = fence();
    let target = fence.outside.join("secret.png");
    let link = fence.inside.join("link.png");
    std::os::unix::fs::symlink(&target, &link).expect("symlink");

    assert!(RealDisk.open(&link).is_err(), "the open followed a link");
    assert!(
        RealDisk.open(&target).is_ok(),
        "the control: a file that is no link opens"
    );

    let agree: Resolver<'_> = Box::new(|path: &Path| Some(path.to_path_buf()));
    let disk = Tweaked {
        real_path: Some(agree),
        ..Tweaked::default()
    };
    assert_eq!(refusal(&link, MAX_TOTAL_BYTES, &disk), Reason::Unreadable);
    assert_eq!(
        disk.reads.get(),
        0,
        "no byte of the target was read through the link"
    );
}

#[test]
fn a_fifo_handed_to_the_reader_is_refused_without_blocking() {
    // O_NONBLOCK: opening a pipe for reading does not wait for a writer.
    let fence = fence();
    let pipe = fence.inside.join("pipe.png");
    make_fifo(&pipe);
    let unblock = {
        let pipe = pipe.clone();
        move || {
            let _ = fs::OpenOptions::new().write(true).open(&pipe);
        }
    };
    let reason = within_five_seconds(
        move || read_image(&pipe, MAX_TOTAL_BYTES, &RealDisk).expect_err("a pipe is no image"),
        unblock,
    );
    assert_eq!(reason, Reason::NotImage);
}

#[test]
fn a_fifo_named_in_a_prompt_does_not_stall_the_scan() {
    let fence = fence();
    let pipe = fence.inside.join("pipe.png");
    make_fifo(&pipe);
    let unblock = {
        let pipe = pipe.clone();
        move || {
            let _ = fs::OpenOptions::new().write(true).open(&pipe);
        }
    };
    let roots = vec![fence.inside.clone()];
    let prepared = within_five_seconds(
        move || prepare_prompt_images("![x](pipe.png)", "t", &roots, None, &RealDisk),
        unblock,
    );
    assert!(prepared.images.is_empty());
    let reasons: Vec<Reason> = prepared.skipped.iter().map(|item| item.reason).collect();
    assert_eq!(reasons, [Reason::NotFound]);
}

#[test]
fn a_special_file_is_refused_before_anything_is_read() {
    // Reading a device can have side effects, so the type of the file is checked first.
    let fence = fence();
    let as_a_device: Measure<'_> = Box::new(|file| {
        let real = RealDisk.fstat(file)?;
        Ok(Stat {
            regular: false,
            size: 0,
            identity: real.identity,
        })
    });
    let disk = Tweaked {
        fstat: Some(as_a_device),
        ..Tweaked::default()
    };
    assert_eq!(
        refusal(&fence.inside.join("ok.png"), MAX_TOTAL_BYTES, &disk),
        Reason::NotImage
    );
    assert_eq!(disk.reads.get(), 0);
}

#[test]
fn a_file_that_grows_after_it_was_measured_is_refused() {
    let fence = fence();
    let growing = fence.inside.join("growing.png");
    let mut bytes = PNG.to_vec();
    bytes.resize(PNG.len() + 4096, 0);
    fs::write(&growing, bytes).expect("growing.png");
    let understated: Measure<'_> = Box::new(|file| {
        let real = RealDisk.fstat(file)?;
        Ok(Stat {
            regular: real.regular,
            size: PNG.len() as u64,
            identity: real.identity,
        })
    });
    let disk = Tweaked {
        fstat: Some(understated),
        ..Tweaked::default()
    };
    let budget = PNG.len() as u64 + 16;
    assert_eq!(refusal(&growing, budget, &disk), Reason::TooLarge);
}

#[test]
fn a_reference_that_changes_under_the_reader_is_refused() {
    let fence = fence();
    let secret = fence.outside.join("secret.png");
    let disk = Tweaked {
        real_path: Some(Box::new(move |path| {
            if path.file_name().is_some_and(|name| name == "ok.png") {
                Some(secret.clone())
            } else {
                RealDisk.real_path(path)
            }
        })),
        ..Tweaked::default()
    };
    let roots = vec![fence.inside.clone()];
    let prepared = prepare_prompt_images("![x](ok.png)", "t", &roots, None, &disk);
    assert!(prepared.images.is_empty());
    let reasons: Vec<Reason> = prepared.skipped.iter().map(|item| item.reason).collect();
    assert_eq!(reasons, [Reason::Unreadable]);
    assert_eq!(disk.opened.borrow().len(), 1);
}

#[test]
fn a_file_that_is_not_an_image_is_not_opened() {
    let fence = fence();
    fs::write(fence.inside.join("notes.txt"), b"text").expect("notes.txt");
    let disk = Tweaked::default();
    assert_eq!(
        refusal(&fence.inside.join("notes.txt"), MAX_TOTAL_BYTES, &disk),
        Reason::NotImage
    );
    assert!(disk.opened.borrow().is_empty());
}

#[test]
fn a_folder_and_its_ancestors_are_told_apart() {
    let root = Path::new("/srv/pictures");
    assert!(is_inside(Path::new("/srv/pictures"), root));
    assert!(is_inside(Path::new("/srv/pictures/a/b/c.png"), root));
    assert!(!is_inside(Path::new("/srv"), root));
    assert!(!is_inside(Path::new("/srv/pictures2/a.png"), root));
}

#[test]
fn the_file_system_decides_what_counts_as_the_same_folder() {
    // On a case-insensitive file system /x/Pictures is /x/pictures. The Python test replaces
    // `samefile`. This one asks the machine, and states what each kind of machine must answer.
    let fence = fence();
    let root = fence.inside.join("Pictures");
    fs::create_dir(&root).expect("Pictures");
    let probe = fence.inside.join("pictures").join("albums").join("a.png");
    let insensitive = fs::metadata(fence.inside.join("PICTURES")).is_ok();
    assert_eq!(is_inside(&probe, &root), insensitive);
}
