use super::*;
use declarations::{Callable, template_parts};
use query::Query;

pub(super) fn hover(source: &str, position: Span) -> Option<Hover> {
    let prepared = Prepared::new(source)?;
    let translated_position = prepared.unit.origins.from_main(position)?;
    let selected = selected(&prepared.unit.tokens, translated_position)?;
    let range = prepared.main_range(SourceRange {
        span: prepared.unit.tokens[selected].span,
        length: prepared.unit.tokens[selected].source_length,
    })?;
    let functions = parsed(&prepared, translated_position).or_else(|| {
        let end = Span {
            line: range.span.line,
            column: range.span.column + range.length,
        };
        let original = &source[offset(source, range.span)?..offset(source, end)?];
        let probe = crate::symbols::completion_probe(source, end)?;
        let fallback = probe
            .fallback()?
            .replace(crate::symbols::COMPLETION_MARKER, original);
        resolve(&fallback, range.span, false, "").map(|(functions, _)| functions)
    })?;
    if functions.is_empty() {
        return None;
    }
    Some(Hover {
        range,
        declaration: functions
            .into_iter()
            .map(|function| function.signature.label)
            .collect::<Vec<_>>()
            .join("\n"),
    })
}

fn parsed(prepared: &Prepared, position: Span) -> Option<Vec<Callable>> {
    let program = &prepared.program;
    let metadata = &prepared.metadata;
    let tokens = &prepared.unit.tokens;
    let selected = selected(tokens, position)?;
    let mut query = Query::new(prepared, selected, false);
    for (function, owner) in program
        .functions
        .iter()
        .map(|function| (function, None))
        .chain(program.classes.iter().flat_map(|class| {
            class
                .methods
                .iter()
                .map(move |function| (function, Some(class.name.as_str())))
        }))
        .chain(
            metadata
                .callable_declarations
                .iter()
                .map(|(function, owner)| (function, owner.as_deref())),
        )
    {
        if query.selected_name(function.span, &function.name) {
            return Some(vec![query.function(function, owner, &HashMap::new())]);
        }
    }
    query.visit();
    query.answer
}

