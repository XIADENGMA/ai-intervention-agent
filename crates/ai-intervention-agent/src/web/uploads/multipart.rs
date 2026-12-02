//! The `multipart/form-data` reader: `MultipartDecoder` of `werkzeug/sansio/multipart.py` and
//! `MultiPartParser` of `werkzeug/formparser.py`, as of Werkzeug 3.1.9.
//!
//! The decoder is a state machine over a buffer. It is given the body in pieces and gives back
//! events: a part starts, data of the part, the part ends. The parser turns the events into text
//! fields and files. Both keep the quirks of Werkzeug: line breaks may be CRLF, LF or CR, the
//! boundary may follow the preamble without a line break, a part ends at a boundary that is
//! followed by a line break or by `--`, and a body that does not end in a closing boundary is no
//! form at all.

use std::collections::HashSet;
use std::sync::LazyLock;

use regex::bytes::{NoExpand, Regex, RegexBuilder};

use super::form::{FilePart, Files, Form, Retention};
use super::limits::IMAGE_FIELD_PREFIX;
use super::options::{Charset, parse_options_header};

/// The size of the pieces the body is read in, `MultiPartParser.buffer_size`.
pub const CHUNK_SIZE: usize = 64 * 1024;

/// Long enough to hold any line breaks and `--` markers, so that they are found in a later
/// search when they were cut by the end of the buffer.
const SEARCH_EXTRA_LENGTH: usize = 8;

/// Why the body is not accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum DecodeError {
    /// A text field, the data held back, or the number of parts is over the limit. Answer `413`.
    #[error("the form is larger than the limits allow")]
    TooLarge,
    /// The body is not a form. Werkzeug raises a `ValueError` and the request goes on with an empty
    /// form.
    #[error("the body is not a valid multipart form")]
    Invalid,
}

/// A line break of a multipart body is CRLF, LF or CR.
const LINE_BREAK: &str = r"(?:\r\n|\n|\r)";

/// Horizontal white space: what `[^\S\n\r]` stands for.
const BLANK: &str = r"[ \t\x0b\x0c]";

static BLANK_LINE: LazyLock<Regex> = LazyLock::new(|| constant_regex(r"(?:\r\n\r\n|\r\r|\n\n)"));

/// A line break that is followed by a blank continues a header value.
static HEADER_CONTINUATION: LazyLock<Regex> =
    LazyLock::new(|| constant_regex(&format!("{LINE_BREAK}[ \\t]")));

fn constant_regex(pattern: &str) -> Regex {
    RegexBuilder::new(pattern)
        .unicode(false)
        .build()
        .expect("a constant pattern of the form reader compiles")
}

/// Where the decoder is in the message. `DataStart` is the first read of a part, which skips the
/// line break that ends the headers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Preamble,
    Part,
    Data,
    DataStart,
    Epilogue,
    Complete,
}

/// The headers of a part, in the order sent. A name is compared in lower case.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Headers(Vec<(String, String)>);

impl Headers {
    /// The first header of that name. `name` is in lower case.
    pub fn get(&self, name: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|(key, _)| key.to_lowercase() == name)
            .map(|(_, value)| value.as_str())
    }

    pub fn contains(&self, name: &str) -> bool {
        self.get(name).is_some()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Preamble,
    /// A text field starts.
    Field {
        name: Option<String>,
        headers: Headers,
    },
    /// A file starts. Werkzeug takes a part as a file when its `Content-Disposition` has a
    /// `filename`, even an empty one.
    File {
        name: Option<String>,
        filename: String,
        headers: Headers,
    },
    Data {
        data: Vec<u8>,
        more_data: bool,
    },
    Epilogue,
    NeedData,
}

/// `MultipartDecoder`.
pub struct Decoder {
    buffer: Vec<u8>,
    complete: bool,
    max_form_memory_size: usize,
    max_parts: u32,
    state: State,
    boundary: Vec<u8>,
    preamble: Regex,
    boundary_line: Regex,
    boundary_mark: Regex,
    search_position: usize,
    parts_decoded: u32,
}

