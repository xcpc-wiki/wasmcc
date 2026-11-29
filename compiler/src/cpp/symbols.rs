//! Declaration binding over the complete preprocessed C++ translation unit.
//! Internal coordinates belong to that unit; public ranges belong to the editor.
use super::{parser, token, type_queries::TypeQueries};
use crate::{
    Span,
    symbols::{Completion, CompletionCandidate, CompletionProbe, SourceRange, Symbol},
};
use parser::{Function, Program};
use std::{cell::OnceCell, collections::HashMap};

mod binding;
mod completion;
pub(super) mod ranges;
mod traversal;

use completion::{completion_item, completion_items, completion_token};
use ranges::{declaration_text, identifier, same_span};

#[cfg(test)]
mod auto_tests;
#[cfg(test)]
mod completion_tests;
#[cfg(test)]
mod declaration_tests;
#[cfg(test)]
mod occurrence_tests;
#[cfg(test)]
mod recovery_tests;
#[cfg(test)]
mod tests;

/// Shared preparation for lexical, callable and class queries. Keep source
/// spelling, AST coordinates and origin projection attached to the same unit.
pub(super) struct Prepared {
    pub unit: crate::source::TranslationUnit,
    pub program: Program,
    pub metadata: parser::SymbolMetadata,
    types: OnceCell<TypeQueries>,
}

impl Prepared {
    pub fn new(source: &str) -> Option<Self> {
        let mut unit = crate::source::preprocess(source, crate::Language::Cpp, true).ok()?;
        let (program, metadata) = parser::parse_for_symbols(&mut unit.tokens).ok()?;
        Some(Self {
            unit,
            program,
            metadata,
            types: OnceCell::new(),
        })
    }

    pub fn main_range(&self, range: SourceRange) -> Option<SourceRange> {
        Some(SourceRange {
            span: self.unit.origins.to_main(range.span)?,
            length: range.length,
        })
    }

    pub fn types(&self) -> &TypeQueries {
        self.types
            .get_or_init(|| TypeQueries::from_program(&self.program, &self.metadata))
    }

    fn auto_types(&self) -> Option<&TypeQueries> {
        self.unit
            .tokens
            .iter()
            .any(|token| token.kind == 0 && token.text == "auto")
            .then(|| self.types())
    }
}

pub(crate) fn find(source: &str, position: Span) -> Option<Symbol> {
    let prepared = Prepared::new(source)?;
    let symbol = find_prepared(&prepared, position, true)?;
    Some(Symbol {
        definition: prepared.main_range(symbol.definition)?,
        occurrence: prepared.main_range(symbol.occurrence)?,
        declaration: symbol.declaration,
    })
}

pub(crate) fn hover(source: &str, position: Span) -> Option<(Option<String>, SourceRange)> {
    let prepared = Prepared::new(source)?;
    let symbol = find_prepared(&prepared, position, false)?;
    Some((symbol.declaration, prepared.main_range(symbol.occurrence)?))
}

fn find_prepared(prepared: &Prepared, position: Span, resolve_calls: bool) -> Option<Symbol> {
    with_query(prepared, position, true, |query, program, metadata| {
        // A direct call can select a different declaration from lexical
        // binding. Keep lexical navigation when lowering has no call fact.
        if resolve_calls && query.selected_call {
            let types = prepared.types();
            if let Some(declaration) = types.call_declaration(query.selected.span) {
                let declaration = declaration?;
                let function = program
                    .functions
                    .iter()
                    .find(|function| same_span(function.span, declaration))?;
                query.answer = Some(query.location(function.name.split('<').next()?, declaration)?);
            }
        }
        let definition = query.answer.take().or_else(|| {
            if query.selected.text != "auto" {
                return None;
            }
            let mut declarations = metadata.declarations.iter().filter(|(key, ranges)| {
                // A function's first range is its return type/name, not
                // its parameters; parameter auto binds to its own declaration.
                ranges
                    .iter()
                    .take(if metadata.parameter_types.contains_key(*key) {
                        1
                    } else {
                        ranges.len()
                    })
                    .any(|range| {
                        query.tokens[range.clone()].iter().any(|token| {
                            token.text == "auto" && same_span(token.span, query.selected.span)
                        })
                    })
            });
            let (&(line, column), _) = declarations.next()?;
            if declarations.next().is_some() {
                return None;
            }
            let name = query
                .tokens
                .iter()
                .find(|token| token.span.line == line && token.span.column == column)?;
            Some(SourceRange {
                span: name.span,
                length: name.source_length,
            })
        })?;
        let declaration = if let Some(function) = program
            .functions
            .iter()
            .find(|function| same_span(function.span, definition.span))
        {
            metadata
                .declarations
                .get(&(function.span.line, function.span.column))
                .filter(|ranges| {
                    ranges.iter().all(|range| {
                        query.tokens[range.clone()]
                            .iter()
                            .all(|token| token.span.line > 0)
                    })
                })
                .map(|_| {
                    super::function_hints::function_declaration(prepared, function, query.types)
                })
        } else {
            metadata
                .declarations
                .get(&(definition.span.line, definition.span.column))
                .and_then(|ranges| {
                    declaration_text(
                        &prepared.unit.text,
                        query.tokens,
                        ranges,
                        query
                            .types
                            .and_then(|types| types.auto_replacement(definition.span)),
                    )
                })
        };
        Some(Symbol {
            definition,
            occurrence: SourceRange {
                span: query.selected.span,
                length: query.selected.text.chars().count(),
            },
            declaration,
        })
    })?
}

