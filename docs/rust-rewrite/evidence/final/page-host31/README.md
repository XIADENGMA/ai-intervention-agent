# Page bytes and the host triple

This folder explains why a page built in the Linux container does not give the Mac's page files, and what decides the bytes. It follows `evidence/final/cross-platform31/`. The page files it talks about are the ones in `crates/ai-intervention-agent/assets/wasm/` at `d9ab5bc3`, which are the committed files of this line of work.

## Result

The host triple that rustc reports on its `host:` line (`rustc -vV`) decides the page bytes. A Mac build of the same source, with only that line changed to `aarch64-unknown-linux-gnu`, gives the same bytes as the container's build B for all four files. The normal Mac build, with the host `aarch64-apple-darwin`, gives other bytes, and those are the committed bytes.

| Build | Host line | Workspace path | Manifest version | app_bg.wasm bytes | Compared with container build B |
| --- | --- | --- | --- | --- | --- |
| Mac, normal (the committed files) | aarch64-apple-darwin | Mac path | 28626affc49c | 1,285,584 | differs in app.js, app_bg.wasm, manifest.json; boot.js equal |
| Mac, host line changed (`page-build-spoof.txt`) | aarch64-unknown-linux-gnu | Mac path | ce11d894c3e5 | 1,288,539 | equal in all four files |
| Container, build B (`page-build-container-B.txt`) | aarch64-unknown-linux-gnu | Mac path (mounted) | ce11d894c3e5 | 1,288,539 | (reference) |
| Container, build A (`page-build-container-A.txt`) | aarch64-unknown-linux-gnu | /src | 8194355a022c | 1,288,083 | app.js and boot.js equal; app_bg.wasm and manifest.json differ |

The sha256 values of the four files of each build are in `page-compare.txt`. The committed app.js, app_bg.wasm and boot.js have the sha256 prefixes that `evidence/final/product-review31/README.md` records for round 28, so the normal Mac build reproduces the committed bytes of those three files.

## Why the host line matters

Cargo gives each compiled unit a metadata hash, which appears in the file names of the unit (for example `libwasm_bindgen-<hash>.rlib`). The glue file that wasm-bindgen writes has hashed identifiers of its own (for example `wasm_bindgen_<hash>`, `js_sys_<hash>` and `web_sys_<hash>`), and they differ between the two builds: the committed glue file uses `wasm_bindgen_7db8385e761ed791`, and the host-line build uses `wasm_bindgen_9a9f8fa6caab63ab`. The unit hashes of the five dependency crates of the page (`js_sys`, `wasm_bindgen`, `web_sys`, and two units of `wasm_bindgen_shared`) differ between the Mac and the container (`unit-hashes.txt`).

The compiler is the same on both sides: rustc 1.100.1, commit `20ddd01716a87c0fcf06ae4752d85a4abc15bcdf`, LLVM 23.1.5, and cargo 1.100.1 (`3acc79c0c 2026-11-05`). The only rustc output that differs is the `host:` line. When the Mac reports the Linux host triple, the hash of a small probe crate (`wasm-bindgen-shared`, built on its own) becomes the container's hash, `874c824b309959de`. The normal Mac build gives `d860f281d639a29f` for the same command.

## What was held fixed

- Source: the same tree on both sides. The Rust sources are those of `d9ab5bc3`, and the Mac worktree was clean.
- Compiler and cargo: as above, on both sides.
- Lock file and profile: the same `Cargo.lock` and the `release-wasm` profile.
- Tools for the Mac builds: Homebrew wasm-bindgen 0.2.130 and Homebrew wasm-opt 134.
- Tools for container build B: wasm-bindgen 0.2.130 installed with cargo, and wasm-opt 134 built from source. Both tool sets give the same bytes for the page: the host-line Mac build (Homebrew tools) equals container build B (its own tools). So the tool provenance does not explain the difference.
- Paths: the host-line build and container build B use the same workspace path, the Mac's. Container build A used `/src`, and its module differs from B in that path, as the round-28 record already found for the release binary.

## What changed in the host-line build

Only the answer to `rustc -vV`, through the wrapper in `rustc-spoof.txt`. The cargo target directory was a new scratch folder, and the xtask binary was built without the wrapper and then run with it. The xtask code is the same, and a target directory does not enter the hashes: the container's probe and the host-line probe used different target directories and got the same hash.

## Limits

- One pair of hosts was tested: macOS on arm64 and Linux on arm64, both with rustc 1.100.1. The Windows target `x86_64-pc-windows-gnu` has its own host triple. No page was built for it.
- Only the page build was checked this way. The `cargo test` and clippy runs of `d9ab5bc3` in `evidence/final/cross-platform31/` used the committed page files, not the container's bytes. The host-line page was not used for any test or browser run.
- The claim rests on the measurements above. The code of cargo that reads the host line was not read.
- The container's wasm-opt 134 was first built with GCC 12, and that build printed 7 compiler warnings (`binaryen-make.txt`, `grep 'warning:'`). The warnings come from binaryen's own source and from the system C++ headers. They are third-party build output, not product code, and they were not silenced or patched; that log stays as it was written. Later the same source was built with clang 14 and lld 14 (`binaryen-clang-commands.txt`, `binaryen-clang-driver.txt`, `binaryen-clang-configure.txt`, `binaryen-clang-make.txt`, `binaryen-clang-make-resume.txt`). That build prints no `warning:` line. On the page's pre-optimization module, the GCC and the clang wasm-opt give byte-identical output, both with the page's arguments and with `-g` (`binaryen-clang-equivalence.txt`). The page built with the GCC wasm-opt equals the page built with Homebrew's wasm-opt (see "What was held fixed").
- `install-wasm-bindgen.txt` (the `cargo install` of wasm-bindgen-cli 0.2.130 in the container) has 2 cargo warnings about that tool's own dependencies: `pin-project-lite` 0.2.17 is yanked in the tool's lock file, and two crates (`buf_redux`, `multipart`) have a notice about a future Rust version. They are third-party, they are not in product code, and no product result has them.

## Consequences

- The Linux and Windows results in `cross-platform31` are for the committed page files. The page files of this line are specific to the host that built them.
- A page built on Linux from the same source gives other bytes, so the committed files in git differ from a Linux rebuild even though the source is the same. A byte-level check of `assets/wasm` must run on the host that built the committed files, or it must not compare the bytes of the page.

## Files

- `commands.txt`: the commands used, in order.
- `rustc-spoof.txt`: the wrapper that changes only the host line of `rustc -vV`.
- `unit-hashes.txt`: the unit hashes on the Mac and in the container, and the probe results.
- `page-compare.txt`: the sizes, manifest versions and sha256 values of the page files of the four builds.
- `page-build-spoof.txt`, `page-build-container-B.txt`, `page-build-container-A.txt`: the build logs.
- `job-A.txt` and `job-B.txt`: the container scripts for builds A and B. Their first line is a comment here, not a shebang, so that the hook for executable scripts does not expect an executable file. The commands are unchanged.
- `binaryen-make.txt` (the GCC build of wasm-opt 134, with its 7 warnings) and `install-wasm-bindgen.txt`: the container tool builds.
- `binaryen-clang-commands.txt`: the clang build of wasm-opt 134 and the equivalence check, with the scripts and the order of the four attempts. Its logs are `binaryen-clang-configure.txt`, `binaryen-clang-make.txt`, `binaryen-clang-make-resume.txt`, the shell output of the four attempts in `binaryen-clang-driver.txt`, and the comparison in `binaryen-clang-equivalence.txt`.
