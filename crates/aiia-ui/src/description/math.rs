//! When a message needs MathJax: `hasMathContent` and the decision of `loadMathJaxIfNeeded`
//! (`mathjax-loader.js:411`).
//!
//! The script keeps its state on `window` (`_mathJaxLoading`, `_mathJaxLoaded`,
//! `_mathJaxPendingElements`) and the page keeps that script, because the configuration of MathJax
//! has to exist before MathJax loads. This module only decides. The page reads the three flags,
//! asks [`plan`] what to do, and does the steps in order.

/// The `id` of the script element that loads MathJax.
pub const SCRIPT_ID: &str = "MathJax-script";
/// The address of the script. It is the one file of MathJax that the page serves.
pub const SCRIPT_URL: &str = "/static/js/tex-mml-chtml.js";
/// The class that keeps the typesetter that runs over the whole page away from an element that the
/// page typesets on its own.
pub const IGNORE_CLASS: &str = "tex2jax_ignore";
/// What the Markdown pass puts around each formula.
pub const FORMULA_SELECTOR: &str = ".tex2jax_process";
/// The console lines of the old script, word for word.
pub const LOADING_NOTICE: &str =
    "MathJax: math content detected, loading MathJax (~1.17MB)\u{2026}";
pub const LOADED_NOTICE: &str = "MathJax script loaded";
pub const FAILED_NOTICE: &str = "MathJax script load failed";

/// What the page knows about MathJax at the time of the call.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MathState {
    /// `window._mathJaxLoading`: the script has been asked for and has not failed.
    pub loading: bool,
    /// `window._mathJaxLoaded`: the script has loaded.
    pub loaded: bool,
    /// `window.MathJax && window.MathJax.typesetPromise` is there.
    pub typeset_ready: bool,
}

/// One thing to do for a message that holds a formula.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Add the class `tex2jax_ignore` to the element, so the typesetter that runs over the
    /// whole page leaves it alone.
    MarkIgnored,
    /// `window._mathJaxTypeset(element)`.
    Typeset,
    /// `window._mathJaxPendingElements.push(element)`: `MathJax.startup.ready` typesets it once
    /// the script has loaded.
    Queue,
    /// Add the script `/static/js/tex-mml-chtml.js` to the head and set `_mathJaxLoading`.
    StartLoad,
}

/// `hasMathContent(text)`: whether the text holds a sign that starts a formula. It is a cheap test
/// that comes before the walk over the elements, and it says yes for a text such as `costs $5`.
pub fn has_math_content(text: &str) -> bool {
    text.contains('$') || text.contains("\\(") || text.contains("\\[") || text.contains("\\begin{")
}

/// The steps of `loadMathJaxIfNeeded(element, text)` for an element whose text is `text`.
/// `has_formula` is whether the element holds a `.tex2jax_process` span: only the markup of a
/// formula that the Markdown pass recognized has one.
pub fn plan(text: &str, has_formula: bool, state: MathState) -> Vec<Step> {
    if !has_math_content(text) || !has_formula {
        return Vec::new();
    }
    let mut steps = vec![Step::MarkIgnored];
    if state.loaded && state.typeset_ready {
        steps.push(Step::Typeset);
        return steps;
    }
    steps.push(Step::Queue);
    if !state.loading {
        steps.push(Step::StartLoad);
    }
    steps
}

#[cfg(test)]
mod tests {
    use super::*;

    const IDLE: MathState = MathState {
        loading: false,
        loaded: false,
        typeset_ready: false,
    };

    #[test]
    fn the_four_signs_make_a_text_a_candidate_and_nothing_else_does() {
        assert!(has_math_content("costs $5"));
        assert!(has_math_content("\\(x\\)"));
        assert!(has_math_content("a \\[x\\] b"));
        assert!(has_math_content("\\begin{align}x\\end{align}"));
        assert!(!has_math_content(""));
        assert!(!has_math_content(
            "plain text with (parentheses) and [brackets]"
        ));
        assert!(!has_math_content("\\begin without a brace"));
        assert!(!has_math_content("a backslash \\ alone"));
    }

    #[test]
    fn a_text_without_a_sign_or_without_a_formula_span_does_nothing() {
        assert_eq!(plan("plain", true, IDLE), vec![]);
        assert_eq!(plan("costs $5 and $6", false, IDLE), vec![]);
        assert_eq!(
            plan(
                "",
                false,
                MathState {
                    loaded: true,
                    typeset_ready: true,
                    ..IDLE
                }
            ),
            vec![]
        );
    }

    #[test]
    fn the_first_formula_marks_the_element_queues_it_and_starts_the_load() {
        assert_eq!(
            plan("$x$", true, IDLE),
            vec![Step::MarkIgnored, Step::Queue, Step::StartLoad]
        );
    }

    #[test]
    fn a_formula_while_the_script_is_loading_only_queues() {
        let loading = MathState {
            loading: true,
            ..IDLE
        };
        assert_eq!(
            plan("$x$", true, loading),
            vec![Step::MarkIgnored, Step::Queue]
        );
    }

    #[test]
    fn a_formula_after_the_load_is_typeset_at_once() {
        let ready = MathState {
            loading: true,
            loaded: true,
            typeset_ready: true,
        };
        assert_eq!(
            plan("$x$", true, ready),
            vec![Step::MarkIgnored, Step::Typeset]
        );
    }

    #[test]
    fn a_loaded_script_whose_typesetter_is_not_there_yet_queues_like_a_loading_one() {
        let early = MathState {
            loading: true,
            loaded: true,
            typeset_ready: false,
        };
        assert_eq!(
            plan("$x$", true, early),
            vec![Step::MarkIgnored, Step::Queue]
        );
        let late = MathState {
            loading: false,
            loaded: true,
            typeset_ready: false,
        };
        assert_eq!(
            plan("$x$", true, late),
            vec![Step::MarkIgnored, Step::Queue, Step::StartLoad]
        );
    }
}
