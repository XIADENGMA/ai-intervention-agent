mod build;
mod e2e;
mod lottie_scan;

use std::path::PathBuf;
use std::process::Command;

use aiia_contract::{Layout, Source, coverage, mcp, suite};
use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};

mod ui;
mod wasm_report;

/// Build and verification tasks.
#[derive(Debug, Parser)]
#[command(name = "xtask")]
struct Args {
    #[command(subcommand)]
    command: Task,
}

#[derive(Debug, Subcommand)]
enum Task {
    /// Print the workspace root.
    Root,
    /// The golden contract between the Python oracle and the Rust server.
    #[command(subcommand)]
    Contract(Contract),
    /// Build the release binary with the page inside it: `build-ui`, `size-gate`, then
    /// `cargo build --release --locked`.
    Build {
        /// Embed the page files that `assets/wasm` already holds instead of building them again.
        #[arg(long)]
        skip_ui: bool,
    },
    /// Build the WebAssembly page: cargo, wasm-bindgen, wasm-opt, the loader, `.br` and `.gz`.
    BuildUi {
        /// Write the files here instead of `crates/ai-intervention-agent/assets/wasm`.
        #[arg(long)]
        out_dir: Option<PathBuf>,
    },
    /// Print the brotli size of the built page files and fail above the budget.
    SizeGate {
        /// Read the files from here instead of `crates/ai-intervention-agent/assets/wasm`.
        #[arg(long)]
        dir: Option<PathBuf>,
        /// The budget for all the files together, in kilobytes of 1000 bytes.
        #[arg(long, default_value_t = ui::BUDGET_KB)]
        budget_kb: u64,
    },
    /// Build the page again with its name section kept and print where the bytes of the module
    /// go: code and data by section, code by crate and by module, the biggest functions.
    ///
    /// It writes into a folder of the target directory, never into the files of `build-ui`, and
    /// checks no budget.
    SizeReport {
        /// How many functions, modules and data segments each list shows.
        #[arg(long, short = 'n', default_value_t = 25)]
        top: usize,
        /// Read this module, which needs its name section, instead of building one.
        #[arg(long)]
        module: Option<PathBuf>,
    },
    /// Read the Lottie files and fail on anything the page's player does not draw.
    LottieScan {
        /// Files to scan. Without any, every `static/lottie/*.json`.
        files: Vec<PathBuf>,
    },
    /// Build the binary, run the end-to-end tests and print a table of the stories.
    E2e {
        /// Only tests whose name contains one of these words.
        filter: Vec<String>,
        /// How many tests of one test file run at once.
        #[arg(long, default_value_t = e2e::DEFAULT_JOBS, value_parser = clap::value_parser!(u32).range(1..))]
        jobs: u32,
    },
}

#[derive(Debug, Subcommand)]
enum Contract {
    /// Run scenarios against the Python oracle and write the golden files. The oracle is the
    /// folder that `AIIA_ORACLE_ROOT` names, a worktree of the tag `python-oracle-final`.
    Record {
        /// Only scenarios whose name contains one of these words.
        filter: Vec<String>,
        /// Record from the Rust server instead. For the answers that the cutover changed on
        /// purpose, the main page above all. The golden file says `rust server` in
        /// `recorded_with`.
        #[arg(long)]
        rust: bool,
        /// With `--rust`: use this binary instead of building `ai-intervention-agent`.
        #[arg(long, env = "AIIA_CANDIDATE_BIN", requires = "rust")]
        binary: Option<PathBuf>,
    },
    /// Run scenarios against the Rust binary and compare with the golden files.
    Verify {
        /// Only scenarios whose name contains one of these words.
        filter: Vec<String>,
        /// Show the differences of pending scenarios too.
        #[arg(long, short)]
        verbose: bool,
        /// Use this binary instead of building `ai-intervention-agent`.
        #[arg(long, env = "AIIA_CANDIDATE_BIN")]
        binary: Option<PathBuf>,
    },
    /// Run the MCP scenarios against the Python server and write the golden files. It needs the
    /// oracle, like `record`.
    McpRecord {
        /// Only scenarios whose name contains one of these words.
        filter: Vec<String>,
        /// Include the scenarios that take many seconds.
        #[arg(long)]
        slow: bool,
    },
    /// Run the MCP scenarios against the Rust binary and compare with the golden files.
    McpVerify {
        /// Only scenarios whose name contains one of these words.
        filter: Vec<String>,
        /// Show the differences of pending scenarios too.
        #[arg(long, short)]
        verbose: bool,
        /// Include the scenarios that take many seconds.
        #[arg(long)]
        slow: bool,
        /// Use this binary instead of building `ai-intervention-agent`.
        #[arg(long, env = "AIIA_CANDIDATE_BIN")]
        binary: Option<PathBuf>,
    },
    /// Show which routes of the oracle the golden files exercise.
    Coverage,
    /// Dump the oracle's route table to contract/routes.json. It needs the oracle, like `record`.
    Routes,
}

