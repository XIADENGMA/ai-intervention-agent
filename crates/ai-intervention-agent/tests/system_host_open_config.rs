//! `POST /api/system/open-config-file` and `GET /api/system/open-config-file/info`, in process.
//!
//! Each test builds a Web UI on a temporary config file, with fake editors on the `PATH` and a
//! launcher that records the command instead of starting it. No test starts a real program.
//! The goldens compare the same flows with Python. These tests say which rule broke.

#![cfg(unix)]

#[path = "system_host_support/rig.rs"]
mod rig;
mod system_host_support;

use ai_intervention_agent::web::system_host::editor::OPEN_WITH_VARIABLE;
use ai_intervention_agent::web::system_host::{LaunchError, RecordingLauncher};
use rig::{Reply, Rig, Setup, TOKEN};
use serde_json::{Value, json};

const OPEN: &str = "/api/system/open-config-file";
const INFO: &str = "/api/system/open-config-file/info";

const NOT_ALLOWED: &str = "Only loopback callers or requests with a valid API token \
                           (Authorization: Bearer / X-API-Token) are allowed.";

fn at(rig: &Rig, rel: &str) -> String {
    rig.tree.path(rel).to_string_lossy().into_owned()
}

async fn open(rig: &Rig, body: &Value) -> Reply {
    rig.local("POST", OPEN, &body.to_string()).await
}

fn refusal(message: &str) -> Value {
    json!({"success": false, "error": message})
}

#[tokio::test]
async fn the_config_file_opens_in_the_first_editor_on_the_path() {
    let rig = Setup::default().build();
    let reply = rig.local("POST", OPEN, "").await;
    let config = at(&rig, "config/config.toml");
    assert_eq!(reply.status, 200);
    assert_eq!(
        reply.json(),
        json!({"success": true, "path": config, "editor": "cursor"})
    );
    assert_eq!(
        rig.launcher.calls(),
        vec![vec![
            at(&rig, "bin/cursor"),
            "--reuse-window".to_owned(),
            config
        ]]
    );
}

#[tokio::test]
async fn the_body_chooses_the_editor() {
    // The name is stripped and lowered, and a name that is not on the list is ignored.
    let cases = [
        (json!("zed"), "zed", vec![]),
        (json!(" CODE "), "code", vec!["--reuse-window"]),
        (json!("subl"), "subl", vec![]),
        (json!("vim"), "cursor", vec!["--reuse-window"]),
        (json!(5), "cursor", vec!["--reuse-window"]),
        (json!(["zed"]), "cursor", vec!["--reuse-window"]),
        (json!(""), "cursor", vec!["--reuse-window"]),
        (json!(null), "cursor", vec!["--reuse-window"]),
        // On the list, but not on the `PATH`: the search goes on.
        (json!("windsurf"), "cursor", vec!["--reuse-window"]),
    ];
    for (editor, program, extra) in cases {
        let rig = Setup::default().build();
        let reply = open(&rig, &json!({ "editor": editor })).await;
        assert_eq!(reply.status, 200, "{editor}");
        assert_eq!(reply.json()["editor"], program, "{editor}");
        let mut want = vec![at(&rig, &format!("bin/{program}"))];
        want.extend(extra.iter().map(|word| (*word).to_owned()));
        want.push(at(&rig, "config/config.toml"));
        assert_eq!(rig.launcher.calls(), vec![want], "{editor}");
    }
}

#[tokio::test]
async fn system_and_default_ask_the_system_opener() {
    for word in ["system", "default", " SYSTEM "] {
        let rig = Setup::default().build();
        let reply = open(&rig, &json!({ "editor": word })).await;
        assert_eq!(reply.status, 200, "{word}");
        assert_eq!(reply.json()["editor"], "system");
        assert_eq!(
            rig.launcher.calls(),
            vec![vec![
                at(&rig, "bin/xdg-open"),
                at(&rig, "config/config.toml")
            ]],
            "{word}"
        );
    }
}

