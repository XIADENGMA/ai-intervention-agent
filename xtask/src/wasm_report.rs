//! Where the bytes of a WebAssembly module go.
//!
//! `cargo xtask size-report` builds the page with its name section kept and hands the module to
//! this file. The code is split by crate and by module path. The biggest functions and the biggest
//! data segments are listed, so that the next cut goes where the bytes are.
//!
//! The function names come from the name section. `wasm-bindgen` demangles them already, and a
//! symbol that is still in the legacy Rust scheme (`_ZN` ... `E`) is demangled here. A symbol in
//! another scheme lands under `(other)`.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use anyhow::{Context, Result, anyhow, bail};

use crate::ui::brotli_at;

/// The quality for the estimates in the report. It is far faster than the quality 11 of the
/// served files and ranks the pieces the same way.
const ESTIMATE_QUALITY: i32 = 9;

/// The crates that a name is attributed to. The first crate that the path of a name mentions
/// wins, and when two crates start at the same place the one that comes first in this list wins,
/// so a longer name stands before its prefix (`serde_json` before `serde`).
const CRATES: &[&str] = &[
    "comrak",
    "typed_arena",
    "entities",
    "caseless",
    "emojis",
    "regex_automata",
    "regex_syntax",
    "regex",
    "serde_json",
    "serde",
    "zmij",
    "ryu",
    "itoa",
    "leptos",
    "reactive_graph",
    "tachys",
    "reactive_stores",
    "or_poisoned",
    "web_sys",
    "js_sys",
    "wasm_bindgen_futures",
    "wasm_bindgen",
    "aiia_ui_render",
    "aiia_ui_lottie",
    "aiia_ui_core",
    "aiia_ui_web",
    "aiia_ui",
    "aiia_types",
    "unicode_normalization",
    "unicode_general_category",
    "memchr",
    "hashbrown",
    "indexmap",
    "url",
    "idna",
    "percent_encoding",
    "base64",
    "chrono",
    "slotmap",
    "slab",
    "smallvec",
    "futures_util",
    "futures_channel",
    "futures_executor",
    "futures",
    "rustc_hash",
    "dlmalloc",
    "std",
    "core",
    "alloc",
    "compiler_builtins",
    "unicode_segmentation",
    "unicode_width",
    "unicode_xid",
    "xxhash_rust",
    "ahash",
    "once_cell",
    "send_wrapper",
    "paste",
    "pin_project_lite",
    "html_escape",
    "oco_ref",
    "throw_error",
    "const_str_slice_concat",
    "next_tuple",
    "either_of",
    "itertools",
    "tinyvec",
    "tinystr",
    "icu_",
    "litemap",
    "zerovec",
    "yoke",
    "idna_adapter",
    "form_urlencoded",
    "fnv",
    "bitflags",
    "libm",
    "num_traits",
];

const OTHER: &str = "(other)";

/// A function of the code section.
#[derive(Debug, Clone)]
pub struct Function<'a> {
    pub name: String,
    pub body: &'a [u8],
}

/// A section of the module.
#[derive(Debug, Clone)]
pub struct Section<'a> {
    pub id: u8,
    /// `code`, `data`, `custom:name` and so on.
    pub label: String,
    pub body: &'a [u8],
    /// The bytes that the section takes in the file, with its id and its length field.
    pub span: usize,
}

