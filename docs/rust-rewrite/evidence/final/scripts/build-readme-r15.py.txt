# original first line: #!/usr/bin/env python3
"""Round 15: write docs/rust-rewrite/evidence/final/product-review15/README.md from the facts JSON.

usage: build-readme-r15.py <worktree> <facts json>

Every number in the text comes from the facts file (r15-all-facts.py wrote it from the logs). The script asserts the claims that
a number can check, so a wrong sentence stops the build. Running it again writes the same file.
"""

from __future__ import annotations

import json
import re
import sys
from pathlib import Path

ROOT = Path(sys.argv[1])
F = json.loads(Path(sys.argv[2]).read_text(encoding="utf-8"))
DEST = ROOT / "docs/rust-rewrite/evidence/final/product-review15/README.md"


def n(value: int) -> str:
    return f"{value:,}"


R15, R16, R17 = F["round15"], F["round16"], F["round17"]
J = F["jobs"]
T = F["smoke_totals"]
C = F["checks"]
C17 = F["checks17"]
TS = F["ts_probe"]
NOTES = F["smoke_clipboard_notes"]

# Claims that the numbers must support.
assert R15["stages_bad"] == [] and R16["stages_bad"] == [] and R17["stages_bad"] == []
assert len(R15["stages"]) == 24 and len(R16["stages"]) == 25 and len(R17["stages"]) == 14, (len(R15["stages"]), len(R16["stages"]), len(R17["stages"]))
assert R15["rust_tests"]["failed"] == 0 and R16["rust_tests"]["failed"] == 0 and R17["rust_tests"]["failed"] == 0
assert R16["rust_tests"]["passed"] == R17["rust_tests"]["passed"] == R15["rust_tests"]["passed"] + 3
assert (R15["contract"]["pass"], R15["contract"]["total"]) == (284, 284) == (R16["contract"]["pass"], R16["contract"]["total"])
assert (R15["mcp"]["pass"], R15["mcp"]["total"]) == (122, 122) == (R16["mcp"]["pass"], R16["mcp"]["total"])
assert (R15["e2e"]["pass"], R15["e2e"]["total"]) == (13, 13) == (R16["e2e"]["pass"], R16["e2e"]["total"])
assert R15["bark_matrix_only_rust"] == 0 and R16["bark_matrix_only_rust"] == 0
assert R17["product_files_changed_since_round16"] == 0
assert R15["tools_diff_files"] == 0 and R16["tools_diff_files"] == 0
assert R15["rust_diff_files"] == R16["rust_diff_files"] == 2
assert T["chromium"]["passed"] == T["chromium"]["total"] and T["webkit"]["passed"] == T["webkit"]["total"]
assert (T["firefox"]["passed"], T["firefox"]["total"]) == (995, 996)
assert NOTES["first_run_d30_failed"] and NOTES["run1"]["hint"] == "status.clipboardTimeout" and NOTES["run2"]["hint"] == "status.clipboardDenied"
assert NOTES["run1"]["k02_not_allowed"] == [] and len(NOTES["run2"]["k02_not_allowed"]) == 1
for engine in ("chromium", "webkit", "firefox"):
    for row in F["smoke"][engine]:
        assert re.search(r"K-02 Rust-page console: 0 errors, 0 warnings and 0 page errors", row["console"]), (engine, row["script"], row["console"])
assert [row["passed"] for row in F["smoke_rerun"]["run1"]] == [380] and [row["passed"] for row in F["smoke_rerun"]["run2"]] == [380]
assert "1 errors" in F["smoke_rerun"]["run2"][0]["console"] and "0 errors" in F["smoke_rerun"]["run1"][0]["console"]
assert TS["rust_summary"] == ["17", "0"] == TS["oracle_summary"] and TS["diff_bytes"] == 0 and TS["rust_exit"] == TS["oracle_exit"] == 0
assert C["tests_result"].startswith("test result: ok. 5 passed")
assert C17["tests_result"].startswith("test result: ok. 5 passed") and C17["notify"] == {"passed": 280, "failed": 0, "ignored": 0, "targets": 35}
assert C17["docs_tests"].startswith("1967 passed")
assert J["premortem_glm"]["exit"] == 0 and J["premortem_muse"]["exit"] == 0 and J["premortem_deepseek"]["exit"] == 4 and J["premortem_gemini"]["exit"] == 4
assert all(J[k]["exit"] == 0 for k in ("fix_glm", "fix_muse", "part3_glm", "part3_muse"))
assert (J["premortem_gemini"]["model_calls"], J["premortem_gemini"]["tool_lines"]) == (27, 46)

