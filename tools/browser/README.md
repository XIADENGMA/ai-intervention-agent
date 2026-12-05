# Browser tests of the page

These scripts drive the Rust page (`crates/aiia-ui`, built to WebAssembly) in Chromium and WebKit with Playwright. Each script prints one line for each check and a last line `N of M checks pass`. `run-all.sh` runs them all and sums up.

## What a script needs

| Script | Rust server | Python oracle |
| --- | --- | --- |
| `s11_story.mjs` | yes | no |
| `s1b_server.mjs`, `s8_notify.mjs`, `s9_settings.mjs`, `g_page_c.mjs` | yes | yes |
| every other `s*.mjs` and `g_*.mjs` | no | yes |

The Python product is no longer in this branch. The oracle is that product at the tag `python-oracle-final`. A script that compares the Rust page with the old page starts the oracle from a worktree of the tag. Make the worktree once and keep it:

```text
git worktree add /private/tmp/aiia-oracle python-oracle-final
export AIIA_ORACLE_ROOT=/private/tmp/aiia-oracle
export AIIA_ORACLE_PYTHON=/Users/xiadengma/Downloads/arch/ai-intervention-agent-rust/.venv/bin/python
```

`AIIA_ORACLE_PYTHON` is a Python that has the packages of the oracle. A worktree of the tag has no `.venv`, so use the one of the main checkout.

A script that needs the oracle and finds none prints `skipped:` with these steps and exits with status 0. A skip is not a pass. `run-all.sh` lists it as skipped and does not count it as a failure.

`s11_story.mjs` is the one that runs on the Rust server alone. It plays the session of one person from an empty page to a settings change and reads the server after each step.

## Prerequisites

1. `cargo xtask build-ui` writes the build of the page. Then `cargo build -p ai-intervention-agent` makes a binary that holds it. The scripts find the binary through `AIIA_RUST_BINARY`, `--binary` or the debug binary of `CARGO_TARGET_DIR`.
2. Playwright 1.64.0 in `PLAYWRIGHT_DIR`, which is `/private/tmp/aiia-pw` by default. `tools/ui-dev/README.md` has the steps.

## Commands

```text
node tools/browser/s11_story.mjs [--engine chromium,webkit] [--binary PATH] [--out FILE]
node tools/browser/s3_tabs.mjs --engine chromium
tools/browser/run-all.sh [--engines chromium,webkit] [--only s1_foundation,s2_live] [--skip s1b_server] [--work DIR]
```

Every script takes `--engine`. A script gets its own work folder from `AIIA_BROWSER_WORK`, so two runs never share a state directory. The scripts must not run at the same time: the oracle answers 429 to a client that asks too fast.

## Frames in Chromium

Chromium gave a page between 10 and 35 frames a second on the Mac that ran these scripts, and the rate changed from minute to minute. WebKit on the same Mac gave 54 to 60. I did not find what sets the rate of Chromium. `docs/rust-rewrite/evidence/final/s10-frame-rate/` has the measurements.

`s10_theme.mjs` samples the sprout loop at every frame in its checks I-03 and I-04. The loop runs at 12 fps, so a page that gets fewer than about 24 frames a second (twice the rate of the loop) can skip frames. The old page and the Rust page then draw different sets of frames, and the checks fail with no change in either page. Without a flag, the Chromium half of the script failed in each of three runs in a row, and in the full run before them. So `s10_theme.mjs` starts Chromium with `--disable-frame-rate-limit`, in `launchOptions`. A page that draws then gets its frames back to back (7,000 a second in a test page that draws a canvas at every frame).

With the flag, the script passed every Chromium run in the state of the Mac that made it fail: three runs, each with 59 frames in both pages and all 59 equal. Under 12 busy loops and a load of 25 to 30 it passed two of three runs. In the third, the old page lacked one frame in one theme, so a Mac that busy can still make a page or the sampler miss a frame. WebKit starts as before. No other script counts frames, and they start Chromium as before. `tests/test_browser_scripts_frame_rate.py` pins the flag, the single start of the browser and the figures of this section.

## Where the shared code is

`tools/ui-dev/lib.mjs` starts the servers, the proxy in front of the oracle and the browser. `tools/ui-dev/README.md` lists what it gives you.
