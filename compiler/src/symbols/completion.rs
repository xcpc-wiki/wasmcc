use super::{COMPLETION_MARKER, CompletionProbe, SourceRange};
use crate::Span;

// A completion hole is an expression in the existing grammar, never a source
// of bindings. Both forms are parsed and scoped by the normal query walkers.
pub(crate) fn completion_probe(source: &str, position: Span) -> Option<CompletionProbe<'_>> {
    let cursor = byte_offset(source, position)?;
    let word = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_';
    let mut start = cursor;
    while start > 0 && word(source.as_bytes()[start - 1]) {
        start -= 1;
    }
    let mut end = cursor;
    while end < source.len() && word(source.as_bytes()[end]) {
        end += 1;
    }
    if start < end
        && !source.as_bytes()[start].is_ascii_alphabetic()
        && source.as_bytes()[start] != b'_'
    {
        return None;
    }
    let position = Span {
        line: position.line,
        column: position.column.checked_sub(cursor - start)?,
    };
    let mut normalized =
        String::with_capacity(source.len() - (end - start) + COMPLETION_MARKER.len());
    normalized.push_str(&source[..start]);
    normalized.push_str(COMPLETION_MARKER);
    let prefix_end = normalized.len();
    normalized.push_str(&source[end..]);
    Some(CompletionProbe {
        original: source,
        source: normalized,
        prefix_end,
        position,
        prefix: &source[start..cursor],
        range: SourceRange {
            span: position,
            length: end - start,
        },
    })
}

impl CompletionProbe<'_> {
    pub(crate) fn fallback(&self) -> Option<String> {
        let prefix_source = &self.source[..self.prefix_end];
        let position = self.position;
        let tokens = crate::cpp::scan_source(prefix_source).ok()?;
        let marker = tokens.get(tokens.len().checked_sub(2)?)?;
        // In a comment, literal, directive continuation, or joined token this is
        // not an expression hole with reliable source provenance.
        if marker.kind != 0
            || marker.text != COMPLETION_MARKER
            || marker.span.line != position.line
            || marker.span.column != position.column
        {
            return None;
        }
        let mut frames = Vec::new();
        let mut previous = "";
        for token in &tokens[..tokens.len() - 2] {
            if token.kind != 0 {
                previous = "";
                continue;
            }
            match token.text.as_str() {
                "(" => frames.push(Frame::Paren {
                    for_header: previous == "for",
                    semicolons: 0,
                    range: false,
                    ternaries: 0,
                }),
                "[" => frames.push(Frame::Bracket),
                "{" => {
                    let initializer =
                        previous == "=" || matches!(frames.last(), Some(Frame::Initializer));
                    frames.push(if initializer {
                        Frame::Initializer
                    } else {
                        Frame::Block
                    });
                }
                ")" => pop_through(&mut frames, |frame| matches!(frame, Frame::Paren { .. })),
                "]" => pop_through(&mut frames, |frame| matches!(frame, Frame::Bracket)),
                // A malformed earlier function can have unmatched parentheses.
                // Its lexical closing brace still ends the block for recovery.
                "}" => pop_through(&mut frames, |frame| {
                    matches!(frame, Frame::Block | Frame::Initializer)
                }),
                ";" => {
                    if let Some(Frame::Paren {
                        for_header: true,
                        semicolons,
                        ..
                    }) = frames.last_mut()
                    {
                        *semicolons += 1;
                    }
                }
                "?" => {
                    if let Some(Frame::Paren { ternaries, .. }) = frames.last_mut() {
                        *ternaries += 1;
                    }
                }
                ":" => {
                    if let Some(Frame::Paren {
                        for_header: true,
                        semicolons: 0,
                        range,
                        ternaries,
                    }) = frames.last_mut()
                    {
                        if *ternaries > 0 {
                            *ternaries -= 1;
                        } else {
                            *range = true;
                        }
                    }
                }
                _ => {}
            }
            previous = &token.text;
        }
        let mut fallback = prefix_source.to_owned();
        // Close only unfinished expression delimiters. Lexical blocks remain
        // incomplete and are handled by the established query recovery path.
        for frame in frames.iter().rev() {
            match frame {
                Frame::Block => break,
                Frame::Initializer => fallback.push('}'),
                Frame::Bracket => fallback.push(']'),
                Frame::Paren {
                    for_header,
                    semicolons,
                    range,
                    ..
                } => {
                    if *for_header && !range {
                        for _ in *semicolons..2 {
                            fallback.push(';');
                        }
                    }
                    fallback.push(')');
                }
            }
        }
        fallback.push(';');
        Some(fallback)
    }
}

enum Frame {
    Block,
    Initializer,
    Bracket,
    Paren {
        for_header: bool,
        semicolons: usize,
        range: bool,
        ternaries: usize,
    },
}

fn pop_through(frames: &mut Vec<Frame>, matches: impl Fn(&Frame) -> bool) {
    if let Some(index) = frames.iter().rposition(matches) {
        frames.truncate(index);
    }
}

fn byte_offset(source: &str, target: Span) -> Option<usize> {
    let mut position = Span { line: 1, column: 1 };
    for (offset, character) in source.char_indices() {
        if position.line == target.line && position.column == target.column {
            return Some(offset);
        }
        if character == '\n' {
            position.line += 1;
            position.column = 1;
        } else {
            position.column += 1;
        }
    }
    (position.line == target.line && position.column == target.column).then_some(source.len())
}
