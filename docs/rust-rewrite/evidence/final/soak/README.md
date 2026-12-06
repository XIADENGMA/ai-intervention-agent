# Soak test of the Rust server

Three runs of the release binary under steady churn on one Mac, a six minute probe, and a test that finds what the RSS steps are.
Run 1 (20 minutes) failed one rule. Run 2 (60 minutes) passed all 19. Run 3 (30 minutes, with a second figure for the memory) passed all 19, and the second figure is flat.
The RSS of the server moves up and down by 8 MB. That is one block of memory that the brotli encoder takes for each page that is sent compressed. It is not a leak.
This folder is evidence of memory, threads, open files and answers over up to an hour. It is not a load test and not a proof that no leak exists.

## What the driver does

`soak.py.txt` is the driver of runs 2 and 3 and of the probe. `soak-run1.py.txt` is the driver of run 1: the same file without the plateau rule and without the table of the highest RSS of each five minutes. It uses the Python 3 standard library only.

1. It starts the server in a room of its own: `HOME`, `TMPDIR` and the config file are under `<out>/room`. The server listens on a free loopback port.
2. For the load phase it runs five kinds of churn at the same time, with a fixed seed (`--seed 1`, the default):
   - a task is created and answered every 1.25 s (one answer in five has a 128 x 128 noise picture of about 49 KB that does not compress; the others are text);
   - an event stream is opened and closed about 2.8 times a second (a third by a reset, a third by a graceful close, a third just closed);
   - one of seven static paths is read with `Accept-Encoding: br, gzip`, about 3.2 times a second (the paths are `/`, a script, a locale file, the manifest, the icon, the offline page and the style sheet);
   - the config file is edited every 5 s (`sound_volume` flips between 80 and 81), and the driver checks that the server serves the last value;
   - 10 event streams stay open for the whole run and are read to the end.
3. Then all churn stops for a cool-down. The 10 streams stay open. Then the server gets SIGTERM.
4. Every 10 s the driver samples the RSS and the threads of the server. Every 30 s it also reads the open files, the task counts and the subscribers.

The commands (`<dir>` is a folder of the run, `<binary>` the release binary):

```
python3 -B -u soak.py --binary <binary> --out <dir>/run1 --minutes 20 --cool 3 --streams 10
python3 -B -u soak.py --binary <binary> --out <dir>/run2 --minutes 60 --cool 3 --streams 10
python3 -B -u soak.py --binary <binary> --out <dir>/run3 --minutes 30 --cool 2 --streams 10
python3 -B -u soak.py --binary <binary> --out <dir>/probe3 --minutes 6 --cool 1 --streams 10
```

## Setup

| Item | Value |
|---|---|
| Machine | Apple M3 Max, 16 cores, 64 GB, macOS 27.2.1 (Darwin 27.2.0), arm64 |
| Binary | release build, `ai-intervention-agent 1.9.2`, sha256 `8a5e0e3496db1815668e7928486870ffcfe052fd9f2985cd71dfe7f2d127732b`, built on 2026-12-05 12:15 after commit `3772a2e8` |
| Rust sources | no change from `3772a2e8` to the commit of this record: `git diff --stat 3772a2e8 HEAD -- crates Cargo.toml Cargo.lock rust-toolchain.toml xtask` is empty |
| Rules | fixed in `RULES` of the driver before run 1. One rule was added after run 1 and before run 2 (see below). Nothing changed after that. |

## The rules and what each run did

The names of the rules are the names that the driver writes.

| Rule | Run 1 (20 min) | Run 2 (60 min) | Run 3 (30 min) |
|---|---|---|---|
| the server ran to the end of the cool-down | pass | pass | pass |
| the server stops on SIGTERM within 20 s with exit code 0 | pass | pass | pass |
| no task step was refused | pass | pass | pass |
| every task that was created was answered | pass | pass | pass |
| the stream churn had no bad answer or error | pass | pass | pass |
| the open streams were never closed by the server and never stalled | pass | pass | pass |
| static files answered 200 (or the 404 of an unknown file) without error | pass | pass | pass |
| every config edit was written | pass | pass | pass |
| the server serves the value of the last config edit (hot reload) | pass | pass | pass |
| the server keeps no file or folder of any size in its room but the config file | pass | pass | pass |
| the RSS slope in the second half of the load is under 100.0 KB/min | **FAIL**: slope 167.0 KB/min (whole load: 216.2) | pass | pass |
| the highest RSS of the last third of the load is under 3.0 MB above the highest RSS before it (a plateau, not a climb) | no such rule | pass | pass |
| the RSS after the cool-down is at most 1.1 times the RSS at the end of the load | pass | pass | pass |
| the RSS after the cool-down is within 20.0 MB of the baseline | pass | pass | pass |
| the subscribers are the open streams and nothing else | pass | pass | pass |
| the open files after the cool-down are those of the start plus the open streams | pass | pass | pass |
| the threads after the cool-down are those of the start | pass | pass | pass |
| the task counts add up and the store is bounded | pass | pass | pass |
| no warning, error or panic line in the log of the server | pass | pass | pass |
| **Rules passed** | **17 of 18** | **19 of 19** | **19 of 19** |

