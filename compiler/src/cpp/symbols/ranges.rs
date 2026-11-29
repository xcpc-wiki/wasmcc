//! Source spelling and ranges validated against original document tokens.
use super::{Query, token};
use crate::{Span, symbols::SourceRange};

// Ranges are recorded by the declaration grammar, not rediscovered from text.
// Only the selected binding is copied, retaining alias and qualifier spelling.
pub(in crate::cpp) fn declaration_text(
    source: &str,
    tokens: &[token::Token],
    ranges: &[std::ops::Range<usize>],
    auto_type: Option<&str>,
) -> Option<String> {
    let mut position = Span { line: 1, column: 1 };
    let mut byte_offset = 0;
    let mut offset = |target: Span| -> Option<usize> {
        if target.line == 0 || target.column == 0 || !before(position, target) {
            return None;
        }
        while !same_span(position, target) {
            let character = source.get(byte_offset..)?.chars().next()?;
            byte_offset += character.len_utf8();
            if character == '\n' {
                position.line += 1;
                position.column = 1;
            } else {
                position.column += 1;
            }
        }
        Some(byte_offset)
    };
    let mut declaration = String::new();
    for range in ranges {
        let spelling = tokens.get(range.clone())?;
        if spelling.is_empty() || spelling.iter().any(|token| token.span.line == 0) {
            return None;
        }
        let mut previous_end = None;
        for token in spelling {
            let start = offset(token.span)?;
            let end = offset(Span {
                line: token.span.line,
                column: token.span.column + token.source_length,
            })?;
            let original = source.get(start..end)?;
            let text = if token.text == "auto" && original == "auto" {
                auto_type.unwrap_or(original)
            } else {
                original
            };
            let separate = if let Some(end) = previous_end {
                start > end
            } else {
                !declaration.is_empty()
                    && !declaration.ends_with('(')
                    && !text.starts_with(')')
                    && !text.starts_with(',')
            };
            if separate {
                declaration.push(' ');
            }
            declaration.push_str(text);
            previous_end = Some(end);
        }
    }
    Some(declaration)
}

pub(super) fn identifier(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes
        .next()
        .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
        && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

pub(super) fn before(a: Span, b: Span) -> bool {
    (a.line, a.column) <= (b.line, b.column)
}

pub(super) fn same_span(a: Span, b: Span) -> bool {
    a.line == b.line && a.column == b.column
}

impl Query<'_> {
    pub(super) fn location(&self, name: &str, span: Span) -> Option<SourceRange> {
        let name = name.trim_start_matches("::");
        let mut parts = name.split("::").peekable();
        let leaf = name.rsplit("::").next()?;
        if !identifier(leaf) || span.line == 0 || span.column == 0 {
            return None;
        }
        let start = self
            .semantic
            .as_ref()
            .and_then(|semantic| semantic.locations.get(&(span.line, span.column)).copied())
            .or_else(|| {
                self.tokens
                    .iter()
                    .position(|token| same_span(token.span, span))
            })?;
        let mut index = start;
        if self.tokens[index].text != leaf {
            if self.tokens[index].text == "::" {
                index += 1;
            }
            while let Some(expected) = parts.next() {
                if self.tokens.get(index)?.text != expected {
                    return None;
                }
                if parts.peek().is_some() {
                    index += 1;
                    if self.tokens.get(index)?.text != "::" {
                        return None;
                    }
                    index += 1;
                }
            }
        }
        let token = self.tokens.get(index)?;
        (token.kind == 0 && token.source_length > 0 && token.text == leaf).then_some(SourceRange {
            span: token.span,
            length: token.source_length,
        })
    }
}
