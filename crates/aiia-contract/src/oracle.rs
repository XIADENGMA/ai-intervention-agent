//! Where the Python oracle is.
//!
//! The oracle is the Python product at the tag `python-oracle-final`. A checkout that still holds
//! `src/ai_intervention_agent/server.py` is its own oracle. Any later checkout reads the oracle
//! from a worktree of the tag, which `AIIA_ORACLE_ROOT` names. The folder holds `src/` with the
//! Python package and the `tools/golden/serve.py` of the same commit, so the two always fit.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use anyhow::{Result, bail};

/// The variable that names the folder of the oracle.
pub const ROOT_VAR: &str = "AIIA_ORACLE_ROOT";

/// The variable that names the Python that runs the oracle. Without it the tools use
/// `.venv/bin/python` in the oracle folder. The oracle needs the packages of the old product
/// (Flask, FastMCP and others), which the lock file of the tag names, so make that `.venv` with
/// `uv sync --frozen --no-install-project --no-dev` in the oracle folder. The `.venv` of the main
/// checkout cannot serve: its lock file names the development tools only, and `uv sync` removes
/// every other package from it.
pub const PYTHON_VAR: &str = "AIIA_ORACLE_PYTHON";

/// A folder holds the Python product when this file is in it.
const MARKER: &str = "src/ai_intervention_agent/server.py";

/// The command that makes an oracle folder.
pub const SETUP: &str = "git worktree add /private/tmp/aiia-oracle python-oracle-final";

/// The folder of the oracle and the Python that runs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub root: PathBuf,
    pub python: PathBuf,
}

impl Found {
    /// The folder that holds the `ai_intervention_agent` package.
    pub fn src(&self) -> PathBuf {
        self.root.join("src")
    }

    /// The script that starts the Web UI of the oracle for a scenario.
    pub fn serve_script(&self) -> PathBuf {
        self.root.join("tools/golden/serve.py")
    }
}

/// The text that tells a reader how to get an oracle.
pub fn how_to_get_one() -> String {
    format!("Run `{SETUP}` and set {ROOT_VAR}=/private/tmp/aiia-oracle.")
}

