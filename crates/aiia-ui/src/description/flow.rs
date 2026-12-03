//! The two ways the old page painted a message, and the rules that decide whether to paint.
//!
//! `renderMarkdownContent` (`app.js:604`) waits for the next frame and copies the markup in
//! through a fragment. `updateDescriptionDisplay` (`multi_task.js:2955`) paints at once and sets
//! `innerHTML`. They differ in what they remember on the element and in what makes them skip, and
//! the page uses both: the first for the message of the first load, the second for the details of
//! a task. Both keep their rules here, so a message that one painted is skipped or repainted by
//! the other as it was in the old page.
//!
//! Both end with the same steps in the same order: highlight the code, put a copy button in each
//! toolbar, make the pictures open large, and hand the formulas to MathJax. The element is behind
//! [`Surface`], so the order and the skips run on the host against a recording surface.

use std::cell::Cell;
use std::rc::Rc;

use aiia_ui_render::{Rendered, limits};
use aiia_ui_web::timers::{Scheduler, TimerToken};

/// What the element carries from one paint to the next: `dataset.renderedContent`,
/// `dataset.renderedPrompt` and whether `childNodes` is not empty.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Marks {
    /// `data-rendered-content`. `None` is an attribute that is not there, and `Some("")` one that
    /// is there and empty, which are different for the check of `renderedPrompt`.
    pub content: Option<String>,
    /// `data-rendered-prompt`.
    pub prompt: Option<String>,
    pub has_children: bool,
}

/// How the markup goes into the element.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Put {
    /// Parse it in a detached `<div>` and move the children over, as `renderMarkdownContent`
    /// does.
    Copied,
    /// `innerHTML = markup`, as `updateDescriptionDisplay` does.
    Direct,
}

/// What kind of markup it is. The element gets the same nodes either way. The old page made the
/// plain block as an element and the Markdown as a string, and the trace of a test tells them
/// apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Body {
    /// The message was over the Markdown limit: one code block with the text as written.
    Plain,
    Markup,
}

/// An element that a message is painted into.
pub trait Surface {
    fn marks(&self) -> Marks;
    /// `removeAttribute("data-i18n")`: the element no longer holds a translatable text, so a
    /// language switch does not overwrite the message.
    fn forget_i18n(&self);
    /// `textContent = t("page.loading")`.
    fn show_loading(&self);
    /// Render a text with the rules and the URL check of the page.
    fn render(&self, text: &str) -> Rendered;
    fn put(&self, html: &str, body: Body, how: Put);
    fn mark_content(&self, content: &str);
    fn mark_prompt(&self, prompt: &str);
    /// `Prism.highlightAllUnder(element)`, where Prism is there.
    fn highlight(&self);
    /// The copy button of every `code-toolbar`.
    fn add_copy_buttons(&self);
    /// `enablePromptImageZoom(element)`.
    fn enable_zoom(&self);
    /// `loadMathJaxIfNeeded(element, element.textContent)`.
    fn typeset(&self);
}

/// A frame that has been asked for. Dropping the token cancels it, so the owner keeps the token
/// until `done` says the frame has run.
pub struct Pending {
    pub token: TimerToken,
    pub done: Rc<Cell<bool>>,
}

/// `renderMarkdownContent(element, content, true)`.
///
/// Gives `None` when the element already shows this content. Otherwise the paint waits for the
/// next frame, and the frame decides again, because another paint may have come in between.
pub fn markdown_into(
    surface: &Rc<dyn Surface>,
    scheduler: &dyn Scheduler,
    content: &str,
) -> Option<Pending> {
    let marks = surface.marks();
    if !content.is_empty() && marks.content.as_deref() == Some(content) && marks.has_children {
        return None;
    }
    let done = Rc::new(Cell::new(false));
    let frame_done = Rc::clone(&done);
    let surface = Rc::clone(surface);
    let content = content.to_owned();
    let token = scheduler.next_frame(Box::new(move || {
        frame(surface.as_ref(), &content);
        frame_done.set(true);
    }));
    Some(Pending { token, done })
}

/// The body of the frame of `renderMarkdownContent`.
fn frame(surface: &dyn Surface, content: &str) {
    if content.is_empty() {
        surface.show_loading();
        return;
    }
    // A paint of `updateDescriptionDisplay` came first and left its mark: it wins.
    let marks = surface.marks();
    if marks.prompt.is_some() && marks.has_children {
        return;
    }
    surface.forget_i18n();
    paint(surface, content, Put::Copied);
    surface.mark_content(content);
    surface.mark_prompt(content);
    finish(surface);
}

