//! Hot reload of the config file. A port of `config_modules/file_watcher.py`.
//!
//! A task looks at the modification time of the file every two seconds. When it is newer than
//! the time the manager last saw, the manager reads the file again and runs its callbacks. The
//! manager notes the time of its own writes, so it does not reload what it wrote. There is no
//! other debounce: an editor that saves twice within one interval is seen once.
//!
//! The wait between two looks goes through [`Pace`], so that a test decides when the next look
//! happens.

use std::future::Future;
use std::sync::Arc;
use std::sync::Weak;
use std::time::Duration;

use tokio::task::JoinHandle;

use super::error::ConfigError;
use super::manager::{ConfigManager, Shared, exists, mtime_seconds};

/// The interval of the watcher in the program.
pub const DEFAULT_INTERVAL: Duration = Duration::from_secs(2);

#[derive(Default)]
pub(super) struct WatcherState {
    pub(super) running: bool,
    task: Option<JoinHandle<()>>,
}

/// How the watcher waits between two looks at the file.
pub trait Pace: Send + 'static {
    /// Return after `interval`, or when the test lets it.
    fn wait(&mut self, interval: Duration) -> impl Future<Output = ()> + Send;
}

/// The wait of the program: a timer of the runtime.
#[derive(Debug, Clone, Copy, Default)]
pub struct RuntimePace;

impl Pace for RuntimePace {
    async fn wait(&mut self, interval: Duration) {
        tokio::time::sleep(interval).await;
    }
}

async fn watch_loop<P: Pace>(manager: Weak<Shared>, interval: Duration, mut pace: P) {
    tracing::debug!("config file watch loop started");
    loop {
        let Some(shared) = manager.upgrade() else {
            return;
        };
        if !shared.lock().watcher.running {
            return;
        }
        let owner = ConfigManager { shared };
        // The look reads the file and runs callbacks of the program. A blocking thread keeps
        // them off the threads that serve requests. The manager is held for the look only, not
        // for the wait.
        if tokio::task::spawn_blocking(move || owner.poll_config_file())
            .await
            .is_err()
        {
            tracing::warn!("a look at the config file ended in a panic, the watcher goes on");
        }
        pace.wait(interval).await;
    }
}

impl Shared {
    /// `stop_file_watcher`. The task ends at its next wait. A look that is under way finishes.
    pub(super) fn stop_file_watcher(&self) {
        let task = {
            let mut st = self.lock();
            if !st.watcher.running {
                tracing::debug!("the file watcher is not running");
                return;
            }
            st.watcher.running = false;
            st.watcher.task.take()
        };
        if let Some(task) = task {
            task.abort();
        }
        tracing::info!("config file watcher stopped");
    }
}

impl ConfigManager {
    /// Start the watcher on the current tokio runtime. Starting a running watcher does
    /// nothing. When the file changed since the manager read it, it is read again first.
    pub fn start_file_watcher(&self, interval: Duration) -> Result<(), ConfigError> {
        self.start_file_watcher_with(interval, RuntimePace)
    }

    /// [`start_file_watcher`](Self::start_file_watcher) with a pace of your own.
    pub fn start_file_watcher_with<P: Pace>(
        &self,
        interval: Duration,
        pace: P,
    ) -> Result<(), ConfigError> {
        let runtime = {
            let mut st = self.shared.lock();
            if st.watcher.running {
                tracing::debug!("the file watcher is already running");
                return Ok(());
            }
            let runtime = tokio::runtime::Handle::try_current().map_err(|_| {
                ConfigError::Other("the file watcher needs a tokio runtime".to_owned())
            })?;
            st.watcher.running = true;
            runtime
        };
        self.sync_with_file_on_start();
        let task = runtime.spawn(watch_loop(Arc::downgrade(&self.shared), interval, pace));
        self.shared.lock().watcher.task = Some(task);
        tracing::info!(
            "config file watcher started, interval {} s",
            interval.as_secs_f64()
        );
        Ok(())
    }

    /// Stop the watcher. Stopping a watcher that does not run does nothing.
    pub fn stop_file_watcher(&self) {
        self.shared.stop_file_watcher();
    }

    pub fn is_file_watcher_running(&self) -> bool {
        self.shared.lock().watcher.running
    }

    /// The first state of the file when the watcher starts. A file that is newer than what the
    /// manager read is read now, because nobody else would notice it.
    fn sync_with_file_on_start(&self) {
        let result = (|| -> Result<(), ConfigError> {
            let path = self.config_file();
            if !exists(&path)? {
                return Ok(());
            }
            let current = mtime_seconds(&path).map_err(|source| ConfigError::Read {
                path: path.clone(),
                source,
            })?;
            let mut st = self.shared.lock();
            if st.last_file_mtime != 0.0 && current > st.last_file_mtime {
                tracing::info!(
                    "the config file changed before the watcher started, reading it again"
                );
                st.last_file_mtime = current;
                self.shared.reload(&mut st);
                drop(st);
                self.shared.trigger_callbacks();
            } else if st.last_file_mtime == 0.0 {
                st.last_file_mtime = current;
            }
            Ok(())
        })();
        if let Err(error) = result {
            tracing::warn!(
                "cannot sync the state of the config file at the start of the watcher: {error}"
            );
        }
    }

    /// One look at the file, as the watcher does it. `true` when the file was newer and was read
    /// again. A failure is logged and counts as no change.
    pub fn poll_config_file(&self) -> bool {
        let result = (|| -> Result<bool, ConfigError> {
            let path = self.config_file();
            if !exists(&path)? {
                return Ok(false);
            }
            let current = mtime_seconds(&path).map_err(|source| ConfigError::Read {
                path: path.clone(),
                source,
            })?;
            {
                let mut st = self.shared.lock();
                if current <= st.last_file_mtime {
                    return Ok(false);
                }
                tracing::info!("config file change detected, reloading");
                st.last_file_mtime = current;
                self.shared.reload(&mut st);
            }
            self.shared.trigger_callbacks();
            Ok(true)
        })();
        result.unwrap_or_else(|error| {
            tracing::warn!("the check of the config file failed: {error}");
            false
        })
    }
}