impl Decoder {
    /// A decoder for a body with this `boundary`. The boundary has to be ASCII and not empty, as
    /// Werkzeug requires.
    pub fn new(
        boundary: &str,
        max_form_memory_size: usize,
        max_parts: u32,
    ) -> Result<Self, DecodeError> {
        if boundary.is_empty() || !boundary.is_ascii() {
            return Err(DecodeError::Invalid);
        }
        let escaped = regex::escape(boundary);
        let build = |pattern: String| {
            RegexBuilder::new(&pattern)
                .unicode(false)
                .build()
                .map_err(|_| DecodeError::Invalid)
        };
        // The preamble ends at a boundary that may omit the line break before it. The first
        // boundary can be the closing one, for a form with no parts.
        let preamble = build(format!(
            "{LINE_BREAK}?--{escaped}(--{BLANK}*{LINE_BREAK}?|{BLANK}*{LINE_BREAK})"
        ))?;
        // A boundary has a line break before it and one after it, with blanks allowed after the
        // marker. It can be the closing boundary.
        let boundary_line = build(format!(
            "{LINE_BREAK}--{escaped}(--{BLANK}*{LINE_BREAK}?|{BLANK}*{LINE_BREAK})"
        ))?;
        let boundary_mark = build(format!("--{escaped}"))?;
        Ok(Self {
            buffer: Vec::new(),
            complete: false,
            max_form_memory_size,
            max_parts,
            state: State::Preamble,
            boundary: boundary.as_bytes().to_vec(),
            preamble,
            boundary_line,
            boundary_mark,
            search_position: 0,
            parts_decoded: 0,
        })
    }

    /// Adds a piece of the body. `None` says that there is no more. A piece that would make the
    /// held data larger than `max_form_memory_size` is refused.
    pub fn receive_data(&mut self, data: Option<&[u8]>) -> Result<(), DecodeError> {
        match data {
            None => self.complete = true,
            Some(data) => {
                if self.buffer.len() + data.len() > self.max_form_memory_size {
                    return Err(DecodeError::TooLarge);
                }
                self.buffer.extend_from_slice(data);
            }
        }
        Ok(())
    }

    /// The next event. After `None` was received, a state that needs more data is an error: the
    /// body ended before the closing boundary.
    pub fn next_event(&mut self) -> Result<Event, DecodeError> {
        let mut event = Event::NeedData;
        match self.state {
            State::Preamble => {
                let start = self.search_position.min(self.buffer.len());
                if let Some(found) = self.preamble.captures_at(&self.buffer, start) {
                    let whole = found.get(0).ok_or(DecodeError::Invalid)?;
                    let closing = found
                        .get(1)
                        .is_some_and(|group| group.as_bytes().starts_with(b"--"));
                    self.state = if closing {
                        State::Epilogue
                    } else {
                        State::Part
                    };
                    let end = whole.end();
                    self.buffer.drain(..end);
                    event = Event::Preamble;
                    self.search_position = 0;
                } else {
                    // Search again from where a boundary cut by the end could begin.
                    self.search_position = self
                        .buffer
                        .len()
                        .saturating_sub(self.boundary.len() + SEARCH_EXTRA_LENGTH);
                }
            }
            State::Part => {
                let start = self.search_position.min(self.buffer.len());
                if let Some(blank) = BLANK_LINE.find_at(&self.buffer, start) {
                    let headers = parse_headers(&self.buffer[..blank.start()])?;
                    // The last header ends with one line break. The blank line that follows is
                    // the start of the body, so the cut is in the middle of the match.
                    let headers_end = (blank.start() + blank.end()) / 2;
                    self.buffer.drain(..headers_end);

                    let disposition = headers
                        .get("content-disposition")
                        .ok_or(DecodeError::Invalid)?;
                    let (_, extra) = parse_options_header(Some(disposition));
                    let name = extra.get("name").map(str::to_owned);
                    event = match extra.get("filename") {
                        Some(filename) => Event::File {
                            name,
                            filename: filename.to_owned(),
                            headers,
                        },
                        None => Event::Field { name, headers },
                    };
                    self.state = State::DataStart;
                    self.search_position = 0;
                    self.parts_decoded += 1;
                    if self.parts_decoded > self.max_parts {
                        return Err(DecodeError::TooLarge);
                    }
                } else {
                    self.search_position = self.buffer.len().saturating_sub(SEARCH_EXTRA_LENGTH);
                }
            }
            State::DataStart => {
                let (data, delete, more_data) = self.parse_data(true);
                self.buffer.drain(..delete);
                event = Event::Data { data, more_data };
                if more_data {
                    self.state = State::Data;
                }
            }
            State::Data => {
                let (data, delete, more_data) = self.parse_data(false);
                self.buffer.drain(..delete);
                if !data.is_empty() || !more_data {
                    event = Event::Data { data, more_data };
                }
            }
            State::Epilogue if self.complete => {
                self.buffer.clear();
                self.state = State::Complete;
                event = Event::Epilogue;
            }
            State::Epilogue | State::Complete => {}
        }
        if self.complete && event == Event::NeedData {
            return Err(DecodeError::Invalid);
        }
        Ok(event)
    }

