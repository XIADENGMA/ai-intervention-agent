//! What a Lottie file uses, and which of it the renderer lacks.

use std::collections::BTreeMap;
use std::fmt;

/// One thing in a file that the renderer does not draw the way lottie-web does.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Finding {
    /// The feature, for example `"animated property"` or `"stroke"`.
    pub feature: String,
    /// Where it is, as a path of keys: `/layers/0/shapes/1/it/2`.
    pub at: String,
    /// What exactly was found.
    pub detail: String,
}

impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} at {}: {}", self.feature, self.at, self.detail)
    }
}

/// The result of reading one file: the features it uses and the findings.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Report {
    /// Supported features and how often the file uses each.
    pub features: BTreeMap<&'static str, usize>,
    /// Everything the renderer lacks. The file is supported when this is empty.
    pub findings: Vec<Finding>,
}

impl Report {
    /// True when the renderer draws every part of the file.
    #[must_use]
    pub fn is_supported(&self) -> bool {
        self.findings.is_empty()
    }

    /// The unsupported features with the number of findings of each, in name order.
    #[must_use]
    pub fn unsupported(&self) -> BTreeMap<&str, usize> {
        let mut counts = BTreeMap::new();
        for finding in &self.findings {
            *counts.entry(finding.feature.as_str()).or_insert(0) += 1;
        }
        counts
    }

    pub(crate) fn count(&mut self, feature: &'static str) {
        *self.features.entry(feature).or_insert(0) += 1;
    }
}
