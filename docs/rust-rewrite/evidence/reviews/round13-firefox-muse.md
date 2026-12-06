## Verdict
I would not sign off yet. No product defect was found. Two guard forms and two tracked-check forms stay green, and one soak table prints a wrong RSS value. The records should be corrected or the limits stated before sign-off.

## Findings
| ID | Severity | Confidence | Where | What is wrong | How I know | Suggested fix |
|---|---|---|---|---|---|---|
| F1 | P2 | 100% | `docs/rust-rewrite/evidence/final/soak/README.md:133-140`; `evidence/final/scripts/mk-soak-evidence.py.txt:211` | The dip table column "RSS before, in the dip, after" repeats the dip value as "before". The first row reads 24,384 to 24,384 to 32,496. The down footprint says the RSS before was 32,304 KB. | The generator takes `rss before` from the up file after looping over down and up. The down file head reads `rss before 32304 KB, rss now 24384 KB`. The up file head reads `rss before 24384 KB, rss now 32496 KB`. | Take "before" from the down event file and regenerate the table. |
| F2 | P2 | 100% | `tests/test_rust_rewrite_evidence_is_tracked.py:1,12-14`; `tracked-check.py.txt:34-38` | The tracked check reads only `audit.md` and the Firefox README. The test header claims every path that the records name. A missing path named in another record stays green. | I appended `` `definitely-missing-12345.md` `` to `evidence/final/soak/README.md`. The 3 tracked tests still passed. The file was restored. | Read all record texts, at least every README and `decisions.tsv`, or narrow the header claim. |
| F3 | P2 | 100% | `tracked-check.py.txt:53,92-101` | A bare filename whose extension is not in the closed `EXTENSIONS` list is skipped. A `.png`, `.csv`, `.gz` or `.out` record can be named, exist nowhere, and pass. | I appended `` `definitely-missing-12345.png` `` to `audit.md`. The check still printed `checked 325` with 0 unmatched names and exit 0. The file was restored. | Count any bare token with an extension, or state the closed list as a limit. |
| F4 | P2 | 100% | `tests/test_browser_scripts_firefox.py:716-725,973-979` | The escape rule counts escapes per file, not where they are. Moving a listed escape into a forbidden name keeps the count and stays green. | In `tools/browser/s5_composer.mjs` I replaced the listed `"ab\u{1F600}cd"` with the literal emoji and appended `page.on("conso\u006ce", () => {});`. The full guard passed with 38 tests. The engine reads the string as `console`. The file was restored. | Record each escape with its context, not only a count. Fail when an escape sits inside a name that a rule reads. |
| F5 | P3 | 95% | `docs/rust-rewrite/evidence/final/soak/README.md:62`; `decisions.tsv:211`; `soak.py.txt:566-567` | The thread rule is stated as threads returning to the start value. Every run ends at 19 against a start of 18. The driver allows up to +2. | Each `soak-report.json` check reads `start 18, after the cool-down 19` and passes. The driver tests `end_cool["threads"] <= start["threads"] + 2`. | State "+2 allowed, observed +1" in the rule name, the README and the decision. |
| F6 | P2 | 100% | `tests/test_browser_scripts_firefox.py:476-483` | The shadow-before-dispatch check searches only the four lines after the constructor line. A dispatch on the constructor line itself is invisible. A shadow on the next line then clears an event that was already dispatched. | A direct call with `new ClipboardEvent(...); target.dispatchEvent(event);` on one line and the shadow on the next returned `[]`. The same text with dispatch on its own line returned `[1]`. | Include the rest of the constructor line in the dispatch search and add this sample. |

## Verified fine
- Owner facts hold. `git ls-files docs/rust-rewrite | wc -l` prints 1715. The ignored-files query prints nothing. `git diff --name-only 5402a2f0 HEAD -- tools` prints nothing. The Rust source diff since `35fcc9bb` prints nothing.
- The clean tree passes both test files: `41 passed in 7.98s` for `tests/test_browser_scripts_firefox.py` and `tests/test_rust_rewrite_evidence_is_tracked.py`.
- The tracked check in default mode exits 0 with 325 checked paths, 0 untracked, 0 unmatched and 0 stale `NOT_FILES` entries. This matches `tracked-check.txt`.
- Soak counts match the raw reports. Run 1 is 17 of 18 with only the slope rule red. Runs 2 and 3 and probe3 are 19 of 19. The counters, peaks, slopes and heartbeat totals in the README match `soak-report.json`.
- Run 3 second figure holds. Recomputing from `run3/sampler/rss-footprint.tsv` gives growth +16 KB and a slope of 12.3 KB/min. `Malloc Large` values are 0, 80, 176 and 8,272 KB.
- The brotli claim fits the code. `crates/ai-intervention-agent/src/assets/compress.rs:148-156` uses quality 4, `lgwin: 22` and one `BrotliCompress` call on the whole body. The br-probe table shows only the `/` row with `br` reaching 8,272 KB.
- Run 1 is reported honestly. Its FAIL stays in the README table and in decision 211, and the slope rule was not changed.
- The streams windows hold. Each output starts 2026-12-06 18:18:01 and ends at 18:53:06 to 18:53:11. The 4 host event lines at 18:38:32 fall inside each window. Each engine has 15 samples after the event, all with 20 open and 0 ended, and 0 of 20 interruption lines. This matches `streams-many-windows.txt`.
- Round 12 counts match the review files. GLM has 2 P2 and 4 P3. Muse has 5 P2 and 3 P3. The audit, the Firefox README section "Round 12: the third review" and decisions 210 to 215 answer each finding in the same terms.
- The mutation proof counts hold. The final file has 356 `red:` lines, 356 exact restores, no `STAYS GREEN` and no `WRONG TEST`. The superseded first run has 352 red and 7 green. The second has 355 red and 1 green. This matches the README and the audit.
- The stripper held on my cases. A fuzz of 2,000 programs with seed 99 gave 0 differences. About 35 hand-written cases for braces, labels, `?.`, templates, regex classes, `for`, `while`, `with`, `yield`, `async`, getters and Unicode names all read `same` from `lexer-compare.py`, apart from files acorn cannot parse.

## Guesses
- The start time of run 2 (18:15:53) has no independent source in the tracked soak files. I found it only in the README and the generator. The prediction file states its own writing time. I could not prove the order false.
- The run 3 prediction first-writing time of 20:00:11 also has no tracked source. The vmmap files do support a server launch at 20:00:28.208.

## Not reviewed
- The full Python suite. The owner said not to rerun it.
- Any `cargo`, browser or Playwright run. The brief forbids them here.
- A full rerun of `mutate13.py.txt` and of the 500,000 program fuzz. I checked the kept outputs and ran a 2,000 program fuzz only.
- Rounds 1 to 11 except where round 12 changed them.
