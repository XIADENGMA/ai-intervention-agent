//! Starting the editor. The route builds the command, and a launcher runs it.
//!
//! The launcher is a trait so that no test starts a real editor. [`ProcessLauncher`] is the real
//! one and [`RecordingLauncher`] is the fake that the tests use.

use std::io;
use std::process::{Command, Stdio};
use std::sync::{Mutex, PoisonError};

/// Why the command did not start. Python tells `FileNotFoundError` from the other `OSError`s,
/// and the route answers each with a text of its own.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LaunchError {
    /// The program is not there, though the search found it a moment ago.
    #[error("the program does not exist: {0}")]
    NotFound(String),
    /// Any other reason: permission, a file that is no program, a full process table.
    #[error("{0}")]
    Failed(String),
}

/// Runs a command and does not wait for it.
pub trait EditorLauncher: Send + Sync {
    /// Start `command`, whose first item is the program. The standard streams of the program are
    /// closed, and it lives on when this server stops.
    fn launch(&self, command: &[String]) -> Result<(), LaunchError>;
}

/// `subprocess.Popen(command, stdin=DEVNULL, stdout=DEVNULL, stderr=DEVNULL, close_fds=True,
/// start_new_session=True, shell=False)`.
///
/// There is no shell, so a name with a space or a quote in it stays one argument. The program
/// gets a process group of its own, so that a Ctrl-C at the terminal of the server does not
/// reach it. Python makes a new session, which Rust offers only through `unsafe`.
#[derive(Debug, Default, Clone, Copy)]
pub struct ProcessLauncher;

impl EditorLauncher for ProcessLauncher {
    fn launch(&self, command: &[String]) -> Result<(), LaunchError> {
        let Some((program, arguments)) = command.split_first() else {
            return Err(LaunchError::Failed("the command is empty".to_owned()));
        };
        let mut process = Command::new(program);
        process
            .args(arguments)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            process.process_group(0);
        }
        match process.spawn() {
            Ok(mut child) => {
                // Nobody reads the exit status. A thread collects it so that no zombie stays
                // in the process table while the server runs. If no thread can be made the
                // child is left, which costs one table entry.
                let _ = std::thread::Builder::new()
                    .name("editor-reaper".to_owned())
                    .spawn(move || {
                        let _ = child.wait();
                    });
                Ok(())
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                Err(LaunchError::NotFound(error.to_string()))
            }
            Err(error) => Err(LaunchError::Failed(error.to_string())),
        }
    }
}

/// A launcher that starts nothing. It keeps the commands it was given and answers with the
/// error it was told to give, or with success.
#[derive(Debug, Default)]
pub struct RecordingLauncher {
    calls: Mutex<Vec<Vec<String>>>,
    failure: Option<LaunchError>,
}

impl RecordingLauncher {
    /// A launcher that always succeeds.
    pub fn new() -> Self {
        Self::default()
    }

    /// A launcher that always fails with `error`.
    pub fn failing(error: LaunchError) -> Self {
        Self {
            calls: Mutex::default(),
            failure: Some(error),
        }
    }

    /// The commands given so far, oldest first.
    pub fn calls(&self) -> Vec<Vec<String>> {
        self.calls
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl EditorLauncher for RecordingLauncher {
    fn launch(&self, command: &[String]) -> Result<(), LaunchError> {
        self.calls
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(command.to_vec());
        self.failure.clone().map_or(Ok(()), Err)
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn a_missing_program_is_not_found() {
        let result = ProcessLauncher.launch(&["/nonexistent/editor".to_owned()]);
        assert!(
            matches!(result, Err(LaunchError::NotFound(_))),
            "{result:?}"
        );
    }

    #[test]
    fn a_file_that_is_no_program_is_another_failure() {
        let dir = tempfile::tempdir().expect("temp dir");
        let file = dir.path().join("plain");
        std::fs::write(&file, "text").expect("write");
        let result = ProcessLauncher.launch(&[file.to_string_lossy().into_owned()]);
        assert!(matches!(result, Err(LaunchError::Failed(_))), "{result:?}");
    }

    #[test]
    fn a_program_that_exists_starts() {
        let result =
            ProcessLauncher.launch(&["/bin/sh".to_owned(), "-c".to_owned(), "exit 0".to_owned()]);
        assert_eq!(result, Ok(()));
    }

    #[test]
    fn the_recorder_keeps_the_commands() {
        let launcher = RecordingLauncher::new();
        assert_eq!(launcher.launch(&["a".to_owned(), "b".to_owned()]), Ok(()));
        assert_eq!(launcher.calls(), vec![vec!["a".to_owned(), "b".to_owned()]]);
        let failing = RecordingLauncher::failing(LaunchError::Failed("no".to_owned()));
        assert_eq!(
            failing.launch(&["a".to_owned()]),
            Err(LaunchError::Failed("no".to_owned()))
        );
        assert_eq!(failing.calls().len(), 1);
    }
}
