//! Analysis orchestration - ties together parsing, discovery, CFG, metrics, and reporting

use crate::ast::FunctionNode;
use crate::language::{self, Language, LanguageParser};
use crate::metrics;
use crate::report;
use crate::risk;
use anyhow::{Context, Result};
use std::panic::{self, AssertUnwindSafe};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use swc_common::{sync::Lrc, SourceMap};

/// Analyze a source file (TypeScript, JavaScript, Go, or Rust)
pub fn analyze_file(
    path: &Path,
    source_map: &Lrc<SourceMap>,
    file_index: usize,
    options: &crate::AnalysisOptions,
) -> Result<Vec<report::FunctionRiskReport>> {
    analyze_file_with_config(path, source_map, file_index, options, None, None, None)
}

/// Analyze a file with optional custom weights and thresholds.
///
/// `skip_counter`, when given, is incremented once for every file this call skips (generated
/// code, oversized, vendored, parser panic, etc.) instead of printing a per-file warning —
/// callers that want the collapsed-summary behavior pass a shared counter and print one total
/// afterward; `options.verbose` still prints the per-file detail regardless.
pub fn analyze_file_with_config(
    path: &Path,
    source_map: &Lrc<SourceMap>,
    file_index: usize,
    options: &crate::AnalysisOptions,
    weights: Option<&risk::LrsWeights>,
    thresholds: Option<&risk::RiskThresholds>,
    skip_counter: Option<&AtomicUsize>,
) -> Result<Vec<report::FunctionRiskReport>> {
    let default_weights = risk::LrsWeights::default();
    let default_thresholds = risk::RiskThresholds::default();
    let w = weights.unwrap_or(&default_weights);
    let t = thresholds.unwrap_or(&default_thresholds);

    let skip = |reason: std::fmt::Arguments| {
        if options.verbose {
            eprintln!("warning: skipping {} — {}", path.display(), reason);
        }
        if let Some(counter) = skip_counter {
            counter.fetch_add(1, Ordering::Relaxed);
        }
    };

    let src = std::fs::read_to_string(path)
        .with_context(|| format!("Failed to read file: {}", path.display()))?;

    if src.len() > MAX_SOURCE_BYTES {
        skip(format_args!(
            "file is {} MiB (limit {} MiB); likely generated",
            src.len() / (1024 * 1024),
            MAX_SOURCE_BYTES / (1024 * 1024)
        ));
        return Ok(vec![]);
    }
    if let Some(marker) = generated_file_marker(&src) {
        skip(format_args!("header marks it as generated code ({marker})"));
        return Ok(vec![]);
    }

    if is_xml_with_ts_extension(path, &src) {
        skip(format_args!("an XML file (Qt translation), not TypeScript"));
        return Ok(vec![]);
    }

    let (max_line, long_line_count) = long_line_stats(&src, 1000);
    if long_line_count >= 3 {
        skip(format_args!(
            "looks minified or machine-generated ({long_line_count} lines exceed 1000 chars, max: {max_line})"
        ));
        return Ok(vec![]);
    } else if looks_vendored(path) {
        skip(format_args!(
            "path suggests vendored or generated third-party code"
        ));
        return Ok(vec![]);
    }

    let mut language = Language::from_path(path)
        .ok_or_else(|| anyhow::anyhow!("Unsupported file type: {}", path.display()))?;

    // `.h` is ambiguous: a header that uses C++ syntax goes to the C++ grammar instead
    // of the C one, which would drop or mis-parse its member functions (issue #204).
    if language == Language::CHeader {
        language = choose_header_language(&src);
    }

    if let Some(limit) = nesting_limit(language) {
        let depth = max_bracket_depth(&src, limit);
        if depth > limit {
            skip(format_args!(
                "nesting is deeper than {limit} levels, which can overflow the stack in the {} parser",
                language.name()
            ));
            return Ok(vec![]);
        }
    }

    if let Some(limit) = chain_limit(language) {
        if longest_chain(&src, language == Language::Rust) > limit {
            skip(format_args!(
                "a statement chains more than {limit} operators or `else if`s, which can overflow the stack in the {} parser",
                language.name()
            ));
            return Ok(vec![]);
        }
    }

    if language == Language::Python && max_indent_column(&src) > PYTHON_MAX_INDENT_COLUMN {
        skip(format_args!(
            "indentation is wider than {PYTHON_MAX_INDENT_COLUMN} columns, beyond what the Python parser can track"
        ));
        return Ok(vec![]);
    }

    let parser = create_parser(language, source_map)?;

    let parse_result = panic::catch_unwind(AssertUnwindSafe(|| {
        parser.parse(&src, &path.to_string_lossy())
    }));

    let module = match parse_result {
        Ok(result) => result?,
        Err(panic_payload) => {
            let msg = panic_payload
                .downcast_ref::<&str>()
                .map(|s| s.to_string())
                .or_else(|| panic_payload.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "unknown panic".to_string());
            skip(format_args!("parser panicked: {msg}"));
            return Ok(vec![]);
        }
    };
    let mut functions = module.discover_functions(file_index, &src);

    // Extract suppression comments here, uniformly across all languages —
    // language-specific parsers leave `suppression_reason: None` and rely on
    // this pass rather than each duplicating the (language-agnostic) logic.
    let comment_prefix = language.suppression_comment_prefix();
    let line_starts = crate::suppression::line_starts(&src);
    for function in &mut functions {
        function.suppression_reason = crate::suppression::extract_suppression_indexed(
            &src,
            &line_starts,
            function.span,
            comment_prefix,
        );
    }

    let func_cfg = FunctionAnalysisConfig {
        options,
        weights: w,
        thresholds: t,
        source_map,
    };
    let mut reports = Vec::new();
    for function in &functions {
        if let Some(report) = analyze_function(function, path, language, &func_cfg) {
            reports.push(report);
        }
    }
    Ok(reports)
}

