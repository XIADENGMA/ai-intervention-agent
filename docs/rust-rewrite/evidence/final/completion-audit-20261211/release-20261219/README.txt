Release 2.0.1, the required check, the old alerts and branches: evidence of 2026-12-19
======================================================================================

What this folder shows: the six tasks that the owner gave on 2026-12-19, after the work of 2026-12-18 was accepted, and the checks of
them. Plain text, one file for each topic. The format follows `../release-20261218/`. The files of the earlier folders are not touched.
Times are UTC. A commit cannot hold the result of its own run: the runs of GitHub on the commit of this folder are on the Actions page.

The tasks
  1  Release 2.0.1. Done. The tag v2.0.1 (annotated) points at e9bb0fbc. The Release run 50496338482 is green. PyPI has five wheels,
     the GitHub Release has the five wheels, the VSIX and the sigstore bundle, Open VSX has 2.0.1, and `uvx` runs the published package.
  2  The check `tools` is required on main. Done. The ruleset `main protect` (id 13994112) has a third rule now. A push of a commit
     without a passing `tools` is refused, and the flow of docs/workflow.md (develop, green, main) was run end to end.
  3  The 138 old code scanning alerts. Done. All 138 are dismissed, each with a reason and a comment that names the cause. Open alerts: 0.
  4  The request to GitHub Support. Not sent, by the owner's decision on 2026-12-19: the owner judged that the earlier clean-up is enough
     and that GitHub refreshes the list of contributors by itself. The list already shows two names (finding e).
  5  The old remote branches ci/pins-followup and deps/integration-dryrun. Done. Both are deleted from origin after the check that main
     holds their content. Their tips stay in this clone under refs/backup/removed-remote-branches/.
  6  CITATION.cff. Done. The file is deleted together with the code, the tests and the doc lines that kept it in step (commit 73d495a1),
     before the version was bumped, so 2.0.1 does not carry it.

Commits of the day that belong to these tasks
  73d495a1  Task 6: CITATION.cff and the code that kept it in step (scripts/bump_version.py now keeps eight files).
  e9bb0fbc  Task 1: version 2.0.1 in the eight files, and the CHANGELOG section of 2.0.1. This is the commit that the tag names.
  8bc46292  Task 2: docs/workflow.md (and zh-CN) tell how a commit reaches main now; the release checklist and the recovery page point to it.
  cc022d63  The first version of this folder.
  018b4779  Finding a: the workflow Bump Version is deleted, with its inventory row, its test entries and the bullet in docs/workflow.md.
  896df897  The decision trail has the clean-up of caches, old workflow runs, the stray tag 1.4.13 and the old local branches.
  c46857c1  Finding g: `strip = "none"` for build scripts and proc macros in Cargo.toml, with the numbers in objcopy-build-override.txt.
  The Tests run of GitHub for 73d495a1 is green (run 50492773505, with CodeQL and Scorecard). For e9bb0fbc, the runs of Tests, CodeQL,
  RustSec, Scorecard, the VS Code extension and the manual dry run of release.yml (run 50494521930) are green.

Files
  release-run.txt, release-verify.sh.txt
                          Task 1: the Release run (every job with its times), the tag, PyPI (five wheels, sha256, latest), the GitHub Release (assets),
                          the wheel of the Release against the wheel on PyPI (same sha256), Open VSX, and `uvx ai-intervention-agent@2.0.1 --version`.
                          release-verify.sh.txt is the script that read all this back. It changes nothing.
  gates.txt, release-gates.sh.txt
                          Task 1: the local gates of the release checklist (step 2) on e9bb0fbc. `make ci`, `cargo xtask contract mcp-verify --slow` and
                          `make dependency-audit` all exit 0. The full log has 8,000 lines, so this file keeps the lines that say what ran and how it
                          ended. It also says why the log holds five `rust-objcopy` warnings (this Mac, not the product) and shows a clean replay.
  ruleset-before.json, ruleset-after.json, rules-effective-on-main.json, ruleset-apply.sh.txt
                          Task 2: the ruleset before and after (read back from GitHub after the change), the rules that GitHub applies to main, and the
                          script. After the change, id, name, target, enforcement, conditions, source and the (empty) bypass list are equal to the
                          ones before, and the rules are the old two plus `required_status_checks` with the context `tools` of GitHub Actions
                          (integration id 15368). `current_user_can_bypass` is `never`. The two ruleset files are what GitHub returned, with an indent
                          and without the key `_links` (two page addresses): the link test of the repository reads such an address as a link into it.
  flow-test.txt           Task 2: one commit (8bc46292), three pushes. To main at once: refused (GH013, `Required status check "tools" is expected`).
                          To develop: Tests starts. To main after `tools` turned green: accepted, with three other jobs of the run still going.
                          The address of the repository is written <repo> in it, for the same reason.
  alerts-dismissed.tsv, dismiss-log.tsv, dismiss_alerts.py.txt
                          Task 3: the 138 alerts (number, tool, rule, path, line, group, reason, time), the log of the API calls (two calls failed once with
                          `TLS handshake timeout` and went through on the second run), and the script. 132 alerts are of CodeQL and six of Scorecard.
  branches.txt, branches-check.sh.txt
                          Task 5: the tip and the single commit of each branch, whether main holds the same content, the lines that main does not have
                          and why, the pull requests (none) and the heads of origin after the delete (main only). Run on 2026-12-19 after the bump,
                          so files that the bump changed show as different.
  objcopy-build-override.txt
                          Finding g: the `rust-objcopy` warning for build scripts, why cargo printed it again in every build, the two `build-override`
                          tables of Cargo.toml that end it, the whole gate in a shell without the variable of rustup (exit 0, no warning, 414 test
                          results ok, pytest 6,918 passed), and the release binary built with and without the variable.

