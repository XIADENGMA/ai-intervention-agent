//! Which routes of the oracle do the golden files exercise?

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{Context, Result};
use regex::Regex;
use serde::Deserialize;

use crate::transcript::Transcript;

#[derive(Debug, Deserialize)]
struct RouteFile {
    routes: Vec<RouteEntry>,
}

#[derive(Debug, Deserialize)]
struct RouteEntry {
    path: String,
    methods: Vec<String>,
}

struct Route {
    method: String,
    template: String,
    pattern: Regex,
    /// Length of the fixed text in the template. A longer one is the more specific route.
    literal: usize,
}

#[derive(Debug, Default)]
pub struct RouteCoverage {
    pub method: String,
    pub template: String,
    pub exchanges: usize,
    pub statuses: BTreeSet<u16>,
    pub scenarios: BTreeSet<String>,
}

pub fn report(routes_file: &Path, goldens: &[Transcript]) -> Result<Vec<RouteCoverage>> {
    let text = std::fs::read_to_string(routes_file)
        .with_context(|| format!("read {}", routes_file.display()))?;
    let parsed: RouteFile = serde_json::from_str(&text).context("parse routes.json")?;

    let mut routes = Vec::new();
    for entry in &parsed.routes {
        for method in &entry.methods {
            routes.push(Route {
                method: method.clone(),
                template: entry.path.clone(),
                pattern: template_regex(&entry.path)?,
                literal: literal_len(&entry.path),
            });
        }
    }

    let mut hits: BTreeMap<(String, String), RouteCoverage> = routes
        .iter()
        .map(|r| {
            (
                (r.method.clone(), r.template.clone()),
                RouteCoverage {
                    method: r.method.clone(),
                    template: r.template.clone(),
                    ..RouteCoverage::default()
                },
            )
        })
        .collect();

    for transcript in goldens {
        for exchange in &transcript.exchanges {
            let path = exchange.request.path.split('?').next().unwrap_or_default();
            let best = routes
                .iter()
                .filter(|r| r.method == exchange.request.method && r.pattern.is_match(path))
                .max_by_key(|r| r.literal);
            if let Some(route) = best
                && let Some(entry) = hits.get_mut(&(route.method.clone(), route.template.clone()))
            {
                entry.exchanges += 1;
                entry.statuses.insert(exchange.response.status);
                entry.scenarios.insert(transcript.scenario.clone());
            }
        }
    }
    Ok(hits.into_values().collect())
}

fn template_regex(template: &str) -> Result<Regex> {
    let converter = Regex::new(r"<(?:(?P<kind>[a-z]+):)?(?P<name>[A-Za-z_]+)>")?;
    let mut out = String::from("^");
    let mut last = 0;
    for caps in converter.captures_iter(template) {
        let whole = caps.get(0).context("capture")?;
        out.push_str(&regex::escape(&template[last..whole.start()]));
        out.push_str(match caps.name("kind").map(|m| m.as_str()) {
            Some("int") => "[0-9]+",
            Some("path") => ".+",
            _ => "[^/]+",
        });
        last = whole.end();
    }
    out.push_str(&regex::escape(&template[last..]));
    out.push('$');
    Ok(Regex::new(&out)?)
}

fn literal_len(template: &str) -> usize {
    let converter = Regex::new(r"<[^>]+>").expect("static regex");
    converter.replace_all(template, "").len()
}