/// Find the oracle. `repo` is the root of the checkout that runs the tool. `var` reads the
/// environment, so that a test chooses the values.
///
/// # Errors
///
/// An error that says what to run when no oracle folder is named and `repo` is not one, when the
/// named folder holds no Python product, and when the Python is not there.
pub fn locate(repo: &Path, var: &dyn Fn(&str) -> Option<OsString>) -> Result<Found> {
    let named = var(ROOT_VAR).filter(|value| !value.is_empty());
    let root = match named {
        Some(value) => {
            let root = PathBuf::from(value);
            if !root.join(MARKER).is_file() {
                bail!(
                    "{ROOT_VAR}={} holds no {MARKER}. {}",
                    root.display(),
                    how_to_get_one()
                );
            }
            root
        }
        None if repo.join(MARKER).is_file() => repo.to_path_buf(),
        None => bail!(
            "this checkout holds no Python oracle ({} has no {MARKER}) and {ROOT_VAR} is not set. {}",
            repo.display(),
            how_to_get_one()
        ),
    };
    let python = var(PYTHON_VAR)
        .filter(|value| !value.is_empty())
        .map_or_else(|| root.join(".venv/bin/python"), PathBuf::from);
    if !python.is_file() {
        bail!(
            "the oracle python is not at {}. Set {PYTHON_VAR} to a Python that has the packages of \
             the oracle, or make the .venv of the oracle folder with `uv sync --frozen \
             --no-install-project --no-dev`",
            python.display()
        );
    }
    let found = Found { root, python };
    if !found.serve_script().is_file() {
        bail!(
            "the oracle folder {} has no tools/golden/serve.py. {}",
            found.root.display(),
            how_to_get_one()
        );
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    /// A folder with the files that make an oracle, and a stand-in for the Python.
    fn oracle_folder(dir: &Path) -> PathBuf {
        for file in [MARKER, "tools/golden/serve.py", "python"] {
            let path = dir.join(file);
            std::fs::create_dir_all(path.parent().expect("a parent")).expect("folder");
            std::fs::write(path, "").expect("file");
        }
        dir.to_path_buf()
    }

    fn env(pairs: &[(&str, &Path)]) -> BTreeMap<String, OsString> {
        pairs
            .iter()
            .map(|(name, value)| ((*name).to_owned(), value.as_os_str().to_owned()))
            .collect()
    }

    fn locate_with(repo: &Path, vars: &BTreeMap<String, OsString>) -> Result<Found> {
        locate(repo, &|name| vars.get(name).cloned())
    }

    #[test]
    fn the_named_folder_is_the_oracle_even_when_the_checkout_has_one() {
        let repo = tempfile::tempdir().expect("repo");
        let own = oracle_folder(repo.path());
        let other = tempfile::tempdir().expect("other");
        let named = oracle_folder(other.path());
        let python = own.join("python");
        let vars = env(&[(ROOT_VAR, &named), (PYTHON_VAR, &python)]);
        let found = locate_with(&own, &vars).expect("found");
        assert_eq!(found.root, named);
        assert_eq!(found.python, python);
        assert_eq!(found.src(), named.join("src"));
        assert_eq!(found.serve_script(), named.join("tools/golden/serve.py"));
    }

    #[test]
    fn a_checkout_that_still_holds_the_python_product_is_its_own_oracle() {
        let repo = tempfile::tempdir().expect("repo");
        let own = oracle_folder(repo.path());
        let python = own.join("python");
        let found = locate_with(&own, &env(&[(PYTHON_VAR, &python)])).expect("found");
        assert_eq!(found.root, own);
    }

    #[test]
    fn the_python_defaults_to_the_virtual_environment_of_the_folder() {
        let repo = tempfile::tempdir().expect("repo");
        let own = oracle_folder(repo.path());
        let venv = own.join(".venv/bin");
        std::fs::create_dir_all(&venv).expect("folder");
        std::fs::write(venv.join("python"), "").expect("file");
        let found = locate_with(&own, &BTreeMap::new()).expect("found");
        assert_eq!(found.python, venv.join("python"));
    }

    #[test]
    fn a_checkout_without_python_and_without_a_name_says_what_to_run() {
        let repo = tempfile::tempdir().expect("repo");
        let error = locate_with(repo.path(), &BTreeMap::new())
            .expect_err("no oracle")
            .to_string();
        assert!(error.contains(SETUP), "{error}");
        assert!(error.contains(ROOT_VAR), "{error}");
    }

    #[test]
    fn a_named_folder_without_python_code_is_refused() {
        let repo = tempfile::tempdir().expect("repo");
        let empty = tempfile::tempdir().expect("empty");
        let vars = env(&[(ROOT_VAR, empty.path())]);
        let error = locate_with(repo.path(), &vars)
            .expect_err("empty folder")
            .to_string();
        assert!(
            error.contains(&empty.path().display().to_string()),
            "{error}"
        );
        assert!(error.contains(SETUP), "{error}");
    }

    #[test]
    fn an_empty_name_counts_as_no_name() {
        let repo = tempfile::tempdir().expect("repo");
        let mut vars = BTreeMap::new();
        vars.insert(ROOT_VAR.to_owned(), OsString::new());
        let error = locate_with(repo.path(), &vars)
            .expect_err("no oracle")
            .to_string();
        assert!(error.contains("is not set"), "{error}");
    }

    #[test]
    fn a_missing_python_names_the_variable_to_set() {
        let repo = tempfile::tempdir().expect("repo");
        let own = oracle_folder(repo.path());
        let missing = own.join("no-such-python");
        let error = locate_with(&own, &env(&[(PYTHON_VAR, &missing)]))
            .expect_err("no python")
            .to_string();
        assert!(error.contains(PYTHON_VAR), "{error}");
    }
}
