# original first line: #!/usr/bin/env python3
"""Edit docs/rust-rewrite/evidence/final/README.md for the runs after Linux run 8.

usage: final-readme-edit2.py [--root <worktree>]

Adds the rows of the new folders (windows-run1, round8, linux-run9, windows-run2, round9, s10-frame-rate,
cargo-audit) and a paragraph on the one file that is not in a folder, says the new scripts, and
corrects two sentences that were true when written and are not true now ("the last commit of code",
"the commits after it change docs and evidence only"). Every edit replaces a passage that must be
there exactly once; the script applies the edits twice in memory and stops when the second pass changes
the text.
"""

from __future__ import annotations

import argparse
import pathlib
import sys

parser = argparse.ArgumentParser()
parser.add_argument("--root", default="/Users/xiadengma/Downloads/arch/ai-intervention-agent-rust")
args = parser.parse_args()
README = pathlib.Path(args.root) / "docs/rust-rewrite/evidence/final/README.md"

EDITS: list[tuple[str, str, str]] = []


def edit(name: str, old: str, new: str) -> None:
    EDITS.append((name, old, new))


# ---- the rows of the table

edit(
    "row linux-run8: it is not the last commit of code any more",
    "| `linux-run8/` | `6d6d00ee` | The eighth Linux run, on the last commit of code (the fixes of the second review round). All 12 stages exit 0. |",
    "| `linux-run8/` | `6d6d00ee` | The eighth Linux run, on the commit with the fixes of the second review round. All 12 stages exit 0. |",
)

NEW_ROWS = """\
| `windows-run1/` | `ed772ff9` | The first Windows-target run: `cargo check`, `cargo clippy -D warnings` (the whole workspace, all targets) and the link of the product binary for `x86_64-pc-windows-gnu`, in the Linux container. Eight stages (00 to 07), all exit 0. Nothing ran on Windows. `commit.txt` names the commit and `summary.txt` has the stages. |
| `round8/` | `35fcc9bb` | The eighth Mac round, a full one (27 stages): every stage of the earlier rounds, both browser engines for all 16 scripts, the K matrix, the wheel and vscode-connect. 26 stages exit 0. `Q18` exits 1: `s10_theme` in Chromium passed 175 of 178 checks (`I-03` and two times `I-04`). `s10-frame-rate/` is the investigation and `e749f241` the fix. |
| `linux-run9/` | `c8ada8e7` | The ninth Linux run: 13 stages, all exit 0. The new stage is `12-cargo-audit`, with the yanked check, in which all 452 crates answer. |
| `windows-run2/` | `3458e4c9` | The second Windows-target run, the same eight stages, on the commit that holds the evidence of Linux run 9 and Mac round 8. All stages exit 0, and no log has a warning or an error line. The Rust sources, the lock file and the packaging files are the same as in Mac round 8. |
| `round9/` | `3772a2e8` | The ninth Mac round, a partial one (19 stages). `Q00b` shows that no Rust source, lock file or packaging file differs from round 8, so the round runs what the later commits can touch: fmt, clippy, the release build (20,378,816 bytes, 255 symbols, no warning), the size gate, the Python SDK client, `cargo audit --no-yanked`, the macOS arm64 wheel, the cutover evidence, the CI tools, pytest, pre-commit, `s10_theme` in both engines (178 of 178 each), the audit links and the scan of every log for warnings and errors. 18 stages exit 0. `Q20` exits 1 because of two shorthand names in the audit text; `Q20b-audit-links-final.txt` is the check after the fix. `docs-only-since-round9.txt` lists the files that changed after `3772a2e8`. |
"""

FOLDERS_TAIL = """\
| `s10-frame-rate/` | `35fcc9bb` | The investigation of the three failed checks of `s10_theme` in Chromium in round 8: `README.txt` says the question, the answer and what each folder holds (`before-fix/`, `before-fix-user-active/`, `control/`, `probe/`, `after-fix/`, `after-fix-loaded/`, `raf-measure.txt`). |
| `cargo-audit/` | | The checks of `cargo audit` behind the audit step of the release job: `README.txt` first. It holds the stage `Q11` of Mac round 8 as it ran (30 `error:` lines from the yanked check behind the proxy of this Mac, exit code 0), two runs that simulate a runner, and the runs in a clean Cargo home and without Cargo. |
"""

edit(
    "rows after round7",
    "| `round5-mutations/` | `6d6d00ee` |",
    NEW_ROWS + "| `round5-mutations/` | `6d6d00ee` |",
)

edit(
    "rows before scripts",
    "| `scripts/` | | The scripts that produced the logs,",
    FOLDERS_TAIL + "| `scripts/` | | The scripts that produced the logs,",
)

