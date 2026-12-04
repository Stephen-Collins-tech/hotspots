//! Reporting and output generation
//!
//! Global invariants enforced:
//! - Deterministic output ordering
//! - Byte-for-byte identical output across runs

use crate::ast::FunctionNode;
use crate::language::Language;
use crate::metrics::RawMetrics;
use crate::risk::{RiskBand, RiskComponents};
use owo_colors::OwoColorize;
use serde::{Deserialize, Serialize};

/// Complete risk report for a function
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct FunctionRiskReport {
    pub file: String,
    pub function: String,
    pub line: u32,
    pub language: Language,
    pub metrics: MetricsReport,
    pub risk: RiskReport,
    pub lrs: f64,
    pub band: RiskBand,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suppression_reason: Option<String>,
    #[serde(skip, default)]
    pub callees: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub explanation: Option<String>,
}

/// Metrics in report format
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MetricsReport {
    pub cc: u32,
    pub nd: u32,
    pub fo: u32,
    pub ns: u32,
    pub loc: u32,
    pub missing_docstring: bool,
}

/// Risk components in report format
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RiskReport {
    #[serde(rename = "r_cc")]
    pub r_cc: f64,
    #[serde(rename = "r_nd")]
    pub r_nd: f64,
    #[serde(rename = "r_fo")]
    pub r_fo: f64,
    #[serde(rename = "r_ns")]
    pub r_ns: f64,
}

/// Grouped analysis results for constructing a FunctionRiskReport
pub struct FunctionAnalysis {
    pub metrics: RawMetrics,
    pub risk: RiskComponents,
    pub lrs: f64,
    pub band: RiskBand,
}

impl FunctionRiskReport {
    /// Create a new function risk report
    pub fn new(
        function: &FunctionNode,
        file: String,
        language: Language,
        analysis: FunctionAnalysis,
        source_map: &swc_common::SourceMap,
    ) -> Self {
        let line = function.start_line(source_map);
        let display_file = std::env::current_dir()
            .ok()
            .and_then(|cwd| {
                std::path::Path::new(&file)
                    .strip_prefix(&cwd)
                    .ok()
                    .map(|p| p.to_string_lossy().into_owned())
            })
            .unwrap_or_else(|| file.clone());
        let function_name = function
            .name
            .as_deref()
            .unwrap_or(&format!("<anonymous>@{}:{}", display_file, line))
            .to_string();

        FunctionRiskReport {
            file,
            function: function_name,
            line,
            language,
            metrics: MetricsReport {
                cc: analysis.metrics.cc as u32,
                nd: analysis.metrics.nd as u32,
                fo: analysis.metrics.fo as u32,
                ns: analysis.metrics.ns as u32,
                loc: analysis.metrics.loc as u32,
                missing_docstring: analysis.metrics.missing_docstring,
            },
            risk: RiskReport {
                r_cc: analysis.risk.r_cc,
                r_nd: analysis.risk.r_nd,
                r_fo: analysis.risk.r_fo,
                r_ns: analysis.risk.r_ns,
            },
            lrs: analysis.lrs,
            band: analysis.band,
            suppression_reason: function.suppression_reason.clone(),
            callees: analysis.metrics.callee_names,
            explanation: None,
        }
    }
}

/// Sort reports deterministically
pub fn sort_reports(mut reports: Vec<FunctionRiskReport>) -> Vec<FunctionRiskReport> {
    reports.sort_by(|a, b| {
        // 1. LRS descending
        b.lrs
            .partial_cmp(&a.lrs)
            .unwrap_or(std::cmp::Ordering::Equal)
            // 2. File path ascending
            .then_with(|| a.file.cmp(&b.file))
            // 3. Line number ascending
            .then_with(|| a.line.cmp(&b.line))
            // 4. Function name ascending
            .then_with(|| a.function.cmp(&b.function))
    });
    reports
}

/// Render reports as text output
pub fn render_text(reports: &[FunctionRiskReport]) -> String {
    let mut output = String::new();

    output.push_str(&format!(
        "{:<8} {:<20} {:<6} {}\n",
        "LRS", "File", "Line", "Function"
    ));
    for report in reports {
        output.push_str(&format!(
            "{:<8} {:<20} {:<6} {}\n",
            format!("{:.2}", report.lrs),
            truncate_or_pad(&report.file, 20),
            report.line,
            report.function
        ));
    }

    output
}

