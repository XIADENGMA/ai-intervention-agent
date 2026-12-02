//! The seam between the lifecycle and the library that speaks mDNS.
//!
//! Python builds a `Zeroconf()`, registers a `ServiceInfo`, and closes the `Zeroconf` to leave.
//! A [`Publisher`] makes the responder and a [`Responder`] does the rest. The lifecycle never
//! mends a responder: it closes it and makes another, because the library binds the network
//! cards once, when the responder starts.
//!
//! [`MdnsSdPublisher`] is the real one, on `mdns-sd`. Tests use fakes that record the calls.

use std::net::IpAddr;
use std::time::Duration;

use mdns_sd::{ServiceDaemon, ServiceInfo, UnregisterStatus};
use thiserror::Error;

use super::record::ServiceRecord;

/// The responder could not start. Python raises `OSError` here: a port in use, no usable
/// interface.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{0}")]
pub struct OpenError(pub String);

/// The service could not be registered.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum RegisterError {
    /// The name is taken by another device. Python gets `NonUniqueNameException`.
    #[error("the service name is already used on the network")]
    NameTaken,
    /// Any other failure, with the text of the library.
    #[error("{0}")]
    Failed(String),
}

/// A responder that did not unregister or close cleanly.
///
/// `kind` names the sort of failure, like the class name of a Python exception. Two log lines
/// of a failed close show it, in front of the message.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{message}")]
pub struct CloseError {
    pub kind: String,
    pub message: String,
}

impl CloseError {
    pub fn new(kind: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            kind: kind.into(),
            message: message.into(),
        }
    }

    /// `kind: message`, which is what Python writes for `type(error).__name__: error`.
    pub fn describe(&self) -> String {
        format!("{}: {}", self.kind, self.message)
    }
}

/// Makes responders.
pub trait Publisher: Send + Sync {
    /// A new responder that has bound the network cards as they are now. May block.
    fn open(&self) -> Result<Box<dyn Responder>, OpenError>;
}

/// One running responder.
pub trait Responder: Send {
    /// Announce the record. May block.
    fn register(&mut self, record: &ServiceRecord) -> Result<(), RegisterError>;

    /// Withdraw the record, so that neighbors drop it at once and do not wait for the end of
    /// its lifetime.
    fn unregister(&mut self, record: &ServiceRecord) -> Result<(), CloseError>;

    /// Stop the responder and free its sockets.
    fn close(&mut self) -> Result<(), CloseError>;
}

/// How long to wait for the answer of the daemon to an unregister or a shutdown.
const DAEMON_ANSWER_WAIT: Duration = Duration::from_secs(1);

/// The responder of `mdns-sd`.
#[derive(Debug, Default, Clone, Copy)]
pub struct MdnsSdPublisher {
    port: Option<u16>,
}

impl MdnsSdPublisher {
    /// Use the standard mDNS port, 5353.
    pub fn new() -> Self {
        Self::default()
    }

    /// Use another port. Only a publisher and a browser on the same port see each other, so
    /// this is for tests that must not meet the responder of the system.
    pub fn on_port(port: u16) -> Self {
        Self { port: Some(port) }
    }
}

impl Publisher for MdnsSdPublisher {
    fn open(&self) -> Result<Box<dyn Responder>, OpenError> {
        let daemon = match self.port {
            Some(port) => ServiceDaemon::new_with_port(port),
            None => ServiceDaemon::new(),
        }
        .map_err(|error| OpenError(error.to_string()))?;
        Ok(Box::new(MdnsSdResponder {
            daemon,
            registered: None,
        }))
    }
}

struct MdnsSdResponder {
    daemon: ServiceDaemon,
    /// The name that the daemon knows the service by, kept for the unregister.
    registered: Option<String>,
}

impl Responder for MdnsSdResponder {
    fn register(&mut self, record: &ServiceRecord) -> Result<(), RegisterError> {
        let addresses: Vec<IpAddr> = record.addresses().iter().copied().map(IpAddr::V4).collect();
        // `mdns-sd` accepts only host names under `.local.`. `zeroconf` accepts any. A host
        // name that `mdns-sd` refuses fails here, with the message of the library.
        let info = ServiceInfo::new(
            record.service_type(),
            record.instance(),
            record.server(),
            addresses.as_slice(),
            record.port(),
            record.properties(),
        )
        .map_err(|error| RegisterError::Failed(error.to_string()))?;
        let full_name = info.get_fullname().to_owned();
        self.daemon
            .register(info)
            .map_err(|error| RegisterError::Failed(error.to_string()))?;
        self.registered = Some(full_name);
        Ok(())
    }

    fn unregister(&mut self, _record: &ServiceRecord) -> Result<(), CloseError> {
        let Some(full_name) = self.registered.take() else {
            return Ok(());
        };
        let answer = self
            .daemon
            .unregister(&full_name)
            .map_err(|error| CloseError::new("mdns_sd::Error", error.to_string()))?;
        match answer.recv_timeout(DAEMON_ANSWER_WAIT) {
            Ok(UnregisterStatus::OK) => Ok(()),
            Ok(UnregisterStatus::NotFound) => Err(CloseError::new(
                "NotFound",
                format!("{full_name} was not registered"),
            )),
            Err(error) => Err(CloseError::new(
                "RecvTimeoutError",
                format!("no answer to the unregister: {error}"),
            )),
        }
    }

    fn close(&mut self) -> Result<(), CloseError> {
        let answer = self
            .daemon
            .shutdown()
            .map_err(|error| CloseError::new("mdns_sd::Error", error.to_string()))?;
        answer
            .recv_timeout(DAEMON_ANSWER_WAIT)
            .map(|_| ())
            .map_err(|error| {
                CloseError::new(
                    "RecvTimeoutError",
                    format!("no answer to the shutdown: {error}"),
                )
            })
    }
}
