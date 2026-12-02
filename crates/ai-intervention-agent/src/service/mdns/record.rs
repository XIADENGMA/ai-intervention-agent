//! The record that is published, with the checks that `zeroconf` makes when it builds one.
//!
//! Python builds a `zeroconf.ServiceInfo` and the library rejects a bad instance name with an
//! exception whose text goes into the log and onto the screen. This type makes the same checks
//! in the same order, with the same texts, so that a bad `mdns.service_name` is reported as
//! before. The checks do not depend on the library that later sends the record.

use std::net::Ipv4Addr;

use thiserror::Error;

use super::utils::{MDNS_SERVICE_TYPE_HTTP, parse_ipv4};

/// A record that cannot be built. The text is the message of the Python exception.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{0}")]
pub struct RecordError(String);

/// The HTTP service as it goes on the network.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceRecord {
    instance: String,
    server: String,
    port: u16,
    addresses: Vec<Ipv4Addr>,
    properties: Vec<(String, String)>,
}

impl ServiceRecord {
    /// The record for `service_name` on `hostname`, reachable at `publish_ip:port`, with the
    /// properties `path`, `hostname` and `publish_ip` in this order.
    ///
    /// The checks run in the order of Python: the address, then the name, then the length of
    /// each property.
    ///
    /// The address must be a plain dotted quad. Python hands the text to the C function
    /// `inet_aton`, which also reads `127.1`, `0x7f.1` and octal parts, and whose answers
    /// depend on the operating system. The address always comes from an interface table or a
    /// `bind_interface` that passed the strict reader, so the loose forms do not occur.
    pub fn new(
        service_name: &str,
        hostname: &str,
        publish_ip: &str,
        port: u16,
    ) -> Result<Self, RecordError> {
        let Some(address) = parse_ipv4(publish_ip) else {
            let message = if publish_ip.contains('\0') {
                "embedded null character"
            } else {
                "illegal IP address string passed to inet_aton"
            };
            return Err(RecordError(message.to_owned()));
        };
        check_instance_name(service_name)?;
        let properties = vec![
            ("path".to_owned(), "/".to_owned()),
            ("hostname".to_owned(), hostname.to_owned()),
            ("publish_ip".to_owned(), publish_ip.to_owned()),
        ];
        let record = Self {
            instance: service_name.to_owned(),
            server: format!("{hostname}."),
            port,
            addresses: vec![address],
            properties,
        };
        record.txt()?;
        Ok(record)
    }

    /// The service type, `_http._tcp.local.`.
    pub fn service_type(&self) -> &'static str {
        MDNS_SERVICE_TYPE_HTTP
    }

    /// The instance name, the part that people see in a browser of services.
    pub fn instance(&self) -> &str {
        &self.instance
    }

    /// The instance name with the service type, which is how a service is named on the wire.
    pub fn full_name(&self) -> String {
        format!("{}.{MDNS_SERVICE_TYPE_HTTP}", self.instance)
    }

    /// The host name that carries the address records, with the closing dot.
    pub fn server(&self) -> &str {
        &self.server
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn addresses(&self) -> &[Ipv4Addr] {
        &self.addresses
    }

    pub fn properties(&self) -> &[(String, String)] {
        &self.properties
    }

    /// The TXT record: each `key=value` behind one length byte. A property of more than 255
    /// bytes does not fit that byte, and Python fails there with a `ValueError`.
    pub fn txt(&self) -> Result<Vec<u8>, RecordError> {
        let mut bytes = Vec::new();
        for (key, value) in &self.properties {
            let item = format!("{key}={value}");
            let Ok(length) = u8::try_from(item.len()) else {
                return Err(RecordError("bytes must be in range(0, 256)".to_owned()));
            };
            bytes.push(length);
            bytes.extend_from_slice(item.as_bytes());
        }
        Ok(bytes)
    }
}

/// `service_type_name("<name>._http._tcp.local.", strict=False)`, the part that can fail for
/// a name that people typed.
fn check_instance_name(name: &str) -> Result<(), RecordError> {
    let full = format!("{name}.{MDNS_SERVICE_TYPE_HTTP}");
    // The count is in characters, as `len()` of a Python string.
    if full.chars().count() > 256 {
        return Err(RecordError(format!(
            "Full name ({full}) must be > 256 bytes"
        )));
    }

    // Python cuts `._tcp.local.` off the end and splits at the dots. What is left is the
    // parts of the name and then `_http`, which is valid and drops out.
    let mut parts: Vec<&str> = name.split('.').collect();
    if parts == [""] {
        return Err(RecordError(format!(
            "Type '{full}' must not start with '.'"
        )));
    }
    if parts.last() == Some(&"_sub") {
        parts.pop();
        if parts.first().is_none_or(|first| first.is_empty()) {
            return Err(RecordError("_sub requires a subtype name".to_owned()));
        }
    }

    let instance = parts.join(".");
    if instance.len() > 63 {
        return Err(RecordError(format!("Too long: '{instance}'")));
    }
    if instance.chars().any(|c| c.is_ascii_control()) {
        return Err(RecordError(format!(
            "Ascii control character 0x00-0x1F and 0x7F illegal in '{instance}'"
        )));
    }
    Ok(())
}
