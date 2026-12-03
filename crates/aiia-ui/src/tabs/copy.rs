//! Copy the id of a task, or a link to it, from the label of a tab.
//!
//! `copyTaskIdToClipboard` and `copyTaskLinkToClipboard` of `multi_task.js:153-258`. The write
//! to the clipboard starts inside the double click, before any `await`, because Safari lets it
//! through only then. The wait for the result, the flash of the label and the status line come
//! after it.

use std::rc::Rc;

use aiia_ui_core::status::StatusKind;
use aiia_ui_web::clipboard::{self, PendingCopy};

use super::WebTabs;
use crate::deep_link::build_task_deep_link;

/// How long a label flashes.
const FLASH_MS: u32 = 600;

/// Start writing a text to the clipboard.
pub type BeginWrite = Rc<dyn Fn(&str) -> PendingCopy>;
/// The link to the page with a task in it, or nothing.
pub type LinkTo = Rc<dyn Fn(&str) -> Option<String>>;

/// The two calls of the browser that a copy needs.
#[derive(Clone)]
pub struct CopyPorts {
    pub begin: BeginWrite,
    pub link: LinkTo,
}

impl CopyPorts {
    pub fn web() -> Self {
        Self {
            begin: Rc::new(clipboard::begin_write),
            link: Rc::new(build_task_deep_link),
        }
    }
}

impl WebTabs {
    /// `copyTaskIdToClipboard`.
    pub fn copy_id(self: &Rc<Self>, id: &str) {
        self.copy(id, id.to_owned());
    }

    /// `copyTaskLinkToClipboard`. An address that cannot take a query makes no link, and that
    /// counts as a failed copy at once.
    pub fn copy_link(self: &Rc<Self>, id: &str) {
        match (self.copy_ports.link)(id) {
            Some(link) => self.copy(id, link),
            None => self.report_copy(id, false),
        }
    }

    fn copy(self: &Rc<Self>, id: &str, text: String) {
        let pending = if text.is_empty() {
            PendingCopy::Done(false)
        } else {
            (self.copy_ports.begin)(&text)
        };
        let (tabs, id) = (Rc::clone(self), id.to_owned());
        self.ctx.spawner().spawn(Box::pin(async move {
            let copied = pending.finish().await;
            tabs.report_copy(&id, copied);
        }));
    }

    fn report_copy(&self, id: &str, copied: bool) {
        if let Some(end) = self.view.flash(id, copied) {
            self.shots.after(FLASH_MS, end);
        }
        let seams = self.ctx.seams();
        let (key, kind) = if copied {
            ("status.copied", StatusKind::Success)
        } else {
            ("status.copyFailed", StatusKind::Error)
        };
        seams.status.status(&seams.translate.t(key, None), kind);
    }
}
