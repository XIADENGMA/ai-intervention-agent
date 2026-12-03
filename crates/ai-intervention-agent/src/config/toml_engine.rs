//! Reading and writing the TOML config file. A port of `config_modules/toml_engine.py`.
//!
//! Python edits the file with tomlkit so that the comments and the layout of the person who
//! wrote it stay. This port edits the same way on `toml_edit`. A key whose value did not change
//! is not touched, and a changed value keeps the comment after it and the quotes of a single
//! quoted text. A new key goes where tomlkit puts it. In a plain table that is below the last
//! key, and in the top of the file, in a table with tables under it and in an indented table it
//! is in front of the first table, below the comments that stand there. After the edit the text
//! is read back. When it does not mean what the caller asked for, the whole file is written
//! fresh, as Python does.
//!
//! The layout agrees with tomlkit for the files that the program and its templates make, and for
//! the edits that move an item: a key that changes from a value to a table or back, an array of
//! tables that becomes an empty array, a table whose parent has no header. The recorded saves in
//! `contract/vectors/config_toml_edits.json.gz` hold that to the byte. It differs in a few odd
//! cases: dotted keys and inline tables, tables written out of order, headers with spaces inside
//! the brackets, and files with CRLF line ends, which the file reader never hands over. The text
//! means the same and keeps its comments there.
//!
//! The fresh text follows tomlkit: bare or basic keys, basic strings with `\uXXXX` escapes,
//! Python float text, inline arrays, plain values before tables, and a blank line before each
//! header. [`dump_toml`] holds that writer.
//!
//! Data goes through `serde_json::Value`. TOML dates and times become their text, `nan` and the
//! infinities become text, and an integer outside 64 bits makes the text unreadable.

use serde_json::{Map, Value};
use toml_edit::{DocumentMut, Item, Key, Table};

use super::error::ConfigError;
use super::pyrepr::number_repr;

const NETWORK_SECURITY: &str = "network_security";

/// Is this a fault in the text of the file? Such a fault is fixed by editing one line, so the log
/// carries one line and no backtrace. Failing to read the file does not count.
pub fn is_config_content_error(error: &ConfigError) -> bool {
    matches!(error, ConfigError::Content(_) | ConfigError::Validation(_))
}

fn content_error(message: impl Into<String>) -> ConfigError {
    ConfigError::Content(message.into())
}

/// Parse TOML text into plain data. `_parse_toml`.
pub fn parse_toml(content: &str) -> Result<Map<String, Value>, ConfigError> {
    let doc = parse_document(content)?;
    Ok(table_to_map(doc.as_table()))
}

fn parse_document(content: &str) -> Result<DocumentMut, ConfigError> {
    if content.starts_with('\u{feff}') {
        return Err(content_error("a byte order mark is not TOML"));
    }
    content
        .parse::<DocumentMut>()
        .map_err(|error| content_error(one_line_toml_error(&error, content)))
}

/// What is wrong and where, on one line, as `tomlkit` words it: `<what> at line 2 col 9`. The
/// `Display` of the error of `toml_edit` quotes the source and is five lines long, and the log
/// of a broken file is to be one line (`test_unparseable_config_logs_one_line`).
fn one_line_toml_error(error: &toml_edit::TomlError, content: &str) -> String {
    let what = error.message().lines().next().unwrap_or("invalid TOML");
    let Some(span) = error.span() else {
        return what.to_owned();
    };
    let before = content.get(..span.start).unwrap_or(content);
    let line = before.matches('\n').count() + 1;
    let col = before
        .rsplit('\n')
        .next()
        .map_or(0, |row| row.chars().count())
        + 1;
    format!("{what} at line {line} col {col}")
}

fn table_to_map(table: &Table) -> Map<String, Value> {
    table
        .iter()
        .filter(|(_, item)| !item.is_none())
        .map(|(key, item)| (key.to_owned(), item_to_value(item)))
        .collect()
}

fn item_to_value(item: &Item) -> Value {
    match item {
        Item::None => Value::Null,
        Item::Value(value) => edit_value_to_json(value),
        Item::Table(table) => Value::Object(table_to_map(table)),
        Item::ArrayOfTables(tables) => Value::Array(
            tables
                .iter()
                .map(|t| Value::Object(table_to_map(t)))
                .collect(),
        ),
    }
}

fn edit_value_to_json(value: &toml_edit::Value) -> Value {
    match value {
        toml_edit::Value::String(text) => Value::String(text.value().clone()),
        toml_edit::Value::Integer(number) => Value::from(*number.value()),
        toml_edit::Value::Float(number) => float_to_json(*number.value()),
        toml_edit::Value::Boolean(flag) => Value::Bool(*flag.value()),
        toml_edit::Value::Datetime(stamp) => Value::String(stamp.value().to_string()),
        toml_edit::Value::Array(items) => {
            Value::Array(items.iter().map(edit_value_to_json).collect())
        }
        toml_edit::Value::InlineTable(table) => Value::Object(
            table
                .iter()
                .map(|(key, value)| (key.to_owned(), edit_value_to_json(value)))
                .collect(),
        ),
    }
}

fn float_to_json(number: f64) -> Value {
    match serde_json::Number::from_f64(number) {
        Some(finite) => Value::Number(finite),
        None if number.is_nan() => Value::String("nan".to_owned()),
        None if number > 0.0 => Value::String("inf".to_owned()),
        None => Value::String("-inf".to_owned()),
    }
}

fn is_float(value: &Value) -> bool {
    matches!(value, Value::Number(number) if number.is_f64())
}

fn numbers_equal(left: &serde_json::Number, right: &serde_json::Number) -> bool {
    match (left.is_f64(), right.is_f64()) {
        (false, false) => int_of(left) == int_of(right),
        (true, true) => left.as_f64() == right.as_f64(),
        (true, false) => float_equals_int(left.as_f64(), int_of(right)),
        (false, true) => float_equals_int(right.as_f64(), int_of(left)),
    }
}

/// `float == int` the way Python decides it: exactly, with no rounding of the integer.
fn float_equals_int(float: Option<f64>, int: Option<i128>) -> bool {
    match (float, int) {
        (Some(float), Some(int)) => {
            float.is_finite() && float.fract() == 0.0 && float as i128 == int
        }
        _ => false,
    }
}

fn int_of(number: &serde_json::Number) -> Option<i128> {
    number
        .as_i64()
        .map(i128::from)
        .or_else(|| number.as_u64().map(i128::from))
}

/// Do two values hold the same data? Tables ignore key order, a bool is not an integer, `2` is
/// `2.0`. `_same_toml_data`.
pub fn same_toml_data(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Object(l), Value::Object(r)) => {
            l.len() == r.len()
                && l.iter().all(|(key, value)| {
                    r.get(key).is_some_and(|other| same_toml_data(value, other))
                })
        }
        (Value::Array(l), Value::Array(r)) => {
            l.len() == r.len() && l.iter().zip(r).all(|(a, b)| same_toml_data(a, b))
        }
        (Value::Bool(a), Value::Bool(b)) => a == b,
        (Value::Number(a), Value::Number(b)) => numbers_equal(a, b),
        (Value::String(a), Value::String(b)) => a == b,
        (Value::Null, Value::Null) => true,
        _ => false,
    }
}

fn kind(value: &Value) -> u8 {
    match value {
        Value::Null => 0,
        Value::Bool(_) => 1,
        Value::Number(_) if is_float(value) => 3,
        Value::Number(_) => 2,
        Value::String(_) => 4,
        Value::Array(_) => 5,
        Value::Object(_) => 6,
    }
}

