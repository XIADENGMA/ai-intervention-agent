//! The state of the slash list and the choices that `slash-commands.js` makes about it.
//!
//! The old file keeps one `state` object and changes the document in the same breath. This type
//! keeps the state and makes the choices. The web layer reads the document, calls a method, and
//! then shows what the type holds: the rows, the highlighted row and whether the list is open.
//! It also owns the `fetch` call, the 5 second abort timer, the scrolling of a row into view, the
//! placing of the list next to the answer box, and the insertion of a [`Replacement`].
//!
//! The list closes when the answer box has no size or lies outside the view. That check is
//! geometry and stays in the web layer, which then calls [`Picker::close`].

use super::{
    Item, MAX_ROWS, Replacement, Trigger, find_trigger, in_backoff, is_fresh, rank_items,
    replacement,
};
use crate::jscompat;

/// The answer box as the page reads it at the moment of a call.
#[derive(Debug, Clone, Copy)]
pub struct Field<'a> {
    /// A number that tells answer boxes apart.
    pub id: u32,
    /// Whether the element is a `textarea` that has the `data-aiia-slash-commands` attribute.
    pub is_slash_textarea: bool,
    pub disabled: bool,
    pub read_only: bool,
    pub value: &'a str,
    /// The caret, or the start of the selection, in UTF-16 code units.
    pub selection_start: usize,
    pub selection_end: usize,
}

/// A key press, with the parts that the list reads.
#[derive(Debug, Clone, Copy)]
pub struct Key<'a> {
    /// `KeyboardEvent.key`.
    pub key: &'a str,
    pub shift: bool,
    pub alt: bool,
    pub ctrl: bool,
    pub meta: bool,
    pub is_composing: bool,
    /// `KeyboardEvent.keyCode`. 229 means that an input method has the key.
    pub key_code: u32,
}

/// What a key press did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyOutcome {
    /// The page called `preventDefault` and `stopImmediatePropagation`.
    pub consume: bool,
    /// The highlighted row moved, so the page scrolls it into view.
    pub reveal: bool,
    /// The edit to apply, when the key accepted a row.
    pub replacement: Option<Replacement>,
}

impl KeyOutcome {
    const IGNORED: Self = Self {
        consume: false,
        reveal: false,
        replacement: None,
    };
}

/// A request that an update asks the web layer to make.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fetch {
    /// There is no catalogue yet. Call [`Picker::start_load`], and when the load ends, update the
    /// answer box again if it still has the focus.
    Load,
    /// The catalogue is old. Call [`Picker::start_load`], and when the load ends, update the
    /// answer box again if the list still belongs to it and it has the focus.
    Refresh,
}

/// The result of [`Picker::update`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Update {
    /// The rows are new, so the page builds them again. Else only the highlight needs a refresh.
    pub rebuilt: bool,
    pub fetch: Option<Fetch>,
}

/// Where a pointer went down.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerTarget {
    /// An answer box.
    Field(u32),
    /// The list or something inside it.
    Popup,
    Other,
}

/// What a load gave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadResult {
    /// The request worked and the answer holds these items.
    Items(Vec<Item>),
    /// The request failed, ran out of time, was refused or did not parse.
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Dismissed {
    start: usize,
    query: String,
}

/// The state of the list.
#[derive(Debug, Clone)]
pub struct Picker {
    items: Vec<Item>,
    loaded_at: f64,
    failed_at: f64,
    inflight: bool,
    attached: Option<u32>,
    rows: Vec<Item>,
    signature: String,
    active_index: usize,
    dismissed: Option<Dismissed>,
    pointer_inside: bool,
    last_mouse: (f64, f64),
}

impl Default for Picker {
    fn default() -> Self {
        Self::new()
    }
}

impl Picker {
    pub fn new() -> Self {
        Self {
            items: Vec::new(),
            loaded_at: 0.0,
            failed_at: 0.0,
            inflight: false,
            attached: None,
            rows: Vec::new(),
            signature: String::new(),
            active_index: 0,
            dismissed: None,
            pointer_inside: false,
            // The page starts with -1 so that no real pointer position equals it.
            last_mouse: (-1.0, -1.0),
        }
    }

    /// Whether the list is open. It is open exactly when it has rows.
    pub fn is_open(&self) -> bool {
        !self.rows.is_empty()
    }

    /// The rows that the list shows, in order.
    pub fn rows(&self) -> &[Item] {
        &self.rows
    }