/// Source files larger than this are skipped. Real hand-written files are far smaller; the cases
/// above this are generated code (e.g. a 12 MB Thrift-generated Java file took the analyzer to
/// ~120 GB resident and made a whole-repo run time out).
const MAX_SOURCE_BYTES: usize = 4 * 1024 * 1024;

/// How much of a file's start is searched for a "generated" marker.
const GENERATED_HEADER_BYTES: usize = 2048;

/// Returns the marker found if the file's header says it is generated code that humans don't author:
/// `@generated`, `Autogenerated by ...` (Thrift and others), or Go's `Code generated ... DO NOT EDIT`.
fn generated_file_marker(src: &str) -> Option<&'static str> {
    let mut end = src.len().min(GENERATED_HEADER_BYTES);
    while !src.is_char_boundary(end) {
        end -= 1;
    }
    let header = &src[..end];
    if header.contains("@generated") {
        Some("@generated")
    } else if header.contains("Autogenerated by") {
        Some("Autogenerated by")
    } else if header.contains("Code generated") && header.contains("DO NOT EDIT") {
        Some("Code generated ... DO NOT EDIT")
    } else {
        None
    }
}

/// Qt Linguist translation files use the `.ts` extension but are XML. They start with an XML
/// declaration, `<!DOCTYPE TS>` or the `<TS ...>` root element, none of which a TypeScript file
/// can begin with (`.ts` has no JSX).
fn is_xml_with_ts_extension(path: &Path, src: &str) -> bool {
    if path.extension().and_then(|e| e.to_str()) != Some("ts") {
        return false;
    }
    let head = src.trim_start_matches('\u{feff}').trim_start();
    head.starts_with("<?xml")
        || head.starts_with("<!DOCTYPE TS")
        || head.starts_with("<TS ")
        || head.starts_with("<TS>")
}

/// Returns the length of the longest line and the count of lines exceeding `threshold` chars.
///
/// Used to detect minified or machine-generated files before full analysis.
fn long_line_stats(src: &str, threshold: usize) -> (usize, usize) {
    let mut max_len = 0;
    let mut count = 0;
    for line in src.lines() {
        let len = line.len();
        if len > max_len {
            max_len = len;
        }
        if len > threshold {
            count += 1;
        }
    }
    (max_len, count)
}

