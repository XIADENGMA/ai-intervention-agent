# Status of the owner-decision list in `audit.md`

This table is a reading aid for the section 「需要用户决定的事」. It does not replace that section.

| # | Topic | Status now | Notes |
| --- | --- | --- | --- |
| 1 | Sign-off | closed | Owner approved through `ai-intervention-agent` |
| 2 | Commit / merge the 83-path `main` WIP | open, prep only | See `merge-prep-main-wip.md` and `port-checklist-main-wip.md`. Live text and untracked files still match the pack |
| 3 | First Rust release / version bump | open | Do not publish from this branch yet |
| 4 | Accepted intentional differences | recommended accept | No change in this audit |
| 5 | Keep dead Lottie JS hook | already kept | Recorded as decided |
| 6 | Python tool-stack leftovers | recommended leave | No change |
| 7 | Windows runtime coverage | open | Cross-compile exists; real Windows test still absent |
| 8 | VS Code host rewrite | open | Host stays TypeScript for now |
| 9 | B2/B3/B4 data-layer differences | recommended accept | Locked by tests |
| 10 | Fewer console diagnostics | recommended leave | No change |
| 11 | MCP wait window | recommended leave | Shared with the Python oracle |
| 12 | First GitHub workflow_dispatch | open | Needs a real GitHub run |
| 13 | Firefox in CI | recommended leave out for now | Optional runner exists |
| 14 | Platforms without a wheel | documented leave | Recovery docs already say so |
| 15 | wasm-opt 133 vs 134 | recommended keep CI on 133 | Local 134 notes are historical |
| 16 | Real desktop notifications elsewhere | open follow-up | Proven on this Mac; owner machine still useful |
| 17 | Release binary path-dependent sha256 | recommended leave | Behavior unchanged |
| 18 | Daily audit `--deny warnings` | recommended leave | Matches release gate |
| 19 | `TOTAL` = 600 s | accepted | Decision row 327 |
| 20 | Four documented refused-upload limits | accepted | Decision row 327 |

Separate from that numbered list: the toolchain pin stays at `1.100.1` by maintainer interim decision (`q1-toolchain-brief.md`).