/// Same data and the same TOML types: `2` is not `2.0` and `true` is not `1`. The writer leaves a
/// key alone only when this holds. `_identical_toml_data`.
pub fn identical_toml_data(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Object(l), Value::Object(r)) => {
            l.len() == r.len()
                && l.iter().all(|(key, value)| {
                    r.get(key)
                        .is_some_and(|other| identical_toml_data(value, other))
                })
        }
        (Value::Array(l), Value::Array(r)) => {
            l.len() == r.len() && l.iter().zip(r).all(|(a, b)| identical_toml_data(a, b))
        }
        _ => kind(left) == kind(right) && same_toml_data(left, right),
    }
}

/// Does `whole` contain `part`? A table part is matched key by key and extra keys in `whole` do
/// not matter. `_contains_toml_data`.
pub fn contains_toml_data(whole: &Value, part: &Value) -> bool {
    match part {
        Value::Object(wanted) => match whole {
            Value::Object(have) => wanted.iter().all(|(key, value)| {
                have.get(key)
                    .is_some_and(|other| contains_toml_data(other, value))
            }),
            _ => false,
        },
        _ => same_toml_data(whole, part),
    }
}

/// Lay `update` over `original`. Two tables merge key by key, anything else is replaced.
/// `_merged_toml_data`.
pub fn merged_toml_data(original: &Value, update: &Value) -> Value {
    match (original, update) {
        (Value::Object(base), Value::Object(changes)) => {
            let mut merged = base.clone();
            for (key, value) in changes {
                let next = match base.get(key) {
                    Some(old) => merged_toml_data(old, value),
                    None => value.clone(),
                };
                merged.insert(key.clone(), next);
            }
            Value::Object(merged)
        }
        _ => update.clone(),
    }
}

fn is_bare_key(key: &str) -> bool {
    !key.is_empty()
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// A basic string the way tomlkit writes it: the control characters and DEL as `\uXXXX` except
/// the five that have a short escape, and every other character as it is.
fn basic_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\u{c}' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            c if c < ' ' || c == '\u{7f}' => out.push_str(&format!("\\u{:04x}", u32::from(c))),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn key_text(key: &str) -> String {
    if is_bare_key(key) {
        key.to_owned()
    } else {
        basic_string(key)
    }
}

/// A value on one line, as tomlkit writes an array or an inline table.
fn inline_text(value: &Value) -> Result<String, ConfigError> {
    Ok(match value {
        Value::Null => return Err(content_error("cannot convert None to a TOML value")),
        Value::Bool(flag) => flag.to_string(),
        Value::Number(number) => number_repr(number),
        Value::String(text) => basic_string(text),
        Value::Array(items) => {
            let parts = items
                .iter()
                .map(inline_text)
                .collect::<Result<Vec<_>, _>>()?;
            format!("[{}]", parts.join(", "))
        }
        Value::Object(map) => {
            let mut parts = Vec::with_capacity(map.len());
            for (key, item) in map {
                parts.push(format!("{} = {}", key_text(key), inline_text(item)?));
            }
            format!("{{{}}}", parts.join(", "))
        }
    })
}

/// A table or array of tables is a section of the file. Anything else is a value on a line.
fn is_section(value: &Value) -> bool {
    match value {
        Value::Object(_) => true,
        Value::Array(items) => !items.is_empty() && items.iter().all(Value::is_object),
        _ => false,
    }
}

mod fresh {
    //! The writer for a file with no text to keep. It follows how tomlkit builds a table from a
    //! dict and renders it, including the way that a plain value added after a table moves in
    //! front of it.

    use serde_json::{Map, Value};
    use toml_edit::{ArrayOfTables, Item, Table};

    use super::{
        ConfigError, content_error, edit_key_text, edit_value_text, inline_text, is_section,
        key_text,
    };

    #[derive(Default)]
    struct Tbl {
        body: Vec<(String, Node)>,
        indent: String,
    }

    struct Aot {
        tables: Vec<Tbl>,
        indent: String,
    }

    enum Node {
        Plain(String),
        Table(Tbl),
        Aot(Aot),
    }

    impl Tbl {
        fn append(&mut self, key: String, mut node: Node) {
            let had_body = !self.body.is_empty();
            match &mut node {
                Node::Table(table) if had_body => table.indent = "\n".to_owned(),
                Node::Aot(aot) if had_body => {
                    if let Some(first) = aot.tables.first_mut()
                        && !first.indent.contains('\n')
                    {
                        first.indent.insert(0, '\n');
                    }
                }
                _ => {}
            }
            let is_table = !matches!(node, Node::Plain(_));
            if had_body && !is_table {
                let at = self.last_index_before_table();
                if at < self.body.len() {
                    match &mut self.body[at].1 {
                        Node::Table(after) if !after.indent.contains('\n') => {
                            after.indent.insert(0, '\n');
                        }
                        Node::Aot(after) if !after.indent.contains('\n') => {
                            after.indent.insert(0, '\n');
                        }
                        _ => {}
                    }
                    self.body.insert(at, (key, node));
                    return;
                }
            }
            self.body.push((key, node));
        }

        fn last_index_before_table(&self) -> usize {
            self.body
                .iter()
                .position(|(_, node)| !matches!(node, Node::Plain(_)))
                .unwrap_or(self.body.len())
        }

        fn is_super(&self) -> bool {
            !self.body.is_empty()
                && self
                    .body
                    .iter()
                    .all(|(_, node)| !matches!(node, Node::Plain(_)))
        }

        fn emits_header(&self) -> bool {
            !self.is_super()
                || self
                    .body
                    .iter()
                    .any(|(_, node)| matches!(node, Node::Plain(_)))
        }
    }

    fn build_table(map: &Map<String, Value>, sections_last: bool) -> Result<Tbl, ConfigError> {
        let mut table = Tbl::default();
        let entries: Vec<(&String, &Value)> = if sections_last {
            map.iter()
                .filter(|(_, v)| !v.is_object())
                .chain(map.iter().filter(|(_, v)| v.is_object()))
                .collect()
        } else {
            map.iter().collect()
        };
        for (key, value) in entries {
            table.append(key_text(key), build_node(value)?);
        }
        Ok(table)
    }

    fn build_node(value: &Value) -> Result<Node, ConfigError> {
        match value {
            Value::Object(map) => Ok(Node::Table(build_table(map, false)?)),
            Value::Array(items) if is_section(value) => {
                let mut tables: Vec<Tbl> = Vec::with_capacity(items.len());
                for item in items {
                    if let Value::Object(map) = item {
                        let mut table = build_table(map, true)?;
                        // tomlkit tests the previous table for truth, and an empty one is false.
                        if tables.last().is_some_and(|prev| !prev.body.is_empty()) {
                            table.indent = "\n".to_owned();
                        }
                        tables.push(table);
                    }
                }
                Ok(Node::Aot(Aot {
                    tables,
                    indent: String::new(),
                }))
            }
            other => Ok(Node::Plain(inline_text(other)?)),
        }
    }

    fn render_table(out: &mut String, key: &str, table: &Tbl, prefix: Option<&str>) {
        let full = match prefix {
            Some(parent) => format!("{parent}.{key}"),
            None => key.to_owned(),
        };
        if table.emits_header() {
            out.push_str(&table.indent);
            out.push('[');
            out.push_str(&full);
            out.push_str("]\n");
        } else if table.indent == "\n" {
            out.push('\n');
        }
        render_body(out, &table.body, &full);
    }