The name of the thread rule says "those of the start", and the rule allows more. The driver tests `end_cool["threads"] <= start["threads"] + RULES["threads_extra_after_cool_max"]` and the limit is 2 (`soak.py.txt`, lines 62 and 566). Each run started with 18 threads and ended its cool-down with 19, so each ended with one thread more than it started with. The names of the rules are the names that the driver wrote and are not changed here, because the reports of the runs carry them.

| Figure | Run 1 | Run 2 | Run 3 |
|---|---|---|---|
| Load, cool-down | 20 min, 3 min | 60 min, 3 min | 30 min, 2 min |
| Tasks created and answered | 968 (193 with a picture) | 2,885 (577 with a picture) | 1,446 (289 with a picture) |
| Event streams opened and closed | 3,382 | 9,932 | 5,928 |
| Static reads, answered 200 | 3,929 (56 MB) | 11,560 (164 MB) | 7,092 (101 MB) |
| Config edits | 236 | 705 | 357 |
| Bytes read by the 10 open streams | 4,079,070 | 12,216,440 | 6,112,250 |
| CPU time of the server | 0:07.19 | 0:15.24 | 0:07.66 |
| RSS of the idle server at the start (KB) | 15,136 | 15,152 | 15,168 |
| Baseline RSS (median, minutes 2 to 4 of the load, KB) | 32,368 | 34,712 | 34,648 |
| Highest RSS (KB) | 35,104 | 37,840 | 35,472 |
| RSS at the end of the load (KB) | 35,104 | 37,840 | 35,408 |
| RSS at the end of the cool-down (KB) | 26,832 | 37,840 | 35,424 |
| RSS slope, second half of the load (KB/min) | 167.0 | 31.9 | -3.6 |
| The same slope, from the samples within 4 MB of the highest RSS so far (KB/min) | 204.9 | 9.4 | -3.6 |
| Dips that the samples of 10 s caught after the first 2 minutes (runs of samples more than 4 MB below the highest RSS so far) | 1 (1 of 120 samples) | 17 (20 of 357 samples) | 1 (1 of 180 samples) |
| Depth of those dips, lowest and highest (KB) | 8,192 and 8,192 | 8,096 and 8,272 | 8,272 and 8,272 |
| Threads, start and after the cool-down | 18 and 19 | 18 and 19 | 18 and 19 |
| Open files, start and after the cool-down | 13 and 23 | 13 and 23 | 13 and 23 |
| Heartbeats sent by the server (see below) | 70 | 70 | 40 |

The heartbeat counter has the same value in the runs of every length. A stream gets a heartbeat when no event reaches it for 25 s. During the load a task event reaches every stream every few seconds, so no heartbeat is due. During the cool-down each of the 10 streams gets one every 25 s: 10 streams times 7 heartbeats in the 3 minutes of runs 1 and 2 is 70. The 2 minutes of run 3 give 40.

## Run 1 failed a rule, and the verdict of run 1 stays FAIL

The slope rule is a least-squares line over the second half of the load. Run 1 gave 167.0 KB/min against 100. The RSS of run 1 was not a line. After the first minute the highest RSS so far rose by 100 KB or more at these times (seconds from the start of the load): +0.2 MB at 357 s, +1.6 MB at 683 s, +0.3 MB at 713 s, +0.2 MB at 1,007 s, +0.3 MB at 1,037 s. In between it was flat. A line through steps reads as a slope.

I did not change the slope rule and I did not rerun run 1. The same numbers could come from a staircase or from a leak, so I added one rule that asks for the plateau directly (`hwm_growth_mb_max`: the highest RSS of the last third of the load is under 3 MB above the highest RSS from minute 2 to the start of that third), made the load three times as long, and wrote down what each reading predicts before I started. That file is `run2-prediction.txt`. It was written at 18:15:47 (CST), six seconds before run 2 started at 18:15:53 (CST). Both times are the birth times that the file system of the Mac holds for the file and for the folder of run 2 (`file-times.txt`). Run 2 has no clock inside its own files, so the order of the prediction and the run rests on those two birth times and on nothing else.