    /// The data of a part up to the next boundary, how much of the buffer to drop, and whether
    /// the part goes on.
    fn parse_data(&mut self, start: bool) -> (Vec<u8>, usize, bool) {
        // A body starts with the line break that ended the headers.
        let data_start = if start {
            line_break_length(&self.buffer)
        } else {
            0
        };
        let found = if self.boundary_mark.is_match(&self.buffer) {
            self.boundary_line.captures(&self.buffer)
        } else {
            None
        };
        if let Some(found) = found {
            let closing = found
                .get(1)
                .is_some_and(|group| group.as_bytes().starts_with(b"--"));
            self.state = if closing {
                State::Epilogue
            } else {
                State::Part
            };
            let (data_end, delete) = found
                .get(0)
                .map_or((0, 0), |whole| (whole.start(), whole.end()));
            let data = self
                .buffer
                .get(data_start..data_end)
                .map(<[u8]>::to_vec)
                .unwrap_or_default();
            return (data, delete, false);
        }
        // No complete boundary: everything is data except what could be the start of one.
        let tail = self.buffer.get(data_start..).unwrap_or_default();
        let data_end = last_partial_boundary_index(tail, self.boundary.len()) + data_start;
        (self.buffer[data_start..data_end].to_vec(), data_end, true)
    }
}

/// The length of the line break at the start of `data`, or 0.
fn line_break_length(data: &[u8]) -> usize {
    match data {
        [b'\r', b'\n', ..] => 2,
        [b'\n' | b'\r', ..] => 1,
        _ => 0,
    }
}

/// The index after which a partial boundary could begin: the first of the last line feed and the
/// last carriage return, when either is within one boundary of the end. Otherwise the length.
fn last_partial_boundary_index(data: &[u8], boundary_length: usize) -> usize {
    let complete_boundary_index = data.len() as i64 - (4 + boundary_length) as i64;
    let last = |byte: u8| match data.iter().rposition(|&b| b == byte) {
        Some(index) if index as i64 >= complete_boundary_index => index,
        _ => data.len(),
    };
    last(b'\n').min(last(b'\r'))
}

/// `bytes.splitlines()`: lines end at CRLF, LF or CR. A last line without a break counts, and
/// the end of the data does not start an empty one.
fn split_lines(data: &[u8]) -> Vec<&[u8]> {
    let mut lines = Vec::new();
    let mut start = 0;
    let mut at = 0;
    while at < data.len() {
        match data[at] {
            b'\n' => {
                lines.push(&data[start..at]);
                at += 1;
                start = at;
            }
            b'\r' => {
                lines.push(&data[start..at]);
                at += if data.get(at + 1) == Some(&b'\n') {
                    2
                } else {
                    1
                };
                start = at;
            }
            _ => at += 1,
        }
    }
    if start < data.len() {
        lines.push(&data[start..]);
    }
    lines
}

fn strip_blank(mut data: &[u8]) -> &[u8] {
    while let [b' ' | b'\t', rest @ ..] = data {
        data = rest;
    }
    while let [rest @ .., b' ' | b'\t'] = data {
        data = rest;
    }
    data
}

/// `_parse_headers`: a line that starts with a blank continues the one before it. Each other
/// line is `name: value`, and a line without a colon is a name with no value.
///
/// Werkzeug strips the line and then strips the name and the value again. The first strip decides
/// only whether a line of blanks adds an empty header, which no reader of a form can see. It is
/// kept so that the two parsers stay line by line the same.
fn parse_headers(data: &[u8]) -> Result<Headers, DecodeError> {
    let joined = HEADER_CONTINUATION.replace_all(data, NoExpand(b" "));
    let mut headers = Vec::new();
    for line in split_lines(&joined) {
        let line = strip_blank(line);
        if line.is_empty() {
            continue;
        }
        let line = std::str::from_utf8(line).map_err(|_| DecodeError::Invalid)?;
        let (name, value) = line.split_once(':').unwrap_or((line, ""));
        headers.push((
            name.trim_matches([' ', '\t']).to_owned(),
            value.trim_matches([' ', '\t']).to_owned(),
        ));
    }
    Ok(Headers(headers))
}

