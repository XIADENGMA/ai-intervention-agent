//! The slash picker: the rules of `slash-commands.js` that need no browser.
//!
//! Typing `/` in the answer box opens a list of skills and commands. This module finds the slash
//! token around the caret, turns the catalogue of the server into items, scores and orders them
//! for a query, and builds the text that replaces the token. The state of the open list is in
//! [`picker::Picker`]. The web layer keeps the document, the `fetch` call and the timers.
//!
//! Positions are UTF-16 code unit offsets, because the page gets the caret from
//! `selectionStart` and the old code indexes with `charAt`, `indexOf` and `slice`. A score that
//! uses `insert.length` counts units too, so an emoji in a name moves the score by two.
//! The matching works on code units for the same reason: `isSubsequence` in the old file compares
//! one unit at a time and can match across the halves of two different emoji.

pub mod picker;

use serde_json::Value;

use crate::jscompat;

/// The attribute that marks an answer box as one that opens the picker.
pub const ATTRIBUTE: &str = "data-aiia-slash-commands";
/// The path of the catalogue, below the server address of the page.
pub const SKILLS_PATH: &str = "/api/skills";
/// The start of the element ids of the list and of its rows.
pub const ID_PREFIX: &str = "aiia-slash-";
/// The id of the list element.
pub const LISTBOX_ID: &str = "aiia-slash-listbox";
/// A loaded catalogue is fresh for this long, in milliseconds.
pub const FRESH_MS: f64 = 60000.0;
/// After a failed load the page waits this long before it asks again, in milliseconds.
pub const FAILURE_BACKOFF_MS: f64 = 15000.0;
/// A request that takes longer than this is aborted. The web layer owns the timer.
pub const FETCH_TIMEOUT_MS: u32 = 5000;
/// A query longer than this, in code units, does not open the list.
pub const MAX_QUERY_LENGTH: usize = 64;
/// The most items that a catalogue may give.
pub const MAX_ITEMS: usize = 2000;
/// The most rows that the list shows.
pub const MAX_ROWS: usize = 300;

/// The translation key of the label of the list.
pub const LIST_LABEL_KEY: &str = "aiia.slash.listLabel";
/// The translation key of the badge of a command row.
pub const KIND_COMMAND_KEY: &str = "aiia.slash.kindCommand";

const SLASH: u16 = b'/' as u16;

/// Whether a UTF-16 unit is white space for the regular expression `\s`. Every such character is
/// in the basic plane, so a lone surrogate is never white space.
fn is_space_unit(unit: u16) -> bool {
    char::from_u32(u32::from(unit)).is_some_and(jscompat::is_js_space)
}

/// The slash token under the caret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trigger {
    /// The offset of the slash, in code units.
    pub start: usize,
    /// The offset of the end of the word that holds the caret, in code units.
    pub end: usize,
    /// The text between the slash and the caret.
    pub query: String,
}

/// Finds the slash word that ends at the caret. Port of `findTrigger`.
///
/// The word is the run of characters without white space around the caret. It must start with a
/// slash, hold the caret after that slash, and hold no second slash, so a path such as `/a/b` is
/// not a trigger. A query of more than 64 units is not a trigger either. A caret past the end of
/// the text gives `None`.
///
/// The page also rejects a caret that is not a whole number or a value that is not a string. A
/// Rust caller cannot make either mistake, so the checks are gone.
pub fn find_trigger(value: &str, caret: usize) -> Option<Trigger> {
    let units: Vec<u16> = value.encode_utf16().collect();
    if caret > units.len() {
        return None;
    }
    let mut start = caret;
    while start > 0 && !is_space_unit(units[start - 1]) {
        start -= 1;
    }
    if units.get(start) != Some(&SLASH) || caret == start {
        return None;
    }
    let mut end = caret;
    while end < units.len() && !is_space_unit(units[end]) {
        end += 1;
    }
    // The first slash after the opening one, anywhere in the text, must lie beyond the word.
    if units[start + 1..end].contains(&SLASH) {
        return None;
    }
    let query = &units[start + 1..caret];
    if query.len() > MAX_QUERY_LENGTH {
        return None;
    }
    Some(Trigger {
        start,
        end,
        query: String::from_utf16_lossy(query),
    })
}

/// The two kinds of entry in the catalogue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Skill,
    Command,
}

impl Kind {
    /// The word of the catalogue.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Skill => "skill",
            Self::Command => "command",
        }
    }
}

/// One entry of the catalogue, with the lower case texts that the search reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// The label that the row shows next to the token.
    pub name: String,
    /// The text after the slash. It has no white space and no slash.
    pub insert: String,
    pub description: String,
    pub kind: Kind,
    /// Where the entry came from. It is the tooltip of the row.
    pub source: String,
    search_insert: Vec<u16>,
    search_name: Vec<u16>,
    search_description: Vec<u16>,
}

impl Item {
    /// `insert` in lower case.
    pub fn search_insert(&self) -> String {
        String::from_utf16_lossy(&self.search_insert)
    }

    /// `name` in lower case.
    pub fn search_name(&self) -> String {
        String::from_utf16_lossy(&self.search_name)
    }

