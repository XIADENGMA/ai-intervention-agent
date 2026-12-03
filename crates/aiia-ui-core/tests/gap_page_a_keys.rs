//! Host locks for the keys of the page while a dialog is open (slice `gap-page-a`).
//!
//! Each test makes the assertions of a Python test that ran `app.js` in a Node `vm`, and names it
//! in a comment. The Python tests stub the page around `handleGlobalKeydown` and
//! `handleCodePasteModalKeydown`. Here the stub is a small fake of the `PastePage` of the dialog
//! and the real rules of `aiia-ui-core`:
//!
//! - `test_page_keys_stay_out_of_dialogs_r1063.py`: the handler of the page;
//! - `test_enter_shortcut_stays_out_of_dialogs_r1033.py`: the handler of the page and the box;
//! - `test_dialogs_leave_ime_keys_alone_r1042.py`: the code box half. The settings panel half is
//!   in `crates/aiia-ui/src/settings/tests.rs`.
//!
//! The browser rows `GPA-01` (the keys behind each dialog) and `GPA-02` (the keys of an input
//! method) of `tools/browser/g_page_a.mjs` press the same keys on the real page, in Chromium and
//! WebKit.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use aiia_ui_core::code_paste::{
    AnswerCursor, CodePaste, InsertPlan, KeyFacts, PastePage, Read, ReadFailure,
};
use aiia_ui_core::shortcuts::global::{PageAction, PageKey, PageState, handle_global_keydown};
use aiia_ui_core::shortcuts::{KeyEvent, OPEN_MODAL_SELECTOR, Target};

// ---- the page keys ------------------------------------------------------------------------

/// The platforms of the Python tests. `mac` and `windows` and `linux` differ in the key that
/// stands for "the platform key": Cmd on a Mac, Ctrl on the others.
const PLATFORMS: [&str; 3] = ["mac", "windows", "linux"];

fn is_mac(platform: &str) -> bool {
    platform == "mac"
}

fn body() -> Target {
    Target {
        tag_name: Some("BODY".to_owned()),
        is_content_editable: false,
    }
}

fn event(key: &str) -> KeyEvent {
    KeyEvent {
        key: key.to_owned(),
        ..KeyEvent::default()
    }
}

/// The four keys of `KEYS` in `test_page_keys_stay_out_of_dialogs_r1063.py`, as each platform
/// sends them. Option+C types `ç` on a Mac, so only its code says C.
fn r1063_keys(platform: &str) -> [(&'static str, KeyEvent); 4] {
    let mac = is_mac(platform);
    let platform_key = |event: KeyEvent| KeyEvent {
        meta: mac,
        ctrl: !mac,
        ..event
    };
    [
        (
            "alt_c",
            KeyEvent {
                alt: true,
                key: if mac { "ç" } else { "c" }.to_owned(),
                code: "KeyC".to_owned(),
                ..KeyEvent::default()
            },
        ),
        ("upload", platform_key(event("u"))),
        ("delete", event("Delete")),
        (
            "notification",
            platform_key(KeyEvent {
                shift: true,
                ..event("N")
            }),
        ),
    ]
}

/// How often each action ran, as the `counts` of the Python harness.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct Counts {
    insert: u32,
    upload: u32,
    clear: u32,
    notification: u32,
    submit: u32,
}

impl Counts {
    fn add(&mut self, action: PageAction) {
        match action {
            PageAction::None => {}
            PageAction::Submit => self.submit += 1,
            PageAction::InsertCodeFromClipboard => self.insert += 1,
            PageAction::UploadImage => self.upload += 1,
            PageAction::ClearAllImages => self.clear += 1,
            PageAction::TestNotification => self.notification += 1,
        }
    }
}

fn state(platform: &str, modal_open: bool, has_selected_images: bool) -> PageState {
    PageState {
        is_mac: is_mac(platform),
        modal_open,
        has_selected_images,
    }
}

/// Every key once: what each one prevented, and the counts after it, under one `counts`.
fn press_all(platform: &str, modal_open: bool, counts: &mut Counts) -> Vec<(&'static str, bool)> {
    r1063_keys(platform)
        .into_iter()
        .map(|(name, key)| {
            let outcome =
                handle_global_keydown(&key, Some(&body()), &state(platform, modal_open, true));
            counts.add(outcome.action);
            (name, outcome.prevent_default)
        })
        .collect()
}

