//! The token routes, the base URL status and the iOS banner route, in process.
//!
//! Each test builds a Web UI on a temporary config file and reads the file back where the route
//! writes it. The goldens compare the same flows with Python. These tests say which rule broke.

#![cfg(unix)]

#[path = "system_host_support/rig.rs"]
mod rig;
mod system_host_support;

use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use ai_intervention_agent::service::mdns::{Card, CardAddress, Family};
use rig::{Rig, Setup, TOKEN};
use serde_json::{Value, json};

const ROTATE: &str = "/api/system/rotate-api-token";
const TOKEN_INFO: &str = "/api/system/api-token-info";
const BASE_URL: &str = "/api/system/network-base-url-status";
const DISMISS: &str = "/api/system/ios-a2hs-dismiss";
const OTHER_ROUTE: &str = "/api/system/open-config-file/info";
const CONFIG: &str = "config/config.toml";

/// 2023-11-14 22:13:20.5 UTC, the time that a rig starts at.
const NOW_STAMP: &str = "2023-11-14T22:13:20.500000Z";

const NO_ROTATION: &str = "API token rotation requires loopback caller (127.0.0.1 / ::1). \
                           Token-based auth is deliberately rejected here to prevent \
                           token-rotation-hijacking attacks.";
const NO_TOKEN_INFO: &str = "API token info endpoint requires loopback caller (127.0.0.1 / ::1). \
                             Token age is sensitive metadata.";

fn card(name: &str, address: &str) -> Card {
    Card {
        name: name.to_owned(),
        up: Some(true),
        addresses: vec![CardAddress {
            family: Family::V4,
            address: address.to_owned(),
        }],
    }
}

fn denial(message: &str) -> Value {
    json!({"success": false, "error": message})
}