/// Bracket-nesting depth beyond which a language's parser can overflow its thread stack.
///
/// The Rust (`syn`) and ECMAScript (`swc`) parsers are recursive descent and Go's later stages
/// recurse too; none of that is ours to make iterative. Measured on the 32 MiB worker stacks the
/// CLI uses, overflow starts near 1,600 nested blocks for Rust, 2,600 nested parentheses for
/// TypeScript and 11,000 nested blocks for Go. These limits sit well below those, and far above
/// anything hand-written. The tree-sitter languages (Java, C#, C, C++, Python) analyzed cleanly to
/// 32,000 nested levels on those stacks and overflowed at 64,000, so they share a 10,000 limit.
/// This is a mitigation, not a fix: a single expression with tens of
/// thousands of operators and no brackets can still overflow.
fn nesting_limit(language: Language) -> Option<usize> {
    match language {
        Language::Rust => Some(1_000),
        Language::TypeScript
        | Language::TypeScriptReact
        | Language::JavaScript
        | Language::JavaScriptReact
        | Language::Vue
        | Language::Astro => Some(1_500),
        Language::Go => Some(5_000),
        Language::Java
        | Language::CSharp
        | Language::C
        | Language::CHeader
        | Language::Cpp
        | Language::Python => Some(10_000),
        _ => None,
    }
}

/// Widest indentation tree-sitter-python's scanner tracks reliably. Past this it stores indent
/// widths in a single byte and the parse collapses into an error node, so a file's functions would
/// silently vanish from the results instead of being reported as skipped.
const PYTHON_MAX_INDENT_COLUMN: usize = 255;

/// Widest leading-whitespace column of any non-blank line (a tab advances to the next multiple of 8).
fn max_indent_column(src: &str) -> usize {
    src.lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            line.bytes()
                .take_while(|b| matches!(b, b' ' | b'\t'))
                .fold(0usize, |col, b| {
                    if b == b'\t' {
                        (col / 8 + 1) * 8
                    } else {
                        col + 1
                    }
                })
        })
        .max()
        .unwrap_or(0)
}

/// Chain length beyond which the recursive Rust and ECMAScript parsers can overflow their stack.
///
/// `a + b + c`, `x.f().g()`, `- - x` and `else if` chains nest the syntax tree one level per link
/// without nesting any bracket. On 32 MiB stacks Rust overflowed between 2,000 and 8,000 unary
/// operators and TypeScript between 8,000 and 32,000 links. Like [`nesting_limit`], a mitigation.
fn chain_limit(language: Language) -> Option<usize> {
    match language {
        Language::Rust => Some(1_500),
        Language::TypeScript
        | Language::TypeScriptReact
        | Language::JavaScript
        | Language::JavaScriptReact
        | Language::Vue
        | Language::Astro => Some(5_000),
        _ => None,
    }
}