# The whole Python run on the tree of the records: two logs, the first with one failure.
WHOLE_TEXT = (ROOT / "docs/rust-rewrite/evidence/final/product-review15/pytest-whole-r15.txt").read_text(encoding="utf-8")
FIRST_TEXT = (ROOT / "docs/rust-rewrite/evidence/final/product-review15/superseded/pytest-whole-r15-first-run.txt").read_text(encoding="utf-8")
WHOLE = re.search(r"^(\d+) passed, (\d+) skipped, (\d+) subtests passed in ([\d.]+)s", WHOLE_TEXT, re.M)
FIRST = re.search(r"^(\d+) failed, (\d+) passed, (\d+) skipped, (\d+) subtests passed in ([\d.]+)s", FIRST_TEXT, re.M)
assert WHOLE and FIRST
W_PASSED, W_SKIPPED, W_SUBTESTS, W_SECONDS = int(WHOLE.group(1)), int(WHOLE.group(2)), int(WHOLE.group(3)), float(WHOLE.group(4))
F_FAILED, F_PASSED = int(FIRST.group(1)), int(FIRST.group(2))
assert F_FAILED == 1 and F_PASSED + 1 == W_PASSED
assert W_SKIPPED == R17["pytest"]["skipped"] == 3 and W_SUBTESTS == int(FIRST.group(4))
assert W_PASSED + W_SKIPPED == R17["pytest"]["passed"] + R17["pytest"]["skipped"] + 8, (W_PASSED, W_SKIPPED)
assert not re.search(r"warning|error", WHOLE_TEXT, re.I)
assert "test_no_table_is_unrecognised_or_cut_short" in FIRST_TEXT and "round15-premortem-muse.md" in FIRST_TEXT

