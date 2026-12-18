//! Regression gate for the default-ranking switch to exposure score.
//!
//! The default ranking changed from `activity_risk` to exposure score (touch
//! count, recency, and size). This fixes hits@10 on a small, hand-built
//! synthetic population: exposure must not trail a TRS-style reference list
//! (the equal-weight percentile sum of the same three raw signals) by more
//! than one hit out of ten, matching the margin this ranking was validated
//! against. If a future change to `exposure_score` or its constants widens
//! that gap, this test fails the build.
//!
//! This is a small Rust-native check, not a port of the research evaluation
//! pipeline — it only has to catch a regression on this one guarantee, not
//! reproduce the full statistical evaluation.

use hotspots_core::language::Language;
use hotspots_core::ranking::exposure_score;
use hotspots_core::report::MetricsReport;
use hotspots_core::risk::RiskBand;
use hotspots_core::snapshot::FunctionSnapshot;

const HITS10_MARGIN: usize = 1;

fn fixture(
    file: &str,
    touch_count: usize,
    days_since_last_change: u32,
    loc: u32,
) -> FunctionSnapshot {
    FunctionSnapshot {
        function_id: format!("{file}::f"),
        file: file.to_string(),
        line: 1,
        language: Language::Rust,
        metrics: MetricsReport {
            cc: 1,
            nd: 1,
            fo: 1,
            ns: 1,
            loc,
            missing_docstring: false,
        },
        lrs: 0.0,
        band: RiskBand::Low,
        suppression_reason: None,
        churn: None,
        touch_count: Some(touch_count),
        days_since_last_change: Some(days_since_last_change),
        callgraph: None,
        activity_risk: None,
        risk_factors: None,
        tier: None,
        subsystem: None,
        authors_90d: None,
        directed_coupling: None,
        convention_bug_fix_count: None,
        burst_score: None,
        commit_count: None,
        author_count: None,
        author_entropy: None,
        isolation_rate: None,
        age_days: None,
        last_touch_days: None,
        newcomer_rate: None,
        explanation: None,
    }
}

/// Equal-weight percentile sum of touch count, recency, and size — the TRS
/// reference list this ranking was validated against (higher is riskier).
fn trs_score(functions: &[FunctionSnapshot]) -> Vec<f64> {
    let percentile_of = |values: &[f64], v: f64| -> f64 {
        let below = values.iter().filter(|&&x| x < v).count();
        below as f64 / values.len() as f64
    };
    let touches: Vec<f64> = functions
        .iter()
        .map(|f| f.touch_count.unwrap_or(0) as f64)
        .collect();
    // Recency: fewer days since last change is riskier, so invert before ranking.
    let recencies: Vec<f64> = functions
        .iter()
        .map(|f| -(f.days_since_last_change.unwrap_or(0) as f64))
        .collect();
    let sizes: Vec<f64> = functions.iter().map(|f| f.metrics.loc as f64).collect();

    (0..functions.len())
        .map(|i| {
            percentile_of(&touches, touches[i])
                + percentile_of(&recencies, recencies[i])
                + percentile_of(&sizes, sizes[i])
        })
        .collect()
}

fn hits_at_10(functions: &[FunctionSnapshot], scores: &[f64], fix_targets: &[bool]) -> usize {
    let mut idx: Vec<usize> = (0..functions.len()).collect();
    idx.sort_by(|&a, &b| scores[b].partial_cmp(&scores[a]).unwrap());
    idx.into_iter().take(10).filter(|&i| fix_targets[i]).count()
}

/// 24 synthetic functions spanning the touch/recency/size space, with a
/// fixed "later touched by a fix commit" label on the 8 that are both
/// frequently touched and recently changed — the population exposure score
/// is meant to surface first.
fn population() -> (Vec<FunctionSnapshot>, Vec<bool>) {
    let mut functions = Vec::new();
    let mut fix_targets = Vec::new();
    for i in 0..24u32 {
        let touch_count = if i < 8 { 20 - i } else { i % 5 } as usize;
        let days_since_last_change = if i < 8 { i * 2 } else { 200 + i * 10 };
        let loc = 30 + (i * 7) % 90;
        functions.push(fixture(
            &format!("f{i}.rs"),
            touch_count,
            days_since_last_change,
            loc,
        ));
        fix_targets.push(i < 8);
    }
    (functions, fix_targets)
}

#[test]
fn exposure_default_does_not_trail_trs_reference_by_more_than_one_hit() {
    let (functions, fix_targets) = population();

    let exposure_scores: Vec<f64> = functions
        .iter()
        .map(|f| exposure_score(f).unwrap_or(0.0))
        .collect();
    let trs_scores = trs_score(&functions);

    let exposure_hits = hits_at_10(&functions, &exposure_scores, &fix_targets);
    let trs_hits = hits_at_10(&functions, &trs_scores, &fix_targets);

    assert!(
        exposure_hits + HITS10_MARGIN >= trs_hits,
        "exposure hits@10 ({exposure_hits}) trails the TRS reference ({trs_hits}) by more than the {HITS10_MARGIN}-hit margin"
    );
}