/// The larger of: the most operator characters in one statement, and the number of `else if`s.
///
/// An approximate scan, not a lexer. Comments and string contents are ignored. A statement ends at
/// `;`, `,`, `{`, `}`, or at a line break with no operator on either side of it.
fn longest_chain(src: &str, rust: bool) -> usize {
    let is_operator = |b: u8| b"+-*/%&|^!~.?:<>=".contains(&b);
    let bytes = src.as_bytes();
    let (mut run, mut longest, mut else_ifs) = (0usize, 0usize, 0usize);
    let mut last = b';';
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        let next = bytes.get(i + 1).copied();
        match b {
            b'/' if next == Some(b'/') => {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            b'/' if next == Some(b'*') => {
                i += 2;
                while i < bytes.len() && !bytes[i..].starts_with(b"*/") {
                    i += 1;
                }
                i += 2;
                continue;
            }
            // In Rust a `'` is usually a lifetime; only `'x'` and `'\..'` open a literal.
            b'\'' if rust && next != Some(b'\\') && bytes.get(i + 2) != Some(&b'\'') => {}
            b'"' | b'\'' | b'`' => {
                i += 1;
                // Ordinary quotes stop at a line break, so a stray one cannot swallow the file.
                while i < bytes.len() && bytes[i] != b && (rust || b == b'`' || bytes[i] != b'\n') {
                    i += if bytes[i] == b'\\' { 2 } else { 1 };
                }
                last = b'"';
            }
            b';' | b',' | b'{' | b'}' => {
                run = 0;
                last = b;
            }
            b'\n' => {
                let following = bytes[i + 1..].iter().find(|c| !c.is_ascii_whitespace());
                if !is_operator(last) && !following.is_some_and(|&c| is_operator(c)) {
                    run = 0;
                }
            }
            _ if b.is_ascii_whitespace() => {}
            _ => {
                if is_operator(b) {
                    run += 1;
                    longest = longest.max(run);
                } else if bytes[i..].starts_with(b"else if") {
                    else_ifs += 1;
                }
                last = b;
            }
        }
        i += 1;
    }
    longest.max(else_ifs)
}

