//! `cargo xtask build-ui` and `cargo xtask size-gate`.
//!
//! `build-ui` makes the files that the page loads out of the `aiia-ui` crate.
//!
//! 1. `cargo build -p aiia-ui --target wasm32-unknown-unknown --profile release-wasm`.
//! 2. `wasm-bindgen --target web` writes the glue `app.js` and the module `app_bg.wasm`. The CLI
//!    must be the version that `Cargo.lock` holds for the `wasm-bindgen` crate, or the glue and
//!    the module do not fit each other.
//! 3. `wasm-opt -Oz` shrinks the module, with the limits of [`WASM_OPT_ARGS`].
//! 4. The loader `boot.js` is written next to them.
//! 5. Each file of 500 bytes or more gets a `.gz` and a `.br` copy with the settings of
//!    `scripts/precompress_static.py`.
//! 6. `manifest.json` lists the files and the hash that the page puts in `?v=`.
//!
//! `size-gate` measures the brotli size of the files and fails above the budget.
//!
//! `size-report` runs steps 1 to 3 again with the name section kept, into a folder of its own,
//! and prints where the bytes go. It leaves the files of `build-ui` and the gate alone.
//!
//! Nothing here depends on `trunk`. The server renders the page with a CSP nonce and `?v=`
//! hashes, which `trunk` cannot produce.

use std::collections::BTreeMap;
use std::fs;
use std::io::{ErrorKind, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result, anyhow, bail};
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::wasm_report;

/// Where the build puts its files, relative to the workspace root. The folder is generated and
/// ignored by git.
pub const OUT_DIR: &str = "crates/ai-intervention-agent/assets/wasm";

/// What `contract verify` and `contract record --rust` say before they run, when the tree holds
/// no build of the page, or `None` when it holds one. The goldens of the scenarios that read
/// `GET /` come from the page. A server without a build answers them with a 503 and a plain
/// page, so they fail, and the note names the cause before the diffs do.
pub fn page_build_note(root: &Path) -> Option<String> {
    if root.join(OUT_DIR).join("manifest.json").is_file() {
        return None;
    }
    Some(format!(
        "note: {OUT_DIR} holds no build of the page. The scenarios that read GET / answer 503 \
         without one and fail. Run `cargo xtask build-ui`, then run this again."
    ))
}

/// The first-load budget of `architecture.md` section 12.
pub const BUDGET_KB: u64 = 430;

/// One kilobyte of the budget. Browser dev tools count the same way, and the budget is twice
/// the 213,519 bytes of today's scripts, which comes to 427 kB.
const BYTES_PER_KB: u64 = 1000;

/// The files the page loads, in the order it loads them.
const SERVED: [&str; 3] = ["boot.js", "app.js", "app_bg.wasm"];

const BOOT_JS: &str = include_str!("../../crates/aiia-ui/loader/boot.js");

/// The pass list of `wasm-opt`, and the flags that keep it from rejecting what rustc and
/// `wasm-bindgen` emit.
///
/// The size that counts is the one after Brotli. The three inlining limits are zero for that
/// reason. Inlining a function into its only caller removes the function, but the caller grows
/// by a copy that no other code resembles. Brotli finds fewer repeats, and the page gets larger
/// by more than the function was worth. LLVM has already inlined what pays, so a second round
/// only costs. Measured on the page of 445 kB, the limits save 22 kB. `-Os` and `-O1` to `-O3`
/// were no better than `-Oz`, and neither were `--code-folding`, `--merge-similar-functions`,
/// `--gufa-optimizing` and `--converge`.
///
/// `--low-memory-unused` says that nothing touches the first 1024 bytes of memory. The linker
/// puts the stack first, from 1 MiB down to 0, and the data starts above it. Only a stack that
/// overflows reaches those bytes, and the page is lost then anyway. It saves 4 kB.
const WASM_OPT_ARGS: [&str; 11] = [
    "-Oz",
    "--low-memory-unused",
    "--one-caller-inline-max-function-size=0",
    "--flexible-inline-max-function-size=0",
    "--always-inline-max-function-size=0",
    "--enable-bulk-memory",
    "--enable-sign-ext",
    "--enable-nontrapping-float-to-int",
    "--enable-reference-types",
    "--enable-multivalue",
    "--enable-mutable-globals",
];

/// The settings of `scripts/precompress_static.py`.
const MIN_COMPRESS_BYTES: usize = 500;
const GZIP_LEVEL: u32 = 9;
const BROTLI_QUALITY: i32 = 11;
const BROTLI_WINDOW: i32 = 22;

/// Digits of the version hash in `?v=`. Forty-eight bits tell two builds apart.
const VERSION_DIGITS: usize = 12;

