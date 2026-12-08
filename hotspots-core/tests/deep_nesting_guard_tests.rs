//! Very deeply nested input must be skipped with a warning, not abort the process.
//!
//! The Rust (`syn`), ECMAScript (`swc`) and Go paths recurse and overflow a thread stack at some
//! depth. `analyze_file_with_config` skips a file whose bracket nesting is beyond a per-language
//! limit. Each case runs on a small stack, so a missing guard aborts the test process.

use hotspots_core::analysis::analyze_file_with_config;
use hotspots_core::AnalysisOptions;
use std::path::PathBuf;
use swc_common::{sync::Lrc, SourceMap};

const STACK: usize = 4 * 1024 * 1024;
const CHAIN_STACK: usize = 1024 * 1024;

fn analyze(name: &str, source: String) -> usize {
    analyze_on(STACK, name, source)
}

fn analyze_on(stack: usize, name: &str, source: String) -> usize {
    let dir = std::env::temp_dir().join(format!("hotspots-deep-{}-{}", std::process::id(), name));
    std::fs::create_dir_all(&dir).unwrap();
    let path: PathBuf = dir.join(name);
    std::fs::write(&path, source).unwrap();
    let handle = std::thread::Builder::new()
        .stack_size(stack)
        .spawn(move || {
            let cm: Lrc<SourceMap> = Default::default();
            let options = AnalysisOptions {
                min_lrs: None,
                top_n: None,
                file_allowlist: None,
                verbose: false,
            };
            analyze_file_with_config(&path, &cm, 0, &options, None, None, None)
                .expect("deep input must not be an error")
                .len()
        })
        .unwrap();
    let n = handle.join().expect("analysis overflowed or panicked");
    let _ = std::fs::remove_dir_all(&dir);
    n
}

#[test]
fn rust_blocks_deeper_than_the_limit_are_skipped() {
    let (o, c) = ("{".repeat(20_000), "}".repeat(20_000));
    assert_eq!(analyze("deep.rs", format!("fn f() {{ {o}{c} }}\n")), 0);
}

#[test]
fn typescript_parentheses_deeper_than_the_limit_are_skipped() {
    let (o, c) = ("(".repeat(20_000), ")".repeat(20_000));
    assert_eq!(
        analyze("deep.ts", format!("function f() {{ return {o}1{c}; }}\n")),
        0
    );
}

#[test]
fn go_blocks_deeper_than_the_limit_are_skipped() {
    let (o, c) = ("{".repeat(20_000), "}".repeat(20_000));
    assert_eq!(
        analyze("deep.go", format!("package p\nfunc f() {{ {o}{c} }}\n")),
        0
    );
}

fn python_nested_ifs(levels: usize) -> String {
    let mut src = String::from("def f(x):\n");
    for i in 0..levels {
        src.push_str(&format!("{}if x:\n", "    ".repeat(i + 1)));
    }
    src.push_str(&format!("{}return x\n", "    ".repeat(levels + 1)));
    src
}

#[test]
fn python_indentation_wider_than_the_parser_tracks_is_skipped() {
    assert_eq!(analyze("deep.py", python_nested_ifs(80)), 0);
}

#[test]
fn python_ordinary_indentation_is_still_analyzed() {
    assert_eq!(analyze("ok.py", python_nested_ifs(20)), 1);
}

#[test]
fn ordinary_nesting_is_still_analyzed() {
    let rust = "fn f(x: i32) -> i32 { if x > 0 { match x { 1 => 1, _ => { (x + 1) * 2 } } } else { 0 } }\n";
    assert_eq!(analyze("ok.rs", rust.to_string()), 1);
    let ts = "function f(x: number) { if (x > 0) { return ((x + 1) * 2); } return 0; }\n";
    assert_eq!(analyze("ok.ts", ts.to_string()), 1);
}

fn blocks(n: usize) -> (String, String) {
    ("{".repeat(n), "}".repeat(n))
}

