//! Stable LSP token kinds shared by both source binding walkers.
use super::SourceRange;
use crate::Language;

pub(crate) const SEMANTIC_TOKEN_TYPES: [&str; 7] = [
    "variable",
    "parameter",
    "function",
    "type",
    "namespace",
    "property",
    "method",
];
pub(crate) const VARIABLE: u32 = 0;
pub(crate) const PARAMETER: u32 = 1;
pub(crate) const FUNCTION: u32 = 2;

pub(crate) struct SemanticToken {
    pub range: SourceRange,
    pub kind: u32,
}

/// One parse and one binding traversal, independent of the number of tokens.
/// Unsupported/ambiguous bindings are deliberately left to syntactic coloring.
pub(crate) fn semantic_tokens(source: &str, language: Language) -> Vec<SemanticToken> {
    let mut tokens = match language {
        Language::C => super::c::semantic_tokens(source),
        Language::Cpp => crate::cpp::symbols::semantic_tokens(source),
    };
    tokens.sort_unstable_by_key(|token| {
        (
            token.range.span.line,
            token.range.span.column,
            token.range.length,
            token.kind,
        )
    });
    tokens.dedup_by_key(|token| (token.range.span.line, token.range.span.column));
    tokens
}

#[cfg(test)]
mod tests;