#[tokio::test]
async fn the_system_opener_depends_on_the_platform() {
    let rig = Setup {
        sys_platform: "darwin",
        ..Setup::default()
    }
    .build();
    let reply = open(&rig, &json!({"editor": "system"})).await;
    assert_eq!(reply.status, 200);
    assert_eq!(
        rig.launcher.calls(),
        vec![vec![at(&rig, "bin/open"), at(&rig, "config/config.toml")]]
    );

    let rig = Setup {
        sys_platform: "win32",
        ..Setup::default()
    }
    .build();
    open(&rig, &json!({"editor": "system"})).await;
    assert_eq!(
        rig.launcher.calls(),
        vec![vec![
            at(&rig, "bin/cmd"),
            "/c".to_owned(),
            "start".to_owned(),
            String::new(),
            at(&rig, "config/config.toml")
        ]]
    );

    // `gio` needs the word `open`. `xdg-open` comes first when both are there, which the test
    // above shows.
    let rig = Setup {
        path: "<root>/gio_bin".to_owned(),
        ..Setup::default()
    }
    .build();
    open(&rig, &json!({"editor": "system"})).await;
    assert_eq!(
        rig.launcher.calls(),
        vec![vec![
            at(&rig, "gio_bin/gio"),
            "open".to_owned(),
            at(&rig, "config/config.toml")
        ]]
    );
}

#[tokio::test]
async fn the_variable_names_the_editor_before_the_search() {
    let rig = Setup {
        extra_env: vec![(OPEN_WITH_VARIABLE, "<root>/bin/zed".to_owned())],
        ..Setup::default()
    }
    .build();
    let reply = open(&rig, &json!({})).await;
    assert_eq!(reply.json()["editor"], "zed");
    assert_eq!(
        rig.launcher.calls(),
        vec![vec![at(&rig, "bin/zed"), at(&rig, "config/config.toml")]]
    );

    // A name that is not found is ignored, and the search goes on.
    let rig = Setup {
        extra_env: vec![(OPEN_WITH_VARIABLE, "no-such-editor".to_owned())],
        ..Setup::default()
    }
    .build();
    assert_eq!(open(&rig, &json!({})).await.json()["editor"], "cursor");
}

#[tokio::test]
async fn nothing_to_open_it_with_is_a_500() {
    let none = || Setup {
        path: "<root>/bin_empty".to_owned(),
        ..Setup::default()
    };
    for body in [
        json!({}),
        json!({"editor": "system"}),
        json!({"editor": "zed"}),
    ] {
        let rig = none().build();
        let reply = open(&rig, &body).await;
        assert_eq!(reply.status, 500, "{body}");
        assert_eq!(
            reply.json(),
            refusal("No editor found in PATH and no system default opener available.")
        );
        assert!(rig.launcher.calls().is_empty());
    }
    // `darwin` has `open` or nothing, and `win32` has `COMSPEC` or `cmd`.
    let rig = Setup {
        sys_platform: "darwin",
        path: "<root>/bin_empty".to_owned(),
        ..Setup::default()
    }
    .build();
    assert_eq!(open(&rig, &json!({})).await.status, 500);
}

#[tokio::test]
async fn a_launcher_that_fails_gives_a_500_with_a_fixed_text() {
    let rig = Setup {
        launcher: RecordingLauncher::failing(LaunchError::NotFound("gone".to_owned())),
        ..Setup::default()
    }
    .build();
    let reply = open(&rig, &json!({})).await;
    assert_eq!(reply.status, 500);
    assert_eq!(
        reply.json(),
        refusal("Editor command vanished between detection and exec.")
    );

    let rig = Setup {
        launcher: RecordingLauncher::failing(LaunchError::Failed("no".to_owned())),
        ..Setup::default()
    }
    .build();
    let reply = open(&rig, &json!({})).await;
    assert_eq!(reply.status, 500);
    assert_eq!(
        reply.json(),
        refusal("Failed to launch editor; check server logs for details.")
    );
}

