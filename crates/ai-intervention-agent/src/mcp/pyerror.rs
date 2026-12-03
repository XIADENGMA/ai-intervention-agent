//! The text of a pydantic `ValidationError`.
//!
//! FastMCP checks tool arguments with pydantic, and the Python SDK checks the shape of a
//! request with it. A client reads the text of a failure, so the port prints it the same way:
//! a header with the number of errors, then for each error the location, the message, the
//! type, the input (cut to a fixed width) and a link to the pydantic page of the type.

use std::borrow::Cow;

use serde_json::Value;

use crate::config::pyrepr::{py_repr, py_type_name};

/// The version of pydantic whose error pages the links point at.
pub const PYDANTIC_DOCS_VERSION: &str = "2.14";

/// Longest `repr` of an input that pydantic prints in full.
const INPUT_REPR_MAX: usize = 50;

/// The kinds of error that the tool and request checks can produce.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorType {
    StringType,
    ListType,
    DictType,
    IntType,
    IntParsing,
    IntFromFloat,
    IntParsingSize,
    /// A boolean field that got a list, a dictionary, a fraction, or a number beyond 64 bits.
    BoolType,
    /// A boolean field that got a string, or a whole number, that no boolean is read from.
    BoolParsing,
    UnexpectedKeywordArgument,
    Missing,
    /// A model field that got something other than a dictionary. The name is the model.
    ModelType(&'static str),
    /// A log level that is none of the eight names.
    LogLevel,
    /// A `Literal` field that got a value outside its list. The texts come in the order that
    /// pydantic prints them.
    Literal(&'static [&'static str]),
    /// A `float` field that got something that is no number.
    FloatType,
    /// A `float` field that got a string that no number is read from.
    FloatParsing,
}

impl ErrorType {
    pub fn code(self) -> &'static str {
        match self {
            Self::StringType => "string_type",
            Self::ListType => "list_type",
            Self::DictType => "dict_type",
            Self::IntType => "int_type",
            Self::IntParsing => "int_parsing",
            Self::IntFromFloat => "int_from_float",
            Self::IntParsingSize => "int_parsing_size",
            Self::BoolType => "bool_type",
            Self::BoolParsing => "bool_parsing",
            Self::UnexpectedKeywordArgument => "unexpected_keyword_argument",
            Self::Missing => "missing",
            Self::ModelType(_) => "model_type",
            Self::LogLevel | Self::Literal(_) => "literal_error",
            Self::FloatType => "float_type",
            Self::FloatParsing => "float_parsing",
        }
    }

    pub fn message(self) -> Cow<'static, str> {
        Cow::Borrowed(match self {
            Self::StringType => "Input should be a valid string",
            Self::ListType => "Input should be a valid list",
            Self::DictType => "Input should be a valid dictionary",
            Self::IntType => "Input should be a valid integer",
            Self::IntParsing => {
                "Input should be a valid integer, unable to parse string as an integer"
            }
            Self::IntFromFloat => {
                "Input should be a valid integer, got a number with a fractional part"
            }
            Self::IntParsingSize => {
                "Unable to parse input string as an integer, exceeded maximum size"
            }
            Self::BoolType => "Input should be a valid boolean",
            Self::BoolParsing => "Input should be a valid boolean, unable to interpret input",
            Self::UnexpectedKeywordArgument => "Unexpected keyword argument",
            Self::Missing => "Field required",
            Self::ModelType(model) => {
                return Cow::Owned(format!(
                    "Input should be a valid dictionary or instance of {model}"
                ));
            }
            Self::LogLevel => {
                "Input should be 'alert', 'critical', 'debug', 'emergency', 'error', 'info', 'notice' or 'warning'"
            }
            Self::Literal(names) => return Cow::Owned(literal_message(names)),
            Self::FloatType => "Input should be a valid number",
            Self::FloatParsing => {
                "Input should be a valid number, unable to parse string as a number"
            }
        })
    }
}

/// "Input should be 'a'", "... 'a' or 'b'" and "... 'a', 'b' or 'c'".
fn literal_message(names: &[&str]) -> String {
    let quoted: Vec<String> = names.iter().map(|name| format!("'{name}'")).collect();
    match quoted.as_slice() {
        [] => "Input should be".to_owned(),
        [only] => format!("Input should be {only}"),
        [head @ .., last] => format!("Input should be {} or {last}", head.join(", ")),
    }
}

/// One item of a location as pydantic prints it: a text that holds a dot sits between backticks,
/// so that `a.b` cannot be taken for the two steps `a` and `b`.
fn location_item(item: &str) -> Cow<'_, str> {
    if item.contains('.') {
        Cow::Owned(format!("`{item}`"))
    } else {
        Cow::Borrowed(item)
    }
}

/// One failed check: where, what, and the input that failed.
#[derive(Debug, Clone, PartialEq)]
pub struct LineError {
    pub location: Vec<String>,
    pub error: ErrorType,
    pub input: Value,
}

