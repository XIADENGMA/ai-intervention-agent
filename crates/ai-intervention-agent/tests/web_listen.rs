//! Where the Web UI binds, and what it says when it cannot. The rule for the address is the one
//! of `select_address_family` in Werkzeug: a host with a colon is an IPv6 address, and any other
//! host is IPv4.

use std::io::{self, ErrorKind};
use std::net::SocketAddr;

use ai_intervention_agent::web::run::{bind_failure_lines, listen, resolve};
use tokio::net::TcpStream;

#[tokio::test]
async fn the_family_follows_the_colon_in_the_host() {
    let cases = [
        ("127.0.0.1", "127.0.0.1:8080"),
        ("0.0.0.0", "0.0.0.0:8080"),
        // An empty host is every address. Python hands `bind` an empty name.
        ("", "0.0.0.0:8080"),
        ("::1", "[::1]:8080"),
        ("::", "[::]:8080"),
        // A name can lead to both families. The one without a colon asks for IPv4, and a client
        // that dials 127.0.0.1 must find the server.
        ("localhost", "127.0.0.1:8080"),
    ];
    for (host, want) in cases {
        let got = resolve(host, 8080).await;
        assert_eq!(
            got.as_ref().map(ToString::to_string).ok().as_deref(),
            Some(want),
            "host {host:?}: {got:?}"
        );
    }
}

#[tokio::test]
async fn a_port_in_use_is_an_address_in_use_error() {
    let first = listen("127.0.0.1", 0).await.expect("a free port");
    let port = first.local_addr().expect("an address").port();

    let second = listen("127.0.0.1", port)
        .await
        .expect_err("the port is taken");
    assert_eq!(second.kind(), ErrorKind::AddrInUse);
}

#[tokio::test]
async fn a_port_can_be_taken_again_while_its_old_connections_wait_to_close() {
    let first = listen("127.0.0.1", 0).await.expect("a free port");
    let addr: SocketAddr = first.local_addr().expect("an address");

    // The server closes first. Its side of the connection then waits in TIME_WAIT, and a bind
    // without `SO_REUSEADDR` would be refused for a minute.
    let client = TcpStream::connect(addr).await.expect("a connection");
    let (served, _) = first.accept().await.expect("accepted");
    drop(served);
    drop(first);
    drop(client);

    listen("127.0.0.1", addr.port())
        .await
        .expect("the port is free again at once");
}

#[test]
fn a_name_that_does_not_resolve_is_reported_with_the_text_of_the_resolver_alone() {
    // Python prints `e.strerror` of the `gaierror`. Rust puts words before that text.
    let error = io::Error::other(
        "failed to lookup address information: nodename nor servname provided, or not known",
    );
    assert_eq!(
        bind_failure_lines(8080, &error, false),
        ["nodename nor servname provided, or not known"]
    );
}