// `test_the_keys_do_nothing_behind_a_dialog_and_work_again_after_it` (`source` is `app.js` or the
// build `app.min.js`: the Rust page has one source, so each platform is one case here). The first
// round is `test_with_no_dialog_open_the_keys_work`. The second round is
// `test_an_open_dialog_keeps_the_keys_from_acting_on_the_answer`: its `taken` list is the
// `prevented` flags, Delete false and the other two true. The three dialogs of that test
// (settings, image, help) differ only in the DOM that makes the page ask `modal_open`. Browser row
// GPA-01 opens each of them on the real page.
#[test]
fn the_keys_do_nothing_behind_a_dialog_and_work_again_after_it() {
    for platform in PLATFORMS {
        let mut counts = Counts::default();
        let closed = press_all(platform, false, &mut counts);
        let once = Counts {
            insert: 1,
            upload: 1,
            clear: 1,
            notification: 1,
            submit: 0,
        };
        // an ordinary page: each key does its thing once
        assert_eq!(
            closed,
            [
                ("alt_c", true),
                ("upload", true),
                ("delete", true),
                ("notification", true)
            ],
            "{platform}"
        );
        assert_eq!(counts, once, "{platform}");
        // a dialog over it: the three keys are inert; the two that the browser also uses stay
        // taken, Delete is left to whatever the focus can do with it, and the test notification
        // (nothing behind the dialog) works
        let open = press_all(platform, true, &mut counts);
        assert_eq!(
            open,
            [
                ("alt_c", true),
                ("upload", true),
                ("delete", false),
                ("notification", true)
            ],
            "{platform}"
        );
        assert_eq!(
            counts,
            Counts {
                notification: 2,
                ..once.clone()
            },
            "{platform}"
        );
        // the dialog is gone: they work again
        press_all(platform, false, &mut counts);
        assert_eq!(
            counts,
            Counts {
                insert: 2,
                upload: 2,
                clear: 2,
                notification: 3,
                submit: 0,
            },
            "{platform}"
        );
    }
}

// `test_delete_still_leaves_a_field_and_an_empty_strip_alone`
#[test]
fn delete_still_leaves_a_field_and_an_empty_strip_alone() {
    let fields = [
        Target {
            tag_name: Some("TEXTAREA".to_owned()),
            is_content_editable: false,
        },
        Target {
            tag_name: Some("INPUT".to_owned()),
            is_content_editable: false,
        },
        Target {
            tag_name: Some("SELECT".to_owned()),
            is_content_editable: false,
        },
        Target {
            tag_name: None,
            is_content_editable: true,
        },
    ];
    let mut counts = Counts::default();
    for target in &fields {
        let outcome =
            handle_global_keydown(&event("Delete"), Some(target), &state("linux", false, true));
        counts.add(outcome.action);
    }
    assert_eq!(counts.clear, 0, "in fields");
    let outcome = handle_global_keydown(
        &event("Delete"),
        Some(&body()),
        &state("linux", false, false),
    );
    counts.add(outcome.action);
    assert_eq!(counts.clear, 0, "no pictures");
}

// `test_the_page_shortcut_does_not_send_the_answer_behind_a_dialog` (one case per platform):
// the send key is taken in both states, and it sends only with no dialog open. The Python test
// also records the selector that the page asked: it is the same text for every question.
// `test_an_open_dialog_keeps_the_shortcut_from_sending_the_answer` (settings, image, help) is the
// same rule with a different DOM, in browser row GPA-01.
// `test_the_page_asks_the_same_question_as_the_task_keys` counts a selector in two old files: the
// Rust page has the one constant `OPEN_MODAL_SELECTOR`.
#[test]
fn the_page_shortcut_does_not_send_the_answer_behind_a_dialog() {
    assert_eq!(
        OPEN_MODAL_SELECTOR,
        r#"[aria-modal="true"]:not([hidden]):not(.hidden)"#
    );
    for platform in PLATFORMS {
        let mac = is_mac(platform);
        let send = KeyEvent {
            meta: mac,
            ctrl: !mac,
            ..event("Enter")
        };
        let mut counts = Counts::default();
        let mut prevented = Vec::new();
        for modal_open in [false, true, false] {
            let outcome =
                handle_global_keydown(&send, Some(&body()), &state(platform, modal_open, false));
            counts.add(outcome.action);
            prevented.push(outcome.prevent_default);
        }
        assert_eq!(counts.submit, 2, "{platform}: the first and the last send");
        assert_eq!(prevented, [true, true, true], "{platform}");
        // The first press sent, the second (dialog open) did not.
        let open = handle_global_keydown(&send, Some(&body()), &state(platform, true, false));
        assert_eq!(open.action, PageAction::None, "{platform}");
        assert!(open.prevent_default, "{platform}");
        let closed = handle_global_keydown(&send, Some(&body()), &state(platform, false, false));
        assert_eq!(closed.action, PageAction::Submit, "{platform}");
    }
}

