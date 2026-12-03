//! What the address of the page asks for: a task to open, or the Bark test toast.
//!
//! This is `getDeepLinkedTaskIdFromUrl` of `multi_task.js`. The old page knows three query
//! names for a task and no hash form. The page reads the query with the browser's own
//! `URLSearchParams` and passes the lookup in, so the decoding is the browser's and the choice
//! between the names is made here.

use crate::jscompat::{to_lower_case, trim, utf16_len};

/// The query names of a task id, in the order they are tried.
pub const TASK_PARAMS: [&str; 3] = ["task_id", "taskId", "tid"];

/// The query name that asks for the Bark test toast.
pub const TEST_PARAM: &str = "aiia_test";

/// The longest task id that a link may carry, in UTF-16 code units. A longer one is ignored.
pub const MAX_ID_UNITS: usize = 200;

/// What the address asks for.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Linked {
    /// The task to open. Empty when the address names none, or names one that is too long.
    pub task_id: String,
    /// The page was opened by the Bark test push. The page then thanks the reader with a toast,
    /// and opens no task.
    pub bark_test: bool,
}

/// `getDeepLinkedTaskIdFromUrl`. `search` is `location.search`, and `get` answers like
/// `URLSearchParams.get`: the first value of a name, or `None`. A page without a query asks for
/// nothing.
pub fn read(search: &str, get: &dyn Fn(&str) -> Option<String>) -> Linked {
    if search.is_empty() {
        return Linked::default();
    }
    from_params(get)
}

/// The same rule for a caller that holds the lookup and not the query string. The driver of the
/// live updates reads the address this way when it starts. A lookup that finds nothing asks for
/// nothing, as an empty query does.
pub fn from_params(get: &dyn Fn(&str) -> Option<String>) -> Linked {
    let test = to_lower_case(trim(&get(TEST_PARAM).unwrap_or_default()));
    if matches!(test.as_str(), "1" | "true" | "yes") {
        return Linked {
            task_id: String::new(),
            bark_test: true,
        };
    }
    // `a || b || c`: a name that is present and empty does not stop the search.
    let raw = TASK_PARAMS
        .iter()
        .filter_map(|name| get(name))
        .find(|value| !value.is_empty())
        .unwrap_or_default();
    let id = trim(&raw);
    Linked {
        task_id: if utf16_len(id) <= MAX_ID_UNITS {
            id.to_owned()
        } else {
            String::new()
        },
        bark_test: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |name| {
            pairs
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| (*value).to_owned())
        }
    }

    #[test]
    fn the_three_names_are_tried_in_order_and_an_empty_one_is_skipped() {
        let get = params(&[("task_id", ""), ("taskId", "b"), ("tid", "c")]);
        assert_eq!(read("?x", &get).task_id, "b");
        let get = params(&[("tid", "c")]);
        assert_eq!(read("?x", &get).task_id, "c");
    }

    #[test]
    fn the_test_flag_wins_over_a_task_and_opens_no_task() {
        let get = params(&[("aiia_test", " YES "), ("task_id", "a")]);
        assert_eq!(
            read("?x", &get),
            Linked {
                task_id: String::new(),
                bark_test: true
            }
        );
        let off = params(&[("aiia_test", "0"), ("task_id", "a")]);
        assert_eq!(read("?x", &off).task_id, "a");
    }

    #[test]
    fn a_long_id_is_ignored_by_utf16_length() {
        let exact = "a".repeat(MAX_ID_UNITS);
        let get = |name: &str| (name == "task_id").then(|| exact.clone());
        assert_eq!(read("?x", &get).task_id, exact);
        let over = "a".repeat(MAX_ID_UNITS + 1);
        let get = |name: &str| (name == "task_id").then(|| over.clone());
        assert_eq!(read("?x", &get).task_id, "");
        // 100 astral characters are 200 units, and 101 are 202.
        let pairs = "😀".repeat(100);
        let get = |name: &str| (name == "tid").then(|| pairs.clone());
        assert_eq!(read("?x", &get).task_id, pairs);
        let too_many = "😀".repeat(101);
        let get = |name: &str| (name == "tid").then(|| too_many.clone());
        assert_eq!(read("?x", &get).task_id, "");
    }

    #[test]
    fn no_query_asks_for_nothing() {
        let get = params(&[("task_id", "a"), ("aiia_test", "1")]);
        assert_eq!(read("", &get), Linked::default());
    }

    #[test]
    fn from_params_is_the_rule_of_read_without_the_query_string() {
        let sets: [&[(&str, &str)]; 5] = [
            &[],
            &[("task_id", "a")],
            &[("task_id", ""), ("tid", " c ")],
            &[("aiia_test", "True"), ("task_id", "a")],
            &[("aiia_test", "0"), ("taskId", "b")],
        ];
        for pairs in sets {
            let get = params(pairs);
            assert_eq!(from_params(&get), read("?x", &get), "{pairs:?}");
        }
    }
}
