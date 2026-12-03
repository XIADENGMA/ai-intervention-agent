//! The MCP server process: the parts wired together, and the loop on stdin and stdout.

use std::future::Future;
use std::sync::Arc;

use tokio::io::{AsyncRead, AsyncWrite};
use tokio::runtime::Handle;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{EnvFilter, Layer};

use crate::clock::SystemClock;
use crate::config::ConfigHandle;

use super::channels::RegistersChannels;
use super::feedback::{FeedbackParts, FeedbackService, Timings};
use super::live_config::LiveConfig;
use super::local_images::{DiskImages, LocalImages};
use super::logring::LogRing;
use super::notifier::{ManagerNotifier, NewTaskNotifier};
use super::protocol::{MIDDLEWARE, SERVER_NAME, SERVER_VERSION};
use super::rpc::{Server, ServerParts};
use super::server_info::{ErrorStats, InfoSource};
use super::web_client::WebClient;
use super::webui::{AttachOnly, EnvLookup, WebUiProvider, process_env};
use crate::service::manager::ManagedWebUi;

/// The logger name of the process-level messages.
pub const LOGGER: &str = "ai_intervention_agent.server";

/// Exit status of a process that a SIGTERM stopped, as a shell reports it.
const EXIT_SIGTERM: i32 = 143;

/// Where the server gets its Web UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebUiMode {
    /// Use a Web UI that somebody else started, and say so when there is none.
    AttachOnly,
    /// Use the Web UI of the port, replace an old one, and start one when none runs.
    Managed,
}

/// Everything the server needs from outside.
pub struct Assembly {
    pub config: Arc<ConfigHandle>,
    pub env: EnvLookup,
    pub http: WebClient,
    pub provider: Arc<dyn WebUiProvider>,
    pub notifier: Arc<dyn NewTaskNotifier>,
    pub images: Arc<dyn LocalImages>,
    pub ring: Arc<LogRing>,
    pub timings: Timings,
}

/// Build the server from its parts.
pub fn assemble(parts: Assembly) -> Arc<Server> {
    let feedback = FeedbackService::new(FeedbackParts {
        provider: parts.provider,
        http: parts.http.clone(),
        config: Arc::clone(&parts.config),
        env: Arc::clone(&parts.env),
        notifier: parts.notifier,
        images: parts.images,
        timings: parts.timings,
    });
    let errors = ErrorStats::new();
    let info = InfoSource::new(
        parts.config,
        parts.env,
        parts.http,
        Arc::clone(&feedback),
        parts.ring,
        Arc::clone(&errors),
    );
    Server::new(ServerParts {
        feedback,
        info,
        errors,
    })
}

/// Log to stderr as `RUST_LOG` says, warnings and above by default, and keep the last warnings
/// and errors in the ring for the info resource. stdout belongs to the protocol.
pub fn init_tracing(ring: &Arc<LogRing>) {
    let filter = EnvFilter::try_from_env("RUST_LOG").unwrap_or_else(|_| EnvFilter::new("warn"));
    let stderr = tracing_subscriber::fmt::layer()
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .with_filter(filter);
    // A second call in one process (a test, say) keeps the first subscriber.
    let _ = tracing_subscriber::registry()
        .with(ring.layer())
        .with(stderr)
        .try_init();
}

fn boot_line() -> String {
    format!(
        "event=server.boot version={SERVER_VERSION} transport=stdio mcp_name='{SERVER_NAME}' middleware={}",
        MIDDLEWARE.join(",")
    )
}

async fn stop_signal() -> i32 {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let (Ok(mut terminate), Ok(mut interrupt)) = (
            signal(SignalKind::terminate()),
            signal(SignalKind::interrupt()),
        ) else {
            return std::future::pending().await;
        };
        tokio::select! {
            _ = terminate.recv() => EXIT_SIGTERM,
            _ = interrupt.recv() => 0,
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
        0
    }
}

/// Run the MCP server on this process's stdin and stdout. The result is the exit status.
///
/// The configuration is opened first, as Python does when it imports `config_manager`, and the
/// watcher starts before the first request.
pub async fn run_stdio() -> i32 {
    let ring = LogRing::new();
    init_tracing(&ring);

    let config = LiveConfig::open();
    config.watch();
    serve_stdio_in(
        WebUiMode::Managed,
        config,
        process_env(),
        ring,
        tokio::io::stdin(),
        tokio::io::stdout(),
        stop_signal(),
    )
    .await
}