#[tokio::test]
async fn a_path_in_the_body_must_name_an_allowed_file() {
    let rig = Setup {
        template: Some("templates/config.toml.default"),
        ..Setup::default()
    }
    .build();
    let config = at(&rig, "config/config.toml");
    let template = at(&rig, "templates/config.toml.default");
    let allowed = [
        // The file itself, a relative path from the working directory, a link to it, and a
        // path that starts with `~`, which is the home directory.
        (config.clone(), config.clone()),
        ("../config/config.toml".to_owned(), config.clone()),
        (at(&rig, "config/link.toml"), config.clone()),
        ("~/../config/config.toml".to_owned(), config.clone()),
        (template.clone(), template),
    ];
    for (given, opened) in allowed {
        let reply = open(&rig, &json!({ "path": given })).await;
        assert_eq!(reply.status, 200, "{given}");
        assert_eq!(reply.json()["path"], opened, "{given}");
    }
    let refused = [
        at(&rig, "config/other.toml"),
        "/etc/hosts".to_owned(),
        "config.toml".to_owned(),
        "~".to_owned(),
        " ".to_owned(),
    ];
    let before = rig.launcher.calls().len();
    for given in refused {
        let reply = open(&rig, &json!({ "path": given })).await;
        assert_eq!(reply.status, 403, "{given}");
        assert_eq!(
            reply.json(),
            refusal("Provided path is not in the server-side allow-list of config files.")
        );
    }
    assert_eq!(rig.launcher.calls().len(), before);
}

#[tokio::test]
async fn a_path_that_is_not_text_is_a_400_and_an_empty_one_is_no_path() {
    let rig = Setup::default().build();
    for given in [
        json!(5),
        json!(true),
        json!(["x"]),
        json!({"a": 1}),
        json!(1.5),
    ] {
        let reply = open(&rig, &json!({ "path": given })).await;
        assert_eq!(reply.status, 400, "{given}");
        assert_eq!(
            reply.json(),
            refusal("`path` must be a string when provided.")
        );
    }
    for given in [
        json!(""),
        json!(0),
        json!(null),
        json!([]),
        json!({}),
        json!(false),
    ] {
        let reply = open(&rig, &json!({ "path": given })).await;
        assert_eq!(reply.status, 200, "{given}");
        assert_eq!(reply.json()["path"], at(&rig, "config/config.toml"));
    }
    let reply = open(&rig, &json!({"path": "a\u{0}b"})).await;
    assert_eq!(reply.status, 400);
    assert_eq!(reply.json(), refusal("Cannot resolve the provided path."));
}

#[tokio::test]
async fn a_file_that_is_gone_is_a_400_with_its_path() {
    let rig = Setup::default().build();
    std::fs::remove_file(rig.tree.path("config/config.toml")).expect("remove the file");
    let reply = open(&rig, &json!({})).await;
    assert_eq!(reply.status, 400);
    assert_eq!(
        reply.json(),
        refusal(&format!(
            "Config file does not exist: {}",
            at(&rig, "config/config.toml")
        ))
    );
    assert!(rig.launcher.calls().is_empty());
}

#[tokio::test]
async fn without_a_config_file_the_template_is_the_only_choice() {
    let rig = Setup {
        config_file: None,
        ..Setup::default()
    }
    .build();
    let reply = open(&rig, &json!({})).await;
    assert_eq!(reply.status, 400);
    assert_eq!(
        reply.json(),
        refusal("Server has no resolvable config file path.")
    );

    let rig = Setup {
        config_file: None,
        template: Some("templates/config.toml.default"),
        ..Setup::default()
    }
    .build();
    let reply = open(&rig, &json!({})).await;
    assert_eq!(reply.status, 200);
    assert_eq!(
        reply.json()["path"],
        at(&rig, "templates/config.toml.default")
    );
}

