use super::{
    Token,
    comments::without_comments,
    macros::{Macro, expand},
    scan_language,
};
use crate::{
    Language, Result, Span, error,
    source::{SourceMap, TranslationUnit},
};
use std::collections::{HashMap, HashSet};

pub(super) fn preprocess_impl<const SYMBOLS: bool>(
    source: &str,
    language: Language,
) -> Result<TranslationUnit> {
    let main = if matches!(language, Language::Cpp) {
        "main.cpp"
    } else {
        "main.c"
    };
    let mut engine = Engine::<SYMBOLS> {
        language,
        unit: TranslationUnit {
            text: String::new(),
            tokens: Vec::new(),
            origins: SourceMap::new(main),
        },
        macros: HashMap::new(),
        once: HashSet::new(),
        buffer: String::new(),
        buffer_start: 0,
    };
    engine.define("__STDC__", "1", Span { line: 1, column: 1 }, false)?;
    if matches!(language, Language::C) {
        engine.define(
            "__STDC_VERSION__",
            "201112L",
            Span { line: 1, column: 1 },
            false,
        )?;
    }
    if matches!(language, Language::Cpp) {
        engine.define("__cplusplus", "202002L", Span { line: 1, column: 1 }, false)?;
    }
    let (logical_file, logical_line) = engine
        .file(source, 0, Span { line: 1, column: 1 })
        .map_err(|diagnostic| engine.unit.origins.diagnostic(diagnostic))?;
    let line = engine.unit.origins.push(
        0,
        source.lines().count() + 1,
        logical_file,
        logical_line,
        Span { line: 1, column: 1 },
    );
    engine.unit.tokens.push(Token {
        text: String::new(),
        kind: 4,
        span: Span { line, column: 1 },
        #[cfg(feature = "lsp")]
        source_length: 0,
    });
    Ok(engine.unit)
}

struct Engine<const SYMBOLS: bool> {
    language: Language,
    unit: TranslationUnit,
    macros: HashMap<String, Macro>,
    once: HashSet<usize>,
    buffer: String,
    buffer_start: usize,
}

impl<const SYMBOLS: bool> Engine<SYMBOLS> {
    fn scan(&self, text: &str) -> Result<Vec<Token>> {
        scan_language::<SYMBOLS>(text, self.language)
    }

    fn flush(&mut self) -> Result<()> {
        if self.buffer.is_empty() {
            return Ok(());
        }
        let mut tokens = self.scan(&self.buffer).map_err(|mut diagnostic| {
            diagnostic.span.line += self.buffer_start;
            diagnostic
        })?;
        tokens.pop();
        for token in &mut tokens {
            token.span.line += self.buffer_start;
        }
        self.unit.tokens.extend(expand::<SYMBOLS>(
            &tokens,
            &self.macros,
            &self.unit.origins,
        )?);
        self.buffer.clear();
        self.buffer_start = self.unit.origins.line_count();
        Ok(())
    }

    fn line(
        &mut self,
        text: &str,
        file: usize,
        physical_line: usize,
        logical_file: usize,
        logical_line: usize,
        anchor: Span,
        buffer: bool,
    ) -> Span {
        let line = self
            .unit
            .origins
            .push(file, physical_line, logical_file, logical_line, anchor);
        if SYMBOLS {
            self.unit.text.push_str(text);
            self.unit.text.push('\n');
        }
        if buffer {
            self.buffer.push_str(text);
            self.buffer.push('\n');
        }
        Span { line, column: 1 }
    }