text = f"""# Round 15: a pre-mortem of the first Rust release

Rounds 1 to 14 asked where the Rust program differs from the oracle, or whether the records are true. Round 15 asked another question: how does a user fail in the first month after the release? Four reviewers each imagined that month, ranked the likely causes, and ran the cheapest test for the top ones. They did not compare routes with the oracle again.

I did three things beside the reviewers. I replayed the quick start of `README.md` in a clean clone, twice. I probed the cases that the reviewers named when a probe was cheap (a hard kill, an older Web UI, the classic `initialize`, big and slow input). After the fix I ran a client of the TypeScript SDK against both programs, and the browser smoke in three engines.

One finding is a defect of the product: a failed Bark push wrote the address of the Bark server, with the device key in it, into the log. Three commits fix it and test it: `af988028` (the first form), `a9967801` (the form that stays) and `4efde898` (the tests look for the words of the reason). It is the only change of product source since the final verification of round 8.

## What the reviewers had

- The Rust program at commit `8e0c74c5` (its product source is the source of round 8, the last full round of the final verification), the release binary of it (the sha256 of the file begins `8a5e0e34`), and the oracle, the tag `python-oracle-final`, checked out read-only.
- The harness `evidence/final/scripts/pair.py.txt`, which starts both servers side by side, each with its own state folder.
- A brief made by `evidence/final/scripts/make-brief-r15.py.txt`. It names nine lenses (install, the machine, the clients, the editor extension, many processes, secrets, long runs, a hostile neighbour, the docs) and asks for a ranked table of causes, each with the cheapest test, and one more column: `status` (confirmed by a command, plausible, or refuted). It lists what not to report: the known differences of `docs/rust-rewrite/audit.md` and the accepted rows of `docs/rust-rewrite/decisions.tsv`.
- The rules: read the repository, never run `cargo`, a browser or Docker, give every started program its own `HOME`, end every command within two minutes.

## Who answered

| Reviewer | End of the job | Result |
| --- | --- | --- |
| GLM 5.3 (Z.ai) | Finished, exit 0, in {J["premortem_glm"]["seconds"]} s. | Would not ship before two fixes: the quick start that tells a new user to build from source, and a stated position for platforms that have no wheel. 6 ranked causes, 6 refuted guesses (`evidence/reviews/round15-premortem-glm.md`). |
| Muse Wonder 1.0 (Meta) | Finished, exit 0, in {J["premortem_muse"]["seconds"]} s. | Would not ship before one real client with a fixed timeout and a two-window hard-kill run. 7 ranked causes, 6 refuted guesses (`evidence/reviews/round15-premortem-muse.md`). |
| DeepSeek V4.1 Flash (DeepSeek) | Stopped by the limit of 45 minutes ({n(J["premortem_deepseek"]["seconds"])} s, exit 4). No final answer. | The findings file that it wrote is its report: 10 ranked causes (`evidence/reviews/round15-premortem-deepseek-partial.md`). |
| Gemini 3.1 Pro (Google) | Stopped by the limit of 45 minutes ({n(J["premortem_gemini"]["seconds"])} s, exit 4). {J["premortem_gemini"]["model_calls"]} model calls and {J["premortem_gemini"]["tool_lines"]} tool calls. | Nothing. It wrote no file and no answer. I did not retry it and I did not give its part to another model. |

After the fix, GLM and Muse read it twice, read only. Part 2 read `af988028` (GLM {J["fix_glm"]["seconds"]} s, Muse {J["fix_muse"]["seconds"]} s). Part 3 read `a9967801`, the answer to part 2 (GLM {n(J["part3_glm"]["seconds"])} s, Muse {J["part3_muse"]["seconds"]} s). All four jobs finished with exit 0. Both reviewers of each part would sign the commit off. The tables below hold what they found.

## What they found, and what I found when I ran it

| Item | Raised by | What I found | Outcome |
| --- | --- | --- | --- |
| A failed Bark push writes the whole address, with the device key and the token, into the log (the file, the standard error of the Web UI, the recent-logs route) | DeepSeek P1 | True. `bark-key-before.txt`: the Rust program wrote both keys, the oracle none. The matrix `bark-key-matrix-before.txt` found 16 secrets that only Rust wrote. reqwest names the address after the kind of the failure, httpx never does. | **Defect, fixed.** `bark-key-after.txt`, `bark-key-matrix-after.txt` (0 secrets that only Rust writes), `bark-log-tests.txt` (red before, red with the fix switched off, green with it) and `bark-mutation-proof.txt`. |
| The quick start says "build from source" and the release checklist has no step to change it | GLM C1 | True. `docs/release-checklist.md` step 4 now tells the maintainer to change the quick start and to name the five wheel platforms. | Fixed (docs). |
| A platform with no wheel (musl, Windows on ARM64, glibc older than 2.28) does not get an error. The installer skips the new release and installs the Python release 1.9.2 | GLM C2, DeepSeek P2 | True. `wheel-fallback.txt`: uv resolves an unpinned requirement to 1.9.2 on four such platforms with exit 0, and fails only for a pinned version. `docs/release-recovery.md` said "an error". Part 2 added the condition that `wheel-fallback-python.txt` shows: the fallback needs Python 3.11 or newer, because 1.9.2 asks for it; an older Python gets an error from both tools. | Docs fixed. An owner decision is added to the audit. |
| The quick start names the toolchain before it clones the repository. Outside the clone, `rustup toolchain install` installs the default toolchain (`stable`), not the one of `rust-toolchain.toml`. The pinned toolchain is then installed by the first `cargo` or `rustup show` call in the clone, which rustup marks as deprecated | My replay | True. `rustup-order-experiment.txt`: the call outside the clone says `stable-aarch64-apple-darwin`; inside the clone the pinned `1.100.1` was installed with the warning `auto-installation is deprecated`. | Fixed (README, both languages: clone first, then install). |
| `cargo xtask build-ui` stops with "the wasm32 target is not installed" when a Homebrew `rust` comes first on PATH. The usual fix (the rustup toolchain first on PATH) then hits an upstream bug of the strip step on macOS and leaves a binary of 23.5 MB with two warnings | My replay | True at the size of a tiny crate (`objcopy-strip-tiny.txt`) and of the product (`readme-replay.txt`, steps 05, 11 and 12). The cause is rust-lang/rust#164063: `rust-objcopy` cannot find `libLLVM.dylib`. The rustup proxies set `DYLD_FALLBACK_LIBRARY_PATH`, and a PATH hack skips the proxies. | Fixed (section 26 of `docs/troubleshooting.md`, both languages, with the fix block that I ran in a replica of the broken PATH). Part 2 found that the build starts the program named by `RUSTC` before `rustc`; both languages say so now. No product change: `strip = true` stays. |
| Sleep of the laptop stops the timers of the Rust program, not those of Python | GLM C3 | Not a difference. `time.monotonic()` of Python uses `mach_absolute_time()` on this Mac, which does not count sleep either (`time.get_clock_info`). Muse read that the lease code forgives a frozen gap (`web/lease.rs`). | Refuted. |
| A new Rust MCP process meets an older Python Web UI, idle or busy | GLM C4, C6 | `own-crossversion.txt`: an idle older Web UI is replaced within 2 seconds (X1), a busy one is kept and the user is told (X2), and a Python MCP process uses a Rust Web UI (X3). | Verified, no difference. |
| After SIGKILL the task of the dead process stays | Muse C2 | True, and the oracle does the same (`own-hardkill.txt`). | Inherited. |
| The classic `initialize` answers a version it does not know with 2025-11-25 | Muse C4 | 11 inputs, 0 differences from the oracle (`own-initialize.txt`). | Inherited. |
| A client with a fixed timeout and no `progressToken` gets no progress | Muse C1 | The Python code carries the same comment about clients of 60 seconds. The code path is the one of the oracle. A client of the TypeScript SDK with a fixed timeout was run against both programs: `ts-sdk-probe/`. | Inherited. Verified with a client (see below). |
| The VS Code extension looks at port 8080 only | Muse C3 | The extension code is not part of the rewrite. | Inherited. |
| Any process on the port that answers `{{"status": "ok"}}` is taken for the Web UI | Muse C6 | The oracle does the same (the check of the health answer in service_manager.py). | Inherited. |
| A working directory that is the home folder or the filesystem root is not a place for local images | Muse C7 | The oracle has the same rule (the function resolve_allowed_dirs in local_images.py). | Inherited. |
| The desktop channel (`notify-rust`) was never shown on a real screen | Muse C5, GLM C5, DeepSeek P7 | True. The decision `system-test-no-toast` keeps every test away from the real notification. In the oracle the channel needs `pyobjus` on macOS, which the package does not install. | Unverified. Listed in the audit, with the command that checks it. |
| The Web UI on the loopback address needs no token: a local process can read and answer a prompt, rotate the token, and make the server post to any address | DeepSeek P3, P6, P9 | Design of the oracle: `_is_authorized()` accepts a loopback source or a token, and the rotation route is loopback only on purpose (its docstring says why). The contract vectors give the same answers. | Inherited. Rows in the audit. |
| `--print-config` with a read-only home | DeepSeek P4 | Not reproduced. Both programs print the same JSON and exit 0. The oracle of DeepSeek had stopped with `ModuleNotFoundError`, so its table compared a crash. | Refuted. |
| The log file of the Web UI is created with mode 0644 and grows without a limit | DeepSeek P5, P8 | The oracle opens it the same way and cuts it at the start when it is over 5 MB (in service_manager.py). The secret of P1 is not in it any more. | Inherited. |
| An old Web UI that has no lease route | DeepSeek P10 | Python 1.9.2 has `/api/lease`. Only a release older than that lacks it. | No difference. |
| Big input, slow input, many connections | My probe (`own-robust.txt`) | The server answers `/api/health` after each case, both programs. The Rust server refuses a body over the cap at once, where the oracle reads it first (A1). Neither closes a half-open header within 40 seconds (B2). With a limit of 40 files the Rust server logs `Too many open files` and recovers (C1). | Verified. |

## The defect and its fix

`SendFailure::from_reqwest` in `crates/ai-intervention-agent/src/notify/providers/bark.rs` built the text of a failed push from the `Display` of the reqwest error. reqwest writes ` for url (...)` after the kind of the failure, so the text held the address. The address of a Bark server often holds the device key (a path segment), a token (the query) or a password (the user info). `sanitize_error_text` is a port of the Python function and cannot find a key of 22 letters in a path.

The fix has three forms, one after each review.

1. `af988028` cut ` for url (...)` out of the text with a string replace. GLM T5 saw that this depends on the wording of reqwest: a release that rewords it would stop the cut without a sign.
2. `a9967801` calls `error.without_url()` first, so that reqwest never writes the address. The function takes the error by value, because nobody uses it again. `without_url` clears the address only. The kind and the source chain stay, so `may_have_reached` (false only for a connect error or a builder error) and the retry (only for a connect error) give the same answers as before. Part 3 read this against the source of reqwest 0.13.5 and agreed.
3. `4efde898` changes tests and three docs lines. Part 3 found that a mutation that cuts the reason away left all five tests green, since the helper looked for `error sending request`, which is the kind of the failure. The helper looks for the words of the reason now: `tcp connect error` for a refused connection and `operation timed out` for a timeout. The same mutation fails four tests now (`bark-mutation-proof.txt`, part 2 shows the gap and part 3 the proof).

The reason stays in the text: `error sending request: client error (Connect): tcp connect error: Connection refused (os error 61)`, or `error sending request: operation timed out`. The change is one function, and the five tests are in `crates/ai-intervention-agent/tests/gap_notify_bark_failure_log.rs`: three forms of the address on a refused port (a key in the path, a key in the path with a token in the query, a token in the query), a password in the user info, a push that times out, a withdrawal that fails, and a run of the push and the withdrawal through the log engine of the Web UI (its layer, its sanitizer, its ring and the writer behind the file). The helper of the tests demands that the failure line exists, that no line holds a secret, and that the words of the reason are in the line.

Two things stay, and both are the same in the oracle: a server that repeats the path of the request in its error body ends up in the log of both programs, because both log the answer of a failing server; and the oracle writes the full address of a successful push into its log file, which the Rust program does not.

`mcp/web_client.rs` has its own `from_reqwest`. GLM named it as a loose end in part 3. Its address is the one of the Web UI, `http` plus host and port plus a route, and the API token goes in a header, never in the address. It holds no secret.

## The reviews of the fix

Part 2 (`af988028`): GLM found 5 problems (T1 to T5, all P3) and Muse found 4 (R15-1 and R15-2 as P2, R15-3 and R15-4 as P3). T1 and R15-1 are the same problem, and so are T3 and R15-2. That makes 7 problems.

| Problem | Raised by | True? | What I did |
| --- | --- | --- | --- |
| The strip depends on the wording of reqwest (T5) | GLM | True | `a9967801`: `without_url`. |
| The password form is green without the fix, since the provider moves the user info into a header (T1, R15-1) | GLM, Muse | True | The form is a test of its own, with a comment that says why it is green. The mutation run shows it is the only test that stays green with the fix off. |
| The call `provider.retract("task-r1500", None)` in the withdrawal test is a no-op (T2) | GLM | **Wrong** | I first accepted it without a run. Then I took the call out and ran the tests: the fake server saw 1 request and not 2 (`bark-withdrawal-without-retract.txt`). The push returns before the task ends, so no inline withdrawal is owed, and the explicit call sends the second request. The call is back. Part 3 re-derived this from `notify/retract.rs`. |
| The tests read the field text of the provider and not the sinks, and no timeout, DNS or TLS case exists (R15-3) | Muse | True in part | A timeout test (a reply after 2.5 s against a wait of 1 s) and a test through the log engine of the Web UI were added. No DNS or TLS test: `without_url` cuts the address from every kind of error, and part 3 agreed. |
| The fallback to 1.9.2 holds only for Python 3.11 or newer (T3, R15-2) | GLM, Muse | True | Three docs files say so. `wheel-fallback-python.txt` is the run. |
| Section 26 says that the build starts `rustc` by name, and it reads `RUSTC` first (R15-4) | Muse | True | Both languages name the exception. |
| No changelog bullet for a fix of a leak (T4) | GLM | Answered, no change | The leak was never in a release, and step 1 of `docs/release-checklist.md` says when the text of a release is written. |

Part 3 (`a9967801`): GLM found 4 problems and Muse found 2, all P3. Two of them are the same (the count of tests in the doc of the file), so there are 5 problems.

| Problem | Raised by | True? | What I did |
| --- | --- | --- | --- |
| The helper looks for `error sending request`, the kind and not the reason, so the timeout test passes for any send failure (F1) | Muse | True | A mutation that cuts the reason away left all five tests green (`bark-mutation-proof.txt`, part 2). `4efde898`: the helper looks for the words of the reason, in two named constants, and the same mutation fails four tests. |
| The helper pins a word of reqwest, so an upgrade that rewords it fails the tests with a false alarm (T5a) | GLM | True in part | The helper still pins two words of the dependencies. A test that tells a refused connection from a timeout needs some words, and the failing message says which words it looked for and that the reason was cut away. I kept this on purpose, as a canary for an upgrade. |
| The doc of the file counts three tests and a fourth, and the file has five (F2, R15-3a) | Muse, GLM | True | Corrected. |
| The comment of the password test says that it guards against a change that sends the address as typed, and it stays green under such a change (R15-1a) | GLM | True | The comment says what the test records now: a second line of defence that turns red only when the provider sends the address as typed and the failure text still holds it. |
| The docs quote the words of pip for both pip and uv (R15-2a) | GLM | True | I ran uv 0.13.13 for Python 3.10 on a platform without a wheel (`wheel-fallback-uv-error.txt`): `No solution found when resolving dependencies`. The sentence names both texts. |
| `mcp/web_client.rs` has its own `from_reqwest` | GLM, as a loose end | Not a defect | See the section above: no secret. |

Part 3 ran no program. The commit `4efde898` answers part 3 and no other vendor has read it. The checks before it are in `checks-b-and-b2.txt`: clippy over the workspace with `-D warnings`, and 70 docs test files ({C17["docs_tests"].split(",")[0]}).

## What I ran myself

| File | Probe | Result |
| --- | --- | --- |
| `readme-replay.txt` | The quick start in a clean clone, twice (12 steps). The binary from the replay passes the Python SDK client and a smoke run of the page. | Replay 1 stopped at step 05 (the PATH). Replay 2 passed all 12 steps. |
| `rustup-order-experiment.txt` | `rustup toolchain install` before and inside the clone | Outside the clone it installs the default toolchain, not the pinned one. |
| `objcopy-strip-tiny.txt` | Five builds of a tiny crate | The strip step warns for `true`, `"debuginfo"` and `"symbols"`, and does not for the library path or `false`. |
| `own-hardkill.txt`, `own-crossversion.txt`, `own-initialize.txt`, `own-robust.txt` | The probes of the table above | See the table. |
| `bark-key-before.txt`, `bark-key-after.txt`, `bark-key-matrix-before.txt`, `bark-key-matrix-after.txt` | The Bark address in the log, before and after the fix | 16 secrets only in Rust, then 0. |
| `bark-log-tests.txt`, `bark-mutation-proof.txt`, `bark-withdrawal-without-retract.txt`, `notify-tests.txt`, `checks-b-and-b2.txt` | The tests of the fix, the mutation proofs, the run that refuted T2, the 35 notify test targets ({C17["notify"]["passed"]} tests), clippy and the docs tests | Red, red, green for the first form. Mutation A fails four tests and mutation B fails four (the password test and the withdrawal test stay green where they should). Every restore is exact by sha256. All green. |
| `wheel-fallback.txt`, `wheel-fallback-python.txt`, `wheel-fallback-uv-error.txt` | uv and pip on nine platforms, and on four Python versions | See the table. |
| `browser-smoke/` | Seven browser scripts in three engines on the page that this Mac builds now | See the next section. |
| `ts-sdk-probe/` | A client of the TypeScript SDK against both programs | See the section after the next. |
| `pytest-whole-r15.txt` | The whole Python run on the tree of the records, and (in `superseded/`) the first run, which had one failure | See the last bullet of the section on the Mac. |

## Verification on the Mac

The round script of the final verification ran three times on this Mac. Round 15 ran at `af988028`, round 16 at `a9967801` (the last commit that changes product source) and round 17 at `4efde898`. The logs are in `evidence/final/round15/`, `evidence/final/round16/` and `evidence/final/round17/`. The lines `test <name> ... ok` of the `Q06` logs are removed, as in the earlier rounds.

| Round | Commit | Stages | Rust tests | Contract, MCP, e2e | pytest | Hooks |
| --- | --- | --- | --- | --- | --- | --- |
| 15 | `af988028` | {len(R15["stages"])}, all exit 0 | {n(R15["rust_tests"]["passed"])} passed, 0 failed ({R15["rust_tests"]["targets"]} targets) | 284/284, 122/122, 13/13 | {n(R15["pytest"]["passed"])} passed, {R15["pytest"]["skipped"]} skipped | {R15["pre_commit_passed"]} passed |
| 16 | `a9967801` | {len(R16["stages"])}, all exit 0 | {n(R16["rust_tests"]["passed"])} passed, 0 failed ({R16["rust_tests"]["targets"]} targets) | 284/284, 122/122, 13/13 | {n(R16["pytest"]["passed"])} passed, {R16["pytest"]["skipped"]} skipped | {R16["pre_commit_passed"]} passed |
| 17 (partial) | `4efde898` | {len(R17["stages"])}, all exit 0 | {n(R17["rust_tests"]["passed"])} passed, 0 failed ({R17["rust_tests"]["targets"]} targets) | not rerun | {n(R17["pytest"]["passed"])} passed, {R17["pytest"]["skipped"]} skipped | {R17["pre_commit_passed"]} passed |

- Round 17 is partial because it differs from round 16 in one test file and three docs lines (stage `Q00c` lists the four files and shows 0 product files). It reruns what such a change can touch.
- Stage `Q00b` of each round shows the Rust diff against round 8: 2 files, `bark.rs` and the new test file. The tools folder differs from `5402a2f0` in 0 files.
- Stage `Q10c` of rounds 15 and 16 runs the matrix of the Bark address in both programs: 0 secrets that only Rust writes.
- `Q04` of rounds 16 and 17 only says `Finished`, because the same tree had been linted a few minutes before by `checks-b-and-b2.txt`.
- The binary of round 16 is the binary of round 17: {n(R16["binary_bytes"])} bytes, {R16["binary_symbols"]} symbols, no build warning, no `rust-objcopy` warning. The page brotli total is {n(R16["page_brotli"])} bytes against a budget of 430,000.
- The Linux container runs and the Windows target runs of the earlier rounds were not repeated after `bark.rs` changed. OrbStack was not running, and I did not start it. The change has no `cfg` and no platform code, so I do not expect a difference, but that is a judgement and not a run.
- The whole Python run on the tree of the records (the commit that holds this README, with its files staged) ran twice. The first run failed 1 test of {n(F_PASSED + F_FAILED + W_SKIPPED)}: `test_no_table_is_unrecognised_or_cut_short` in `tests/test_markdown_renders_as_written_r908.py` found that the delimiter row of the table of ranked causes in `evidence/reviews/round15-premortem-muse.md` has 10 cells for a header of 9, so a renderer does not show a table. I made the row 9 cells wide, and the README of the reviews says so. The log of the first run is `evidence/final/product-review15/superseded/pytest-whole-r15-first-run.txt`. The second run passed {n(W_PASSED)} tests, skipped {W_SKIPPED} and passed {n(W_SUBTESTS)} subtests in {W_SECONDS:.0f} s, and no line of its log has the word warning or error (`pytest-whole-r15.txt`). The collection has 8 ids more than the runs of rounds 15 to 17, because the heading outline test runs once for each Markdown file and this commit adds 8 (this README and 7 reports).

## The browser smoke

The page that `cargo xtask build-ui` writes on this Mac changed between round 9 and round 15. Homebrew moved binaryen from 133, the version of rounds 8 to 14 and of the workflows, to 134. The input of `wasm-opt` is the same, and the output is 1,291,202 bytes of `app_bg.wasm` now and 1,291,658 before. The brotli total of the three page files went from 419,727 to {n(R15["page_brotli"])} bytes. The browser rounds had never seen this output, so I ran the seven scripts that boot the page and use it most (`s1_foundation`, `s1b_server`, `s2_live`, `s4_submit`, `s5_composer`, `s10_theme`, `s11_story`) in each engine, with `tools/browser/run-all.sh`. The other 10 scripts and the K matrix did not run on this page. The workflows still pin 133, so the page of a release is built with the version of rounds 8 to 14. No browser has seen a page that CI built.

| Engine | Scripts | Checks passed | Console lines that no check allowed (K-02) |
| --- | --- | --- | --- |
| Chromium | 7 | {n(T["chromium"]["passed"])} of {n(T["chromium"]["total"])} | 0 errors, 0 warnings, 0 page errors in every script |
| WebKit | 7 | {n(T["webkit"]["passed"])} of {n(T["webkit"]["total"])} | 0 errors, 0 warnings, 0 page errors in every script |
| Firefox | 7 | {n(T["firefox"]["passed"])} of {n(T["firefox"]["total"])} | 0 errors, 0 warnings, 0 page errors in every script |
| Firefox, `s5_composer` rerun 1 | 1 | 380 of 380 | 0 errors |
| Firefox, `s5_composer` rerun 2 | 1 | 380 of 380 | 1 error (below) |

The one red check of the first Firefox run is `D-30` of `s5_composer`: the click on the insert button with the real clipboard of the engine and no permission. Firefox keeps one paste prompt for the whole browser (the row `clip` in the README of the Firefox round, `evidence/final/firefox/README.md`). A page that reads the clipboard without permission waits for the prompt, and while the prompt of another page is open the read is refused at once. The script lets the pages go one at a time and sends each page to a blank page to close its prompt, and in the first run the prompt of one page was still open when the other page read. I did not record why it stayed open, and I did not record the load of that run. One page then showed the hint `status.clipboardDenied` (the refusal at once) and the other `status.clipboardTimeout`, and the check that both show the same dialog failed. Both reruns of the script passed 380 of 380. In rerun 1 both pages ended in the hint `status.clipboardTimeout`, and in rerun 2 both ended in `status.clipboardDenied`, which is the refusal at once. The one-minute load average at the end of the two reruns was 9.51 and 6.54 (other programs of this machine).

Rerun 2 is also where K-02 counts 1 error: the Rust page printed `Clipboard read failed: NotAllowedError: Clipboard read operation is not allowed.` This is the text of Firefox for the refusal. The old page prints the same line from console.error in the app.js of the old page, and the Rust page ports it. The allowance of the script (`tools/browser/s5_composer.mjs`) names the texts of Chromium and WebKit for this case and not the one of Firefox, since the normal Firefox path waits for the prompt and prints nothing. So this is a gap of the test bench, and not a difference between the pages. I did not edit the bench: it has been frozen since `5402a2f0`, and an edit would void that statement for every Firefox record. The edit is one alternative in the regular expression of line 40; I listed it in the audit as a known limit, with the cost (rerun the Firefox rounds).

## The TypeScript SDK probe

Muse named a client with a fixed timeout as the first thing to try, and no test of this repository started one. `ts-sdk-probe/` holds a run of the client of the npm package @modelcontextprotocol/sdk {TS["header"][2].split(": ")[1]} on node {TS["header"][1].split(": ")[1]} against the Rust binary and against the oracle, with the same script (`evidence/final/scripts/own-r17-ts-client.mjs.txt`, started by `r17-ts-run.sh.txt`). Each program passed {TS["rust_summary"][0]} checks with {TS["rust_summary"][1]} failures, and the two outputs are identical (`diff.txt` is empty, and both error files are empty). The checks:

- S1: the handshake, the tool list (22 parameters), the one resource, `ping` and the prompt list.
- S2: four calls with bad input (an empty message, no message, a number as the message, an unknown tool) answer the same errors, and `ping` still works after them.
- S3: a call that the script answers through the submit route of the Web UI, as the page does. The text has CJK characters and an emoji.
- S4: a call that waits 55 s, with a fixed timeout of 30 s that every progress message resets. The call survives, with at least 2 progress messages of the form `Waiting for human feedback (N s)`.
- S5: a timeout of 8 s without progress ends the request with -32001, the cancellation that the client sends removes the task (the probe reads its state: gone), and `ping` and the next call on the same connection work.
- S6: three calls at once, answered in the opposite order. Each result carries its own answer.

The Rust program was checked with two client libraries before (rmcp in the e2e tests, the Python SDK in `tools/mcp-clients/python_sdk.py`). This is a third one. It is a library and not a client product: Cursor, Claude Desktop and the others were not run.

## What nobody looked at

- A client product (Cursor, Claude Desktop, Codex) with its own timeouts. The probe above used the SDK only.
- The desktop notification on a real screen, on macOS, Windows and Linux.
- The wheels on GitHub Actions: nobody ran the workflow. The macOS Intel and Windows legs have not run anywhere.
- Real Bark delivery to the real service: every test uses a fake server.
- A run of weeks: the soak runs of round 12 lasted hours.
- A page that CI builds (binaryen 133 on Linux) in a browser. Rounds 8 to 14 used the page of this Mac with binaryen 133, and round 15 the page with 134.
- DNS, TLS and truncated-body failures of a Bark push: no test makes them, and `without_url` is the same for every kind of error. Part 3 agreed with that reasoning and ran nothing.
- The briefs of the fix reviews named a folder of the cargo registry that does not exist on this Mac (`index.crates.io-1949cf8c6b5b557f`, and the real one is `mirrors.ustc.edu.cn-38d0e5eb5da2abae`). The reviewers found the sources of reqwest, hyper-util and rustls by a search, and their reports cite them. The kept scripts `make-brief-r15fix.py.txt` and `make-brief-r15fix2.py.txt` still hold the wrong constant, because they are the scripts that made the briefs.
"""

DEST.write_text(text, encoding="utf-8")
print("wrote", DEST, len(text), "bytes")
