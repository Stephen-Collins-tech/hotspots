# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [7.0.2] - 2026-12-24

### Bug Fixes
- Repair installer updates and npm reinstall hint (#437)


### Documentation
- Label download badges by registry (#436)
- Explain how to update (#438)

## [7.0.1] - 2026-12-24

### Bug Fixes
- Show README on npm and restore download badges (#435)


### Documentation
- Explain what the combined ranking adds (#434)

## [7.0.0] - 2026-12-22

### Features
- Reduce hotspots to a git-based file ranker (#431)

## [6.1.0] - 2026-12-22

### Bug Fixes
- Document exit code 4 in --help-agent output (#388)
- Rank files by total function LOC in exposure ranking (#430)


### Documentation
- Drop agent-judgment framing from ownership/examples docs (#429)


### Features
- Store per-user state in platform dirs, add HOTSPOTS_HOME (#407)

## [6.0.0] - 2026-12-20

### Bug Fixes
- Drop --min-lrs from Action's diff --auto-analyze fallback (#426)
- Sort functions by score before the suppression gate check (#427)


### Features
- Default to exposure ranking, deprecate activity_risk as sort key (#424)
- Remove hotspots train subcommand (#428)

## [5.4.0] - 2026-12-16

### Bug Fixes
- Normalize --files paths before coordinate ownership lookup (#409)
- Clarify text output hints, ranking label, explain note (#422)


### Documentation
- Caveat that the top-decile flag and trained models largely track file size


### Features
- Order file view by highest function activity risk (#408)
- Add exposure ranking axis via analyze --rank exposure (#423)

## [5.3.3] - 2026-12-09

### Bug Fixes
- Update serde_json to patch two security advisories (#405)
- Skip extremely nested Java, C#, C, C++ and Python files (#403)
- Stop long operator and else-if chains overflowing the stack (#404)

## [5.3.2] - 2026-12-07

### Bug Fixes
- Skip Python files indented past the parser's column limit (#402)

## [5.3.0] - 2026-12-04

### Bug Fixes
- Bump cross-spawn to patch CVE-2026-137199 (#398)
- Disambiguate eval vs training base-rate labels (#384) (#395)
- Re-analyze when cached diff snapshot scope is insufficient (#396)
- Notify and allow opt-out for .gitignore mutation (#399)
- Collapse per-file generated-code skip warnings to one line (#400)


### Features
- Add score saturation note to analyze/diff text output (#397)

## [5.2.0] - 2026-12-01

### Features
- Hint when a repo is eligible to train a ranker (#389)

## [5.1.1] - 2026-11-30

### Performance
- Fix version drift, dedupe repo-root/HEAD git spawns (#390)

## [5.1.0] - 2026-11-30

### Features
- Add @hotspots/mcp-server package (#294)

## [5.0.2] - 2026-11-27

### Bug Fixes
- Split diff --policy exit code for tool errors vs violations (#387)

## [5.0.1] - 2026-11-26

### Bug Fixes
- Drop removed --mode flag from CI and docs (#382)
- Update cookie and url to patch RUSTSEC-2026-0594 and RUSTSEC-2026-0592 (#385)


### Documentation
- Add missing --source-url, --axes, --label-before flags to REFERENCE.md (#377)

## [5.0.0] - 2026-11-21

### Documentation
- Surface hotspots agent in README's common commands (#378)

## [4.0.0] - 2026-11-20

### Bug Fixes
- Remove analyze --mode delta and analyze --policy (#375)


### Documentation
- Dogfood hotspots on its own diffs before calling a change done (#367)


### Features
- Add hotspots agent command (#376)

## [3.8.4] - 2026-11-20

### Bug Fixes
- Delta commit metadata reports the actual base, not head's immediate parent (#369) (#374)

## [3.8.3] - 2026-11-20

### Bug Fixes
- Exclude deleted functions from diff's --top N ranking (#372)
- Deprecate analyze --mode delta in favor of diff (#370) (#373)

## [3.8.2] - 2026-11-18

### Bug Fixes
- Stop spurious worktree-removal warnings, auto-gitignore .hotspots/ (5/5, #359) (#365)


### Features
- Diff auto-detects base ref when omitted (#362)
- Scope --auto-analyze to the diff's changed files (opt-in) (#363)
- Diff shows full file:line/function, disambiguates anonymous fns, adds --explain (#364)

## [3.8.1] - 2026-11-17

### Bug Fixes
- Fail loudly when --policy can't be evaluated (1/5, #359) (#361)


### Documentation
- Link signal_confidence to public research page (#358)

## [3.8.0] - 2026-11-15

### Documentation
- Link hotspots-public-research as the evidence behind scoring (#355)
- Link hotspots-public-research from the docs homepage (#356)


### Features
- Add signal_confidence to snapshot summary (#357)

## [3.7.0] - 2026-11-12

### Documentation
- Document the diff-relative top-decile file risk flag (#354)


### Features
- Add diff-relative top-decile file risk flag to hotspots diff (#353)

## [3.6.2] - 2026-11-10

### Bug Fixes
- Bump rusqlite to 0.41 for RUSTSEC-2026-0459 (#352)


### Documentation
- Add npm download stats badge to README (#351)

## [3.6.0] - 2026-11-08

### Features
- Surface docs.hotspots.dev/quickstart in README, --help, first run (#349)

## [3.5.0] - 2026-11-08

### Bug Fixes
- Skip Qt translation .ts files instead of failing to parse them as TypeScript (#344)


### Features
- Parse most Flow-annotated JavaScript (TypeScript retry plus same-length rewrites) (#345)

## [3.4.1] - 2026-11-08

### Bug Fixes
- Two shapes that left an unreachable node and dropped the function (C, C++, Java, C#) (#343)

## [3.4.0] - 2026-11-07

### Bug Fixes
- Skip very deeply nested Rust, TS/JS and Go files instead of overflowing the stack (#341)


### Documentation
- Replace the 'not validated' caveat with the checked result (#340)


### Features
- Route .h files by code, not by words in comments (#342)

## [3.3.4] - 2026-11-07

### Bug Fixes
- Walk the syntax tree iteratively when discovering functions (#339)

## [3.3.3] - 2026-11-06

### Bug Fixes
- Don't count else-if chains as extra nesting depth (#338)

## [3.3.2] - 2026-11-06

### Bug Fixes
- Split function ids at the first :: not the last (#337)

## [3.3.1] - 2026-11-06

### Bug Fixes
- Exclude C/C++ test files by default (#336)

## [3.3.0] - 2026-11-05

### Features
- Report source files left out because their language is unsupported (#334)
- Add C++ support (.cpp .cc .cxx .hpp .hxx .hh) (#335)

## [3.2.0] - 2026-11-05

### Features
- Add PHP language support (#332)

## [3.1.0] - 2026-11-04

### Bug Fixes
- If/else with every branch returning or raising no longer skips the function (#326)
- Read the delta envelope; always show the risk ranking in the PR comment (#327)


### Documentation
- Link evidence pages in hotspots-public-research (#324)
- Document --html-output, link evidence pages, point feature requests at Issues (#329)


### Features
- --html-output writes the HTML report from the same analysis (#325)
- Phase labels, elapsed time and ETA in non-TTY progress (#328)


### Performance
- Index functions by (commit, file) so the churn update stops scanning (#330)

## [3.0.0] - 2026-11-03

### Features
- Simplify to the evidence-backed surface (fixed-scale activity risk, schema 6) (#323)

## [2.6.3] - 2026-11-01

### Bug Fixes
- Skip generated files and cap source size to stop runaway analysis (#318)
- Share one source string per file and remove per-function O(file) work (#320)

## [2.6.2] - 2026-10-31

### Bug Fixes
- Allow 3s for the ping so real requests succeed (#317)

## [2.6.0] - 2026-10-31

### Bug Fixes
- Bump zip to 9.0.5 for CVE-2026-115905 (#312)
- Skip control flow in dead code instead of panicking (#314)
- Retry failed pings after an hour, bound the request, show status (#315)


### Features
- Add opt-in anonymous telemetry (#311)

## [2.5.0] - 2026-10-28

### Documentation
- Remove private research references from comments and docs (#298)
- Scrub private refs from runtime text, tests, CONTRIBUTING; add CLAUDE.md rule (#299)


### Features
- Add --format llm-context bounded risk projection (REQ-005) (#308)

## [2.4.0] - 2026-10-25

### Features
- Fix churn window and add opt-in --blend-churn ranking (#295)

## [2.2.1] - 2026-10-23

### Bug Fixes
- Correct action policy input semantics and scope PR comments by path (#278)
- Convert Go CFG builder to iterative work-stack walk (#281)
- Convert Java CFG builder to iterative work-stack walk (#284)
- Convert Python CFG builder to iterative work-stack walk (#285)
- Convert C CFG builder to iterative work-stack walk (#286)
- Make perf regression gate require reproduction across two runs (#289)
- Convert C# CFG builder to iterative work-stack walk (#287)
- Drop --execute from release dry-run step (#290)


### Documentation
- Trim CLAUDE.md and drop private-repo references (#246)
- Mark warning-threshold cutoffs as unvalidated heuristics (#280)
- Flag TASKS.md with blocked scoring.rs follow-up, pointing to research plan (#279)
- Require iterative CFG builders for new languages (#283)


### Features
- Add --timing-report per-phase analyze timing (#268)
- Add perf macro-benchmark + CI regression gate (parts 3-4 of #267) (#277)


### Performance
- Avoid re-parsing files once per function (#282)

## [2.2.0] - 2026-10-18

### Documentation
- Drop stale Centrality axis from schema table (#265)


### Features
- Add Astro (.astro) language support (#276)

## [2.1.0] - 2026-10-17

### Bug Fixes
- Detect C++ content in .h files and skip with a warning (#262)
- Convert JS/TS CFG builder to iterative work-stack walk (#263)


### Features
- Add missing_docstring detection signal (#260)

## [2.0.1] - 2026-10-13

### Documentation
- Update file_risk_score validation to 's n=234 result (#257)

## [2.0.0] - 2026-10-12

### Bug Fixes
- Drop duplicate top-level commit from delta envelope
- Update integration test for delta envelope shape (phase 4)


### Documentation
- Document hotspots coordinate command (#239)
- Changelog entry for 2.0 Phase 2 field removals
- Fix stale DELTA_SCHEMA_VERSION reference in config.rs
- Hedge file_risk_score for within-diff triage only ()
- Fix post-2.0 drift in REFERENCE/USAGE/ARCHITECTURE/RISK_STABILITY
- Dedupe LRS formula and coordinate rationale restatements


### Features
- Convert Rust CFG builder to iterative work-stack walk (#245)
- Merge Snapshot/AgentSnapshotOutput into one 2.0 envelope (#248)
- Remove dead RiskFactors/CallGraphMetrics fields, module instability
- Gate patterns[] behind --explain-patterns, rename touch_count_30d
- Remove neighbor_churn score + jaccard_label_stability field
- Fold coordinate into 2.0 master-schema envelope
- Remove within_set/hidden_dependencies from coordinate
- Fold diff/delta into 2.0 master-schema envelope
- Fold --axes JSON output into 2.0 envelope
- Wrap bare analyze JSON output in 2.0 envelope

## [1.42.1] - 2026-10-10

### Bug Fixes
- Remove depth_score from live composite score (#217)
- Drop convention_bug_fix_count from trained ranker (#182) (#218)
- Correct 7 cyclomatic-complexity/fan-out/diff bugs found by dogfooding (#232)
- 4 utility-command bugs found by dogfooding (prune/compact/snapshot/trends) (#233)
- Remove unvalidated Centrality axis (closes #215) (#235)
- Recalibrate module_risk cutoffs per , doc unvalidated thresholds
- Drop dead file_churn field, add file_risk_score percentile note


### Documentation
- Clean up docs.hotspots.dev site for accuracy and completeness
- Align site design with hotspots.dev, replace marketing hero with docs home
- Match hotspots.dev's lowercase wordmark exactly
- Match hotspots.dev font stack
- Set prose in Merriweather to match hotspots.dev
- Threshold note + runlog convention (#219)

## [1.42.0] - 2026-09-28

### Features
- Add fn_changed_lines, hedge pr_risk_score ()
- Size_band display + fix cross-worktree delta-matching bug

## [1.41.0] - 2026-09-27

### Documentation
- Update REFERENCE.md/audit doc for R1/A1 (fan_in/scc removed, 365d touch window)


### Features
- Align scoring with confirmed research


### Performance
- Resolve stale-file last-touch with one git walk, not one per 500 files (#203)

## [1.40.0] - 2026-09-18

### Features
- Add PR-wide risk score to diff aggregates (#201)
- Downgrade coordinate recommendation for all-concentrated ownership (#200)

## [1.39.1] - 2026-09-18

### Bug Fixes
- Bump publish-npm to Node 24 for npm@latest compat (#198)

## [1.39.0] - 2026-09-18

### Features
- Coordinate knowledge_mode + --diff/--staged input modes (#195)

## [1.38.0] - 2026-09-15

### Bug Fixes
- Relativize CSV paths and label missing axis data as n/a


### Documentation
- Correct stale STATUS/TASKS, document --touch-mode/estimate
- Document --format csv/xlsx in REFERENCE.md


### Features
- Add hotspots analyze --format csv for triage spreadsheets
- Split coupling into its own CSV, add top_function column
- Add --format xlsx, revert csv to single-file/single-table
- Add `hotspots coordinate` v1 minimal subcommand (#192)

## [1.37.0] - 2026-09-08

### Features
- Add hotspots estimate pre-flight runtime projection

## [1.36.0] - 2026-09-06

### Bug Fixes
- Give rayon worker threads a larger stack to prevent overflow on deep CFG builds
- Sort rename-hint candidates for deterministic matching
- Add cold_start_gini_dead_zone to HotspotsConfig::default


### Documentation
- Add risk score stability and predictability doc
- Add plain-language summary to stability doc
- Audit cumulative features for ratchet risk
- Classify percentile/driver/quadrant as label-relative
- Queue  multi-axis report brief for implementation


### Features
- Add formula_version to snapshot AnalysisInfo (#176)
- Add schema_version field to HotspotsConfig (#175)
- Add hotspots analyze --axes multi-axis report ()
- Add JSON output support for analyze --axes
- Add Centrality as a 4th --axes ranking section
- Add dead zone to cold-start Gini routing threshold
- Smooth suppression gate verdict across runs

## [1.35.5] - 2026-09-02

### Bug Fixes
- Bound Rust CFG builder recursion depth (#161)

## [1.35.4] - 2026-08-30

### Bug Fixes
- Gate burst_score git log walk behind skip-touch-metrics (#158)

## [1.35.3] - 2026-08-28

### Bug Fixes
- Sandbox git_at from inherited GIT_DIR in prune tests (#153)
- Build Java CFG edges for ternaries, &&/||, lambdas (#152)
- Model each Python match case as its own CFG branch (#154)
- Walk Go statement_list bodies and route break/continue (#155)

## [1.35.2] - 2026-08-28

### Bug Fixes
- Warn loudly when policy evaluation is silently skipped (#147)
- Include tags and remotes as reachable refs in prune (#148)
- Consult rename_hint in critical-introduction policy (#149)
- Reject jointly-zero weights in config validation (#150)
- Track whether config set exclude for config show label (#151)

## [1.35.1] - 2026-08-26

### Bug Fixes
- Catch swc lexer panics per-file instead of crashing (#136)
- Suppression comments were no-op outside TS/JS (#137)

## [1.35.0] - 2026-08-24

### Features
- Add hotspots upgrade command (#134)

## [1.34.1] - 2026-08-19

### Bug Fixes
- Bound C parser with a timeout to avoid GLR hangs (#129)
- Cap directed coupling git log walk at 2 years (#131)

## [1.34.0] - 2026-08-02

### Features
- Low-label-density gate for cold-start routing (#128)

## [1.33.2] - 2026-07-26

### Bug Fixes
- Remove burst_score from live activity-risk score (#126)

## [1.33.1] - 2026-07-19

### Performance
- Fold burst_score into history_signals shared git-log walk (#125)

## [1.33.0] - 2026-07-15

### Features
- Gini-gated cold-start routing

## [1.32.0] - 2026-07-15

### Features
- Cold-start history signals prerequisite

## [1.31.0] - 2026-07-14

### Features
- Burst-score term in activity-risk formula (#120)

## [1.30.0] - 2026-07-09

### Features
- --explain flag with deterministic phrase-table explanation layer (#115)

## [1.29.0] - 2026-07-09

### Features
- Regime-based model class auto-selection (Q3 screener) (#114)

## [1.28.0] - 2026-07-07

### Bug Fixes
- Bump crossbeam-epoch 0.9.18 -> 0.9.20 (RUSTSEC-2026-0204)


### Documentation
- Fix circular example reason string in REFERENCE.md
- Attribute example reason to @stephenc222
- Policy severity downgrade workflow in USAGE.md


### Features
- Per-repo policy severity config + fix git() ignoring GIT_DIR-inherited cwd

## [1.27.0] - 2026-07-02

### Bug Fixes
- Add --label-before to hotspots train to bound the label window


### Documentation
- Add benchmark release checklist; fix flaky pre-commit test skip
- Restructure RESULTS.md — latest block + history summary table

## [1.26.0] - 2026-06-28

### Bug Fixes
- Sliding-window ETA replaces cumulative average in train progress
- Clippy — remove unnecessary cast, use saturating_sub


### Documentation
- Add npm and pip install channels to README (#107)
- Compress 55 docs into 5 pages (#108)
- Add requirements specs for next release (REQ-001 through REQ-004)
- Correct REQ-002 — convention_bug_fix_count field does not yet exist on FunctionSnapshot
- Update train UX, v5 model features, and setup instructions


### Features
- REQ-002 — add convention_bug_fix_count as 10th ranker feature (model_version 5)
- Train progress — per-tree ETA, estimate+prompt, --yes/-y, --quiet/-q, elapsed

## [1.25.3] - 2026-06-19

### Bug Fixes
- Use subshells for npm publish to isolate working dirs
- Scope wrapper npm package to @stephencollinstech/hotspots (#106)

## [1.25.2] - 2026-06-19

### Bug Fixes
- Use ./ prefix for npm publish local paths (#105)

## [1.25.1] - 2026-06-19

### Features
- Add npm and PyPI distribution channels (#104)

## [1.25.0] - 2026-06-17

### Bug Fixes
- Python try/except/finally CFG when all branches return (#99)
- Name TS/TSX functions from their assigned variable (#102)


### Documentation
- Revamp core pages for clarity and add C language support (#92)
- Remove duplication, fix stale content, trim boilerplate (#93)
- Update README for C/C# languages, GitHub Action, SARIF, init hooks (#94)
- Add scoring methodology and changelog pages (#96)
- Document --screen flag and TS/TSX function naming (#103)


### Features
- Add hotspots init --ci with GitHub Actions workflow (#101)
- Add hotspots train --screen pre-flight repo screener () (#91)

## [1.24.0] - 2026-06-07

### Documentation
- Document --skip-gate, color output, and installer update check (#90)


### Features
- Add version check and update prompt to installer (#74)
- Color-coded terminal output (red/yellow/green by band) (#82)
- Add suppression gate to detect activity ranker failure (#78)
- Hotspots train --eval with P@K output (#84)

## [1.23.3] - 2026-06-07

### Bug Fixes
- Lazy join_node in C if/else prevents orphan CFG nodes (#89)

## [1.23.2] - 2026-06-07

### Features
- Add C/C++ vendored dirs to default excludes (#88)

## [1.23.1] - 2026-06-06

### Features
- Add C language support (tree-sitter-c) (#86)

## [1.23.0] - 2026-06-06

### Features
- Directed coupling signal () (#85)

## [1.22.0] - 2026-06-04

### Features
- Actionable band-grouped output with color (#83)

## [1.21.1] - 2026-06-02

### Documentation
- Add codebase guide (#77)


### Features
- Hotspots train — RandomForest ranker from fix-commit history (v3) (#79)

## [1.20.1] - 2026-05-24

### Features
- Compact default analyze output, grouped by file, top 10 (#75)

## [1.20.0] - 2026-05-24

### Bug Fixes
- Use relative path in csharp-switches golden file


### Features
- Add C# language support (.cs files) (#71)

## [1.18.0] - 2026-05-20

### Features
- Implement compact levels 1 and 2 with --dry-run (#69)

## [1.17.0] - 2026-05-20

### Features
- Add subsystem field to FunctionSnapshot for monorepo signal isolation
- Add model risk map mode

## [1.16.1] - 2026-05-01

### Bug Fixes
- Always merge default excludes with user config; bound --top N memory with heap (#66)

## [1.16.0] - 2026-05-01

### Features
- Make hybrid touch mode the default for all repo sizes (#65)

## [1.15.1] - 2026-04-24

### Bug Fixes
- Prevent OOM on large monorepos (expo/expo: 107 MB peak RSS) (#63)

## [1.15.0] - 2026-04-20

### Bug Fixes
- Reduce peak RSS via index-based CallGraph, enum types, and hybrid touch mode (#62)

## [1.14.0] - 2026-04-17

### Bug Fixes
- Resolve clippy lint errors from Rust 1.95 stable (#60)


### Features
- Warn on cold cache miss + per-item progress for touch metrics (#59)

## [1.13.0] - 2026-04-12

### Performance
- Large repo OOM — SQLite snapshot store, streaming JSON, call graph tuning (#58)

## [1.12.0] - 2026-03-31

### Bug Fixes
- Unique worktree paths and exit 2 on auto-analyze failure (#57)


### Features
- Implement --auto-analyze for hotspots diff (#56)

## [1.11.1] - 2026-03-27

### Features
- Add hotspots CI workflow and action diff support (#50)

## [1.11.0] - 2026-03-26

### Documentation
- Document SARIF format and hotspots init --hooks (#48)


### Features
- Add hotspots diff <base> <head> command (#49)

## [1.10.0] - 2026-03-24

### Features
- SARIF output format and init --hooks command (#47)

## [1.9.0] - 2026-03-22

### Bug Fixes
- Correct binary download URL, Windows zip, and latest version resolution (#44)


### Documentation
- Add quadrant and activity risk documentation


### Features
- Add Vue SFC (.vue) language support (#46)

## [1.8.1] - 2026-03-15

### Performance
- Parallelize per-function touch cache misses with rayon (#42)

## [1.8.0] - 2026-03-14

### Bug Fixes
- Use (i*n)/k for full-range pivot sampling in approx betweenness


### Features
- Approximate betweenness centrality for large codebases
- Warn on minified and vendored files during analysis


### Performance
- Fix O(N³) BFS queue, O(N×E) fan-in, and redundant sorts

## [1.7.1] - 2026-03-13

### Bug Fixes
- Add missing NS metric pill to report legend (#39)


### Documentation
- Add Cloudflare Pages deploy + document scatter plot
- Document scatter plot and update HTML report improvements tracker

## [1.7.0] - 2026-03-12

### Features
- Add Risk Landscape scatter plot to HTML reports (#38)

## [1.6.1] - 2026-03-12

### Bug Fixes
- Use < threshold notation for band legend upper bounds (#36)

## [1.6.0] - 2026-03-10

### Features
- Improve HTML report UX with glossary, band legend, and source link support (#34)

## [1.5.0] - 2026-03-07

### Bug Fixes
- Guard cliff.toml footer against null version for unreleased


### Features
- Add security scanning, SECURITY.md, and supply chain docs (#32)

## [1.4.0] - 2026-03-06

### Performance
- Parallelize file analysis with rayon (#30)

## [1.3.0] - 2026-03-06

### Documentation
- Add Homebrew install instructions for macOS
- Restructure installation page, lead with brew for macOS


### Features
- Add analysis progress bar with ETA (#29)

## [1.2.2] - 2026-03-04

### Documentation
- Add --all-functions, fix trends formats, update roadmap version (#27)

## [1.2.1] - 2026-03-03

### Bug Fixes
- CFG orphaned nodes, CC inflation, and JSX/decorator parser support (#25)

## [1.2.0] - 2026-02-28

### Features
- Pattern detection — 13 code smell labels with HTML dashboard and --explain-patterns (#24)

## [1.1.1] - 2026-02-24

### Bug Fixes
- Explicitly trigger release.yml after cargo-release pushes tag
- Prevent CFG builder panic and orphaned join nodes on dead code (#23)
- Use RELEASE_PAT so tag push triggers release.yml

## [1.1.0] - 2026-02-22

### Bug Fixes
- Replace yourorg placeholder with correct org in action
- Remove invalid post-release-commit-message from release.toml
- Remove invalid workspace field from release.toml
- Commit Cargo.lock changes before cargo-release runs


### Documentation
- No-sudo install, user-land path, fix broken links; add deploy config
- Update install instructions to use install.sh
- Use GitHub raw URL for install.sh, redirect hotspots.dev later
- Add website/docs links to README header
- Add hotspots.dev link to nav and footer
- Note GitHub Action is not yet available
- Sync README with docs content
- Add logo as favicon and README header
- Add OG and Twitter Card meta tags to docs site


### Features
- Add install.sh for one-line install
- Add progress bar, fix CFG traversal for typescript (#22)

## [1.0.0] - 2026-02-21

### Features
- Add GitHub Action for CI/CD integration (Task 2.1) (#3)

[7.0.2]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v7.0.2
[7.0.1]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v7.0.1
[7.0.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v7.0.0
[6.1.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v6.1.0
[6.0.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v6.0.0
[5.4.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v5.4.0
[5.3.3]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v5.3.3
[5.3.2]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v5.3.2
[5.3.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v5.3.0
[5.2.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v5.2.0
[5.1.1]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v5.1.1
[5.1.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v5.1.0
[5.0.2]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v5.0.2
[5.0.1]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v5.0.1
[5.0.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v5.0.0
[4.0.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v4.0.0
[3.8.4]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v3.8.4
[3.8.3]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v3.8.3
[3.8.2]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v3.8.2
[3.8.1]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v3.8.1
[3.8.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v3.8.0
[3.7.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v3.7.0
[3.6.2]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v3.6.2
[3.6.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v3.6.0
[3.5.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v3.5.0
[3.4.1]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v3.4.1
[3.4.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v3.4.0
[3.3.4]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v3.3.4
[3.3.3]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v3.3.3
[3.3.2]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v3.3.2
[3.3.1]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v3.3.1
[3.3.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v3.3.0
[3.2.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v3.2.0
[3.1.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v3.1.0
[3.0.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v3.0.0
[2.6.3]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v2.6.3
[2.6.2]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v2.6.2
[2.6.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v2.6.0
[2.5.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v2.5.0
[2.4.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v2.4.0
[2.2.1]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v2.2.1
[2.2.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v2.2.0
[2.1.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v2.1.0
[2.0.1]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v2.0.1
[2.0.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v2.0.0
[1.42.1]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.42.1
[1.42.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.42.0
[1.41.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.41.0
[1.40.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.40.0
[1.39.1]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.39.1
[1.39.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.39.0
[1.38.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.38.0
[1.37.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.37.0
[1.36.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.36.0
[1.35.5]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.35.5
[1.35.4]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.35.4
[1.35.3]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.35.3
[1.35.2]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.35.2
[1.35.1]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.35.1
[1.35.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.35.0
[1.34.1]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.34.1
[1.34.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.34.0
[1.33.2]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.33.2
[1.33.1]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.33.1
[1.33.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.33.0
[1.32.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.32.0
[1.31.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.31.0
[1.30.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.30.0
[1.29.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.29.0
[1.28.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.28.0
[1.27.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.27.0
[1.26.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.26.0
[1.25.3]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.25.3
[1.25.2]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.25.2
[1.25.1]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.25.1
[1.25.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.25.0
[1.24.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.24.0
[1.23.3]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.23.3
[1.23.2]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.23.2
[1.23.1]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.23.1
[1.23.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.23.0
[1.22.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.22.0
[1.21.1]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.21.1
[1.20.1]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.20.1
[1.20.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.20.0
[1.18.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.18.0
[1.17.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.17.0
[1.16.1]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.16.1
[1.16.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.16.0
[1.15.1]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.15.1
[1.15.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.15.0
[1.14.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.14.0
[1.13.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.13.0
[1.12.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.12.0
[1.11.1]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.11.1
[1.11.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.11.0
[1.10.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.10.0
[1.9.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.9.0
[1.8.1]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.8.1
[1.8.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.8.0
[1.7.1]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.7.1
[1.7.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.7.0
[1.6.1]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.6.1
[1.6.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.6.0
[1.5.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.5.0
[1.4.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.4.0
[1.3.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.3.0
[1.2.2]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.2.2
[1.2.1]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.2.1
[1.2.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.2.0
[1.1.1]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.1.1
[1.1.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.1.0
[1.0.0]: https://github.com/Stephen-Collins-tech/hotspots/releases/tag/v1.0.0