/// Whether the module that `wasm-bindgen` and `wasm-opt` write keeps its name section. The files
/// of the page have none. The size report keeps it, to say which function the bytes belong to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Names {
    Strip,
    Keep,
}

/// The versions of the two tools, after the check that the CLI fits `Cargo.lock`.
struct Tools {
    bindgen: String,
    opt: String,
}

fn check_tools(root: &Path) -> Result<Tools> {
    let locked = locked_versions(&read(&root.join("Cargo.lock"))?, "wasm-bindgen");
    let cli = tool_version(
        "wasm-bindgen",
        "Install it with `cargo install wasm-bindgen-cli`.",
    )?;
    let bindgen = check_bindgen_version(&cli, &locked)?;
    let opt = tool_version(
        "wasm-opt",
        "Install binaryen, for example `brew install binaryen`.",
    )?;
    check_wasm_target()?;
    println!("  wasm-bindgen {bindgen} (matches Cargo.lock)");
    println!("  {opt}");
    Ok(Tools { bindgen, opt })
}

/// Run `wasm-bindgen` on the module that cargo built. It writes `app.js` and `app_bg.wasm` into
/// `work`.
fn bindgen(wasm: &Path, work: &Path, names: Names) -> Result<()> {
    let mut command = Command::new("wasm-bindgen");
    command
        .arg(wasm)
        .args(["--target", "web", "--no-typescript", "--out-name", "app"])
        .arg("--remove-producers-section");
    if names == Names::Strip {
        command.arg("--remove-name-section");
    }
    run(command.arg("--out-dir").arg(work), "wasm-bindgen")
}

/// Run `wasm-opt` with the pass list of [`WASM_OPT_ARGS`].
fn optimize(input: &Path, output: &Path, names: Names) -> Result<()> {
    let mut command = Command::new("wasm-opt");
    command.arg(input).args(WASM_OPT_ARGS);
    if names == Names::Keep {
        // Without `-g`, `wasm-opt` drops the name section.
        command.arg("-g");
    }
    run(command.arg("-o").arg(output), "wasm-opt")
}

pub fn build_ui(root: &Path, out_dir: Option<PathBuf>) -> Result<()> {
    let out_dir = out_dir.unwrap_or_else(|| root.join(OUT_DIR));

    step("check the tools");
    let Tools {
        bindgen: cli_version,
        opt,
    } = check_tools(root)?;

    step("cargo build (release-wasm)");
    let wasm = cargo_build(root)?;
    let built = fs::metadata(&wasm).with_context(|| format!("stat {}", wasm.display()))?;
    println!("  {} bytes", built.len());

    let work = wasm.with_file_name("aiia-ui-bindgen");
    fs::create_dir_all(&work).with_context(|| format!("create {}", work.display()))?;

    step("wasm-bindgen --target web");
    bindgen(&wasm, &work, Names::Strip)?;
    let glue = fs::read(work.join("app.js")).context("read app.js")?;
    let bindgen_wasm = work.join("app_bg.wasm");
    println!(
        "  app_bg.wasm {} bytes, app.js {} bytes",
        fs::metadata(&bindgen_wasm)?.len(),
        glue.len()
    );

    step("wasm-opt -Oz");
    let optimized = work.join("app_bg.opt.wasm");
    optimize(&bindgen_wasm, &optimized, Names::Strip)?;
    let module = fs::read(&optimized).context("read the optimized module")?;
    println!("  app_bg.wasm {} bytes", module.len());

    step("write the files");
    let files: Vec<(&str, Vec<u8>)> = vec![
        ("boot.js", BOOT_JS.as_bytes().to_vec()),
        ("app.js", glue),
        ("app_bg.wasm", module),
    ];
    let version = content_version(&files);
    fs::create_dir_all(&out_dir).with_context(|| format!("create {}", out_dir.display()))?;
    let mut entries = BTreeMap::new();
    for (name, bytes) in &files {
        write_atomic(&out_dir.join(name), bytes)?;
        let variants = precompress(bytes)?;
        write_variant(&out_dir, name, "gz", variants.gzip.as_deref())?;
        write_variant(&out_dir, name, "br", variants.brotli.as_deref())?;
        entries.insert(
            (*name).to_owned(),
            FileEntry {
                bytes: bytes.len(),
                sha256: hex(&Sha256::digest(bytes)),
                gzip: variants.gzip.as_ref().map(Vec::len),
                brotli: variants.brotli.as_ref().map(Vec::len),
            },
        );
    }
    let manifest = Manifest {
        version: version.clone(),
        crate_version: env!("CARGO_PKG_VERSION"),
        tools: BTreeMap::from([
            ("wasm_bindgen", cli_version),
            ("wasm_opt", opt.replace("wasm-opt version ", "")),
        ]),
        files: entries,
    };
    let mut json = serde_json::to_string_pretty(&manifest)?;
    json.push('\n');
    write_atomic(&out_dir.join("manifest.json"), json.as_bytes())?;

    println!("  {}", out_dir.display());
    println!("  version {version}");
    println!();
    let rows = measure(&out_dir)?;
    print!("{}", render(&rows, &verdict(&rows, BUDGET_KB), BUDGET_KB));
    println!("run `cargo xtask size-gate` to enforce the budget");
    Ok(())
}

