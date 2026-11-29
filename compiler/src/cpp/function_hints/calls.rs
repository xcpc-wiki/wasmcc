use super::*;

struct Frame {
    delimiter: &'static str,
    callee: Option<Span>,
    parameter: usize,
}

// Recognize only closed template-ids with an expression continuation, not an
// arbitrary less-than comparison. This shares the compiler token stream and
// lets nested template arguments consume their own commas.
fn template_end(tokens: &[token::Token], open: usize) -> Option<usize> {
    if open == 0
        || tokens[open - 1].kind != 0
        || !tokens[open - 1]
            .text
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
    {
        return None;
    }
    let mut depth = 1isize;
    for index in open + 1..tokens.len() {
        if tokens[index].kind != 0 {
            continue;
        }
        match tokens[index].text.as_str() {
            "<" => depth += 1,
            ">" => depth -= 1,
            ">>" => depth -= 2,
            ";" | "{" | "}" | "=" | "?" | "||" | "&&" if depth > 0 => return None,
            _ => {}
        }
        if depth <= 0 {
            return tokens
                .get(index + 1)
                .filter(|token| {
                    matches!(
                        token.text.as_str(),
                        "(" | "{" | "::" | "," | ")" | ">" | ">>"
                    )
                })
                .map(|_| index);
        }
    }
    None
}

pub(super) fn active_call(
    source: &str,
    tokens: &[token::Token],
    position: Span,
) -> Option<(Span, usize)> {
    offset(source, position)?;
    let cursor = (position.line, position.column);
    let mut frames: Vec<Frame> = Vec::new();
    let mut index = 0;
    let mut last_name = None;
    while index < tokens.len() {
        let token = &tokens[index];
        if (token.span.line, token.span.column) >= cursor || token.kind == 4 {
            break;
        }
        if token.kind != 0 {
            last_name = None;
            index += 1;
            continue;
        }
        match token.text.as_str() {
            "<" => {
                if let Some(close) = template_end(tokens, index) {
                    if (tokens[close].span.line, tokens[close].span.column) < cursor {
                        index = close + 1;
                        continue;
                    }
                }
                last_name = None;
            }
            "(" => {
                frames.push(Frame {
                    delimiter: ")",
                    callee: last_name.take(),
                    parameter: 0,
                });
            }
            "[" => {
                frames.push(Frame {
                    delimiter: "]",
                    callee: None,
                    parameter: 0,
                });
                last_name = None;
            }
            "{" => {
                frames.push(Frame {
                    delimiter: "}",
                    callee: None,
                    parameter: 0,
                });
                last_name = None;
            }
            ")" | "]" | "}" => {
                if let Some(open) = frames
                    .iter()
                    .rposition(|frame| frame.delimiter == token.text)
                {
                    frames.truncate(open);
                }
                last_name = None;
            }
            "," => {
                if let Some(frame) = frames.last_mut() {
                    frame.parameter += 1;
                }
                last_name = None;
            }
            "::" | "." | "->" => {
                last_name = None;
            }
            name if name
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic() || c == '_') =>
            {
                last_name = if matches!(
                    name,
                    "if" | "while" | "for" | "switch" | "sizeof" | "return" | "catch"
                ) {
                    None
                } else {
                    Some(token.span)
                };
            }
            _ => {
                last_name = None;
            }
        }
        index += 1;
    }
    let frame = frames
        .iter()
        .rev()
        .find(|frame| frame.delimiter == ")" && frame.callee.is_some())?;
    Some((frame.callee?, frame.parameter))
}