fn main() -> Result<()> {
    match Args::parse().command {
        Task::Root => println!("{}", Layout::discover()?.root.display()),
        Task::Contract(Contract::Record {
            filter,
            rust,
            binary,
        }) => record(&filter, rust, binary)?,
        Task::Contract(Contract::Verify {
            filter,
            verbose,
            binary,
        }) => verify(&filter, verbose, binary)?,
        Task::Contract(Contract::McpRecord { filter, slow }) => mcp_record(&filter, slow)?,
        Task::Contract(Contract::McpVerify {
            filter,
            verbose,
            slow,
            binary,
        }) => mcp_verify(&filter, verbose, slow, binary)?,
        Task::Contract(Contract::Coverage) => show_coverage()?,
        Task::Contract(Contract::Routes) => dump_routes()?,
        Task::Build { skip_ui } => build::run(&Layout::discover()?.root, skip_ui)?,
        Task::BuildUi { out_dir } => ui::build_ui(&Layout::discover()?.root, out_dir)?,
        Task::SizeGate { dir, budget_kb } => {
            ui::size_gate(&Layout::discover()?.root, dir, budget_kb)?;
        }
        Task::SizeReport { top, module } => {
            ui::size_report(&Layout::discover()?.root, top, module)?;
        }
        Task::LottieScan { files } => lottie_scan::run(&Layout::discover()?, &files)?,
        Task::E2e { filter, jobs } => e2e::run(&Layout::discover()?, &filter, jobs)?,
    }
    Ok(())
}

fn record(filter: &[String], rust: bool, binary: Option<PathBuf>) -> Result<()> {
    let layout = Layout::discover()?;
    let scenarios = layout.load_scenarios(filter)?;
    let source = if rust {
        if let Some(note) = ui::page_build_note(&layout.root) {
            eprintln!("{note}");
        }
        let binary = match binary {
            Some(binary) => binary,
            None => build_binary(&layout)?,
        };
        Source::Rust { binary }
    } else {
        Source::Oracle
    };
    let results = suite::record_all(&layout, &scenarios, suite::default_jobs(), &source);
    let mut failed = 0;
    for (name, result) in results {
        match result {
            Ok(()) => println!("recorded {name}"),
            Err(err) => {
                failed += 1;
                println!(
                    "FAILED   {name}\n    {}",
                    format!("{err:#}").replace('\n', "\n    ")
                );
            }
        }
    }
    if failed > 0 {
        bail!("{failed} scenarios did not record");
    }
    Ok(())
}

fn verify(filter: &[String], verbose: bool, binary: Option<PathBuf>) -> Result<()> {
    let layout = Layout::discover()?;
    if let Some(note) = ui::page_build_note(&layout.root) {
        eprintln!("{note}");
    }
    let binary = match binary {
        Some(b) => b,
        None => build_binary(&layout)?,
    };
    let scenarios = layout.load_scenarios(filter)?;
    let report = suite::verify_all(
        &layout,
        &binary,
        &scenarios,
        suite::default_jobs(),
        filter.is_empty(),
    )?;
    print!("{}", report.render(verbose));
    if !report.ok() {
        bail!("contract verification failed");
    }
    Ok(())
}

