//! `cargo xtask e2e [filter]`: the end-to-end tests with the real binary, and a table of stories.
//!
//! The tests are integration tests of `ai-intervention-agent`, so `cargo test --workspace` runs
//! them too and needs no help from here. This command builds the binary first, so that a build
//! error does not look like a failing story. It runs only the e2e test files, and it prints one
//! row for each story when they are done.
//!
//! The rows come from a file. Every e2e test appends one line to the file named by
//! `AIIA_E2E_REPORT` when it ends. The line has five fields between tabs: the id of the story,
//! the result (`pass`, `fail` or `skip`), the milliseconds, the title, and the note. A story is
//! skipped when the test cannot run on this machine, and the note says why.

use std::fmt::Write as _;
use std::fs;
use std::process::Command;
use std::time::Instant;

use aiia_contract::Layout;
use anyhow::{Context, Result, bail};

/// The test files with the stories, by the name of the test target. A new e2e test file belongs
/// here, and a test of this module fails when the list and the directory differ.
const TARGETS: [&str; 3] = ["e2e_session", "e2e_state", "e2e_stories"];

/// How many tests of one file run at once. Each one starts up to three processes, and the
/// deadlines of the tests were chosen with this many in mind.
pub const DEFAULT_JOBS: u32 = 4;

/// How a story ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Pass,
    Fail,
    Skip,
}

impl Outcome {
    fn parse(text: &str) -> Option<Self> {
        match text {
            "pass" => Some(Self::Pass),
            "fail" => Some(Self::Fail),
            "skip" => Some(Self::Skip),
            _ => None,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Pass => "pass",
            Self::Fail => "FAIL",
            Self::Skip => "skip",
        }
    }
}

/// One line of the report: one story.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    pub outcome: Outcome,
    pub millis: u64,
    pub title: String,
    pub note: String,
}

/// Read the report file.
///
/// # Errors
///
/// An error for a line that does not have the five fields, for a result that is not `pass`,
/// `fail` or `skip`, and for milliseconds that are not a number.
pub fn parse_report(text: &str) -> Result<Vec<Row>> {
    let mut rows = Vec::new();
    for (index, line) in text.lines().enumerate() {
        if line.is_empty() {
            continue;
        }
        let place = || format!("line {} of the report: {line:?}", index + 1);
        // The note is last, so a tab in it stays in it.
        let fields: Vec<&str> = line.splitn(5, '\t').collect();
        let [id, outcome, millis, title, note] = fields[..] else {
            bail!("{}: expected five fields between tabs", place());
        };
        rows.push(Row {
            id: id.to_owned(),
            outcome: Outcome::parse(outcome)
                .with_context(|| format!("{}: the result must be pass, fail or skip", place()))?,
            millis: millis
                .parse()
                .with_context(|| format!("{}: the milliseconds are not a number", place()))?,
            title: title.to_owned(),
            note: note.to_owned(),
        });
    }
    Ok(rows)
}

/// The table: a row for each story, in the order of the ids, and a line with the totals.
#[must_use]
pub fn render(rows: &[Row]) -> String {
    let mut sorted: Vec<&Row> = rows.iter().collect();
    sorted.sort_by(|a, b| a.id.cmp(&b.id));
    let width = sorted
        .iter()
        .map(|row| row.id.chars().count())
        .max()
        .unwrap_or(0)
        .max("story".len());
    let mut out = String::new();
    let _ = writeln!(out, "{:<width$}  result  seconds  title", "story");
    for row in sorted {
        let note = if row.note.is_empty() {
            String::new()
        } else {
            format!(" (skipped: {})", row.note)
        };
        let _ = writeln!(
            out,
            "{:<width$}  {:<6}  {:>7.1}  {}{note}",
            row.id,
            row.outcome.label(),
            row.millis as f64 / 1000.0,
            row.title
        );
    }
    let count = |wanted: Outcome| rows.iter().filter(|row| row.outcome == wanted).count();
    let _ = writeln!(
        out,
        "total {}: {} pass, {} fail, {} skip",
        rows.len(),
        count(Outcome::Pass),
        count(Outcome::Fail),
        count(Outcome::Skip)
    );
    out
}

/// The end of the run: an error when a story failed, when the test command failed for a reason
/// that left no row (a build error, a test that was killed), and when no story ran at all.
///
/// # Errors
///
/// An error that says which of the three it was.
pub fn verdict(rows: &[Row], tests_passed: bool) -> Result<()> {
    if rows.is_empty() {
        bail!("no story left a row in the report, so the tests did not run");
    }
    let failed: Vec<&str> = rows
        .iter()
        .filter(|row| row.outcome == Outcome::Fail)
        .map(|row| row.id.as_str())
        .collect();
    if !failed.is_empty() {
        bail!("stories that failed: {}", failed.join(", "));
    }
    if !tests_passed {
        bail!("cargo test failed, and no story in the report failed. Its output is above");
    }
    Ok(())
}

