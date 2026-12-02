//! Replays `contract/vectors/ui_lottie_draw.json.gz`, recorded from `lottie.min.js` by
//! `tools/golden/js/lottie_draw.mjs`.
//!
//! Every step of a case is a call on the player. The calls that reach the canvas must be the ones
//! lottie-web made, in the same order and with the same numbers.

use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;

use aiia_contract::Layout;
use aiia_contract::vectors::{self, Replay};
use aiia_ui_lottie::{Animation, Item, Manager, Options, Palette, RecordingCanvas, parse_value};
use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const LOTTIE_SUBDIR: &str = "src/ai_intervention_agent/static/lottie";

fn lottie_dir() -> Result<PathBuf> {
    Ok(Layout::discover()?.root.join(LOTTIE_SUBDIR))
}

/// The five files of the unfinished page work are not in this repository. They are read from the
/// main tree, which `AIIA_MAIN_TREE` names. The default is the tree next to the worktrees.
fn main_tree_lottie_dir() -> Result<PathBuf> {
    let main_tree = match std::env::var_os("AIIA_MAIN_TREE") {
        Some(path) => PathBuf::from(path),
        None => Layout::discover()?.root.join("../../ai-intervention-agent"),
    };
    Ok(main_tree.join(LOTTIE_SUBDIR))
}

fn find_page_file(file: &str) -> Result<Option<PathBuf>> {
    for dir in [lottie_dir()?, main_tree_lottie_dir()?] {
        let path = dir.join(file);
        if path.exists() {
            return Ok(Some(path));
        }
    }
    Ok(None)
}

fn palette(name: &str) -> Result<Palette> {
    match name {
        "light" => Ok(Palette::Light),
        "dark" => Ok(Palette::Dark),
        other => bail!("unknown palette {other}"),
    }
}

fn pair(value: &Value) -> (f64, f64) {
    (
        value[0].as_f64().unwrap_or(f64::NAN),
        value[1].as_f64().unwrap_or(f64::NAN),
    )
}

/// Run the steps of a case and return the calls after each step, as JSON.
fn run(
    animation: Animation,
    size: (f64, f64),
    dpr: f64,
    steps: &[Value],
) -> Result<Vec<Vec<Value>>> {
    let mut animation = Some(animation);
    let mut item: Option<Item<RecordingCanvas>> = None;
    let mut manager = Manager::new();
    let mut size = size;
    let mut out = Vec::new();
    for step in steps {
        if let Some(options) = step.get("load") {
            let options = Options {
                looping: options["loop"].as_bool().unwrap_or(true),
                autoplay: options["autoplay"].as_bool().unwrap_or(false),
            };
            let animation = animation.take().context("a case loads once")?;
            item = Some(Item::load(
                animation,
                RecordingCanvas::new(),
                dpr,
                size,
                options,
                &mut manager,
            ));
        } else if let Some(frame) = step.get("goto") {
            item.as_mut().context("goto before load")?.go_to_and_stop(
                &mut manager,
                frame.as_f64().unwrap_or(f64::NAN),
                true,
            );
        } else if let Some(new_size) = step.get("resize") {
            size = pair(new_size);
            item.as_mut().context("resize before load")?.resize(size);
        } else {
            bail!("unknown step {step}");
        }
        let canvas = item.as_mut().context("a step before load")?.canvas_mut();
        out.push(
            canvas
                .take()
                .iter()
                .map(aiia_ui_lottie::Call::to_json)
                .collect(),
        );
    }
    Ok(out)
}

/// Two values that compare equal when the lists match, and that show the first difference when
/// they do not, so that a failure is readable.
fn summary(got: &[Value], want: &[Value]) -> (Value, Value) {
    let first = got.iter().zip(want).position(|(a, b)| a != b);
    match (first, got.len() == want.len()) {
        (None, true) => (json!("same"), json!("same")),
        (None, false) => (
            json!({"calls": got.len(), "extra": got.get(want.len())}),
            json!({"calls": want.len(), "extra": want.get(got.len())}),
        ),
        (Some(at), _) => (
            json!({"calls": got.len(), "differs at": at, "call": got[at], "before": at.checked_sub(1).map(|i| got[i].clone())}),
            json!({"calls": want.len(), "differs at": at, "call": want[at], "before": at.checked_sub(1).map(|i| want[i].clone())}),
        ),
    }
}

fn parse_animation(value: &Value, palette_name: &str) -> Result<Animation> {
    parse_value(value, palette(palette_name)?).map_err(|error| anyhow::anyhow!("{error}"))
}

