use crate::{Result, Span, error};

pub(super) fn without_comments(src: &str) -> Result<String> {
    let mut chars: Vec<_> = src.chars().collect();
    let (mut i, mut line, mut column) = (0, 1, 1);
    while i < chars.len() {
        if matches!(chars[i], '\'' | '"') {
            let quote = chars[i];
            i += 1;
            column += 1;
            while i < chars.len() {
                let c = chars[i];
                i += 1;
                column += 1;
                if c == '\\' && i < chars.len() {
                    i += 1;
                    column += 1;
                } else if c == quote {
                    break;
                } else if c == '\n' {
                    line += 1;
                    column = 1;
                }
            }
            continue;
        }
        if chars[i] == '/' && matches!(chars.get(i + 1), Some('/' | '*')) {
            let block = chars[i + 1] == '*';
            let span = Span { line, column };
            chars[i] = ' ';
            chars[i + 1] = ' ';
            i += 2;
            column += 2;
            let mut closed = !block;
            while i < chars.len() {
                if block && chars[i] == '*' && chars.get(i + 1) == Some(&'/') {
                    chars[i] = ' ';
                    chars[i + 1] = ' ';
                    i += 2;
                    column += 2;
                    closed = true;
                    break;
                }
                if chars[i] == '\n' {
                    if !block {
                        break;
                    }
                    line += 1;
                    column = 1;
                } else {
                    chars[i] = ' ';
                    column += 1;
                }
                i += 1;
            }
            if !closed {
                return error(span, cpp_message!(UnterminatedComment));
            }
        } else {
            if chars[i] == '\n' {
                line += 1;
                column = 1;
            } else {
                column += 1;
            }
            i += 1;
        }
    }
    Ok(chars.into_iter().collect())
}