/// A module, read as far as the report needs.
#[derive(Debug, Clone)]
pub struct Module<'a> {
    pub total: usize,
    pub sections: Vec<Section<'a>>,
    pub functions: Vec<Function<'a>>,
    /// How many functions the name section names.
    pub named: usize,
    pub segments: Vec<&'a [u8]>,
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn at_end(&self) -> bool {
        self.pos >= self.data.len()
    }

    fn byte(&mut self) -> Result<u8> {
        let byte = *self
            .data
            .get(self.pos)
            .ok_or_else(|| anyhow!("the module ends in the middle of a field"))?;
        self.pos += 1;
        Ok(byte)
    }

    /// An unsigned LEB128 number. A signed one has the same length, so this also skips those.
    fn leb(&mut self) -> Result<u64> {
        let mut value = 0_u64;
        for index in 0..10 {
            let byte = self.byte()?;
            value |= u64::from(byte & 0x7f) << (7 * index);
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        bail!("a number is longer than ten bytes")
    }

    fn len(&mut self) -> Result<usize> {
        usize::try_from(self.leb()?).map_err(|_| anyhow!("a length does not fit in memory"))
    }

    fn u32(&mut self) -> Result<u32> {
        u32::try_from(self.leb()?).map_err(|_| anyhow!("an index does not fit in 32 bits"))
    }

    fn take(&mut self, count: usize) -> Result<&'a [u8]> {
        let slice = self
            .pos
            .checked_add(count)
            .and_then(|end| self.data.get(self.pos..end))
            .ok_or_else(|| anyhow!("a field of {count} bytes runs past the end of the module"))?;
        self.pos += count;
        Ok(slice)
    }

    fn name(&mut self) -> Result<String> {
        let count = self.len()?;
        Ok(String::from_utf8_lossy(self.take(count)?).into_owned())
    }

    /// The limits of a table or a memory: flags, a minimum and, when bit 0 is set, a maximum.
    fn limits(&mut self) -> Result<()> {
        let flags = self.byte()?;
        self.leb()?;
        if flags & 1 != 0 {
            self.leb()?;
        }
        Ok(())
    }
}

const SECTION_LABELS: [&str; 14] = [
    "custom",
    "type",
    "import",
    "function",
    "table",
    "memory",
    "global",
    "export",
    "start",
    "element",
    "code",
    "data",
    "datacount",
    "tag",
];

const SECTION_IMPORT: u8 = 2;
const SECTION_CODE: u8 = 10;
const SECTION_DATA: u8 = 11;

/// Read the sections, the functions with their names, and the data segments.
pub fn parse(data: &[u8]) -> Result<Module<'_>> {
    let mut reader = Reader::new(data);
    let header = reader.take(8).context("read the header")?;
    if !header.starts_with(b"\0asm") {
        bail!("the file is not a WebAssembly module");
    }

    let mut sections = Vec::new();
    while !reader.at_end() {
        let start = reader.pos;
        let id = reader.byte()?;
        let size = reader.len()?;
        let body = reader.take(size)?;
        let mut label = SECTION_LABELS
            .get(usize::from(id))
            .map_or_else(|| format!("section {id}"), |label| (*label).to_owned());
        if id == 0 {
            let mut inner = Reader::new(body);
            label = format!("custom:{}", inner.name()?);
        }
        sections.push(Section {
            id,
            label,
            body,
            span: reader.pos - start,
        });
    }

    let imported = sections
        .iter()
        .find(|section| section.id == SECTION_IMPORT)
        .map_or(Ok(0), |section| imported_functions(section.body))
        .context("read the imports")?;
    let names = sections
        .iter()
        .find(|section| section.label == "custom:name")
        .map_or(Ok(BTreeMap::new()), |section| function_names(section.body))
        .context("read the name section")?;

    let mut functions = Vec::new();
    if let Some(section) = sections.iter().find(|section| section.id == SECTION_CODE) {
        let mut reader = Reader::new(section.body);
        let count = reader.len().context("read the code section")?;
        for index in 0..count {
            let size = reader.len()?;
            let body = reader.take(size)?;
            let slot = u32::try_from(imported + index).unwrap_or(u32::MAX);
            let name = names
                .get(&slot)
                .map_or_else(|| format!("func{slot}"), |name| demangle(name));
            functions.push(Function { name, body });
        }
    }

    let mut segments = Vec::new();
    if let Some(section) = sections.iter().find(|section| section.id == SECTION_DATA) {
        segments = data_segments(section.body).context("read the data section")?;
    }

    Ok(Module {
        total: data.len(),
        sections,
        functions,
        named: names.len(),
        segments,
    })
}

