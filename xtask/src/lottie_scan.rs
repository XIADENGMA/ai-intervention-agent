//! `cargo xtask lottie-scan [files]`: which Lottie files the page's player can draw.
//!
//! The player draws a static subset of Lottie. A new animation that leaves the subset must fail
//! here, in the build, and not show up as a blank icon on the page. So the scan reads every
//! `static/lottie/*.json` (or the files named on the command line), prints what each one uses and
//! lacks, and fails when a file is not supported.
//!
//! A file that no page loads may be unsupported. `ALLOWED` lists such files with the reason. The
//! scan checks the list in both directions: it fails for a listed file that a page names, and for
//! a listed file that has become supported, so that the list cannot hide a real problem.

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use aiia_contract::Layout;
use aiia_ui_lottie::{Palette, Report, analyze};
use anyhow::{Context, Result, bail};
use serde_json::Value;

/// Files that the player does not draw and that the scan lets pass, with the reason.
const ALLOWED: &[(&str, &str)] = &[(
    "hourglass.json",
    "no page loads it; it has animated properties and strokes, which the player does not draw",
)];

/// Directories in which a page names the files it loads. The scan finds `lottie/<file>` in any
/// `.js`, `.html` or `.rs` file below them. A name that is built at run time is not found, so a
/// page must write each file name out in full.
const PAGE_DIRS: &[&str] = &[
    "src/ai_intervention_agent/static/js",
    "src/ai_intervention_agent/templates",
];

/// Crates whose sources are page sources: every `crates/aiia-ui*/src`.
const PAGE_CRATE_PREFIX: &str = "aiia-ui";

const LOTTIE_DIR: &str = "src/ai_intervention_agent/static/lottie";

/// How a file came out.
#[derive(Debug, Eq, PartialEq)]
pub enum Verdict {
    /// The player draws all of it.
    Supported,
    /// The player does not draw it, no page loads it, and the list says so.
    Allowed(&'static str),
    /// A reason to fail the run.
    Failed(String),
}

/// What the scan concludes about one file. `references` are the page sources that name it.
#[must_use]
pub fn judge(name: &str, supported: bool, references: &[String]) -> Verdict {
    let allowed = ALLOWED
        .iter()
        .find(|(file, _)| *file == name)
        .map(|(_, reason)| *reason);
    match (supported, allowed) {
        (true, None) => Verdict::Supported,
        (true, Some(_)) => Verdict::Failed(format!(
            "{name} is supported now. Remove it from ALLOWED in xtask/src/lottie_scan.rs"
        )),
        (false, Some(reason)) if references.is_empty() => Verdict::Allowed(reason),
        (false, Some(_)) => Verdict::Failed(format!(
            "{name} is not supported and {} names it. Draw it or stop loading it",
            references.join(", ")
        )),
        (false, None) => Verdict::Failed(format!(
            "{name} is not supported. Change the animation, or if no page loads it add it to ALLOWED in xtask/src/lottie_scan.rs with the reason"
        )),
    }
}

/// The page sources that name `lottie/<name>`.
#[must_use]
pub fn references(name: &str, sources: &[(String, String)]) -> Vec<String> {
    let needle = format!("lottie/{name}");
    sources
        .iter()
        .filter(|(_, text)| text.contains(&needle))
        .map(|(path, _)| path.clone())
        .collect()
}

/// Every source file of the pages, as `(path relative to the root, text)`.
fn page_sources(root: &Path) -> Result<Vec<(String, String)>> {
    let mut dirs: Vec<PathBuf> = PAGE_DIRS.iter().map(|dir| root.join(dir)).collect();
    let crates = root.join("crates");
    if crates.is_dir() {
        for entry in fs::read_dir(&crates).context("read crates/")? {
            let path = entry?.path();
            let is_page = path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with(PAGE_CRATE_PREFIX));
            if is_page && path.join("src").is_dir() {
                dirs.push(path.join("src"));
            }
        }
    }
    dirs.sort();
    let mut sources = Vec::new();
    for dir in dirs {
        if dir.is_dir() {
            collect(root, &dir, &mut sources)?;
        }
    }
    Ok(sources)
}

