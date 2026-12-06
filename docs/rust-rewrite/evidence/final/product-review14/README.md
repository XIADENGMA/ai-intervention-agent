# Round 14: the product at the tip, read against the oracle

The one requirement of the rewrite is that behavior did not change. Rounds 1 to 3 read the areas of the code at earlier commits. Round 14 asked for something that no round had asked for: take the product at the tip (commit `40dfe6a4`) and find an input on which the Rust program and the Python program differ, or on which the Rust program is unsafe, crashes or hangs. The product source has not changed since commit `3772a2e8`.

I added this part to round 14 myself. The user had asked for a review by GLM 5.3, Muse Wonder 1.0 and DeepSeek V4.1 Flash. I used the same three jobs for two briefs: part A (the Firefox guard test and its records, in `evidence/final/firefox/README.md`) and part B (this folder). I did this because the Firefox work had already been read in four rounds, and no vendor other than Claude had read the product as a whole since the final verification. The user can ask for the part B jobs to be dropped from the record; nothing else depends on them.

## What the reviewers had

- The oracle: the tag `python-oracle-final`, checked out read-only.
- The release binary of the tip (the sha256 of the file begins `8a5e0e34`).
- A harness, `evidence/final/scripts/pair.py.txt`, that starts both servers side by side, each with its own state folder, sends the same input to both and compares the answers after the noise that the contract tool also removes (ports, nonces, state paths, clock values, `Date`, `Server`, `Content-Length`, `Connection`). It also runs an MCP session of each program over stdio and `--print-config` of both.
- The brief, made by `evidence/final/scripts/make-brief-r14.py.txt`. It lists what not to report: every row of the two tables of known differences in `docs/rust-rewrite/audit.md`, every accepted row of `docs/rust-rewrite/decisions.tsv`, the page itself, Windows and the release workflow. It forbids `cargo`, a browser and Docker, and it limits each command to 2 minutes.

## Who answered

| Reviewer | End of the job | Result |
| --- | --- | --- |
| GLM 5.3 | Finished (exit 0) after 1,370 s. | Would sign off. About 140 paired probes. 3 findings, all P3 (`evidence/reviews/round14-product-glm.md`). |
| Muse Wonder 1.0 | Finished (exit 0) after 978 s. | Would sign off, with the reservations in its "Not reviewed". No finding that is outside the known differences. 6 rows in its garbage table (`evidence/reviews/round14-product-muse.md`). |
| DeepSeek V4.1 Flash | Cut off at about 31 minutes, with no exit file. | The findings file that it wrote is its report, so it has no verdict: 2 findings, both P3, and a garbage list (`evidence/reviews/round14-product-deepseek-partial.md`). |

The job of DeepSeek was cut off by me, not by its timer. I started the jobs as background shells of my own session, and the shells were aborted when my turn ended, after 31 minutes. The launcher limit of this job was 45 minutes. Two jobs of part A (GLM and DeepSeek) were cut off in the same way. I did not run any of the three again. The findings files were last written at 23:50, 23:54 and 00:05 (8, 12 and 23 minutes after the start of the three jobs, at 23:42), and the stop was at 00:13. A reader who wants a full report of these three can ask for it. Long jobs after this point are started with `evidence/final/scripts/detach.py.txt`, which puts a job in a session of its own, so the end of a turn does not stop it.

## What they found

No reviewer found a defect. Every item is a difference that no known client depends on, and each one is recorded as a known difference (the rows of the table in `docs/rust-rewrite/audit.md` that carry the label of round 14, and `docs/rust-rewrite/decisions.tsv`). I checked each item myself before I wrote it down.