pub(crate) fn occurrences(
    source: &str,
    position: Span,
    include_declarations: bool,
) -> Vec<SourceRange> {
    let Some(prepared) = Prepared::new(source) else {
        return Vec::new();
    };
    with_query(&prepared, position, false, |query, program, _| {
        let Some(binding) = query.answer.take() else {
            return Vec::new();
        };
        // Resolve first, then reuse the same AST and scope traversal to collect
        // occurrences of that declaration identity, not just its spelling.
        query.occurrences = Some(Occurrences {
            target: binding,
            ranges: Vec::new(),
            include_declarations,
        });
        query.visit(program);
        let mut ranges: Vec<_> = query
            .occurrences
            .take()
            .unwrap()
            .ranges
            .into_iter()
            .filter_map(|range| prepared.main_range(range))
            .collect();
        ranges.sort_unstable_by_key(|range| (range.span.line, range.span.column, range.length));
        ranges.dedup_by(|a, b| same_span(a.span, b.span) && a.length == b.length);
        ranges
    })
    .unwrap_or_default()
}

/// The two completion projections share parsed input, but recover independently.
pub(crate) struct CompletionRequest<'a> {
    pub(super) probe: CompletionProbe<'a>,
    pub(super) primary: Option<(Prepared, usize)>,
    fallback: OnceCell<Option<(Prepared, usize)>>,
}

impl<'a> CompletionRequest<'a> {
    pub(crate) fn new(probe: CompletionProbe<'a>) -> Self {
        let primary = Self::prepare(&probe.source, probe.position);
        Self {
            probe,
            primary,
            fallback: OnceCell::new(),
        }
    }

    fn prepare(source: &str, position: Span) -> Option<(Prepared, usize)> {
        let prepared = Prepared::new(source)?;
        let position = prepared.unit.origins.from_main(position)?;
        let selected = completion_token(&prepared.unit.tokens, position)?;
        Some((prepared, selected))
    }

    pub(super) fn fallback(&self) -> Option<&(Prepared, usize)> {
        self.fallback
            .get_or_init(|| Self::prepare(&self.probe.fallback()?, self.probe.position))
            .as_ref()
    }

    pub(crate) fn lexical(&self) -> Completion {
        Completion::lexical(self.probe.range.clone(), self.lexical_items())
    }

    fn lexical_items(&self) -> Vec<CompletionCandidate> {
        let probe = &self.probe;
        let Some((prepared, selected_index)) = self.primary.as_ref() else {
            return Vec::new();
        };
        if probe.range.length != 0 {
            let Ok(original) = crate::source::preprocess(probe.original, crate::Language::Cpp, true)
            else {
                return Vec::new();
            };
            if !original.tokens.iter().any(|token| {
                token.kind == 0
                    && identifier(&token.text)
                    && token.source_length == probe.range.length
                    && original
                        .origins
                        .to_main(token.span)
                        .is_some_and(|span| same_span(span, probe.position))
            }) {
                return Vec::new();
            }
        }
        let tokens = &prepared.unit.tokens;
        let program = &prepared.program;
        let metadata = &prepared.metadata;
        let mut query = Query::new(tokens, &tokens[*selected_index], program, metadata);
        query.types = prepared.auto_types();
        query.completing = true;
        query.completion_prefix = probe.prefix;
        query.visit(program);
        if let Some(bindings) = query.completion.take() {
            return completion_items(bindings, &prepared.unit.text, tokens, metadata, query.types);
        }
        if query.completion_blocked {
            return Vec::new();
        }
        let Some((fallback_prepared, selected_index)) = self.fallback() else {
            return Vec::new();
        };
        // Keep the full-document function catalog when recovering an expression.
        let catalog: HashMap<_, _> = query
            .functions
            .keys()
            .map(|&name| (name, query.function(name)))
            .collect();
        let fallback_tokens = &fallback_prepared.unit.tokens;
        let fallback_program = &fallback_prepared.program;
        let fallback_metadata = &fallback_prepared.metadata;
        let mut fallback = Query::new(
            fallback_tokens,
            &fallback_tokens[*selected_index],
            fallback_program,
            fallback_metadata,
        );
        fallback.types = fallback_prepared.auto_types();
        fallback.completing = true;
        fallback.completion_prefix = probe.prefix;
        fallback.function_catalog = Some(&catalog);
        fallback.visit(fallback_program);
        let Some(bindings) = fallback.completion.take() else {
            return Vec::new();
        };
        bindings
            .into_iter()
            .map(|(label, location, kind)| {
                let (prepared, types) = if kind == 3 {
                    (prepared, query.types)
                } else {
                    (fallback_prepared, fallback.types)
                };
                completion_item(
                    label,
                    location,
                    kind,
                    &prepared.unit.text,
                    &prepared.unit.tokens,
                    &prepared.metadata,
                    types,
                )
            })
            .collect()
    }
}

