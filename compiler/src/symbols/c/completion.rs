use super::super::{COMPLETION_MARKER, CompletionCandidate};
use super::{bindings::Bindings, declarations::Declaration};
use crate::{
    Span,
    lexer::{Kind, Token},
};

pub(super) struct CompletionSnapshot<'a> {
    // Original full-source tokens prove the expression marker was not invented
    // by recovery and retain function declaration spelling during fallback.
    pub(super) tokens: &'a [Token],
    pub(super) prefix: &'a str,
    pub(super) candidates: Option<Vec<CompletionCandidate>>,
}

impl Bindings<'_> {
    pub(super) fn completion_expression(&mut self, name: &str, span: Span) {
        if name != COMPLETION_MARKER || !self.at_target(span) {
            return;
        }
        let Some(completion) = &mut self.completion else {
            return;
        };
        if !completion.tokens.iter().any(|token| {
            token.source_length > 0
                && token.span.line == span.line
                && token.span.column == span.column
                && matches!(&token.kind, Kind::Word(word) if word == COMPLETION_MARKER)
        }) {
            return;
        }
        let mut seen = std::collections::HashSet::new();
        let mut candidates = Vec::new();
        for scope in self.scopes.iter().rev() {
            for binding in scope {
                // Unknown/ambiguous declarations hide the same outer name even
                // though they cannot themselves provide a completion item.
                if !binding.name.starts_with(completion.prefix) || !seen.insert(binding.name) {
                    continue;
                }
                let Some((definition, declaration)) = &binding.definition else {
                    continue;
                };
                if !declaration.visible_at(definition.span, span) {
                    continue;
                }
                candidates.push(CompletionCandidate {
                    label: binding.name.to_owned(),
                    detail: declaration.display(binding.name, completion.tokens),
                    kind: match declaration {
                        Declaration::Function(_) => 3,
                        Declaration::Variable(_) | Declaration::FileObject(_) | Declaration::Parameter(_) => 6,
                    },
                });
            }
        }
        completion.candidates = Some(candidates);
    }
}