/// A token as `secrets.token_urlsafe(32)` makes it: 43 characters of the URL-safe alphabet.
fn looks_like_a_token(text: &str) -> bool {
    text.len() == 43
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

async fn rotate(rig: &Rig) -> Value {
    let reply = rig.local("POST", ROTATE, "").await;
    assert_eq!(reply.status, 200, "{}", reply.body);
    reply.json()
}

#[tokio::test]
async fn rotation_makes_a_token_and_stores_it_with_the_time() {
    let rig = Setup::default().build();
    let body = rotate(&rig).await;
    let token = body["api_token"].as_str().expect("a token");
    assert!(looks_like_a_token(token), "{token}");
    assert_eq!(body["success"], true);
    assert_eq!(body["token_length"], 43);
    assert_eq!(body["rotated_at"], NOW_STAMP);
    let keys: Vec<&String> = body.as_object().expect("an object").keys().collect();
    assert_eq!(keys, ["api_token", "rotated_at", "success", "token_length"]);

    let text = rig.config_text(CONFIG);
    assert!(text.contains(&format!("api_token = \"{token}\"")), "{text}");
    assert!(
        text.contains(&format!("api_token_rotated_at = \"{NOW_STAMP}\"")),
        "{text}"
    );
    assert!(text.contains("[network_security]"), "{text}");
}

#[tokio::test]
async fn the_info_route_reads_what_rotation_wrote() {
    let rig = Setup::default().build();
    let before = rig.local("GET", TOKEN_INFO, "").await;
    assert_eq!(before.status, 200);
    assert_eq!(
        before.json(),
        json!({
            "success": true,
            "has_token": false,
            "token_length": null,
            "rotated_at": "",
            "age_seconds": null,
        })
    );

    rotate(&rig).await;
    let after = rig.local("GET", TOKEN_INFO, "").await.json();
    assert_eq!(
        after,
        json!({
            "success": true,
            "has_token": true,
            "token_length": 43,
            "rotated_at": NOW_STAMP,
            "age_seconds": 0,
        })
    );
    // The age is cut toward zero: 90.7 seconds are 90.
    rig.clock.advance(90.7);
    let later = rig.local("GET", TOKEN_INFO, "").await.json();
    assert_eq!(later["age_seconds"], 90);
    rig.clock.advance(3600.0);
    let later = rig.local("GET", TOKEN_INFO, "").await.json();
    assert_eq!(later["age_seconds"], 3690);
}

#[tokio::test]
async fn a_second_rotation_replaces_the_first_token() {
    let rig = Setup::default().build();
    let first = rotate(&rig).await["api_token"]
        .as_str()
        .expect("t")
        .to_owned();
    rig.clock.advance(5.0);
    let second = rotate(&rig).await;
    let second_token = second["api_token"].as_str().expect("t");
    assert_ne!(first, second_token);
    assert_eq!(second["rotated_at"], "2023-11-14T22:13:25.500000Z");
    let text = rig.config_text(CONFIG);
    assert!(!text.contains(&first), "{text}");
    assert!(text.contains(second_token), "{text}");
}

#[tokio::test]
async fn rotation_and_the_info_route_take_this_computer_only() {
    // The Web UI listens on every address and has a token, so a remote visitor with the token
    // gets past the wall and is stopped by the route.
    let rig = Setup {
        host: "0.0.0.0",
        config_text: Setup::with_token(TOKEN),
        ..Setup::default()
    }
    .build();
    let bearer = format!("Bearer {TOKEN}");
    let headers = [("authorization", bearer.as_str())];
    let reply = rig.remote("POST", ROTATE, &headers, "").await;
    assert_eq!(reply.status, 403);
    assert_eq!(reply.json(), denial(NO_ROTATION));
    let reply = rig.remote("GET", TOKEN_INFO, &headers, "").await;
    assert_eq!(reply.status, 403);
    assert_eq!(reply.json(), denial(NO_TOKEN_INFO));
    // The token is still the old one and the file shows no rotation.
    assert!(!rig.config_text(CONFIG).contains("api_token_rotated_at"));

    // A visitor behind a proxy on this computer does not count either, with or without a name.
    // The wall is off for a Web UI on this computer, so the route is the one that decides.
    let rig = Setup::default().build();
    for forwarded in [
        vec![("x-forwarded-proto", "https")],
        vec![("x-forwarded-for", "192.168.1.20")],
    ] {
        let reply = rig.send("POST", ROTATE, "127.0.0.1", &forwarded, "").await;
        assert_eq!(reply.status, 403, "{forwarded:?}");
        let reply = rig
            .send("GET", TOKEN_INFO, "127.0.0.1", &forwarded, "")
            .await;
        assert_eq!(reply.status, 403, "{forwarded:?}");
    }
}

#[tokio::test]
async fn the_new_token_is_in_force_at_once() {
    let rig = Setup {
        host: "0.0.0.0",
        config_text: Setup::with_token(TOKEN),
        ..Setup::default()
    }
    .build();
    let old = [("x-api-token", TOKEN)];
    assert_eq!(rig.remote("GET", OTHER_ROUTE, &old, "").await.status, 200);

    let body = rotate(&rig).await;
    let new_token = body["api_token"].as_str().expect("a token").to_owned();
    // The wall reads the token of the config on every request, so no restart is needed.
    let reply = rig.remote("GET", OTHER_ROUTE, &old, "").await;
    assert_eq!(reply.status, 401);
    let fresh = [("authorization", format!("Bearer {new_token}"))];
    let fresh = [(fresh[0].0, fresh[0].1.as_str())];
    let reply = rig.remote("GET", OTHER_ROUTE, &fresh, "").await;
    assert_eq!(reply.status, 200);
}

#[tokio::test]
async fn a_failed_write_keeps_the_old_token() {
    let rig = Setup {
        config_text: Setup::with_token(TOKEN),
        ..Setup::default()
    }
    .build();
    let dir: PathBuf = rig.tree.path("config");
    // The file is replaced by a new one made next to it, so a directory that cannot be written
    // makes the write fail.
    struct Unlock(PathBuf);
    impl Drop for Unlock {
        fn drop(&mut self) {
            let _ = fs::set_permissions(&self.0, Permissions::from_mode(0o700));
        }
    }
    let _unlock = Unlock(dir.clone());
    fs::set_permissions(&dir, Permissions::from_mode(0o500)).expect("lock the directory");
    if fs::write(dir.join("probe"), "").is_ok() {
        eprintln!("skipped: this user can write into a read-only directory");
        return;
    }

    let reply = rig.local("POST", ROTATE, "").await;
    assert_eq!(reply.status, 500);
    assert_eq!(
        reply.json(),
        denial(
            "Failed to persist new token; old token remains active. Check disk space / file \
             permissions / config.toml writability."
        )
    );
    assert!(!reply.body.contains(TOKEN));
    // The token in force is the old one: the info route shows its length, and no stamp.
    let info = rig.local("GET", TOKEN_INFO, "").await.json();
    assert_eq!(info["token_length"], TOKEN.len());
    assert_eq!(info["rotated_at"], "");
    assert_eq!(
        rig.state.config.snapshot().network_security.api_token,
        TOKEN
    );
}

#[tokio::test]
async fn rotation_takes_five_requests_an_hour() {
    let rig = Setup::default().build();
    for count in 1..=5 {
        let reply = rig.local("POST", ROTATE, "").await;
        assert_eq!(reply.status, 200, "{count}");
    }
    let reply = rig.local("POST", ROTATE, "").await;
    assert_eq!(reply.status, 429);
    assert_eq!(reply.json(), json!({"error": "rate_limit_exceeded"}));
    rig.clock.advance(3601.0);
    assert_eq!(rig.local("POST", ROTATE, "").await.status, 200);
}

#[tokio::test]
async fn the_info_route_takes_thirty_requests_a_minute() {
    let rig = Setup::default().build();
    for count in 1..=30 {
        assert_eq!(
            rig.local("GET", TOKEN_INFO, "").await.status,
            200,
            "{count}"
        );
    }
    assert_eq!(rig.local("GET", TOKEN_INFO, "").await.status, 429);
    rig.clock.advance(61.0);
    assert_eq!(rig.local("GET", TOKEN_INFO, "").await.status, 200);
}

#[tokio::test]
async fn a_handle_without_a_file_rotates_in_memory() {
    let rig = Setup {
        config_file: None,
        ..Setup::default()
    }
    .build();
    let body = rotate(&rig).await;
    let info = rig.local("GET", TOKEN_INFO, "").await.json();
    assert_eq!(info["has_token"], true);
    assert_eq!(info["token_length"], 43);
    assert_eq!(info["rotated_at"], body["rotated_at"]);
    assert_eq!(
        rig.state.config.snapshot().network_security.api_token,
        body["api_token"].as_str().expect("a token")
    );
}

#[tokio::test]
async fn the_info_route_shows_the_age_of_a_token_that_was_set_by_hand() {
    let text = |stamp: &str| {
        format!("[network_security]\napi_token = \"{TOKEN}\"\napi_token_rotated_at = \"{stamp}\"\n")
    };
    // 800.5 seconds before the rig starts.
    let rig = Setup {
        config_text: text("2023-11-14T22:00:00Z"),
        ..Setup::default()
    }
    .build();
    let info = rig.local("GET", TOKEN_INFO, "").await.json();
    assert_eq!(
        info,
        json!({
            "success": true,
            "has_token": true,
            "token_length": 22,
            "rotated_at": "2023-11-14T22:00:00Z",
            "age_seconds": 800,
        })
    );
    // The config keeps a stamp only when it is a UTC time. Any other text counts as not set. A
    // time in the future is kept, and it has no age.
    let cases = [
        ("2099-01-01T00:00:00Z", "2099-01-01T00:00:00Z", Value::Null),
        (
            "2023-11-14T22:00:00+00:00",
            "2023-11-14T22:00:00+00:00",
            json!(800),
        ),
        ("yesterday", "", Value::Null),
        ("2023-11-14T22:00:00+01:00", "", Value::Null),
        ("2023-11-14T22:00:00z", "", Value::Null),
        ("", "", Value::Null),
    ];
    for (stamp, shown, age) in cases {
        let rig = Setup {
            config_text: text(stamp),
            ..Setup::default()
        }
        .build();
        let info = rig.local("GET", TOKEN_INFO, "").await.json();
        assert_eq!(info["rotated_at"], shown, "{stamp}");
        assert_eq!(info["age_seconds"], age, "{stamp}");
        assert_eq!(info["has_token"], true);
    }
}

#[tokio::test]
async fn a_stamp_without_a_token_is_cleared_by_the_config() {
    let rig = Setup {
        config_text: "[network_security]\napi_token = \"\"\napi_token_rotated_at = \"2023-11-14T22:00:00Z\"\n"
            .to_owned(),
        ..Setup::default()
    }
    .build();
    let info = rig.local("GET", TOKEN_INFO, "").await.json();
    assert_eq!(info["has_token"], false);
    assert_eq!(info["rotated_at"], "");
    assert_eq!(info["age_seconds"], Value::Null);
}

#[tokio::test]
async fn a_token_that_is_too_short_is_no_token() {
    let rig = Setup {
        config_text: Setup::with_token("0123456789abcde"),
        ..Setup::default()
    }
    .build();
    let info = rig.local("GET", TOKEN_INFO, "").await.json();
    assert_eq!(info["has_token"], false);
    assert_eq!(info["token_length"], Value::Null);
}

#[tokio::test]
async fn the_base_url_of_a_web_ui_for_this_computer_is_a_loopback_address() {
    let rig = Setup::default().build();
    let reply = rig.local("GET", BASE_URL, "").await;
    assert_eq!(reply.status, 200);
    assert_eq!(
        reply.json(),
        json!({
            "success": true,
            "effective_base_url": "http://127.0.0.1:8081",
            "is_loopback": true,
            "external_safe_base_url": "",
            "suggested_lan_base_url": "",
            "recommendation": "bind_lan_interface",
            "port": 8081,
        })
    );
}

#[tokio::test]
async fn a_lan_address_is_suggested_when_the_web_ui_listens_on_every_address() {
    // mDNS is off, so the base URL falls back to the address that the MCP process uses. For a
    // Web UI on `0.0.0.0` that is `localhost`.
    let rig = Setup {
        host: "0.0.0.0",
        config_text:
            "[mdns]\nenabled = false\n\n[network_security]\nbind_interface = \"0.0.0.0\"\n"
                .to_owned(),
        cards: vec![card("lo", "127.0.0.1"), card("eth0", "192.168.1.9")],
        route: Some("192.168.1.9".to_owned()),
        ..Setup::default()
    }
    .build();
    let body = rig.local("GET", BASE_URL, "").await.json();
    assert_eq!(body["effective_base_url"], "http://localhost:8081");
    assert_eq!(body["is_loopback"], true);
    assert_eq!(body["external_safe_base_url"], "");
    assert_eq!(body["suggested_lan_base_url"], "http://192.168.1.9:8081");
    assert_eq!(body["recommendation"], "configure_external_base_url");
}

#[tokio::test]
async fn the_mdns_name_is_the_base_url_of_a_web_ui_on_every_address() {
    let rig = Setup {
        host: "0.0.0.0",
        config_text: Setup::with_token(TOKEN),
        ..Setup::default()
    }
    .build();
    let bearer = format!("Bearer {TOKEN}");
    let reply = rig
        .remote("GET", BASE_URL, &[("authorization", bearer.as_str())], "")
        .await;
    assert_eq!(reply.status, 200);
    let body = reply.json();
    assert_eq!(body["effective_base_url"], "http://ai.local:8081");
    assert_eq!(body["external_safe_base_url"], "http://ai.local:8081");
    assert_eq!(body["is_loopback"], false);
    assert_eq!(body["suggested_lan_base_url"], "");
    assert_eq!(body["recommendation"], "ok");
}

#[tokio::test]
async fn an_external_base_url_wins_and_loses_its_trailing_slash() {
    let rig = Setup {
        external_base_url: " https://ui.example/ ".to_owned(),
        // The config names another port, and the route reports the real one.
        config_text: "[web_ui]\nport = 9999\n".to_owned(),
        ..Setup::default()
    }
    .build();
    let body = rig.local("GET", BASE_URL, "").await.json();
    assert_eq!(
        body,
        json!({
            "success": true,
            "effective_base_url": "https://ui.example",
            "is_loopback": false,
            "external_safe_base_url": "https://ui.example",
            "suggested_lan_base_url": "",
            "recommendation": "ok",
            "port": 8081,
        })
    );
}

#[tokio::test]
async fn an_external_base_url_from_the_config_counts_too() {
    let rig = Setup {
        config_text: "[web_ui]\nexternal_base_url = \"http://127.0.0.1:3000/\"\n".to_owned(),
        ..Setup::default()
    }
    .build();
    let body = rig.local("GET", BASE_URL, "").await.json();
    assert_eq!(body["effective_base_url"], "http://127.0.0.1:3000");
    assert_eq!(body["is_loopback"], true);
    assert_eq!(body["external_safe_base_url"], "");
    // A text without the scheme is ignored.
    let rig = Setup {
        config_text: "[web_ui]\nexternal_base_url = \"ui.example\"\n".to_owned(),
        ..Setup::default()
    }
    .build();
    let body = rig.local("GET", BASE_URL, "").await.json();
    assert_eq!(body["effective_base_url"], "http://127.0.0.1:8081");
}

#[tokio::test]
async fn any_visitor_may_ask_for_the_base_url_and_the_limit_is_sixty() {
    let rig = Setup::default().build();
    for count in 1..=60 {
        let reply = rig.remote("GET", BASE_URL, &[], "").await;
        assert_eq!(reply.status, 200, "{count}");
    }
    assert_eq!(rig.remote("GET", BASE_URL, &[], "").await.status, 429);
}

#[tokio::test]
async fn the_dismiss_route_keeps_the_flag_in_the_config() {
    let rig = Setup {
        // A key that the typed config does not know must survive the write.
        config_text: "[web_ui]\nmystery = 5\n".to_owned(),
        ..Setup::default()
    }
    .build();
    assert!(!rig.state.config.snapshot().web_ui.ios_a2hs_hint_dismissed);
    let reply = rig.local("POST", DISMISS, "").await;
    assert_eq!(reply.status, 200);
    assert_eq!(reply.json(), json!({"success": true}));
    assert!(rig.state.config.snapshot().web_ui.ios_a2hs_hint_dismissed);
    let text = rig.config_text(CONFIG);
    assert!(text.contains("ios_a2hs_hint_dismissed = true"), "{text}");
    assert!(text.contains("mystery = 5"), "{text}");
}

#[tokio::test]
async fn dismissing_twice_writes_once() {
    let rig = Setup::default().build();
    assert_eq!(rig.local("POST", DISMISS, "").await.status, 200);
    let once = rig.config_text(CONFIG);
    // The file is changed behind the route's back. A second call must not write it again.
    fs::write(rig.tree.path(CONFIG), format!("{once}# edited\n")).expect("edit the file");
    assert_eq!(rig.local("POST", DISMISS, "").await.status, 200);
    let twice = rig.config_text(CONFIG);
    assert!(twice.ends_with("# edited\n"), "{twice}");
}

#[tokio::test]
async fn the_page_that_follows_a_dismissal_says_so() {
    // The golden `system_host_ios_dismiss_page` holds both pages as Python renders them.
    let rig = Setup::default().build();
    let flag = |page: &str| {
        page.lines()
            .find(|line| line.contains("window.AIIA_IOS_A2HS_DISMISSED = "))
            .map(|line| line.trim().to_owned())
    };
    let before = rig.local("GET", "/", "").await;
    assert_eq!(before.status, 200);
    assert_eq!(
        flag(&before.body).as_deref(),
        Some("window.AIIA_IOS_A2HS_DISMISSED = false;")
    );
    assert_eq!(rig.local("POST", DISMISS, "").await.status, 200);
    let after = rig.local("GET", "/", "").await;
    assert_eq!(
        flag(&after.body).as_deref(),
        Some("window.AIIA_IOS_A2HS_DISMISSED = true;")
    );
}

#[tokio::test]
async fn any_visitor_may_dismiss_the_banner_and_the_limit_is_ten() {
    let rig = Setup::default().build();
    for count in 1..=10 {
        let reply = rig.remote("POST", DISMISS, &[], "").await;
        assert_eq!(reply.status, 200, "{count}");
    }
    assert_eq!(rig.remote("POST", DISMISS, &[], "").await.status, 429);
}

#[tokio::test]
async fn a_handle_without_a_file_keeps_the_flag_in_memory() {
    let rig = Setup {
        config_file: None,
        ..Setup::default()
    }
    .build();
    assert_eq!(rig.local("POST", DISMISS, "").await.status, 200);
    assert!(rig.state.config.snapshot().web_ui.ios_a2hs_hint_dismissed);
}
