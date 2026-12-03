//! The rules of `code-highlight.js`: which language needs which Prism component, and when the
//! page loads one.
//!
//! The vendored `prism.min.js` ships a few grammars. The others are scripts under
//! `/static/js/prism-components/`, and the page loads one the first time a code block asks for it.
//! This module holds the table of those scripts and the three small decisions that the old script
//! made inside its Prism hooks. The loading itself, with its scripts and promises, is in
//! `aiia-ui`, because it touches the browser.

/// The most characters of a code block that the page highlights. The count is in UTF-16 code
/// units, as `String.length` counts. A longer block stays plain, because the tokenizer of Prism
/// takes seconds on it.
pub const MAX_CODE_CHARS: usize = 12_000;

/// Where the component scripts are. The old script read this from `data-components-url`, which no
/// template sets, and fell back to this path. The slash at the end is part of the value.
pub const COMPONENTS_BASE: &str = "/static/js/prism-components/";

/// A grammar that is a script of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Component {
    /// The name in the file name `prism-<name>.min.js`, and the key in `Prism.languages`.
    pub name: &'static str,
    /// Components whose scripts must load first, because this grammar extends theirs.
    pub requires: &'static [&'static str],
    /// The other names of the language. Prism registers some itself. The page registers the rest
    /// once the component has loaded.
    pub aliases: &'static [&'static str],
}

const fn component(
    name: &'static str,
    requires: &'static [&'static str],
    aliases: &'static [&'static str],
) -> Component {
    Component {
        name,
        requires,
        aliases,
    }
}

/// The table of `COMPONENTS` in `code-highlight.js`, in the order of the script.
pub const COMPONENTS: &[Component] = &[
    component("bash", &[], &["sh", "shell", "zsh"]),
    component("c", &[], &[]),
    component("cpp", &["c"], &[]),
    component("csharp", &[], &["cs", "dotnet"]),
    component("diff", &[], &["patch"]),
    component("docker", &[], &["dockerfile"]),
    component("go", &[], &["golang"]),
    component("ini", &[], &[]),
    component("java", &[], &[]),
    component("json", &[], &["webmanifest", "jsonc"]),
    component("jsx", &[], &[]),
    component("kotlin", &[], &["kt", "kts"]),
    component("lua", &[], &[]),
    component("makefile", &[], &["make"]),
    component("markdown", &[], &["md"]),
    component("markup-templating", &[], &[]),
    component("nginx", &[], &[]),
    component("php", &["markup-templating"], &[]),
    component("powershell", &[], &["pwsh", "ps1"]),
    component("python", &[], &["py"]),
    component("ruby", &[], &["rb"]),
    component("rust", &[], &["rs"]),
    component("scss", &[], &[]),
    component(
        "shell-session",
        &["bash"],
        &["shellsession", "sh-session", "console"],
    ),
    component("sql", &[], &[]),
    component("swift", &[], &[]),
    component("toml", &[], &[]),
    component("tsx", &["jsx", "typescript"], &[]),
    component("typescript", &[], &["ts"]),
    component("yaml", &[], &["yml"]),
];

/// The component with this exact name. `COMPONENTS[name]`.
pub fn component_named(name: &str) -> Option<&'static Component> {
    COMPONENTS.iter().find(|component| component.name == name)
}

/// The component that holds the grammar of a language, by its name or by one of its aliases.
/// `componentOf.get(language)`. The names are case sensitive, as the `Map` of the script is.
pub fn component_of(language: &str) -> Option<&'static Component> {
    COMPONENTS
        .iter()
        .find(|component| component.name == language || component.aliases.contains(&language))
}

/// The address of the script of a component. The version, when there is one, goes into the query
/// so that a new build of the page does not use a cached grammar of the old one.
pub fn script_url(name: &str, version: &str) -> String {
    let mut url = format!("{COMPONENTS_BASE}prism-{name}.min.js");
    if !version.is_empty() {
        url.push_str("?v=");
        url.push_str(&crate::js::encode_uri_component(version));
    }
    url
}

/// The `before-highlight` hook: a block that is too long loses its grammar, so Prism writes it
/// out as plain text. `code_len` is `env.code.length`.
pub fn drops_grammar(code_len: usize) -> bool {
    code_len > MAX_CODE_CHARS
}