// ---- the Insert code box ------------------------------------------------------------------

/// The fake of the page around the dialog: an answer box, a dialog with a text area, and a log.
struct Fake {
    mac: bool,
    open: Cell<bool>,
    dialog_text: RefCell<String>,
    /// The answer box as UTF-16 units, and its caret.
    answer: RefCell<(Vec<u16>, usize)>,
    log: RefCell<Vec<String>>,
    errors: Cell<u32>,
    inert: Cell<bool>,
    listening: Cell<bool>,
}

impl Fake {
    fn new(platform: &str) -> Rc<Self> {
        Rc::new(Self {
            mac: is_mac(platform),
            open: Cell::new(false),
            dialog_text: RefCell::new(String::new()),
            answer: RefCell::new((Vec::new(), 0)),
            log: RefCell::new(Vec::new()),
            errors: Cell::new(0),
            inert: Cell::new(false),
            listening: Cell::new(false),
        })
    }

    fn note(&self, line: &str) {
        self.log.borrow_mut().push(line.to_owned());
    }

    fn answer_text(&self) -> String {
        String::from_utf16_lossy(&self.answer.borrow().0)
    }

    fn set_answer(&self, text: &str) {
        let value: Vec<u16> = text.encode_utf16().collect();
        let caret = value.len();
        *self.answer.borrow_mut() = (value, caret);
    }

    fn calls(&self) -> Vec<String> {
        self.log.borrow().clone()
    }
}

struct Page(Rc<Fake>);

impl PastePage for Page {
    type El = String;

    fn translate(&self, key: &str) -> String {
        key.to_owned()
    }

    fn show_error(&self, _text: &str) {
        self.0.errors.set(self.0.errors.get() + 1);
        self.0.note("error");
    }

    fn show_success(&self, _text: &str) {
        self.0.note("success");
    }

    fn log_read_failure(&self, _failure: &ReadFailure) {}

    fn is_secure_context(&self) -> bool {
        true
    }

    fn clipboard_can_read(&self) -> bool {
        false
    }

    fn platform_key_is_meta(&self) -> bool {
        self.0.mac
    }

    fn has_panel(&self) -> bool {
        true
    }

    fn has_dialog(&self) -> bool {
        true
    }

    fn dialog_is_open(&self) -> bool {
        self.0.open.get()
    }

    fn show_dialog(&self) {
        self.0.open.set(true);
    }

    fn hide_dialog(&self) {
        self.0.open.set(false);
        self.0.note("close");
    }

    fn dialog_text(&self) -> String {
        self.0.dialog_text.borrow().clone()
    }

    fn set_dialog_text(&self, text: &str) {
        *self.0.dialog_text.borrow_mut() = text.to_owned();
    }

    fn set_hint(&self, _key: &str, _text: &str) {}

    fn set_background_inert(&self, on: bool) {
        self.0.inert.set(on);
    }

    fn focus_dialog_textarea(&self) -> bool {
        true
    }

    fn active_element(&self) -> Option<String> {
        Some("insert-code-btn".to_owned())
    }

    fn is_in_document(&self, _element: &String) -> bool {
        true
    }

    fn focus_element(&self, _element: &String) -> bool {
        true
    }

    fn focus_answer(&self) -> bool {
        true
    }

    fn answer_cursor(&self) -> Option<AnswerCursor> {
        let (value, caret) = &*self.0.answer.borrow();
        let caret = (*caret).min(value.len());
        Some(AnswerCursor {
            cursor: caret,
            before_ends_with_newline: caret > 0 && value[caret - 1] == 10,
            after_len: value.len() - caret,
            after_starts_with_newline: value.get(caret) == Some(&10),
        })
    }

    fn insert_into_answer(&self, plan: &InsertPlan) {
        let mut answer = self.0.answer.borrow_mut();
        let at = plan.cursor.min(answer.0.len());
        let mut value = answer.0[..at].to_vec();
        value.extend(plan.block().encode_utf16());
        value.extend_from_slice(&answer.0[at..]);
        answer.1 = plan.new_cursor();
        answer.0 = value;
        drop(answer);
        self.0.note("insert");
    }