/// How many functions the import section brings in. They come first in the index space.
fn imported_functions(body: &[u8]) -> Result<usize> {
    let mut reader = Reader::new(body);
    let count = reader.len()?;
    let mut functions = 0;
    for _ in 0..count {
        reader.name()?;
        reader.name()?;
        match reader.byte()? {
            0 => {
                reader.u32()?;
                functions += 1;
            }
            1 => {
                reader.byte()?;
                reader.limits()?;
            }
            2 => reader.limits()?,
            3 => {
                reader.byte()?;
                reader.byte()?;
            }
            4 => {
                reader.byte()?;
                reader.u32()?;
            }
            kind => bail!("an import of unknown kind {kind}"),
        }
    }
    Ok(functions)
}

/// The function names of the name section, by function index.
fn function_names(body: &[u8]) -> Result<BTreeMap<u32, String>> {
    let mut reader = Reader::new(body);
    reader.name()?;
    let mut names = BTreeMap::new();
    while !reader.at_end() {
        let kind = reader.byte()?;
        let size = reader.len()?;
        let payload = reader.take(size)?;
        if kind != 1 {
            continue;
        }
        let mut inner = Reader::new(payload);
        for _ in 0..inner.len()? {
            let index = inner.u32()?;
            names.insert(index, inner.name()?);
        }
    }
    Ok(names)
}

fn data_segments(body: &[u8]) -> Result<Vec<&[u8]>> {
    let mut reader = Reader::new(body);
    let count = reader.len()?;
    let mut segments = Vec::new();
    for _ in 0..count {
        // 0: active in memory 0. 1: passive. 2: active in the memory that follows.
        match reader.u32()? {
            0 => constant_expression(&mut reader)?,
            1 => {}
            2 => {
                reader.u32()?;
                constant_expression(&mut reader)?;
            }
            flag => bail!("a data segment with flag {flag}"),
        }
        let size = reader.len()?;
        segments.push(reader.take(size)?);
    }
    Ok(segments)
}

/// The offset of an active segment: one constant or one global, then `end`.
fn constant_expression(reader: &mut Reader<'_>) -> Result<()> {
    match reader.byte()? {
        // i32.const and i64.const take a signed number, global.get an index.
        0x41 | 0x42 | 0x23 => {
            reader.leb()?;
        }
        opcode => bail!("an offset that starts with opcode {opcode:#x}"),
    }
    match reader.byte()? {
        0x0b => Ok(()),
        opcode => bail!("an offset that does not end, opcode {opcode:#x}"),
    }
}

/// Turn a legacy Rust symbol such as `_ZN4core3fmt9Formatter3pad17h0123456789abcdefE` into a
/// path. A name in another form comes back with only the trailing hash removed.
pub fn demangle(symbol: &str) -> String {
    let Some(body) = symbol
        .strip_prefix("_ZN")
        .and_then(|rest| rest.strip_suffix('E'))
    else {
        return strip_hash(symbol).to_owned();
    };
    let mut parts: Vec<&str> = Vec::new();
    let mut rest = body;
    while !rest.is_empty() {
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        let Some(length) = rest
            .get(..digits)
            .and_then(|text| text.parse::<usize>().ok())
        else {
            break;
        };
        let after = &rest[digits..];
        let (Some(part), Some(next)) = (after.get(..length), after.get(length..)) else {
            break;
        };
        parts.push(part);
        rest = next;
    }
    let joined = parts.join("::");
    unescape(strip_hash(&joined))
}

/// Remove `::h` and sixteen hex digits at the end, which tell two instances of one function apart.
fn strip_hash(name: &str) -> &str {
    let Some((head, tail)) = name.rsplit_once("::h") else {
        return name;
    };
    if tail.len() == 16 && tail.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        head
    } else {
        name
    }
}

/// The `$LT$` and `$u20$` forms of the legacy scheme, and `..` for `::`.
fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(position) = rest.find(['$', '.']) {
        out.push_str(&rest[..position]);
        let tail = &rest[position..];
        if let Some(tail) = tail.strip_prefix("..") {
            out.push_str("::");
            rest = tail;
        } else if tail.starts_with('$')
            && let Some((escape, after)) = tail[1..].split_once('$')
            && let Some(replacement) = escaped(escape)
        {
            out.push(replacement);
            rest = after;
        } else {
            out.push_str(&tail[..1]);
            rest = &tail[1..];
        }
    }
    out.push_str(rest);
    out
}

