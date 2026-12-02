# Brief F2: page logic for the composer, drafts, shortcuts and translations

Slice name: `ui-composer`. Branch: `rust-rewrite-ui-composer`. Read `docs/rust-rewrite/frontend/worker-guide-ui.md` first.

## Goal

Port the pure logic of the composer widgets, the drafts, the shortcuts, the image rules and the translation lookup into `aiia-ui-core`, with vectors recorded from the old JavaScript.

## Modules you own (all in `crates/aiia-ui-core/src/`)

| Module | Logic | JavaScript source |
| --- | --- | --- |
| `drafts` | The draft envelope, the time to live, the size cap, the merge, the keys (`aiia.feedbackDrafts.v1`) | `feedback_drafts.js:32-135` and the rules around the 500 ms debounce and the 30 s sync |
| `bytes` | UTF-8 byte count with the CRLF rule, the limit and the counter states, the number format | `feedback_char_counter.js:56-88` |
| `slash` | Finding the slash trigger in the text and the caret, the scoring and ordering of the entries, the token rules, the replacement text | `slash-commands.js:40-120` and the pure parts of `:400-520` |
| `shortcuts` | Key matching, the ignore rules (typing target, input method, modal open), the submit mode rules (`enter`, `ctrl-enter`, and so on) | `keyboard-shortcuts.js:106-122`, `feedback_submit_mode.js:57-107` |
| `i18n` | Key lookup with the fallback order (language, then `en`, then the key), the `{{name}}` filler, the plural and select subset of the message format, flattening of the nested locale JSON, the choice of the language from the saved value and the page default. Plural categories come in through a trait (`PluralRules`) because the browser's `Intl` provides them | `i18n.js:1-700` (the pure parts) |
| `image_rules` | The file checks (type, size, count limits), the file name cleanup, the compression decision (when to compress, to which size class) | `validation-utils.js`, the rules in `image-upload.js:1-330` |
| `settings_rules` | The local part of the settings object: defaults, merge with saved values, the keys, what is stored where | `settings-manager.js:540-620` and the defaults near the top |

Check `slices.md` S1, S5, S6 and S9 for the ranges and `features.md` F-014 to F-017, F-019, F-022, F-024, F-037 for the behavior. If a rule you need sits outside these ranges, port it too and say so.

## Tests you must write

1. Recorders for each module under `tools/golden/js/` that load the old scripts with `loadPageScripts`. For `i18n`, run it on all three locale files (`static/locales/en.json`, `zh-CN.json`, `zh-TW.json`) and on the pseudo locale, with every key and with arguments of every type. Record the plural categories that Node's `Intl.PluralRules` gives for `en`, `zh-CN` and `zh-TW` over many numbers, and replay them through a fake `PluralRules` in Rust. For `slash`, `bytes` and `shortcuts`, use structured generators around each rule and random strings from `TRICKY_CHARS`.
2. Replay tests in `crates/aiia-ui-core/tests/`.
3. Mutation checks, logged in `decisions/ui-composer.tsv`.

## Out of scope

The DOM, the textarea, the IME handling, the popup rendering, `localStorage` calls (the foundation worker wraps them), the settings dialog wiring, notification code.