pub(crate) fn semantic_tokens(source: &str) -> Vec<crate::symbols::SemanticToken> {
    let Some(prepared) = Prepared::new(source) else {
        return Vec::new();
    };
    let tokens = &prepared.unit.tokens;
    let program = &prepared.program;
    let metadata = &prepared.metadata;
    let Some(selected) = tokens.first() else {
        return Vec::new();
    };
    let mut query = Query::new(&tokens, selected, &program, &metadata);
    query.semantic = Some(Semantic {
        locations: tokens
            .iter()
            .enumerate()
            .filter_map(|(index, token)| {
                (token.kind == 0
                    && token.source_length == token.text.len()
                    && token.source_length > 0
                    && token.span.line > 0
                    && identifier(&token.text))
                .then_some(((token.span.line, token.span.column), index))
            })
            .collect(),
        kinds: HashMap::new(),
        declaration_kind: crate::symbols::semantic::VARIABLE,
        tokens: Vec::new(),
    });
    query.visit(program);
    query
        .semantic
        .unwrap()
        .tokens
        .into_iter()
        .filter_map(|mut token| {
            token.range = prepared.main_range(token.range)?;
            Some(token)
        })
        .collect()
}

struct Semantic {
    locations: HashMap<(usize, usize), usize>,
    kinds: HashMap<(usize, usize), u32>,
    declaration_kind: u32,
    tokens: Vec<crate::symbols::SemanticToken>,
}

fn with_query<R>(
    prepared: &Prepared,
    position: Span,
    infer_types: bool,
    result: impl FnOnce(&mut Query<'_>, &Program, &parser::SymbolMetadata) -> R,
) -> Option<R> {
    let position = prepared.unit.origins.from_main(position)?;
    let tokens = &prepared.unit.tokens;
    let selected_index = tokens.iter().position(|token| {
        token.kind == 0
            && token.source_length > 0
            && identifier(&token.text)
            && token.span.line == position.line
            && token.span.column <= position.column
            && position.column <= token.span.column + token.source_length
    })?;
    let program = &prepared.program;
    let metadata = &prepared.metadata;
    let selected = &tokens[selected_index];
    let mut query = Query::new(tokens, selected, program, metadata);
    if infer_types {
        query.types = prepared.auto_types();
    }
    query.visit(program);
    Some(result(&mut query, program, metadata))
}

struct Occurrences {
    target: SourceRange,
    ranges: Vec<SourceRange>,
    include_declarations: bool,
}

enum Binding {
    Declaration(Option<SourceRange>),
    Imported(Option<SourceRange>),
}

impl Binding {
    fn location(&self) -> Option<&SourceRange> {
        match self {
            Self::Declaration(location) | Self::Imported(location) => location.as_ref(),
        }
    }
}

struct Query<'a> {
    tokens: &'a [token::Token],
    selected: &'a token::Token,
    functions: HashMap<&'a str, Vec<&'a Function>>,
    parameter_types: &'a HashMap<(usize, usize), Vec<String>>,
    scope_aliases: &'a HashMap<(usize, usize), String>,
    allow_functions: bool,
    // A missing location is still a binding: unsupported declarations must
    // shadow outer names rather than accidentally navigating through them.
    scopes: Vec<HashMap<String, Binding>>,
    answer: Option<SourceRange>,
    selected_call: bool,
    // None on definition/hover queries: they never allocate occurrence lists.
    occurrences: Option<Occurrences>,
    completing: bool,
    completion_prefix: &'a str,
    in_body: bool,
    completion_blocked: bool,
    completion: Option<Vec<(String, SourceRange, u8)>>,
    function_catalog: Option<&'a HashMap<&'a str, Option<SourceRange>>>,
    semantic: Option<Semantic>,
    types: Option<&'a TypeQueries>,
}

impl<'a> Query<'a> {
    fn new(
        tokens: &'a [token::Token],
        selected: &'a token::Token,
        program: &'a Program,
        metadata: &'a parser::SymbolMetadata,
    ) -> Self {
        let mut functions: HashMap<&str, Vec<&Function>> = HashMap::new();
        for function in &program.functions {
            let name = function.name.split('<').next().unwrap();
            functions.entry(name).or_default().push(function);
        }
        Self {
            tokens,
            selected,
            functions,
            parameter_types: &metadata.parameter_types,
            scope_aliases: &metadata.scope_aliases,
            allow_functions: true,
            scopes: Vec::new(),
            answer: None,
            selected_call: false,
            occurrences: None,
            completing: false,
            completion_prefix: "",
            in_body: false,
            completion_blocked: false,
            completion: None,
            function_catalog: None,
            semantic: None,
            types: None,
        }
    }
}
