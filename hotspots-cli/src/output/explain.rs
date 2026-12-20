use hotspots_core::aggregates::FileRiskView;
use hotspots_core::snapshot::FunctionSnapshot;
use std::collections::HashMap;

/// Order files by the highest `activity_risk` among their functions (ties by path).
///
/// Returns `None` when no function carries change history (`HOTSPOTS_SKIP_TOUCH_METRICS`, or no git
/// history); the caller then keeps the incoming `file_risk_score` order.
fn order_by_activity<'a>(
    file_risk: &'a [FileRiskView],
    functions: &[FunctionSnapshot],
) -> Option<Vec<(&'a FileRiskView, f64)>> {
    if functions.iter().all(|f| f.touch_count.is_none()) {
        return None;
    }
    let mut highest: HashMap<&str, f64> = HashMap::new();
    for func in functions {
        let score = func.activity_risk.unwrap_or(func.lrs);
        let entry = highest.entry(func.file.as_str()).or_insert(score);
        *entry = entry.max(score);
    }
    let mut ordered: Vec<(&FileRiskView, f64)> = file_risk
        .iter()
        .map(|v| (v, highest.get(v.file.as_str()).copied().unwrap_or(0.0)))
        .collect();
    ordered.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.file.cmp(&b.0.file)));
    Some(ordered)
}

/// Print ranked file risk table.
pub(crate) fn print_file_risk_output(
    file_risk: &[FileRiskView],
    functions: &[FunctionSnapshot],
    top: Option<usize>,
) -> anyhow::Result<()> {
    if file_risk.is_empty() {
        println!("No files to display.");
        return Ok(());
    }

    let total = file_risk.len();
    let display_count = top.map(|n| n.min(total)).unwrap_or(total);
    let (rows, ordered_by): (Vec<(&FileRiskView, Option<f64>)>, &str) =
        match order_by_activity(file_risk, functions) {
            Some(ordered) => (
                ordered.into_iter().map(|(v, a)| (v, Some(a))).collect(),
                "Activity Risk",
            ),
            None => (
                file_risk.iter().map(|v| (v, None)).collect(),
                "Risk Score (no change history)",
            ),
        };
    let title = if display_count < total {
        format!("Top {} Files by {}", display_count, ordered_by)
    } else {
        format!("All Files by {}", ordered_by)
    };

    println!("{}", title);
    println!("{}", "=".repeat(80));
    println!();

    for (i, (view, activity)) in rows.iter().take(display_count).enumerate() {
        println!("#{} {}", i + 1, view.file);
        println!(
            "   Functions: {} | LOC: {} | Max CC: {} | Avg CC: {:.1}",
            view.function_count, view.loc, view.max_cc, view.avg_cc
        );
        if let Some(activity) = activity {
            println!("   Activity Risk: {:.2}", activity);
        }
        println!("   Risk Score: {:.2}", view.file_risk_score);
        if view.critical_count > 0 {
            println!("   Critical functions: {}", view.critical_count);
        }
        println!();
    }

    println!("{}", "-".repeat(80));
    println!("Showing {}/{} files", display_count, total);

    Ok(())
}