#[tokio::test]
async fn a_visitor_beyond_this_computer_is_refused() {
    let rig = Setup::default().build();
    let reply = rig.remote("POST", OPEN, &[], "").await;
    assert_eq!(reply.status, 403);
    assert_eq!(reply.json(), refusal(NOT_ALLOWED));
    let reply = rig.remote("GET", INFO, &[], "").await;
    assert_eq!(reply.status, 403);
    assert_eq!(
        reply.json(),
        refusal("Only loopback callers or requests with a valid API token are allowed.")
    );
    assert!(rig.launcher.calls().is_empty());
}

#[tokio::test]
async fn the_check_comes_before_the_body_is_read() {
    // A body of 200 MB would be a 413, but a visitor that is refused never gets that far.
    let rig = Setup::default().build();
    let huge = [("content-length", "200000000")];
    let reply = rig.send("POST", OPEN, "192.168.1.20", &huge, "{}").await;
    assert_eq!(reply.status, 403);
    let reply = rig.send("POST", OPEN, "127.0.0.1", &huge, "{}").await;
    assert_eq!(reply.status, 413);
    assert!(rig.launcher.calls().is_empty());
}

#[tokio::test]
async fn a_body_that_is_not_a_json_object_is_no_body() {
    // `optional_json_object` takes a body that is missing, broken, not an object or not sent as
    // JSON for `{}`, and the route runs with its defaults.
    let rig = Setup::default().build();
    let text = [("content-type", "text/plain")];
    let cases: [(&str, &[(&str, &str)]); 5] = [
        ("{not json", &[]),
        ("[\"zed\"]", &[]),
        ("\"zed\"", &[]),
        ("null", &[]),
        ("{\"editor\": \"zed\"}", &text),
    ];
    for (body, headers) in cases {
        let reply = rig.send("POST", OPEN, "127.0.0.1", headers, body).await;
        assert_eq!(reply.status, 200, "{body}");
        assert_eq!(reply.json()["editor"], "cursor", "{body}");
    }
}

#[tokio::test]
async fn the_api_token_lets_a_remote_visitor_in() {
    // The Web UI listens on every address, so the token wall is on and the route sees only
    // visitors that showed a token.
    let rig = Setup {
        host: "0.0.0.0",
        config_text: Setup::with_token(TOKEN),
        ..Setup::default()
    }
    .build();
    let bearer = format!("Bearer {TOKEN}");
    for headers in [
        [("authorization", bearer.as_str())],
        [("x-api-token", TOKEN)],
    ] {
        let reply = rig.remote("POST", OPEN, &headers, "").await;
        assert_eq!(reply.status, 200, "{headers:?}");
    }
    assert_eq!(rig.launcher.calls().len(), 2);
    let reply = rig
        .remote("POST", OPEN, &[("x-api-token", "wrong-token-0123456")], "")
        .await;
    assert_eq!(reply.status, 401);
    assert_eq!(rig.launcher.calls().len(), 2);
    // This computer needs no token.
    assert_eq!(rig.local("POST", OPEN, "").await.status, 200);
}

#[tokio::test]
async fn the_token_works_when_the_wall_is_off_too() {
    // On a Web UI for this computer the wall is off, and the route does the check.
    let rig = Setup {
        config_text: Setup::with_token(TOKEN),
        ..Setup::default()
    }
    .build();
    assert_eq!(rig.remote("POST", OPEN, &[], "").await.status, 403);
    let ok = rig
        .remote("POST", OPEN, &[("x-api-token", TOKEN)], "")
        .await;
    assert_eq!(ok.status, 200);
    let bad = rig
        .remote(
            "POST",
            OPEN,
            &[("x-api-token", "0123456789abcdef-tokeX")],
            "",
        )
        .await;
    assert_eq!(bad.status, 403);
}

