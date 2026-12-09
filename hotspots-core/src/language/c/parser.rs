//! C language parser using tree-sitter

use crate::ast::FunctionNode;
use crate::language::parser::{LanguageParser, ParsedModule};
use crate::language::tree_sitter_utils::find_child_by_kind;
use anyhow::{Context, Result};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tree_sitter::{Node, ParseOptions, Parser, Tree};

/// Bound on how long a single C parse may run before we give up.
///
/// Files containing real C++ syntax (templates, namespaces, `class`, `::`) are
/// occasionally fed to this parser via `.h` files, since hotspots has no
/// dedicated C++ grammar. tree-sitter-c's GLR error-recovery can blow up on
/// such input (unbounded time/memory in `ts_parser__do_all_potential_reductions`)
/// instead of failing fast. The timeout turns that hang into a skipped file.
const PARSE_TIMEOUT: Duration = Duration::from_secs(5);

/// C parser using tree-sitter
pub struct CParser;

impl CParser {
    pub fn new() -> Result<Self> {
        let mut parser = Parser::new();
        let language = tree_sitter_c::LANGUAGE;
        parser
            .set_language(&language.into())
            .context("Failed to set C language for parser")?;
        Ok(CParser)
    }
}

impl Default for CParser {
    fn default() -> Self {
        Self::new().expect("Failed to create C parser")
    }
}

impl LanguageParser for CParser {
    fn parse(&self, source: &str, filename: &str) -> Result<Box<dyn ParsedModule>> {
        let mut parser = Parser::new();
        let language = tree_sitter_c::LANGUAGE;
        parser
            .set_language(&language.into())
            .context("Failed to set C language")?;

        let start = Instant::now();
        let mut cancel = |_state: &tree_sitter::ParseState| start.elapsed() > PARSE_TIMEOUT;
        let options = ParseOptions::new().progress_callback(&mut cancel);
        let bytes = source.as_bytes();
        let tree = parser
            .parse_with_options(
                &mut |byte_offset, _point| bytes.get(byte_offset..).unwrap_or(&[]),
                None,
                Some(options),
            )
            .ok_or_else(|| {
                anyhow::anyhow!(
                    "Failed to parse C file: {} (timed out or produced no tree)",
                    filename
                )
            })?;

        Ok(Box::new(CModule {
            tree,
            source: Arc::from(source),
        }))
    }
}

struct CModule {
    tree: Tree,
    source: Arc<str>,
}

impl ParsedModule for CModule {
    fn discover_functions(&self, file_index: usize, _source: &str) -> Vec<FunctionNode> {
        let root = self.tree.root_node();
        let mut functions = Vec::new();
        discover_functions_recursive(root, &self.source, file_index, &mut functions);
        functions.sort_by_key(|f| f.span.start);
        functions
    }
}

fn discover_function_at(
    node: Node,
    source: &Arc<str>,
    file_index: usize,
    functions: &mut Vec<FunctionNode>,
) {
    if node.kind() == "function_definition" {
        if let Some(function_node) = extract_function(node, source, file_index, functions.len()) {
            functions.push(function_node);
        }
    }
}

/// Pre-order walk with an explicit stack, so a very deep syntax tree (for example a generated
/// 16k-entry lookup table that parses as a right-nested comma expression) cannot overflow the
/// thread stack. Visit order, and therefore function indices, match the old recursive walk.
fn discover_functions_recursive(
    root: Node,
    source: &Arc<str>,
    file_index: usize,
    functions: &mut Vec<FunctionNode>,
) {
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        discover_function_at(node, source, file_index, functions);
        let mut cursor = node.walk();
        let children: Vec<Node> = node.children(&mut cursor).collect();
        stack.extend(children.into_iter().rev());
    }
}

fn extract_function(
    node: Node,
    source: &Arc<str>,
    file_index: usize,
    local_index: usize,
) -> Option<FunctionNode> {
    use crate::ast::FunctionId;
    use crate::language::{FunctionBody, SourceSpan};

    // C function_definition has a declarator child containing the function name
    let name = extract_function_name(node, source);

    // Body is a compound_statement
    let body_node = find_child_by_kind(node, "compound_statement")?;

    let span = SourceSpan::new(
        node.start_byte(),
        node.end_byte(),
        node.start_position().row as u32 + 1,
        node.end_position().row as u32 + 1,
        node.start_position().column as u32,
    );

    let body = FunctionBody::C {
        body_node: body_node.id(),
        source: Arc::clone(source),
    };

    Some(FunctionNode {
        id: FunctionId {
            file_index,
            local_index,
        },
        name,
        span,
        body,
        suppression_reason: None,
    })
}