/// Minimum number of top-tier (CRITICAL band) functions before a tight
/// score cluster is worth flagging as saturated.
const SATURATION_MIN_COUNT: usize = 5;

/// Maximum LRS spread (max - min) across the top tier that counts as
/// "saturated". Scores this close together mean the relative order among
/// them is mostly noise rather than a meaningful prioritization signal.
const SATURATION_MAX_SPREAD: f64 = 1.0;

/// Returns a one-line advisory when at least `SATURATION_MIN_COUNT` scores
/// are clustered within `SATURATION_MAX_SPREAD` of each other — i.e. the
/// ranking among them is a coarse prioritization aid, not a precise order.
/// `scores` should be the LRS values of the top tier only (e.g. CRITICAL
/// band); callers decide which tier to check.
pub fn score_saturation_note(scores: &[f64]) -> Option<String> {
    if scores.len() < SATURATION_MIN_COUNT {
        return None;
    }
    let max = scores.iter().cloned().fold(f64::MIN, f64::max);
    let min = scores.iter().cloned().fold(f64::MAX, f64::min);
    let spread = max - min;
    if spread > SATURATION_MAX_SPREAD {
        return None;
    }
    Some(format!(
        "Note: {} functions score within {:.2} of each other ({:.2}-{:.2}) — \
         the ranking among them is a coarse prioritization aid, not a precise order.",
        scores.len(),
        SATURATION_MAX_SPREAD,
        min,
        max
    ))
}

/// Appends the score-saturation note (if any) for a tightly clustered
/// CRITICAL tier to `output`, followed by a blank line.
fn push_saturation_note(output: &mut String, critical: &[&FunctionRiskReport]) {
    if critical.is_empty() {
        return;
    }
    let scores: Vec<f64> = critical.iter().map(|r| r.lrs).collect();
    if let Some(note) = score_saturation_note(&scores) {
        output.push_str(&note);
        output.push_str("\n\n");
    }
}

/// Render reports grouped by risk band (CRITICAL → HIGH → MODERATE/LOW).
///
/// MODERATE and LOW are omitted unless `limit` is `usize::MAX` (i.e. `--top 0`).
/// `color` enables ANSI codes — pass `false` when stdout is not a TTY.
pub fn render_text_grouped(reports: &[FunctionRiskReport], limit: usize, color: bool) -> String {
    let show_all = limit == usize::MAX;
    let mut output = String::new();
    let cwd = std::env::current_dir().ok();

    let rel_path = |p: &str| -> String {
        cwd.as_ref()
            .and_then(|cwd| {
                std::path::Path::new(p)
                    .strip_prefix(cwd)
                    .ok()
                    .map(|r| r.to_string_lossy().into_owned())
            })
            .unwrap_or_else(|| p.to_string())
    };

    let critical: Vec<&FunctionRiskReport> = reports
        .iter()
        .filter(|r| r.band == RiskBand::Critical)
        .collect();
    let high: Vec<&FunctionRiskReport> = reports
        .iter()
        .filter(|r| r.band == RiskBand::High)
        .collect();
    let lower: Vec<&FunctionRiskReport> = reports
        .iter()
        .filter(|r| matches!(r.band, RiskBand::Moderate | RiskBand::Low))
        .collect();

    // Compute file:line column width across all visible rows for alignment.
    let visible: Vec<&&FunctionRiskReport> = critical
        .iter()
        .chain(high.iter())
        .chain(if show_all { lower.iter() } else { [].iter() })
        .collect();
    let col_width = visible
        .iter()
        .map(|r| format!("{}:{}", rel_path(&r.file), r.line).len())
        .max()
        .unwrap_or(30)
        .min(55);

    let render_section = |header: &str,
                          rows: &[&FunctionRiskReport],
                          col_w: usize,
                          rel: &dyn Fn(&str) -> String,
                          paint: &dyn Fn(&str) -> String|
     -> String {
        let mut s = String::new();
        if rows.is_empty() {
            return s;
        }
        s.push_str(&format!("{} ({})\n", paint(header), rows.len()));
        for r in rows {
            let loc = format!("{}:{}", rel(&r.file), r.line);
            s.push_str(&format!(
                "  {:.2}  {:<col_w$}  {}",
                r.lrs,
                loc,
                r.function,
                col_w = col_w
            ));
            s.push('\n');
            if let Some(exp) = &r.explanation {
                s.push_str(&format!("         \u{2726} {}\n", exp));
            }
        }
        s.push('\n');
        s
    };

    let red = |s: &str| -> String {
        if color {
            s.red().bold().to_string()
        } else {
            s.to_string()
        }
    };
    let yellow = |s: &str| -> String {
        if color {
            s.yellow().bold().to_string()
        } else {
            s.to_string()
        }
    };
    let green = |s: &str| -> String {
        if color {
            s.green().to_string()
        } else {
            s.to_string()
        }
    };

    output.push_str(&render_section(
        "CRITICAL", &critical, col_width, &rel_path, &red,
    ));
    push_saturation_note(&mut output, &critical);
    output.push_str(&render_section(
        "HIGH", &high, col_width, &rel_path, &yellow,
    ));
    if show_all {
        output.push_str(&render_section(
            "MEDIUM / LOW",
            &lower,
            col_width,
            &rel_path,
            &green,
        ));
    }

    let sep = "─".repeat(60);
    output.push_str(&sep);
    output.push('\n');
    if show_all {
        output.push_str(&format!("{} functions total\n", reports.len()));
    } else {
        let shown = critical.len() + high.len();
        let hidden = lower.len();
        output.push_str(&format!(
            "{} functions shown ({} medium/low omitted)\n",
            shown, hidden
        ));
        output.push_str("Use --top 0 to show all  ·  --top N for a different limit  ·  --format json for full output\n");
    }
    output
}

