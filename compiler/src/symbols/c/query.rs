use super::bindings::{Bindings, Selected};
use crate::{
    Span,
    lexer::{self, Kind, Token},
    parser::{self, TranslationUnit},
};

pub(super) struct Query {
    pub(super) tokens: Vec<Token>,
    pub(super) unit: TranslationUnit,
    pub(super) target: Span,
    pub(super) origins: crate::source::SourceMap,
}

impl Query {
    pub(super) fn parse(source: &str, position: Span) -> Option<Self> {
        let unit = crate::source::preprocess(source, crate::Language::C, true).ok()?;
        let position = unit.origins.from_main(position)?;
        let tokens = lexer::from_preprocessed(unit.tokens).ok()?;
        let target = tokens.iter().find_map(|token| match &token.kind {
            Kind::Word(_)
                if token.source_length > 0
                    && token.span.line == position.line
                    && position.column >= token.span.column
                    && position.column <= token.span.column + token.source_length =>
            {
                Some(token.span)
            }
            _ => None,
        })?;
        let parsed = parser::parse_symbols(tokens.clone()).ok()?;
        Some(Self {
            tokens,
            unit: parsed,
            target,
            origins: unit.origins,
        })
    }

    pub(super) fn resolve(&self) -> Option<Selected<'_>> {
        let mut bindings = Bindings::new(self.target);
        bindings.translation_unit(&self.unit, &self.tokens);
        bindings.result
    }
}