    fn render_aot(out: &mut String, key: &str, aot: &Aot, prefix: Option<&str>) {
        let full = match prefix {
            Some(parent) => format!("{parent}.{key}"),
            None => key.to_owned(),
        };
        for table in &aot.tables {
            out.push_str(&table.indent);
            out.push_str("[[");
            out.push_str(&full);
            out.push_str("]]\n");
            render_body(out, &table.body, &full);
        }
    }

    fn render_body(out: &mut String, body: &[(String, Node)], full: &str) {
        for (key, node) in body {
            match node {
                Node::Table(table) => render_table(out, key, table, Some(full)),
                Node::Aot(aot) => render_aot(out, key, aot, Some(full)),
                Node::Plain(text) => {
                    out.push_str(key);
                    out.push_str(" = ");
                    out.push_str(text);
                    out.push('\n');
                }
            }
        }
    }

    pub(super) fn dump(map: &Map<String, Value>) -> Result<String, ConfigError> {
        let root = build_table(map, false)?;
        let mut out = String::new();
        for (key, node) in &root.body {
            match node {
                Node::Table(table) => render_table(&mut out, key, table, None),
                Node::Aot(aot) => render_aot(&mut out, key, aot, None),
                Node::Plain(text) => {
                    out.push_str(key);
                    out.push_str(" = ");
                    out.push_str(text);
                    out.push('\n');
                }
            }
        }
        Ok(out)
    }

    /// A new section for a file that is edited, with the blank lines tomlkit gives it. Its own
    /// header carries no blank line, the caller decides what goes in front of it.
    pub(super) fn section_item(value: &Value) -> Result<Item, ConfigError> {
        let mut carried = String::new();
        match build_node(value)? {
            Node::Table(table) => Ok(Item::Table(to_table(&table, &mut carried, false)?)),
            Node::Aot(aot) => Ok(Item::ArrayOfTables(to_tables(&aot, &mut carried)?)),
            Node::Plain(_) => Err(content_error("a plain value is not a section")),
        }
    }

    fn to_tables(aot: &Aot, carried: &mut String) -> Result<ArrayOfTables, ConfigError> {
        let mut tables = ArrayOfTables::new();
        for table in &aot.tables {
            tables.push(to_table(table, carried, true)?);
        }
        Ok(tables)
    }

    /// `carried` is the blank line of a table that prints no header. It moves to the first
    /// header below that table, which is where tomlkit prints it.
    fn to_table(table: &Tbl, carried: &mut String, element: bool) -> Result<Table, ConfigError> {
        let mut out = Table::new();
        if element || table.emits_header() {
            let prefix = format!("{}{}", std::mem::take(carried), table.indent);
            out.decor_mut().set_prefix(prefix);
        } else {
            if table.indent == "\n" {
                carried.push('\n');
            }
            out.set_implicit(true);
        }
        for (key, node) in &table.body {
            let item = match node {
                Node::Plain(text) => Item::Value(edit_value_text(text)?),
                Node::Table(inner) => Item::Table(to_table(inner, carried, false)?),
                Node::Aot(inner) => Item::ArrayOfTables(to_tables(inner, carried)?),
            };
            out.insert_formatted(&edit_key_text(key, "")?, item);
        }
        Ok(out)
    }
}

/// `tomlkit.dumps(tomlkit.item(data))`: the whole file written fresh.
pub fn dump_toml(data: &Map<String, Value>) -> Result<String, ConfigError> {
    fresh::dump(data)
}

fn edit_value_text(text: &str) -> Result<toml_edit::Value, ConfigError> {
    let mut parsed: toml_edit::Value = text
        .parse()
        .map_err(|error: toml_edit::TomlError| content_error(error.to_string()))?;
    let decor = parsed.decor_mut();
    decor.set_prefix(" ");
    decor.set_suffix("");
    Ok(parsed)
}

fn edit_value(value: &Value) -> Result<toml_edit::Value, ConfigError> {
    edit_value_text(&inline_text(value)?)
}

/// A key written the way tomlkit writes it. `prefix` goes in front of it on its line. The
/// spacing after it is left to the defaults, which put one space before the `=`.
fn edit_key_text(rendered: &str, prefix: &str) -> Result<Key, ConfigError> {
    let mut keys = Key::parse(rendered).map_err(|error| content_error(error.to_string()))?;
    let mut key = match (keys.pop(), keys.is_empty()) {
        (Some(key), true) => key,
        _ => return Err(content_error("a key is not one key")),
    };
    key.leaf_decor_mut().clear();
    key.dotted_decor_mut().clear();
    if !prefix.is_empty() {
        key.leaf_decor_mut().set_prefix(prefix);
    }
    Ok(key)
}

fn edit_key(key: &str, prefix: &str) -> Result<Key, ConfigError> {
    edit_key_text(&key_text(key), prefix)
}

fn new_item(value: &Value) -> Result<Item, ConfigError> {
    if is_section(value) {
        fresh::section_item(value)
    } else {
        Ok(Item::Value(edit_value(value)?))
    }
}

fn is_section_item(item: &Item) -> bool {
    matches!(item, Item::Table(_) | Item::ArrayOfTables(_))
}

/// The run of spaces in front of a table header, which a new key in an indented table copies.
fn header_spaces(table: &Table) -> String {
    let line = prefix_of(table);
    let line = line.rsplit('\n').next().unwrap_or("");
    match line.find(' ') {
        Some(start) => line[start..].chars().take_while(|c| *c == ' ').collect(),
        None => String::new(),
    }
}

/// What a replacement takes over from the item it replaces. A value keeps the comment and the
/// spacing around it. An array of tables keeps its place in the file and the comments in front
/// of its first header, and writes all its tables again.
fn copy_decor(old: &Item, new: &mut Item) {
    match (old, new) {
        (Item::Value(old), Item::Value(new)) => {
            *new.decor_mut() = old.decor().clone();
        }
        (Item::ArrayOfTables(old), Item::ArrayOfTables(new)) => {
            for (old, new) in old.iter().zip(new.iter_mut()) {
                new.set_position(old.position());
            }
            if let (Some(old), Some(new)) = (old.iter().next(), new.iter_mut().next())
                && let Some(prefix) = old.decor().prefix()
            {
                new.decor_mut().set_prefix(prefix.clone());
            }
        }
        (Item::ArrayOfTables(old), Item::Table(new)) => {
            // The lines in front of the array stay, and its indent is not the table's.
            if let Some(first) = old.iter().next() {
                new.set_position(first.position());
                set_header_prefix(new, split_header_line(&prefix_of(first)).0);
            }
        }
        (Item::Table(old), Item::ArrayOfTables(new)) => {
            if let Some(first) = new.iter_mut().next() {
                first.set_position(old.position());
                if let Some(prefix) = old.decor().prefix() {
                    first.decor_mut().set_prefix(prefix.clone());
                }
            }
        }
        _ => {}
    }
}

/// tomlkit writes a text over a single-quoted text in single quotes too, when the new text can
/// stand there: no quote, no control character but the tab.
fn keep_literal_quotes(old: &Item, value: &Value) -> Result<Option<toml_edit::Value>, ConfigError> {
    let (Item::Value(toml_edit::Value::String(old)), Value::String(text)) = (old, value) else {
        return Ok(None);
    };
    let repr = old.display_repr();
    let single_quoted = repr.starts_with('\'') && !repr.starts_with("'''");
    let fits = !text
        .chars()
        .any(|c| c == '\'' || (c != '\t' && (c < ' ' || c == '\u{7f}')));
    if single_quoted && fits {
        edit_value_text(&format!("'{text}'")).map(Some)
    } else {
        Ok(None)
    }
}

