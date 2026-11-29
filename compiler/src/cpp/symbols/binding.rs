//! Declaration identities and lexical lookup over one translation unit.
use super::{
    Query, parser,
    ranges::{before, same_span},
};
use crate::{
    Span,
    symbols::{OccurrenceRole, SourceRange},
};
use parser::StmtKind;

impl Query<'_> {
    pub(super) fn selected(&self, name: &str, span: Span) -> bool {
        self.location(name, span)
            .is_some_and(|range| same_span(self.selected.span, range.span))
            && self.selected.text == name.rsplit("::").next().unwrap_or(name)
    }

    pub(super) fn interested(&self, name: &str, span: Span) -> bool {
        self.semantic.is_some()
            || self.selected(name, span)
            || (self.occurrences.is_some()
                && self.selected.text == name.rsplit("::").next().unwrap_or(name))
    }

    pub(super) fn occurrence(
        &mut self,
        name: &str,
        span: Span,
        binding: Option<SourceRange>,
        role: OccurrenceRole,
    ) {
        if self.semantic.is_some() {
            let Some(binding) = binding else { return };
            let Some(location) = self.location(name, span) else {
                return;
            };
            let semantic = self.semantic.as_mut().unwrap();
            if let Some(&kind) = semantic
                .kinds
                .get(&(binding.span.line, binding.span.column))
            {
                semantic.tokens.push(crate::symbols::SemanticToken {
                    range: location,
                    kind,
                });
            }
            return;
        }
        if self.occurrences.is_none() {
            self.answer = binding;
            return;
        }
        let Some(binding) = binding else {
            return;
        };
        let Some(location) = self.location(name, span) else {
            return;
        };
        let occurrences = self.occurrences.as_mut().unwrap();
        if same_span(occurrences.target.span, binding.span)
            && occurrences.target.length == binding.length
            && (occurrences.include_declarations || matches!(role, OccurrenceRole::Reference))
        {
            occurrences.ranges.push(location);
        }
    }

    pub(super) fn function(&self, name: &str) -> Option<SourceRange> {
        if self.semantic.is_some() {
            return self
                .functions
                .get(name)?
                .iter()
                .find_map(|function| self.location(name, function.span));
        }
        if let Some(catalog) = self.function_catalog {
            return catalog.get(name).cloned().flatten();
        }
        let candidates = self.functions.get(name)?;
        let first = candidates.first()?;
        let signature = self
            .parameter_types
            .get(&(first.span.line, first.span.column))?;
        if candidates.iter().any(|function| {
            !function.generics.is_empty()
                || function.name != name
                || function.span.line == 0
                || self
                    .parameter_types
                    .get(&(function.span.line, function.span.column))
                    != Some(signature)
                || function.params.len() != first.params.len()
                || function
                    .params
                    .iter()
                    .zip(&first.params)
                    .any(|(a, b)| a.ty.parameter_name() != b.ty.parameter_name() || a.ty.reference != b.ty.reference)
        }) || candidates
            .iter()
            .filter(|function| !matches!(function.body.kind, StmtKind::Empty))
            .count()
            > 1
        {
            return None;
        }
        let definition = candidates
            .iter()
            .find(|function| !matches!(function.body.kind, StmtKind::Empty))
            .unwrap_or(first);
        self.location(name, definition.span)
    }

    pub(super) fn resolve(&self, name: &str, at: Span) -> Option<SourceRange> {
        let plain = name.trim_start_matches("::");
        if !name.starts_with("::") {
            if let Some((root, _)) = plain.split_once("::") {
                if self
                    .scopes
                    .iter()
                    .skip(1)
                    .any(|scope| scope.contains_key(root))
                {
                    return None;
                }
            }
        }
        for (index, scope) in self
            .scopes
            .iter()
            .enumerate()
            .rev()
            .filter(|(index, _)| !name.starts_with("::") || *index == 0)
        {
            if let Some(binding) = scope.get(name.trim_start_matches("::")) {
                if index == 0
                    && binding
                        .location()
                        .is_some_and(|binding| !before(binding.span, at))
                {
                    continue;
                }
                return binding.location().cloned();
            }
        }
        if !self.allow_functions {
            return None;
        }
        self.function(plain)
    }
}