fn escaped(code: &str) -> Option<char> {
    Some(match code {
        "SP" => '@',
        "BP" => '*',
        "RF" => '&',
        "LT" => '<',
        "GT" => '>',
        "LP" => '(',
        "RP" => ')',
        "C" => ',',
        _ => {
            let hex = code.strip_prefix('u')?;
            char::from_u32(u32::from_str_radix(hex, 16).ok()?)?
        }
    })
}

/// The crate that a name belongs to. Names in a generic position count for the crate that is
/// named first, so `core::ptr::drop_in_place<aiia_ui::Task>` is `core`'s.
pub fn crate_of(name: &str) -> &'static str {
    let mut best: Option<(usize, &'static str)> = None;
    for krate in CRATES {
        let Some(position) = first_word(name, krate) else {
            continue;
        };
        if best.is_none_or(|(at, _)| position < at) {
            best = Some((position, krate));
        }
    }
    best.map_or(OTHER, |(_, krate)| krate.trim_end_matches('_'))
}

/// The first place where `word` starts a path segment: the character before it is not part of
/// an identifier. A word that is the start of a longer name matches, so `serde` finds `serde_core`.
fn first_word(name: &str, word: &str) -> Option<usize> {
    name.match_indices(word)
        .map(|(position, _)| position)
        .find(|position| {
            name[..*position]
                .chars()
                .next_back()
                .is_none_or(|before| !(before.is_ascii_alphanumeric() || before == '_'))
        })
}

/// The first two segments of the path of a name: `aiia_ui::settings`, `core::fmt`.
pub fn module_of(name: &str) -> String {
    let name = name.trim_start_matches(['<', '&', '*', ' ']);
    let name = name.strip_prefix("mut ").unwrap_or(name);
    let path: String = name
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | ':'))
        .collect();
    let mut segments = path.split("::").filter(|segment| !segment.is_empty());
    match (segments.next(), segments.next()) {
        (Some(first), Some(second)) if CRATES.iter().any(|krate| first.starts_with(krate)) => {
            format!("{first}::{second}")
        }
        (Some(first), _) => first.to_owned(),
        _ => OTHER.to_owned(),
    }
}

/// The text that a data segment starts with, for telling the segments apart.
pub fn preview(segment: &[u8]) -> String {
    segment
        .iter()
        .take(56)
        .map(|byte| {
            if (0x20..0x7f).contains(byte) {
                char::from(*byte)
            } else {
                '.'
            }
        })
        .collect()
}

struct Group {
    bytes: usize,
    count: usize,
    bodies: Vec<u8>,
}

fn percent(part: usize, whole: usize) -> f64 {
    if whole == 0 {
        0.0
    } else {
        100.0 * part as f64 / whole as f64
    }
}

fn estimate(bytes: &[u8]) -> Result<usize> {
    Ok(brotli_at(ESTIMATE_QUALITY, bytes)?.len())
}