    /// `description` in lower case.
    pub fn search_description(&self) -> String {
        String::from_utf16_lossy(&self.search_description)
    }
}

fn lower_units(text: &str) -> Vec<u16> {
    jscompat::to_lower_case(text).encode_utf16().collect()
}

/// Turns the `skills` of the catalogue into items. Port of `normalizeItems`.
///
/// Anything but a list gives an empty list. An entry that is not an object is skipped. An entry
/// whose `insert` is not a text, is empty after trimming, holds white space or holds a slash is
/// skipped, because it could not be typed after a slash. At most 2,000 items are kept. A skipped
/// entry does not count toward the cap.
pub fn normalize_items(raw: &Value) -> Vec<Item> {
    let Some(list) = raw.as_array() else {
        return Vec::new();
    };
    let mut items = Vec::new();
    for entry in list {
        if items.len() >= MAX_ITEMS {
            break;
        }
        let Some(entry) = entry.as_object() else {
            continue;
        };
        let text_of = |key: &str| entry.get(key).and_then(Value::as_str);
        let insert = text_of("insert").map(jscompat::trim).unwrap_or("");
        if insert.is_empty() || insert.chars().any(jscompat::is_js_space) || insert.contains('/') {
            continue;
        }
        let name = text_of("name")
            .filter(|name| !name.is_empty())
            .unwrap_or(insert);
        let description = text_of("description").unwrap_or("");
        let kind = if text_of("kind") == Some("command") {
            Kind::Command
        } else {
            Kind::Skill
        };
        items.push(Item {
            name: name.to_owned(),
            insert: insert.to_owned(),
            description: description.to_owned(),
            kind,
            source: text_of("source").unwrap_or("").to_owned(),
            search_insert: lower_units(insert),
            search_name: lower_units(name),
            search_description: lower_units(description),
        });
    }
    items
}

/// The items of a catalogue answer. The page reads `payload && payload.skills`, so an answer that
/// is not an object, or has no `skills`, gives no items.
pub fn items_from_payload(payload: &Value) -> Vec<Item> {
    match payload.as_object().and_then(|object| object.get("skills")) {
        Some(skills) => normalize_items(skills),
        None => Vec::new(),
    }
}

/// The index of the first place where `needle` starts in `haystack`, like `indexOf`.
fn index_of(haystack: &[u16], needle: &[u16]) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    if needle.len() > haystack.len() {
        return None;
    }
    (0..=haystack.len() - needle.len()).find(|&at| haystack[at..].starts_with(needle))
}

fn is_subsequence_units(needle: &[u16], haystack: &[u16]) -> bool {
    let mut at = 0;
    for &unit in haystack {
        if at >= needle.len() {
            break;
        }
        if unit == needle[at] {
            at += 1;
        }
    }
    at == needle.len()
}

/// The first place after the start of `haystack` where `needle` begins right after one of the
/// characters `-`, `_`, `.` and `:`. Port of `boundaryIndex`, which gives -1 where this gives
/// `None`. The index counts code units.
fn boundary_index_units(haystack: &[u16], needle: &[u16]) -> Option<usize> {
    let is_boundary = |unit: u16| matches!(u8::try_from(unit), Ok(b'-' | b'_' | b'.' | b':'));
    (1..haystack.len())
        .find(|&at| is_boundary(haystack[at - 1]) && haystack[at..].starts_with(needle))
}

/// Whether the units of `needle` appear in `haystack` in order, with gaps allowed. Port of
/// `isSubsequence`. It compares code units, not characters.
pub fn is_subsequence(needle: &str, haystack: &str) -> bool {
    let needle: Vec<u16> = needle.encode_utf16().collect();
    let haystack: Vec<u16> = haystack.encode_utf16().collect();
    is_subsequence_units(&needle, &haystack)
}

/// See [`boundary_index_units`]. The result counts code units.
pub fn boundary_index(haystack: &str, needle: &str) -> Option<usize> {
    let needle: Vec<u16> = needle.encode_utf16().collect();
    let haystack: Vec<u16> = haystack.encode_utf16().collect();
    boundary_index_units(&haystack, &needle)
}

fn cap_100(value: usize) -> u32 {
    u32::try_from(value.min(100)).unwrap_or(100)
}

fn score_units(item: &Item, needle: &[u16]) -> u32 {
    let insert = &item.search_insert[..];
    if insert == needle {
        return 1000;
    }
    if insert.starts_with(needle) {
        return 900 - cap_100(insert.len() - needle.len());
    }
    if let Some(boundary) = boundary_index_units(insert, needle) {
        return 700 - cap_100(boundary);
    }
    if let Some(at) = index_of(insert, needle) {
        return 500 - cap_100(at);
    }
    if item.search_name.starts_with(needle) {
        return 450;
    }
    if index_of(&item.search_name, needle).is_some() {
        return 400;
    }
    if needle.len() >= 2 && is_subsequence_units(needle, insert) {
        return 300 - cap_100(insert.len());
    }
    if needle.len() >= 2 && index_of(&item.search_description, needle).is_some() {
        return 100;
    }
    0
}