    fn start_read_timer(&self, _read: &Read, _ms: u32) {}

    fn cancel_read_timer(&self, _read: &Read) {}

    fn start_focus_timer(&self) {}

    fn cancel_focus_timer(&self) {}

    fn set_keydown_listener(&self, on: bool) {
        self.0.listening.set(on);
    }
}

fn boxed(platform: &str) -> (Rc<Fake>, CodePaste<Page>) {
    let fake = Fake::new(platform);
    let code = CodePaste::new(Page(fake.clone()));
    (fake, code)
}

/// The platform key of the page: `{metaKey: true}` on a Mac, `{ctrlKey: true}` elsewhere.
fn platform_key(platform: &str) -> (bool, bool) {
    (is_mac(platform), !is_mac(platform))
}

/// The Python `press` for the box: what the handler did, as the log of `calls` and whether the
/// event was prevented. A key that goes to the focus trap is `trap:<key>`.
fn press_box(
    fake: &Fake,
    code: &CodePaste<Page>,
    facts: &KeyFacts<'_>,
    calls: &mut Vec<String>,
) -> bool {
    let before = fake.calls().len();
    let outcome = code.on_keydown(facts);
    for line in fake.calls().into_iter().skip(before) {
        // `insert` and `close` are the two calls that the Python stubs record.
        if line == "insert" || line == "close" {
            calls.push(line);
        }
    }
    if outcome.trap_tab {
        calls.push(format!("trap:{}", facts.key));
    }
    outcome.prevent_default
}

fn facts(key: &str) -> KeyFacts<'_> {
    KeyFacts {
        key,
        key_code: 0,
        is_composing: false,
        meta: false,
        ctrl: false,
        repeat: false,
    }
}

fn with_platform_key<'a>(platform: &str, base: KeyFacts<'a>) -> KeyFacts<'a> {
    let (meta, ctrl) = platform_key(platform);
    KeyFacts { meta, ctrl, ..base }
}

// `test_the_code_box_handler_takes_the_key_itself` (one case per platform): the right key inserts
// once and keeps its default away; a held key does nothing but is still taken; the other
// platform's key and a plain Enter go to the focus trap, which only looks at Tab.
#[test]
fn the_code_box_handler_takes_the_key_itself() {
    for platform in PLATFORMS {
        let (fake, code) = boxed(platform);
        code.open_dialog(None);
        *fake.dialog_text.borrow_mut() = "x = 1".to_owned();
        let mut calls = Vec::new();
        let first = press_box(
            &fake,
            &code,
            &with_platform_key(platform, facts("Enter")),
            &mut calls,
        );
        // The page closed the box when it inserted. A held key and the others meet a box that is
        // still waiting in the Python harness (its stub does not close), so open it again.
        code.open_dialog(None);
        *fake.dialog_text.borrow_mut() = "x = 1".to_owned();
        let held = press_box(
            &fake,
            &code,
            &KeyFacts {
                repeat: true,
                ..with_platform_key(platform, facts("Enter"))
            },
            &mut calls,
        );
        let other = if is_mac(platform) {
            KeyFacts {
                ctrl: true,
                ..facts("Enter")
            }
        } else {
            KeyFacts {
                meta: true,
                ..facts("Enter")
            }
        };
        let wrong_key = press_box(&fake, &code, &other, &mut calls);
        let plain = press_box(&fake, &code, &facts("Enter"), &mut calls);
        assert_eq!(
            calls,
            ["insert", "close", "trap:Enter", "trap:Enter"],
            "{platform}"
        );
        assert_eq!(
            [first, held, wrong_key, plain],
            [true, true, false, false],
            "{platform}"
        );
    }
}

/// The two ways a browser marks a key that belongs to an input method, as `IME_MARKS` lists them
/// in `test_dialogs_leave_ime_keys_alone_r1042.py`: `(name, isComposing, keyCode)`.
const IME_MARKS: [(&str, bool, u32); 3] = [
    ("inside the composition", true, 229),
    ("composition flag only", true, 0),
    ("Safari: key code 229 after compositionend", false, 229),
];