    pub fn active_index(&self) -> usize {
        self.active_index
    }

    /// The answer box that the open list belongs to.
    pub fn attached(&self) -> Option<u32> {
        self.attached
    }

    /// The catalogue as it was last loaded.
    pub fn items(&self) -> &[Item] {
        &self.items
    }

    /// Whether a request is on its way.
    pub fn is_loading(&self) -> bool {
        self.inflight
    }

    fn fresh(&self, now: f64) -> bool {
        is_fresh(now, self.loaded_at)
    }

    fn backing_off(&self, now: f64) -> bool {
        in_backoff(now, self.failed_at)
    }

    /// Closes the list and forgets which answer box it was for. Port of `close`. The web layer
    /// removes the three `aria` attributes from the answer box that was attached, hides the list
    /// and stops listening to the window.
    pub fn close(&mut self) {
        self.attached = None;
        self.rows.clear();
        self.signature.clear();
        self.active_index = 0;
        self.pointer_inside = false;
    }

    /// Closes the list and forgets the catalogue. Port of `reset`, and of the state half of
    /// `destroy`.
    pub fn reset(&mut self) {
        self.close();
        self.items.clear();
        self.loaded_at = 0.0;
        self.failed_at = 0.0;
        self.inflight = false;
        self.dismissed = None;
    }

    /// Looks at the answer box and opens, keeps, rebuilds or closes the list. Port of `update`.
    pub fn update(&mut self, field: &Field<'_>, now: f64) -> Update {
        let nothing = Update {
            rebuilt: false,
            fetch: None,
        };
        if !field.is_slash_textarea || field.disabled || field.read_only {
            self.close();
            return nothing;
        }
        if field.selection_start != field.selection_end {
            self.close();
            return nothing;
        }
        let Some(trigger) = find_trigger(field.value, field.selection_start) else {
            self.dismissed = None;
            self.close();
            return nothing;
        };
        // A closed list stays closed for the very word that Escape closed it for. Any change of
        // the slash or of the query lifts that.
        match &self.dismissed {
            Some(done) if done.start != trigger.start || done.query != trigger.query => {
                self.dismissed = None;
            }
            Some(_) => {
                self.close();
                return nothing;
            }
            None => {}
        }
        if !self.items.is_empty() {
            let rebuilt = self.render(field.id, &trigger);
            let stale = !self.fresh(now) && !self.backing_off(now) && !self.inflight;
            return Update {
                rebuilt,
                fetch: stale.then_some(Fetch::Refresh),
            };
        }
        if self.fresh(now) || self.backing_off(now) {
            self.close();
            return nothing;
        }
        Update {
            rebuilt: false,
            fetch: Some(Fetch::Load),
        }
    }

    /// Ranks the catalogue for the trigger and shows it. Port of the choices in `render`. The
    /// list closes when no row fits. The rows are built again when the slash, the query or the
    /// load time changed, or when the list was closed. Else the highlight stays where it is.
    fn render(&mut self, field: u32, trigger: &Trigger) -> bool {
        let rows: Vec<Item> = rank_items(&self.items, &trigger.query, MAX_ROWS)
            .into_iter()
            .cloned()
            .collect();
        if rows.is_empty() {
            self.close();
            return false;
        }
        let signature = format!(
            "{}\u{0}{}\u{0}{}",
            trigger.start,
            trigger.query,
            jscompat::number_to_string(self.loaded_at),
        );
        if self.attached.is_some_and(|id| id != field) {
            self.close();
        }
        self.attached = Some(field);
        let rebuilt = signature != self.signature;
        if rebuilt {
            self.signature = signature;
            self.rows = rows;
            self.active_index = 0;
        }
        self.set_active(self.active_index);
        rebuilt
    }

    /// Highlights a row, and keeps the index inside the list. Port of `setActive` without the
    /// document work.
    pub fn set_active(&mut self, index: usize) {
        if self.rows.is_empty() {
            return;
        }
        self.active_index = index.min(self.rows.len() - 1);
    }

    /// Starts the load of the catalogue. Port of the start of `loadItems`. It gives `false` when
    /// a request is already on its way. The caller then waits for that one.
    pub fn start_load(&mut self) -> bool {
        if self.inflight {
            return false;
        }
        self.inflight = true;
        true
    }