The dips of the RSS (below) are not the cause of the failure. Without the samples that are more than 4 MB below the highest RSS so far, the slope of the second half of run 1 is 204.9 KB/min, and still over 100.

## Run 2: the prediction and the result

| Reading | What it predicts for 60 minutes | What run 2 showed |
|---|---|---|
| A staircase of one-time steps (the allocator keeps what the biggest request needed, the stores are bounded) | The highest RSS of the last 20 minutes is less than 3 MB above the highest from minute 2 to minute 40. The slope in the second half is under 100 KB/min. The RSS after the cool-down is at most 1.1 times the RSS at the end of the load. | Growth 240 KB. Slope 31.9 KB/min. 1.00 times. All three hold. |
| A leak that grows with the work | The slope stays at or above 100 KB/min, and the highest RSS of the last 20 minutes is 3 MB or more above the highest before it. | Neither holds. |

The highest RSS of each five minutes of the load of run 2 (KB):

| Minutes | Highest RSS |
|---|---|
|  0 to 5  | 34,912 |
|  5 to 10 | 35,488 |
| 10 to 15 | 35,488 |
| 15 to 20 | 37,552 |
| 20 to 25 | 37,552 |
| 25 to 30 | 37,552 |
| 30 to 35 | 37,552 |
| 35 to 40 | 37,600 |
| 40 to 45 | 37,600 |
| 45 to 50 | 37,600 |
| 50 to 55 | 37,840 |
| 55 to 60 | 37,840 |

The one big step is +2.0 MB, in minutes 10 to 15. After it come steps of +48 KB (minutes 30 to 35), +240 KB (minutes 45 to 50). From minute 20 to minute 60 the highest RSS rose by 288 KB while the server handled about 1,923 tasks, 6,621 stream opens and 7,706 static reads (two thirds of the totals; the churn is steady).

## What the 8 MB steps are

The RSS of the server is not one level. In run 1, run 2 and run 3 it jumps between a high level and a level that is 8,096 to 8,272 KB lower, and comes back to the same high level. A dip is a run of consecutive samples that are more than 4 MB below the highest RSS so far. After the first two minutes (the warm-up and the first climb to the high level; the samples of those two minutes are not counted) run 1 has 1 dip (1 sample of 120), run 2 has 17 dips (20 samples of 357) and run 3 has 1 dip (1 sample of 180). A dip lasts about 2 s and the samples are 10 s apart, so most dips fall between two samples: the sampler of run 3, which looked every second, saw 35 dips in that run. The first version of this file counted every sample below the highest RSS of the whole run, which took in the climb of the first minutes (3 of 120 samples of run 1 and 28 of 357 of run 2), and said that run 1 and run 2 ended in different states. The states at the end are these. Run 1 ended its load at 35,104 KB, its highest level, and its cool-down in a dip at 26,832 KB, which is 8,272 KB lower. Run 2 ended its load and its cool-down at its highest level, 37,840 KB. The two values after the cool-down differ by 11,008 KB: 8,272 KB are the dip of run 1 and 2,736 KB are the difference between the highest levels of the two runs (35,104 KB and 37,840 KB).

I did not know what it was when I wrote the first version of this file, so I looked.

**The probe.** `probe3/` is a soak of 6 minutes (19 of 19 rules pass), with a sampler beside it (`probe/dip-probe-v1.py.txt`). The sampler reads the RSS every second. When the RSS moves by 4 MB or more between two samples it runs `footprint -p` and `vmmap -summary` at once and keeps both outputs (`probe3/sampler/`). `footprint` is the tool of macOS that reports what a process holds, in categories. Each row below is a dip: the RSS falls by about 8 MB, stays low for under two seconds, and comes back.

| Dip at (s) | Lasted (s) | RSS before, in the dip, after (KB) | Dirty memory in the dip and after (KB) | `Malloc Large` in the dip and after (KB) |
|---|---|---|---|---|
| 18.8 | 1.7 | 32,304 to 24,384 to 32,496 | 10,257 to 18,369 | 176 to 8,272 |
| 81.2 | 1.9 | 32,928 to 24,832 to 32,928 | 8,833 to 16,929 | 176 to 8,272 |
| 162.6 | 1.8 | 32,944 to 24,848 to 32,944 | 8,609 to 16,705 | 176 to 8,272 |
| 214.7 | 1.8 | 32,944 to 24,848 to 32,944 | 8,609 to 16,705 | 176 to 8,272 |
| 235.4 | 1.7 | 32,944 to 24,672 to 32,944 | 8,433 to 16,705 | 0 to 8,272 |
| 254.8 | 1.8 | 33,024 to 24,928 to 33,024 | 8,609 to 16,705 | 176 to 8,272 |
| 355.4 | 1.8 | 33,040 to 24,944 to 33,040 | 8,545 to 16,641 | 176 to 8,272 |