/// Maximum nesting of `()`, `[]` and `{}` in `src`, stopping as soon as it exceeds `stop_after`.
///
/// A plain byte scan that ignores strings and comments: brackets inside them can only raise the
/// count, which errs towards skipping a file, never towards a crash. Unmatched closers do not
/// drive the depth negative.
fn max_bracket_depth(src: &str, stop_after: usize) -> usize {
    let mut depth = 0usize;
    let mut max = 0usize;
    for b in src.bytes() {
        match b {
            b'(' | b'[' | b'{' => {
                depth += 1;
                if depth > max {
                    max = depth;
                    if max > stop_after {
                        return max;
                    }
                }
            }
            b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    max
}

/// Returns true if a file path suggests it contains vendored or generated third-party code.
///
/// Checks for common directory conventions used to store vendor dependencies, static assets,
/// and generated files that are typically not authored code (e.g. `vendor/`, `assets/js/`,
/// `third_party/`, `fixtures/`).
fn looks_vendored(path: &Path) -> bool {
    const VENDORED_SEGMENTS: &[&str] = &[
        "vendor",
        "vendors",
        "third_party",
        "thirdparty",
        "assets/js",
        "static/js",
        "public/js",
        "dist/js",
    ];
    let path_str = path.to_string_lossy().to_lowercase();
    VENDORED_SEGMENTS.iter().any(|seg| {
        path_str.contains(&format!("/{seg}/")) || path_str.contains(&format!("/{seg}\\"))
    })
}

/// Returns true if the content of a `.h` file looks like C++ rather than C.
///
/// `.h` files default to the C grammar (`Language::CHeader`), but a large
/// share of `.h` files in C++ projects are actually C++ (member functions, templates,
/// range-based `for`, `namespace`, `::`-qualified names). The C grammar either drops
/// those constructs silently or produces a confusing "invalid CFG" error (see issue
/// #204), so such files are detected here and parsed as C++ instead.
fn looks_like_cpp(src: &str) -> bool {
    use regex::Regex;

    // Judge the code, not the prose: `size class` in a comment or `"a::b"` in a string is not C++.
    let stripped = strip_comments_and_strings(src);
    let src = stripped.as_str();

    const KEYWORD_MARKERS: &[&str] = &[
        "class ",
        "template<",
        "template <",
        "namespace ",
        "public:",
        "private:",
        "protected:",
    ];
    if KEYWORD_MARKERS.iter().any(|kw| src.contains(kw)) {
        return true;
    }

    // `::`-qualified names (e.g. `std::vector`, `Foo::bar`) are not valid C.
    if src.contains("::") {
        return true;
    }

    // Range-based for loop: `for (... : ...)` — not recognized by the C grammar,
    // which is why a `break` inside one has no enclosing loop target (issue #204).
    static RANGE_FOR_RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    let range_for_re =
        RANGE_FOR_RE.get_or_init(|| Regex::new(r"for\s*\([^;()]*:[^;()]*\)").unwrap());
    range_for_re.is_match(src)
}

/// Decides whether a `.h` file is C or C++.
///
/// 1. The marker heuristic (`looks_like_cpp`: `class `, `namespace `, `::`, range-for, ...) runs on the
///    code only, with comments and string literals blanked, so a C header that says "size class" in a
///    comment is not sent to the C++ grammar (which mis-parses C idioms such as an identifier `new`).
/// 2. If the markers say C but the C grammar reports errors and the C++ grammar parses the file
///    cleanly, it is C++ without any marker (references, `constexpr`, `auto`, default arguments).
///
/// A clean C parse is deliberately not treated as proof of C: tree-sitter-c reads `namespace x { ... }`
/// as a function-like definition without errors. Comparing raw error counts was tried and rejected:
/// it moved large, macro-heavy C++ headers to the C parser, which then found fewer functions.
pub(crate) fn choose_header_language(src: &str) -> Language {
    if looks_like_cpp(src) {
        return Language::Cpp;
    }
    let c_has_errors =
        parse_error_count(tree_sitter_c::LANGUAGE.into(), src).is_some_and(|n| n > 0);
    if c_has_errors && parse_error_count(tree_sitter_cpp::LANGUAGE.into(), src) == Some(0) {
        return Language::Cpp;
    }
    Language::CHeader
}

/// Number of ERROR and MISSING nodes tree-sitter produces for `src`, or None if parsing fails or
/// takes more than 5 s. Iterative, and descends only into subtrees that contain an error.
fn parse_error_count(language: tree_sitter::Language, src: &str) -> Option<usize> {
    let mut parser = tree_sitter::Parser::new();
    parser.set_language(&language).ok()?;
    let start = std::time::Instant::now();
    let mut cancel =
        |_: &tree_sitter::ParseState| start.elapsed() > std::time::Duration::from_secs(5);
    let options = tree_sitter::ParseOptions::new().progress_callback(&mut cancel);
    let bytes = src.as_bytes();
    let tree = parser.parse_with_options(
        &mut |offset, _| bytes.get(offset..).unwrap_or(&[]),
        None,
        Some(options),
    )?;
    let mut count = 0;
    let mut stack = vec![tree.root_node()];
    while let Some(node) = stack.pop() {
        if !node.has_error() {
            continue;
        }
        if node.is_error() || node.is_missing() {
            count += 1;
        }
        let mut cursor = node.walk();
        stack.extend(node.children(&mut cursor));
    }
    Some(count)
}

/// Replaces the contents of C-family comments and string/char literals with spaces (newlines kept),
/// so keyword checks see only code. Not a full lexer: it handles `//`, `/* */`, `"..."` and `'...'`
/// with backslash escapes, which is enough for header classification.
fn strip_comments_and_strings(src: &str) -> String {
    let bytes = src.as_bytes();
    let mut out = String::with_capacity(src.len());
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'/' && bytes.get(i + 1) == Some(&b'/') {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
        } else if b == b'/' && bytes.get(i + 1) == Some(&b'*') {
            i += 2;
            while i < bytes.len() && !(bytes[i] == b'*' && bytes.get(i + 1) == Some(&b'/')) {
                if bytes[i] == b'\n' {
                    out.push('\n');
                }
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            out.push(' ');
        } else if b == b'"' || b == b'\'' {
            let quote = b;
            i += 1;
            while i < bytes.len() && bytes[i] != quote && bytes[i] != b'\n' {
                if bytes[i] == b'\\' {
                    i += 1;
                }
                i += 1;
            }
            i += 1;
            out.push(' ');
        } else {
            // Copy one whole UTF-8 character.
            let ch_len = src[i..].chars().next().map_or(1, char::len_utf8);
            out.push_str(&src[i..i + ch_len]);
            i += ch_len;
        }
    }
    out
}

/// Instantiates the correct parser for the given language.
fn create_parser(
    language: Language,
    source_map: &Lrc<SourceMap>,
) -> Result<Box<dyn LanguageParser>> {
    let parser: Box<dyn LanguageParser> = match language {
        Language::TypeScript
        | Language::TypeScriptReact
        | Language::JavaScript
        | Language::JavaScriptReact => {
            Box::new(language::ECMAScriptParser::new(source_map.clone()))
        }
        Language::Go => Box::new(language::GoParser::new().context("Failed to create Go parser")?),
        Language::Java => {
            Box::new(language::JavaParser::new().context("Failed to create Java parser")?)
        }
        Language::Python => {
            Box::new(language::PythonParser::new().context("Failed to create Python parser")?)
        }
        Language::Rust => Box::new(language::RustParser),
        Language::Vue => Box::new(language::VueParser::new(source_map.clone())),
        Language::Astro => Box::new(language::AstroParser::new(source_map.clone())),
        Language::CSharp => {
            Box::new(language::CSharpParser::new().context("Failed to create C# parser")?)
        }
        Language::C | Language::CHeader => {
            Box::new(language::CParser::new().context("Failed to create C parser")?)
        }
        Language::Cpp => {
            Box::new(language::CppParser::new().context("Failed to create C++ parser")?)
        }
        Language::Php => {
            Box::new(language::PhpParser::new().context("Failed to create PHP parser")?)
        }
    };
    Ok(parser)
}

struct FunctionAnalysisConfig<'a> {
    options: &'a crate::AnalysisOptions,
    weights: &'a risk::LrsWeights,
    thresholds: &'a risk::RiskThresholds,
    source_map: &'a Lrc<SourceMap>,
}

/// Builds CFG, extracts metrics, computes risk for one function.
/// Returns None if the CFG is invalid or the function is filtered by min_lrs.
fn analyze_function(
    function: &FunctionNode,
    path: &Path,
    language: Language,
    config: &FunctionAnalysisConfig<'_>,
) -> Option<report::FunctionRiskReport> {
    let w = config.weights;
    let t = config.thresholds;
    let options = config.options;
    let source_map = config.source_map;

    let cfg = language::get_builder_for_function(function).build(function);
    let cfg_valid = cfg.validate();
    if let Err(e) = cfg_valid {
        eprintln!(
            "warning: skipping function '{}' in {}: invalid CFG: {}",
            function.name.as_deref().unwrap_or("<anonymous>"),
            path.display(),
            e
        );
        return None;
    }

    let raw_metrics = metrics::extract_metrics(function, &cfg);

    let (risk_components, lrs, band) = risk::analyze_risk_with_config(&raw_metrics, w, t);

    if options.min_lrs.is_some_and(|min| lrs < min) {
        return None;
    }

    Some(report::FunctionRiskReport::new(
        function,
        path.to_string_lossy().to_string(),
        language,
        report::FunctionAnalysis {
            metrics: raw_metrics,
            risk: risk_components,
            lrs,
            band,
        },
        source_map,
    ))
}

#[cfg(test)]
mod generated_file_tests {
    use super::*;

    #[test]
    fn generated_header_markers_are_detected() {
        assert_eq!(
            generated_file_marker(
                "/**\n * Autogenerated by Thrift Compiler (0.16.0)\n */\nclass A {}"
            ),
            Some("Autogenerated by")
        );
        assert_eq!(
            generated_file_marker("// @generated by tool\nfn x() {}"),
            Some("@generated")
        );
        assert_eq!(
            generated_file_marker("// Code generated by protoc-gen-go. DO NOT EDIT.\npackage x"),
            Some("Code generated ... DO NOT EDIT")
        );
    }

    #[test]
    fn ordinary_files_are_not_marked_generated() {
        assert_eq!(
            generated_file_marker("package main\nfunc main() {}\n"),
            None
        );
        // "Code generated" alone (no DO NOT EDIT) is not enough
        assert_eq!(
            generated_file_marker("// Code generated lazily at runtime\npackage x"),
            None
        );
        // a marker far past the header is ignored
        let late = format!("{}// @generated\n", "x\n".repeat(2000));
        assert_eq!(generated_file_marker(&late), None);
    }

    #[test]
    fn qt_translation_files_are_not_typescript() {
        let qt = "<?xml version=\"1.0\" ?><!DOCTYPE TS><TS version=\"2.1\"></TS>";
        assert!(is_xml_with_ts_extension(Path::new("a/bitcoin_am.ts"), qt));
        assert!(is_xml_with_ts_extension(
            Path::new("x.ts"),
            "\u{feff}\n<!DOCTYPE TS>"
        ));
        assert!(is_xml_with_ts_extension(
            Path::new("bitcoin_ar.ts"),
            "<TS version=\"2.1\" language=\"ar\">\n<context>"
        ));
        // Real TypeScript, including generics and JSX-looking code, is untouched.
        assert!(!is_xml_with_ts_extension(
            Path::new("a.ts"),
            "const x = <T,>(y: T) => y;\n"
        ));
        // Only the .ts extension is considered.
        assert!(!is_xml_with_ts_extension(Path::new("a.xml"), qt));
    }

    #[test]
    fn header_scan_does_not_split_multibyte_chars() {
        let src = "é".repeat(GENERATED_HEADER_BYTES);
        assert_eq!(generated_file_marker(&src), None);
    }

    #[test]
    fn max_bracket_depth_counts_nesting_and_stops_early() {
        assert_eq!(max_bracket_depth("fn f() { if x { (1) } }", 100), 3);
        assert_eq!(max_bracket_depth("}}}{", 100), 1);
        let deep = "{".repeat(5000);
        assert!(max_bracket_depth(&deep, 100) > 100);
    }

    #[test]
    fn max_indent_column_measures_spaces_and_tabs_and_ignores_blank_lines() {
        assert_eq!(max_indent_column("def f():\n    x = 1\n"), 4);
        assert_eq!(max_indent_column("\tx\n"), 8);
        assert_eq!(max_indent_column("  \tx\n"), 8);
        assert_eq!(max_indent_column(&format!("{}\nx\n", " ".repeat(500))), 0);
        assert!(max_indent_column(&format!("{}x\n", " ".repeat(300))) > PYTHON_MAX_INDENT_COLUMN);
        assert!(max_indent_column(&format!("{}x\n", " ".repeat(240))) <= PYTHON_MAX_INDENT_COLUMN);
    }

    #[test]
    fn longest_chain_counts_links_but_not_comments_strings_or_separate_statements() {
        assert_eq!(longest_chain("let x = 1 + 2 + 3;", true), 3);
        assert_eq!(longest_chain("a\n  .f()\n  .g()\n", false), 2);
        assert_eq!(longest_chain("a.b = 1\nc.d = 2\n", false), 2);
        assert_eq!(
            longest_chain("// ----------\n/* ++++ */ s = \"....\";", false),
            1
        );
        assert_eq!(
            longest_chain("fn f<'a>(x: &'a str) { let c = '+'; }", true),
            4
        );
        assert_eq!(longest_chain("if a {} else if b {} else if c {}", true), 2);
    }

    #[test]
    fn nesting_limits_cover_the_recursive_parsers() {
        assert!(nesting_limit(Language::Rust).is_some());
        assert!(nesting_limit(Language::TypeScript).is_some());
        assert!(nesting_limit(Language::Go).is_some());
        assert!(nesting_limit(Language::Java).is_some());
        assert!(nesting_limit(Language::Python).is_some());
        assert!(nesting_limit(Language::Php).is_none());
    }

    #[test]
    fn header_words_in_comments_and_strings_do_not_make_it_cpp() {
        let c = "/* size class lookup, see std::vector in the docs */\n\
                 // namespace of the module: class table\n\
                 static const char *msg = \"a::b class namespace \";\n\
                 static inline int add(int a, int b) { return a + b; }\n";
        assert_eq!(choose_header_language(c), Language::CHeader);
    }

    #[test]
    fn header_with_cpp_in_code_is_cpp() {
        let cpp = "namespace app { class Foo { public: int get() const { return 1; } }; }\n";
        assert_eq!(choose_header_language(cpp), Language::Cpp);
        let range_for =
            "inline int sum(int n) { int t = 0; for (int x : v) { t += x; } return t; }\n";
        assert_eq!(choose_header_language(range_for), Language::Cpp);
    }

    #[test]
    fn markerless_cpp_header_is_detected_by_parse() {
        // References and constexpr are not valid C and none of the keyword markers appear.
        let cpp = "constexpr int kMax = 5;\nint twice(const int& x);\n";
        assert_eq!(choose_header_language(cpp), Language::Cpp);
    }

    #[test]
    fn plain_c_header_stays_c() {
        let c = "#ifndef X_H\n#define X_H\ntypedef struct { int a; } S;\nint f(S *s);\n#endif\n";
        assert_eq!(choose_header_language(c), Language::CHeader);
    }

    #[test]
    fn strip_blanks_comments_and_strings_but_keeps_code_and_lines() {
        let out =
            strip_comments_and_strings("int a; // class\n/* ns:: */ char *s = \"::\\\"x\"; 'c'\n");
        assert!(!out.contains("class") && !out.contains("::"));
        assert!(out.contains("int a;") && out.contains("char *s ="));
        assert_eq!(out.matches('\n').count(), 2);
    }
}

#[cfg(test)]
mod skip_counter_tests {
    use super::*;
    use crate::AnalysisOptions;
    use std::sync::atomic::AtomicUsize;

    fn write_temp(name: &str, contents: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "hotspots-skip-counter-test-{}-{}",
            std::process::id(),
            name
        ));
        std::fs::write(&dir, contents).unwrap();
        dir
    }

    /// A generated file is skipped and tallied in `skip_counter` without printing
    /// per-file detail when `verbose` is off — the collapsed-summary case.
    #[test]
    fn generated_file_increments_counter_without_verbose() {
        let path = write_temp("generated.ts", "// @generated by tool\nfunction f() {}\n");
        let options = AnalysisOptions {
            min_lrs: None,
            top_n: None,
            file_allowlist: None,
            verbose: false,
        };
        let cm: Lrc<SourceMap> = Default::default();
        let counter = AtomicUsize::new(0);
        let reports =
            analyze_file_with_config(&path, &cm, 0, &options, None, None, Some(&counter)).unwrap();
        assert_eq!(reports.len(), 0);
        assert_eq!(counter.load(Ordering::Relaxed), 1);
        std::fs::remove_file(&path).ok();
    }

    /// Without a `skip_counter`, a skip is still silent (no panic, no eprintln
    /// expectation enforced here, just that the call succeeds) — the default
    /// `analyze_file` path, which passes `None` for the counter.
    #[test]
    fn generated_file_skip_without_counter_still_returns_empty() {
        let path = write_temp(
            "generated-no-counter.ts",
            "// @generated by tool\nfunction f() {}\n",
        );
        let options = AnalysisOptions {
            min_lrs: None,
            top_n: None,
            file_allowlist: None,
            verbose: false,
        };
        let cm: Lrc<SourceMap> = Default::default();
        let reports = analyze_file_with_config(&path, &cm, 0, &options, None, None, None).unwrap();
        assert_eq!(reports.len(), 0);
        std::fs::remove_file(&path).ok();
    }

    /// A file that is neither generated nor otherwise skipped does not touch the
    /// skip counter.
    #[test]
    fn ordinary_file_does_not_increment_counter() {
        let path = write_temp("ordinary.ts", "function f() { return 1; }\n");
        let options = AnalysisOptions {
            min_lrs: None,
            top_n: None,
            file_allowlist: None,
            verbose: false,
        };
        let cm: Lrc<SourceMap> = Default::default();
        let counter = AtomicUsize::new(0);
        let reports =
            analyze_file_with_config(&path, &cm, 0, &options, None, None, Some(&counter)).unwrap();
        assert_eq!(reports.len(), 1);
        assert_eq!(counter.load(Ordering::Relaxed), 0);
        std::fs::remove_file(&path).ok();
    }
}