    /// Ends a load. Port of the end of `loadItems`. `now` is the time when the answer or the
    /// failure arrived.
    pub fn finish_load(&mut self, result: LoadResult, now: f64) {
        match result {
            LoadResult::Items(items) => {
                self.items = items;
                self.loaded_at = now;
                self.failed_at = 0.0;
            }
            LoadResult::Failed => self.failed_at = now,
        }
        self.inflight = false;
    }

    /// Handles a key press in the capture phase. Port of `onKeydown`.
    ///
    /// `target` is the answer box that got the key, or `None` when it was another element. A key
    /// that the list ignores is not consumed. Arrow keys move the highlight and wrap. Enter and
    /// Tab without a modifier accept the highlighted row. Ctrl or Cmd with Enter closes the list
    /// and lets the key through, so that the page can send the answer. Escape closes the list,
    /// and keeps it closed for the same word.
    pub fn key(&mut self, key: &Key<'_>, target: Option<&Field<'_>>) -> KeyOutcome {
        let Some(field) = target else {
            return KeyOutcome::IGNORED;
        };
        if !self.is_open() || self.attached != Some(field.id) {
            return KeyOutcome::IGNORED;
        }
        if key.is_composing || key.key_code == 229 {
            return KeyOutcome::IGNORED;
        }
        let plain = !key.shift && !key.alt && !key.ctrl && !key.meta;
        match key.key {
            "ArrowDown" | "ArrowUp" => {
                if !plain {
                    return KeyOutcome::IGNORED;
                }
                self.step(if key.key == "ArrowDown" { 1 } else { -1 });
                KeyOutcome {
                    consume: true,
                    reveal: true,
                    replacement: None,
                }
            }
            "Enter" | "Tab" => {
                if !plain {
                    if key.key == "Enter" && (key.ctrl || key.meta) {
                        self.close();
                    }
                    return KeyOutcome::IGNORED;
                }
                let replacement = self.accept(self.active_index, field);
                KeyOutcome {
                    consume: true,
                    reveal: false,
                    replacement,
                }
            }
            "Escape" => {
                let trigger = find_trigger(field.value, field.selection_start);
                self.close();
                self.dismissed = trigger.map(|trigger| Dismissed {
                    start: trigger.start,
                    query: trigger.query,
                });
                KeyOutcome {
                    consume: true,
                    reveal: false,
                    replacement: None,
                }
            }
            _ => KeyOutcome::IGNORED,
        }
    }

    /// Moves the highlight by `step` rows and wraps at both ends. Port of `move`.
    fn step(&mut self, step: i64) {
        let count = self.rows.len();
        if count == 0 {
            return;
        }
        let count = i64::try_from(count).unwrap_or(i64::MAX);
        let active = i64::try_from(self.active_index).unwrap_or(0);
        let next = (active + step + count) % count;
        self.set_active(usize::try_from(next).unwrap_or(0));
    }

    /// Accepts a row. Port of `accept`. It gives the edit to apply, or `None` when there is no
    /// such row or no list. The list closes before the edit, as in the page, and it also closes
    /// when the word under the caret is gone or a range is selected.
    pub fn accept(&mut self, index: usize, field: &Field<'_>) -> Option<Replacement> {
        self.attached?;
        let item = self.rows.get(index)?.clone();
        let trigger = find_trigger(field.value, field.selection_start);
        let Some(trigger) = trigger.filter(|_| field.selection_start == field.selection_end) else {
            self.close();
            return None;
        };
        let edit = replacement(field.value, &trigger, &item);
        self.close();
        Some(edit)
    }

    /// A pointer went down in the list. Port of `onPopupPointerDown`. The page also stops the
    /// default action, which keeps the focus in the answer box.
    pub fn popup_pointer_down(&mut self) {
        self.pointer_inside = true;
    }

    /// A pointer went up or was cancelled anywhere. Port of `onPointerEnd`.
    pub fn pointer_end(&mut self) {
        self.pointer_inside = false;
    }

    /// A pointer went down somewhere in the document, in the capture phase. Port of
    /// `onDocumentPointerDown`. The list closes unless the pointer is in its answer box or in
    /// the list.
    pub fn document_pointer_down(&mut self, target: PointerTarget) {
        let Some(attached) = self.attached else {
            return;
        };
        match target {
            PointerTarget::Field(id) if id == attached => {}
            PointerTarget::Popup => {}
            _ => self.close(),
        }
    }

