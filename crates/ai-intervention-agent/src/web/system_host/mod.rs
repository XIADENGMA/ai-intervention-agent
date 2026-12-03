//! What the `/api/system/*` routes of this group need from the computer.
//!
//! The routes open the config file in an editor, say how other devices can reach the Web UI,
//! and rotate the API token. This module holds the parts that are not HTTP. They run no
//! process and read no global state on their own: the environment, the platform, the working
//! directory, the template lookup, the editor launcher and the network probe come in through
//! [`HostServices`], so a test can replace each one.
//!
//! - [`which`] is `shutil.which`.
//! - [`pathlib`] is `Path.expanduser()` and `Path.resolve()`.
//! - [`editor`] chooses the program, and [`allowed`] chooses the files it may open.
//! - [`launch`] starts the program.
//! - [`gate`], [`token`] and [`base_url`] answer who may ask, how old the token is and which
//!   address other devices use.

pub mod allowed;
pub mod base_url;
pub mod config_view;
pub mod editor;
pub mod gate;
pub mod launch;
pub mod pathlib;
pub mod services;
pub mod token;
pub mod which;

pub use launch::{EditorLauncher, LaunchError, ProcessLauncher, RecordingLauncher};
pub use services::{HostServices, Machine, Services};