// `test_code_box_keeps_its_hands_off_the_keys_of_an_ime` (one case per platform and mark).
#[test]
fn code_box_keeps_its_hands_off_the_keys_of_an_ime() {
    for platform in PLATFORMS {
        for (mark, is_composing, key_code) in IME_MARKS {
            let (fake, code) = boxed(platform);
            code.open_dialog(None);
            *fake.dialog_text.borrow_mut() = "x = 1".to_owned();
            let marked = |base: KeyFacts<'static>| KeyFacts {
                is_composing,
                key_code,
                ..base
            };
            let mut calls = Vec::new();
            let prevented = [
                press_box(&fake, &code, &marked(facts("Escape")), &mut calls),
                press_box(&fake, &code, &marked(facts("Tab")), &mut calls),
                press_box(
                    &fake,
                    &code,
                    &marked(with_platform_key(platform, facts("Enter"))),
                    &mut calls,
                ),
            ];
            assert!(calls.is_empty(), "{platform} {mark}: {calls:?}");
            assert_eq!(prevented, [false, false, false], "{platform} {mark}");
            assert!(fake.open.get(), "{platform} {mark}: the box stays open");
            assert_eq!(
                fake.answer_text(),
                "",
                "{platform} {mark}: nothing was inserted"
            );
        }
    }
}

// `test_code_box_still_closes_traps_and_inserts_outside_a_composition` (one case per platform).
#[test]
fn code_box_still_closes_traps_and_inserts_outside_a_composition() {
    for platform in PLATFORMS {
        let (fake, code) = boxed(platform);
        code.open_dialog(None);
        *fake.dialog_text.borrow_mut() = "x = 1".to_owned();
        let plain = |key| KeyFacts {
            key_code: 0,
            ..facts(key)
        };
        let mut calls = Vec::new();
        press_box(
            &fake,
            &code,
            &KeyFacts {
                key_code: 27,
                ..plain("Escape")
            },
            &mut calls,
        );
        press_box(
            &fake,
            &code,
            &KeyFacts {
                key_code: 9,
                ..plain("Tab")
            },
            &mut calls,
        );
        code.open_dialog(None);
        *fake.dialog_text.borrow_mut() = "x = 1".to_owned();
        press_box(
            &fake,
            &code,
            &KeyFacts {
                key_code: 13,
                ..with_platform_key(platform, facts("Enter"))
            },
            &mut calls,
        );
        assert_eq!(
            calls,
            ["close", "trap:Tab", "insert", "close"],
            "{platform}"
        );
    }
}

// ---- the page and the box together --------------------------------------------------------

/// The Python `press` of the whole page: every handler of the document sees the key, the page
/// handler first (it was there from the start) and the box handler second (it joins when the box
/// opens). Returns `(submits added, prevented by the page, prevented by the box)`.
struct Session {
    platform: &'static str,
    fake: Rc<Fake>,
    code: CodePaste<Page>,
    submits: u32,
    traps: Vec<String>,
}

impl Session {
    fn new(platform: &'static str) -> Self {
        let (fake, code) = boxed(platform);
        Self {
            platform,
            fake,
            code,
            submits: 0,
            traps: Vec::new(),
        }
    }

    fn open_box(&self) {
        self.code.open_dialog(None);
    }

    fn type_in_box(&self, text: &str) {
        *self.fake.dialog_text.borrow_mut() = text.to_owned();
    }

    fn is_open(&self) -> bool {
        self.fake.open.get()
    }

    fn press(&mut self, key: KeyEvent) -> bool {
        let page: PageKey = handle_global_keydown(
            &key,
            Some(&body()),
            &state(self.platform, self.is_open(), false),
        );
        if page.action == PageAction::Submit {
            self.submits += 1;
        }
        let mut prevented = page.prevent_default;
        if self.fake.listening.get() {
            let outcome = self.code.on_keydown(&KeyFacts {
                key: &key.key,
                key_code: key.key_code,
                is_composing: key.is_composing,
                meta: key.meta,
                ctrl: key.ctrl,
                repeat: key.repeat,
            });
            prevented |= outcome.prevent_default;
            if outcome.trap_tab {
                self.traps.push(key.key.clone());
            }
        }
        prevented
    }

    fn send_key(&mut self, repeat: bool) -> bool {
        let (meta, ctrl) = platform_key(self.platform);
        self.press(KeyEvent {
            meta,
            ctrl,
            repeat,
            ..event("Enter")
        })
    }
}

// `test_with_no_dialog_open_the_shortcut_sends_the_answer`.
#[test]
fn with_no_dialog_open_the_shortcut_sends_the_answer() {
    let mut page = Session::new("mac");
    page.send_key(false);
    assert_eq!(page.submits, 1);
}