    /// A click in the list. Port of `onPopupClick`. `row` is the index in the `data-index` of
    /// the row that was hit, or `None` when the click was between rows.
    pub fn popup_click(&mut self, row: Option<usize>, field: &Field<'_>) -> Option<Replacement> {
        self.pointer_inside = false;
        self.accept(row?, field)
    }

    /// The pointer moved over the list. Port of `onPopupMouseMove`. A move to the same place is
    /// ignored, because a scroll makes the browser send those. Else the row under the pointer
    /// gets the highlight.
    pub fn hover(&mut self, x: f64, y: f64, row: Option<usize>) {
        if x == self.last_mouse.0 && y == self.last_mouse.1 {
            return;
        }
        self.last_mouse = (x, y);
        if let Some(index) = row
            && index != self.active_index
        {
            self.set_active(index);
        }
    }

    /// The answer box lost the focus. Port of `onFocusOut`. The list stays while a pointer is
    /// down inside it, because that press moves the focus for a moment.
    pub fn focus_out(&mut self, field: u32) {
        if self.attached != Some(field) || self.pointer_inside {
            return;
        }
        self.close();
    }

    /// The page became hidden. Port of `onVisibilityChange`.
    pub fn page_hidden(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::slash::normalize_items;

    fn field(value: &str, caret: usize) -> Field<'_> {
        Field {
            id: 1,
            is_slash_textarea: true,
            disabled: false,
            read_only: false,
            value,
            selection_start: caret,
            selection_end: caret,
        }
    }

    fn loaded() -> Picker {
        let mut picker = Picker::new();
        assert!(picker.start_load());
        let items = normalize_items(&json!([
            {"insert": "review", "kind": "command"},
            {"insert": "release-notes"},
            {"insert": "alpha"},
        ]));
        picker.finish_load(LoadResult::Items(items), 1000.0);
        picker
    }

    #[test]
    fn a_highlight_past_the_last_row_stays_on_the_last_row() {
        let mut picker = loaded();
        picker.update(&field("/re", 3), 2000.0);
        picker.set_active(99);
        assert_eq!(picker.active_index(), picker.rows().len() - 1);
    }

    #[test]
    fn a_list_without_rows_keeps_the_highlight_at_the_top() {
        let mut picker = loaded();
        picker.set_active(3);
        assert_eq!(picker.active_index(), 0);
    }

    #[test]
    fn the_first_update_asks_for_the_catalogue() {
        let mut picker = Picker::new();
        let outcome = picker.update(&field("/re", 3), 5.0);
        assert_eq!(outcome.fetch, Some(Fetch::Load));
        assert!(!picker.is_open());
    }

    #[test]
    fn typing_a_slash_opens_the_rows_in_the_order_of_the_scores() {
        let mut picker = loaded();
        let outcome = picker.update(&field("/re", 3), 2000.0);
        assert!(outcome.rebuilt);
        assert_eq!(outcome.fetch, None);
        let tokens: Vec<_> = picker
            .rows()
            .iter()
            .map(|item| item.insert.as_str())
            .collect();
        assert_eq!(tokens, ["review", "release-notes"]);
    }

    #[test]
    fn escape_keeps_the_list_closed_for_the_same_word_only() {
        let mut picker = loaded();
        picker.update(&field("/re", 3), 2000.0);
        let escape = Key {
            key: "Escape",
            shift: false,
            alt: false,
            ctrl: false,
            meta: false,
            is_composing: false,
            key_code: 27,
        };
        let outcome = picker.key(&escape, Some(&field("/re", 3)));
        assert!(outcome.consume);
        assert!(!picker.is_open());
        picker.update(&field("/re", 3), 2000.0);
        assert!(!picker.is_open());
        picker.update(&field("/rev", 4), 2000.0);
        assert!(picker.is_open());
    }

    #[test]
    fn enter_accepts_the_highlighted_row_and_swallows_the_space_after_the_word() {
        let mut picker = loaded();
        picker.update(&field("hi /re there", 6), 2000.0);
        let enter = Key {
            key: "Enter",
            shift: false,
            alt: false,
            ctrl: false,
            meta: false,
            is_composing: false,
            key_code: 13,
        };
        let outcome = picker.key(&enter, Some(&field("hi /re there", 6)));
        let edit = outcome.replacement.expect("an edit");
        assert_eq!(
            (edit.start, edit.end, edit.text.as_str()),
            (3, 7, "/review ")
        );
        assert_eq!(edit.caret_after(), 11);
        assert!(!picker.is_open());
    }
}
