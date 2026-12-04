//! Read the `AppleLanguages` list out of a macOS property list.
//!
//! The language detection needs one thing from `~/Library/Preferences/.GlobalPreferences.plist`:
//! the strings of the array under `AppleLanguages`. Python gets it from `plistlib.load`, which
//! rejects a damaged file as a whole. This module follows `plistlib` closely enough that the
//! same files load and the same files fail: the binary format (`bplist00`) object by object,
//! and the XML format through a well-formedness check in the manner of expat and the handlers
//! of `plistlib`. The tests compare it with `plistlib` on about 1700 recorded files, 700 of
//! them damaged copies of the others.
//!
//! Known gaps, none of which macOS produces:
//!
//! - XML in UTF-16, or with an `encoding` other than UTF-8, US-ASCII, ISO-8859-1 and their
//!   Python aliases, is refused. Python takes any single-byte codec.
//! - The declarations in the internal subset of a DOCTYPE are checked only for their keyword,
//!   name and punctuation. Python checks their whole grammar.
//! - `<data>` is checked for valid base64 and not decoded.
//! - Names are cut by Unicode letter and digit classes, not by the tables of expat.

use crate::pycompat;

/// The strings of the `AppleLanguages` array of the property list in `bytes`.
///
/// A file that does not load, a top level that is not a dictionary, a missing key, a value that
/// is not an array: all give an empty list. Items that are not strings are left out.
pub fn apple_languages(bytes: &[u8]) -> Vec<String> {
    let Some(tree) = load(bytes) else {
        return Vec::new();
    };
    let Some(root) = tree.root else {
        return Vec::new();
    };
    let Node::Dict(entries) = &tree.nodes[root] else {
        return Vec::new();
    };
    // A later entry with the same key replaces an earlier one, as in a Python dict.
    let value = entries
        .iter()
        .rev()
        .find(|(key, _)| matches!(&tree.nodes[*key], Node::Str(s) if s == "AppleLanguages"))
        .map(|(_, value)| *value);
    let Some(Node::Array(items)) = value.map(|v| &tree.nodes[v]) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| match &tree.nodes[*item] {
            Node::Str(s) => Some(s.clone()),
            _ => None,
        })
        .collect()
}

/// The objects of a loaded file. Containers hold indexes into `nodes`, so a file whose array
/// contains itself loads, as it does in Python.
struct Tree {
    nodes: Vec<Node>,
    root: Option<usize>,
}

#[derive(Debug, Clone)]
enum Node {
    /// A number, a boolean, a date, data, a UID or none: nothing the lookup reads, and hashable.
    Scalar,
    Str(String),
    Array(Vec<usize>),
    Dict(Vec<(usize, usize)>),
}

fn load(bytes: &[u8]) -> Option<Tree> {
    // `plistlib` tries XML first, then binary, on the first 32 bytes.
    let head = &bytes[..bytes.len().min(32)];
    if is_xml(head) {
        xml::parse(bytes)
    } else if head.starts_with(b"bplist00") {
        binary::parse(bytes)
    } else {
        None
    }
}

fn is_xml(head: &[u8]) -> bool {
    const PREFIXES: [&[u8]; 2] = [b"<?xml", b"<plist"];
    if PREFIXES.iter().any(|p| head.starts_with(p)) {
        return true;
    }
    // The UTF-8 byte order mark, then the same prefixes. The UTF-16 forms are recognized by
    // `plistlib` too. They pass this test and then fail in `xml::parse`.
    let utf8_bom: &[u8] = &[0xEF, 0xBB, 0xBF];
    if let Some(rest) = head.strip_prefix(utf8_bom)
        && PREFIXES.iter().any(|p| rest.starts_with(p))
    {
        return true;
    }
    for (bom, big_endian) in [([0xFE_u8, 0xFF], true), ([0xFF_u8, 0xFE], false)] {
        if let Some(rest) = head.strip_prefix(&bom[..]) {
            for prefix in PREFIXES {
                let encoded: Vec<u8> = prefix
                    .iter()
                    .flat_map(|b| if big_endian { [0, *b] } else { [*b, 0] })
                    .collect();
                if rest.starts_with(&encoded) {
                    return true;
                }
            }
        }
    }
    false
}

mod binary {
    use super::{Node, Tree};

    /// Python stops a nesting deeper than its recursion limit, which no good file reaches.
    const MAX_DEPTH: usize = 900;

    struct Invalid;
    type Parsed<T> = Result<T, Invalid>;

    pub(super) fn parse(data: &[u8]) -> Option<Tree> {
        let mut parser = Parser::new(data).ok()?;
        let top = parser.top;
        let root = parser.read_object(top, 0).ok()?;
        let nodes = parser
            .nodes
            .into_iter()
            .map(|n| n.unwrap_or(Node::Scalar))
            .collect();
        Some(Tree {
            nodes,
            root: Some(root),
        })
    }

