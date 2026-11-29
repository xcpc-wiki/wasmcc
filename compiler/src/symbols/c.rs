use super::{CompletionCandidate, CompletionProbe, SourceRange, Symbol};
use crate::{Span, lexer, parser};
use bindings::{Bindings, Occurrences};
use completion::CompletionSnapshot;
use query::Query;

mod bindings;
mod completion;
mod declarations;
mod query;

pub(super) fn semantic_tokens(source: &str) -> Vec<super::SemanticToken> {
    let Ok(unit) = crate::source::preprocess(source, crate::Language::C, true) else {
        return Vec::new();
    };
    let Ok(tokens) = lexer::from_preprocessed(unit.tokens) else {
        return Vec::new();
    };
    let Ok(parsed) = parser::parse_symbols(tokens.clone()) else {
        return Vec::new();
    };
    let mut bindings = Bindings::new(Span { line: 0, column: 0 });
    bindings.semantic = Some(Vec::new());
    bindings.translation_unit(&parsed, &tokens);
    let spelling: std::collections::HashSet<_> = tokens
        .iter()
        .filter_map(|token| {
            if let lexer::Kind::Word(name) = &token.kind {
                (token.source_length == name.len() && token.source_length > 0).then_some((
                    token.span.line,
                    token.span.column,
                    name.len(),
                ))
            } else {
                None
            }
        })
        .collect();
    let mut semantic = bindings.semantic.unwrap();
    semantic.retain(|token| {
        spelling.contains(&(
            token.range.span.line,
            token.range.span.column,
            token.range.length,
        ))
    });
    semantic
        .into_iter()
        .filter_map(|mut token| {
            token.range.span = unit.origins.to_main(token.range.span)?;
            Some(token)
        })
        .collect()
}
// Queries use the compiler's C grammar, retaining only reliable block prefixes
// when a later statement fails. Unsupported syntax is never interpreted as a
// declaration; neither code generation nor a main function is required.
pub(super) fn find(source: &str, position: Span) -> Option<Symbol> {
    let query = Query::parse(source, position)?;
    let selected = query.resolve()?;
    Some(Symbol {
        definition: project(&query.origins, selected.definition)?,
        occurrence: project(&query.origins, selected.occurrence)?,
        declaration: selected.declaration.display(selected.name, &query.tokens),
    })
}

pub(super) fn hover(source: &str, position: Span) -> Option<(String, SourceRange)> {
    let query = Query::parse(source, position)?;
    let mut bindings = Bindings::new(query.target);
    bindings.translation_unit(&query.unit, &query.tokens);
    if let Some(selected) = bindings.result {
        return Some((
            selected.declaration.display(selected.name, &query.tokens)?,
            project(&query.origins, selected.occurrence)?,
        ));
    }
    None
}

pub(super) fn occurrences(
    source: &str,
    position: Span,
    include_declarations: bool,
) -> Vec<SourceRange> {
    let Some(query) = Query::parse(source, position) else {
        return Vec::new();
    };
    let Some(selected) = query.resolve() else {
        return Vec::new();
    };
    let mut bindings = Bindings::new(query.target);
    bindings.occurrences = Some(Occurrences {
        name: selected.name,
        definition: selected.definition.span,
        ranges: Vec::new(),
        ambiguous: false,
        include_declarations,
    });
    bindings.translation_unit(&query.unit, &query.tokens);
    let occurrences = bindings.occurrences.unwrap();
    if occurrences.ambiguous {
        return Vec::new();
    }
    let mut ranges = occurrences.ranges;
    ranges.sort_unstable_by_key(|range| (range.span.line, range.span.column, range.length));
    ranges.dedup_by_key(|range| (range.span.line, range.span.column, range.length));
    ranges
        .into_iter()
        .filter_map(|range| project(&query.origins, range))
        .collect()
}

pub(super) fn complete(probe: &CompletionProbe<'_>) -> Vec<CompletionCandidate> {
    let Ok(unit) = crate::source::preprocess(&probe.source, crate::Language::C, true) else {
        return Vec::new();
    };
    let Some(position) = unit.origins.from_main(probe.position) else {
        return Vec::new();
    };
    let Ok(tokens) = lexer::from_preprocessed(unit.tokens) else {
        return Vec::new();
    };
    let Ok(unit) = parser::parse_symbols(tokens.clone()) else {
        return Vec::new();
    };
    let mut bindings = Bindings::new(position);
    bindings.completion = Some(CompletionSnapshot {
        tokens: &tokens,
        prefix: probe.prefix,
        candidates: None,
    });
    bindings.translation_unit(&unit, &tokens);
    if let Some(candidates) = bindings.completion.take().unwrap().candidates {
        return candidates;
    }

    // Retry only the expression hole, using the same parser and scope traversal.
    // Keep the current full document's signatures: truncation must neither lose
    // forward functions nor make an ambiguous function name appear unique.
    let Some(fallback) = probe.fallback() else {
        return Vec::new();
    };
    let Ok(fallback_unit) = crate::source::preprocess(&fallback, crate::Language::C, true) else {
        return Vec::new();
    };
    let Some(fallback_position) = fallback_unit.origins.from_main(probe.position) else {
        return Vec::new();
    };
    let Ok(fallback_tokens) = lexer::from_preprocessed(fallback_unit.tokens) else {
        return Vec::new();
    };
    let Ok(fallback_unit) = parser::parse_symbols(fallback_tokens.clone()) else {
        return Vec::new();
    };
    let mut bindings = Bindings::new(fallback_position);
    bindings.completion = Some(CompletionSnapshot {
        tokens: &tokens,
        prefix: probe.prefix,
        candidates: None,
    });
    bindings.register_functions(&unit, &tokens);
    bindings.visit_declarations(&fallback_unit, &fallback_tokens);
    bindings.completion.unwrap().candidates.unwrap_or_default()
}

fn project(origins: &crate::source::SourceMap, mut range: SourceRange) -> Option<SourceRange> {
    range.span = origins.to_main(range.span)?;
    Some(range)
}

#[cfg(test)]
mod completion_tests;
#[cfg(test)]
mod definition_tests;
#[cfg(test)]
mod floating_tests;
#[cfg(test)]
mod native_tests;
#[cfg(test)]
mod occurrence_tests;
#[cfg(test)]
mod recovery_tests;
#[cfg(test)]
mod tests;
