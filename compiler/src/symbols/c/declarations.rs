use super::super::SourceRange;
use crate::{
    Span,
    lexer::{Kind, Token},
    parser::{ArgumentType, FileObject, Scalar, SourceDecl, SourceFunction, SourceParameter, SourceType},
};

pub(super) fn same_span(left: Span, right: Span) -> bool {
    left.line == right.line && left.column == right.column
}

pub(super) fn function_definition(function: &SourceFunction, tokens: &[Token]) -> Option<SourceRange> {
    let index = tokens
        .iter()
        .position(|token| same_span(token.span, function.span))?;
    let token = tokens[index..]
        .iter()
        .take_while(
            |token| !matches!(&token.kind, Kind::Symbol(symbol) if symbol == "(" || symbol == ";"),
        )
        .find(|token| {
            token.source_length > 0
                && matches!(&token.kind, Kind::Word(name) if name == &function.name)
        })?;
    match &token.kind {
        Kind::Word(name) if name == &function.name => Some(SourceRange {
            span: token.span,
            length: name.len(),
        }),
        _ => None,
    }
}

#[derive(Clone, Copy)]
pub(super) enum Declaration<'a> {
    Variable(&'a SourceDecl),
    FileObject(&'a FileObject),
    Parameter(&'a SourceParameter),
    Function(&'a SourceFunction),
}

impl Declaration<'_> {
    pub(super) fn visible_at(self, definition: Span, occurrence: Span) -> bool {
        // Editor queries retain source definitions as a whole-document catalog,
        // including recovered bodies. Prototypes (especially included native
        // declarations) still become visible only at their declaration point.
        matches!(self, Self::Function(function) if function.body.is_some())
            || (definition.line, definition.column) <= (occurrence.line, occurrence.column)
    }

    pub(super) fn display(self, name: &str, tokens: &[Token]) -> Option<String> {
        match self {
            Self::FileObject(file) => Self::Variable(&file.declaration).display(name, tokens),
            Self::Variable(declaration) => {
                let ty = source_spelling(declaration.ty, declaration.span, tokens);
                let mut display = format!("{ty} {name}");
                if declaration.length.is_some() {
                    let index = tokens.iter().position(|token| {
                        same_span(token.span, declaration.span)
                            && matches!(&token.kind, Kind::Word(word) if word == name)
                    })?;
                    let mut depth = 0;
                    use std::fmt::Write;
                    for (index, token) in tokens[index + 1..].iter().enumerate() {
                        match &token.kind {
                            Kind::Symbol(text) if text == "[" => depth += 1,
                            Kind::Symbol(text) if text == "]" => depth -= 1,
                            _ => {}
                        }
                        if index > 1 && depth > 0 {
                            display.push(' ');
                        }
                        match &token.kind {
                            Kind::Symbol(text) | Kind::Word(text) => display.push_str(text),
                            Kind::Integer(value, scalar) => write!(
                                display,
                                "{value}{}",
                                match scalar {
                                    Scalar::UInt => "u",
                                    Scalar::Long32 => "l",
                                    Scalar::ULong32 => "ul",
                                    Scalar::Long => "ll",
                                    Scalar::ULong => "ull",
                                    _ => "",
                                }
                            )
                            .ok()?,
                            Kind::Float32(value) => write!(display, "{value:?}f").ok()?,
                            Kind::Float(value) => write!(display, "{value:?}").ok()?,
                            Kind::Text(text) => write!(display, "{text:?}").ok()?,
                            Kind::End => break,
                        }
                        if depth == 0 {
                            break;
                        }
                    }
                }
                Some(display)
            }
            Self::Parameter(parameter) => {
                Some(format!("{} {name}", source_spelling(parameter.ty, parameter.span, tokens)))
            }
            Self::Function(function) => {
                let result = function.result.map_or_else(
                    || "void".to_owned(),
                    |ty| source_spelling(ty, function.span, tokens),
                );
                let mut display = format!("{result} {name}(");
                if function.params.is_empty() {
                    // C's f() and f(void) have different declaration semantics.
                    // The parser retains parameters, not this spelling.
                    let index = tokens.iter().position(|token| {
                        token.source_length > 0 && same_span(token.span, function.span)
                    })?;
                    if tokens[index..]
                        .iter()
                        .filter(|token| token.source_length > 0)
                        .skip_while(
                            |token| !matches!(&token.kind, Kind::Symbol(symbol) if symbol == "("),
                        )
                        .nth(1)
                        .is_some_and(
                            |token| matches!(&token.kind, Kind::Word(word) if word == "void"),
                        )
                    {
                        display.push_str("void");
                    }
                } else {
                    for (index, param) in function.params.iter().enumerate() {
                        if index != 0 {
                            display.push_str(", ");
                        }
                        display.push_str(&source_spelling(param.ty, param.span, tokens));
                        if !param.name.is_empty() {
                            display.push(' ');
                            display.push_str(&param.name);
                        }
                    }
                }
                if function.variadic {
                    if !function.params.is_empty() {
                        display.push_str(", ");
                    }
                    display.push_str("...");
                }
                display.push(')');
                Some(display)
            }
        }
    }
}

// Recover spelling from original tokens, never from generated macro words.
fn source_spelling(ty: SourceType, span: Span, tokens: &[Token]) -> String {
    let Some(index) = tokens
        .iter()
        .position(|token| token.source_length > 0 && same_span(token.span, span))
    else {
        return canonical_spelling(ty);
    };
    let aliases: Vec<&str> = tokens[..index]
        .iter()
        .enumerate()
        .filter_map(|(at, token)| {
            if !matches!(&token.kind, Kind::Word(word) if word == "typedef") {
                return None;
            }
            let declaration = &tokens[at + 1..index];
            let end = declaration
                .iter()
                .position(|token| matches!(&token.kind, Kind::Symbol(symbol) if symbol == ";"))?;
            match &declaration.get(end.checked_sub(1)?)?.kind {
                Kind::Word(name) => Some(name.as_str()),
                _ => None,
            }
        })
        .collect();
    let type_word = |word: &str| {
        matches!(
            word,
            "const"
                | "void"
                | "int"
                | "short"
                | "_Bool"
                | "char"
                | "float"
                | "double"
                | "long"
                | "signed"
                | "unsigned"
                | "__builtin_va_list"
        ) || aliases.contains(&word)
    };
    let mut words = Vec::new();
    // Function spans point at the first return-type token.
    if matches!(&tokens[index].kind, Kind::Word(word) if type_word(word)) {
        for token in tokens[index..]
            .iter()
            .filter(|token| token.source_length > 0)
        {
            match &token.kind {
                Kind::Word(word) if type_word(word) => words.push(word.as_str()),
                Kind::Symbol(symbol) if symbol == "*" => words.push("*"),
                _ => break,
            }
        }
        return words.join(" ");
    }
    let mut pointer = Vec::new();
    for token in tokens[..index]
        .iter()
        .rev()
        .filter(|token| token.source_length > 0)
    {
        match &token.kind {
            Kind::Symbol(symbol) if symbol == "*" => pointer.push("*"),
            Kind::Word(word) if word == "const" => pointer.push("const"),
            _ => break,
        }
    }
    if !pointer.contains(&"*") {
        pointer.clear();
    }
    let declarator_tokens = pointer.len();
    let mut depth = 0usize;
    let mut found = false;
    for token in tokens[..index]
        .iter()
        .rev()
        .filter(|token| token.source_length > 0)
        .skip(declarator_tokens)
    {
        let word = match &token.kind {
            Kind::Word(word) | Kind::Symbol(word) => word.as_str(),
            _ => continue,
        };
        match word {
            ")" | "]" | "}" => depth += 1,
            "(" | "[" | "{" if depth > 0 => depth -= 1,
            "(" | "[" | "{" | ";" if depth == 0 => break,
            _ if depth == 0 && type_word(word) => {
                words.push(word);
                found = true;
            }
            _ if found => break,
            _ => {}
        }
    }
    if words.is_empty() {
        return canonical_spelling(ty);
    }
    words.reverse();
    pointer.reverse();
    words.extend(pointer);
    words.join(" ")
}

fn canonical_spelling(ty: SourceType) -> String {
    let constant = if ty.constant { "const " } else { "" };
    match ty.argument {
        ArgumentType::Scalar(scalar) => format!("{constant}{}", scalar_name(scalar)),
        ArgumentType::VaList => format!("{constant}__builtin_va_list"),
        ArgumentType::Pointer(pointee) => format!(
            "{}{} *{}",
            if ty.pointee_const { "const " } else { "" },
            pointee.map_or("void", scalar_name),
            if ty.constant { " const" } else { "" },
        ),
    }
}

fn scalar_name(scalar: Scalar) -> &'static str {
    if scalar == Scalar::Bool { "_Bool" } else { scalar.name() }
}
