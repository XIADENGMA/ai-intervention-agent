//! The part of pydantic that the checks of a request need.
//!
//! The Python SDK validates the params of each request of the 2026-07-28 era against wire
//! models, and a client reads the text of the failure. A model here is a list of fields with
//! types, and [`validate`] walks a JSON value through it the way pydantic does in lax mode:
//! the errors come in field order, a union reports the errors of every arm under the name of
//! the arm, and a missing field shows the object that lacked it.

use serde_json::Value;

use crate::mcp::pyerror::{ErrorType, LineError, check_lax_bool, check_lax_int};

/// The type of a field.
#[derive(Debug, Clone, Copy)]
pub enum Schema {
    /// `str`. Lax mode takes no other type.
    Text,
    /// `int`, with the lax rules for strings, floats and booleans.
    Integer,
    /// `bool`, with the lax rules.
    Flag,
    /// `float`. A number, a numeric string or a boolean.
    Number,
    /// Any JSON value.
    Any,
    /// `Literal[...]`. The names come in the order that pydantic prints them.
    Literal(&'static [&'static str]),
    /// `X | None`.
    Nullable(&'static Schema),
    /// `list[X]`.
    List(&'static Schema),
    /// `dict[str, X]`.
    Dict(&'static Schema),
    Model(&'static Model),
    /// `A | B | ...`. The arms are tried in order and none may fit for the value to fail.
    Union(&'static [Arm]),
}

/// One arm of a union and the name that its errors carry.
#[derive(Debug, Clone, Copy)]
pub struct Arm {
    pub name: &'static str,
    pub schema: Schema,
}

/// A pydantic model. Keys that are no field are ignored, and a field is found by its wire name
/// only, which is what the SDK asks for.
#[derive(Debug)]
pub struct Model {
    /// The class name, which a value that is no object puts into its message.
    pub name: &'static str,
    /// In the order that pydantic checks them.
    pub fields: &'static [Field],
}

#[derive(Debug, Clone, Copy)]
pub struct Field {
    pub key: &'static str,
    pub schema: Schema,
    pub required: bool,
}

impl Field {
    pub const fn required(key: &'static str, schema: Schema) -> Self {
        Self {
            key,
            schema,
            required: true,
        }
    }

    pub const fn optional(key: &'static str, schema: Schema) -> Self {
        Self {
            key,
            schema,
            required: false,
        }
    }
}

/// Check `value` against `schema` and add the failures to `errors`. `at` is the location of
/// the value.
pub fn validate(schema: &Schema, value: &Value, at: &mut Vec<String>, errors: &mut Vec<LineError>) {
    match schema {
        Schema::Any => {}
        Schema::Text => {
            if !value.is_string() {
                fail(errors, at, ErrorType::StringType, value);
            }
        }
        Schema::Integer => {
            if let Err(error) = check_lax_int(value) {
                fail(errors, at, error, value);
            }
        }
        Schema::Flag => {
            if let Err(error) = check_lax_bool(value) {
                fail(errors, at, error, value);
            }
        }
        Schema::Number => {
            if let Some(error) = check_lax_float(value) {
                fail(errors, at, error, value);
            }
        }
        Schema::Literal(names) => {
            let fits = value.as_str().is_some_and(|text| names.contains(&text));
            if !fits {
                fail(errors, at, ErrorType::Literal(names), value);
            }
        }
        Schema::Nullable(inner) => {
            if !value.is_null() {
                validate(inner, value, at, errors);
            }
        }
        Schema::List(item) => match value {
            Value::Array(items) => {
                for (index, element) in items.iter().enumerate() {
                    at.push(index.to_string());
                    validate(item, element, at, errors);
                    at.pop();
                }
            }
            _ => fail(errors, at, ErrorType::ListType, value),
        },
        Schema::Dict(item) => match value {
            Value::Object(entries) => {
                for (key, element) in entries {
                    at.push(key.clone());
                    validate(item, element, at, errors);
                    at.pop();
                }
            }
            _ => fail(errors, at, ErrorType::DictType, value),
        },
        Schema::Model(model) => validate_model(model, value, at, errors),
        Schema::Union(arms) => validate_union(arms, value, at, errors),
    }
}

fn validate_model(model: &Model, value: &Value, at: &mut Vec<String>, errors: &mut Vec<LineError>) {
    let Value::Object(entries) = value else {
        fail(errors, at, ErrorType::ModelType(model.name), value);
        return;
    };
    for field in model.fields {
        at.push(field.key.to_owned());
        match entries.get(field.key) {
            Some(found) => validate(&field.schema, found, at, errors),
            None if field.required => fail(errors, at, ErrorType::Missing, value),
            None => {}
        }
        at.pop();
    }
}

fn validate_union(arms: &[Arm], value: &Value, at: &mut Vec<String>, errors: &mut Vec<LineError>) {
    let mut failures = Vec::new();
    for arm in arms {
        let mut found = Vec::new();
        at.push(arm.name.to_owned());
        validate(&arm.schema, value, at, &mut found);
        at.pop();
        if found.is_empty() {
            return;
        }
        failures.append(&mut found);
    }
    errors.append(&mut failures);
}

fn fail(errors: &mut Vec<LineError>, at: &[String], error: ErrorType, input: &Value) {
    errors.push(LineError {
        location: at.to_vec(),
        error,
        input: input.clone(),
    });
}

/// The check that pydantic's lax mode applies to a `float` field: a number, a boolean, or a
/// string that reads as a number. Nothing else passes.
fn check_lax_float(value: &Value) -> Option<ErrorType> {
    match value {
        Value::Number(_) | Value::Bool(_) => None,
        Value::String(text) if reads_as_float(text) => None,
        Value::String(_) => Some(ErrorType::FloatParsing),
        _ => Some(ErrorType::FloatType),
    }
}

/// Whether pydantic reads `text` as a float. Spaces around it are fine. A single underscore may
/// sit between two digits, as in `1_000`. The words `inf`, `infinity` and `nan` count, in any
/// case and with a sign.
fn reads_as_float(text: &str) -> bool {
    let text = text.trim();
    let bytes = text.as_bytes();
    let separated = bytes.iter().enumerate().all(|(at, byte)| {
        *byte != b'_'
            || (at > 0
                && bytes.get(at + 1).is_some()
                && bytes[at - 1].is_ascii_digit()
                && bytes[at + 1].is_ascii_digit())
    });
    separated && text.replace('_', "").parse::<f64>().is_ok()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn outcome(schema: &Schema, value: Value) -> Vec<(String, &'static str)> {
        let mut errors = Vec::new();
        validate(schema, &value, &mut vec!["x".to_owned()], &mut errors);
        errors
            .into_iter()
            .map(|error| (error.location.join("."), error.error.code()))
            .collect()
    }

    #[test]
    fn a_float_is_read_from_numbers_booleans_and_numeric_strings() {
        for (value, code) in [
            (json!(5), None),
            (json!(5.5), None),
            (json!(true), None),
            (json!("1e3"), None),
            (json!(" 5 "), None),
            (json!("+5"), None),
            (json!(".5"), None),
            (json!("5."), None),
            (json!("-Infinity"), None),
            (json!("NaN"), None),
            (json!("1_000"), None),
            (json!("1_0.5"), None),
            (json!("1e1_0"), None),
            (json!("1__0"), Some("float_parsing")),
            (json!("_1"), Some("float_parsing")),
            (json!("1_"), Some("float_parsing")),
            (json!("0x10"), Some("float_parsing")),
            (json!(""), Some("float_parsing")),
            (json!("1,5"), Some("float_parsing")),
            (json!("infinit"), Some("float_parsing")),
            (json!(null), Some("float_type")),
            (json!([]), Some("float_type")),
            (json!({}), Some("float_type")),
        ] {
            let got = outcome(&Schema::Number, value.clone());
            let want: Vec<_> = code
                .map(|code| ("x".to_owned(), code))
                .into_iter()
                .collect();
            assert_eq!(got, want, "{value}");
        }
    }

    #[test]
    fn a_union_reports_every_arm_under_its_name_or_none_when_one_arm_fits() {
        const ARMS: [Arm; 2] = [
            Arm {
                name: "str",
                schema: Schema::Text,
            },
            Arm {
                name: "int",
                schema: Schema::Integer,
            },
        ];
        let union = Schema::Union(&ARMS);
        assert!(outcome(&union, json!("a")).is_empty());
        assert!(outcome(&union, json!(5)).is_empty());
        assert_eq!(
            outcome(&union, json!([])),
            [
                ("x.str".to_owned(), "string_type"),
                ("x.int".to_owned(), "int_type")
            ]
        );
    }

    #[test]
    fn a_model_reports_a_missing_field_with_the_object_that_lacks_it() {
        const FIELDS: [Field; 2] = [
            Field::required("a", Schema::Text),
            Field::optional("b", Schema::Nullable(&Schema::Integer)),
        ];
        const MODEL: Model = Model {
            name: "Thing",
            fields: &FIELDS,
        };
        let schema = Schema::Model(&MODEL);
        let mut errors = Vec::new();
        validate(&schema, &json!({"b": "x"}), &mut vec![], &mut errors);
        let shown: Vec<_> = errors
            .iter()
            .map(|error| {
                (
                    error.location.join("."),
                    error.error.code(),
                    error.input.clone(),
                )
            })
            .collect();
        assert_eq!(
            shown,
            [
                ("a".to_owned(), "missing", json!({"b": "x"})),
                ("b".to_owned(), "int_parsing", json!("x")),
            ]
        );
        assert_eq!(
            outcome(&schema, json!([])),
            [("x".to_owned(), "model_type")]
        );
        assert!(outcome(&schema, json!({"a": "t", "b": null, "extra": 1})).is_empty());
    }

    #[test]
    fn a_list_and_a_dict_name_the_position_of_each_failure() {
        let list = Schema::List(&Schema::Text);
        assert_eq!(
            outcome(&list, json!(["a", 1, null])),
            [
                ("x.1".to_owned(), "string_type"),
                ("x.2".to_owned(), "string_type")
            ]
        );
        assert_eq!(outcome(&list, json!("a")), [("x".to_owned(), "list_type")]);
        let dict = Schema::Dict(&Schema::Text);
        assert_eq!(
            outcome(&dict, json!({"k": 1, "j": "v"})),
            [("x.k".to_owned(), "string_type")]
        );
        assert_eq!(outcome(&dict, json!([])), [("x".to_owned(), "dict_type")]);
    }
}