/// `repr(value)`, cut to the width pydantic prints.
///
/// Past 50 bytes of UTF-8 the first 25 and the last 24 bytes remain, with `...` between them.
/// A cut inside a character moves to the nearest boundary that drops the character.
pub fn truncated_repr(value: &Value) -> String {
    let full = py_repr(value);
    if full.len() <= INPUT_REPR_MAX {
        return full;
    }
    let mut head_end = INPUT_REPR_MAX / 2;
    while !full.is_char_boundary(head_end) {
        head_end -= 1;
    }
    let mut tail_start = full.len() - (INPUT_REPR_MAX / 2 - 1);
    while !full.is_char_boundary(tail_start) {
        tail_start += 1;
    }
    format!("{}...{}", &full[..head_end], &full[tail_start..])
}

/// `str(ValidationError)` for the errors of one validation, with `title` as the name of the
/// model or call.
pub fn validation_error_text(title: &str, errors: &[LineError]) -> String {
    let count = errors.len();
    let mut text = format!(
        "{count} validation error{} for {title}",
        if count == 1 { "" } else { "s" }
    );
    for error in errors {
        let code = error.error.code();
        let location: Vec<Cow<'_, str>> = error
            .location
            .iter()
            .map(|item| location_item(item))
            .collect();
        text.push_str(&format!(
            "\n{}\n  {} [type={code}, input_value={}, input_type={}]\n    For further information visit https://errors.pydantic.dev/{PYDANTIC_DOCS_VERSION}/v/{code}",
            location.join("."),
            error.error.message(),
            truncated_repr(&error.input),
            py_type_name(&error.input),
        ));
    }
    text
}

/// The check that pydantic's lax mode applies to an `int` field.
///
/// A bool, an integer, a float without a fraction and a numeric string pass. The value
/// itself is not needed by this server.
pub fn check_lax_int(value: &Value) -> Result<(), ErrorType> {
    match value {
        Value::Bool(_) => Ok(()),
        Value::Number(number) if !number.is_f64() => Ok(()),
        Value::Number(number) => {
            let float = number.as_f64().unwrap_or(f64::NAN);
            if float.fract() != 0.0 {
                return Err(ErrorType::IntFromFloat);
            }
            // The range of a 64-bit integer. Beyond it pydantic reports the size.
            if !(-9_223_372_036_854_775_808.0..9_223_372_036_854_775_808.0).contains(&float) {
                return Err(ErrorType::IntParsingSize);
            }
            Ok(())
        }
        Value::String(text) => check_int_text(text),
        _ => Err(ErrorType::IntType),
    }
}

/// Most digits that pydantic parses in a numeric string.
const INT_DIGITS_MAX: usize = 4300;

fn check_int_text(text: &str) -> Result<(), ErrorType> {
    let text = text.trim();
    // Python refuses to read more than 4300 digits. pydantic reports that case as a size
    // error when the text starts with that many digits, after an optional minus sign.
    let body = text.strip_prefix('-').unwrap_or(text);
    if body.bytes().take_while(u8::is_ascii_digit).count() > INT_DIGITS_MAX {
        return Err(ErrorType::IntParsingSize);
    }
    if is_int_literal(text) {
        return Ok(());
    }
    if let Some((whole, zeros)) = text.split_once('.')
        && !zeros.is_empty()
        && zeros.bytes().all(|b| b == b'0')
        && is_int_literal(whole)
    {
        return Ok(());
    }
    Err(ErrorType::IntParsing)
}

/// An optional sign, then ASCII digits with single underscores between digits.
fn is_int_literal(text: &str) -> bool {
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    if digits.is_empty() || digits.starts_with('_') || digits.ends_with('_') {
        return false;
    }
    let mut count = 0;
    let mut previous_underscore = false;
    for byte in digits.bytes() {
        match byte {
            b'0'..=b'9' => {
                count += 1;
                previous_underscore = false;
            }
            b'_' if !previous_underscore => previous_underscore = true,
            _ => return false,
        }
    }
    count <= INT_DIGITS_MAX
}