/// The `complete` hook: the component to load after Prism has finished a block, or `None` when the
/// block needs nothing. A block needs a component when Prism had no grammar for its language,
/// the language is one the table knows, and the block is not empty and not too long.
pub fn wants_component(
    language: &str,
    has_grammar: bool,
    code_len: usize,
) -> Option<&'static Component> {
    let component = component_of(language)?;
    if has_grammar || code_len == 0 || code_len > MAX_CODE_CHARS {
        return None;
    }
    Some(component)
}

/// After a component has loaded: highlight the block again when the load worked, Prism now has a
/// grammar for the language of the block, and the block is still in the page.
pub fn should_rehighlight(loaded: bool, has_grammar: bool, connected: bool) -> bool {
    loaded && has_grammar && connected
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_has_thirty_components_and_every_name_is_unique() {
        assert_eq!(COMPONENTS.len(), 30);
        let mut names: Vec<&str> = COMPONENTS.iter().map(|c| c.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), 30);
    }

    #[test]
    fn no_alias_is_the_name_of_a_component_or_the_alias_of_another() {
        let mut seen: Vec<&str> = COMPONENTS.iter().map(|c| c.name).collect();
        for component in COMPONENTS {
            for alias in component.aliases {
                assert!(!seen.contains(alias), "{alias} is named twice");
                seen.push(alias);
            }
        }
    }

    #[test]
    fn every_requirement_is_a_component_and_none_is_circular() {
        for component in COMPONENTS {
            for required in component.requires {
                let needed = component_named(required)
                    .unwrap_or_else(|| panic!("{} requires {required}", component.name));
                assert!(
                    !needed.requires.contains(&component.name),
                    "{} and {required} need each other",
                    component.name
                );
            }
        }
    }

    #[test]
    fn a_language_is_found_by_its_name_and_by_each_alias_and_by_nothing_else() {
        assert_eq!(component_of("python").map(|c| c.name), Some("python"));
        assert_eq!(component_of("py").map(|c| c.name), Some("python"));
        assert_eq!(
            component_of("console").map(|c| c.name),
            Some("shell-session")
        );
        assert_eq!(component_of("jsonc").map(|c| c.name), Some("json"));
        assert_eq!(component_of("Python"), None);
        assert_eq!(component_of(""), None);
        assert_eq!(component_of("javascript"), None);
        assert_eq!(component_of("python "), None);
    }

    #[test]
    fn the_address_has_the_version_in_the_query_and_encodes_it() {
        assert_eq!(
            script_url("python", ""),
            "/static/js/prism-components/prism-python.min.js"
        );
        assert_eq!(
            script_url("cpp", "abc123"),
            "/static/js/prism-components/prism-cpp.min.js?v=abc123"
        );
        assert_eq!(
            script_url("c", "a b&c"),
            "/static/js/prism-components/prism-c.min.js?v=a%20b%26c"
        );
    }

    #[test]
    fn the_limit_is_in_characters_and_a_block_of_exactly_the_limit_is_highlighted() {
        assert!(!drops_grammar(MAX_CODE_CHARS));
        assert!(drops_grammar(MAX_CODE_CHARS + 1));
        assert!(wants_component("py", false, MAX_CODE_CHARS).is_some());
        assert!(wants_component("py", false, MAX_CODE_CHARS + 1).is_none());
    }

    #[test]
    fn a_block_wants_a_component_only_without_a_grammar_and_with_text() {
        assert!(wants_component("python", false, 10).is_some());
        assert!(wants_component("python", true, 10).is_none());
        assert!(wants_component("python", false, 0).is_none());
        assert!(wants_component("brainfuck", false, 10).is_none());
    }

    #[test]
    fn a_block_is_highlighted_again_only_when_all_three_conditions_hold() {
        for bits in 0..8_u8 {
            let (loaded, grammar, connected) = (bits & 1 != 0, bits & 2 != 0, bits & 4 != 0);
            assert_eq!(
                should_rehighlight(loaded, grammar, connected),
                bits == 7,
                "{bits}"
            );
        }
    }
}