    struct Parser<'a> {
        data: &'a [u8],
        ref_size: usize,
        top: u128,
        offsets: Vec<u128>,
        nodes: Vec<Option<Node>>,
    }

    /// A read position in the file. Reads past the end return what is left, as a file object
    /// does. A caller that needs all the bytes checks the length.
    struct Cursor<'a> {
        data: &'a [u8],
        pos: usize,
    }

    impl<'a> Cursor<'a> {
        fn take(&mut self, n: usize) -> &'a [u8] {
            let start = self.pos.min(self.data.len());
            let end = start.saturating_add(n).min(self.data.len());
            self.pos = end;
            &self.data[start..end]
        }

        /// Exactly `n` bytes, else invalid.
        fn exact(&mut self, n: u128) -> Parsed<&'a [u8]> {
            let n = usize::try_from(n).map_err(|_| Invalid)?;
            let bytes = self.take(n);
            if bytes.len() == n {
                Ok(bytes)
            } else {
                Err(Invalid)
            }
        }

        fn byte(&mut self) -> Parsed<u8> {
            self.take(1).first().copied().ok_or(Invalid)
        }

        /// `struct.unpack('>B' | '>H' | '>L' | '>Q')` of the size bytes at the cursor.
        fn sized_int(&mut self, size: usize) -> Parsed<u128> {
            let bytes = self.exact(size as u128)?;
            Ok(big_endian(bytes))
        }
    }

    /// The unsigned value of big-endian bytes. A value too large for 128 bits counts as the
    /// largest, which no table has room for.
    fn big_endian(bytes: &[u8]) -> u128 {
        let mut value: u128 = 0;
        for b in bytes {
            match value.checked_mul(256) {
                Some(shifted) => value = shifted | u128::from(*b),
                None => return u128::MAX,
            }
        }
        value
    }

    impl<'a> Parser<'a> {
        fn new(data: &'a [u8]) -> Parsed<Self> {
            // `seek(-32, SEEK_END)` fails on a file shorter than the trailer.
            if data.len() < 32 {
                return Err(Invalid);
            }
            let trailer = &data[data.len() - 32..];
            let offset_size = usize::from(trailer[6]);
            let ref_size = usize::from(trailer[7]);
            let num_objects = u64::from_be_bytes(trailer[8..16].try_into().map_err(|_| Invalid)?);
            let top = u64::from_be_bytes(trailer[16..24].try_into().map_err(|_| Invalid)?);
            let table = u64::from_be_bytes(trailer[24..32].try_into().map_err(|_| Invalid)?);

            let mut cursor = Cursor {
                data,
                pos: usize::try_from(table).unwrap_or(usize::MAX),
            };
            let table_bytes = u128::from(num_objects) * offset_size as u128;
            let raw = cursor.exact(table_bytes)?;
            if offset_size == 0 {
                return Err(Invalid);
            }
            let offsets: Vec<u128> = raw.chunks(offset_size).map(big_endian).collect();
            let nodes = vec![None; offsets.len()];
            Ok(Self {
                data,
                ref_size,
                top: u128::from(top),
                offsets,
                nodes,
            })
        }

        /// The size that follows a token: in its low four bits, or after it when they are 0xF.
        fn size(cursor: &mut Cursor<'_>, token_low: u8) -> Parsed<u128> {
            if token_low == 0xF {
                let power = cursor.byte()? & 0x3;
                cursor.sized_int(1 << power)
            } else {
                Ok(u128::from(token_low))
            }
        }

        /// `n` object references at the cursor.
        fn refs(&self, cursor: &mut Cursor<'_>, n: u128) -> Parsed<Vec<u128>> {
            let total = n.checked_mul(self.ref_size as u128).ok_or(Invalid)?;
            let raw = cursor.exact(total)?;
            if self.ref_size == 0 {
                return Err(Invalid);
            }
            Ok(raw.chunks(self.ref_size).map(big_endian).collect())
        }

        fn read_object(&mut self, reference: u128, depth: usize) -> Parsed<usize> {
            if depth > MAX_DEPTH {
                return Err(Invalid);
            }
            let index = usize::try_from(reference)
                .ok()
                .filter(|i| *i < self.offsets.len())
                .ok_or(Invalid)?;
            if self.nodes[index].is_some() {
                return Ok(index);
            }
            let offset = usize::try_from(self.offsets[index]).map_err(|_| Invalid)?;
            let mut cursor = Cursor {
                data: self.data,
                pos: offset,
            };
            let token = cursor.byte()?;
            let (high, low) = (token & 0xF0, token & 0x0F);
            let node = match token {
                0x00 | 0x08 | 0x09 | 0x0F => Node::Scalar,
                0x22 => {
                    cursor.exact(4)?;
                    Node::Scalar
                }
                0x23 => {
                    cursor.exact(8)?;
                    Node::Scalar
                }
                0x33 => {
                    let raw = cursor.exact(8)?;
                    let seconds = f64::from_be_bytes(raw.try_into().map_err(|_| Invalid)?);
                    if !date_in_range(seconds) {
                        return Err(Invalid);
                    }
                    Node::Scalar
                }
                _ => match high {
                    // Integers read what is there and never fail.
                    0x10 => Node::Scalar,
                    0x80 => {
                        // `UID(int.from_bytes(...))` refuses a value of 2**64 or more.
                        let raw = cursor.take(1 + usize::from(low));
                        if raw.len() > 8 && raw[..raw.len() - 8].iter().any(|b| *b != 0) {
                            return Err(Invalid);
                        }
                        Node::Scalar
                    }
                    0x40 => {
                        let size = Self::size(&mut cursor, low)?;
                        cursor.exact(size)?;
                        Node::Scalar
                    }
                    0x50 => {
                        let size = Self::size(&mut cursor, low)?;
                        let raw = cursor.exact(size)?;
                        if !raw.is_ascii() {
                            return Err(Invalid);
                        }
                        Node::Str(String::from_utf8_lossy(raw).into_owned())
                    }
                    0x60 => {
                        let size = Self::size(&mut cursor, low)?
                            .checked_mul(2)
                            .ok_or(Invalid)?;
                        let raw = cursor.exact(size)?;
                        let units: Vec<u16> = raw
                            .as_chunks::<2>()
                            .0
                            .iter()
                            .map(|pair| u16::from_be_bytes(*pair))
                            .collect();
                        Node::Str(String::from_utf16(&units).map_err(|_| Invalid)?)
                    }
                    0xA0 => {
                        let size = Self::size(&mut cursor, low)?;
                        let refs = self.refs(&mut cursor, size)?;
                        self.nodes[index] = Some(Node::Array(Vec::new()));
                        let mut items = Vec::with_capacity(refs.len());
                        for r in refs {
                            items.push(self.read_object(r, depth + 1)?);
                        }
                        Node::Array(items)
                    }
                    0xD0 => {
                        let size = Self::size(&mut cursor, low)?;
                        let key_refs = self.refs(&mut cursor, size)?;
                        let value_refs = self.refs(&mut cursor, size)?;
                        self.nodes[index] = Some(Node::Dict(Vec::new()));
                        let mut entries = Vec::with_capacity(key_refs.len());
                        for (k, v) in key_refs.into_iter().zip(value_refs) {
                            let key = self.read_object(k, depth + 1)?;
                            // A list or a dict cannot be a dict key: Python raises TypeError.
                            if matches!(self.nodes[key], Some(Node::Array(_) | Node::Dict(_))) {
                                return Err(Invalid);
                            }
                            let value = self.read_object(v, depth + 1)?;
                            entries.push((key, value));
                        }
                        Node::Dict(entries)
                    }
                    _ => return Err(Invalid),
                },
            };
            self.nodes[index] = Some(node);
            Ok(index)
        }
    }

    /// `datetime(2001, 1, 1) + timedelta(seconds=value)` must stay between years 1 and 9999.
    fn date_in_range(seconds: f64) -> bool {
        // 2001-01-01 minus 0001-01-01, and 9999-12-31 23:59:59.999999 minus 2001-01-01.
        const BELOW: f64 = 63_082_281_600.0;
        const ABOVE: f64 = 252_423_993_599.999_999;
        (-BELOW..=ABOVE).contains(&seconds)
    }
}