impl Query<'_> {
    pub fn definition_return(
        &self,
        declaration: &parser::Function,
        owner: Option<&str>,
    ) -> Option<&str> {
        let candidates = self
            .program
            .functions
            .iter()
            .map(|function| (function, None))
            .chain(self.program.classes.iter().flat_map(|class| {
                class
                    .methods
                    .iter()
                    .map(move |function| (function, Some(class.name.as_str())))
            }));
        let mut result = None;
        for (function, candidate_owner) in candidates {
            if owner.map(|owner| owner.split('<').next().unwrap_or(owner)) != candidate_owner
                || function.name != declaration.name
                || function.generics != declaration.generics
                || function.variadic != declaration.variadic
                || function.params.len() != declaration.params.len()
                || !function
                    .params
                    .iter()
                    .zip(&declaration.params)
                    .all(|(left, right)| {
                        left.ty.parameter_name() == right.ty.parameter_name()
                            && left.ty.reference == right.ty.reference
                    })
                || matches!(function.body.kind, parser::StmtKind::Empty)
            {
                continue;
            }
            let ty = self.types().function_return(function.span)?;
            if result.is_some_and(|prior| prior != ty) {
                return None;
            }
            result = Some(ty);
        }
        result
    }

    pub fn parameter_spelling(&self, parameter: &parser::Decl) -> Option<String> {
        let ranges = self
            .metadata
            .declarations
            .get(&(parameter.span.line, parameter.span.column))?;
        super::super::symbols::ranges::declaration_text(self.source, self.tokens, ranges, None)
    }

    pub fn parameter_default(
        &self,
        declaration: &parser::Function,
        owner: Option<&str>,
        index: usize,
    ) -> Option<&Expr> {
        let candidates = self
            .program
            .functions
            .iter()
            .map(|function| (function, None))
            .chain(self.program.classes.iter().flat_map(|class| {
                class
                    .methods
                    .iter()
                    .map(move |function| (function, Some(class.name.as_str())))
            }))
            .chain(
                self.metadata
                    .callable_declarations
                    .iter()
                    .map(|(function, owner)| (function, owner.as_deref())),
            );
        candidates
            .filter(|(function, candidate_owner)| {
                owner.map(|owner| owner.split('<').next().unwrap_or(owner)) == *candidate_owner
                    && function.name == declaration.name
                    && function.generics == declaration.generics
                    && function.variadic == declaration.variadic
                    && function.params.len() == declaration.params.len()
                    && function
                        .params
                        .iter()
                        .zip(&declaration.params)
                        .all(|(left, right)| {
                            left.ty.parameter_name() == right.ty.parameter_name()
                                && left.ty.reference == right.ty.reference
                        })
            })
            .find_map(|(function, _)| function.params.get(index)?.init.first())
    }

    fn method_header(&self, function: &parser::Function) -> Option<&[String]> {
        self.metadata
            .class_declarations
            .values()
            .find_map(|class| {
                class
                    .methods
                    .get(&(function.span.line, function.span.column))
            })
            .map(|(_, spelling)| spelling.as_slice())
    }

    pub fn name_separator(&self, function: &parser::Function) -> &'static str {
        let previous = self
            .tokens
            .iter()
            .position(|token| {
                token.span.line == function.span.line && token.span.column == function.span.column
            })
            .and_then(|index| index.checked_sub(1))
            .and_then(|index| self.tokens.get(index));
        if previous.is_some_and(|token| {
            token.span.line == function.span.line
                && token.span.column + token.source_length == function.span.column
        }) {
            ""
        } else {
            " "
        }
    }

    pub fn void_parameters(&self, function: &parser::Function) -> bool {
        if let Some(ranges) = self
            .metadata
            .declarations
            .get(&(function.span.line, function.span.column))
        {
            return ranges.first().is_some_and(|range| {
                self.tokens
                    .get(range.end)
                    .is_some_and(|token| token.text == "void")
                    && self
                        .tokens
                        .get(range.end + 1)
                        .is_some_and(|token| token.text == ")")
            });
        }
        self.method_header(function).is_some_and(|header| {
            header
                .windows(3)
                .any(|tokens| tokens[0] == "(" && tokens[1] == "void" && tokens[2] == ")")
        })
    }

    pub fn return_spelling(&self, function: &parser::Function) -> Option<String> {
        if let Some(ranges) = self
            .metadata
            .declarations
            .get(&(function.span.line, function.span.column))
        {
            let start = ranges.first()?.start;
            let end = self.tokens.iter().position(|token| {
                token.span.line == function.span.line && token.span.column == function.span.column
            })?;
            return super::super::symbols::ranges::declaration_text(
                self.source,
                self.tokens,
                &[start..end],
                None,
            );
        }
        let header = self.method_header(function)?;
        let name = template_parts(&function.name).0.rsplit("::").next()?;
        let end = header
            .windows(2)
            .position(|pair| pair[0] == name && pair[1] == "(")?;
        (end > 0).then(|| header[..end].join(" "))
    }

    pub fn function_suffix(&self, function: &parser::Function) -> Option<String> {
        let suffix = if let Some(ranges) = self
            .metadata
            .declarations
            .get(&(function.span.line, function.span.column))
        {
            let closing = self.tokens.get(ranges.last()?.clone())?;
            if closing.first()?.text != ")" {
                return None;
            }
            closing[1..]
                .iter()
                .map(|token| token.text.as_str())
                .collect::<Vec<_>>()
                .join(" ")
        } else {
            let header = self.method_header(function)?;
            let close = header.iter().rposition(|text| text == ")")?;
            header[close + 1..].join(" ")
        };
        Some(if suffix.is_empty() {
            suffix
        } else {
            format!(" {suffix}")
        })
    }
}
