mod comments;
mod conditions;
mod macros;
mod preprocessing;

use crate::{Result, Span, error};
#[derive(Clone, Debug)]
pub struct Token {
    pub text: String,
    pub kind: u8,
    pub span: Span,
    #[cfg(feature = "lsp")]
    pub source_length: usize,
}
pub fn scan(src: &str) -> Result<Vec<Token>> {
    scan_language::<false>(src, crate::Language::Cpp)
}
fn scan_language<const SYMBOLS: bool>(src: &str, language: crate::Language) -> Result<Vec<Token>> {
    let chars: Vec<_> = src.chars().collect();
    let (mut p, mut line, mut column) = (0, 1, 1);
    let mut tokens = vec![];
    while p < chars.len() {
        let c = chars[p];
        let span = Span { line, column };
        if c.is_whitespace() {
            p += 1;
            if c == '\n' {
                line += 1;
                column = 1;
            } else {
                column += 1;
            }
            continue;
        }
        if c == '/' && chars.get(p + 1) == Some(&'/') {
            while p < chars.len() && chars[p] != '\n' {
                p += 1;
                column += 1;
            }
            continue;
        }
        if c == '/' && chars.get(p + 1) == Some(&'*') {
            p += 2;
            column += 2;
            while p + 1 < chars.len() && !(chars[p] == '*' && chars[p + 1] == '/') {
                if chars[p] == '\n' {
                    line += 1;
                    column = 0;
                }
                p += 1;
                column += 1;
            }
            if p + 1 >= chars.len() {
                return error(span, cpp_message!(UnterminatedComment));
            }
            p += 2;
            column += 2;
            continue;
        }
        if c == '"' || c == '\'' {
            let quote_start = p;
            p += 1;
            column += 1;
            let mut text = String::new();
            while p < chars.len() && chars[p] != c {
                let mut x = chars[p];
                if x == '\n' {
                    return error(span, cpp_message!(UnterminatedString));
                }
                p += 1;
                column += 1;
                if x == '\\' {
                    if p == chars.len() {
                        return error(span, cpp_message!(UnterminatedEscape));
                    }
                    x = match chars[p] {
                        'n' => '\n',
                        'r' => '\r',
                        't' => '\t',
                        '0' => '\0',
                        x => x,
                    };
                    p += 1;
                    column += 1;
                }
                text.push(x);
            }
            if p == chars.len() {
                return error(span, cpp_message!(UnterminatedString));
            }
            p += 1;
            column += 1;
            if matches!(language, crate::Language::C) {
                let spelling: String = chars[quote_start..p].iter().collect();
                crate::lexer::lex_raw(&spelling).map_err(|mut diagnostic| {
                    diagnostic.span = span;
                    diagnostic
                })?;
            }
            tokens.push(Token {
                text,
                kind: if c == '"' { 2 } else { 3 },
                span,
                #[cfg(feature = "lsp")]
                source_length: if SYMBOLS { column - span.column } else { 0 },
            });
            continue;
        }
        let start = p;
        let kind;
        if c.is_ascii_digit() || c == '.' && chars.get(p + 1).is_some_and(|c| c.is_ascii_digit()) {
            kind = 1;
            p += 1;
            while p < chars.len()
                && (chars[p].is_ascii_alphanumeric()
                    || chars[p] == '.'
                    || chars[p] == '\''
                    || ((chars[p] == '+' || chars[p] == '-')
                        && p > 0
                        && ['e', 'E'].contains(&chars[p - 1])))
            {
                p += 1;
            }
        } else if c.is_ascii_alphabetic() || c == '_' {
            kind = 0;
            p += 1;
            while p < chars.len() && (chars[p].is_ascii_alphanumeric() || chars[p] == '_') {
                p += 1;
            }
        } else {
            kind = 0;
            let mut n = 1;
            for op in [
                "<<=", ">>=", "...", "::", "->", "++", "--", "+=", "-=", "*=", "/=", "%=", "&=",
                "|=", "^=", "==", "!=", "<=", ">=", "&&", "||", "<<", ">>", "##",
            ] {
                if chars[p..].iter().take(op.len()).collect::<String>() == op {
                    n = op.len();
                    break;
                }
            }
            p += n;
        }
        column += p - start;
        let text: String = chars[start..p].iter().collect();
        let text = if matches!(language, crate::Language::Cpp) {
            match text.as_str() {
                "and" => "&&",
                "or" => "||",
                "not" => "!",
                "xor" => "^",
                "bitand" => "&",
                "bitor" => "|",
                "compl" => "~",
                "and_eq" => "&=",
                "or_eq" => "|=",
                "xor_eq" => "^=",
                "not_eq" => "!=",
                _ => &text,
            }
            .into()
        } else {
            text
        };
        tokens.push(Token {
            text,
            kind,
            span,
            #[cfg(feature = "lsp")]
            source_length: if SYMBOLS { column - span.column } else { 0 },
        });
    }
    tokens.push(Token {
        text: String::new(),
        kind: 4,
        span: Span { line, column },
        #[cfg(feature = "lsp")]
        source_length: 0,
    });
    Ok(tokens)
}
pub fn preprocess(src: &str) -> Result<Vec<Token>> {
    Ok(preprocess_unit(src, crate::Language::Cpp, false)?.tokens)
}
#[cfg(all(feature = "lsp", test))]
pub(super) fn preprocess_for_symbols(src: &str) -> Result<Vec<Token>> {
    Ok(preprocess_unit(src, crate::Language::Cpp, true)?.tokens)
}

pub(crate) fn preprocess_unit(
    source: &str,
    language: crate::Language,
    symbols: bool,
) -> Result<crate::source::TranslationUnit> {
    if symbols {
        preprocessing::preprocess_impl::<true>(source, language)
    } else {
        preprocessing::preprocess_impl::<false>(source, language)
    }
}