#[tokio::test]
async fn a_visitor_that_a_local_proxy_hides_is_not_this_computer() {
    // A request from this computer with proxy headers and no `X-Forwarded-For`: the proxy did
    // not say who the visitor is.
    let rig = Setup::default().build();
    let reply = rig
        .send(
            "POST",
            OPEN,
            "127.0.0.1",
            &[("x-forwarded-proto", "https")],
            "",
        )
        .await;
    assert_eq!(reply.status, 403);
    // The proxy names a visitor on this computer: allowed.
    let reply = rig
        .send(
            "POST",
            OPEN,
            "127.0.0.1",
            &[
                ("x-forwarded-proto", "https"),
                ("x-forwarded-for", "127.0.0.1"),
            ],
            "",
        )
        .await;
    assert_eq!(reply.status, 200);
    // The proxy names a visitor elsewhere: refused.
    let reply = rig
        .send(
            "POST",
            OPEN,
            "127.0.0.1",
            &[("x-forwarded-for", "192.168.1.20")],
            "",
        )
        .await;
    assert_eq!(reply.status, 403);
}

#[tokio::test]
async fn the_route_takes_twenty_requests_a_minute() {
    let rig = Setup::default().build();
    for count in 1..=20 {
        assert_eq!(rig.local("POST", OPEN, "").await.status, 200, "{count}");
    }
    let reply = rig.local("POST", OPEN, "").await;
    assert_eq!(reply.status, 429);
    assert_eq!(rig.launcher.calls().len(), 20);
    // A minute later it is open again.
    rig.clock.advance(61.0);
    assert_eq!(rig.local("POST", OPEN, "").await.status, 200);
}

#[tokio::test]
async fn the_info_route_lists_the_editor_and_the_allowed_files() {
    let rig = Setup {
        template: Some("templates/config.toml.default"),
        ..Setup::default()
    }
    .build();
    let reply = rig.local("GET", INFO, "").await;
    assert_eq!(reply.status, 200);
    assert_eq!(
        reply.json(),
        json!({
            "success": true,
            "editor": "cursor",
            "editor_available": true,
            "system_fallback_available": true,
            "allowed_paths": [
                at(&rig, "config/config.toml"),
                at(&rig, "templates/config.toml.default"),
            ],
            "primary_path": at(&rig, "config/config.toml"),
        })
    );
}

#[tokio::test]
async fn the_info_route_says_what_is_missing() {
    let rig = Setup {
        path: "<root>/bin_empty".to_owned(),
        config_file: None,
        ..Setup::default()
    }
    .build();
    let body = rig.local("GET", INFO, "").await.json();
    assert_eq!(
        body,
        json!({
            "success": true,
            "editor": null,
            "editor_available": false,
            "system_fallback_available": false,
            "allowed_paths": [],
            "primary_path": null,
        })
    );

    // The list of allowed files is empty, and the opener is asked about `.`.
    let rig = Setup {
        config_file: None,
        ..Setup::default()
    }
    .build();
    let body = rig.local("GET", INFO, "").await.json();
    assert_eq!(body["allowed_paths"], json!([]));
    assert_eq!(body["primary_path"], Value::Null);
    assert_eq!(body["system_fallback_available"], true);
}

#[tokio::test]
async fn the_info_route_names_the_editor_by_its_base_name() {
    let rig = Setup {
        extra_env: vec![(OPEN_WITH_VARIABLE, "<root>/bin/zed".to_owned())],
        ..Setup::default()
    }
    .build();
    assert_eq!(rig.local("GET", INFO, "").await.json()["editor"], "zed");
}

#[tokio::test]
async fn the_info_route_has_no_limit_and_accepts_the_token() {
    let rig = Setup {
        host: "0.0.0.0",
        config_text: Setup::with_token(TOKEN),
        ..Setup::default()
    }
    .build();
    for count in 1..=40 {
        assert_eq!(rig.local("GET", INFO, "").await.status, 200, "{count}");
    }
    let reply = rig.remote("GET", INFO, &[("x-api-token", TOKEN)], "").await;
    assert_eq!(reply.status, 200);
}