| Item | Raised by | What I found when I ran it | Class |
| --- | --- | --- | --- |
| Reason phrases: `Not Found`, `Bad Request`, `Method Not Allowed` (Rust, hyper) against `NOT FOUND`, `BAD REQUEST`, `METHOD NOT ALLOWED` (oracle, Werkzeug) | GLM F1, the tables of Muse and DeepSeek | True. `status-lines-and-event-stream.txt`. The status code, the headers and the body are equal. HTTP/2 has no reason phrase, and HTTP/1.1 clients do not read it. | Known difference, P3 |
| The size of a chunk of the event stream is written in upper case hex by Rust (`D`) and in lower case by the oracle (`d`) | GLM F2 | True. `status-lines-and-event-stream.txt`, last two lines. Both are valid (RFC 9112: the digits are case insensitive), and the chunk is the same 13 bytes. | Known difference, P3 |
| A request with version 1.0 gets a status line with version 1.0 from Rust and version 1.1 from the oracle | GLM F3, Muse | True. `status-lines-and-event-stream.txt`. DeepSeek wrote the two programs the other way round. That is a mistake in its table, and the file shows it. | Known difference, P3 |
| Malformed requests: 27 of 30 inputs differ in the text of the status line or in the size of the body | All three | True. `garbage-http.txt`. Five of the 27 differ only in the case of the reason phrase. The rest are in three groups: inputs that the parser of Werkzeug accepts and hyper refuses with an empty 400 (a negative, a non-numeric, a wider than 64 bits or a different second `Content-Length`, a NUL byte in a header value, a header line without a colon, a space before the colon); inputs that hyper accepts and Werkzeug does not (100 headers: Werkzeug allows 99 and refuses 100, hyper allows 100 and refuses 101; a blank line before the request line, which Werkzeug does not answer; `Upgrade: websocket` on a plain route, which Werkzeug answers with 400); and inputs that both refuse with another text (version 9.9: 400 against 505; the HTTP/2 preface: no reply against 505; a NUL byte in the path: 400 against 404; more than 100 headers: an empty 431 against a 431 with a text). | Extends the known difference B2 (`decisions.tsv:119`), P3 |
| The text of a TOML error on stderr of `--print-config`, and the format of the log lines there | Muse | True. `print-config-errors.txt`. stdout and the exit code are equal. The Rust program writes the line format of `tracing` and the text of `toml_edit`. The oracle writes its own line format and the text of `tomlkit`. | Known difference, P3 (the contract harness does not compare stderr, `decisions/mcp-wire.tsv:6`) |
| The warnings about a bad Bark setting: Rust writes them into the logs of the Web UI when it starts, the oracle prints them on `--print-config` | DeepSeek F1, a guess of GLM | True. `bark-placement.txt`. At a save of the notification settings both write the warnings into `recent-logs` (the oracle in Chinese, Rust in English), and both answer the save with the same body. | Known difference, P3 |
| An installed wheel carries the binary only, so the Rust program finds no `config.toml.default`, and `GET /api/system/open-config-file/info` lists one path where the oracle lists two | DeepSeek F2 | True by reading: `find_default_config_template` in `crates/ai-intervention-agent/src/config/paths.rs` looks beside the executable and in the checkout, and `packaging/pypi/pyproject.toml` ships no data file. The first path is the default target of the open call in both programs (`target = allowed_paths[0]` in the oracle), so only a request that names the template itself is affected. | Extends decision 113, P3 |
| A task snapshot with `NaN` in one task: Rust quarantines the whole file, Python skips that task | DeepSeek | Known. The `NaN` is the first case of the known difference D1, and the restore files are in it (`decisions/tasks.tsv:15`). `crates/ai-intervention-agent/tests/tasks_restore_divergence.rs` pins the Rust side. | Known difference, P3 |

## What I ran myself

Each file is the whole output of the probe, with a header that says what it asked and which script made it (the scripts are in `evidence/final/scripts/`, with the ending `.txt`).

| File | Probe | Result |
| --- | --- | --- |
| `static-routes.txt` | 15 static paths, 18 header sets each, GET and HEAD, conditional requests with the ETag of each side | 0 pairs differ |
| `tasks-grid.txt` | 227 bodies of `POST /api/tasks`, and the read, the list and the close of each task that both accepted | 1 case differs: an integer wider than 64 bits (the known difference D1) |
| `sse-resume.txt` | 136 requests of the event stream with a resume position (35 values in four forms, 6 other spellings, HEAD, OPTIONS) | 0 differ, and 72 of them carried at least one event |
| `mcp-cancel-and-progress.txt` | the cancel notification of MCP with a float id, a reason, an unknown id, a null id and no parameters; two kinds of `progressToken`; the raw log is in `mcp-cancel-and-progress-raw.txt` | 7 of 7 equal after the noise is removed. These are the cases that the run of Muse did not finish (its script hit its time limit). |
| `garbage-http.txt`, `status-lines-and-event-stream.txt`, `print-config-errors.txt`, `bark-placement.txt` | The items of the table above | See the table |
| `../firefox/rule-corpus-round14.txt` | The new fetch and launch rules of the guard test against the old ones, over 2,484 JavaScript files | The same findings on every file (this one belongs to part A) |

## What nobody looked at

These are the "Not reviewed" lists of the three reports, and what I did about each.

- Two MCP processes that start together and share one Web UI, the start lock, and a takeover of the lease: read in round 3 at an earlier commit (`decisions.tsv:133`), and the Rust suites hold lease tests (for example `crates/ai-intervention-agent/tests/web_lease_routes.rs`). Not read again in round 14.
- The request of the server for the roots of the client during a call with a local image: pinned by the golden conversations only.
- A huge body, a huge header, many connections and a slow body: the limits of the body are in the golden scenario `tasks_write_body_limits`. The other three were not probed by anyone.
- Two writers of `config.toml` at the same time, and a torn write: not probed in round 14. A structural test pins that every write goes through one helper (`crates/ai-intervention-agent/tests/config_atomic_write.rs`), and round 3 read the data layer (`decisions.tsv:146`).
- The bulk of the data area (the catalog of skills, the contents of the language files, the shapes that a config takes after a save): the contract vectors and the golden scenarios cover them, and no reviewer read them again.
- The page in real browsers, Windows and the release workflow were out of the scope of this part.
