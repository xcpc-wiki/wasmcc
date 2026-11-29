use crate::{Result, Span, error, parser::Scalar};

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Word(String),
    Integer(u64, Scalar),
    Float32(f32),
    Float(f64),
    Text(String),
    Symbol(String),
    End,
}
#[derive(Clone, Debug)]
pub struct Token {
    pub kind: Kind,
    pub span: Span,
    #[cfg(feature = "lsp")]
    pub source_length: usize,
}

#[cfg(test)]
pub fn lex(source: &str) -> Result<Vec<Token>> {
    let unit = crate::source::preprocess(source, crate::Language::C, false)?;
    from_preprocessed(unit.tokens)
}

/// Convert the shared preprocessor's spellings with the C literal/operator grammar.
pub(crate) fn from_preprocessed(tokens: Vec<crate::cpp::token::Token>) -> Result<Vec<Token>> {
    let mut converted = Vec::with_capacity(tokens.len());
    for token in tokens {
        let kind = if token.kind == 4 {
            Kind::End
        } else if token.kind == 1 {
            number(&token.text, token.span)?
        } else if token.kind == 2 {
            // The shared C scanner already validated the quoted spelling.
            Kind::Text(token.text)
        } else if token.kind == 3 && token.text.len() == 1 {
            Kind::Integer(u64::from(token.text.as_bytes()[0]), Scalar::Int)
        } else if token.kind == 0
            && token
                .text
                .bytes()
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic() || c == b'_')
            && token
                .text
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'_')
        {
            Kind::Word(token.text)
        } else {
            // Reuse C's operator grammar without re-lexing identifiers.
            let mut scanned = lex_raw(&token.text).map_err(|mut diagnostic| {
                diagnostic.span = token.span;
                diagnostic
            })?;
            if scanned.len() != 2 {
                return error(token.span, core_message!(InvalidCPreprocessingToken));
            }
            scanned.remove(0).kind
        };
        converted.push(Token {
            kind,
            span: token.span,
            #[cfg(feature = "lsp")]
            source_length: token.source_length,
        });
    }
    Ok(converted)
}