#[test]
fn java_deep_blocks_complete() {
    let (o, c) = blocks(20_000);
    let _ = analyze(
        "deep.java",
        format!("class A {{ void f() {{ {o}int x;{c} }} }}\n"),
    );
}

#[test]
fn csharp_deep_blocks_complete() {
    let (o, c) = blocks(20_000);
    let _ = analyze(
        "deep.cs",
        format!("class A {{ void F() {{ {o}int x;{c} }} }}\n"),
    );
}

#[test]
fn c_deep_blocks_complete() {
    let (o, c) = blocks(20_000);
    let _ = analyze("deep.c", format!("void f(void) {{ {o}int x;{c} }}\n"));
}

#[test]
fn cpp_deep_blocks_complete() {
    let (o, c) = blocks(20_000);
    let _ = analyze("deep.cpp", format!("void f() {{ {o}int x;{c} }}\n"));
}

#[test]
fn php_deep_blocks_complete() {
    let (o, c) = blocks(20_000);
    let _ = analyze(
        "deep.php",
        format!("<?php function f() {{ {o}$x = 1;{c} }}\n"),
    );
}

#[test]
fn python_deep_parentheses_complete() {
    let (o, c) = ("(".repeat(20_000), ")".repeat(20_000));
    let _ = analyze("deep-parens.py", format!("def f():\n    x = {o}1{c}\n"));
}

// Long bracket-free chains build trees as deep as nested blocks do. 5,000 terms on a 1 MiB stack
// aborts a recursive walk of the syntax tree.
const CHAIN: usize = 5_000;

#[test]
fn go_long_chains_complete() {
    let calls = ".f()".repeat(CHAIN);
    assert_eq!(
        analyze_on(
            CHAIN_STACK,
            "chain.go",
            format!("package p\nfunc f(a T) {{ _ = a{calls} }}\n")
        ),
        1
    );
}

#[test]
fn java_long_chains_complete() {
    let sum = "1+".repeat(CHAIN);
    assert_eq!(
        analyze_on(
            CHAIN_STACK,
            "chain.java",
            format!("class A {{ int f() {{ return {sum}1; }} }}\n")
        ),
        1
    );
}

#[test]
fn csharp_long_chains_complete() {
    let calls = ".f()".repeat(CHAIN);
    assert_eq!(
        analyze_on(
            CHAIN_STACK,
            "chain.cs",
            format!("class A {{ void F(T a) {{ a{calls}; }} }}\n")
        ),
        1
    );
}

#[test]
fn c_long_else_if_chain_completes() {
    let chain = " else if (c) {}".repeat(CHAIN);
    assert_eq!(
        analyze_on(
            CHAIN_STACK,
            "chain.c",
            format!("void f(int c) {{ if (c) {{}}{chain} }}\n")
        ),
        1
    );
}

#[test]
fn cpp_long_chains_complete() {
    let calls = ".f()".repeat(CHAIN);
    assert_eq!(
        analyze_on(
            CHAIN_STACK,
            "chain.cpp",
            format!("void g(T a) {{ a{calls}; }}\n")
        ),
        1
    );
}

#[test]
fn python_long_chains_complete() {
    let calls = ".f()".repeat(CHAIN);
    assert_eq!(
        analyze_on(
            CHAIN_STACK,
            "chain.py",
            format!("def f(a):\n    a{calls}\n")
        ),
        1
    );
}

#[test]
fn rust_and_typescript_long_chains_are_skipped() {
    let minus = "- ".repeat(40_000);
    assert_eq!(
        analyze("chain.rs", format!("fn f() -> i64 {{ {minus}1 }}\n")),
        0
    );
    let calls = ".f()".repeat(40_000);
    assert_eq!(
        analyze("chain.ts", format!("function f(a: any) {{ a{calls}; }}\n")),
        0
    );
    let chain = " else if (c) {}".repeat(40_000);
    assert_eq!(
        analyze(
            "elseif.js",
            format!("function f(c) {{ if (c) {{}}{chain} }}\n")
        ),
        0
    );
}