/// `updateDescriptionDisplay(prompt)`: paint now, unless the element already shows this prompt.
pub fn update_now(surface: &dyn Surface, prompt: &str) {
    let marks = surface.marks();
    if marks.prompt.as_deref() == Some(prompt) && marks.has_children {
        return;
    }
    surface.forget_i18n();
    paint(surface, prompt, Put::Direct);
    surface.mark_prompt(prompt);
    finish(surface);
}

fn paint(surface: &dyn Surface, text: &str, how: Put) {
    let rendered = surface.render(text);
    let body = if limits::exceeds_markdown_limit(text) {
        Body::Plain
    } else {
        Body::Markup
    };
    surface.put(&rendered.html, body, how);
}

/// The steps that follow the markup, in the order of the old page.
fn finish(surface: &dyn Surface) {
    surface.highlight();
    surface.add_copy_buttons();
    surface.enable_zoom();
    surface.typeset();
}

/// A surface that runs on the host and writes down what it was asked to do.
pub mod doubles {
    use std::cell::{Cell, RefCell};

    use aiia_ui_render::{HostUrlCheck, Rendered, render_with};

    use super::{Body, Marks, Put, Surface};

    /// Keeps the marks and the number of children in plain fields, and one line per call in
    /// `trace`. A call that writes to the element changes the fields as the browser would.
    #[derive(Default)]
    pub struct RecordingSurface {
        pub marks: RefCell<Marks>,
        pub trace: RefCell<Vec<String>>,
        /// What `render` gave last, for a test that wants the markup.
        pub last_html: RefCell<String>,
        pub renders: Cell<u32>,
    }

    impl RecordingSurface {
        pub fn new(marks: Marks) -> Self {
            Self {
                marks: RefCell::new(marks),
                ..Self::default()
            }
        }

        fn note(&self, line: &str) {
            self.trace.borrow_mut().push(line.to_owned());
        }

        /// The lines since the last call.
        pub fn take_trace(&self) -> Vec<String> {
            std::mem::take(&mut *self.trace.borrow_mut())
        }
    }

    impl Surface for RecordingSurface {
        fn marks(&self) -> Marks {
            self.marks.borrow().clone()
        }

        fn forget_i18n(&self) {
            self.note("i18n");
        }

        fn show_loading(&self) {
            self.note("loading");
            self.marks.borrow_mut().has_children = true;
        }

        fn render(&self, text: &str) -> Rendered {
            self.renders.set(self.renders.get() + 1);
            render_with(text, &HostUrlCheck)
        }

        fn put(&self, html: &str, body: Body, how: Put) {
            let name = match body {
                Body::Plain => "plain",
                Body::Markup => "html",
            };
            let way = match how {
                Put::Copied => "copied",
                Put::Direct => "direct",
            };
            self.note(&format!("{name} {way}"));
            *self.last_html.borrow_mut() = html.to_owned();
            self.marks.borrow_mut().has_children = !html.is_empty();
        }

        fn mark_content(&self, content: &str) {
            self.note("mark_content");
            self.marks.borrow_mut().content = Some(content.to_owned());
        }

        fn mark_prompt(&self, prompt: &str) {
            self.note("mark_prompt");
            self.marks.borrow_mut().prompt = Some(prompt.to_owned());
        }

        fn highlight(&self) {
            self.note("prism");
        }

        fn add_copy_buttons(&self) {
            self.note("buttons");
        }

        fn enable_zoom(&self) {
            self.note("zoom");
        }

        fn typeset(&self) {
            self.note("math");
        }
    }
}

#[cfg(test)]
mod tests {
    use aiia_ui_web::timers::{FRAME_MS, ManualScheduler};

    use super::doubles::RecordingSurface;
    use super::*;

    fn surface(marks: Marks) -> Rc<RecordingSurface> {
        Rc::new(RecordingSurface::new(marks))
    }

    #[test]
    fn a_deferred_paint_waits_for_the_frame_and_then_runs_every_step_in_order() {
        let scheduler = ManualScheduler::new();
        let surface = surface(Marks::default());
        let dynamic: Rc<dyn Surface> = surface.clone();
        let pending = markdown_into(&dynamic, &scheduler, "# one").expect("a paint is scheduled");
        assert!(surface.take_trace().is_empty());
        assert!(!pending.done.get());
        scheduler.advance(FRAME_MS);
        assert!(pending.done.get());
        assert_eq!(
            surface.take_trace(),
            [
                "i18n",
                "html copied",
                "mark_content",
                "mark_prompt",
                "prism",
                "buttons",
                "zoom",
                "math"
            ]
        );
        assert!(surface.last_html.borrow().contains("<h1>"));
    }

    #[test]
    fn a_dropped_token_cancels_the_frame() {
        let scheduler = ManualScheduler::new();
        let surface = surface(Marks::default());
        let dynamic: Rc<dyn Surface> = surface.clone();
        let pending = markdown_into(&dynamic, &scheduler, "x").unwrap();
        drop(pending);
        scheduler.advance(FRAME_MS);
        assert!(surface.take_trace().is_empty());
    }