/// The tables of the report. `top` is how many functions, modules and segments each list shows.
pub fn render(module: &Module<'_>, top: usize) -> Result<String> {
    let mut out = String::new();
    let code_bytes: usize = module.functions.iter().map(|f| f.body.len()).sum();
    let names_span: usize = module
        .sections
        .iter()
        .filter(|section| section.label == "custom:name")
        .map(|section| section.span)
        .sum();
    writeln!(
        out,
        "module {} bytes, {} without the name section, which the files of build-ui do not have",
        module.total,
        module.total - names_span
    )?;
    writeln!(
        out,
        "code {code_bytes} bytes in {} functions, {} of them named\n",
        module.functions.len(),
        module.named
    )?;

    writeln!(
        out,
        "sections, bytes and brotli (quality {ESTIMATE_QUALITY})"
    )?;
    for section in &module.sections {
        writeln!(
            out,
            "{:>10}  br~{:>8}  {}",
            section.body.len(),
            estimate(section.body)?,
            section.label
        )?;
    }

    let mut by_crate: BTreeMap<&str, Group> = BTreeMap::new();
    let mut by_module: BTreeMap<String, Group> = BTreeMap::new();
    for function in &module.functions {
        let krate = by_crate.entry(crate_of(&function.name)).or_insert(Group {
            bytes: 0,
            count: 0,
            bodies: Vec::new(),
        });
        krate.bytes += function.body.len();
        krate.count += 1;
        krate.bodies.extend_from_slice(function.body);
        let path = by_module.entry(module_of(&function.name)).or_insert(Group {
            bytes: 0,
            count: 0,
            bodies: Vec::new(),
        });
        path.bytes += function.body.len();
        path.count += 1;
    }

    writeln!(out, "\ncode by crate, bytes and brotli of the bodies")?;
    let mut crates: Vec<_> = by_crate.iter().collect();
    crates.sort_by_key(|(name, group)| (std::cmp::Reverse(group.bytes), **name));
    let mut summed = 0;
    for (name, group) in crates {
        let compressed = estimate(&group.bodies)?;
        summed += compressed;
        writeln!(
            out,
            "{:>10} {:5.1}%  br~{compressed:>8}  {:>5} fns  {name}",
            group.bytes,
            percent(group.bytes, code_bytes),
            group.count,
        )?;
    }
    let whole: Vec<u8> = module
        .functions
        .iter()
        .flat_map(|function| function.body.iter().copied())
        .collect();
    writeln!(
        out,
        "sum of the per-crate brotli {summed}, brotli of all the bodies {}",
        estimate(&whole)?
    )?;

    writeln!(out, "\ncode by module, the first two segments of the path")?;
    let mut modules: Vec<_> = by_module.iter().collect();
    modules.sort_by_key(|(name, group)| (std::cmp::Reverse(group.bytes), name.as_str()));
    for (name, group) in modules.into_iter().take(top) {
        writeln!(
            out,
            "{:>10} {:5.1}%  {:>5} fns  {name}",
            group.bytes,
            percent(group.bytes, code_bytes),
            group.count,
        )?;
    }

    writeln!(out, "\nthe {top} biggest functions")?;
    let mut functions: Vec<&Function<'_>> = module.functions.iter().collect();
    functions.sort_by_key(|function| (std::cmp::Reverse(function.body.len()), &function.name));
    for function in functions.into_iter().take(top) {
        let name: String = function.name.chars().take(150).collect();
        writeln!(out, "{:>10}  {name}", function.body.len())?;
    }

    let data_bytes: usize = module.segments.iter().map(|segment| segment.len()).sum();
    writeln!(
        out,
        "\ndata {data_bytes} bytes in {} segments, the strings and tables that the code reads",
        module.segments.len()
    )?;
    let mut segments: Vec<&&[u8]> = module.segments.iter().collect();
    segments.sort_by_key(|segment| std::cmp::Reverse(segment.len()));
    for segment in segments.into_iter().take(top) {
        writeln!(
            out,
            "{:>10}  br~{:>8}  {}",
            segment.len(),
            estimate(segment)?,
            preview(segment)
        )?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leb(mut value: usize) -> Vec<u8> {
        let mut out = Vec::new();
        loop {
            let byte = (value & 0x7f) as u8;
            value >>= 7;
            if value == 0 {
                out.push(byte);
                return out;
            }
            out.push(byte | 0x80);
        }
    }

    fn name(text: &str) -> Vec<u8> {
        [leb(text.len()), text.as_bytes().to_vec()].concat()
    }

    fn section(id: u8, body: &[u8]) -> Vec<u8> {
        [vec![id], leb(body.len()), body.to_vec()].concat()
    }

    fn custom(label: &str, body: &[u8]) -> Vec<u8> {
        section(0, &[name(label), body.to_vec()].concat())
    }

    /// A module with one imported function, two functions of its own, a name section that names
    /// all three, and two data segments. Function bodies are `size` filler bytes.
    fn module(names: &[(&str, usize)], with_names: bool) -> Vec<u8> {
        let mut bytes = b"\0asm\x01\0\0\0".to_vec();
        // One import: function `env.f` of type 0.
        bytes.extend(section(
            SECTION_IMPORT,
            &[vec![1], name("env"), name("f"), vec![0, 0]].concat(),
        ));
        let mut code = leb(2);
        for (_, size) in &names[1..] {
            code.extend(leb(*size));
            code.extend(vec![0x01; *size]);
        }
        bytes.extend(section(SECTION_CODE, &code));
        let mut data = leb(2);
        // An active segment at offset 11, which is the byte of `end`, and a passive one.
        data.extend([0, 0x41, 0x0b, 0x0b]);
        data.extend(leb(5));
        data.extend(b"hello");
        data.extend([1]);
        data.extend(leb(3));
        data.extend(b"abc");
        bytes.extend(section(SECTION_DATA, &data));
        if with_names {
            let mut map = leb(names.len());
            for (index, (text, _)) in names.iter().enumerate() {
                map.extend(leb(index));
                map.extend(name(text));
            }
            let body = [vec![1], leb(map.len()), map].concat();
            bytes.extend(custom("name", &body));
        }
        bytes
    }

    #[test]
    fn the_functions_get_their_names_after_the_imports() {
        let bytes = module(
            &[
                ("env::f", 0),
                ("aiia_ui::boot::boot", 30),
                ("core::fmt::write", 12),
            ],
            true,
        );
        let parsed = parse(&bytes).unwrap();
        let listed: Vec<(&str, usize)> = parsed
            .functions
            .iter()
            .map(|function| (function.name.as_str(), function.body.len()))
            .collect();
        assert_eq!(
            listed,
            [("aiia_ui::boot::boot", 30), ("core::fmt::write", 12)]
        );
        assert_eq!(parsed.named, 3);
        assert_eq!(parsed.total, bytes.len());
    }

    #[test]
    fn a_module_without_names_gets_numbered_functions() {
        let bytes = module(&[("env::f", 0), ("a", 3), ("b", 4)], false);
        let parsed = parse(&bytes).unwrap();
        let names: Vec<&str> = parsed.functions.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["func1", "func2"]);
        assert_eq!(parsed.named, 0);
    }

    #[test]
    fn the_data_segments_are_read_whatever_the_offset_bytes_are() {
        let bytes = module(&[("env::f", 0), ("a", 1), ("b", 1)], false);
        let parsed = parse(&bytes).unwrap();
        assert_eq!(parsed.segments, [&b"hello"[..], &b"abc"[..]]);
    }

    #[test]
    fn a_section_counts_its_id_and_length_field_in_its_span() {
        let bytes = module(&[("env::f", 0), ("a", 200), ("b", 1)], true);
        let parsed = parse(&bytes).unwrap();
        let spans: usize = parsed.sections.iter().map(|section| section.span).sum();
        assert_eq!(spans + 8, bytes.len());
        let code = parsed
            .sections
            .iter()
            .find(|section| section.label == "code")
            .unwrap();
        // 200 bytes of body need a two byte length, and the function count adds one.
        assert_eq!(code.span, 1 + 2 + code.body.len());
    }

    #[test]
    fn a_file_that_is_not_a_module_or_is_cut_short_is_an_error() {
        assert!(parse(b"not wasm at all").is_err());
        let bytes = module(&[("env::f", 0), ("a", 9), ("b", 9)], true);
        assert!(parse(&bytes[..bytes.len() - 3]).is_err());
        assert!(parse(&[]).is_err());
    }

    #[test]
    fn a_legacy_symbol_is_demangled_and_a_demangled_name_loses_only_its_hash() {
        assert_eq!(
            demangle("_ZN4core3fmt9Formatter3pad17h0123456789abcdefE"),
            "core::fmt::Formatter::pad"
        );
        assert_eq!(
            demangle(
                "_ZN60_$LT$alloc..string..String$u20$as$u20$core..fmt..Display$GT$3fmt17h0123456789abcdefE"
            ),
            "_<alloc::string::String as core::fmt::Display>::fmt"
        );
        assert_eq!(
            demangle("aiia_ui::boot::boot::h66220be225157cdd"),
            "aiia_ui::boot::boot"
        );
        assert_eq!(demangle("__rust_alloc"), "__rust_alloc");
        // Fifteen digits are not a hash.
        assert_eq!(demangle("a::h0123456789abcde"), "a::h0123456789abcde");
        assert_eq!(demangle("_ZN3foo"), "_ZN3foo");
    }

    #[test]
    fn a_name_belongs_to_the_first_crate_that_its_path_names() {
        let cases = [
            ("aiia_ui::boot::boot", "aiia_ui"),
            ("aiia_ui_core::lang::Lang::code", "aiia_ui_core"),
            ("aiia_ui_web::els::Els::bind_in", "aiia_ui_web"),
            (
                "<aiia_ui::seams::Seams as core::clone::Clone>::clone",
                "aiia_ui",
            ),
            ("core::ptr::drop_in_place<aiia_ui::state::Task>", "core"),
            (
                "serde_core::de::impls::<impl serde_core::de::Deserialize for u8>::deserialize",
                "serde",
            ),
            (
                "<&mut serde_json::de::Deserializer<R> as serde_core::de::Deserializer>::deserialize_seq",
                "serde_json",
            ),
            ("comrak::parser::Parser::feed", "comrak"),
            ("zmij::Buffer::format_finite", "zmij"),
            ("s8_dispatch_new_tasks", OTHER),
            // `core` inside `serde_core` is not the crate `core`.
            ("serde_core::de::Error::custom", "serde"),
            ("hashbrown::raw::RawTable<T>::insert", "hashbrown"),
        ];
        for (name, expected) in cases {
            assert_eq!(crate_of(name), expected, "{name}");
        }
    }

    #[test]
    fn the_module_path_is_the_first_two_segments() {
        let cases = [
            (
                "aiia_ui::settings::manager::Manager::init",
                "aiia_ui::settings",
            ),
            (
                "<aiia_ui::tabs::Tabs as aiia_ui::seams::Tabs>::show",
                "aiia_ui::tabs",
            ),
            (
                "core::fmt::num::<impl core::fmt::Debug for u8>::fmt",
                "core::fmt",
            ),
            ("&core::ptr::drop_in_place<u8>", "core::ptr"),
            (
                "<&mut serde_json::de::Deserializer<R> as serde_core::de::Deserializer>::deserialize_seq",
                "serde_json::de",
            ),
            ("s8_send externref shim", "s8_send"),
            ("", OTHER),
        ];
        for (name, expected) in cases {
            assert_eq!(module_of(name), expected, "{name}");
        }
    }

    #[test]
    fn the_report_lists_the_pieces_in_order_of_size() {
        let bytes = module(
            &[
                ("env::f", 0),
                ("aiia_ui::boot::boot", 300),
                ("core::fmt::write", 20),
            ],
            true,
        );
        let parsed = parse(&bytes).unwrap();
        let text = render(&parsed, 5).unwrap();
        let boot = text.find("aiia_ui::boot::boot").unwrap();
        let write = text.find("core::fmt::write").unwrap();
        assert!(boot < write, "{text}");
        assert!(
            text.contains("code 320 bytes in 2 functions, 3 of them named"),
            "{text}"
        );
        assert!(text.contains("data 8 bytes in 2 segments"), "{text}");
        assert!(text.contains("hello"), "{text}");
        assert!(text.contains("custom:name"), "{text}");
        assert!(text.contains("without the name section"), "{text}");
    }

    #[test]
    fn the_preview_shows_text_and_hides_the_rest() {
        assert_eq!(preview(b"a\x00b\xffc"), "a.b.c");
        assert_eq!(preview(&[b'x'; 100]).len(), 56);
    }
}