#[test]
fn canvas_calls_match_lottie_web() -> Result<()> {
    let data = vectors::load("ui_lottie_draw")?;
    let mut replay = Replay::new();
    for case in data["draw"].as_array().context("draw cases")? {
        let name = case["name"].as_str().unwrap_or("?");
        let animation_value: Value = match case["source"]["file"].as_str() {
            Some(file) => {
                let path = lottie_dir()?.join(file);
                serde_json::from_slice(
                    &fs::read(&path).with_context(|| path.display().to_string())?,
                )?
            }
            None => case["source"]["animation"].clone(),
        };
        let palette_name = case["palette"].as_str().unwrap_or("light");
        let animation =
            parse_animation(&animation_value, palette_name).with_context(|| name.to_owned())?;
        let steps = case["steps"].as_array().context("steps")?;
        let got = run(
            animation,
            pair(&case["size"]),
            case["dpr"].as_f64().unwrap_or(1.0),
            steps,
        )?;
        let want = case["out"].as_array().context("out")?;
        assert_eq!(got.len(), want.len(), "{name}: one result per step");
        for (index, (calls, expected)) in got.iter().zip(want).enumerate() {
            let expected: Vec<Value> = expected.as_array().cloned().unwrap_or_default();
            let (got_summary, want_summary) = summary(calls, &expected);
            replay.check(
                &format!("{name}, step {index}"),
                &steps[index],
                &got_summary,
                &want_summary,
            );
        }
    }
    replay.finish("ui_lottie_draw");
    Ok(())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut out, byte| {
        let _ = write!(out, "{byte:02x}");
        out
    })
}

/// The bytes that the recorder hashes. A number is the 8 bytes of its double, a string is its JSON
/// text with a line feed, and every call ends with a semicolon.
fn digest(calls: &[Value]) -> String {
    let mut hash = Sha256::new();
    for call in calls {
        for part in call.as_array().into_iter().flatten() {
            match part.as_f64() {
                Some(number) if part.is_number() => {
                    hash.update(b"n");
                    hash.update(number.to_be_bytes());
                }
                _ => {
                    hash.update(b"s");
                    hash.update(format!("{part}\n").as_bytes());
                }
            }
        }
        hash.update(b";");
    }
    hex(&hash.finalize())
}

/// The five files that the page adds are not in this repository. The test runs on the ones it
/// finds, in the repository or in the main tree, and says which it skipped. A file that differs
/// from the recorded one fails.
#[test]
fn page_files_match_lottie_web() -> Result<()> {
    let data = vectors::load("ui_lottie_draw")?;
    let mut replay = Replay::new();
    let mut skipped = Vec::new();
    for entry in data["owner"].as_array().context("owner entries")? {
        let file = entry["file"].as_str().unwrap_or("?");
        let Some(path) = find_page_file(file)? else {
            skipped.push(file.to_owned());
            continue;
        };
        let bytes = fs::read(&path).with_context(|| path.display().to_string())?;
        let hash = hex(&Sha256::digest(&bytes));
        assert_eq!(
            entry["sha256"].as_str(),
            Some(hash.as_str()),
            "{file} changed after the vectors were recorded. Run `node tools/golden/js/lottie_draw.mjs` again."
        );
        let value: Value = serde_json::from_slice(&bytes)?;
        for config in entry["cases"].as_array().context("cases")? {
            let palette_name = config["palette"].as_str().unwrap_or("light");
            let animation =
                parse_animation(&value, palette_name).with_context(|| file.to_owned())?;
            let steps = config["steps"].as_array().context("steps")?;
            let got = run(
                animation,
                pair(&config["size"]),
                config["dpr"].as_f64().unwrap_or(1.0),
                steps,
            )?;
            for (index, calls) in got.iter().enumerate() {
                let label = format!("{file} {palette_name} {} step {index}", config["size"]);
                replay.check(
                    &label,
                    &steps[index],
                    &json!(calls.len()),
                    &config["calls"][index],
                );
                replay.check(
                    &label,
                    &steps[index],
                    &json!(digest(calls)),
                    &config["digests"][index],
                );
            }
        }
    }
    if !skipped.is_empty() {
        eprintln!(
            "ui_lottie_draw: skipped {} (not in this checkout)",
            skipped.join(", ")
        );
    }
    if skipped.len() < data["owner"].as_array().map_or(0, Vec::len) {
        replay.finish("ui_lottie_draw page files");
    }
    Ok(())
}

#[test]
fn recorded_streams_start_like_a_canvas_does() -> Result<()> {
    // A guard for the recorder: the first case must start with the size of the bitmap.
    let data = vectors::load("ui_lottie_draw")?;
    let first = &data["draw"][0]["out"][0][0];
    assert_eq!(first, &json!(["set", "canvas.width", 400]));
    Ok(())
}
