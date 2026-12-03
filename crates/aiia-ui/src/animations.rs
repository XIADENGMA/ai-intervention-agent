//! The sprout of the no-task page (F-044): the page side of `aiia-ui-lottie`.
//!
//! The player holds the rules of `app.js:153-603`: when to play, pause, rebuild after a theme
//! change and fall back to the inline SVG. This file starts it, fetches the animation file for it
//! and gives the other slices the three calls of [`Animations`]. The start that `initializeApp`
//! made is [`init`].
//!
//! Only `sprout.json` is in this tree. The unfinished work of the owner adds five more files and a
//! random pick between them. `ANIMATION_URL` is the one place that names a file, so that work has
//! one place to change when it lands.

use aiia_ui_web::http::{Http, HttpError, HttpRequest};
use serde::de::IgnoredAny;
use wasm_bindgen::prelude::wasm_bindgen;

#[cfg(not(target_arch = "wasm32"))]
use crate::app_ctx::AppCtx;
use crate::boot;

/// Why an animation file did not load.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum FetchError {
    /// The server answered, with a status that is not 2xx.
    #[error("HTTP {0}")]
    Status(u16),
    /// The request did not complete.
    #[error(transparent)]
    Http(#[from] HttpError),
    /// The text is not JSON. The old script found out with `JSON.parse` before it kept the text.
    #[error("the animation file is not JSON: {0}")]
    NotJson(String),
}

/// `fetch(url)` and read the text, as `_ensureHourglassData` does: a status that is not 2xx is a
/// failure, and so is text that `JSON.parse` would refuse. Whether the player can draw the JSON is
/// the player's to say, and it falls back to the SVG when it cannot.
pub async fn fetch_text(http: &dyn Http, url: &str) -> Result<String, FetchError> {
    let response = http.send(HttpRequest::get(url)).await?;
    if !response.ok() {
        return Err(FetchError::Status(response.status));
    }
    match serde_json::from_str::<IgnoredAny>(&response.body) {
        Ok(_) => Ok(response.body),
        Err(error) => Err(FetchError::NotJson(error.to_string())),
    }
}

/// Run one of the calls of [`Animations`] by name on the page that is running. The browser test
/// uses it to run each call alone. Of the three, only `sync_playback` has a caller in the page
/// before the closed state lands: the `page_switched` hook of S2. Gives `false` when no page is
/// running or the name is not one of `sync_playback`, `retire` and `reactivate`.
#[wasm_bindgen]
pub fn animation_call(name: &str) -> bool {
    let Some(ctx) = boot::running_ctx() else {
        return false;
    };
    let animations = ctx.seams().animations;
    match name {
        "sync_playback" => animations.sync_playback(),
        "retire" => animations.retire(),
        "reactivate" => animations.reactivate(),
        _ => return false,
    }
    true
}

/// The `init` of slice S10 for the sprout.
///
/// The host build has no canvas, so there is nothing to start. The tests of the page run `init`
/// through the registry only to read the names of the steps.
#[cfg(not(target_arch = "wasm32"))]
pub fn init(_ctx: &AppCtx) {}

#[cfg(target_arch = "wasm32")]
pub use web::init;

#[cfg(target_arch = "wasm32")]
mod web {
    use std::cell::OnceCell;
    use std::rc::Rc;

    use aiia_ui_lottie::player::ANIMATION_URL;
    use aiia_ui_lottie::web::WebPlayer;
    use wasm_bindgen::JsValue;
    use web_sys::console;

    use super::fetch_text;
    use crate::app_ctx::AppCtx;
    use crate::seams::{Animations, BoardHooks};

    /// The player, in the slot that the fetch task reaches it by.
    struct Sprout {
        slot: Rc<OnceCell<WebPlayer>>,
    }

    impl Sprout {
        fn with(&self, call: impl FnOnce(&WebPlayer)) {
            if let Some(player) = self.slot.get() {
                call(player);
            }
        }
    }

    impl Animations for Sprout {
        fn sync_playback(&self) {
            self.with(WebPlayer::sync_playback);
        }

        fn retire(&self) {
            self.with(WebPlayer::retire);
        }

        fn reactivate(&self) {
            self.with(WebPlayer::reactivate);
        }
    }

    /// What the board of S2 asks of the sprout: the page switched between the task page and the
    /// waiting page, so the sprout plays or stops (`_syncHourglassPlayback`, which `showContentPage`
    /// and `showNoContentPage` call).
    struct PageSwitched(Rc<Sprout>);

    impl BoardHooks for PageSwitched {
        fn page_switched(&self) {
            self.0.sync_playback();
        }
    }