fn collect(root: &Path, dir: &Path, out: &mut Vec<(String, String)>) -> Result<()> {
    let mut entries: Vec<PathBuf> = fs::read_dir(dir)
        .with_context(|| dir.display().to_string())?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<std::io::Result<_>>()?;
    entries.sort();
    for path in entries {
        if path.is_dir() {
            collect(root, &path, out)?;
            continue;
        }
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("");
        let page_file = ["js", "html", "rs"]
            .iter()
            .any(|ext| path.extension().and_then(|e| e.to_str()) == Some(ext));
        // A minified copy repeats its source and is made from it.
        if !page_file || name.ends_with(".min.js") {
            continue;
        }
        let text = fs::read_to_string(&path).with_context(|| path.display().to_string())?;
        let relative = path.strip_prefix(root).unwrap_or(&path);
        out.push((relative.display().to_string(), text));
    }
    Ok(())
}

/// The files to scan when none is named: `static/lottie/*.json`.
fn default_files(root: &Path) -> Result<Vec<PathBuf>> {
    let dir = root.join(LOTTIE_DIR);
    let mut files: Vec<PathBuf> = fs::read_dir(&dir)
        .with_context(|| dir.display().to_string())?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<std::io::Result<_>>()?;
    files.retain(|path| path.extension().and_then(|ext| ext.to_str()) == Some("json"));
    files.sort();
    Ok(files)
}

/// The scan of one file, ready to print.
#[derive(Debug)]
pub struct FileScan {
    pub name: String,
    pub verdict: Verdict,
    pub table: String,
}

/// Read one file and judge it. `sources` are the page sources, to see whether a page names it.
///
/// # Errors
///
/// An error when the file cannot be read or is not JSON.
pub fn scan_file(path: &Path, sources: &[(String, String)]) -> Result<FileScan> {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .context("a file name")?
        .to_owned();
    let bytes = fs::read(path).with_context(|| path.display().to_string())?;
    let value: Value = serde_json::from_slice(&bytes)
        .with_context(|| format!("{} is not JSON", path.display()))?;
    let (_, report) = analyze(&value, Palette::Light);
    let named_by = references(&name, sources);
    let verdict = judge(&name, report.is_supported(), &named_by);
    let table = render(&name, bytes.len(), &value, &report, &named_by, &verdict);
    Ok(FileScan {
        name,
        verdict,
        table,
    })
}

fn render(
    name: &str,
    size: usize,
    value: &Value,
    report: &Report,
    named_by: &[String],
    verdict: &Verdict,
) -> String {
    let number = |key: &str| value.get(key).and_then(Value::as_f64).unwrap_or(f64::NAN);
    let frames = (number("op") - number("ip")).floor();
    let mut out = String::new();
    let _ = writeln!(
        out,
        "{name}  {size} bytes  {}x{}  {} fps  {frames} frames",
        number("w"),
        number("h"),
        number("fr"),
    );
    let _ = writeln!(
        out,
        "  loaded by: {}",
        if named_by.is_empty() {
            "no page".to_owned()
        } else {
            named_by.join(", ")
        }
    );
    if !report.features.is_empty() {
        let _ = writeln!(out, "  {:<34}{:>8}", "used (supported)", "count");
        for (feature, count) in &report.features {
            let _ = writeln!(out, "    {feature:<32}{count:>8}");
        }
    }
    let unsupported = report.unsupported();
    if !unsupported.is_empty() {
        let _ = writeln!(out, "  {:<34}{:>8}  first at", "not supported", "count");
        for (feature, count) in &unsupported {
            let first = report
                .findings
                .iter()
                .find(|finding| finding.feature == *feature)
                .map_or(String::new(), |finding| finding.at.clone());
            let _ = writeln!(out, "    {feature:<32}{count:>8}  {first}");
        }
    }
    let result = match verdict {
        Verdict::Supported => "supported".to_owned(),
        Verdict::Allowed(reason) => format!("NOT SUPPORTED, allowed: {reason}"),
        Verdict::Failed(reason) => format!("FAILED: {reason}"),
    };
    let _ = writeln!(out, "  result: {result}");
    out
}