// `test_in_the_code_box_the_shortcut_inserts_the_code_and_sends_nothing`.
#[test]
fn in_the_code_box_the_shortcut_inserts_the_code_and_sends_nothing() {
    let mut page = Session::new("mac");
    page.fake.set_answer("My answer");
    page.open_box();
    page.type_in_box("print(1)");
    let prevented = page.send_key(false);
    assert_eq!(page.submits, 0);
    assert!(!page.is_open());
    assert_eq!(page.fake.answer_text(), "My answer\n```\nprint(1)\n```\n");
    assert!(prevented);
    assert!(page.traps.is_empty());
}

// `test_on_windows_the_code_box_takes_ctrl_enter_not_cmd_enter`.
#[test]
fn on_windows_the_code_box_takes_ctrl_enter_not_cmd_enter() {
    let mut page = Session::new("windows");
    page.open_box();
    page.type_in_box("print(1)");
    // The platform key is Ctrl. Meta (the Windows key) is not it.
    page.press(KeyEvent {
        meta: true,
        ..event("Enter")
    });
    assert!(page.is_open());
    assert_eq!(page.fake.answer_text(), "");
    page.send_key(false);
    assert!(!page.is_open());
    assert_eq!(page.fake.answer_text(), "```\nprint(1)\n```\n");
    assert_eq!(page.submits, 0);
}

// `test_a_held_shortcut_with_nothing_in_the_box_complains_once`.
#[test]
fn a_held_shortcut_with_nothing_in_the_box_complains_once() {
    let mut page = Session::new("mac");
    page.open_box();
    page.type_in_box("");
    page.send_key(false);
    for _ in 0..4 {
        page.send_key(true);
    }
    assert_eq!(page.fake.errors.get(), 1);
    assert!(page.is_open());
    assert_eq!(page.submits, 0);
}

// `test_a_held_shortcut_inserts_the_code_once`.
#[test]
fn a_held_shortcut_inserts_the_code_once() {
    let mut page = Session::new("mac");
    page.open_box();
    page.type_in_box("print(1)");
    page.send_key(false);
    // The box is closed now. The repeats of the held key find the page again.
    for _ in 0..4 {
        page.send_key(true);
    }
    assert_eq!(page.submits, 0);
    assert_eq!(page.fake.answer_text(), "```\nprint(1)\n```\n");
}

// `test_the_shortcut_with_nothing_in_the_code_box_says_so_and_keeps_it_open`.
#[test]
fn the_shortcut_with_nothing_in_the_code_box_says_so_and_keeps_it_open() {
    let mut page = Session::new("mac");
    page.open_box();
    page.type_in_box("   ");
    page.send_key(false);
    assert_eq!(page.submits, 0);
    assert!(page.is_open());
    assert_eq!(page.fake.answer_text(), "");
    assert_eq!(page.fake.errors.get(), 1);
}

// `test_the_code_box_still_closes_on_escape_and_traps_tab`.
#[test]
fn the_code_box_still_closes_on_escape_and_traps_tab() {
    let mut page = Session::new("mac");
    page.open_box();
    page.press(event("Tab"));
    page.press(event("Escape"));
    assert_eq!(page.traps, ["Tab"]);
    assert!(!page.is_open());
    assert_eq!(page.submits, 0);
}

// `test_after_the_code_box_closes_the_shortcut_sends_again`.
#[test]
fn after_the_code_box_closes_the_shortcut_sends_again() {
    let mut page = Session::new("mac");
    page.open_box();
    page.press(event("Escape"));
    page.send_key(false);
    assert_eq!(page.submits, 1);
}

// `test_option_c_in_the_code_box_does_not_insert_the_clipboard_behind_it`: with the box open the
// key is taken (the browser keeps its own default away) and nothing reads the clipboard.
#[test]
fn option_c_in_the_code_box_does_not_insert_the_clipboard_behind_it() {
    let alt_c = r1063_keys("mac")[0].1.clone();
    let open = handle_global_keydown(&alt_c, Some(&body()), &state("mac", true, true));
    assert!(open.prevent_default);
    assert_eq!(open.action, PageAction::None);
    let closed = handle_global_keydown(&alt_c, Some(&body()), &state("mac", false, true));
    assert_eq!(closed.action, PageAction::InsertCodeFromClipboard);
}
