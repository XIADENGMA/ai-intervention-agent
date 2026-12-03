//! The small rules of the dialog that are not about a setting: which keys the panel takes, where
//! Tab goes, and how a template text is filled.
//!
//! Replaces `_attachSettingsKeydownHandler` (`settings-manager.js:1549`), `DOMSecurity.trapTabFocus`
//! (`dom-security.js:241`) and the `String.prototype.replace` calls that fill `{editor}` and
//! `{url}`. The page reads the elements and the key, and this module decides.

/// An input method is composing text. Escape then cancels the composition and Tab moves among its
/// candidates, and neither is meant for the panel. Safari reports the key code 229 right after
/// `compositionend`, so the code counts too. `e.isComposing || e.keyCode === 229`.
pub fn is_composing_key(is_composing: bool, key_code: u32) -> bool {
    is_composing || key_code == 229
}

/// The controls of the panel that the trap looks at, as `trapTabFocus` selects them.
pub const TAB_SELECTOR: &str = "button:not([disabled]),[href],input:not([disabled]):not([type=\"hidden\"]),select:not([disabled]),textarea:not([disabled]),[tabindex]:not([tabindex=\"-1\"])";

/// A control of the panel that Tab may stop on, as the trap sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Focusable {
    /// The control is drawn: `offsetParent` is not null.
    pub rendered: bool,
    /// The control has the attribute `aria-hidden`, with any value.
    pub aria_hidden: bool,
}

/// What the trap does with a Tab key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wrap {
    /// The browser moves the focus.
    Stay,
    /// Cancel the key and focus the first control: Tab on the last one.
    ToFirst,
    /// Cancel the key and focus the last control: Shift+Tab on the first one.
    ToLast,
}

/// `trapTabFocus`, once the key is known to be Tab. `focusables` holds the controls of the panel
/// in document order. `active` is the place of the focused element in that list, or `None` when
/// the focus is somewhere else. The first and the last control that count are the ends of the
/// ring. Without a counted control the browser moves the focus.
pub fn trap_tab(focusables: &[Focusable], active: Option<usize>, shift: bool) -> Wrap {
    let mut counted = focusables
        .iter()
        .enumerate()
        .filter(|(_, control)| control.rendered && !control.aria_hidden)
        .map(|(place, _)| place);
    let Some(first) = counted.next() else {
        return Wrap::Stay;
    };
    let last = counted.next_back().unwrap_or(first);
    if shift && active == Some(first) {
        Wrap::ToLast
    } else if !shift && active == Some(last) {
        Wrap::ToFirst
    } else {
        Wrap::Stay
    }
}

/// `text.replace(pattern, replacement)` for a text pattern: the first match only, with the
/// patterns of `replacement` that JavaScript expands. `$$` is a dollar sign, `$&` is the match,
/// `` $` `` is the text before it and `$'` the text after it. Any other `$` stays as it is, since
/// a text pattern has no groups.
pub fn replace_first(text: &str, pattern: &str, replacement: &str) -> String {
    let Some(at) = text.find(pattern) else {
        return text.to_owned();
    };
    let (before, rest) = text.split_at(at);
    let after = &rest[pattern.len()..];
    let mut out = String::with_capacity(text.len() + replacement.len());
    out.push_str(before);
    let mut chars = replacement.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '$' {
            out.push(c);
            continue;
        }
        match chars.peek() {
            Some('$') => {
                chars.next();
                out.push('$');
            }
            Some('&') => {
                chars.next();
                out.push_str(pattern);
            }
            Some('`') => {
                chars.next();
                out.push_str(before);
            }
            Some('\'') => {
                chars.next();
                out.push_str(after);
            }
            _ => out.push('$'),
        }
    }
    out.push_str(after);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn control(rendered: bool, aria_hidden: bool) -> Focusable {
        Focusable {
            rendered,
            aria_hidden,
        }
    }

    #[test]
    fn composition_is_a_flag_or_the_key_code_229() {
        assert!(is_composing_key(true, 0));
        assert!(is_composing_key(false, 229));
        assert!(!is_composing_key(false, 27));
    }

    #[test]
    fn tab_wraps_at_the_ends_of_the_counted_controls() {
        let list = [
            control(false, false),
            control(true, false),
            control(true, true),
            control(true, false),
            control(false, false),
        ];
        // The ends are the places 1 and 3.
        assert_eq!(trap_tab(&list, Some(3), false), Wrap::ToFirst);
        assert_eq!(trap_tab(&list, Some(1), true), Wrap::ToLast);
        assert_eq!(trap_tab(&list, Some(1), false), Wrap::Stay);
        assert_eq!(trap_tab(&list, Some(3), true), Wrap::Stay);
        // A control that is not counted is not an end.
        assert_eq!(trap_tab(&list, Some(4), false), Wrap::Stay);
        assert_eq!(trap_tab(&list, None, false), Wrap::Stay);
        assert_eq!(trap_tab(&[], Some(0), false), Wrap::Stay);
        assert_eq!(
            trap_tab(&[control(false, false)], Some(0), false),
            Wrap::Stay
        );
    }

    #[test]
    fn one_control_is_both_ends() {
        let list = [control(true, false)];
        assert_eq!(trap_tab(&list, Some(0), false), Wrap::ToFirst);
        assert_eq!(trap_tab(&list, Some(0), true), Wrap::ToLast);
    }

    #[test]
    fn replace_changes_the_first_match_and_expands_the_dollar_patterns() {
        assert_eq!(replace_first("a {x} b {x}", "{x}", "1"), "a 1 b {x}");
        assert_eq!(replace_first("none", "{x}", "1"), "none");
        assert_eq!(replace_first("{x}", "{x}", "$$"), "$");
        assert_eq!(replace_first("a{x}b", "{x}", "[$&]"), "a[{x}]b");
        assert_eq!(replace_first("a{x}b", "{x}", "[$`]"), "a[a]b");
        assert_eq!(replace_first("a{x}b", "{x}", "[$']"), "a[b]b");
        assert_eq!(replace_first("{x}", "{x}", "$1 $< $"), "$1 $< $");
        assert_eq!(replace_first("abc", "", "X"), "Xabc");
    }
}