Findings on the way
  a  `Bump Version` (.github/workflows/bump_version.yml) pushes its commit to the branch it runs on. On main, the ruleset refuses that
     push now, and a push made with the token of a run starts no workflow, so the commit cannot get `tools` on another branch either.
     The workflow has never run (no run in the history), the cutover inventory keeps it (files.tsv), and the release checklist bumps by hand.
     I left the workflow as it is and said so in docs/workflow.md, and asked the owner. Later the same day the owner chose to delete it. The
     commit that does so is 018b4779: it removes the file, its inventory row, two test entries and the bullet in docs/workflow.md,
     and the decision trail has a row for it.
  b  A commit that changes only LICENSE or files under .github/ISSUE_TEMPLATE/ never starts Tests (paths-ignore, which
     tests/test_workflow_paths_ignore_r181.py holds in place), so `tools` never reports and main refuses such a commit. It is in docs/workflow.md.
  c  `uvx ai-intervention-agent@2.0.1` failed on this Mac at first: uv uses the Aliyun mirror here (~/.config/uv/uv.toml), and ten minutes
     after the upload the mirror listed 2.0.0 and no 2.0.1. `--refresh` does not help. With `--default-index https://pypi.org/simple` the
     package installs and prints `ai-intervention-agent 2.0.1`. Step 7 of the release checklist says so now.
  d  The 138 alerts by cause. 36 are in Python files that the 2.0.0 rewrite deleted ("won't fix": the alert cannot close by itself).
     36 are in product code, packages/vscode/webview-ui.js: 33 js/remote-property-injection or js/prototype-polluting-assignment
     (plain `{}` maps keyed by task ids, which the user's own server makes, so a key such as `__proto__` needs a hostile server) and
     three js/xss-through-dom (URLs pass normalizeUrl() first). These 36 are dismissed as accepted risk, not fixed, and the comment of
     each alert says so. 55 are in test code. Six are Scorecard alerts about the repository (branch protection, a vendored binary, code
     review, CII badge, vulnerabilities, fuzzing). Five are single cases: web_ui.html (false positive, the replace is global), prism.js
     (vendored), scripts/precompress_static.py (the chmod to 0644 is meant), tools/ui-dev/lib.mjs (a dev tool) and
     scripts/package_vscode_vsix.mjs (a build script).
  e  The list of contributors, measured on 2026-12-19 before the decision of Task 4: XIADENGMA (2659) and dependabot[bot] (60). The
     account cursoragent is not in it. The refs refs/pull/6/head and refs/pull/7/head still hold commits of "Cursor Agent". Only GitHub
     can remove a pull request ref.
  f  Kept on purpose when this folder was written, as the owner had not asked for them to go: the local refs refs/backup/pre-rewrite/*
     and refs/backup/removed-remote-branches/*. Later the same day the owner asked for the first group to go. It is deleted, and a bundle
     outside the repository restores it (the row of the clean-up in decisions.tsv says how). The second group stays.
  g  The `rust-objcopy` warning came back in every build on this Mac, also in a build that had changed nothing: cargo strips a build script
     by default, kept the warning of that strip in the fingerprint of the unit, and printed it again. Cargo.toml sets `strip = "none"` for
     build scripts and proc macros now (`build-override`, dev and release), so `make ci` prints no such warning, with or without the variable
     of rustup. The strip of the product binary is not part of it and still needs the variable on this Mac. The last paragraph of gates.txt
     has the proxy the wrong way round; objcopy-build-override.txt corrects it.
  h  Three kinds of warning remain in the logs of GitHub. They come from tools that this project does not own, and nothing hides them.
     `[DEP0005] DeprecationWarning: Buffer()` in the Tests and Release jobs comes from actions/download-artifact (pinned, v8.0.2, the latest
     release when I looked). `npm warn deprecated @secretlint/secretlint-rule-preset-recommend` (and three more packages) comes from the
     unpinned `npx --yes @vscode/vsce` call of scripts/package_vscode_vsix.mjs: the latest vsce still depends on the old preset. The
     Scorecard upload says `'no file associated with this alert' is not a valid URI` for alerts that have no file.