    /// `initHourglassAnimation`, which `initializeApp` called before it loaded the config. The
    /// theme is set by then, so the first palette is the right one.
    pub fn init(ctx: &AppCtx) {
        let http = ctx.http();
        let slot: Rc<OnceCell<WebPlayer>> = Rc::default();
        let weak = Rc::downgrade(&slot);
        let mounted = WebPlayer::mount(move || {
            let weak = weak.clone();
            let http = Rc::clone(&http);
            // The player may not be answered before this call returns, so the fetch is a task.
            wasm_bindgen_futures::spawn_local(async move {
                let text = match fetch_text(http.as_ref(), ANIMATION_URL).await {
                    Ok(text) => Some(text),
                    Err(error) => {
                        console::warn_2(
                            &JsValue::from_str("Sprout animation data failed to load:"),
                            &JsValue::from_str(&error.to_string()),
                        );
                        None
                    }
                };
                if let Some(slot) = weak.upgrade()
                    && let Some(player) = slot.get()
                {
                    player.data_loaded(text.as_deref());
                }
            });
        });
        let player = match mounted {
            Ok(player) => player,
            Err(error) => {
                console::warn_1(&JsValue::from_str(&format!(
                    "The sprout animation did not start: {error}"
                )));
                return;
            }
        };
        if slot.set(player).is_err() {
            return;
        }
        let sprout = Rc::new(Sprout { slot });
        sprout.with(WebPlayer::init);
        ctx.update_seams(|seams| seams.animations = sprout.clone());
        ctx.seams()
            .hooks
            .add(Rc::new(PageSwitched(Rc::clone(&sprout))));
        ctx.keep(sprout);
    }
}

#[cfg(test)]
mod tests {
    use aiia_ui_lottie::player::ANIMATION_URL;
    use aiia_ui_lottie::{Palette, parse};
    use aiia_ui_web::http::{HttpError, ScriptedHttp};
    use futures_util::FutureExt;

    use super::*;

    /// The file that the page loads, read from the tree.
    const SPROUT: &str =
        include_str!("../../../src/ai_intervention_agent/static/lottie/sprout.json");

    fn load(http: &ScriptedHttp) -> Result<String, FetchError> {
        fetch_text(http, ANIMATION_URL)
            .now_or_never()
            .expect("the scripted answer is ready")
    }

    #[test]
    fn the_sprout_loads_from_the_route_the_server_serves_and_the_player_reads_it() {
        let http = ScriptedHttp::new();
        http.expect_get(ANIMATION_URL, 200, SPROUT);
        let text = load(&http).expect("a 200 answer loads");
        assert_eq!(text, SPROUT);
        assert_eq!(http.requests().len(), 1);
        assert_eq!(http.requests()[0].url, "/static/lottie/sprout.json");
        for palette in [Palette::Light, Palette::Dark] {
            assert!(parse(&text, palette).is_ok(), "{palette:?}");
        }
    }

    #[test]
    fn a_status_that_is_not_2xx_is_a_failure_and_a_299_is_not() {
        let cases = [
            (404, Err(FetchError::Status(404))),
            (500, Err(FetchError::Status(500))),
            (304, Err(FetchError::Status(304))),
            (200, Ok("{}".to_owned())),
            (299, Ok("{}".to_owned())),
        ];
        for (status, want) in cases {
            let http = ScriptedHttp::new();
            http.expect_get(ANIMATION_URL, status, "{}");
            assert_eq!(load(&http), want, "status {status}");
        }
    }

    #[test]
    fn text_that_json_parse_would_refuse_is_a_failure() {
        let refused = [
            "",
            "   ",
            "<!doctype html><title>x</title>",
            "{\"v\": ",
            "{} trailing",
            "{'a': 1}",
            "[1, 2,]",
            "\u{feff}{}",
        ];
        for text in refused {
            let http = ScriptedHttp::new();
            http.expect_get(ANIMATION_URL, 200, text);
            assert!(
                matches!(load(&http), Err(FetchError::NotJson(_))),
                "{text:?}"
            );
        }
        let accepted = [
            "{}",
            " [] ",
            "0",
            "null",
            "\"text\"",
            "{\"a\": [1, 2.5e3, true]}",
        ];
        for text in accepted {
            let http = ScriptedHttp::new();
            http.expect_get(ANIMATION_URL, 200, text);
            assert_eq!(load(&http), Ok(text.to_owned()), "{text:?}");
        }
    }

    #[test]
    fn a_request_that_does_not_complete_is_a_failure_with_its_reason() {
        let http = ScriptedHttp::new();
        let got = load(&http);
        assert!(matches!(
            got,
            Err(FetchError::Http(HttpError::Network { .. }))
        ));
        assert!(got.unwrap_err().to_string().contains(ANIMATION_URL));
    }

    #[test]
    fn the_status_error_reads_like_the_old_one() {
        assert_eq!(FetchError::Status(503).to_string(), "HTTP 503");
    }

    #[test]
    fn the_message_of_a_text_that_is_not_json_names_the_cause() {
        let http = ScriptedHttp::new();
        http.expect_get(ANIMATION_URL, 200, "");
        let message = load(&http).unwrap_err().to_string();
        assert!(
            message.starts_with("the animation file is not JSON: "),
            "{message}"
        );
    }
}