/// How well an item fits a lower case needle. Port of `scoreItem`.
///
/// The ranges are: the same text 1000, a prefix of the token 800 to 899, a match after `-`, `_`,
/// `.` or `:` 600 to 699, a match inside the token 400 to 499, a prefix of the name 450, a match
/// inside the name 400, the letters in order inside the token 200 to 299 (two letters or more),
/// a match inside the description 100 (two letters or more), and 0 for no match. The caller
/// lowers the needle. This function does not.
pub fn score_item(item: &Item, needle: &str) -> u32 {
    let needle: Vec<u16> = needle.encode_utf16().collect();
    score_units(item, &needle)
}

/// The items that fit a query, best first. Port of `rankItems`.
///
/// An empty query keeps the order of the catalogue. Otherwise the items with a score above zero
/// are ordered by score, and by their place in the catalogue when the scores are equal.
/// `limit` is the number of rows. The page passes 300. A zero stands for 300 here, as a limit
/// that is not above zero does in the page.
pub fn rank_items<'a>(items: &'a [Item], query: &str, limit: usize) -> Vec<&'a Item> {
    let max = if limit > 0 { limit } else { MAX_ROWS };
    let needle = jscompat::to_lower_case(query);
    if needle.is_empty() {
        return items.iter().take(max).collect();
    }
    let needle: Vec<u16> = needle.encode_utf16().collect();
    let mut scored: Vec<(u32, usize)> = items
        .iter()
        .enumerate()
        .filter_map(|(order, item)| {
            let score = score_units(item, &needle);
            (score > 0).then_some((score, order))
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    scored
        .into_iter()
        .take(max)
        .map(|(_, order)| &items[order])
        .collect()
}

/// The edit that puts an item into the answer box.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Replacement {
    /// The first code unit to replace.
    pub start: usize,
    /// The end of the replaced range, in code units.
    pub end: usize,
    /// The new text: a slash, the token and one space.
    pub text: String,
}

impl Replacement {
    /// Where the caret goes after the edit, in code units.
    pub fn caret_after(&self) -> usize {
        self.start + jscompat::utf16_len(&self.text)
    }
}

/// The edit for accepting `item` at `trigger`. Port of the middle of `accept`.
///
/// The word is replaced by `/token `. A space or a tab right after the word is replaced too, so
/// that accepting in front of a space does not leave two.
pub fn replacement(value: &str, trigger: &Trigger, item: &Item) -> Replacement {
    let following = value.encode_utf16().nth(trigger.end);
    let swallow =
        matches!(following, Some(unit) if unit == u16::from(b' ') || unit == u16::from(b'\t'));
    Replacement {
        start: trigger.start,
        end: if swallow {
            trigger.end + 1
        } else {
            trigger.end
        },
        text: format!("/{} ", item.insert),
    }
}

/// The address of the catalogue. Port of `resolveEndpoint`: the `data-server-url` of the
/// `aiia-config` element without its trailing slashes, then `/api/skills`. A page without that
/// element asks its own server.
pub fn endpoint(server_url: Option<&str>) -> String {
    let base = server_url.unwrap_or("").trim_end_matches('/');
    format!("{base}{SKILLS_PATH}")
}

/// The text of a label. Port of `_t`: the translation when there is one that is not empty and not
/// the key itself, else the English fallback of the two keys of this file, else the key.
pub fn label_text(key: &str, translated: Option<&str>) -> String {
    if let Some(text) = translated
        && !text.is_empty()
        && text != key
    {
        return text.to_owned();
    }
    match key {
        LIST_LABEL_KEY => "Skills and commands".to_owned(),
        KIND_COMMAND_KEY => "command".to_owned(),
        other => other.to_owned(),
    }
}

/// Whether a catalogue loaded at `loaded_at` is still fresh at `now`. Port of `isFresh`.
pub fn is_fresh(now: f64, loaded_at: f64) -> bool {
    loaded_at > 0.0 && now - loaded_at < FRESH_MS
}

/// Whether a load that failed at `failed_at` still holds the page back at `now`. Port of
/// `inBackoff`.
pub fn in_backoff(now: f64, failed_at: f64) -> bool {
    failed_at > 0.0 && now - failed_at < FAILURE_BACKOFF_MS
}

/// The id of the row at `index`.
pub fn option_id(index: usize) -> String {
    format!("{ID_PREFIX}option-{index}")
}

/// What a row shows. Port of the choices in `buildRow`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowView {
    pub id: String,
    /// A slash and the token.
    pub token: String,
    /// The name, when it differs from the token.
    pub label: Option<String>,
    /// Whether the row has the badge of a command.
    pub badge: bool,
    pub description: Option<String>,
    /// The source, as a tooltip.
    pub title: Option<String>,
}

pub fn row_view(item: &Item, index: usize) -> RowView {
    let some_if_text = |text: &str| (!text.is_empty()).then(|| text.to_owned());
    RowView {
        id: option_id(index),
        token: format!("/{}", item.insert),
        label: (item.name != item.insert).then(|| item.name.clone()),
        badge: item.kind == Kind::Command,
        description: some_if_text(&item.description),
        title: some_if_text(&item.source),
    }
}