/// `cargo xtask size-report`.
///
/// Builds the page once more with the name section kept, in a folder of its own next to the
/// build, and prints where the bytes of the module go. It writes none of the files of `build-ui`
/// and checks no budget. With `module` it reads that file instead of building one, which must
/// have its name section.
pub fn size_report(root: &Path, top: usize, module: Option<PathBuf>) -> Result<()> {
    let path = match module {
        Some(path) => path,
        None => named_module(root)?,
    };
    let bytes = fs::read(&path).with_context(|| format!("read {}", path.display()))?;
    let parsed = wasm_report::parse(&bytes)?;
    println!();
    print!("{}", wasm_report::render(&parsed, top)?);
    Ok(())
}

/// The steps of `build-ui` up to `wasm-opt`, with the names kept, and the path of the result.
fn named_module(root: &Path) -> Result<PathBuf> {
    step("check the tools");
    check_tools(root)?;

    step("cargo build (release-wasm)");
    let wasm = cargo_build(root)?;

    let work = wasm.with_file_name("aiia-ui-size-report");
    fs::create_dir_all(&work).with_context(|| format!("create {}", work.display()))?;

    step("wasm-bindgen --target web, name section kept");
    bindgen(&wasm, &work, Names::Keep)?;

    step("wasm-opt -Oz -g");
    let optimized = work.join("app_bg.opt.wasm");
    optimize(&work.join("app_bg.wasm"), &optimized, Names::Keep)?;
    println!("  {}", optimized.display());
    Ok(optimized)
}

pub fn size_gate(root: &Path, dir: Option<PathBuf>, budget_kb: u64) -> Result<()> {
    let dir = dir.unwrap_or_else(|| root.join(OUT_DIR));
    let rows = measure(&dir)?;
    let verdict = verdict(&rows, budget_kb);
    print!("{}", render(&rows, &verdict, budget_kb));
    if !verdict.ok {
        bail!(
            "the page code is {} bytes brotli, {} over the budget of {} KB ({} bytes)",
            verdict.total,
            verdict.total - verdict.budget,
            budget_kb,
            verdict.budget
        );
    }
    Ok(())
}

pub fn step(title: &str) {
    println!("==> {title}");
}

fn read(path: &Path) -> Result<String> {
    fs::read_to_string(path).with_context(|| format!("read {}", path.display()))
}

/// Run a tool and fail with its name when it exits with an error or is not installed.
fn run(command: &mut Command, tool: &str) -> Result<()> {
    let status = command.status().map_err(|error| not_found(tool, &error))?;
    if !status.success() {
        bail!("{tool} failed ({status})");
    }
    Ok(())
}

pub fn not_found(tool: &str, error: &std::io::Error) -> anyhow::Error {
    if error.kind() == ErrorKind::NotFound {
        anyhow!("`{tool}` is not on the PATH")
    } else {
        anyhow!("could not run `{tool}`: {error}")
    }
}

/// The first line that `<tool> --version` prints.
fn tool_version(tool: &str, install_hint: &str) -> Result<String> {
    let output = Command::new(tool)
        .arg("--version")
        .output()
        .map_err(|error| match error.kind() {
            ErrorKind::NotFound => anyhow!("`{tool}` is not on the PATH. {install_hint}"),
            _ => anyhow!("could not run `{tool} --version`: {error}"),
        })?;
    let text = String::from_utf8_lossy(&output.stdout);
    let line = text.lines().next().unwrap_or_default().trim();
    if !output.status.success() || line.is_empty() {
        bail!("`{tool} --version` did not print a version");
    }
    Ok(line.to_owned())
}

/// The versions of `name` in a `Cargo.lock`.
pub fn locked_versions(lock: &str, name: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut current = None;
    for line in lock.lines().map(str::trim) {
        if line == "[[package]]" {
            current = None;
        } else if let Some(value) = line.strip_prefix("name = ") {
            current = Some(value.trim_matches('"'));
        } else if let Some(value) = line.strip_prefix("version = ")
            && current == Some(name)
        {
            found.push(value.trim_matches('"').to_owned());
        }
    }
    found
}