/// Print human-readable risk explanations for top functions.
pub(crate) fn print_explain_output(
    snapshot: &hotspots_core::snapshot::Snapshot,
    total_count: usize,
    color: bool,
) -> anyhow::Result<()> {
    use hotspots_core::risk::RiskBand;
    use owo_colors::OwoColorize;

    let funcs = &snapshot.functions;
    if funcs.is_empty() {
        println!("No functions to display.");
        return Ok(());
    }

    let show_all = funcs.len() >= total_count;
    let score_label = if funcs.iter().any(|f| f.activity_risk.is_some()) {
        "activity risk"
    } else {
        "LRS"
    };
    println!("Ranked by {score_label}");
    println!();

    let critical: Vec<_> = funcs
        .iter()
        .filter(|f| f.band == RiskBand::Critical)
        .collect();
    let high: Vec<_> = funcs.iter().filter(|f| f.band == RiskBand::High).collect();
    let lower: Vec<_> = funcs
        .iter()
        .filter(|f| matches!(f.band, RiskBand::Moderate | RiskBand::Low))
        .collect();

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

    // Compute file:line column width across all visible rows.
    let visible_iter: Box<dyn Iterator<Item = &&hotspots_core::snapshot::FunctionSnapshot>> =
        if show_all {
            Box::new(critical.iter().chain(high.iter()).chain(lower.iter()))
        } else {
            Box::new(critical.iter().chain(high.iter()))
        };
    let col_width = visible_iter
        .map(|f| format!("{}:{}", rel_path(&f.file), f.line).len())
        .max()
        .unwrap_or(30)
        .min(55);

    let paint = |s: &str, paint_fn: &dyn Fn(&str) -> String| -> String {
        if color {
            paint_fn(s)
        } else {
            s.to_string()
        }
    };
    let red = |s: &str| s.red().bold().to_string();
    let yellow = |s: &str| s.yellow().bold().to_string();
    let green = |s: &str| s.green().to_string();

    let print_section = |header: &str,
                         rows: &[&hotspots_core::snapshot::FunctionSnapshot],
                         col_w: usize,
                         painter: &dyn Fn(&str) -> String| {
        if rows.is_empty() {
            return;
        }
        println!("{} ({})", paint(header, painter), rows.len());
        for f in rows {
            let score = f.activity_risk.unwrap_or(f.lrs);
            let name = hotspots_core::function_id::short_name(&f.function_id);
            let loc = format!("{}:{}", rel_path(&f.file), f.line);
            println!("  {:.2}  {:<col_w$}  {}", score, loc, name, col_w = col_w);
            if let Some(exp) = &f.explanation {
                println!("         \u{2726} {}", exp);
            }
        }
        println!();
    };

    print_section("CRITICAL", &critical, col_width, &red);
    print_saturation_note(&critical);
    print_section("HIGH", &high, col_width, &yellow);
    if show_all {
        print_section("MEDIUM / LOW", &lower, col_width, &green);
    }

    println!("{}", "─".repeat(60));
    if show_all {
        println!("{} functions total", funcs.len());
    } else {
        let shown = critical.len() + high.len();
        let hidden = lower.len();
        println!("{} functions shown ({} medium/low omitted)", shown, hidden);
        println!("Use --top 0 --explain to show all  ·  --top N for a different limit  ·  --format json for full output");
    }

    if !funcs.iter().any(|f| f.explanation.is_some()) {
        println!("No risk explanations: no function reached the CRITICAL/HIGH band that qualifies for one.");
    }

    Ok(())
}

/// Prints the score-saturation note (if any) for a tightly clustered
/// CRITICAL tier, followed by a blank line.
fn print_saturation_note(critical: &[&hotspots_core::snapshot::FunctionSnapshot]) {
    if critical.is_empty() {
        return;
    }
    let scores: Vec<f64> = critical
        .iter()
        .map(|f| f.activity_risk.unwrap_or(f.lrs))
        .collect();
    if let Some(note) = hotspots_core::report::score_saturation_note(&scores) {
        println!("{note}");
        println!();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(file: &str) -> FileRiskView {
        FileRiskView {
            file: file.to_string(),
            function_count: 1,
            loc: 10,
            max_cc: 1,
            avg_cc: 1.0,
            critical_count: 0,
            file_risk_score: 1.0,
        }
    }

    fn func(file: &str, activity: Option<f64>, touches: Option<usize>) -> FunctionSnapshot {
        let mut f: FunctionSnapshot = serde_json::from_value(serde_json::json!({
            "function_id": format!("{file}::f"),
            "file": file,
            "line": 1,
            "language": "Rust",
            "metrics": {"cc": 1, "nd": 0, "fo": 0, "ns": 0, "loc": 10, "missing_docstring": false},
            "lrs": 2.0,
            "band": "low"
        }))
        .expect("minimal function snapshot");
        f.activity_risk = activity;
        f.touch_count = touches;
        f
    }

    fn names(ordered: &[(&FileRiskView, f64)]) -> Vec<String> {
        ordered.iter().map(|(v, _)| v.file.clone()).collect()
    }

    #[test]
    fn orders_by_highest_function_then_path() {
        let views = [view("c"), view("b"), view("a")];
        let funcs = [
            func("a", Some(1.0), Some(1)),
            func("a", Some(5.0), Some(1)),
            func("b", Some(3.0), Some(0)),
            func("c", Some(3.0), Some(2)),
        ];
        let ordered = order_by_activity(&views, &funcs).expect("history present");
        assert_eq!(names(&ordered), ["a", "b", "c"]);
        assert_eq!(ordered[0].1, 5.0);
    }

    #[test]
    fn missing_activity_risk_falls_back_to_lrs() {
        let views = [view("a"), view("b")];
        let funcs = [func("a", Some(1.0), Some(1)), func("b", None, Some(1))];
        let ordered = order_by_activity(&views, &funcs).expect("history present");
        assert_eq!(names(&ordered), ["b", "a"]);
    }

    #[test]
    fn no_history_keeps_incoming_order() {
        let views = [view("b"), view("a")];
        let funcs = [func("a", Some(9.0), None), func("b", Some(1.0), None)];
        assert!(order_by_activity(&views, &funcs).is_none());
    }
}