/// The comment lines and empty lines in front of a table or an array of tables, which a
/// replacement of another kind takes along. The indent of the item's own line goes with the
/// item.
fn leading_text(table: &Table, key: &str) -> String {
    let text = match table.get(key) {
        Some(Item::Table(inner)) => header_prefix(inner),
        Some(Item::ArrayOfTables(tables)) => tables.iter().next().map(prefix_of),
        _ => None,
    };
    split_header_line(&text.unwrap_or_default()).0.to_owned()
}

/// The text in front of the first header that a table prints. A table with nothing but tables
/// under it prints none, and its first table has the text.
fn header_prefix(table: &Table) -> Option<String> {
    if !is_hidden(table) {
        return Some(prefix_of(table));
    }
    table.iter().find_map(|(_, item)| match item {
        Item::Table(inner) => header_prefix(inner),
        Item::ArrayOfTables(tables) => tables.iter().next().map(prefix_of),
        _ => None,
    })
}

/// The comment lines and empty lines in front of a plain key. tomlkit keeps them as items of
/// their own, so they stay where they are when the key goes.
fn lines_before_key(table: &Table, key: &str) -> String {
    let text = table
        .get_key_value(key)
        .and_then(|(key, _)| key.leaf_decor().prefix())
        .and_then(|text| text.as_str())
        .unwrap_or("");
    split_header_line(text).0.to_owned()
}

/// Does the file already hold `value` under this key, with the same type? Then the writer skips
/// the key. `_file_already_says`.
fn file_already_says(existing: &Item, value: &Value) -> bool {
    identical_toml_data(&item_to_value(existing), value)
}

fn max_position(table: &Table) -> isize {
    let mut highest = table.position().unwrap_or(0);
    for (_, item) in table.iter() {
        match item {
            Item::Table(inner) => highest = highest.max(max_position(inner)),
            Item::ArrayOfTables(tables) => {
                for inner in tables.iter() {
                    highest = highest.max(max_position(inner));
                }
            }
            _ => {}
        }
    }
    highest
}

/// A table with nothing but tables under it prints no header of its own.
fn is_hidden(table: &Table) -> bool {
    table.is_implicit() && !table.iter().any(|(_, item)| item.is_value())
}