/// Render reports as a bare JSON array (pre-2.0 shape). Kept for
/// `golden_tests.rs`'s per-function metric comparisons, which don't need the
/// envelope wrapper; CLI output goes through `render_json_envelope` instead.
pub fn render_json(reports: &[FunctionRiskReport]) -> String {
    // Use serde_json with sorted keys for deterministic output
    serde_json::to_string_pretty(reports).unwrap_or_else(|_| "[]".to_string())
}

/// Render reports as the 2.0 master-schema envelope: `{"schema_version":
/// ..., "functions": [...]}` instead of a bare top-level array — the last of
/// the six pre-2.0 output shapes to be unified (`docs/master-schema-spec.md`,
/// "analyze <path>" row: "functions (core fields only)").
pub fn render_json_envelope(reports: &[FunctionRiskReport]) -> String {
    let envelope = serde_json::json!({
        "schema_version": crate::snapshot::SNAPSHOT_SCHEMA_VERSION,
        "functions": reports,
    });
    serde_json::to_string_pretty(&envelope)
        .unwrap_or_else(|_| "{\"schema_version\":0,\"functions\":[]}".to_string())
}

/// Truncate or pad string to fixed width
fn truncate_or_pad(s: &str, width: usize) -> String {
    if s.len() > width {
        format!("{}...", &s[..width.saturating_sub(3)])
    } else {
        format!("{:<width$}", s, width = width)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::language::Language;
    use crate::risk::RiskBand;

    fn make_report(file: &str, function: &str, line: u32, lrs: f64) -> FunctionRiskReport {
        FunctionRiskReport {
            file: file.to_string(),
            function: function.to_string(),
            line,
            language: Language::TypeScript,
            metrics: MetricsReport {
                cc: 5,
                nd: 1,
                fo: 2,
                ns: 0,
                loc: 20,
                missing_docstring: false,
            },
            risk: RiskReport {
                r_cc: 1.0,
                r_nd: 0.5,
                r_fo: 0.5,
                r_ns: 0.0,
            },
            lrs,
            band: RiskBand::High,
            suppression_reason: None,
            callees: vec![],
            explanation: None,
        }
    }

    #[test]
    fn test_score_saturation_note_none_below_min_count() {
        // Only 4 scores tightly clustered -- below SATURATION_MIN_COUNT (5).
        let scores = vec![9.0, 9.1, 9.2, 9.3];
        assert!(score_saturation_note(&scores).is_none());
    }

    #[test]
    fn test_score_saturation_note_none_when_spread_wide() {
        let scores = vec![9.0, 10.5, 12.0, 14.0, 16.0];
        assert!(score_saturation_note(&scores).is_none());
    }

    #[test]
    fn test_score_saturation_note_fires_when_clustered() {
        let scores = vec![9.0, 9.2, 9.4, 9.6, 9.8];
        let note = score_saturation_note(&scores).expect("should flag saturation");
        assert!(note.contains("5 functions"));
        assert!(note.contains("coarse prioritization aid"));
    }

    #[test]
    fn test_render_text_grouped_includes_saturation_note() {
        let mut reports = Vec::new();
        for (i, lrs) in [9.0, 9.1, 9.2, 9.3, 9.4].iter().enumerate() {
            let mut r = make_report("/repo/src/a.ts", &format!("fn{i}"), (i + 1) as u32, *lrs);
            r.band = RiskBand::Critical;
            reports.push(r);
        }
        let out = render_text_grouped(&reports, 20, false);
        assert!(
            out.contains("coarse prioritization aid"),
            "saturated CRITICAL tier should surface the note: {out}"
        );
    }

    #[test]
    fn test_render_text_grouped_no_saturation_note_when_spread_out() {
        let mut reports = Vec::new();
        for (i, lrs) in [9.0, 11.0, 13.0, 15.0, 17.0].iter().enumerate() {
            let mut r = make_report("/repo/src/a.ts", &format!("fn{i}"), (i + 1) as u32, *lrs);
            r.band = RiskBand::Critical;
            reports.push(r);
        }
        let out = render_text_grouped(&reports, 20, false);
        assert!(
            !out.contains("coarse prioritization aid"),
            "spread-out CRITICAL tier should not surface the note: {out}"
        );
    }

    #[test]
    fn test_render_text_grouped_groups_by_band() {
        let mut critical = make_report("/repo/src/a.ts", "foo", 10, 12.0);
        critical.band = RiskBand::Critical;
        let mut high = make_report("/repo/src/b.ts", "bar", 20, 7.0);
        high.band = RiskBand::High;
        let reports = vec![critical, high];
        let out = render_text_grouped(&reports, 20, false);
        let crit_pos = out.find("CRITICAL").unwrap_or(usize::MAX);
        let high_pos = out.find("HIGH").unwrap_or(usize::MAX);
        assert!(
            crit_pos < high_pos,
            "CRITICAL section should appear before HIGH"
        );
        assert!(out.contains("foo"), "should contain foo");
        assert!(out.contains("bar"), "should contain bar");
    }

    #[test]
    fn test_render_text_grouped_footer_counts() {
        let mut r1 = make_report("/repo/src/a.ts", "foo", 10, 12.0);
        r1.band = RiskBand::Critical;
        let mut r2 = make_report("/repo/src/b.ts", "bar", 20, 7.0);
        r2.band = RiskBand::High;
        let out = render_text_grouped(&[r1, r2], 20, false);
        assert!(
            out.contains("2 functions shown"),
            "footer should show shown count"
        );
    }

    #[test]
    fn test_render_text_grouped_lower_omitted_by_default() {
        let mut r = make_report("/repo/src/a.ts", "foo", 10, 2.0);
        r.band = RiskBand::Low;
        let out = render_text_grouped(&[r], 20, false);
        assert!(
            !out.contains("foo"),
            "low band should be omitted by default"
        );
        assert!(
            out.contains("medium/low omitted"),
            "footer should note omission"
        );
    }

    #[test]
    fn test_render_text_grouped_lower_shown_when_show_all() {
        let mut r = make_report("/repo/src/a.ts", "foo", 10, 2.0);
        r.band = RiskBand::Low;
        let out = render_text_grouped(&[r], usize::MAX, false);
        assert!(
            out.contains("foo"),
            "low band should be shown with show-all"
        );
        assert!(out.contains("MEDIUM / LOW"));
    }

    #[test]
    fn test_render_text_grouped_empty() {
        let out = render_text_grouped(&[], 20, false);
        assert!(out.contains("0 functions shown"));
    }

    #[test]
    fn test_render_text_grouped_color_emits_ansi() {
        let mut r = make_report("/repo/src/a.ts", "critical_fn", 1, 12.0);
        r.band = RiskBand::Critical;
        let out = render_text_grouped(&[r], 10, true);
        assert!(
            out.contains("\x1b["),
            "color=true should emit ANSI escape codes"
        );
    }

    #[test]
    fn test_render_text_grouped_no_color_plain() {
        let mut r = make_report("/repo/src/a.ts", "critical_fn", 1, 12.0);
        r.band = RiskBand::Critical;
        let out = render_text_grouped(&[r], 10, false);
        assert!(
            !out.contains("\x1b["),
            "color=false must not emit ANSI escape codes"
        );
    }
}
