# Brief: finish the test gaps of the local images (third run: close the last two files) (continuation)

Slice name: `gap-images`. Branch: `rust-rewrite-gap-images`. This continues `g-images.md`. Read `g-images.md` first in full. It holds the goal, the method ("How to close one file"), the limits, the rules and the report form, and all of them still hold. This brief changes the list of files and says what the first run left.

## What the first run did

Two runs ended on their time limits. The first closed eight files and left their judgment rows in `judgments.d/gap-images.tsv`. The last run recorded three route scenarios (`images_routes_hidden`, `images_routes_indexes`, `images_routes_serve`), three MCP scenarios (`mcp_images_all_refused`, `mcp_images_modern_roots`, `mcp_images_remote_only`) and wrote `tests/images_routes_seams.rs`. A WIP commit (`git log --grep='wip(gap-images)'`) holds them and none of it is known to pass. Step 1: `cargo check --all-targets -p ai-intervention-agent`, then `cargo xtask contract verify images_routes_hidden images_routes_indexes images_routes_serve`, then `cargo xtask contract mcp-verify mcp_images_all_refused mcp_images_modern_roots mcp_images_remote_only`, then `cargo test -p ai-intervention-agent --test images_routes_seams`. A scenario that fails on Rust is a finding: say whether Python or Rust is right before you change anything, and list a real difference in `contract/pending.d/gap-images.txt` only when you cannot fix it in the time you have. Then close the two files, one judgment row each, and write the final report. The brief names no time to do more: finish these two.

## Files that are left

2 files, 60 cases. Judge only these files.

| File | Cases | Status now | Evidence now | Hint from the first pass |
| --- | ---: | --- | --- | --- |
| `test_local_images_mcp_r726.py` | 31 | gap | none | roots capability and local image wiring; mcp_call_local_image_paths is pending |
| `test_local_images_routes_r726.py` | 29 | partial | scenario:tasks_read_image_bad_index; vector:tasks_read_routes | serving a posted image needs POST /api/tasks; needs the tasks-write routes |

The last two columns come from the first pass of the inventory, before most slices merged. Treat them as hints. Read the evidence that exists now before you build a new lock. Run `python tools/cutover/run.py stale` to see which judgments new evidence may have overtaken.

## Judgments and the report

Write one row per file to `docs/rust-rewrite/cutover/judgments.d/gap-images.tsv` (the header of `judgments.tsv`, never edit `judgments.tsv` itself) and one paragraph per file to `docs/rust-rewrite/api/gap-images.md`. Log choices with `AIIA_SLICE=gap-images tools/decide.sh`. Write each judgment row as soon as the file is closed, not at the end: the run can end on its time limit, and a lock without a row is lost to the inventory.