/// The check that pydantic's lax mode applies to a `bool` field. A field that may also be null
/// is checked by the caller, which lets `null` pass.
///
/// A bool passes. So do the integers 0 and 1, the floats 0.0 and 1.0, and these strings in any
/// ASCII case: `0 f n no off false` and `1 t y on yes true`. Another whole number, and any other
/// string, is a `bool_parsing` error. A list, a dictionary, a fraction, and a number that does not
/// fit in 64 bits are a `bool_type` error. Python reads the text of a number beyond 64 bits as an
/// integer and this port reads it as a float. Both fail with the same type, and only the input
/// that the message prints differs.
pub fn check_lax_bool(value: &Value) -> Result<(), ErrorType> {
    match value {
        Value::Bool(_) => Ok(()),
        Value::String(text) => {
            let is = |names: &[&str]| names.iter().any(|name| text.eq_ignore_ascii_case(name));
            if is(&["0", "f", "n", "no", "off", "false"])
                || is(&["1", "t", "y", "on", "yes", "true"])
            {
                Ok(())
            } else {
                Err(ErrorType::BoolParsing)
            }
        }
        Value::Number(number) => {
            if let Some(whole) = number.as_i64() {
                return whole_as_bool(whole);
            }
            if number.is_u64() {
                return Err(ErrorType::BoolType);
            }
            let float = number.as_f64().unwrap_or(f64::NAN);
            // Both ends are excluded, and `i64::MAX as f64` is 2^63.
            const LIMIT: f64 = 9_223_372_036_854_775_808.0;
            if float.fract() == 0.0 && -LIMIT < float && float < LIMIT {
                // The cast is exact: the float is a whole number inside the range.
                return whole_as_bool(float as i64);
            }
            Err(ErrorType::BoolType)
        }
        _ => Err(ErrorType::BoolType),
    }
}

fn whole_as_bool(whole: i64) -> Result<(), ErrorType> {
    if whole == 0 || whole == 1 {
        Ok(())
    } else {
        Err(ErrorType::BoolParsing)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn printed_location(location: &[&str]) -> String {
        let text = validation_error_text(
            "T",
            &[LineError {
                location: location.iter().map(|item| (*item).to_owned()).collect(),
                error: ErrorType::Missing,
                input: json!({}),
            }],
        );
        text.lines().nth(1).unwrap_or_default().to_owned()
    }

    #[test]
    fn a_location_item_with_a_dot_sits_between_backticks() {
        for (location, printed) in [
            (vec!["a.b"], "`a.b`"),
            (vec!["params", "arguments", "a.b"], "params.arguments.`a.b`"),
            (
                vec!["io.modelcontextprotocol/x", "y"],
                "`io.modelcontextprotocol/x`.y",
            ),
            (vec!["a.", ".b", "."], "`a.`.`.b`.`.`"),
            (vec!["a b", "a/b", "a:b"], "a b.a/b.a:b"),
            (vec!["0", "x"], "0.x"),
            (vec![""], ""),
        ] {
            assert_eq!(printed_location(&location), printed, "{location:?}");
        }
    }

    #[test]
    fn a_literal_lists_its_texts_in_the_order_it_was_given() {
        for (names, message) in [
            (&["x"][..], "Input should be 'x'"),
            (&["light", "dark"][..], "Input should be 'light' or 'dark'"),
            (
                &["debug", "info", "notice"][..],
                "Input should be 'debug', 'info' or 'notice'",
            ),
            (
                &["a", "b", "c", "d"][..],
                "Input should be 'a', 'b', 'c' or 'd'",
            ),
        ] {
            assert_eq!(ErrorType::Literal(names).message(), message);
        }
        assert_eq!(ErrorType::Literal(&["x"]).code(), "literal_error");
    }

    #[test]
    fn a_boolean_is_read_the_way_pydantic_reads_it_in_lax_mode() {
        let fine = [
            json!(true),
            json!(false),
            json!(0),
            json!(1),
            json!(0.0),
            json!(1.0),
            json!(-0.0),
            json!("0"),
            json!("1"),
            json!("T"),
            json!("f"),
            json!("Y"),
            json!("n"),
            json!("YES"),
            json!("No"),
            json!("oN"),
            json!("OFF"),
            json!("tRuE"),
            json!("False"),
        ];
        for value in fine {
            assert_eq!(check_lax_bool(&value), Ok(()), "{value}");
        }
        let unreadable = [
            json!(2),
            json!(-1),
            json!(-9_223_372_036_854_775_808_i64),
            json!(2.0),
            json!(-1.0),
            json!(1e18),
            json!(9.223_372_036_854_774e18),
            json!(""),
            json!(" "),
            json!(" true"),
            json!("true "),
            json!("2"),
            json!("1.0"),
            json!("maybe"),
            json!("\u{ff54}\u{ff52}\u{ff55}\u{ff45}"),
        ];
        for value in unreadable {
            assert_eq!(
                check_lax_bool(&value),
                Err(ErrorType::BoolParsing),
                "{value}"
            );
        }
        let not_a_boolean = [
            json!(9_223_372_036_854_775_808_u64),
            json!(18_446_744_073_709_551_615_u64),
            json!(0.5),
            json!(-0.5),
            json!(1.000_000_000_000_000_2),
            json!(9.223_372_036_854_776e18),
            json!(-9.223_372_036_854_776e18),
            json!(1e20),
            json!(1.5e300),
            json!([]),
            json!([1]),
            json!({}),
            json!({"a": 1}),
        ];
        for value in not_a_boolean {
            assert_eq!(check_lax_bool(&value), Err(ErrorType::BoolType), "{value}");
        }
    }
}