/// `get_part_charset`: the charset that the part names, when it is one of the four Werkzeug
/// trusts. Otherwise UTF-8.
fn part_charset(headers: &Headers) -> Charset {
    headers
        .get("content-type")
        .filter(|value| !value.is_empty())
        .and_then(|value| {
            let (_, parameters) = parse_options_header(Some(value));
            Charset::from_name(&parameters.get("charset").unwrap_or("").to_lowercase())
        })
        .unwrap_or(Charset::Utf8)
}

/// The part that the parser is reading data for.
enum Current {
    Field {
        name: Option<String>,
        charset: Charset,
        data: Vec<u8>,
    },
    File {
        name: Option<String>,
        filename: String,
        content_type: Option<String>,
        size: u64,
        data: Option<Vec<u8>>,
        keep: usize,
    },
}

/// `MultiPartParser.parse`: feeds the pieces of a body to a [`Decoder`] and collects the fields
/// and files.
pub struct MultipartParser {
    decoder: Decoder,
    max_form_memory_size: usize,
    retention: Retention,
    kept_names: HashSet<Option<String>>,
    current: Option<Current>,
    fields: Vec<(Option<String>, String)>,
    files: Vec<(Option<String>, FilePart)>,
}

impl MultipartParser {
    pub fn new(
        boundary: &str,
        max_form_memory_size: usize,
        max_parts: u32,
        retention: Retention,
    ) -> Result<Self, DecodeError> {
        Ok(Self {
            decoder: Decoder::new(boundary, max_form_memory_size, max_parts)?,
            max_form_memory_size,
            retention,
            kept_names: HashSet::new(),
            current: None,
            fields: Vec::new(),
            files: Vec::new(),
        })
    }

    /// Gives the parser a piece of the body, or `None` at its end.
    pub fn feed(&mut self, data: Option<&[u8]>) -> Result<(), DecodeError> {
        self.decoder.receive_data(data)?;
        loop {
            match self.decoder.next_event()? {
                Event::Epilogue | Event::NeedData => return Ok(()),
                event => self.handle(event)?,
            }
        }
    }

    /// The fields and the files of a body that was read to its end.
    pub fn finish(self) -> (Form, Files) {
        (Form::from_pairs(self.fields), Files::from_pairs(self.files))
    }

    fn handle(&mut self, event: Event) -> Result<(), DecodeError> {
        match event {
            Event::Field { name, headers } => {
                self.current = Some(Current::Field {
                    name,
                    charset: part_charset(&headers),
                    data: Vec::new(),
                });
            }
            Event::File {
                name,
                filename,
                headers,
            } => {
                let keep = self.bytes_to_keep(name.as_deref());
                self.current = Some(Current::File {
                    name,
                    filename,
                    content_type: headers.get("content-type").map(str::to_owned),
                    size: 0,
                    data: (keep > 0).then(Vec::new),
                    keep,
                });
            }
            Event::Data { data, more_data } => self.write(&data, more_data)?,
            Event::Preamble | Event::Epilogue | Event::NeedData => {}
        }
        Ok(())
    }

    /// How many bytes of a file under `name` the reader keeps.
    fn bytes_to_keep(&mut self, name: Option<&str>) -> usize {
        match self.retention {
            Retention::All => usize::MAX,
            Retention::ImageFields { limit } => {
                let is_image = name.is_some_and(|name| name.starts_with(IMAGE_FIELD_PREFIX));
                if is_image && self.kept_names.insert(name.map(str::to_owned)) {
                    limit
                } else {
                    0
                }
            }
        }
    }

    fn write(&mut self, bytes: &[u8], more_data: bool) -> Result<(), DecodeError> {
        let Some(current) = self.current.as_mut() else {
            return Ok(());
        };
        match current {
            Current::Field { data, .. } => {
                // The decoder limits what it holds. This limits the field as a whole.
                if data.len() + bytes.len() > self.max_form_memory_size {
                    return Err(DecodeError::TooLarge);
                }
                data.extend_from_slice(bytes);
            }
            Current::File {
                size, data, keep, ..
            } => {
                *size += bytes.len() as u64;
                if let Some(data) = data {
                    let room = keep.saturating_sub(data.len());
                    data.extend_from_slice(&bytes[..room.min(bytes.len())]);
                }
            }
        }
        if more_data {
            return Ok(());
        }
        match self.current.take() {
            Some(Current::Field {
                name,
                charset,
                data,
            }) => self.fields.push((name, charset.decode(&data))),
            Some(Current::File {
                name,
                filename,
                content_type,
                size,
                data,
                ..
            }) => self
                .files
                .push((name, FilePart::new(filename, content_type, size, data))),
            None => {}
        }
        Ok(())
    }
}
