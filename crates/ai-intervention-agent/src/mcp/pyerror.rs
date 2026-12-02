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
    UnexpectedKeywordArgument,
    Missing,
    /// A model field that got something other than a dictionary. The name is the model.
    ModelType(&'static str),
    /// A log level that is none of the eight names.
    LogLevel,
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
            Self::UnexpectedKeywordArgument => "unexpected_keyword_argument",
            Self::Missing => "missing",
            Self::ModelType(_) => "model_type",
            Self::LogLevel => "literal_error",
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
        })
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
        text.push_str(&format!(
            "\n{}\n  {} [type={code}, input_value={}, input_type={}]\n    For further information visit https://errors.pydantic.dev/{PYDANTIC_DOCS_VERSION}/v/{code}",
            error.location.join("."),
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
