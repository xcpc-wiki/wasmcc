//! Completion token selection, candidate rendering, and visible-scope snapshots.
use super::super::type_queries::TypeQueries;
use super::{
    Query, parser,
    ranges::{declaration_text, same_span},
    token,
};
use crate::{
    Span,
    symbols::{COMPLETION_MARKER, CompletionCandidate, SourceRange},
};
use std::collections::HashSet;

pub(super) fn completion_token(tokens: &[token::Token], position: Span) -> Option<usize> {
    tokens.iter().position(|token| {
        token.kind == 0
            && token.text == COMPLETION_MARKER
            && token.source_length == COMPLETION_MARKER.len()
            && same_span(token.span, position)
    })
}

pub(super) fn completion_items(
    bindings: Vec<(String, SourceRange, u8)>,
    source: &str,
    tokens: &[token::Token],
    metadata: &parser::SymbolMetadata,
    types: Option<&TypeQueries>,
) -> Vec<CompletionCandidate> {
    bindings
        .into_iter()
        .map(|(label, location, kind)| {
            completion_item(label, location, kind, source, tokens, metadata, types)
        })
        .collect()
}

pub(super) fn completion_item(
    label: String,
    location: SourceRange,
    kind: u8,
    source: &str,
    tokens: &[token::Token],
    metadata: &parser::SymbolMetadata,
    types: Option<&TypeQueries>,
) -> CompletionCandidate {
    let detail = metadata
        .declarations
        .get(&(location.span.line, location.span.column))
        .and_then(|ranges| {
            declaration_text(
                source,
                tokens,
                ranges,
                types.and_then(|types| types.auto_replacement(location.span)),
            )
        });
    CompletionCandidate {
        label,
        detail,
        kind,
    }
}

impl Query<'_> {
    pub(super) fn snapshot(&mut self, at: Span) {
        self.snapshot_namespace(at, None);
    }

    pub(super) fn snapshot_namespace(&mut self, at: Span, namespace: Option<&str>) {
        let mut seen = HashSet::new();
        let mut bindings = Vec::new();
        for scope in self.scopes.iter().rev().filter(|_| namespace.is_none()) {
            for (name, binding) in scope {
                if !name.contains("::")
                    && name.starts_with(self.completion_prefix)
                    && !(std::ptr::eq(scope, &self.scopes[0])
                        && binding
                            .location()
                            .is_some_and(|range| !super::ranges::before(range.span, at)))
                    && seen.insert(name.as_str())
                {
                    if let Some(location) = binding.location() {
                        let kind = if self
                            .parameter_types
                            .contains_key(&(location.span.line, location.span.column))
                        {
                            3
                        } else {
                            6
                        };
                        bindings.push((name.clone(), location.clone(), kind));
                    }
                }
            }
        }
        let namespace_prefix =
            namespace.map(|namespace| format!("{}::", namespace.trim_start_matches("::")));
        if let Some(namespace) = namespace {
            let prefix = namespace_prefix.as_deref().unwrap();
            let root = namespace
                .trim_start_matches("::")
                .split("::")
                .next()
                .unwrap_or(namespace);
            if !namespace.starts_with("::")
                && self
                    .scopes
                    .iter()
                    .skip(1)
                    .any(|scope| scope.contains_key(root))
            {
                self.completion = Some(Vec::new());
                return;
            }
            for (name, binding) in &self.scopes[0] {
                if let Some(leaf) = name
                    .strip_prefix(prefix)
                    .filter(|name| super::ranges::identifier(name))
                {
                    if leaf.starts_with(self.completion_prefix) && seen.insert(leaf) {
                        if let Some(location) = binding
                            .location()
                            .filter(|range| super::ranges::before(range.span, at))
                        {
                            let kind = if self
                                .parameter_types
                                .contains_key(&(location.span.line, location.span.column))
                            {
                                3
                            } else {
                                6
                            };
                            bindings.push((leaf.to_string(), location.clone(), kind));
                        }
                    }
                }
            }
        }
        let names = self
            .function_catalog
            .into_iter()
            .flat_map(|catalog| catalog.keys().copied())
            .chain(
                self.functions
                    .keys()
                    .copied()
                    .filter(|_| self.function_catalog.is_none()),
            );
        for name in names {
            let label = match namespace_prefix.as_deref() {
                Some(prefix) => name.strip_prefix(prefix),
                None => Some(name).filter(|name| !name.contains("::")),
            };
            let Some(label) = label.filter(|name| super::ranges::identifier(name)) else {
                continue;
            };
            if label.starts_with(self.completion_prefix) && seen.insert(label) {
                if let Some(location) = self.resolve(name, at) {
                    bindings.push((label.to_owned(), location, 3));
                }
            }
        }
        self.completion = Some(bindings);
    }
}