/// The version in a line such as `wasm-bindgen 0.2.130 (abc123)`.
pub fn cli_version(line: &str) -> Option<&str> {
    line.split_whitespace()
        .find(|word| word.starts_with(|c: char| c.is_ascii_digit()))
}

/// Compare the CLI with the library that `Cargo.lock` holds. A glue file from one version does
/// not load a module from another, and the failure shows up in the browser, far from the cause.
pub fn check_bindgen_version(cli_line: &str, locked: &[String]) -> Result<String> {
    let [locked] = locked else {
        bail!(
            "Cargo.lock holds {} versions of wasm-bindgen ({}). The build needs exactly one",
            locked.len(),
            locked.join(", ")
        );
    };
    let Some(cli) = cli_version(cli_line) else {
        bail!("cannot read the version from `{cli_line}`");
    };
    if cli != locked {
        bail!(
            "the wasm-bindgen CLI is {cli} but the crate is locked to {locked}. \
             Install the matching CLI with `cargo install wasm-bindgen-cli --version {locked} --locked`"
        );
    }
    Ok(cli.to_owned())
}

fn check_wasm_target() -> Result<()> {
    let rustc = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".into());
    let output = Command::new(&rustc)
        .args([
            "--print",
            "target-libdir",
            "--target",
            "wasm32-unknown-unknown",
        ])
        .output()
        .map_err(|error| not_found(&rustc, &error))?;
    let dir = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if !output.status.success() || dir.is_empty() || !Path::new(&dir).exists() {
        bail!("the wasm32 target is not installed. Run `rustup target add wasm32-unknown-unknown`");
    }
    Ok(())
}

/// Build the crate and return the path of the `.wasm` file that cargo reports.
fn cargo_build(root: &Path) -> Result<PathBuf> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let output = Command::new(&cargo)
        .current_dir(root)
        .args(["build", "--package", "aiia-ui"])
        .args([
            "--target",
            "wasm32-unknown-unknown",
            "--profile",
            "release-wasm",
        ])
        .arg("--message-format=json-render-diagnostics")
        .stderr(Stdio::inherit())
        .output()
        .map_err(|error| not_found(&cargo, &error))?;
    if !output.status.success() {
        bail!("cargo build failed ({})", output.status);
    }
    artifact_path(&String::from_utf8_lossy(&output.stdout), "aiia_ui")
        .ok_or_else(|| anyhow!("cargo did not report a .wasm file for aiia-ui"))
}

/// The `.wasm` file of the crate `krate` in the JSON lines of `cargo build --message-format=json`.
pub fn artifact_path(json_lines: &str, krate: &str) -> Option<PathBuf> {
    json_lines
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter(|message| message["reason"] == "compiler-artifact")
        .filter(|message| {
            message["target"]["name"]
                .as_str()
                .is_some_and(|name| name.replace('-', "_") == krate)
        })
        .filter_map(|message| {
            message["filenames"]
                .as_array()?
                .iter()
                .filter_map(|file| file.as_str())
                .find(|file| Path::new(file).extension().is_some_and(|e| e == "wasm"))
                .map(PathBuf::from)
        })
        .next_back()
}

pub fn gzip(raw: &[u8]) -> Result<Vec<u8>> {
    gzip_at(GZIP_LEVEL, raw)
}

fn gzip_at(level: u32, raw: &[u8]) -> Result<Vec<u8>> {
    let mut encoder = flate2::GzBuilder::new()
        .mtime(0)
        .write(Vec::new(), flate2::Compression::new(level));
    encoder.write_all(raw)?;
    Ok(encoder.finish()?)
}

pub fn brotli(raw: &[u8]) -> Result<Vec<u8>> {
    brotli_at(BROTLI_QUALITY, raw)
}

pub(crate) fn brotli_at(quality: i32, raw: &[u8]) -> Result<Vec<u8>> {
    let params = brotli::enc::BrotliEncoderParams {
        quality,
        lgwin: BROTLI_WINDOW,
        ..Default::default()
    };
    let mut out = Vec::new();
    brotli::enc::BrotliCompress(&mut &raw[..], &mut out, &params)?;
    Ok(out)
}

/// The compressed copies of one file. A copy exists only when the file is big enough and the
/// copy is smaller than the file, as `scripts/precompress_static.py` decides.
#[derive(Debug, Default)]
pub struct Variants {
    pub gzip: Option<Vec<u8>>,
    pub brotli: Option<Vec<u8>>,
}

