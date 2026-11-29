use super::{
    Token,
    macros::{Macro, expand},
    scan_language,
};
use crate::{Language, Result, Span, error, source::SourceMap};
use std::collections::HashMap;

pub(super) fn evaluate(
    text: &str,
    span: Span,
    language: Language,
    macros: &HashMap<String, Macro>,
    origins: &SourceMap,
) -> Result<bool> {
    let mut input = scan_language::<false>(text, language)?;
    input.pop();
    let mut tokens = Vec::with_capacity(input.len());
    let mut index = 0;
    while index < input.len() {
        let mut token = input[index].clone();
        token.span = span;
        if token.text == "defined" {
            index += 1;
            let parentheses = input.get(index).is_some_and(|t| t.text == "(");
            index += usize::from(parentheses);
            let name = input.get(index).ok_or_else(|| crate::Diagnostic {
                span,
                message: cpp_message!(DefinedMacroName),
            })?;
            token.kind = 1;
            token.text = usize::from(
                macros.contains_key(&name.text)
                    || matches!(name.text.as_str(), "__LINE__" | "__FILE__"),
            )
            .to_string();
            index += 1;
            if parentheses {
                if input.get(index).is_none_or(|t| t.text != ")") {
                    return error(span, cpp_message!(DefinedClosingParen));
                }
                index += 1;
            }
        } else {
            index += 1;
        }
        tokens.push(token);
    }
    let tokens = expand::<false>(&tokens, macros, origins)?;
    let mut parser = Expression {
        tokens: &tokens,
        index: 0,
        span,
    };
    let value = parser.expression(0, true)?;
    if parser.index != tokens.len() {
        return error(span, cpp_message!(InvalidPreprocessorCondition));
    }
    Ok(value != 0)
}

struct Expression<'a> {
    tokens: &'a [Token],
    index: usize,
    span: Span,
}
impl Expression<'_> {
    fn eat(&mut self, text: &str) -> bool {
        if self.tokens.get(self.index).is_some_and(|t| t.text == text) {
            self.index += 1;
            true
        } else {
            false
        }
    }
    fn expression(&mut self, minimum: u8, evaluate: bool) -> Result<i64> {
        let mut left = if self.eat("(") {
            let value = self.expression(0, evaluate)?;
            if !self.eat(")") {
                return error(self.span, cpp_message!(PreprocessorClosingParen));
            }
            value
        } else if self.eat("!") {
            i64::from(self.expression(12, evaluate)? == 0)
        } else if self.eat("~") {
            !self.expression(12, evaluate)?
        } else if self.eat("-") {
            self.expression(12, evaluate)?.wrapping_neg()
        } else if self.eat("+") {
            self.expression(12, evaluate)?
        } else {
            let token = self
                .tokens
                .get(self.index)
                .ok_or_else(|| crate::Diagnostic {
                    span: self.span,
                    message: cpp_message!(MissingPreprocessorOperand),
                })?;
            self.index += 1;
            match token.kind {
                0 if token
                    .text
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_alphabetic() || c == '_') =>
                {
                    0
                }
                3 if token.text.len() == 1 => i64::from(token.text.as_bytes()[0]),
                1 => integer(&token.text).ok_or_else(|| crate::Diagnostic {
                    span: self.span,
                    message: cpp_message!(IntegerPreprocessorCondition),
                })?,
                _ => return error(self.span, cpp_message!(InvalidPreprocessorOperand)),
            }
        };
        while let Some(token) = self.tokens.get(self.index) {
            let precedence = match token.text.as_str() {
                "||" => 1,
                "&&" => 2,
                "|" => 3,
                "^" => 4,
                "&" => 5,
                "==" | "!=" => 6,
                "<" | "<=" | ">" | ">=" => 7,
                "<<" | ">>" => 8,
                "+" | "-" => 9,
                "*" | "/" | "%" => 10,
                _ => break,
            };
            if precedence < minimum {
                break;
            }
            self.index += 1;
            let active = evaluate
                && match token.text.as_str() {
                    "&&" => left != 0,
                    "||" => left == 0,
                    _ => true,
                };
            let right = self.expression(precedence + 1, active)?;
            if !evaluate {
                left = 0;
                continue;
            }
            left = match token.text.as_str() {
                "||" => i64::from(left != 0 || right != 0),
                "&&" => i64::from(left != 0 && right != 0),
                "|" => left | right,
                "^" => left ^ right,
                "&" => left & right,
                "==" => i64::from(left == right),
                "!=" => i64::from(left != right),
                "<" => i64::from(left < right),
                "<=" => i64::from(left <= right),
                ">" => i64::from(left > right),
                ">=" => i64::from(left >= right),
                "+" => left.wrapping_add(right),
                "-" => left.wrapping_sub(right),
                "*" => left.wrapping_mul(right),
                "/" | "%" if right == 0 => return error(self.span, cpp_message!(PreprocessorDivisionByZero)),
                "/" => left.wrapping_div(right),
                "%" => left.wrapping_rem(right),
                "<<" | ">>" if !(0..64).contains(&right) => {
                    return error(self.span, cpp_message!(PreprocessorShiftRange));
                }
                "<<" => left.wrapping_shl(right as u32),
                ">>" => left.wrapping_shr(right as u32),
                _ => unreachable!(),
            };
        }
        if minimum == 0 && self.eat("?") {
            let yes = self.expression(0, evaluate && left != 0)?;
            if !self.eat(":") {
                return error(self.span, cpp_message!(PreprocessorMissingColon));
            }
            let no = self.expression(0, evaluate && left == 0)?;
            left = if left != 0 { yes } else { no };
        }
        Ok(left)
    }
}

fn integer(text: &str) -> Option<i64> {
    let text = text.trim_end_matches(['u', 'U', 'l', 'L']);
    let (digits, radix) =
        if let Some(text) = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
            (text, 16)
        } else if let Some(text) = text.strip_prefix("0b").or_else(|| text.strip_prefix("0B")) {
            (text, 2)
        } else if text.starts_with('0') && text.len() > 1 {
            (&text[1..], 8)
        } else {
            (text, 10)
        };
    u64::from_str_radix(digits, radix)
        .ok()
        .map(|value| value as i64)
}
