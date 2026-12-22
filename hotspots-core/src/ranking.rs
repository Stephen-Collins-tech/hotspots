//! Multi-axis hotspot ranking (independence hypothesis).
//!
//! Risk, Coupling, and Ownership axes rank files by different signals with
//! low pairwise correlation (coupling |r|=0.075, ownership |r|=0.104 vs
//! defect risk). Each axis is ranked independently — do not blend them into
//! a composite score.

use crate::snapshot::FunctionSnapshot;
use serde::Serialize;
use std::collections::HashMap;

/// A hotspot ranking axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotspotAxis {
    /// Defect risk, ranked by `activity_risk.unwrap_or(lrs)` (the CLI's
    /// `hotspots_score`).
    Risk,
    /// Co-change coupling, ranked by `directed_coupling`. Files with
    /// `directed_coupling == 0` (or absent) are excluded.
    Coupling,
    /// Ownership churn, ranked by `newcomer_rate`. Files with no commits in
    /// the 90-day newcomer window (`newcomer_rate == None`) are excluded.
    Ownership,
    /// Population-free exposure, ranked by `exposure_score` over a file's own
    /// `touch_count`, `days_since_last_change`, and total function LOC. Entries
    /// missing touch or recency data are excluded.
    Exposure,
}

/// Saturation constant for touch count in `exposure_score`.
const EXPOSURE_T0: f64 = 3.0;
/// Recency half-scale (days) in `exposure_score`.
const EXPOSURE_D0: f64 = 90.0;
/// Saturation constant for lines of code in `exposure_score`.
const EXPOSURE_L0: f64 = 200.0;

/// Exposure score: `t/(t+T0) + 1/(1+d/D0) + l/(l+L0)` with fixed constants,
/// where `t` is touch count, `d` days since last change, and `l` LOC. Depends
/// only on the entry's own fields (no per-repo statistics). Returns `None`
/// when any input is unavailable.
///
/// Orders functions, so `l` is the function's own LOC: touch and recency are
/// file-level, and a file-level `l` would tie every function in a file. File
/// rankings (`rank_by_axis`) use the file's total function LOC instead.
pub fn exposure_score(f: &FunctionSnapshot) -> Option<f64> {
    exposure_with_loc(f, f.metrics.loc as f64)
}

fn exposure_with_loc(f: &FunctionSnapshot, l: f64) -> Option<f64> {
    let t = f.touch_count? as f64;
    let d = f.days_since_last_change? as f64;
    Some(t / (t + EXPOSURE_T0) + 1.0 / (1.0 + d / EXPOSURE_D0) + l / (l + EXPOSURE_L0))
}

/// One ranked entry: a file path and the axis-specific score it was ranked by.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RankedFile {
    pub file: String,
    pub score: f64,
}

/// Rank `entries` by `axis`'s signal field, descending, returning at most
/// `top_n` results — one entry per unique file. Entries lacking a defined
/// value for the axis are excluded rather than sorted to the bottom (see
/// `HotspotAxis` docs). Coupling and Ownership scores are file-level
/// (identical across every function in a file), so deduping is a no-op for
/// them; Risk (`activity_risk`/`lrs`) varies per function, so the max score
/// among a file's functions is used to represent the file. Exposure is scored
/// on the file's size: the summed LOC of its functions, one per `function_id`.
pub fn rank_by_axis(
    entries: &[FunctionSnapshot],
    axis: HotspotAxis,
    top_n: usize,
) -> Vec<RankedFile> {
    let file_loc = total_loc_by_file(entries);
    let mut by_file: HashMap<&str, f64> = HashMap::new();
    for f in entries {
        let Some(score) = axis_score(f, axis, &file_loc) else {
            continue;
        };
        by_file
            .entry(f.file.as_str())
            .and_modify(|best| *best = best.max(score))
            .or_insert(score);
    }

    let mut scored: Vec<RankedFile> = by_file
        .into_iter()
        .map(|(file, score)| RankedFile {
            file: file.to_string(),
            score,
        })
        .collect();

    scored.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| a.file.cmp(&b.file))
    });
    scored.truncate(top_n);
    scored
}

