# Brief: finish the test gaps of the MCP server functions (second run: close the last file) (continuation)

Slice name: `gap-mcp`. Branch: `rust-rewrite-gap-mcp`. This continues `g-mcp.md`. Read `g-mcp.md` first in full. It holds the goal, the method ("How to close one file"), the limits, the rules and the report form, and all of them still hold. This brief changes the list of files and says what the first run left.

## What the first run did

The first run closed 14 of 15 files and wrote their rows in `judgments.d/gap-mcp.tsv`. It left no decision log and no page `docs/rust-rewrite/api/gap-mcp.md`: write both for the whole slice, one paragraph per file, and log the choices with `AIIA_SLICE=gap-mcp tools/decide.sh`. The last run wrote `tests/gap_mcp_functions.rs` (725 lines) and `tests/gap_mcp_service.rs` (268 lines) for `test_server_functions.py` and left them in a WIP commit (`git log --grep='wip(gap-mcp)'`). None of it is known to compile or pass. Step 1: `cargo check --all-targets -p ai-intervention-agent`, then run the two test targets. The service-client slice is merged now, so the cases that call the service manager inside the integration cases can run against the real client of the Web UI. Close the file with one judgment row and write the final report.

## Files that are left

1 files, 207 cases. Judge only these files.

| File | Cases | Status now | Evidence now | Hint from the first pass |
| --- | ---: | --- | --- | --- |
| `test_server_functions.py` | 207 | partial | vector:mcp_options; vector:mcp_settings; vector:mcp_response; mcp:mcp_call_blank_message; mcp:mcp_call_oversize_message | service_manager calls inside the integration cases are not recorded; needs service-client |

The last two columns come from the first pass of the inventory, before most slices merged. Treat them as hints. Read the evidence that exists now before you build a new lock. Run `python tools/cutover/run.py stale` to see which judgments new evidence may have overtaken.

## Judgments and the report

Write one row per file to `docs/rust-rewrite/cutover/judgments.d/gap-mcp.tsv` (the header of `judgments.tsv`, never edit `judgments.tsv` itself) and one paragraph per file to `docs/rust-rewrite/api/gap-mcp.md`. Log choices with `AIIA_SLICE=gap-mcp tools/decide.sh`. Write each judgment row as soon as the file is closed, not at the end: the run can end on its time limit, and a lock without a row is lost to the inventory.
