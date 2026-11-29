//! Source-level binding queries shared by navigation, occurrences and completion.
//! Keep this separate from code generation: querying a symbol must not require
//! an executable entry point or emit an unused Wasm module.

use crate::{Language, Span};

mod c;
mod completion;
pub(crate) use completion::completion_probe;
mod literals;
pub(crate) use literals::hover as literal_hover;
pub(crate) mod operators;
pub(crate) use operators::hover as operator_hover;
pub(crate) mod semantic;

pub(crate) use semantic::{SEMANTIC_TOKEN_TYPES, SemanticToken, semantic_tokens};

#[derive(Clone, Debug)]
pub(crate) struct SourceRange {
    pub span: Span,
    pub length: usize,
}

#[derive(Clone, Copy)]
pub(super) enum OccurrenceRole {
    Declaration,
    Reference,
}

#[derive(Clone, Debug)]
pub(crate) struct Symbol {
    pub definition: SourceRange,
    pub occurrence: SourceRange,
    pub declaration: Option<String>,
}

pub(crate) fn find(source: &str, language: Language, position: Span) -> Option<Symbol> {
    match language {
        Language::C => c::find(source, position),
        Language::Cpp => crate::cpp::symbols::find(source, position),
    }
}

pub(crate) fn hover(
    source: &str,
    language: Language,
    position: Span,
) -> Option<(Option<String>, SourceRange)> {
    match language {
        Language::C => {
            c::hover(source, position).map(|(declaration, range)| (Some(declaration), range))
        }
        Language::Cpp => crate::cpp::symbols::hover(source, position),
    }
}

pub(crate) fn occurrences(
    source: &str,
    language: Language,
    position: Span,
    include_declarations: bool,
) -> Vec<SourceRange> {
    match language {
        Language::C => c::occurrences(source, position, include_declarations),
        Language::Cpp => crate::cpp::symbols::occurrences(source, position, include_declarations),
    }
}

pub(crate) const COMPLETION_MARKER: &str = "__wasmcc_completion_cursor";

pub(crate) struct CompletionCandidate {
    pub label: String,
    pub detail: Option<String>,
    pub kind: u8,
}

pub(crate) struct CompletionProbe<'a> {
    pub original: &'a str,
    pub source: String,
    prefix_end: usize,
    pub position: Span,
    pub prefix: &'a str,
    pub range: SourceRange,
}

pub(crate) struct Completion {
    pub range: SourceRange,
    pub items: Vec<CompletionCandidate>,
}

pub(crate) fn complete(source: &str, language: Language, position: Span) -> Option<Completion> {
    let probe = completion_probe(source, position)?;
    Some(match language {
        Language::C => {
            let items = c::complete(&probe);
            Completion::lexical(probe.range, items)
        }
        Language::Cpp => crate::cpp::symbols::CompletionRequest::new(probe).lexical(),
    })
}

impl Completion {
    pub(crate) fn lexical(range: SourceRange, mut items: Vec<CompletionCandidate>) -> Self {
        items.sort_unstable_by(|a, b| {
            a.label
                .cmp(&b.label)
                .then(a.kind.cmp(&b.kind))
                .then(a.detail.cmp(&b.detail))
        });
        items.dedup_by(|a, b| a.label == b.label);
        Self { range, items }
    }
}