/// Summed function LOC per file. Anonymous functions in a file share a
/// `function_id`; each ID counts once (last wins, as in stored snapshots) so
/// nested callbacks don't inflate size.
fn total_loc_by_file(entries: &[FunctionSnapshot]) -> HashMap<&str, f64> {
    let by_id: HashMap<&str, &FunctionSnapshot> = entries
        .iter()
        .map(|f| (f.function_id.as_str(), f))
        .collect();
    let mut file_loc = HashMap::new();
    for f in by_id.values() {
        *file_loc.entry(f.file.as_str()).or_insert(0.0) += f.metrics.loc as f64;
    }
    file_loc
}

fn axis_score(
    f: &FunctionSnapshot,
    axis: HotspotAxis,
    file_loc: &HashMap<&str, f64>,
) -> Option<f64> {
    match axis {
        HotspotAxis::Risk => Some(f.activity_risk.unwrap_or(f.lrs)),
        HotspotAxis::Coupling => f.directed_coupling.filter(|&dc| dc != 0.0),
        HotspotAxis::Ownership => f.newcomer_rate,
        HotspotAxis::Exposure => exposure_with_loc(f, *file_loc.get(f.file.as_str())?),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::language::Language;
    use crate::report::MetricsReport;
    use crate::risk::RiskBand;

    fn fixture(file: &str) -> FunctionSnapshot {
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
                loc: 1,
                missing_docstring: false,
            },
            lrs: 0.0,
            band: RiskBand::Low,
            suppression_reason: None,
            churn: None,
            touch_count: None,
            days_since_last_change: None,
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

    #[test]
    fn multi_axis_risk_ordering() {
        let mut entries = vec![
            fixture("a.rs"),
            fixture("b.rs"),
            fixture("c.rs"),
            fixture("d.rs"),
            fixture("e.rs"),
        ];
        entries[0].activity_risk = Some(3.0);
        entries[1].activity_risk = Some(1.0);
        entries[2].activity_risk = Some(5.0);
        entries[3].activity_risk = Some(2.0);
        entries[4].activity_risk = Some(4.0);

        let ranked = rank_by_axis(&entries, HotspotAxis::Risk, 10);
        let files: Vec<&str> = ranked.iter().map(|r| r.file.as_str()).collect();
        assert_eq!(files, vec!["c.rs", "e.rs", "a.rs", "d.rs", "b.rs"]);
    }

    #[test]
    fn multi_axis_coupling_excludes_zeros() {
        let mut entries = vec![fixture("a.rs"), fixture("b.rs"), fixture("c.rs")];
        entries[0].directed_coupling = Some(0.0);
        entries[1].directed_coupling = Some(2.5);
        entries[2].directed_coupling = None;

        let ranked = rank_by_axis(&entries, HotspotAxis::Coupling, 10);
        let files: Vec<&str> = ranked.iter().map(|r| r.file.as_str()).collect();
        assert_eq!(files, vec!["b.rs"]);
    }

    #[test]
    fn multi_axis_ownership_excludes_no_window_data() {
        let mut entries = vec![fixture("a.rs"), fixture("b.rs"), fixture("c.rs")];
        entries[0].newcomer_rate = Some(0.5);
        entries[1].newcomer_rate = None;
        entries[2].newcomer_rate = Some(0.0); // real window data, zero newcomers — must be included

        let ranked = rank_by_axis(&entries, HotspotAxis::Ownership, 10);
        let files: Vec<&str> = ranked.iter().map(|r| r.file.as_str()).collect();
        assert_eq!(files, vec!["a.rs", "c.rs"]);
    }

    #[test]
    fn exposure_score_none_when_inputs_missing_some_otherwise() {
        let mut f = fixture("a.rs");
        assert_eq!(exposure_score(&f), None);
        f.touch_count = Some(3);
        assert_eq!(exposure_score(&f), None);
        f.days_since_last_change = Some(90);
        f.metrics.loc = 200;
        // 3/6 + 1/2 + 200/400
        let score = exposure_score(&f).unwrap();
        assert!((score - 1.5).abs() < 1e-12);
    }

    #[test]
    fn exposure_ranking_dedupes_by_max_per_file() {
        let mut entries = vec![
            fixture("a.rs"),
            fixture("a.rs"),
            fixture("b.rs"),
            fixture("c.rs"),
        ];
        for (e, (t, d)) in entries
            .iter_mut()
            .zip([(1, 300), (20, 1), (5, 30), (0, 500)])
        {
            e.touch_count = Some(t);
            e.days_since_last_change = Some(d);
        }
        entries[3].touch_count = None; // c.rs excluded
        let ranked = rank_by_axis(&entries, HotspotAxis::Exposure, 10);
        let files: Vec<&str> = ranked.iter().map(|r| r.file.as_str()).collect();
        assert_eq!(files, vec!["a.rs", "b.rs"]);
        // a.rs's two entries share a function_id, so it is scored on 1 LOC
        assert_eq!(
            ranked[0].score,
            exposure_with_loc(&entries[1], 1.0).unwrap()
        );
    }

    #[test]
    fn exposure_ranks_files_by_total_function_loc() {
        // many.rs: 10 functions of 60 lines; single.rs: one of 200 lines.
        let mut entries: Vec<FunctionSnapshot> = (0..10).map(|_| fixture("many.rs")).collect();
        entries.push(fixture("single.rs"));
        for (i, e) in entries.iter_mut().enumerate() {
            e.function_id = format!("{}::f{i}", e.file);
            e.touch_count = Some(3);
            e.days_since_last_change = Some(90);
            e.metrics.loc = 60;
        }
        entries[10].metrics.loc = 200;

        let ranked = rank_by_axis(&entries, HotspotAxis::Exposure, 10);
        assert_eq!(ranked[0].file, "many.rs");
        // 3/6 + 1/2 + 600/800
        assert!((ranked[0].score - 1.75).abs() < 1e-12);
        // Function ordering still uses each function's own LOC.
        assert!(exposure_score(&entries[10]) > exposure_score(&entries[0]));
    }

    #[test]
    fn exposure_score_batch_equals_solo() {
        let mut target = fixture("t.rs");
        target.touch_count = Some(7);
        target.days_since_last_change = Some(12);
        target.metrics.loc = 340;
        let solo = exposure_score(&target);
        let mut batch: Vec<FunctionSnapshot> = (0..10u32)
            .map(|i| {
                let mut f = fixture(&format!("o{i}.rs"));
                f.touch_count = Some(i as usize * 13);
                f.days_since_last_change = Some(i * 41);
                f.metrics.loc = (i + 1) * 77;
                f
            })
            .collect();
        batch.push(target.clone());
        assert_eq!(exposure_score(batch.last().unwrap()), solo);
        let ranked = rank_by_axis(&batch, HotspotAxis::Exposure, 100);
        let in_batch = ranked.iter().find(|r| r.file == "t.rs").unwrap();
        assert_eq!(Some(in_batch.score), solo);
    }

    #[test]
    fn multi_axis_top_n_respected() {
        let mut entries: Vec<FunctionSnapshot> = (0..20)
            .map(|i| {
                let mut f = fixture(&format!("f{i}.rs"));
                f.activity_risk = Some(i as f64);
                f
            })
            .collect();
        entries.shuffle_deterministic();

        let ranked = rank_by_axis(&entries, HotspotAxis::Risk, 5);
        assert_eq!(ranked.len(), 5);
    }

    /// Deterministic in-place "shuffle" (reverse) so the top-n test doesn't
    /// depend on input already being sorted.
    trait ShuffleDeterministic {
        fn shuffle_deterministic(&mut self);
    }
    impl<T> ShuffleDeterministic for Vec<T> {
        fn shuffle_deterministic(&mut self) {
            self.reverse();
        }
    }
}