# ---- a file that is not in a folder

edit(
    "the file objcopy-unstripped-build.txt",
    "\nThe audit was filled from these logs by",
    "\n`objcopy-unstripped-build.txt` is a file, not a folder: the raw log of the build of the product on `3458e4c9` the way my early rounds built it (the toolchain `bin` first on `PATH`, no `DYLD_FALLBACK_LIBRARY_PATH`, a new target folder). `rust-objcopy` stops with SIGABRT, cargo prints the warning twice, and the binary has 23,479,384 bytes and 19,778 symbols, against 20,378,816 bytes and 255 symbols in `round8/Q05-build.txt` and `round9/Q05-build.txt`. `../rust-objcopy-env.txt` has the cause.\n\nThe audit was filled from these logs by",
)

# ---- the scripts of the later runs

edit(
    "the scripts that wrote the later audit text",
    "`scripts/final-readme-edit.py.txt` edited this README in the same way.",
    "`scripts/final-readme-edit.py.txt` edited this README in the same way. The blocks of Linux run 9, of the two Windows-target runs and of Mac rounds 8 and 9 were written by `scripts/audit-round8-blocks.py.txt`. The text about them was edited into the audit by `scripts/audit-round8-edit.py.txt` (the environment rows, the paragraphs on noise, Windows, RustSec and the s10 failure, the rounds 6 to 8 of the review table) and `scripts/audit-round9-edit.py.txt` (the commits row, round 9 of the review, the final paragraph). They read the numbers from the logs and stop when a run is not what the text says. `scripts/final-readme-edit2.py.txt` edited this README for the runs after Linux run 8, and `scripts/audit-links.py.txt` is the check of the paths and line numbers that the audit quotes (stage `Q20`). The decision rows of these runs and of the review of rounds 8 and 9 were written by `scripts/decide-r8a.py.txt`, `decide-r8b.py.txt`, `decide-r9a.py.txt`, `decide-r9b.py.txt`, `decide-r9c.py.txt` and `decide-r9d.py.txt`, which call `tools/decide.sh`. `scripts/keep-scripts.py.txt` copied the scripts here.",
)

# ---- two sentences that are not true any more

edit(
    "the last commit of code",
    "The last commit of code is `6d6d00ee` (two test files, and one doc line and one unit test in `bark.rs`; the body of the function did not change). The commits after it change docs and evidence only.",
    "`6d6d00ee` (two test files, and one doc line and one unit test in `bark.rs`; the body of the function did not change) was the last commit of code for a while. After it, five product files changed (`crates/aiia-ui/Cargo.toml`, `crates/ai-intervention-agent/src/logging/engine.rs`, `logging/layer.rs`, `config/files.rs` and `Cargo.lock`), together with 39 other files outside `docs/` (tests, the test bench, the workflows, the wheel recipe, scripts, tools and the READMEs). The last of the product changes is `f8b35c68` (the lock file), and it is before Mac round 8. From round 8 on, no Rust source, lock file or packaging file changed: stage `Q00b` of round 9 shows 0 files. The commits after `3772a2e8` change docs and evidence only (`round9/docs-only-since-round9.txt`).",
)

# ---- the cuts

edit(
    "the count of removed lines",
    "4,406 in the seventh, 4,407 in the eighth)",
    "4,406 in the seventh, 4,407 in the eighth, 4,408 in the ninth)",
)

# ---- how to repeat

edit(
    "the scripts to repeat",
    "`final-rerun6.sh.txt` and `final-rerun7.sh.txt` are the seven Mac rounds.",
    "`final-rerun6.sh.txt` and `final-rerun7.sh.txt` are the first seven Mac rounds, and `final-rerun8.sh.txt` and `final-rerun9.sh.txt` are rounds 8 and 9. `scripts/linux-win.sh.txt`, `linux-win-inner.sh.txt` and `linux-win-stages.sh.txt` run the Windows-target checks of `windows-run1/` and `windows-run2/`. `scripts/objcopy-repro.sh.txt` made `objcopy-unstripped-build.txt`.",
)


def apply(text: str) -> str:
    for name, old, new in EDITS:
        if new in text:
            continue
        if old not in text:
            sys.exit(f"edit {name!r}: neither the old nor the new passage is in the README")
        if text.count(old) != 1:
            sys.exit(f"edit {name!r}: the passage is there {text.count(old)} times")
        text = text.replace(old, new, 1)
    return text


def main() -> None:
    text = README.read_text(encoding="utf-8")
    once = apply(text)
    if apply(once) != once:
        sys.exit("the second pass changed the text: the edits are not stable")
    if once == text:
        print("nothing changed")
        return
    README.write_text(once, encoding="utf-8")
    print("README written")


main()