pub fn precompress(raw: &[u8]) -> Result<Variants> {
    if raw.len() < MIN_COMPRESS_BYTES {
        return Ok(Variants::default());
    }
    let smaller = |copy: Vec<u8>| (copy.len() < raw.len()).then_some(copy);
    Ok(Variants {
        gzip: smaller(gzip(raw)?),
        brotli: smaller(brotli(raw)?),
    })
}

/// One hash over the names and bytes of all the files, so any change moves `?v=`.
///
/// Each field goes in with its length in front, so two different sets of files never feed the
/// same bytes to the hash.
pub fn content_version(files: &[(&str, Vec<u8>)]) -> String {
    let mut sorted: Vec<&(&str, Vec<u8>)> = files.iter().collect();
    sorted.sort_by_key(|(name, _)| *name);
    let mut hasher = Sha256::new();
    for (name, bytes) in sorted {
        hasher.update((name.len() as u64).to_le_bytes());
        hasher.update(name.as_bytes());
        hasher.update((bytes.len() as u64).to_le_bytes());
        hasher.update(bytes);
    }
    hex(&hasher.finalize())[..VERSION_DIGITS].to_owned()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[derive(Debug, Serialize)]
struct FileEntry {
    bytes: usize,
    sha256: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    gzip: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    brotli: Option<usize>,
}

/// `manifest.json`. It has no time stamp, so the same inputs give the same file.
#[derive(Debug, Serialize)]
struct Manifest {
    version: String,
    crate_version: &'static str,
    tools: BTreeMap<&'static str, String>,
    files: BTreeMap<String, FileEntry>,
}

/// Write through a temporary file in the same folder, so a reader never sees half a file.
fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let temporary = path.with_file_name(format!(".tmp.aiia.{name}"));
    fs::write(&temporary, bytes).with_context(|| format!("write {}", temporary.display()))?;
    fs::rename(&temporary, path).with_context(|| format!("replace {}", path.display()))
}

/// Write `name.<ext>`, or drop the copy of an earlier build when this build makes none.
fn write_variant(dir: &Path, name: &str, ext: &str, bytes: Option<&[u8]>) -> Result<()> {
    let path = dir.join(format!("{name}.{ext}"));
    match bytes {
        Some(bytes) => write_atomic(&path, bytes),
        None => match fs::remove_file(&path) {
            Err(error) if error.kind() != ErrorKind::NotFound => {
                Err(error).with_context(|| format!("remove {}", path.display()))
            }
            _ => Ok(()),
        },
    }
}

/// The sizes of one served file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SizeRow {
    pub name: String,
    pub raw: usize,
    pub gzip: usize,
    pub brotli: usize,
}

/// Measure every `.js` and `.wasm` file of a folder. The brotli size comes from compressing the
/// file now, not from the `.br` copy, which a small file does not have.
pub fn measure(dir: &Path) -> Result<Vec<SizeRow>> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .with_context(|| format!("read {}. Run `cargo xtask build-ui` first", dir.display()))?
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|name| name.ends_with(".js") || name.ends_with(".wasm"))
        .collect();
    names.sort_by_key(|name| {
        SERVED
            .iter()
            .position(|served| served == name)
            .unwrap_or(SERVED.len())
    });
    if names.is_empty() {
        bail!(
            "no .js or .wasm file in {}. Run `cargo xtask build-ui` first",
            dir.display()
        );
    }
    let mut rows = Vec::new();
    for name in names {
        let raw = fs::read(dir.join(&name)).with_context(|| format!("read {name}"))?;
        rows.push(SizeRow {
            raw: raw.len(),
            gzip: gzip(&raw)?.len(),
            brotli: brotli(&raw)?.len(),
            name,
        });
    }
    Ok(rows)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verdict {
    pub total: u64,
    pub budget: u64,
    pub ok: bool,
}

/// The budget counts the brotli bytes of all the files that load on the first visit.
pub fn verdict(rows: &[SizeRow], budget_kb: u64) -> Verdict {
    let total = rows.iter().map(|row| row.brotli as u64).sum();
    let budget = budget_kb * BYTES_PER_KB;
    Verdict {
        total,
        budget,
        ok: total <= budget,
    }
}