mod xml {
    use std::borrow::Cow;

    use super::{Node, Tree, pycompat};

    /// What the XML declaration says: the text encoding and the `standalone` flag.
    struct Decl {
        encoding: Option<String>,
        standalone: bool,
    }

    /// How the bytes of the file turn into text.
    #[derive(Clone, Copy)]
    enum Charset {
        Utf8,
        Ascii,
        Latin1,
    }

    pub(super) fn parse(bytes: &[u8]) -> Option<Tree> {
        let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
        let text: Cow<str> = match charset_of(bytes)? {
            Charset::Utf8 => Cow::Borrowed(std::str::from_utf8(bytes).ok()?),
            Charset::Ascii => {
                Cow::Borrowed(std::str::from_utf8(bytes).ok().filter(|t| t.is_ascii())?)
            }
            Charset::Latin1 => Cow::Owned(bytes.iter().map(|b| char::from(*b)).collect()),
        };
        build(tokenize(&text)?)
    }

    /// The encoding that the XML declaration names. A file without a declaration is UTF-8.
    ///
    /// Python's parser takes UTF-8, US-ASCII and ISO-8859-1 itself and asks the codec registry
    /// for the others. A single-byte codec works there and any other encoding fails. The names
    /// below are the Python aliases of the three that matter. The UTF-8 aliases go through the
    /// single-byte route in Python, so they only take ASCII text. The UTF-16 family and every
    /// other name is refused here.
    fn charset_of(bytes: &[u8]) -> Option<Charset> {
        let Some(after) = bytes.strip_prefix(b"<?xml") else {
            return Some(Charset::Utf8);
        };
        if !matches!(after.first(), Some(b' ' | b'\t' | b'\r' | b'\n' | b'?')) {
            return Some(Charset::Utf8);
        }
        let end = after.windows(2).position(|pair| pair == b"?>")?;
        let body = std::str::from_utf8(&after[..end]).ok()?;
        let Some(name) = parse_decl(body)?.encoding else {
            return Some(Charset::Utf8);
        };
        let lowered = name.to_ascii_lowercase();
        match lowered.as_str() {
            "utf-8" => return Some(Charset::Utf8),
            "us-ascii" => return Some(Charset::Ascii),
            "iso-8859-1" => return Some(Charset::Latin1),
            _ => {}
        }
        // Python's `encodings.normalize_encoding`: runs of other characters become one `_`.
        let mut normal = String::new();
        for c in lowered.chars() {
            if c.is_ascii_alphanumeric() || c == '.' {
                normal.push(c);
            } else if !normal.ends_with('_') {
                normal.push('_');
            }
        }
        match normal.trim_matches('_') {
            "utf_8" | "u8" | "utf" | "utf8" | "utf8_ucs2" | "utf8_ucs4" | "cp65001"
            | "utf_8_sig" | "ascii" | "646" | "ansi_x3.4_1968" | "ansi_x3_4_1968"
            | "ansi_x3.4_1986" | "cp367" | "csascii" | "ibm367" | "iso646_us"
            | "iso_646.irv_1991" | "iso_ir_6" | "us" | "us_ascii" => Some(Charset::Ascii),
            "latin_1" | "iso8859" | "iso8859_1" | "iso_8859_1" | "iso_8859_1_1987"
            | "iso_ir_100" | "l1" | "latin" | "latin1" | "cp819" | "csisolatin1" | "ibm819"
            | "8859" => Some(Charset::Latin1),
            _ => None,
        }
    }

