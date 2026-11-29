//! Translation-unit coordinates retain textual declaration order; origins map
//! those coordinates back to physical files and logical #line locations.
use crate::{Diagnostic, Language, Result, Span, cpp::token::Token};

pub(crate) struct TranslationUnit {
    pub text: String,
    pub tokens: Vec<Token>,
    pub origins: SourceMap,
}

#[derive(Clone)]
struct Origin {
    file: usize,
    physical_line: usize,
    logical_file: usize,
    logical_line: usize,
    anchor: Span,
}

#[derive(Clone)]
pub(crate) struct SourceMap {
    files: Vec<String>,
    lines: Vec<Origin>,
    main_lines: Vec<Option<usize>>,
}

pub(crate) struct SourceLocation<'a> {
    pub file: &'a str,
    pub line: usize,
    pub column: usize,
}

impl SourceMap {
    pub(crate) fn new(main: &str) -> Self {
        Self {
            files: vec![main.into()],
            lines: Vec::new(),
            main_lines: vec![None],
        }
    }

    pub(crate) fn file(&mut self, name: &str) -> usize {
        if let Some(index) = self.files.iter().position(|file| file == name) {
            return index;
        }
        self.files.push(name.into());
        self.files.len() - 1
    }

    pub(crate) fn push(
        &mut self,
        file: usize,
        physical_line: usize,
        logical_file: usize,
        logical_line: usize,
        anchor: Span,
    ) -> usize {
        let line = self.lines.len() + 1;
        if file == 0 {
            self.main_lines
                .resize(self.main_lines.len().max(physical_line + 1), None);
            self.main_lines[physical_line] = Some(line);
        }
        self.lines.push(Origin {
            file,
            physical_line,
            logical_file,
            logical_line,
            anchor,
        });
        line
    }

    pub(crate) fn line_count(&self) -> usize {
        self.lines.len()
    }

    #[cfg(any(feature = "lsp", test))]
    pub(crate) fn to_main(&self, span: Span) -> Option<Span> {
        let origin = self.lines.get(span.line.checked_sub(1)?)?;
        (origin.file == 0).then_some(Span {
            line: origin.physical_line,
            column: span.column,
        })
    }

    #[cfg(any(feature = "lsp", test))]
    pub(crate) fn from_main(&self, span: Span) -> Option<Span> {
        Some(Span {
            line: *self.main_lines.get(span.line)?.as_ref()?,
            column: span.column,
        })
    }

    pub(crate) fn location(&self, span: Span) -> SourceLocation<'_> {
        if let Some(origin) = span
            .line
            .checked_sub(1)
            .and_then(|line| self.lines.get(line))
        {
            SourceLocation {
                file: &self.files[origin.logical_file],
                line: origin.logical_line,
                column: span.column,
            }
        } else {
            SourceLocation {
                file: &self.files[0],
                line: span.line,
                column: span.column,
            }
        }
    }

    pub(crate) fn diagnostic(&self, mut diagnostic: Diagnostic) -> Diagnostic {
        let Some(origin) = diagnostic
            .span
            .line
            .checked_sub(1)
            .and_then(|line| self.lines.get(line))
        else {
            return diagnostic;
        };
        if origin.file != 0
            || origin.logical_file != 0
            || origin.logical_line != origin.physical_line
        {
            let location = self.location(diagnostic.span);
            diagnostic.message = format!(
                "{}:{}:{}: {}",
                location.file, location.line, location.column, diagnostic.message
            );
        }
        diagnostic.span = if origin.file == 0 {
            Span {
                line: origin.physical_line,
                column: diagnostic.span.column,
            }
        } else {
            origin.anchor
        };
        diagnostic
    }
}

pub(crate) fn preprocess(
    source: &str,
    language: Language,
    symbols: bool,
) -> Result<TranslationUnit> {
    crate::cpp::token::preprocess_unit(source, language, symbols)
}

#[cfg(test)]
mod tests;