    fn file(
        &mut self,
        source: &str,
        file: usize,
        anchor: Span,
    ) -> Result<(usize, usize)> {
        if self.once.contains(&file) {
            return Ok((file, 1));
        }
        let source = without_comments(source).map_err(|mut diagnostic| {
            let line = self.unit.origins.push(
                file,
                diagnostic.span.line,
                file,
                diagnostic.span.line,
                anchor,
            );
            diagnostic.span.line = line;
            diagnostic
        })?;
        let lines: Vec<_> = source.lines().collect();
        let mut index = 0;
        let mut logical_file = file;
        let mut logical_line = 1;
        let mut conditions: Vec<(bool, bool, bool)> = Vec::new();
        let mut active = true;
        while index < lines.len() {
            let first = index;
            let mut text = lines[index].to_owned();
            while text.ends_with('\\') && index + 1 < lines.len() {
                text.pop();
                index += 1;
                text.push_str(lines[index]);
            }
            let count = index - first + 1;
            if let Some(directive) = text.trim_start().strip_prefix('#') {
                self.flush()?;
                let span = self.line(
                    "",
                    file,
                    first + 1,
                    logical_file,
                    logical_line,
                    anchor,
                    false,
                );
                for extra in 1..count {
                    self.line(
                        "",
                        file,
                        first + extra + 1,
                        logical_file,
                        logical_line + extra,
                        anchor,
                        false,
                    );
                }
                self.buffer_start = self.unit.origins.line_count();
                logical_line += count;
                let directive = directive.trim_start();
                let end = directive
                    .find(|c: char| !c.is_ascii_alphabetic())
                    .unwrap_or(directive.len());
                let (command, argument) = (&directive[..end], directive[end..].trim());
                match command {
                    "ifdef" | "ifndef" | "if" => {
                        let yes = active
                            && if command == "ifdef" {
                                self.defined(argument)
                            } else if command == "ifndef" {
                                !self.defined(argument)
                            } else {
                                self.condition(argument, span)?
                            };
                        conditions.push((active, yes, false));
                        active = yes;
                    }
                    "else" => {
                        let Some((parent, seen, had_else)) = conditions.last_mut() else {
                            return error(span, cpp_message!(ElseWithoutIf));
                        };
                        if *had_else {
                            return error(span, cpp_message!(DuplicateElse));
                        }
                        active = *parent && !*seen;
                        *seen = true;
                        *had_else = true;
                    }
                    "elif" => {
                        let Some(&(parent, seen, had_else)) = conditions.last() else {
                            return error(span, cpp_message!(ElifWithoutIf));
                        };
                        if had_else {
                            return error(span, cpp_message!(ElifAfterElse));
                        }
                        active = parent && !seen && self.condition(argument, span)?;
                        conditions.last_mut().unwrap().1 |= active;
                    }
                    "endif" => {
                        active = conditions
                            .pop()
                            .ok_or_else(|| crate::Diagnostic {
                                span,
                                message: cpp_message!(ExtraEndif),
                            })?
                            .0;
                    }
                    _ if !active => {}
                    "include" => {
                        let name = self.include_name(argument, span)?;
                        let Some((path, source)) =
                            crate::cpp::headers::resolve(&name, self.language, file != 0)
                        else {
                            return error(span, cpp_message!(UnsupportedHeader, name));
                        };
                        let target = self.unit.origins.file(path);
                        let include_anchor = if file == 0 {
                            Span {
                                line: first + 1,
                                column: 1,
                            }
                        } else {
                            anchor
                        };
                        self.file(source, target, include_anchor)?;
                        self.buffer_start = self.unit.origins.line_count();
                    }
                    "define" => {
                        let end = argument
                            .find(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                            .unwrap_or(argument.len());
                        self.define(&argument[..end], &argument[end..], span, true)?;
                    }
                    "undef" => {
                        self.macros.remove(argument);
                    }
                    "pragma" if argument == "once" => {
                        self.once.insert(file);
                    }
                    "pragma" => {}
                    "error" => return error(span, argument),
                    "line" | "" if !argument.is_empty() => {
                        let (line, name) = self.line_marker(argument, span, command == "line")?;
                        logical_line = line;
                        if let Some(name) = name {
                            logical_file = self.unit.origins.file(&name);
                        }
                    }
                    "" => {}
                    _ => return error(span, cpp_message!(UnsupportedDirective, command)),
                }
            } else {
                if SYMBOLS && first != index {
                    return error(
                        Span {
                            line: self.unit.origins.line_count() + 1,
                            column: 1,
                        },
                        cpp_message!(UnmappedMultilineToken),
                    );
                }
                self.line(
                    if active { &text } else { "" },
                    file,
                    first + 1,
                    logical_file,
                    logical_line,
                    anchor,
                    true,
                );
                for extra in 1..count {
                    self.line(
                        "",
                        file,
                        first + extra + 1,
                        logical_file,
                        logical_line + extra,
                        anchor,
                        true,
                    );
                }
                logical_line += count;
            }
            index += 1;
        }
        if !conditions.is_empty() {
            return error(
                Span {
                    line: self.unit.origins.line_count(),
                    column: 1,
                },
                cpp_message!(MissingEndif),
            );
        }
        self.flush()?;
        Ok((logical_file, logical_line))
    }

    fn defined(&self, name: &str) -> bool {
        matches!(name, "__FILE__" | "__LINE__") || self.macros.contains_key(name)
    }

    fn define(&mut self, name: &str, mut rest: &str, span: Span, check: bool) -> Result<()> {
        if name.is_empty()
            || !name
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        {
            return error(span, cpp_message!(DefineMacroName));
        }
        let params = if rest.starts_with('(') {
            let end = rest.find(')').ok_or_else(|| crate::Diagnostic {
                span,
                message: cpp_message!(UnterminatedMacroParameters),
            })?;
            let parameters = rest[1..end]
                .split(',')
                .map(str::trim)
                .filter(|p| !p.is_empty())
                .map(str::to_owned)
                .collect();
            rest = &rest[end + 1..];
            Some(parameters)
        } else {
            None
        };
        let mut body = self.scan(rest).map_err(|mut diagnostic| {
            diagnostic.span = span;
            diagnostic
        })?;
        body.pop();
        if check && let Some(previous) = self.macros.get(name) {
            if previous.params != params
                || previous
                    .body
                    .iter()
                    .map(|t| (&t.text, t.kind))
                    .ne(body.iter().map(|t| (&t.text, t.kind)))
            {
                return error(span, cpp_message!(DuplicateMacro, name));
            }
        }
        let source_arguments = body.iter().any(|token| {
            token.text.starts_with("__builtin_va_") || token.text == "__wasmcc_assert_fail"
        });
        self.macros.insert(
            name.into(),
            Macro {
                params,
                body,
                source_arguments,
            },
        );
        Ok(())
    }

    fn directive_tokens(&self, argument: &str, span: Span) -> Result<Vec<Token>> {
        let mut tokens = self.scan(argument)?;
        tokens.pop();
        for token in &mut tokens {
            token.span = span;
        }
        expand::<false>(&tokens, &self.macros, &self.unit.origins)
    }

    fn include_name(&self, argument: &str, span: Span) -> Result<String> {
        if argument.starts_with('<') && argument.ends_with('>') {
            return Ok(argument[1..argument.len() - 1].into());
        }
        let tokens = self.directive_tokens(argument, span)?;
        match tokens.as_slice() {
            [token] if token.kind == 2 => Ok(token.text.clone()),
            [first, middle @ .., last] if first.text == "<" && last.text == ">" => {
                Ok(middle.iter().map(|t| t.text.as_str()).collect())
            }
            _ => error(span, cpp_message!(IncludeHeaderName)),
        }
    }

    fn line_marker(
        &self,
        argument: &str,
        span: Span,
        standard: bool,
    ) -> Result<(usize, Option<String>)> {
        let tokens = self.directive_tokens(argument, span)?;
        let Some(first) = tokens.first() else {
            return error(span, cpp_message!(ExpectedLineNumber));
        };
        let line = first
            .text
            .parse::<usize>()
            .ok()
            .filter(|line| !standard || *line > 0)
            .ok_or_else(|| crate::Diagnostic {
                span,
                message: cpp_message!(InvalidLineNumber),
            })?;
        let name = match tokens.get(1) {
            Some(token) if token.kind == 2 => Some(token.text.clone()),
            Some(_) => return error(span, cpp_message!(InvalidLineFilename)),
            None => None,
        };
        if standard && tokens.len() > 1 + usize::from(name.is_some())
            || !standard && tokens.iter().skip(2).any(|t| t.kind != 1)
        {
            return error(span, cpp_message!(InvalidLineMarker));
        }
        Ok((line, name))
    }

    fn condition(&self, argument: &str, span: Span) -> Result<bool> {
        super::conditions::evaluate(
            argument,
            span,
            self.language,
            &self.macros,
            &self.unit.origins,
        )
    }
}