pub(crate) fn lex_raw(source: &str) -> Result<Vec<Token>> {
    let chars: Vec<char> = source.chars().collect();
    let mut l = Lexer {
        chars,
        pos: 0,
        line: 1,
        column: 1,
    };
    let mut tokens = vec![];
    while let Some(c) = l.peek(0) {
        if c.is_whitespace() {
            l.next();
            continue;
        }
        let span = l.span();
        #[cfg(feature = "lsp")]
        let source_start = l.pos;
        if c == '/' && l.peek(1) == Some('/') {
            while l.peek(0).is_some_and(|x| x != '\n') {
                l.next();
            }
            continue;
        }
        if c == '/' && l.peek(1) == Some('*') {
            l.next();
            l.next();
            while l.peek(0).is_some() && !(l.peek(0) == Some('*') && l.peek(1) == Some('/')) {
                l.next();
            }
            if l.peek(0).is_none() {
                return error(span, core_message!(UnterminatedComment));
            }
            l.next();
            l.next();
            continue;
        }
        let kind = if c.is_ascii_alphabetic() || c == '_' {
            let mut word = String::new();
            while l
                .peek(0)
                .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
            {
                word.push(l.next().unwrap());
            }
            Kind::Word(word)
        } else if c.is_ascii_digit() || (c == '.' && l.peek(1).is_some_and(|x| x.is_ascii_digit()))
        {
            l.number(span)?
        } else if c == '"' || c == '\'' {
            l.next();
            let mut text = String::new();
            while l.peek(0).is_some_and(|x| x != c && x != '\n') {
                let x = l.next().unwrap();
                if x == '\\' {
                    let escape = match l.next() {
                        Some('n') => '\n',
                        Some('t') => '\t',
                        Some('r') => '\r',
                        Some('0') => '\0',
                        Some('\\') => '\\',
                        Some('"') => '"',
                        Some('\'') => '\'',
                        _ => return error(span, core_message!(UnsupportedEscape)),
                    };
                    text.push(escape);
                } else {
                    text.push(x);
                }
            }
            if l.peek(0) != Some(c) {
                return error(span, core_message!(UnterminatedLiteral));
            }
            l.next();
            if c == '\'' {
                let b = text.as_bytes();
                if b.len() != 1 {
                    return error(span, core_message!(InvalidCharacterLiteral));
                }
                Kind::Integer(u64::from(b[0]), Scalar::Int)
            } else {
                Kind::Text(text)
            }
        } else {
            let pair = format!("{}{}", c, l.peek(1).unwrap_or('\0'));
            if c == '.' && l.peek(1) == Some('.') && l.peek(2) == Some('.') {
                l.next();
                l.next();
                l.next();
                Kind::Symbol("...".into())
            } else if matches!(pair.as_str(), "<<" | ">>") && l.peek(2) == Some('=') {
                l.next();
                l.next();
                l.next();
                Kind::Symbol(format!("{pair}="))
            } else if [
                "==", "!=", "<=", ">=", "&&", "||", "++", "--", "+=", "-=", "*=", "/=", "%=", "<<",
                ">>", "&=", "|=", "^=",
            ]
            .contains(&pair.as_str())
            {
                l.next();
                l.next();
                Kind::Symbol(pair)
            } else if "{}()[];,.?:+-*/%=!<>&|^~".contains(c) {
                l.next();
                Kind::Symbol(c.to_string())
            } else {
                return error(span, core_message!(InvalidCharacter, c));
            }
        };
        tokens.push(Token {
            kind,
            span,
            #[cfg(feature = "lsp")]
            source_length: l.pos - source_start,
        });
    }
    tokens.push(Token {
        kind: Kind::End,
        span: l.span(),
        #[cfg(feature = "lsp")]
        source_length: 0,
    });
    Ok(tokens)
}
struct Lexer {
    chars: Vec<char>,
    pos: usize,
    line: usize,
    column: usize,
}
impl Lexer {
    fn span(&self) -> Span {
        Span {
            line: self.line,
            column: self.column,
        }
    }
    fn peek(&self, n: usize) -> Option<char> {
        self.chars.get(self.pos + n).copied()
    }
    fn next(&mut self) -> Option<char> {
        let c = self.peek(0)?;
        self.pos += 1;
        if c == '\n' {
            self.line += 1;
            self.column = 1;
        } else {
            self.column += 1;
        }
        Some(c)
    }
    fn number(&mut self, span: Span) -> Result<Kind> {
        let hexadecimal = self.peek(0) == Some('0') && matches!(self.peek(1), Some('x' | 'X'));
        let mut text = String::new();
        while let Some(c) = self.peek(0) {
            if c.is_ascii_alphanumeric()
                || c == '.'
                || c == '_'
                || (!hexadecimal && matches!(c, '+' | '-') && text.ends_with(['e', 'E']))
            {
                text.push(self.next().unwrap());
            } else {
                break;
            }
        }
        number(&text, span)
    }
}

pub(crate) fn number(spelling: &str, span: Span) -> Result<Kind> {
    if let Some(scalar) = crate::cpp::float_scalar(spelling) {
        let digits = spelling.strip_suffix(['f', 'F', 'l', 'L']).unwrap_or(spelling);
        if scalar == Scalar::Float {
            return match digits.parse::<f32>() {
                Ok(value) if value.is_finite() => Ok(Kind::Float32(value)),
                _ => error(span, core_message!(InvalidFloat)),
            };
        }
        return match digits.parse::<f64>() {
            Ok(value) if value.is_finite() => Ok(Kind::Float(value)),
            _ => error(span, core_message!(InvalidFloat)),
        };
    }

    let invalid = || crate::Diagnostic {
        span,
        message: core_message!(IntegerOutOfRange),
    };
    if spelling.contains('\'') {
        return Err(invalid());
    }
    let (value, scalar) = crate::cpp::integer_literal(spelling).map_err(|_| invalid())?;
    Ok(Kind::Integer(value, scalar))
}