/// Run the scan and print the tables. Fails when a file has a failing verdict.
///
/// # Errors
///
/// An error for a file that cannot be read, and when any file fails.
pub fn run(layout: &Layout, files: &[PathBuf]) -> Result<()> {
    let sources = page_sources(&layout.root)?;
    let files = if files.is_empty() {
        default_files(&layout.root)?
    } else {
        files.to_vec()
    };
    if files.is_empty() {
        bail!("no Lottie files to scan");
    }
    let mut failed = Vec::new();
    for path in &files {
        let scan = scan_file(path, &sources)?;
        print!("{}", scan.table);
        println!();
        if let Verdict::Failed(reason) = scan.verdict {
            failed.push(format!("{}: {reason}", scan.name));
        }
    }
    println!("{} file(s) scanned, {} failed", files.len(), failed.len());
    if !failed.is_empty() {
        bail!("{}", failed.join("\n"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(path: &str, text: &str) -> (String, String) {
        (path.to_owned(), text.to_owned())
    }

    #[test]
    fn a_supported_file_passes() {
        assert_eq!(judge("sprout.json", true, &[]), Verdict::Supported);
        let named = vec!["app.js".to_owned()];
        assert_eq!(judge("sprout.json", true, &named), Verdict::Supported);
    }

    #[test]
    fn an_unsupported_file_that_nobody_allows_fails() {
        let verdict = judge("new.json", false, &["app.js".to_owned()]);
        assert!(matches!(verdict, Verdict::Failed(_)), "{verdict:?}");
        let verdict = judge("new.json", false, &[]);
        assert!(matches!(verdict, Verdict::Failed(_)), "{verdict:?}");
    }

    #[test]
    fn an_allowed_file_passes_only_while_no_page_names_it() {
        assert!(matches!(
            judge("hourglass.json", false, &[]),
            Verdict::Allowed(_)
        ));
        let verdict = judge("hourglass.json", false, &["app.js".to_owned()]);
        assert!(matches!(verdict, Verdict::Failed(_)), "{verdict:?}");
    }

    #[test]
    fn an_allowed_file_that_became_supported_fails_until_the_entry_goes() {
        let verdict = judge("hourglass.json", true, &[]);
        assert!(matches!(verdict, Verdict::Failed(_)), "{verdict:?}");
    }

    #[test]
    fn a_page_names_a_file_with_its_path() {
        let sources = [
            page("a.js", "fetch('/static/lottie/sprout.json')"),
            page("b.js", "const x = 'sprout.json';"),
            page("c.rs", "\"static/lottie/hourglass.json.br\""),
        ];
        assert_eq!(references("sprout.json", &sources), vec!["a.js"]);
        // A name with a longer ending still contains the shorter one. That is a false alarm, not a
        // miss, and the loaded files have no such neighbours.
        assert_eq!(references("hourglass.json", &sources), vec!["c.rs"]);
        assert!(references("other.json", &sources).is_empty());
    }

    #[test]
    fn the_repository_files_come_out_as_the_brief_says() -> Result<()> {
        let layout = Layout::discover()?;
        let sources = page_sources(&layout.root)?;
        let dir = layout.root.join(LOTTIE_DIR);
        let sprout = scan_file(&dir.join("sprout.json"), &sources)?;
        assert_eq!(sprout.verdict, Verdict::Supported, "{}", sprout.table);
        assert!(sprout.table.contains("loaded by: "), "{}", sprout.table);
        assert!(
            !sprout.table.contains("loaded by: no page"),
            "{}",
            sprout.table
        );
        let hourglass = scan_file(&dir.join("hourglass.json"), &sources)?;
        assert!(
            matches!(hourglass.verdict, Verdict::Allowed(_)),
            "{}",
            hourglass.table
        );
        for feature in ["animated property", "stroke"] {
            assert!(hourglass.table.contains(feature), "{}", hourglass.table);
        }
        assert!(
            hourglass.table.contains("NOT SUPPORTED"),
            "{}",
            hourglass.table
        );
        Ok(())
    }

    #[test]
    fn the_default_files_are_the_json_files_and_not_their_compressed_copies() -> Result<()> {
        let layout = Layout::discover()?;
        let names: Vec<String> = default_files(&layout.root)?
            .iter()
            .filter_map(|path| path.file_name().and_then(|n| n.to_str()).map(str::to_owned))
            .collect();
        assert!(names.contains(&"sprout.json".to_owned()), "{names:?}");
        assert!(
            names.iter().all(|name| name.ends_with(".json")),
            "{names:?}"
        );
        Ok(())
    }
}