/// Put `prefix` in front of the first header that a table prints.
fn set_header_prefix(table: &mut Table, prefix: &str) -> bool {
    if !is_hidden(table) {
        table.decor_mut().set_prefix(prefix);
        return true;
    }
    for (_, item) in table.iter_mut() {
        match item {
            Item::Table(inner) => {
                if set_header_prefix(inner, prefix) {
                    return true;
                }
            }
            Item::ArrayOfTables(tables) => {
                if let Some(first) = tables.iter_mut().next() {
                    first.decor_mut().set_prefix(prefix);
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

fn set_item_prefix(item: &mut Item, prefix: &str) {
    match item {
        Item::Table(table) => {
            set_header_prefix(table, prefix);
        }
        Item::ArrayOfTables(tables) => {
            if let Some(first) = tables.iter_mut().next() {
                first.decor_mut().set_prefix(prefix);
            }
        }
        _ => {}
    }
}

fn prefix_of(table: &Table) -> String {
    table
        .decor()
        .prefix()
        .and_then(|raw| raw.as_str())
        .unwrap_or("")
        .to_owned()
}

/// Does the text end with an empty line?
fn ends_with_blank_line(text: &str) -> bool {
    let mut lines = text.rsplit('\n');
    match (lines.next(), lines.next()) {
        (Some(""), Some(previous)) => previous.trim_matches([' ', '\t', '\r']).is_empty(),
        _ => false,
    }
}

/// The text with an empty line at its end, unless it has one already.
fn with_blank_line(text: &str) -> String {
    if ends_with_blank_line(text) {
        text.to_owned()
    } else {
        format!("{text}\n")
    }
}

/// Split whole lines into the lines that say something and the empty lines at their end.
fn split_blank_tail(lines: &str) -> (&str, &str) {
    let mut keep = lines.len();
    while keep > 0 {
        let body = &lines[..keep - 1];
        let start = body.rfind('\n').map_or(0, |at| at + 1);
        if body[start..].trim_matches([' ', '\t', '\r']).is_empty() {
            keep = start;
        } else {
            break;
        }
    }
    lines.split_at(keep)
}

/// Split the text in front of a header into whole lines and the spaces on the header's own line.
fn split_header_line(prefix: &str) -> (&str, &str) {
    prefix.split_at(prefix.rfind('\n').map_or(0, |at| at + 1))
}

/// One step down from a table into a table under it.
#[derive(Clone, PartialEq)]
enum Step {
    Key(String),
    Element(String, usize),
}

impl Step {
    fn key(&self) -> &str {
        match self {
            Step::Key(key) | Step::Element(key, _) => key,
        }
    }
}

type Path = Vec<Step>;

fn table_at<'a>(table: &'a Table, path: &[Step]) -> Option<&'a Table> {
    let Some((step, rest)) = path.split_first() else {
        return Some(table);
    };
    let inner = match (step, table.get(step.key())?) {
        (Step::Key(_), Item::Table(inner)) => inner,
        (Step::Element(_, index), Item::ArrayOfTables(tables)) => tables.get(*index)?,
        _ => return None,
    };
    table_at(inner, rest)
}

fn table_at_mut<'a>(table: &'a mut Table, path: &[Step]) -> Option<&'a mut Table> {
    let Some((step, rest)) = path.split_first() else {
        return Some(table);
    };
    let inner = match (step, table.get_mut(step.key())?) {
        (Step::Key(_), Item::Table(inner)) => inner,
        (Step::Element(_, index), Item::ArrayOfTables(tables)) => tables.get_mut(*index)?,
        _ => return None,
    };
    table_at_mut(inner, rest)
}

/// A header that the file had when it was read.
struct Header {
    position: isize,
    path: Path,
}

fn collect_headers(table: &Table, path: &mut Path, found: &mut Vec<Header>) {
    for (key, item) in table.iter() {
        match item {
            Item::Table(inner) => {
                path.push(Step::Key(key.to_owned()));
                if let Some(position) = inner.position() {
                    found.push(Header {
                        position,
                        path: path.clone(),
                    });
                }
                collect_headers(inner, path, found);
                path.pop();
            }
            Item::ArrayOfTables(tables) => {
                for (index, inner) in tables.iter().enumerate() {
                    path.push(Step::Element(key.to_owned(), index));
                    if let Some(position) = inner.position() {
                        found.push(Header {
                            position,
                            path: path.clone(),
                        });
                    }
                    collect_headers(inner, path, found);
                    path.pop();
                }
            }
            _ => {}
        }
    }
}

/// The first header under `table` that the file did not have, in the order it was added.
fn first_new_header(table: &Table, path: &mut Path) -> Option<Path> {
    for (key, item) in table.iter() {
        let found = match item {
            Item::Table(inner) => {
                path.push(Step::Key(key.to_owned()));
                let found = new_header_in(inner, path);
                path.pop();
                found
            }
            Item::ArrayOfTables(tables) => {
                let mut found = None;
                for (index, inner) in tables.iter().enumerate() {
                    path.push(Step::Element(key.to_owned(), index));
                    found = new_header_in(inner, path);
                    path.pop();
                    if found.is_some() {
                        break;
                    }
                }
                found
            }
            _ => None,
        };
        if found.is_some() {
            return found;
        }
    }
    None
}

fn new_header_in(table: &Table, path: &mut Path) -> Option<Path> {
    if table.position().is_none() && !is_hidden(table) {
        Some(path.clone())
    } else {
        first_new_header(table, path)
    }
}

fn vanished() -> ConfigError {
    content_error("a table that was just read is gone")
}

enum Update {
    Add,
    Descend,
    Keep,
    Replace,
}

/// How a key comes into a table. A key that replaces another of a different kind goes through
/// the plain append of tomlkit, which copies no indent from the table.
enum Origin {
    New,
    Replaces {
        /// The comment lines that stood in front of the old item.
        leading: String,
        /// The old item was the first table under its table.
        first_table: bool,
    },
}

impl Origin {
    fn parts(&self) -> (&str, bool, bool) {
        match self {
            Origin::New => ("", false, false),
            Origin::Replaces {
                leading,
                first_table,
            } => (leading, true, *first_table),
        }
    }
}

/// A document under edit. It follows the places where tomlkit puts what it adds, and where it
/// leaves the end of a file alone.
struct Edit {
    doc: DocumentMut,
    /// The text has no newline after its last line, and tomlkit does not add one.
    unfinished: bool,
    /// Something was written after the last line of the text.
    at_end: bool,
    /// Tables that lost a key. tomlkit leaves an empty slot where it was, so their body is never
    /// empty again.
    cleared: Vec<Path>,
    /// Tables that lost the first table under them. tomlkit leaves an empty slot in front of the
    /// next table, and a key that is added later lands in front of the slot, so that the next
    /// table does not get an empty line.
    slots: Vec<Path>,
    /// Tables that lost their last table while another table stayed. tomlkit leaves the empty
    /// slot below the tables that stay, and Python writes a key that it adds later into that
    /// slot, which is below the last table and inside it. Such a file reads back with the key
    /// in the wrong place.
    trailing_slots: Vec<Path>,
    /// The empty line that belongs to the first table written under a table, after the lines
    /// that tomlkit keeps in the table in front of its tables. A table that is written later
    /// goes in front of the first one and below those lines, and the empty line stays with the
    /// table it belongs to.
    own: Vec<(Path, String)>,
    /// Headers that tomlkit writes without a line break, because a table took the empty trail
    /// of the array of tables that it replaced. The last of them ends the file without one.
    bare: Vec<String>,
    /// A key went where the file would read it as a key of another table. Python notices when it
    /// reads the text back, and writes the file again from the data.
    misplaced: bool,
    /// A new key goes where plain `table[key] = value` of tomlkit puts it in every table, which
    /// is below the comments that follow the last key. The save of the config puts it above
    /// them, so that they stay with the next header. Only the migration of an old file
    /// assigns plainly.
    plain_assignment: bool,
}

impl Edit {
    fn new(doc: DocumentMut, original: &str) -> Self {
        Self {
            doc,
            unfinished: !original.ends_with('\n'),
            at_end: false,
            cleared: Vec::new(),
            slots: Vec::new(),
            trailing_slots: Vec::new(),
            own: Vec::new(),
            bare: Vec::new(),
            misplaced: false,
            plain_assignment: false,
        }
    }

    fn text(&self) -> String {
        let mut text = self.doc.to_string();
        if self.unfinished && !self.at_end && text.ends_with('\n') {
            text.pop();
        }
        if self
            .bare
            .iter()
            .any(|header| text.ends_with(&format!("{header}\n")))
        {
            text.pop();
        }
        text
    }

    fn headers(&self) -> Vec<Header> {
        let mut found = Vec::new();
        collect_headers(self.doc.as_table(), &mut Vec::new(), &mut found);
        found.sort_by_key(|header| header.position);
        found
    }

    /// The first header the file prints after the table at `path` and everything under it.
    fn header_after(&self, path: &[Step]) -> Option<Path> {
        let all = self.headers();
        let own = table_at(self.doc.as_table(), path).and_then(Table::position);
        let end = all
            .iter()
            .filter(|header| header.path.starts_with(path))
            .map(|header| header.position)
            .chain(own)
            .max()?;
        let next = all
            .into_iter()
            .find(|header| header.position > end)
            .map(|header| header.path)?;
        let shared = next.iter().zip(path).take_while(|(a, b)| a == b).count();
        Some(self.printed_first(next, shared + 1))
    }

    /// A table that took a plain value after the file was read, and has no header of its own in
    /// the file. It prints one, in front of its first table.
    fn is_revealed(&self, path: &[Step]) -> bool {
        table_at(self.doc.as_table(), path).is_some_and(|table| {
            table.is_implicit()
                && table.position().is_none()
                && table.iter().any(|(_, item)| item.is_value())
        })
    }

    /// The header that comes first of `header` and the tables above it that print one now, going
    /// no higher than the tables with `floor` steps in their path.
    fn printed_first(&self, header: Path, floor: usize) -> Path {
        (floor..header.len())
            .map(|len| header[..len].to_vec())
            .find(|ancestor| self.is_revealed(ancestor))
            .unwrap_or(header)
    }

    /// The first header under the table at `path`. A header that was added in front of the
    /// first old one, by a table that replaced a value, comes first.
    fn first_header_below(&self, path: &[Step]) -> Option<Path> {
        let old = self
            .headers()
            .into_iter()
            .find(|header| header.path.len() > path.len() && header.path.starts_with(path))
            .map(|header| header.path);
        let table = table_at(self.doc.as_table(), path)?;
        let new = first_new_header(table, &mut path.to_vec());
        let first = match (old, new) {
            (Some(old), Some(new)) => {
                let order = |found: &Path| {
                    table
                        .iter()
                        .position(|(name, _)| name == found[path.len()].key())
                };
                if order(&new) < order(&old) {
                    Some(new)
                } else {
                    Some(old)
                }
            }
            (old, new) => old.or(new),
        };
        first.map(|header| self.printed_first(header, path.len() + 1))
    }

    /// A table with nothing but tables under it prints no header. It prints one when a plain
    /// value comes into it. The empty lines and comments in front of its first table were never
    /// part of it, they are items of the table before it, so they end up in front of the new
    /// header and not between it and its first table.
    fn reveal(&mut self, path: &[Step]) {
        if path.is_empty() {
            return;
        }
        let Some(table) = table_at(self.doc.as_table(), path) else {
            return;
        };
        if !is_hidden(table) {
            return;
        }
        let Some(first) = self.first_header_below(path) else {
            return;
        };
        let Some(inner) = table_at_mut(self.doc.as_table_mut(), &first) else {
            return;
        };
        let old = prefix_of(inner);
        let (lines, indent) = split_header_line(&old);
        let (lines, indent) = (lines.to_owned(), indent.to_owned());
        inner.decor_mut().set_prefix(indent);
        if let Some(table) = table_at_mut(self.doc.as_table_mut(), path) {
            let had = prefix_of(table);
            table.decor_mut().set_prefix(format!("{had}{lines}"));
        }
    }

    fn own_in(&self, path: &[Step]) -> String {
        self.own
            .iter()
            .find(|(own, _)| own == path)
            .map(|(_, lines)| lines.clone())
            .unwrap_or_default()
    }

    fn set_own(&mut self, path: &[Step], lines: String) {
        match self.own.iter_mut().find(|(own, _)| own == path) {
            Some(entry) => entry.1 = lines,
            None => self.own.push((path.to_vec(), lines)),
        }
    }

    fn trailing(&self) -> String {
        self.doc.trailing().as_str().unwrap_or("").to_owned()
    }

    fn add(
        &mut self,
        path: &[Step],
        key: &str,
        value: &Value,
        origin: &Origin,
    ) -> Result<(), ConfigError> {
        if is_section(value) {
            self.add_section(path, key, value, origin)
        } else {
            self.add_value(path, key, value, origin)
        }
    }

    /// A value for a table that does not have the key. Python writes the key below the last key
    /// of the table, so the banner of the next section stays with its header. It leaves the key
    /// to tomlkit for the top of the file, for a table with tables under it and for an indented
    /// table. tomlkit writes the key in front of the first table, below the comments that stand
    /// there, and keeps an empty line before that table. With no table to write in front of, the
    /// key goes to the end of the table, below those comments. A key that replaces a table goes
    /// that way in every table, and gets no indent. When the old table was the first one, the
    /// slot it leaves takes the empty line that the next table would get.
    fn add_value(
        &mut self,
        path: &[Step],
        key: &str,
        value: &Value,
        origin: &Origin,
    ) -> Result<(), ConfigError> {
        let item = Item::Value(edit_value(value)?);
        self.reveal(path);
        let table = table_at(self.doc.as_table(), path).ok_or_else(vanished)?;
        let (leading, replaces, first_table) = origin.parts();
        if !replaces
            && !self.plain_assignment
            && !path.is_empty()
            && self.trailing_slots.iter().any(|slot| slot == path)
        {
            self.misplaced = true;
        }
        let spaces = if replaces {
            String::new()
        } else {
            header_spaces(table)
        };
        let child = self.first_header_below(path);
        let head = if self.plain_assignment
            || replaces
            || path.is_empty()
            || !spaces.is_empty()
            || child.is_some()
        {
            let before_table = !first_table
                && !self.slots.iter().any(|slot| slot == path)
                && child
                    .as_ref()
                    .and_then(|below| below.get(path.len()))
                    .is_some_and(|step| matches!(step, Step::Key(_)));
            self.take_banner(path, before_table)
        } else {
            let last = self.header_after(path).is_none() && self.trailing().is_empty();
            self.at_end |= last;
            String::new()
        };
        let key = edit_key(key, &format!("{leading}{head}{spaces}"))?;
        let table = table_at_mut(self.doc.as_table_mut(), path).ok_or_else(vanished)?;
        table.insert_formatted(&key, item);
        Ok(())
    }

    /// Take the comments that follow the last key of the table at `path` out of the text in
    /// front of the next header, so that a key can be written below them. The empty lines at their
    /// end stay in front of the header. That header is the first table under this one when there
    /// is one, and then an empty line is kept before it. An array of tables gets no such line.
    fn take_banner(&mut self, path: &[Step], before_table: bool) -> String {
        let anchor = self
            .first_header_below(path)
            .or_else(|| self.header_after(path));
        if let Some(anchor) = anchor
            && let Some(table) = table_at_mut(self.doc.as_table_mut(), &anchor)
        {
            let old = prefix_of(table);
            let (lines, indent) = split_header_line(&old);
            let (head, tail) = split_blank_tail(lines);
            let blank = if tail.is_empty() && before_table {
                "\n"
            } else {
                tail
            };
            let head = head.to_owned();
            table.decor_mut().set_prefix(format!("{blank}{indent}"));
            return head;
        }
        let trailing = self.trailing();
        let (head, tail) = if trailing.is_empty() || trailing.ends_with('\n') {
            let (head, tail) = split_blank_tail(&trailing);
            (head.to_owned(), tail.to_owned())
        } else {
            (format!("{trailing}\n"), String::new())
        };
        self.doc.set_trailing(tail);
        self.at_end = true;
        head
    }

    /// A table or an array of tables for a table that does not have the key. tomlkit writes it
    /// at the end of that table, below the empty lines and comments that follow the last key.
    /// Those comments are the banner of the next section, and they end up above the new one.
    fn add_section(
        &mut self,
        path: &[Step],
        key: &str,
        value: &Value,
        origin: &Origin,
    ) -> Result<(), ConfigError> {
        let mut item = fresh::section_item(value)?;
        let parent = table_at(self.doc.as_table(), path).ok_or_else(vanished)?;
        let bare = parent.is_empty() && !self.cleared.iter().any(|cleared| cleared == path);
        let (leading, replaces, _) = origin.parts();
        if replaces && let Some(first) = self.first_header_below(path) {
            return self.add_section_before(path, key, item, &first);
        }
        let spaces = if replaces {
            String::new()
        } else {
            header_spaces(parent)
        };
        let first_under = self.first_header_below(path).is_none();
        let (lead, lines_held) = if let Some(next) = self.header_after(path) {
            let table = table_at_mut(self.doc.as_table_mut(), &next).ok_or_else(vanished)?;
            let old = prefix_of(table);
            let (lines, indent) = split_header_line(&old);
            let lead = if bare && lines.is_empty() {
                String::new()
            } else {
                with_blank_line(lines)
            };
            let held = lines.to_owned();
            table.decor_mut().set_prefix(indent);
            (lead, held)
        } else {
            let trailing = self.trailing();
            self.doc.set_trailing("");
            let lead = if trailing.is_empty() && (bare || (self.unfinished && !self.at_end)) {
                String::new()
            } else {
                with_blank_line(&trailing)
            };
            self.at_end = true;
            (lead, trailing)
        };
        let own = format!(
            "{}{leading}{}",
            lead.strip_prefix(lines_held.as_str()).unwrap_or(&lead),
            if matches!(item, Item::Table(_)) {
                &spaces
            } else {
                ""
            }
        );
        if first_under {
            self.set_own(path, own);
        }
        if path.is_empty() {
            let mut next = max_position(self.doc.as_table()) + 1;
            match &mut item {
                Item::Table(table) => table.set_position(Some(next)),
                Item::ArrayOfTables(tables) => {
                    for table in tables.iter_mut() {
                        table.set_position(Some(next));
                        next += 1;
                    }
                }
                _ => {}
            }
        }
        let indent = if matches!(item, Item::Table(_)) {
            spaces
        } else {
            String::new()
        };
        set_item_prefix(&mut item, &format!("{lead}{leading}{indent}"));
        let table = table_at_mut(self.doc.as_table_mut(), path).ok_or_else(vanished)?;
        table.insert_formatted(&edit_key(key, "")?, item);
        Ok(())
    }

    /// A table or an array of tables that replaces a plain value goes in front of the first
    /// table under the section, and not at its end. The empty lines and comments in front of
    /// a table that the file had were items of the section, so they stay in front of the new
    /// table. The empty line that a table written in this run has in front of it is its own, and
    /// stays with it. A table, unlike an array of tables, gets an empty line after it, as
    /// tomlkit adds one whenever the table is not the last item.
    fn add_section_before(
        &mut self,
        path: &[Step],
        key: &str,
        mut item: Item,
        first: &Path,
    ) -> Result<(), ConfigError> {
        let own = self.own_in(path);
        let anchor = table_at_mut(self.doc.as_table_mut(), first).ok_or_else(vanished)?;
        let old = prefix_of(anchor);
        let (before_new, behind) = if anchor.position().is_some() {
            let (lines, indent) = split_header_line(&old);
            (lines.to_owned(), indent.to_owned())
        } else if let Some(held) = old.strip_suffix(own.as_str()) {
            (held.to_owned(), own)
        } else {
            (String::new(), old)
        };
        let behind = if matches!(item, Item::Table(_)) {
            format!("\n{behind}")
        } else {
            behind
        };
        anchor.decor_mut().set_prefix(behind);
        set_item_prefix(&mut item, &before_new);
        self.set_own(path, String::new());
        let parent = table_at_mut(self.doc.as_table_mut(), path).ok_or_else(vanished)?;
        let later: Vec<String> = parent
            .iter()
            .filter(|(_, item)| match item {
                Item::Table(table) => !table.is_dotted(),
                Item::ArrayOfTables(_) => true,
                _ => false,
            })
            .map(|(name, _)| name.to_owned())
            .collect();
        let moved: Vec<(Key, Item)> = later
            .iter()
            .filter_map(|name| parent.remove_entry(name))
            .collect();
        parent.insert_formatted(&edit_key(key, "")?, item);
        for (name, section) in moved {
            parent.insert_formatted(&name, section);
        }
        Ok(())
    }

    /// `table[key] = value` for a key that the table has. A value of the same kind keeps the
    /// comment and the spacing around the old one. Another kind goes where a new key goes and
    /// takes the comments in front of the old item along.
    fn replace_key(&mut self, path: &[Step], key: &str, value: &Value) -> Result<(), ConfigError> {
        let mut new = new_item(value)?;
        let table = table_at(self.doc.as_table(), path).ok_or_else(vanished)?;
        let Some(old) = table.get(key) else {
            return self.add(path, key, value, &Origin::New);
        };
        if is_section_item(old) && !is_section_item(&new) {
            self.reveal(path);
        }
        let table = table_at(self.doc.as_table(), path).ok_or_else(vanished)?;
        let old = table.get(key).ok_or_else(vanished)?;
        if is_section_item(old) != is_section_item(&new) {
            let first_table = is_section_item(old)
                && self
                    .first_header_below(path)
                    .as_ref()
                    .and_then(|below| below.get(path.len()))
                    .is_some_and(|step| step.key() == key);
            let leading = leading_text(table, key);
            let stays = if is_section_item(old) {
                String::new()
            } else {
                lines_before_key(table, key)
            };
            let next_key = table
                .iter()
                .skip_while(|(name, _)| *name != key)
                .skip(1)
                .find(|(_, item)| item.is_value())
                .map(|(name, _)| name.to_owned());
            let owns_leading = first_table && (path.is_empty() || !is_hidden(table));
            let last_of_tables = is_section_item(old)
                && table
                    .iter()
                    .any(|(name, item)| name != key && is_section_item(item))
                && !table
                    .iter()
                    .skip_while(|(name, _)| *name != key)
                    .skip(1)
                    .any(|(_, item)| is_section_item(item));
            let gap = self.gap_after_item(path, key, old);
            let table = table_at_mut(self.doc.as_table_mut(), path).ok_or_else(vanished)?;
            table.remove(key);
            self.cleared.push(path.to_vec());
            if first_table {
                self.slots.push(path.to_vec());
            }
            if last_of_tables {
                self.trailing_slots.push(path.to_vec());
            }
            self.leave_lines(path, next_key.as_deref(), &stays);
            let leading = match gap {
                Some(next) => self.leave_section_gaps(&next, leading, owns_leading),
                None => leading,
            };
            return self.add(
                path,
                key,
                value,
                &Origin::Replaces {
                    leading,
                    first_table,
                },
            );
        }
        if let Some(literal) = keep_literal_quotes(old, value)? {
            new = Item::Value(literal);
        }
        let after_array = match (old, &new) {
            (Item::ArrayOfTables(_) | Item::Table(_), Item::ArrayOfTables(_))
            | (Item::ArrayOfTables(_), Item::Table(_)) => self.gap_after_item(path, key, old),
            _ => None,
        };
        // A table over an array of tables takes the empty trail of the array. Its header runs into
        // the next line, which tomlkit writes at once when anything follows. The empty table that
        // ends the file stays without it. A table with something in it is followed by an empty
        // line when a table comes after it in the same table.
        let mut blank_after = false;
        if let (Item::ArrayOfTables(_), Item::Table(inner)) = (old, &new) {
            if inner.is_empty() {
                let mut names: Vec<String> = path.iter().map(|step| key_text(step.key())).collect();
                names.push(key_text(key));
                self.bare.push(format!("[{}]", names.join(".")));
            } else {
                blank_after = table
                    .iter()
                    .skip_while(|(name, _)| *name != key)
                    .skip(1)
                    .any(|(_, item)| is_section_item(item));
            }
        }
        copy_decor(old, &mut new);
        let table = table_at_mut(self.doc.as_table_mut(), path).ok_or_else(vanished)?;
        if let Some(slot) = table.get_mut(key) {
            *slot = new;
        }
        if let Some(next) = after_array {
            self.drop_gap_after(next.clone());
            if blank_after && let Some(next) = next {
                self.blank_line_before(&next);
            }
        }
        Ok(())
    }

    /// An empty line in front of the header at `path`, above its indent.
    fn blank_line_before(&mut self, path: &[Step]) {
        if let Some(table) = table_at_mut(self.doc.as_table_mut(), path) {
            let old = prefix_of(table);
            table.decor_mut().set_prefix(format!("\n{old}"));
        }
    }

    /// Comment lines of a key that went stay where they were. They end up in front of the next
    /// plain key of the table, or with no such key in front of the next header, or at the end
    /// of the file.
    fn leave_lines(&mut self, path: &[Step], next_key: Option<&str>, lines: &str) {
        if lines.is_empty() {
            return;
        }
        if let Some(name) = next_key
            && let Some(table) = table_at_mut(self.doc.as_table_mut(), path)
            && let Some(mut key) = table.key_mut(name)
        {
            let old = key
                .leaf_decor()
                .prefix()
                .and_then(|text| text.as_str())
                .unwrap_or("")
                .to_owned();
            key.leaf_decor_mut().set_prefix(format!("{lines}{old}"));
            return;
        }
        let anchor = self
            .first_header_below(path)
            .or_else(|| self.header_after(path));
        if let Some(anchor) = anchor
            && let Some(table) = table_at_mut(self.doc.as_table_mut(), &anchor)
        {
            let old = prefix_of(table);
            table.decor_mut().set_prefix(format!("{lines}{old}"));
            return;
        }
        let trailing = self.trailing();
        self.doc.set_trailing(format!("{lines}{trailing}"));
    }

    /// The header that follows a table or an array of tables of the table at `path`, found
    /// before the item goes. `None` when the item prints no header, so that there is no gap to
    /// drop. The inner `None` is for an item at the end of the file.
    fn gap_after_item(&self, path: &[Step], key: &str, item: &Item) -> Option<Option<Path>> {
        let mut last = path.to_vec();
        match item {
            Item::ArrayOfTables(tables) if !tables.is_empty() => {
                last.push(Step::Element(key.to_owned(), tables.len() - 1));
            }
            Item::Table(_) => last.push(Step::Key(key.to_owned())),
            _ => return None,
        }
        let prints_header = table_at(self.doc.as_table(), &last)
            .and_then(Table::position)
            .is_some()
            || self
                .headers()
                .iter()
                .any(|header| header.path.starts_with(&last));
        prints_header.then(|| self.header_after(&last))
    }

    /// What becomes of the empty lines and comments around a table that a plain value replaces.
    /// tomlkit keeps the lines in front of the first table of a section in that section, and a
    /// new key goes below the comments among them and above the empty lines at their end. The
    /// lines after the last key of the old table were part of it, so they go with it. Returns
    /// the lines that stay in front of the new key. The empty lines that follow it are put in
    /// front of the next header. Lines that belonged to the table before this one stay where
    /// they are, in front of the next header.
    fn leave_section_gaps(
        &mut self,
        next: &Option<Path>,
        lines: String,
        in_front_of_new_key: bool,
    ) -> String {
        self.drop_gap_after(next.clone());
        let (above, below) = if in_front_of_new_key {
            let (above, below) = split_blank_tail(&lines);
            (above.to_owned(), below.to_owned())
        } else {
            (String::new(), lines)
        };
        if !below.is_empty() {
            match next {
                Some(path) => {
                    if let Some(table) = table_at_mut(self.doc.as_table_mut(), path) {
                        let indent = prefix_of(table);
                        table.decor_mut().set_prefix(format!("{below}{indent}"));
                    }
                }
                None => self.doc.set_trailing(below),
            }
        }
        above
    }

    /// tomlkit builds the replacement of an array of tables anew. The empty lines and comments
    /// that stood between the old last table and the next header were part of that table, so
    /// they go with it. Only the indent of the header stays. With no header after it the
    /// comments at the end of the file go, and the file ends with a line break.
    fn drop_gap_after(&mut self, next: Option<Path>) {
        match next {
            Some(path) => {
                if let Some(table) = table_at_mut(self.doc.as_table_mut(), &path) {
                    let old = prefix_of(table);
                    let (_, indent) = split_header_line(&old);
                    table.decor_mut().set_prefix(indent.to_owned());
                }
            }
            None => {
                self.doc.set_trailing("");
                self.at_end = true;
            }
        }
    }

    /// `_update_toml_table`: change what changed and add what is new. The top of the file has
    /// no skip for a value that did not change, as in `_save_toml_with_comments`.
    fn update_table(
        &mut self,
        path: &mut Path,
        values: &Map<String, Value>,
    ) -> Result<(), ConfigError> {
        for (key, value) in values {
            let table = table_at(self.doc.as_table(), path).ok_or_else(vanished)?;
            let update = match (table.get(key), value) {
                (None, _) => Update::Add,
                (Some(Item::Table(_)), Value::Object(_)) => Update::Descend,
                (Some(existing), _) if !path.is_empty() && file_already_says(existing, value) => {
                    Update::Keep
                }
                (Some(_), _) => Update::Replace,
            };
            match (update, value) {
                (Update::Add, _) => self.add(path, key, value, &Origin::New)?,
                (Update::Descend, Value::Object(map)) => {
                    path.push(Step::Key(key.clone()));
                    let done = self.update_table(path, map);
                    path.pop();
                    done?;
                }
                (Update::Replace, _) => self.replace_key(path, key, value)?,
                _ => {}
            }
        }
        Ok(())
    }
}

/// Check what was written: it must read back with this change in it and the other top-level keys
/// as they were. Otherwise write the merged data fresh, or give up when even that does not read
/// back the same. `_toml_as_intended`.
pub fn toml_as_intended(
    text: &str,
    original: &str,
    updates: &Map<String, Value>,
) -> Result<String, ConfigError> {
    let before = parse_toml(original)?;
    let problem = match parse_toml(text) {
        Err(error) => format!("the text that was written does not parse: {error}"),
        Ok(after) => {
            let after_value = Value::Object(after.clone());
            let wanted = Value::Object(updates.clone());
            let kept = before
                .iter()
                .filter(|(key, _)| !updates.contains_key(*key))
                .all(|(key, old)| after.get(key).is_some_and(|now| same_toml_data(now, old)));
            if contains_toml_data(&after_value, &wanted) && kept {
                return Ok(text.to_owned());
            }
            "what was read back differs from what was to be written".to_owned()
        }
    };
    written_fresh(before, updates, &problem)
}

/// Write the data of the file with the updates laid over it, as a new file.
fn written_fresh(
    before: Map<String, Value>,
    updates: &Map<String, Value>,
    problem: &str,
) -> Result<String, ConfigError> {
    tracing::warn!(
        "keeping the layout would change what the config means ({problem}); \
         writing the whole file again, settings unchanged, comments and layout not kept"
    );
    let expected = merged_toml_data(&Value::Object(before), &Value::Object(updates.clone()));
    let Value::Object(expected_map) = &expected else {
        return Err(content_error("the config is not a table"));
    };
    let rebuilt = dump_toml(expected_map)?;
    if !same_toml_data(&Value::Object(parse_toml(&rebuilt)?), &expected) {
        return Err(content_error(
            "the config cannot be written as TOML that reads back the same; not written",
        ));
    }
    Ok(rebuilt)
}

/// Write `config` into `original`, keeping its comments and layout. `network_security` is not
/// written here, it has its own save. With no original text the file is written fresh.
/// `_save_toml_with_comments`.
pub fn save_toml_with_comments(
    original: Option<&str>,
    config: &Map<String, Value>,
) -> Result<String, ConfigError> {
    let to_save: Map<String, Value> = config
        .iter()
        .filter(|(key, _)| key.as_str() != NETWORK_SECURITY)
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    let Some(original) = original.filter(|text| !text.is_empty()) else {
        return dump_toml(&to_save);
    };
    let mut edit = Edit::new(parse_document(original)?, original);
    edit.update_table(&mut Vec::new(), &to_save)?;
    finished(&edit, original, &to_save)
}

/// The text of the edit, checked. A key that went to the wrong table fails the check, as it does
/// in Python, where the text with the key in it reads back wrong.
fn finished(
    edit: &Edit,
    original: &str,
    updates: &Map<String, Value>,
) -> Result<String, ConfigError> {
    if edit.misplaced {
        return written_fresh(
            parse_toml(original)?,
            updates,
            "what was read back differs from what was to be written",
        );
    }
    toml_as_intended(&edit.text(), original, updates)
}

/// Write `network_security` into `original`, and nothing else. Returns an empty string when
/// there is no original text to keep. `_save_network_security_toml`.
pub fn save_network_security_toml(
    original: Option<&str>,
    ns_config: &Map<String, Value>,
) -> Result<String, ConfigError> {
    let Some(original) = original.filter(|text| !text.is_empty()) else {
        tracing::warn!("no original content, cannot save network_security and keep the layout");
        return Ok(String::new());
    };
    let mut edit = Edit::new(parse_document(original)?, original);
    let updates = Map::from_iter([(
        NETWORK_SECURITY.to_owned(),
        Value::Object(ns_config.clone()),
    )]);
    edit.update_table(&mut Vec::new(), &updates)?;
    finished(&edit, original, &updates)
}

/// Lay the data of an old JSON config over the template, the way `_migrate_jsonc_to_toml` does:
/// a section the template has gets each of its keys set one by one, a key or section that the
/// template lacks is added, and a value for a name that the template has as something else is
/// left out. Plain tomlkit assignments, so a new key goes below the comments at the end of its
/// table. A `null` anywhere is an error, as it is in tomlkit.
pub fn overlay_on_template(
    template: &str,
    data: &Map<String, Value>,
) -> Result<String, ConfigError> {
    let mut edit = Edit::new(parse_document(template)?, template);
    edit.plain_assignment = true;
    for (name, value) in data {
        let present = edit.doc.as_table().get(name).map(Item::is_table);
        match (present, value) {
            (Some(true), Value::Object(values)) => {
                let path = vec![Step::Key(name.clone())];
                for (key, inner) in values {
                    edit.replace_key(&path, key, inner)?;
                }
            }
            (Some(_), _) => {}
            (None, _) => edit.add(&[], name, value, &Origin::New)?,
        }
    }
    Ok(edit.text())
}