    /// White space inside a declaration or a prolog.
    fn is_space(c: char) -> bool {
        matches!(c, ' ' | '\t' | '\r' | '\n')
    }

    /// The length of the white space at the start of `text`.
    fn spaces(text: &str) -> usize {
        text.len() - text.trim_start_matches(is_space).len()
    }

    /// One `name="value"` pair of an XML declaration, and what follows it.
    enum Pseudo<'a> {
        End,
        Attr {
            name: &'a str,
            value: &'a str,
            rest: &'a str,
        },
    }

    /// The next pseudo attribute of an XML declaration, as expat reads it. `None` is an error.
    ///
    /// The attribute needs white space before it. Its name is any ASCII text up to `=` or white
    /// space. Its value is quoted and has only ASCII letters, digits, `.`, `-` and `_`.
    fn pseudo(rest: &str) -> Option<Pseudo<'_>> {
        if rest.is_empty() {
            return Some(Pseudo::End);
        }
        let after = rest.trim_start_matches(is_space);
        if after.len() == rest.len() {
            return None;
        }
        if after.is_empty() {
            return Some(Pseudo::End);
        }
        let name_end = after.find(|c: char| c == '=' || is_space(c) || !c.is_ascii())?;
        let name = &after[..name_end];
        let tail = after[name_end..].trim_start_matches(is_space);
        let tail = tail.strip_prefix('=')?;
        if name.is_empty() {
            return None;
        }
        let tail = tail.trim_start_matches(is_space);
        let quote = tail.chars().next().filter(|c| *c == '"' || *c == '\'')?;
        let tail = &tail[1..];
        let close = tail.find(|c: char| {
            c == quote || !(c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        })?;
        if !tail[close..].starts_with(quote) {
            return None;
        }
        Some(Pseudo::Attr {
            name,
            value: &tail[..close],
            rest: &tail[close + 1..],
        })
    }

    /// The text between `<?xml` and `?>`: `version`, then `encoding`, then `standalone`.
    fn parse_decl(body: &str) -> Option<Decl> {
        let Pseudo::Attr { name, value, rest } = pseudo(body)? else {
            return None;
        };
        if name != "version" || value.is_empty() {
            return None;
        }
        let mut decl = Decl {
            encoding: None,
            standalone: false,
        };
        let Pseudo::Attr {
            mut name,
            mut value,
            mut rest,
        } = pseudo(rest)?
        else {
            return Some(decl);
        };
        if name == "encoding" {
            if !value.starts_with(|c: char| c.is_ascii_alphabetic()) {
                return None;
            }
            decl.encoding = Some(value.to_owned());
            match pseudo(rest)? {
                Pseudo::End => return Some(decl),
                Pseudo::Attr {
                    name: n,
                    value: v,
                    rest: r,
                } => (name, value, rest) = (n, v, r),
            }
        }
        if name != "standalone" {
            return None;
        }
        match value {
            "yes" => decl.standalone = true,
            "no" => {}
            _ => return None,
        }
        rest.trim_start_matches(is_space).is_empty().then_some(decl)
    }

    enum Event {
        Start(String),
        End(String),
        Text(String),
    }

    /// Check that the document is well formed, the way expat does, and cut it into events.
    fn tokenize(text: &str) -> Option<Vec<Event>> {
        let mut events = Vec::new();
        let mut open: Vec<String> = Vec::new();
        let mut seen_root = false;
        let mut seen_doctype = false;
        let mut standalone = false;
        // An external DTD may define the entities that the file uses, so a reference to an
        // unknown entity is skipped and not an error. Not so in a standalone document.
        let mut tolerant = false;
        let mut at = 0;
        let bytes = text.as_bytes();
        if !text.chars().all(is_xml_char) {
            return None;
        }
        while at < bytes.len() {
            let rest = &text[at..];
            if let Some(after) = rest.strip_prefix("<?") {
                let (target, used) = processing_instruction(after)?;
                if target == "xml" {
                    // The declaration may only open the document.
                    if at != 0 {
                        return None;
                    }
                    standalone = parse_decl(&after[target.len()..used - 2])?.standalone;
                } else if target.eq_ignore_ascii_case("xml") {
                    return None;
                }
                at += 2 + used;
            } else if let Some(after) = rest.strip_prefix("<!--") {
                at += 4 + comment_len(after)?;
            } else if rest.starts_with("<![CDATA[") {
                if open.is_empty() {
                    return None;
                }
                let end = rest.find("]]>")?;
                events.push(Event::Text(normalize_newlines(&rest[9..end])));
                at += end + 3;
            } else if rest.starts_with("<!DOCTYPE") {
                if seen_root || seen_doctype {
                    return None;
                }
                let doctype = doctype(rest)?;
                seen_doctype = true;
                tolerant = doctype.open_dtd && !standalone;
                at += doctype.used;
            } else if let Some(after) = rest.strip_prefix("</") {
                let end = after.find('>')?;
                let name = after[..end].trim_end_matches(is_space);
                if open.pop().as_deref() != Some(name) {
                    return None;
                }
                events.push(Event::End(name.to_owned()));
                at += 2 + end + 1;
            } else if rest.starts_with('<') {
                if open.is_empty() && seen_root {
                    return None;
                }
                let (name, self_closing, used) = start_tag(rest, tolerant)?;
                seen_root = true;
                events.push(Event::Start(name.clone()));
                if self_closing {
                    events.push(Event::End(name));
                } else {
                    open.push(name);
                }
                at += used;
            } else {
                let end = rest.find('<').unwrap_or(rest.len());
                let chunk = &rest[..end];
                if open.is_empty() {
                    if !chunk.chars().all(is_space) {
                        return None;
                    }
                } else {
                    events.push(Event::Text(decode_text(chunk, tolerant)?));
                }
                at += end;
            }
        }
        (open.is_empty() && seen_root).then_some(events)
    }

    /// The XML `Char` production without the surrogate range, which a `str` cannot hold.
    fn is_xml_char(c: char) -> bool {
        matches!(c, '\t' | '\n' | '\r' | '\u{20}'..='\u{FFFD}' | '\u{10000}'..='\u{10FFFF}')
    }

    fn normalize_newlines(text: &str) -> String {
        text.replace("\r\n", "\n").replace('\r', "\n")
    }

    /// The target and the length of a processing instruction, from after its `<?`.
    ///
    /// The target is a name. White space or `?>` follows it.
    fn processing_instruction(after: &str) -> Option<(&str, usize)> {
        if !after.starts_with(is_name_start) {
            return None;
        }
        let target_end = after
            .find(|c: char| !is_name_char(c))
            .unwrap_or(after.len());
        let tail = &after[target_end..];
        let used = if tail.starts_with("?>") {
            target_end + 2
        } else if tail.starts_with(is_space) {
            target_end + tail.find("?>")? + 2
        } else {
            return None;
        };
        Some((&after[..target_end], used))
    }

    /// The length of a comment from after its `<!--`, up to and including `-->`. A comment has
    /// no `--` inside and does not end with `-`.
    fn comment_len(after: &str) -> Option<usize> {
        let end = after.find("-->")?;
        let body = &after[..end];
        (!body.contains("--") && !body.ends_with('-')).then_some(end + 3)
    }

    /// Character data with its references resolved. An unknown entity is an error unless
    /// `tolerant`, when it is dropped.
    fn decode_text(chunk: &str, tolerant: bool) -> Option<String> {
        let chunk = normalize_newlines(chunk);
        if chunk.contains("]]>") {
            return None;
        }
        let mut out = String::with_capacity(chunk.len());
        let mut rest = chunk.as_str();
        while let Some(pos) = rest.find('&') {
            out.push_str(&rest[..pos]);
            let after = &rest[pos + 1..];
            let end = after.find(';')?;
            if let Some(c) = reference(&after[..end], tolerant)? {
                out.push(c);
            }
            rest = &after[end + 1..];
        }
        out.push_str(rest);
        Some(out)
    }

    /// What `&name;` stands for: `Some(Some(c))`, nothing for an unknown entity that is
    /// tolerated, or `None` for an error.
    fn reference(name: &str, tolerant: bool) -> Option<Option<char>> {
        let predefined = match name {
            "lt" => Some('<'),
            "gt" => Some('>'),
            "amp" => Some('&'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => None,
        };
        if predefined.is_some() {
            return Some(predefined);
        }
        let Some(digits) = name.strip_prefix('#') else {
            return (tolerant && is_name(name)).then_some(None);
        };
        let code = match digits.strip_prefix('x') {
            Some(hex) if !hex.is_empty() && hex.chars().all(|c| c.is_ascii_hexdigit()) => {
                u32::from_str_radix(hex, 16).ok()?
            }
            Some(_) => return None,
            None if !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) => {
                digits.parse().ok()?
            }
            None => return None,
        };
        char::from_u32(code).filter(|c| is_xml_char(*c)).map(Some)
    }

    fn is_name_start(c: char) -> bool {
        c == ':' || c == '_' || c.is_alphabetic()
    }

    fn is_name_char(c: char) -> bool {
        is_name_start(c) || c == '-' || c == '.' || c.is_numeric()
    }

    fn is_name(text: &str) -> bool {
        text.starts_with(is_name_start) && text.chars().all(is_name_char)
    }

    /// `<name attr="v" ...>` or `<name/>` at the start of `rest`: the name, whether it closes
    /// itself, and the length used.
    fn start_tag(rest: &str, tolerant: bool) -> Option<(String, bool, usize)> {
        let body = rest.strip_prefix('<')?;
        if !body.starts_with(is_name_start) {
            return None;
        }
        let name_end = body
            .char_indices()
            .find(|(_, c)| !is_name_char(*c))
            .map_or(body.len(), |(i, _)| i);
        let name = body[..name_end].to_owned();
        let mut at = name_end;
        let mut names: Vec<&str> = Vec::new();
        loop {
            let after_space = body[at..].trim_start_matches(is_space);
            let had_space = after_space.len() != body[at..].len();
            if let Some(tail) = after_space.strip_prefix("/>") {
                return Some((name, true, rest.len() - tail.len()));
            }
            if let Some(tail) = after_space.strip_prefix('>') {
                return Some((name, false, rest.len() - tail.len()));
            }
            // An attribute needs white space before it.
            if !had_space {
                return None;
            }
            let attr_end = after_space
                .char_indices()
                .find(|(_, c)| !is_name_char(*c))
                .map_or(after_space.len(), |(i, _)| i);
            let attr = &after_space[..attr_end];
            if !attr.starts_with(is_name_start) || names.contains(&attr) {
                return None;
            }
            names.push(attr);
            let tail = after_space[attr_end..].trim_start_matches(is_space);
            let tail = tail.strip_prefix('=')?;
            let tail = tail.trim_start_matches(is_space);
            let quote = tail.chars().next().filter(|c| *c == '"' || *c == '\'')?;
            let value_and_rest = &tail[1..];
            let close = value_and_rest.find(quote)?;
            let value = &value_and_rest[..close];
            if value.contains('<') {
                return None;
            }
            decode_text(value, tolerant)?;
            let remaining = &value_and_rest[close + 1..];
            at = body.len() - remaining.len();
        }
    }

    /// What the rest of the file needs to know about its `<!DOCTYPE ...>`.
    struct Doctype {
        used: usize,
        /// The declaration names an external DTD or the internal subset refers to a parameter
        /// entity. A DTD that is not read may define any entity.
        open_dtd: bool,
    }

    /// The `<!DOCTYPE ...>` at the start of `rest`, or `None` when it is malformed or declares
    /// an entity (which `plistlib` refuses).
    ///
    /// Expat cuts the declaration into tokens. A name or a literal is followed by white space or
    /// by `>` or `[`. The keywords `PUBLIC` and `SYSTEM` are written in capitals.
    fn doctype(rest: &str) -> Option<Doctype> {
        let mut at = "<!DOCTYPE".len();
        let mut open_dtd = false;
        let gap = spaces(&rest[at..]);
        if gap == 0 {
            return None;
        }
        at += gap;
        at += name_token(&rest[at..])?;
        at += after_token(&rest[at..])?;
        if rest[at..].starts_with(is_name_start) {
            let keyword_len = name_token(&rest[at..])?;
            let keyword = &rest[at..at + keyword_len];
            at += keyword_len;
            let gap = spaces(&rest[at..]);
            if gap == 0 {
                return None;
            }
            at += gap;
            match keyword {
                "PUBLIC" => {
                    let len = literal(&rest[at..])?;
                    let id = &rest[at + 1..at + len - 1];
                    if !id.chars().all(is_public_id_char) {
                        return None;
                    }
                    at += len;
                    // The system literal follows, after white space.
                    let gap = spaces(&rest[at..]);
                    if gap == 0 {
                        return None;
                    }
                    at += gap;
                    at += literal(&rest[at..])?;
                }
                "SYSTEM" => at += literal(&rest[at..])?,
                _ => return None,
            }
            at += after_token(&rest[at..])?;
            open_dtd = true;
        }
        if rest[at..].starts_with('[') {
            let (used, parameter_entity) = internal_subset(&rest[at + 1..])?;
            at += 1 + used;
            open_dtd |= parameter_entity;
            at += spaces(&rest[at..]);
        }
        rest[at..].starts_with('>').then_some(Doctype {
            used: at + 1,
            open_dtd,
        })
    }

    /// The length of the name at the start of `text`.
    fn name_token(text: &str) -> Option<usize> {
        text.starts_with(is_name_start)
            .then(|| text.find(|c: char| !is_name_char(c)).unwrap_or(text.len()))
    }

    /// The length of the white space after a name or a literal. Something else than white
    /// space, `>` or `[` there is an error.
    fn after_token(text: &str) -> Option<usize> {
        let first = text.chars().next()?;
        (is_space(first) || first == '>' || first == '[').then(|| spaces(text))
    }

    /// The length of the quoted text at the start of `text`, quotes included.
    fn literal(text: &str) -> Option<usize> {
        let quote = text.chars().next().filter(|c| *c == '"' || *c == '\'')?;
        let close = text[1..].find(quote)?;
        Some(close + 2)
    }

    /// The characters that a public identifier may have.
    fn is_public_id_char(c: char) -> bool {
        c.is_ascii_alphanumeric()
            || matches!(
                c,
                ' ' | '\r'
                    | '\n'
                    | '-'
                    | '\''
                    | '('
                    | ')'
                    | '+'
                    | ','
                    | '.'
                    | '/'
                    | ':'
                    | '='
                    | '?'
                    | ';'
                    | '!'
                    | '*'
                    | '#'
                    | '@'
                    | '$'
                    | '_'
                    | '%'
            )
    }

    /// The internal subset of a DOCTYPE, from after its `[` up to and including `]`: its length
    /// and whether it refers to a parameter entity. A declaration of an entity is an error.
    fn internal_subset(rest: &str) -> Option<(usize, bool)> {
        let mut at = 0;
        let mut parameter_entity = false;
        loop {
            at += spaces(&rest[at..]);
            let here = &rest[at..];
            if here.starts_with(']') {
                return Some((at + 1, parameter_entity));
            }
            if let Some(after) = here.strip_prefix("<!--") {
                at += 4 + comment_len(after)?;
            } else if let Some(after) = here.strip_prefix("<?") {
                let (target, used) = processing_instruction(after)?;
                if target.eq_ignore_ascii_case("xml") {
                    return None;
                }
                at += 2 + used;
            } else if let Some(after) = here.strip_prefix('%') {
                let end = after.find(';')?;
                if !is_name(&after[..end]) {
                    return None;
                }
                parameter_entity = true;
                at += 1 + end + 1;
            } else {
                at += markup_declaration(here)?;
            }
        }
    }

    /// An `<!ELEMENT ...>`, `<!ATTLIST ...>` or `<!NOTATION ...>` at the start of `here`: its
    /// length, or `None` when it is malformed.
    ///
    /// The checks are the cheap ones: the keyword, the name, the content of an `ELEMENT`, and no
    /// `<` or parameter entity reference outside quotes. The grammar of an attribute list and
    /// of a notation is not checked. A file that macOS writes has none of these.
    fn markup_declaration(here: &str) -> Option<usize> {
        let keyword = ["<!ELEMENT", "<!ATTLIST", "<!NOTATION"]
            .into_iter()
            .find(|keyword| here.starts_with(keyword))?;
        let mut at = keyword.len();
        let gap = spaces(&here[at..]);
        if gap == 0 {
            return None;
        }
        at += gap;
        at += name_token(&here[at..])?;
        let gap = spaces(&here[at..]);
        if gap == 0 {
            return None;
        }
        at += gap;
        if keyword == "<!ELEMENT" {
            let content = &here[at..];
            for word in ["EMPTY", "ANY"] {
                if let Some(tail) = content.strip_prefix(word) {
                    at += word.len();
                    if !tail.starts_with(|c: char| c == '>' || is_space(c)) {
                        return None;
                    }
                    at += spaces(tail);
                    return here[at..].starts_with('>').then_some(at + 1);
                }
            }
            // A group of names: `(a | b)*`.
            if !content.starts_with('(') {
                return None;
            }
            let mut depth = 0_usize;
            let mut close = None;
            for (i, c) in content.char_indices() {
                match c {
                    '(' => depth += 1,
                    ')' => {
                        depth -= 1;
                        if depth == 0 {
                            close = Some(i + 1);
                            break;
                        }
                    }
                    '|' | ',' | '#' => {}
                    c if is_name_char(c) || is_space(c) => {}
                    _ => return None,
                }
            }
            let mut tail = &content[close?..];
            tail = tail.strip_prefix(['?', '*', '+']).unwrap_or(tail);
            let after = tail.trim_start_matches(is_space);
            return after.starts_with('>').then(|| here.len() - after.len() + 1);
        }
        // Up to the `>` that is not inside a quoted string.
        let mut quote: Option<char> = None;
        for (i, c) in here[at..].char_indices() {
            match (quote, c) {
                (Some(q), c) if c == q => quote = None,
                (Some(_), _) => {}
                (None, '"' | '\'') => quote = Some(c),
                (None, '>') => return Some(at + i + 1),
                (None, '<' | '%') => return None,
                _ => {}
            }
        }
        None
    }

    /// The handlers of `plistlib._PlistParser`.
    fn build(events: Vec<Event>) -> Option<Tree> {
        let mut nodes: Vec<Node> = Vec::new();
        let mut stack: Vec<usize> = Vec::new();
        let mut current_key: Option<String> = None;
        let mut root: Option<usize> = None;
        let mut data = String::new();

        // Put `node` where the parser puts the next object.
        fn add(
            nodes: &mut Vec<Node>,
            stack: &[usize],
            current_key: &mut Option<String>,
            root: &mut Option<usize>,
            node: Node,
        ) -> Option<usize> {
            let index = nodes.len();
            nodes.push(node);
            if let Some(key) = current_key.take() {
                let top = *stack.last()?;
                if !matches!(nodes[top], Node::Dict(_)) {
                    return None;
                }
                let key_index = nodes.len();
                nodes.push(Node::Str(key));
                if let Node::Dict(entries) = &mut nodes[top] {
                    entries.push((key_index, index));
                }
            } else if let Some(top) = stack.last() {
                match &mut nodes[*top] {
                    Node::Array(items) => items.push(index),
                    _ => return None,
                }
            } else {
                *root = Some(index);
            }
            Some(index)
        }

        for event in events {
            match event {
                Event::Start(name) => {
                    data.clear();
                    match name.as_str() {
                        "dict" => {
                            let i = add(
                                &mut nodes,
                                &stack,
                                &mut current_key,
                                &mut root,
                                Node::Dict(Vec::new()),
                            )?;
                            stack.push(i);
                        }
                        "array" => {
                            let i = add(
                                &mut nodes,
                                &stack,
                                &mut current_key,
                                &mut root,
                                Node::Array(Vec::new()),
                            )?;
                            stack.push(i);
                        }
                        _ => {}
                    }
                }
                Event::Text(text) => data.push_str(&text),
                Event::End(name) => {
                    // Only the handlers that read the text empty the buffer. The others leave
                    // it for the next start tag to clear, which matters for stray text.
                    let text = if matches!(
                        name.as_str(),
                        "key" | "integer" | "real" | "string" | "data" | "date"
                    ) {
                        std::mem::take(&mut data)
                    } else {
                        String::new()
                    };
                    match name.as_str() {
                        "dict" => {
                            if current_key.as_deref().is_some_and(|k| !k.is_empty()) {
                                return None;
                            }
                            stack.pop()?;
                        }
                        "array" => {
                            stack.pop()?;
                        }
                        "key" => {
                            let top = *stack.last()?;
                            let truthy = current_key.as_deref().is_some_and(|k| !k.is_empty());
                            if truthy || !matches!(nodes[top], Node::Dict(_)) {
                                return None;
                            }
                            current_key = Some(text);
                        }
                        "true" | "false" => {
                            add(
                                &mut nodes,
                                &stack,
                                &mut current_key,
                                &mut root,
                                Node::Scalar,
                            )?;
                        }
                        "integer" => {
                            if !int_parses(&text) {
                                return None;
                            }
                            add(
                                &mut nodes,
                                &stack,
                                &mut current_key,
                                &mut root,
                                Node::Scalar,
                            )?;
                        }
                        "real" => {
                            pycompat::float_from_str(&text)?;
                            add(
                                &mut nodes,
                                &stack,
                                &mut current_key,
                                &mut root,
                                Node::Scalar,
                            )?;
                        }
                        "string" => {
                            add(
                                &mut nodes,
                                &stack,
                                &mut current_key,
                                &mut root,
                                Node::Str(text),
                            )?;
                        }
                        "data" => {
                            if !base64_decodes(&text) {
                                return None;
                            }
                            add(
                                &mut nodes,
                                &stack,
                                &mut current_key,
                                &mut root,
                                Node::Scalar,
                            )?;
                        }
                        "date" => {
                            if !date_parses(&text) {
                                return None;
                            }
                            add(
                                &mut nodes,
                                &stack,
                                &mut current_key,
                                &mut root,
                                Node::Scalar,
                            )?;
                        }
                        _ => {}
                    }
                }
            }
        }
        Some(Tree { nodes, root })
    }

    /// `binascii.a2b_base64(text.encode())`: does it decode?
    ///
    /// Characters outside the alphabet are skipped. The count of the alphabet characters decides:
    /// a multiple of 4 decodes, one more does not, and two or three more need the `=` that run
    /// at the end to bring the group to 4.
    fn base64_decodes(text: &str) -> bool {
        let mut quad = 0_usize;
        let mut pads = 0_usize;
        for &byte in text.as_bytes() {
            if byte == b'=' {
                pads += 1;
            } else if byte.is_ascii_alphanumeric() || byte == b'+' || byte == b'/' {
                pads = 0;
                quad = (quad + 1) % 4;
            }
        }
        quad != 1 && (quad == 0 || quad + pads >= 4)
    }

    /// `int(text)`, or `int(text, 16)` for text that starts with `0x`: does it parse?
    fn int_parses(text: &str) -> bool {
        let hex = text.starts_with("0x") || text.starts_with("0X");
        let stripped = pycompat::strip(text);
        // A sign is only possible in base 10: the hex branch starts with `0x`.
        let body = if hex {
            &stripped[2..]
        } else {
            stripped.strip_prefix(['+', '-']).unwrap_or(stripped)
        };
        // `int("0x_1f", 16)` is valid: one underscore may follow the prefix.
        let body = if hex {
            body.strip_prefix('_').unwrap_or(body)
        } else {
            body
        };
        let digit = |c: char| {
            if hex {
                c.is_ascii_hexdigit()
            } else {
                pycompat::decimal_digit(c).is_some()
            }
        };
        !body.is_empty()
            && !body.starts_with('_')
            && !body.ends_with('_')
            && !body.contains("__")
            && body.chars().all(|c| c == '_' || digit(c))
    }

    /// `plistlib._dateParser.match` and the `datetime` constructor behind it.
    fn date_parses(text: &str) -> bool {
        let bytes = text.as_bytes();
        let digits = |from: usize, n: usize| -> Option<u32> {
            let part = bytes.get(from..from + n)?;
            part.iter()
                .all(u8::is_ascii_digit)
                .then(|| part.iter().fold(0, |acc, d| acc * 10 + u32::from(d - b'0')))
        };
        let Some(year) = digits(0, 4) else {
            return false;
        };
        let mut fields = vec![year];
        let mut at = 4;
        // Each further field is optional and needs its separator and two digits.
        for separator in *b"--T::" {
            if bytes.get(at) == Some(&separator)
                && let Some(value) = digits(at + 1, 2)
            {
                fields.push(value);
                at += 3;
            } else {
                break;
            }
        }
        // Year, month and day are the least `datetime(...)` takes. Fewer is a `TypeError`.
        if bytes.get(at) != Some(&b'Z') || fields.len() < 3 {
            return false;
        }
        let month = fields[1];
        let day = fields[2];
        let hour = fields.get(3).copied().unwrap_or(0);
        let minute = fields.get(4).copied().unwrap_or(0);
        let second = fields.get(5).copied().unwrap_or(0);
        let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
        let days = match month {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 => 28 + u32::from(leap),
            _ => return false,
        };
        year >= 1 && day >= 1 && day <= days && hour < 24 && minute < 60 && second < 60
    }
}
