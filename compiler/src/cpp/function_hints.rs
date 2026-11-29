//! Source-driven signatures over the same translation unit as compilation.
//! Positions/ranges use one-based Unicode scalar columns; protocol UTF-16 conversion
//! belongs to the LSP adapter. Parameter labels are complete display strings.
use super::{
    parser,
    symbols::{CompletionRequest, Prepared},
    token,
};
use crate::{
    Span,
    symbols::{Completion, CompletionCandidate, SourceRange},
};
use parser::{Expr, ExprKind};
use std::collections::HashMap;

mod calls;
mod classes;
pub(crate) use classes::hover as class_hover;
mod declarations;
mod hover;
#[cfg(test)]
mod hover_tests;
mod query;
#[cfg(test)]
mod tests;
mod traversal;

#[derive(Clone, Debug)]
pub(crate) struct Signature {
    pub label: String,
    /// Byte offset of the parameter list within `label`.
    pub parameter_start: usize,
    pub parameters: Vec<String>,
}

#[derive(Debug)]
pub(crate) struct SignatureHelp {
    pub signatures: Vec<Signature>,
    pub active_signature: usize,
    pub active_parameter: usize,
}

pub(crate) struct Hover {
    pub range: SourceRange,
    pub declaration: String,
}

pub(super) fn offset(source: &str, target: Span) -> Option<usize> {
    let mut span = Span { line: 1, column: 1 };
    for (index, character) in source.char_indices() {
        if (span.line, span.column) == (target.line, target.column) {
            return Some(index);
        }
        if character == '\n' {
            span.line += 1;
            span.column = 1;
        } else {
            span.column += 1;
        }
    }
    ((span.line, span.column) == (target.line, target.column)).then_some(source.len())
}

fn selected(tokens: &[token::Token], position: Span) -> Option<usize> {
    tokens.iter().position(|token| {
        token.kind == 0
            && token.source_length > 0
            && token
                .text
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
            && token.span.line == position.line
            && token.span.column <= position.column
            && position.column <= token.span.column + token.source_length
    })
}

fn resolve(
    source: &str,
    position: Span,
    completing: bool,
    prefix: &str,
) -> Option<(Vec<declarations::Callable>, bool)> {
    let prepared = Prepared::new(source)?;
    let position = prepared.unit.origins.from_main(position)?;
    resolve_prepared(&prepared, position, completing, prefix)
}

fn resolve_prepared(
    prepared: &Prepared,
    position: Span,
    completing: bool,
    prefix: &str,
) -> Option<(Vec<declarations::Callable>, bool)> {
    let selected = selected(&prepared.unit.tokens, position)?;
    resolve_selected(prepared, selected, completing, prefix)
}

fn resolve_selected(
    prepared: &Prepared,
    selected: usize,
    completing: bool,
    prefix: &str,
) -> Option<(Vec<declarations::Callable>, bool)> {
    let mut query = query::Query::new(prepared, selected, completing);
    query.completion_prefix = prefix;
    query.visit();
    Some((query.answer?, query.member))
}

pub(crate) fn hover(source: &str, position: Span) -> Option<Hover> {
    hover::hover(source, position)
}

/// Render a reliably bound source callable without repeating parsing/lowering.
pub(super) fn function_declaration(
    prepared: &Prepared,
    function: &parser::Function,
    types: Option<&super::type_queries::TypeQueries>,
) -> String {
    let mut query = query::Query::new(prepared, 0, false);
    query.known_types = types;
    query
        .function(function, None, &HashMap::new())
        .signature
        .label
}

/// Returns `(completion, exclusive)`: member contexts are authoritative even
/// when empty. Namespace contexts merge with lexical declaration completion,
/// which supplies namespace objects as well as callables.
pub(crate) fn complete_with_context(request: &CompletionRequest<'_>) -> Option<(Completion, bool)> {
    let probe = &request.probe;
    let (prepared, index) = request.primary.as_ref()?;
    let tokens = &prepared.unit.tokens;
    let exclusive = *index > 0 && matches!(tokens[*index - 1].text.as_str(), "." | "->");
    let result = resolve_selected(prepared, *index, true, probe.prefix).or_else(|| {
        let (prepared, index) = request.fallback()?;
        resolve_selected(prepared, *index, true, probe.prefix)
    });
    let Some((functions, member)) = result else {
        return exclusive.then_some((
            Completion {
                range: probe.range.clone(),
                items: Vec::new(),
            },
            true,
        ));
    };
    let mut grouped: std::collections::BTreeMap<String, Vec<String>> =
        std::collections::BTreeMap::new();
    for function in functions {
        if function.name.starts_with(probe.prefix) {
            grouped
                .entry(function.name)
                .or_default()
                .push(function.signature.label);
        }
    }
    let items = grouped
        .into_iter()
        .map(|(label, mut signatures)| {
            signatures.sort();
            signatures.dedup();
            CompletionCandidate {
                label,
                detail: Some(signatures.join("\n")),
                kind: if member { 2 } else { 3 },
            }
        })
        .collect();
    Some((
        Completion {
            range: probe.range.clone(),
            items,
        },
        exclusive,
    ))
}

pub(crate) fn signature_help(source: &str, position: Span) -> Option<SignatureHelp> {
    let prepared = Prepared::new(source)?;
    let translated_position = prepared.unit.origins.from_main(position)?;
    let (callee, parameter) = calls::active_call(
        &prepared.unit.text,
        &prepared.unit.tokens,
        translated_position,
    )?;
    let result = resolve_prepared(&prepared, callee, false, "").or_else(|| {
        let probe = crate::symbols::completion_probe(source, position)?;
        let callee = prepared.unit.origins.to_main(callee)?;
        resolve(&probe.fallback()?, callee, false, "")
    })?;
    let functions = result.0;
    if functions.is_empty() {
        return None;
    }
    let active_signature = functions
        .iter()
        .position(|function| function.variadic || parameter < function.signature.parameters.len())
        .unwrap_or(0);
    Some(SignatureHelp {
        signatures: functions
            .into_iter()
            .map(|function| function.signature)
            .collect(),
        active_signature,
        active_parameter: parameter,
    })
}