fn mcp_record(filter: &[String], slow: bool) -> Result<()> {
    let layout = Layout::discover()?;
    let scenarios = layout.load_mcp_scenarios(filter, slow)?;
    let results = mcp::suite::record_all(&layout, &scenarios, suite::default_jobs());
    let mut failed = 0;
    for (name, result) in results {
        match result {
            Ok(()) => println!("recorded {name}"),
            Err(err) => {
                failed += 1;
                println!(
                    "FAILED   {name}\n    {}",
                    format!("{err:#}").replace('\n', "\n    ")
                );
            }
        }
    }
    if failed > 0 {
        bail!("{failed} MCP scenarios did not record");
    }
    Ok(())
}

fn mcp_verify(filter: &[String], verbose: bool, slow: bool, binary: Option<PathBuf>) -> Result<()> {
    let layout = Layout::discover()?;
    let binary = match binary {
        Some(b) => b,
        None => build_binary(&layout)?,
    };
    let scenarios = layout.load_mcp_scenarios(filter, slow)?;
    let report = mcp::suite::verify_all(
        &layout,
        &binary,
        &scenarios,
        suite::default_jobs(),
        filter.is_empty() && slow,
    )?;
    print!("{}", report.render(verbose));
    if !report.ok() {
        bail!("MCP contract verification failed");
    }
    Ok(())
}

fn build_binary(layout: &Layout) -> Result<PathBuf> {
    let status = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()))
        .current_dir(&layout.root)
        .args(["build", "--package", "ai-intervention-agent", "--quiet"])
        .status()
        .context("run cargo build")?;
    if !status.success() {
        bail!("cargo build failed");
    }
    let target = std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| layout.root.join("target"));
    Ok(target.join("debug").join("ai-intervention-agent"))
}

fn show_coverage() -> Result<()> {
    let layout = Layout::discover()?;
    let scenarios = layout.load_scenarios(&[])?;
    let mut goldens = Vec::new();
    for s in &scenarios {
        if layout.golden_path(&s.name).exists() {
            goldens.push(layout.load_golden(&s.name)?);
        }
    }
    let rows = coverage::report(&layout.routes_file(), &goldens)?;
    let mut uncovered = 0;
    for row in &rows {
        let statuses: Vec<String> = row.statuses.iter().map(ToString::to_string).collect();
        if row.exchanges == 0 {
            uncovered += 1;
        }
        println!(
            "{:<5} {:<6} {:<54} {:>3} calls  statuses [{}]",
            if row.exchanges == 0 { "GAP" } else { "ok" },
            row.method,
            row.template,
            row.exchanges,
            statuses.join(" ")
        );
    }
    println!("{} of {} routes have no scenario", uncovered, rows.len());
    let no_error = coverage::without_error_status(&rows);
    println!(
        "{} of {} routes show no error status{}",
        no_error.len(),
        rows.len(),
        route_names(&no_error)
    );
    let no_success = coverage::without_success_status(&rows);
    println!(
        "{} of {} routes show no success status{}",
        no_success.len(),
        rows.len(),
        route_names(&no_success)
    );
    Ok(())
}

/// `: GET /a, POST /b` for a list of routes, and nothing for an empty list.
fn route_names(rows: &[&coverage::RouteCoverage]) -> String {
    if rows.is_empty() {
        return String::new();
    }
    let names: Vec<String> = rows
        .iter()
        .map(|row| format!("{} {}", row.method, row.template))
        .collect();
    format!(": {}", names.join(", "))
}

fn dump_routes() -> Result<()> {
    let layout = Layout::discover()?;
    let aiia_contract::Target::Oracle {
        python, root, src, ..
    } = layout.oracle()?
    else {
        bail!("oracle target expected");
    };
    // The script of the oracle folder imports the package next to it. The table goes to this
    // checkout, which keeps `contract/routes.json`.
    let status = Command::new(python)
        .current_dir(&root)
        .env("PYTHONPATH", src)
        .arg(root.join("tools/golden/dump_routes.py"))
        .arg(layout.routes_file())
        .status()
        .context("run dump_routes.py")?;
    if !status.success() {
        bail!("dump_routes.py failed");
    }
    Ok(())
}