    #[test]
    fn empty_content_shows_the_loading_text_in_the_frame() {
        let scheduler = ManualScheduler::new();
        let surface = surface(Marks::default());
        let dynamic: Rc<dyn Surface> = surface.clone();
        let _pending = markdown_into(&dynamic, &scheduler, "").unwrap();
        scheduler.advance(FRAME_MS);
        assert_eq!(surface.take_trace(), ["loading"]);
    }

    #[test]
    fn content_that_is_already_there_is_not_scheduled() {
        let scheduler = ManualScheduler::new();
        let surface = surface(Marks {
            content: Some("a".into()),
            prompt: None,
            has_children: true,
        });
        let dynamic: Rc<dyn Surface> = surface.clone();
        assert!(markdown_into(&dynamic, &scheduler, "a").is_none());
        assert!(markdown_into(&dynamic, &scheduler, "b").is_some());
        // Empty content is never "already there".
        surface.marks.borrow_mut().content = Some(String::new());
        assert!(markdown_into(&dynamic, &scheduler, "").is_some());
    }

    #[test]
    fn the_frame_gives_way_to_a_prompt_that_was_painted_meanwhile() {
        let scheduler = ManualScheduler::new();
        let surface = surface(Marks::default());
        let dynamic: Rc<dyn Surface> = surface.clone();
        let _pending = markdown_into(&dynamic, &scheduler, "late").unwrap();
        update_now(surface.as_ref(), "early");
        surface.take_trace();
        scheduler.advance(FRAME_MS);
        assert!(surface.take_trace().is_empty());
        assert_eq!(surface.marks().prompt.as_deref(), Some("early"));
    }

    #[test]
    fn a_prompt_mark_with_no_children_does_not_stop_the_frame() {
        let scheduler = ManualScheduler::new();
        let surface = surface(Marks {
            content: None,
            prompt: Some(String::new()),
            has_children: false,
        });
        let dynamic: Rc<dyn Surface> = surface.clone();
        let _pending = markdown_into(&dynamic, &scheduler, "x").unwrap();
        scheduler.advance(FRAME_MS);
        assert_eq!(
            surface.take_trace().first().map(String::as_str),
            Some("i18n")
        );
    }

    #[test]
    fn the_prompt_paint_runs_at_once_marks_only_the_prompt_and_skips_a_repeat() {
        let surface = surface(Marks::default());
        update_now(surface.as_ref(), "hello");
        assert_eq!(
            surface.take_trace(),
            [
                "i18n",
                "html direct",
                "mark_prompt",
                "prism",
                "buttons",
                "zoom",
                "math"
            ]
        );
        assert_eq!(surface.marks().content, None);
        update_now(surface.as_ref(), "hello");
        assert!(surface.take_trace().is_empty());
        update_now(surface.as_ref(), "other");
        assert_eq!(surface.take_trace().len(), 7);
    }

    #[test]
    fn a_prompt_paint_leaves_the_content_mark_so_a_deferred_paint_of_the_same_text_is_skipped_by_the_frame()
     {
        // The two paths do not share the content mark. `renderedPrompt` is what ties them.
        let scheduler = ManualScheduler::new();
        let surface = surface(Marks::default());
        update_now(surface.as_ref(), "same");
        surface.take_trace();
        let dynamic: Rc<dyn Surface> = surface.clone();
        let pending =
            markdown_into(&dynamic, &scheduler, "same").expect("scheduled: no content mark");
        scheduler.advance(FRAME_MS);
        assert!(pending.done.get());
        assert!(
            surface.take_trace().is_empty(),
            "the frame found the prompt mark and left"
        );
    }

    #[test]
    fn a_message_over_the_limit_is_the_plain_block() {
        let surface = surface(Marks::default());
        let long = "x".repeat(200_001);
        update_now(surface.as_ref(), &long);
        assert_eq!(surface.take_trace()[1], "plain direct");
        assert!(surface.last_html.borrow().contains("aiia-plain-prompt"));
        let at_limit = "x".repeat(200_000);
        surface.marks.replace(Marks::default());
        update_now(surface.as_ref(), &at_limit);
        assert_eq!(surface.take_trace()[1], "html direct");
    }

    #[test]
    fn an_empty_prompt_is_painted_and_marked_and_its_repeat_is_painted_again() {
        // No children after an empty paint, so the skip does not apply.
        let surface = surface(Marks::default());
        update_now(surface.as_ref(), "");
        assert_eq!(surface.take_trace().len(), 7);
        assert_eq!(surface.marks().prompt.as_deref(), Some(""));
        assert!(!surface.marks().has_children);
        update_now(surface.as_ref(), "");
        assert_eq!(surface.take_trace().len(), 7);
    }
}