/// Build the binary, run the e2e test files, and print the table.
///
/// # Errors
///
/// An error when the build fails, when the tests cannot be started, and when `verdict` says so.
pub fn run(layout: &Layout, filter: &[String], jobs: u32) -> Result<()> {
    let binary = crate::build_binary(layout)?;
    println!("built {}", binary.display());

    let report = std::env::temp_dir().join(format!("aiia-e2e-{}.tsv", std::process::id()));
    fs::write(&report, "").with_context(|| format!("write {}", report.display()))?;
    let started = Instant::now();
    // The files run one after the other, and a file that fails must not hide the rest.
    let status = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()))
        .current_dir(&layout.root)
        .args([
            "test",
            "--package",
            "ai-intervention-agent",
            "--no-fail-fast",
        ])
        .args(TARGETS.iter().flat_map(|target| ["--test", target]))
        .arg("--")
        .arg(format!("--test-threads={jobs}"))
        .args(filter)
        .env("AIIA_E2E_REPORT", &report)
        .status()
        .context("run cargo test")?;
    let text = fs::read_to_string(&report).with_context(|| format!("read {}", report.display()));
    // The file is in the temp directory, so a failed removal costs nothing.
    let _ = fs::remove_file(&report);
    let rows = parse_report(&text?)?;

    println!();
    print!("{}", render(&rows));
    println!("the tests took {:.0} s", started.elapsed().as_secs_f64());
    verdict(&rows, status.success())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn story(id: &str, outcome: Outcome, millis: u64, title: &str, note: &str) -> Row {
        Row {
            id: id.to_owned(),
            outcome,
            millis,
            title: title.to_owned(),
            note: note.to_owned(),
        }
    }

    fn plain(id: &str, outcome: Outcome, millis: u64, note: &str) -> Row {
        story(id, outcome, millis, &format!("title of {id}"), note)
    }

    #[test]
    fn the_report_lines_become_rows() -> Result<()> {
        let text = "8a\tpass\t1073\ttwo processes\t\n\
                    4-python\tskip\t12\tPython client\tno `mcp`\tin it\n\
                    \n\
                    8c\tfail\t4958\ttwo leases\t\n";
        assert_eq!(
            parse_report(text)?,
            vec![
                story("8a", Outcome::Pass, 1073, "two processes", ""),
                story(
                    "4-python",
                    Outcome::Skip,
                    12,
                    "Python client",
                    "no `mcp`\tin it"
                ),
                story("8c", Outcome::Fail, 4958, "two leases", ""),
            ]
        );
        assert!(parse_report("")?.is_empty());
        Ok(())
    }

    #[test]
    fn a_line_that_is_not_a_row_is_an_error_with_its_place() {
        let cases = [
            ("8a\tpass\t10\ttitle", "line 1", "five fields"),
            ("8a\tpass\t10\ttitle\t\nx", "line 2", "five fields"),
            ("8a\tpassed\t10\ttitle\t", "line 1", "pass, fail or skip"),
            ("8a\tpass\tten\ttitle\t", "line 1", "not a number"),
            ("8a\tpass\t-5\ttitle\t", "line 1", "not a number"),
        ];
        for (text, place, reason) in cases {
            let err = format!("{:#}", parse_report(text).expect_err(text));
            assert!(
                err.contains(place) && err.contains(reason),
                "{text:?}: {err}"
            );
        }
    }

    #[test]
    fn the_table_lists_the_stories_by_id_and_totals_them() {
        let rows = [
            plain("8c", Outcome::Fail, 4958, ""),
            plain("4-python", Outcome::Skip, 12, "no `mcp`"),
            plain("rig", Outcome::Pass, 61_500, ""),
        ];
        assert_eq!(
            render(&rows),
            "story     result  seconds  title\n\
             4-python  skip        0.0  title of 4-python (skipped: no `mcp`)\n\
             8c        FAIL        5.0  title of 8c\n\
             rig       pass       61.5  title of rig\n\
             total 3: 1 pass, 1 fail, 1 skip\n"
        );
        assert_eq!(
            render(&[]),
            "story  result  seconds  title\ntotal 0: 0 pass, 0 fail, 0 skip\n"
        );
    }

    #[test]
    fn the_run_fails_for_a_failed_story_for_a_silent_failure_and_for_no_story() {
        let pass = plain("a", Outcome::Pass, 1, "");
        let skip = plain("b", Outcome::Skip, 1, "why");
        let fail = plain("c", Outcome::Fail, 1, "");
        let cases: [(&[Row], bool, Option<&str>); 6] = [
            (&[pass.clone(), skip.clone()], true, None),
            (&[], true, Some("no story left a row")),
            (&[], false, Some("no story left a row")),
            (&[pass.clone(), fail.clone()], false, Some("failed: c")),
            (&[pass.clone(), fail], true, Some("failed: c")),
            (&[pass, skip], false, Some("no story in the report failed")),
        ];
        for (rows, tests_passed, expected) in cases {
            match (verdict(rows, tests_passed), expected) {
                (Ok(()), None) => {}
                (Err(err), Some(text)) => {
                    assert!(err.to_string().contains(text), "{err} lacks {text:?}");
                }
                (got, _) => panic!("{rows:?} {tests_passed}: {got:?} is not {expected:?}"),
            }
        }
    }

    #[test]
    fn the_list_of_targets_is_the_set_of_e2e_test_files() -> Result<()> {
        let layout = Layout::discover()?;
        let dir = layout.root.join("crates/ai-intervention-agent/tests");
        let mut on_disk: Vec<String> = fs::read_dir(&dir)
            .with_context(|| dir.display().to_string())?
            .map(|entry| entry.map(|entry| entry.path()))
            .collect::<std::io::Result<Vec<_>>>()?
            .into_iter()
            .filter(|path| path.extension().is_some_and(|ext| ext == "rs"))
            .filter_map(|path| Some(path.file_stem()?.to_str()?.to_owned()))
            .filter(|stem| stem.starts_with("e2e_"))
            .collect();
        on_disk.sort();
        assert_eq!(on_disk, TARGETS);
        Ok(())
    }
}
