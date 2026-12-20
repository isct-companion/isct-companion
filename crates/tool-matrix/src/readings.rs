//! Cell readings and consensus rules, independent of capture timing and image processing.
use serde::Serialize;
use std::collections::VecDeque;

pub(crate) const CELLS: usize = 70;
pub(crate) const HIGH_CONFIDENCE: f64 = 0.8;
const CELL_WINDOW: usize = 6;
const MIN_CELL_SAMPLES: usize = 3;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct MatrixReading {
    pub text: String,
    pub confidence: f64,
}
pub(crate) fn valid_reading(reading: &MatrixReading) -> bool {
    reading.confidence.is_finite()
        && (0. ..=1.).contains(&reading.confidence)
        && (reading.text.is_empty()
            || (reading.text.len() == 1 && reading.text.as_bytes()[0].is_ascii_uppercase()))
}
/// How far a recognized cell can be trusted when a person reviews the grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum MatrixConfidence {
    High,
    /// Read, but worth checking against the card.
    Medium,
    /// Unreadable or likely wrong.
    Low,
}

/// The review level of one recognized cell; every shell colours by this. A
/// camera cell without enough agreeing observations (`stable` false) is at most
/// Medium, however high its score.
fn matrix_confidence(text: &str, confidence: f64, stable: bool) -> MatrixConfidence {
    if text.is_empty() || !confidence.is_finite() || confidence < 0.75 {
        MatrixConfidence::Low
    } else if confidence >= 0.9 && stable {
        MatrixConfidence::High
    } else {
        MatrixConfidence::Medium
    }
}

#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct MatrixVote {
    pub text: String,
    pub confidence: f64,
    pub stable: bool,
    pub level: MatrixConfidence,
}

#[derive(Clone, Default)]
pub(crate) struct CellEvidence {
    samples: VecDeque<MatrixReading>,
    attempts: usize,
}
impl CellEvidence {
    pub(crate) fn attempts(&self) -> usize {
        self.attempts
    }

    pub(crate) fn qualified_samples(&self) -> usize {
        self.samples.len()
    }

    pub(crate) fn vote(&self) -> MatrixVote {
        let mut weights = [0.; 26];
        let mut counts = [0usize; 26];
        for sample in &self.samples {
            let i = (sample.text.as_bytes()[0] - b'A') as usize;
            weights[i] += sample.confidence;
            counts[i] += 1;
        }
        let winner = (0..26)
            .max_by(|&a, &b| weights[a].total_cmp(&weights[b]))
            .unwrap_or(0);
        let total: f64 = weights.iter().sum();
        let share = if total > 0. {
            weights[winner] / total
        } else {
            0.
        };
        let mean = if counts[winner] > 0 {
            weights[winner] / counts[winner] as f64
        } else {
            0.
        };
        let text = if total > 0. {
            ((b'A' + winner as u8) as char).to_string()
        } else {
            String::new()
        };
        let confidence = mean * share;
        let stable = self.samples.len() >= MIN_CELL_SAMPLES
            && counts[winner] * 2 > self.samples.len()
            && share > 0.5;
        MatrixVote {
            level: matrix_confidence(&text, confidence, stable),
            text,
            confidence,
            stable,
        }
    }
    /// The vote of a still photo. Every cell has one reading at most, so
    /// agreement between readings means nothing here and does not cap the level.
    pub(crate) fn photo_vote(&self) -> MatrixVote {
        let vote = self.vote();
        MatrixVote {
            level: matrix_confidence(&vote.text, vote.confidence, true),
            ..vote
        }
    }
    pub(crate) fn collect(&mut self, reading: MatrixReading, reopen: bool) {
        self.attempts += 1;
        if reading.text.is_empty() || reading.confidence < HIGH_CONFIDENCE {
            return;
        }
        let previous = self.vote();
        // A new clear contradiction reopens a settled cell instead of allowing
        // its old majority to hide a changed card or an earlier wrong result.
        if reopen && previous.stable && previous.text != reading.text {
            self.samples.clear();
        }
        if self.samples.len() == CELL_WINDOW {
            self.samples.pop_front();
        }
        self.samples.push_back(reading);
    }
}
#[cfg(test)]
#[path = "tests/matrix_scan.rs"]
mod tests;
