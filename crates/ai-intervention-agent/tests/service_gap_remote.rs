//! The probe for SSH and WSL, against the Python tests of
//! `tests/test_remote_environment_detector_r225.py`.
//!
//! The probe is a function of four variables and one file, so the recorded vector
//! `service_web_run` already holds it. Its `remote` list runs Python over every kind of value of
//! the four variables (set, empty, white space of every kind, both of a pair, all four) and over
//! the text of `/proc/version` (a Microsoft kernel in three spellings, other kernels, no file, a
//! directory, bytes that are not UTF-8). `vectors_service_web_run.rs` replays it. The 19 cases
//! of the Python file land there like this:
//!
//! - `TestNoRemoteBaseline`, `TestSshDetection` (five cases), `TestWslDetection` (the cases
//!   except `permission_error`) and `test_ssh_and_wsl_can_coexist`: the `remote` list of the
//!   vector. The key set of `TestSchemaInvariants` is in it too: a case compares the whole
//!   record, and the record has four fields.
//! - `TestWebUiIntegrationGuard` (three cases) reads the text of `web_ui.py`. The behavior
//!   behind it is that a loopback host shows the hint with the recipe `ssh -L` and another host
//!   does not. The `runs` list of the same vector holds that for ten hosts and three kinds of
//!   session, and `web_process.rs::a_session_over_ssh_or_in_wsl_gets_the_hint_for_a_loopback_host`
//!   runs the binary with the variable set.
//! - The two cases below need a real host and cannot be a vector.

#[cfg(unix)]
use std::fs;
use std::path::Path;

#[cfg(unix)]
use ai_intervention_agent::config::env::MapEnv;
use ai_intervention_agent::config::env::ProcessEnv;
use ai_intervention_agent::web::remote_environment::{
    PROC_VERSION_PATH, detect_remote_environment,
};

/// `test_proc_version_permission_error_silent_degrade`. A kernel file that the process may not
/// read says nothing: the host is not called WSL, and nothing fails. The test asks the file system
/// whether it may read, because a process that runs as root reads any file. The probe must answer
/// "WSL" exactly when the text can be read.
#[cfg(unix)]
#[test]
fn a_kernel_file_that_cannot_be_read_says_nothing() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().expect("temp dir");
    let file = dir.path().join("version");
    fs::write(&file, "Linux version 5.15.0-microsoft-standard").expect("write");
    fs::set_permissions(&file, fs::Permissions::from_mode(0o000)).expect("chmod");
    let readable = fs::read(&file).is_ok();

    let found = detect_remote_environment(&MapEnv::default(), &file);

    assert_eq!(found.is_wsl, readable, "readable: {readable}");
    assert_eq!(found.wsl_source.is_some(), readable);
    assert!(!found.is_ssh);
}

/// `test_real_call_completes_and_returns_typed_dict_shape`. The probe runs on the real
/// environment and the real `/proc/version` of the host that runs the tests. What it finds
/// depends on the host. The record must agree with itself, and each source must be a name that
/// the probe knows.
#[test]
fn the_probe_of_the_real_host_completes_and_agrees_with_itself() {
    let found = detect_remote_environment(&ProcessEnv, Path::new(PROC_VERSION_PATH));

    assert_eq!(found.is_ssh, found.ssh_source.is_some());
    assert_eq!(found.is_wsl, found.wsl_source.is_some());
    if let Some(source) = &found.ssh_source {
        assert!(
            ["SSH_CONNECTION", "SSH_CLIENT"].contains(&source.as_str()),
            "{source}"
        );
    }
    if let Some(source) = &found.wsl_source {
        assert!(
            ["WSL_DISTRO_NAME", "WSL_INTEROP", PROC_VERSION_PATH].contains(&source.as_str()),
            "{source}"
        );
    }
}
