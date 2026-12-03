# Brief: finish the test gaps of the local images (fourth run: the last file) (continuation)

Slice name: `gap-images`. Branch: `rust-rewrite-gap-images`. This continues `g-images.md`. Read `g-images.md` first in full. It holds the goal, the method ("How to close one file"), the limits, the rules and the report form, and all of them still hold. This brief changes the list of files and says what the first run left.

## What the first run did

Three runs ended on their time limits. Nine of the ten files are closed and merged or committed, with rows in `judgments.d/gap-images.tsv`. The routes file `test_local_images_routes_r726.py` was closed in the last run. One file is left: `test_local_images_mcp_r726.py` (31 cases). The three MCP scenarios `mcp_images_all_refused`, `mcp_images_modern_roots` and `mcp_images_remote_only` are recorded and committed; the last run began `tests/mcp_local_images_flow.rs` and left it in a WIP commit (`git log --grep='wip(gap-images)'`), not known to pass. Step 1: `cargo test -p ai-intervention-agent --test mcp_local_images_flow` and `cargo xtask contract mcp-verify mcp_images_all_refused mcp_images_modern_roots mcp_images_remote_only`. Then close the file: one judgment row, a paragraph in `docs/rust-rewrite/api/gap-images.md`, and the final report. Finish within 45 minutes.

## Files that are left

1 files, 31 cases. Judge only these files.

| File | Cases | Status now | Evidence now | Hint from the first pass |
| --- | ---: | --- | --- | --- |
| `test_local_images_mcp_r726.py` | 31 | gap | none | roots capability and local image wiring; mcp_call_local_image_paths is pending |

The last two columns come from the first pass of the inventory, before most slices merged. Treat them as hints. Read the evidence that exists now before you build a new lock. Run `python tools/cutover/run.py stale` to see which judgments new evidence may have overtaken.

## Judgments and the report

Write one row per file to `docs/rust-rewrite/cutover/judgments.d/gap-images.tsv` (the header of `judgments.tsv`, never edit `judgments.tsv` itself) and one paragraph per file to `docs/rust-rewrite/api/gap-images.md`. Log choices with `AIIA_SLICE=gap-images tools/decide.sh`. Write each judgment row as soon as the file is closed, not at the end: the run can end on its time limit, and a lock without a row is lost to the inventory.