/// Extract function name from a C function_definition node.
///
/// C grammar: function_definition → type declarator compound_statement
/// The declarator may be a function_declarator or a pointer_declarator wrapping one.
/// We find the innermost function_declarator and grab its identifier child.
fn extract_function_name(node: Node, source: &str) -> Option<String> {
    // Walk into declarator → function_declarator → identifier
    fn find_identifier<'a>(n: Node<'a>, source: &str) -> Option<String> {
        let mut stack = vec![n];
        while let Some(n) = stack.pop() {
            if n.kind() == "identifier" {
                return Some(source[n.start_byte()..n.end_byte()].to_string());
            }
            let mut cursor = n.walk();
            let mut children: Vec<_> = n.children(&mut cursor).collect();
            children.reverse();
            stack.extend(children);
        }
        None
    }

    // The declarator child is the second child (after the type specifier)
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        let kind = child.kind();
        if kind == "function_declarator" || kind == "pointer_declarator" || kind == "declarator" {
            if let Some(name) = find_identifier(child, source) {
                return Some(name);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_create_parser() {
        assert!(CParser::new().is_ok());
    }

    #[test]
    fn test_parse_simple_function() {
        let parser = CParser::new().unwrap();
        let source = r#"
int add(int a, int b) {
    return a + b;
}
"#;
        let module = parser.parse(source, "test.c").unwrap();
        let functions = module.discover_functions(0, source);
        assert_eq!(functions.len(), 1);
        assert_eq!(functions[0].name, Some("add".to_string()));
    }

    #[test]
    fn test_parse_multiple_functions() {
        let parser = CParser::new().unwrap();
        let source = r#"
void init(void) { }
int compute(int x) { return x * 2; }
static void helper(void) { }
"#;
        let module = parser.parse(source, "test.c").unwrap();
        let functions = module.discover_functions(0, source);
        assert_eq!(functions.len(), 3);
        assert_eq!(functions[0].name, Some("init".to_string()));
        assert_eq!(functions[1].name, Some("compute".to_string()));
        assert_eq!(functions[2].name, Some("helper".to_string()));
    }

    #[test]
    fn test_parse_pointer_return_type() {
        let parser = CParser::new().unwrap();
        let source = r#"
char *get_name(int id) {
    return names[id];
}
"#;
        let module = parser.parse(source, "test.c").unwrap();
        let functions = module.discover_functions(0, source);
        assert_eq!(functions.len(), 1);
        assert_eq!(functions[0].name, Some("get_name".to_string()));
    }

    #[test]
    fn test_parse_empty_file() {
        let parser = CParser::new().unwrap();
        let module = parser.parse("", "test.c").unwrap();
        let functions = module.discover_functions(0, "");
        assert_eq!(functions.len(), 0);
    }

    #[test]
    fn test_parse_timeout_does_not_affect_normal_files() {
        // The timeout exists to bound pathological GLR error-recovery blowup
        // (e.g. C++ syntax fed through the C grammar via .h files) without
        // affecting normal, fast parses.
        let parser = CParser::new().unwrap();
        let source = "int add(int a, int b) { return a + b; }";
        let module = parser.parse(source, "test.c").unwrap();
        let functions = module.discover_functions(0, source);
        assert_eq!(functions.len(), 1);
    }

    #[test]
    fn test_parse_header_declarations_ignored() {
        let parser = CParser::new().unwrap();
        // Declarations (no body) should not be discovered
        let source = r#"
int add(int a, int b);
void cleanup(void);
int real_function(void) { return 0; }
"#;
        let module = parser.parse(source, "test.h").unwrap();
        let functions = module.discover_functions(0, source);
        assert_eq!(functions.len(), 1);
        assert_eq!(functions[0].name, Some("real_function".to_string()));
    }
}