pub fn render(rows: &[SizeRow], verdict: &Verdict, budget_kb: u64) -> String {
    let width = rows
        .iter()
        .map(|row| row.name.len())
        .max()
        .unwrap_or(4)
        .max(5);
    let mut out = format!(
        "{:<width$}  {:>10}  {:>10}  {:>10}\n",
        "file", "raw", "gzip", "brotli"
    );
    for row in rows {
        out.push_str(&format!(
            "{:<width$}  {:>10}  {:>10}  {:>10}\n",
            row.name, row.raw, row.gzip, row.brotli
        ));
    }
    out.push_str(&format!(
        "{:<width$}  {:>10}  {:>10}  {:>10}\n",
        "total",
        rows.iter().map(|row| row.raw).sum::<usize>(),
        rows.iter().map(|row| row.gzip).sum::<usize>(),
        verdict.total
    ));
    out.push_str(&format!(
        "budget {budget_kb} KB = {} bytes brotli: {}\n",
        verdict.budget,
        if verdict.ok { "ok" } else { "OVER" }
    ));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A text that compresses well, like source code.
    fn text(len: usize) -> Vec<u8> {
        "let value = compute(input) + 1;\n"
            .bytes()
            .cycle()
            .take(len)
            .collect()
    }

    /// Bytes from a small generator. They do not compress.
    fn noise(len: usize) -> Vec<u8> {
        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        (0..len)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                (state >> 24) as u8
            })
            .collect()
    }

    #[test]
    fn a_tree_without_a_manifest_gets_the_note_and_a_tree_with_one_does_not() {
        let root = tempfile::tempdir().expect("temp dir");
        let note = page_build_note(root.path()).expect("a note for a tree with no folder");
        assert!(note.contains("cargo xtask build-ui"), "{note}");
        assert!(note.contains(OUT_DIR), "{note}");

        let out = root.path().join(OUT_DIR);
        fs::create_dir_all(&out).expect("folder");
        fs::write(out.join(".gitkeep"), "").expect("keep file");
        assert!(
            page_build_note(root.path()).is_some(),
            "a folder with no manifest is no build"
        );

        fs::write(out.join("manifest.json"), "{}").expect("manifest");
        assert_eq!(page_build_note(root.path()), None);
    }

    #[test]
    fn the_cli_version_is_the_first_word_that_starts_with_a_digit() {
        assert_eq!(cli_version("wasm-bindgen 0.2.130 (abc)"), Some("0.2.130"));
        assert_eq!(cli_version("wasm-bindgen"), None);
        assert_eq!(cli_version(""), None);
    }

    #[test]
    fn the_lock_file_is_read_for_every_version_of_a_package() {
        let lock = r#"
[[package]]
name = "wasm-bindgen"
version = "0.2.130"
source = "registry+https://github.com/rust-lang/crates.io-index"

[[package]]
name = "wasm-bindgen-futures"
version = "0.4.80"

[[package]]
name = "wasm-bindgen"
version = "0.2.99"
"#;
        assert_eq!(locked_versions(lock, "wasm-bindgen"), ["0.2.130", "0.2.99"]);
        assert_eq!(locked_versions(lock, "wasm-bindgen-futures"), ["0.4.80"]);
        assert!(locked_versions(lock, "leptos").is_empty());
    }

    #[test]
    fn a_cli_of_the_locked_version_is_accepted() {
        let locked = vec!["0.2.130".to_owned()];
        assert_eq!(
            check_bindgen_version("wasm-bindgen 0.2.130", &locked).unwrap(),
            "0.2.130"
        );
    }

    #[test]
    fn a_cli_of_another_version_is_refused_and_the_message_names_the_fix() {
        let locked = vec!["0.2.130".to_owned()];
        let message = check_bindgen_version("wasm-bindgen 0.2.131", &locked)
            .unwrap_err()
            .to_string();
        assert!(message.contains("0.2.131"), "{message}");
        assert!(message.contains("0.2.130"), "{message}");
        assert!(
            message.contains("cargo install wasm-bindgen-cli --version 0.2.130 --locked"),
            "{message}"
        );
    }

    #[test]
    fn a_lock_with_two_versions_or_none_is_refused() {
        let two = vec!["0.2.130".to_owned(), "0.2.99".to_owned()];
        assert!(check_bindgen_version("wasm-bindgen 0.2.130", &two).is_err());
        assert!(check_bindgen_version("wasm-bindgen 0.2.130", &[]).is_err());
    }

    #[test]
    fn the_wasm_file_comes_from_the_artifact_of_the_named_crate() {
        let lines = [
            r#"{"reason":"compiler-message","message":{}}"#,
            r#"{"reason":"compiler-artifact","target":{"name":"leptos"},"filenames":["/t/libleptos.rlib"]}"#,
            r#"{"reason":"compiler-artifact","target":{"name":"aiia-ui"},"filenames":["/t/libaiia_ui.rlib","/t/aiia_ui.wasm"]}"#,
            r#"{"reason":"build-finished","success":true}"#,
            "not json",
        ]
        .join("\n");
        assert_eq!(
            artifact_path(&lines, "aiia_ui"),
            Some(PathBuf::from("/t/aiia_ui.wasm"))
        );
        assert_eq!(artifact_path(&lines, "other"), None);
    }

    // The limit is the 500 bytes of `scripts/precompress_static.py`. The tests spell it out, so a
    // change of the constant fails them.
    #[test]
    fn a_file_of_499_bytes_gets_no_copies() {
        let variants = precompress(&text(499)).unwrap();
        assert!(variants.gzip.is_none() && variants.brotli.is_none());
    }

    #[test]
    fn a_file_of_exactly_500_bytes_gets_both_copies() {
        let variants = precompress(&text(500)).unwrap();
        assert!(variants.gzip.is_some() && variants.brotli.is_some());
    }

    #[test]
    fn a_file_that_does_not_shrink_gets_no_copies() {
        let variants = precompress(&noise(4000)).unwrap();
        assert!(variants.gzip.is_none() && variants.brotli.is_none());
    }

    #[test]
    fn a_text_gets_both_copies_and_they_decode_to_the_file() {
        let raw = text(5000);
        let variants = precompress(&raw).unwrap();
        let gz = variants.gzip.expect("a gzip copy");
        let br = variants.brotli.expect("a brotli copy");
        assert!(gz.len() < raw.len() && br.len() < raw.len());

        let mut decoded = Vec::new();
        std::io::copy(&mut flate2::read::GzDecoder::new(&gz[..]), &mut decoded).unwrap();
        assert_eq!(decoded, raw);

        let mut decoded = Vec::new();
        brotli::BrotliDecompress(&mut &br[..], &mut decoded).unwrap();
        assert_eq!(decoded, raw);
    }

    /// Words from a small vocabulary in random order. The best settings beat the fast ones on it
    /// by a wide margin, as they do on source code.
    fn words(len: usize) -> Vec<u8> {
        let vocabulary: Vec<String> = noise(96)
            .chunks(3)
            .map(|chunk| chunk.iter().map(|b| char::from(b'a' + b % 26)).collect())
            .collect();
        let picks = noise(len);
        let mut out = Vec::new();
        for pick in picks {
            out.extend_from_slice(vocabulary[usize::from(pick) % vocabulary.len()].as_bytes());
            out.push(b' ');
            if out.len() >= len {
                break;
            }
        }
        out
    }

    #[test]
    fn the_copies_use_the_best_settings_of_the_python_script() {
        let sample = words(60_000);
        let gz = gzip(&sample).unwrap();
        let br = brotli(&sample).unwrap();
        assert!(
            gz.len() < gzip_at(1, &sample).unwrap().len(),
            "gzip is not at the best level"
        );
        assert!(
            br.len() < brotli_at(5, &sample).unwrap().len(),
            "brotli is not at the best quality"
        );
        assert_eq!(GZIP_LEVEL, 9);
        assert_eq!(BROTLI_QUALITY, 11);
        assert_eq!(BROTLI_WINDOW, 22);
    }

    #[test]
    fn the_gzip_header_has_no_time_stamp() {
        let gz = gzip(&text(2000)).unwrap();
        assert_eq!(
            &gz[4..8],
            [0, 0, 0, 0],
            "mtime must be 0 for the same bytes"
        );
        assert_eq!(gzip(&text(2000)).unwrap(), gz);
    }

    #[test]
    fn the_version_hash_moves_with_every_file_and_with_the_names() {
        let base = vec![("a.js", b"one".to_vec()), ("b.wasm", b"two".to_vec())];
        let v = content_version(&base);
        assert_eq!(v.len(), 12);
        assert!(v.chars().all(|c| c.is_ascii_hexdigit()));
        assert_eq!(v, content_version(&base));

        let changed_a = vec![("a.js", b"ONE".to_vec()), ("b.wasm", b"two".to_vec())];
        let changed_b = vec![("a.js", b"one".to_vec()), ("b.wasm", b"TWO".to_vec())];
        // The new name has the same length and sorts where the old one did, so only the
        // letters of the name differ.
        let renamed = vec![("b.js", b"one".to_vec()), ("b.wasm", b"two".to_vec())];
        for other in [changed_a, changed_b, renamed] {
            assert_ne!(content_version(&other), v);
        }
    }

    #[test]
    fn the_version_hash_does_not_depend_on_the_order_of_the_files() {
        let one = vec![("a.js", b"one".to_vec()), ("b.wasm", b"two".to_vec())];
        let two = vec![("b.wasm", b"two".to_vec()), ("a.js", b"one".to_vec())];
        assert_eq!(content_version(&one), content_version(&two));
    }

    #[test]
    fn the_hash_cannot_be_forged_by_moving_a_byte_between_name_and_content() {
        let one = vec![("ab", b"c".to_vec())];
        let two = vec![("a", b"bc".to_vec())];
        assert_ne!(content_version(&one), content_version(&two));
    }

    /// Without the length of the content, one file `a` whose bytes are `b`, the length field of
    /// the name `c`, `c` and `d` would feed the hash what the files `a` = `b` and `c` = `d` do.
    #[test]
    fn the_hash_frames_the_content_by_its_length() {
        let glued: Vec<u8> = [&b"b"[..], &1u64.to_le_bytes(), b"c", b"d"].concat();
        let one = vec![("a", glued)];
        let two = vec![("a", b"b".to_vec()), ("c", b"d".to_vec())];
        assert_ne!(content_version(&one), content_version(&two));
    }

    /// Without the length of the name, the name `a` + the length field of a 9 byte content can
    /// stand for the name `a` and that content. This builds such a pair.
    #[test]
    fn the_hash_frames_the_name_by_its_length() {
        let inner: Vec<u8> = [&1u64.to_le_bytes()[..], b"z"].concat();
        assert_eq!(inner.len(), 9);
        let long_name = format!("a{}", std::str::from_utf8(&9u64.to_le_bytes()).unwrap());
        let one = vec![("a", inner)];
        let two = vec![(long_name.as_str(), b"z".to_vec())];
        assert_ne!(content_version(&one), content_version(&two));
    }

    fn row(name: &str, brotli: usize) -> SizeRow {
        SizeRow {
            name: name.to_owned(),
            raw: brotli * 3,
            gzip: brotli * 2,
            brotli,
        }
    }

    #[test]
    fn the_gate_passes_at_the_budget_and_fails_one_byte_above() {
        let at = [row("app_bg.wasm", 430_000)];
        let over = [row("app_bg.wasm", 429_000), row("app.js", 1_001)];
        assert!(verdict(&at, 430).ok);
        assert!(!verdict(&over, 430).ok);
        assert_eq!(verdict(&over, 430).total, 430_001);
        assert!(verdict(&over, 431).ok);
    }

    #[test]
    fn the_table_lists_every_file_and_the_total() {
        let rows = [row("boot.js", 300), row("app_bg.wasm", 70_000)];
        let text = render(&rows, &verdict(&rows, 430), 430);
        assert!(text.contains("boot.js"));
        assert!(text.contains("app_bg.wasm"));
        assert!(text.contains("70300"));
        assert!(text.contains("budget 430 KB = 430000 bytes brotli: ok"));
        let over = render(&rows, &verdict(&rows, 10), 10);
        assert!(over.contains("OVER"));
    }

    #[test]
    fn the_loader_takes_the_version_from_its_own_address() {
        assert!(BOOT_JS.contains("import.meta.url"));
        assert!(BOOT_JS.contains(r#"searchParams.get("v")"#));
        assert!(BOOT_JS.contains("./app.js${suffix}"));
        assert!(BOOT_JS.contains("./app_bg.wasm${suffix}"));
        // No hash is written into the file. The page supplies it.
        assert!(!BOOT_JS.contains("v=0"));
    }

    #[test]
    fn the_files_are_measured_in_load_order() {
        let dir = tempfile::tempdir().unwrap();
        for name in [
            "app_bg.wasm",
            "app.js",
            "boot.js",
            "manifest.json",
            "app.js.br",
        ] {
            fs::write(dir.path().join(name), text(1000)).unwrap();
        }
        let rows = measure(dir.path()).unwrap();
        let names: Vec<&str> = rows.iter().map(|row| row.name.as_str()).collect();
        assert_eq!(names, ["boot.js", "app.js", "app_bg.wasm"]);
        assert!(rows.iter().all(|row| row.brotli < row.raw));
    }

    #[test]
    fn a_folder_without_files_says_to_build_first() {
        let dir = tempfile::tempdir().unwrap();
        let message = measure(dir.path()).unwrap_err().to_string();
        assert!(message.contains("cargo xtask build-ui"), "{message}");
    }

    #[test]
    fn a_copy_of_an_earlier_build_goes_away_when_this_build_makes_none() {
        let dir = tempfile::tempdir().unwrap();
        let stale = dir.path().join("boot.js.gz");
        fs::write(&stale, b"old").unwrap();
        write_variant(dir.path(), "boot.js", "gz", None).unwrap();
        assert!(!stale.exists());
        // A copy that was never there is not an error.
        write_variant(dir.path(), "boot.js", "br", None).unwrap();
        write_variant(dir.path(), "boot.js", "br", Some(b"new")).unwrap();
        assert_eq!(fs::read(dir.path().join("boot.js.br")).unwrap(), b"new");
    }
}