The first version of this table repeated the value of the dip in its column "RSS before". The generator read that value from the file of the rise and not from the file of the fall, and it was found by the reviews of round 13 (Muse F1, DeepSeek S1). The column now holds the RSS before the dip, read from the file of the fall, and the generator stops unless that value is more than 7,000 KB above the RSS in the dip.

At each dip the category `Malloc Large` holds one region of about 176 KB. A moment later it holds one region of 8,272 KB. The sum of the dirty memory moves by the same amount. So the process really holds 8 MB less in the dip. It is not a change in how the RSS is counted.

**The request.** `br-probe/` is a test against a fresh server (`probe/br-probe.py.txt`). It sends four requests, 2.1 s apart, for each case, and reads the RSS and the footprint before, during (every 20 ms) and 3 s after. The page route is rate limited, so the first try (`br-probe/superseded-first-try.txt`, 40 requests at 20 a second) got 3 answers of 429 for `/` and told nothing about it. This is the second try:

```
path                         accept-encoding status coding        bytes | rss before     peak rss 3s after | footprint before  3s after  Malloc Large 3s after
/                            identity           200 identity      97590 |      16064    16384        16384 |             4704      5008                   none
/                            gzip               200 gzip          15563 |      16384    17472        17472 |             5008      6048                   none
/                            deflate            200 deflate       15551 |      17472    17520        17520 |             6048      5728                   none
/                            zstd               200 zstd          31015 |      17520    19984        19984 |             5728      8128                   none
/static/css/main.css         br                 200 br            13801 |      19984    20016        20016 |             8128      8128                   none
/static/locales/en.json      br                 200 br             6497 |      20016    20016        20016 |             8128      8128                   none
/static/js/wasm/app.js       br                 200 br            16606 |      20016    20032        20032 |             8128      8128                   none
/manifest.webmanifest        br                 200 identity       1943 |      20032    20048        20048 |             8128      8128                   none
/api/config                  br                 200 identity        229 |      20048    20096        20096 |             8128      8128                   none
/api/tasks                   br                 200 identity        125 |      20096    20112        20112 |             8128      8144                   none
/                            br                 200 br            15944 |      20112    28864        28864 |             8144     15360                8272 KB
```

Only the last row makes the block: a page (`/`, 97,590 bytes of HTML) sent with `Accept-Encoding: br`. The static files that carry `br` come from the precompressed copies in the binary. The manifest and the two `/api/` routes are too small to compress (under 500 bytes). `gzip` and `deflate` of the same page leave nothing, and `zstd` leaves about 2.4 MB (the footprint of 5,728 KB goes to 8,128 KB, and `Malloc Large` stays at none).

**The code.** `crates/ai-intervention-agent/src/assets/compress.rs` compresses a page on the fly, as the Python server does with `flask-compress`. For `br` it calls `brotli::BrotliCompress` with quality 4 and a 4 MiB window (`lgwin: 22`, line 148) on the whole body, once per request. A window of 4 MiB asks for a ring buffer of that size, and the encoder keeps more tables beside it. That fits a block of 8,272 KB. I did not trace `malloc`, so the link between the code and the block rests on the probe above and not on a trace.

**What it means.**

- The high level of the RSS holds one such block that the allocator still has after the last page. A dip is the moment that the allocator gave the block back, and the next page asked for a new one about 2 s later. The high level is the figure to read.
- The plateau rule reads the highest RSS, so it ignores dips. The rule on the slope and the rule on the RSS after the cool-down read single samples, and a dip is 8 MB: it is 22 percent of the RSS, and the rule allows 10. In run 1 the cool-down started in a dip and the rule passed with a ratio of 0.76. I changed no rule after I saw this.
- The same encoder runs once for every page that is sent with `br`. With `br` and a page at the rate that the limiter allows, there is one block at a time. If several pages were asked at once, each would take its own block for the time of its compression. I did not measure that. The Python server uses the same library and the same settings. I did not measure its memory either.
- After the load stops, no page is compressed, so the block stays where it was: held (run 2) or given back (run 1, probe3).

## Run 3: the second figure

The prediction of run 3 is in `run3-prediction.txt`, written before the run (20:00:11 CST, item 4 reworded at 20:00:25, run started at 20:00:28; the three times are in `file-times.txt`, and the launch time that `vmmap` printed for the server of run 3, 20:00:28.208 CST, agrees with the last one: `run3/sampler/`). It defines `D(t)`, the sum of the dirty memory of all categories minus `Malloc Large`, read from `footprint` every 15 s (`run3/sampler/rss-footprint.tsv`, columns `dirty_total_kb`, `malloc_large_kb`).