/// Serve one connection until its input ends or `stop` finishes, and give the exit status.
///
/// The Web UI is one that somebody else started ([`WebUiMode::AttachOnly`]).
///
/// `config` is shut down on every way out: when the input ends, when `stop` finishes and when
/// the server cannot start. A change that waits for its delay is written then, and the watcher
/// stops.
pub async fn serve_stdio<R, W, S>(
    config: LiveConfig,
    env: EnvLookup,
    ring: Arc<LogRing>,
    input: R,
    output: W,
    stop: S,
) -> i32
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin + Send + 'static,
    S: Future<Output = i32>,
{
    serve_stdio_in(
        WebUiMode::AttachOnly,
        config,
        env,
        ring,
        input,
        output,
        stop,
    )
    .await
}

/// [`serve_stdio`] with a choice of where the Web UI comes from.
///
/// The notifier is the notification manager of the process. The input ends, or a stop that is not
/// a SIGTERM comes: the manager gets 1.5 s to finish the sends that run, after the pushes of the
/// open tasks were taken back.
///
/// A managed provider that started a Web UI stops it when the input ends or on SIGINT, unless
/// another MCP process still holds a lease on it. A SIGTERM only gives the lease back: the Web UI
/// ends by itself when the last lease is gone, as it does for the Python server.
pub async fn serve_stdio_in<R, W, S>(
    mode: WebUiMode,
    config: LiveConfig,
    env: EnvLookup,
    ring: Arc<LogRing>,
    input: R,
    output: W,
    stop: S,
) -> i32
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin + Send + 'static,
    S: Future<Output = i32>,
{
    let http = match WebClient::new() {
        Ok(http) => http,
        Err(err) => {
            tracing::error!(target: LOGGER, "无法创建 HTTP 客户端: {err}");
            return 1;
        }
    };
    // Python makes its notification manager when the module is imported, before the first request.
    let notifier = Arc::new(ManagerNotifier::for_process(
        config.handle(),
        Arc::new(SystemClock::new()),
        Handle::current(),
    ));
    let provider = match provider_for(mode, &config, &env, &http, &notifier) {
        Ok(provider) => provider,
        Err(message) => {
            tracing::error!(target: LOGGER, "{message}");
            return 1;
        }
    };
    tracing::warn!(target: LOGGER, "{}", boot_line());

    let server = assemble(Assembly {
        config: Arc::clone(config.handle()),
        env,
        http,
        provider: Arc::clone(&provider),
        notifier: Arc::clone(&notifier) as Arc<dyn NewTaskNotifier>,
        images: Arc::new(DiskImages::new()),
        ring,
        timings: Timings::default(),
    });
    tokio::select! {
        () = server.serve(input, output) => {
            provider.cleanup().await;
            notifier.shutdown().await;
            0
        }
        code = stop => {
            tracing::info!(target: LOGGER, "收到停止信号，正在关闭服务器");
            server.shutdown().await;
            // A SIGTERM ends the process at once in Python, so the manager is not stopped then.
            if code != EXIT_SIGTERM {
                provider.cleanup().await;
                notifier.shutdown().await;
            }
            code
        }
    }
}

fn provider_for(
    mode: WebUiMode,
    config: &LiveConfig,
    env: &EnvLookup,
    http: &WebClient,
    notifier: &Arc<ManagerNotifier>,
) -> Result<Arc<dyn WebUiProvider>, String> {
    match mode {
        WebUiMode::AttachOnly => {
            AttachOnly::new(Arc::clone(config.handle()), Arc::clone(env), http.clone())
                .map(|provider| Arc::new(provider) as Arc<dyn WebUiProvider>)
                .map_err(|err| format!("无法创建 Web UI 租约客户端: {err}"))
        }
        WebUiMode::Managed => ManagedWebUi::for_this_binary(
            Arc::clone(config.handle()),
            Arc::clone(env),
            http.clone(),
        )
        .map(|provider| {
            Arc::new(RegistersChannels::new(provider, Arc::clone(notifier)))
                as Arc<dyn WebUiProvider>
        })
        .map_err(|err| err.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_boot_line_names_the_version_and_the_middleware_in_order() {
        assert_eq!(
            boot_line(),
            format!(
                "event=server.boot version={SERVER_VERSION} transport=stdio \
                 mcp_name='AI Intervention Agent MCP' \
                 middleware=ErrorHandlingMiddleware,RateLimitingMiddleware,\
                 ToolCallCounterMiddleware,DereferenceRefsMiddleware,TimingMiddleware,\
                 LoggingMiddleware"
            )
        );
    }
}