| What A (bounded) predicts | Result |
|---|---|
| `Malloc Large` is under 1 MB or between 8 MB and 8.5 MB, and never above 8.5 MB | values: 0, 80, 176, 8,272 KB |
| The highest `D` of minutes 20 to 30 is at most 1,024 KB above the highest `D` of minutes 2 to 20 | 8,689 KB against 8,673 KB: growth +16 KB |
| The slope of `D` over minutes 10 to 30 is under 100 KB/min | 12.3 KB/min |
| The rules of the driver pass, except the one on the RSS after the cool-down (no prediction) | 19 of 19 pass (including that one) |

Verdict: A holds. (The sampler's time is the load time minus about 5 s. `D` is the sum of the dirty memory of all categories except `Malloc Large`.)

| Minutes (sampler time) | Highest `D` (KB) | Lowest `D` (KB) | Highest `Malloc Large` (KB) | Reads |
|---|---|---|---|---|
|  0 to 5  | 12,113 | 8,129 | 8,272 | 26 |
|  5 to 10 | 8,465 | 8,129 | 8,272 | 33 |
| 10 to 15 | 8,673 | 8,385 | 8,272 | 33 |
| 15 to 20 | 8,673 | 8,673 | 8,272 | 29 |
| 20 to 25 | 8,689 | 8,673 | 8,272 | 33 |
| 25 to 30 | 8,689 | 8,689 | 8,272 | 31 |

The sampler saw 35 dips in run 3 (each a down event and, about 2 s later, an up event; the first 12 events have their `footprint` and `vmmap` outputs in `run3/sampler/`).

## What this does not say

- It is one machine, one binary and one seed, and 63 minutes at most. A leak that shows only after hours, or only under another load, is outside it.
- The load is steady and moderate (about 0.8 tasks, 2.8 stream opens and 3.2 static reads a second). It is not a stress test of throughput.
- RSS is a coarse figure and `footprint` is in whole KB per category. Run 2 bounds the growth in its last 40 minutes to 288 KB, and run 3 bounds the growth of `D` in its last 10 minutes to +16 KB. A leak of a few KB a minute is not excluded by one hour. `footprint` was read in run 3 and in the probe only, not in runs 1 and 2.
- Why the block is held in some moments and given back in others is the allocator's choice. I read it from the footprint and did not trace `malloc`.
- The server is on loopback only, with no browser, no MCP client, no TLS and no mDNS peer in the loop.
- `vsz` (about 488 GB) is the address space of a macOS process. No rule uses it.
- The rule on the RSS after the cool-down compares two single samples. Run 1 passed it because it was in a dip.

## Files

| File | What it is |
|---|---|
| `run1/`, `run2/`, `run3/`, `probe3/` | `soak-report.json` (rules, counters, samples), `soak-samples.tsv` (the samples as a table), `server-log.txt` (what the server printed), `console.txt` (what the driver printed) |
| `run3/sampler/`, `probe3/sampler/` | the sampler: `rss-footprint.tsv` (RSS each second, `footprint` every 15 s and at every move of 4 MB), and the `footprint` and `vmmap` outputs of the events |
| `br-probe/` | `br-probe-table.txt` (the table above), `console.txt`, `server-log.txt`, `superseded-first-try.txt` |
| `probe/` | the sampler (`dip-probe.py.txt` of run 3, `dip-probe-v1.py.txt` of the 6 minute probe) and the request probe (`br-probe.py.txt`, and the first try `br-probe-first-try.py.txt`) |
| `soak.py.txt`, `soak-run1.py.txt` | the drivers |
| `run2-prediction.txt`, `run3-prediction.txt` | the predictions, written before the runs |
| `file-times.txt` | the birth and modification times of the predictions, the folders of the runs and the drivers, as the file system of the Mac holds them; a checkout of git does not keep them |
| `../scripts/mk-soak-evidence.py.txt` | the script that wrote this folder and every number in this file |

The commit hooks of this repository (`trailing-whitespace` and `end-of-file-fixer`) trim the spaces and tabs at the end of a line and the blank lines at the end of a file. The text files of this folder went through them, and `keep()` in the script above does the same, so that running the script again writes the same files. In the TSV files a row whose last fields are empty has lost its trailing tabs, so it has fewer tab-separated fields than the header. The missing fields are empty. The first line `#!...` of a script was changed to `# original first line: #!...`, because a hook refuses a text file that has a shebang and is not executable.
