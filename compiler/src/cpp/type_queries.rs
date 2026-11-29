//! Compiler-backed editor type facts, without entry-point checks or Wasm emission.
//!
//! Keys are original AST declaration/call spans, never identifier spellings. A
//! template source position is usable only when all observed specializations
//! agree; missing/failed deduction is not replaced with a guessed type.
#[cfg(test)]
use super::token;
use super::{lower, parser};
use crate::Span;
use std::collections::{HashMap, HashSet};

type Key = (usize, usize);
type Facts = HashMap<Key, Option<String>>;

#[derive(Clone, PartialEq, Eq)]
pub(super) enum OperatorFact {
    Builtin(String),
    Overload(usize, usize),
}

#[derive(Default)]
struct ExpressionFrame {
    operator: Option<(Key, String)>,
    operands: Vec<Option<String>>,
    selected: Option<Key>,
    overloaded: bool,
    alias: Option<Key>,
}
#[derive(Default)]
pub(crate) struct TypeQueries {
    variables: Facts,
    auto_types: Facts,
    returns: Facts,
    calls: Facts,
    named_calls: Facts,
    selected_calls: HashMap<Key, Option<Key>>,
    indexes: HashMap<(Key, Key), Option<String>>,
    member_spans: HashMap<(usize, usize, String), Vec<Span>>,
    auto_parameters: HashMap<Key, usize>,
    contexts: HashSet<Key>,
    recovered_bodies: HashSet<Key>,
    operator_spans: HashMap<(usize, usize, String, usize, usize), Span>,
    operators: HashMap<Key, Option<OperatorFact>>,
    expressions: Vec<ExpressionFrame>,
    operator_mode: bool,
    operator_names: HashMap<Key, String>,
}

impl TypeQueries {
    pub(super) fn for_operators(program: &parser::Program, metadata: &parser::SymbolMetadata) -> Self {
        lower::query_operators(program, metadata)
    }

    pub(super) fn querying_operators(&self) -> bool { self.operator_mode }

    pub(super) fn enable_operators(&mut self, program: &parser::Program, metadata: &parser::SymbolMetadata) {
        self.operator_mode = true;
        self.operator_spans = metadata.operator_spans.clone();
        self.operator_names = program.functions.iter()
            .chain(program.classes.iter().flat_map(|class| class.methods.iter()))
            .chain(metadata.callable_declarations.iter().map(|(function, _)| function))
            .filter(|function| function.name.contains("operator"))
            .map(|function| (key(function.span), function.name.clone()))
            .collect();
    }

    pub(super) fn operator(&self, token: Span) -> Option<&OperatorFact> {
        self.operators.get(&key(token))?.as_ref()
    }

    pub(super) fn begin_expression(&mut self, expression: &parser::Expr) {
        let operator = match &expression.kind {
            parser::ExprKind::Unary(op, operand) | parser::ExprKind::Binary(op, _, operand) => {
                self.operator_spans.get(&(
                    expression.span.line, expression.span.column, op.clone(),
                    operand.span.line, operand.span.column,
                )).map(|span| (key(*span), op.clone()))
            }
            parser::ExprKind::Index(_, operand) | parser::ExprKind::Conditional(_, _, operand) => {
                let op = if matches!(expression.kind, parser::ExprKind::Index(_, _)) { "[]" } else { "?:" };
                self.operator_spans.get(&(
                    expression.span.line, expression.span.column, op.into(),
                    operand.span.line, operand.span.column,
                )).map(|span| (key(*span), op.into()))
            }
            parser::ExprKind::Call(callee, _) => {
                self.operator_spans.get(&(
                    expression.span.line, expression.span.column, "()".into(),
                    parser::callable_depth(callee), 0,
                )).map(|span| (key(*span), "()".into()))
            }
            parser::ExprKind::SizeOf(_) | parser::ExprKind::SizeOfType(_) => {
                self.operator_spans.get(&(
                    expression.span.line, expression.span.column, "sizeof".into(),
                    expression.span.line, expression.span.column,
                )).map(|span| (key(*span), "sizeof".into()))
            }
            _ => None,
        };
        let alias = if let parser::ExprKind::Conditional(_, _, operand) = &expression.kind {
            self.operator_spans.get(&(
                expression.span.line, expression.span.column, ":".into(),
                operand.span.line, operand.span.column,
            )).map(|span| key(*span))
        } else { None };
        self.expressions.push(ExpressionFrame { operator, alias, ..ExpressionFrame::default() });
    }

    pub(super) fn type_operand(&mut self, ty: Option<String>) {
        if let Some(frame) = self.expressions.last_mut() { frame.operands.push(ty); }
    }

    pub(super) fn selected_operator(&mut self, function: &parser::Function) {
        let Some(frame) = self.expressions.last_mut() else { return; };
        let Some((_, operator)) = &frame.operator else { return; };
        let expected = format!("operator{}", operator.trim_start_matches("post"));
        let lowered_name = function.name.rsplit("::").next().unwrap_or(&function.name);
        if lowered_name.strip_prefix(&expected).is_some_and(|suffix| {
            suffix.is_empty() || suffix.starts_with('#') || suffix.starts_with('@')
        }) {
            frame.overloaded = true;
        }
        if self.operator_names.get(&key(function.span))
            .and_then(|name| name.rsplit("::").next()) == Some(expected.as_str())
        {
            frame.selected = Some(key(function.span));
            frame.overloaded = true;
        }
    }

    pub(super) fn end_expression(&mut self, result: Option<String>) {
        let frame = self.expressions.pop().unwrap();
        if let Some((token, op)) = frame.operator {
            let fact = result.as_ref().and_then(|result| {
                if let Some((line, column)) = frame.selected {
                    return Some(OperatorFact::Overload(line, column));
                }
                if frame.overloaded || op == "()" { return None; }
                let operands = frame.operands.into_iter().collect::<Option<Vec<_>>>()?;
                if op == "sizeof" {
                    return Some(OperatorFact::Builtin(format!("{result} sizeof({})", operands.join(", "))));
                }
                Some(OperatorFact::Builtin(format!(
                    "{result} operator{}({}){}",
                    op.trim_start_matches("post"), operands.join(", "),
                    if op.starts_with("post") { " (postfix)" } else { "" },
                )))
            });
            for token in std::iter::once(token).chain(frame.alias) {
                self.operators.entry(token).and_modify(|prior| {
                    if *prior != fact { *prior = None; }
                }).or_insert_with(|| fact.clone());
            }
        }
        if let Some(parent) = self.expressions.last_mut() {
            parent.operands.push(result);
        }
    }

    #[cfg(test)]
    pub(crate) fn new(source: &str) -> Option<Self> {
        let mut tokens = token::preprocess_for_symbols(source).ok()?;
        let (program, metadata) = parser::parse_for_symbols(&mut tokens).ok()?;
        Some(Self::from_program(&program, &metadata))
    }

    pub(super) fn from_program(
        program: &parser::Program,
        metadata: &parser::SymbolMetadata,
    ) -> Self {
        lower::query_types(program, metadata)
    }

    /// Canonical compiler type, including references actually modeled by Ty.
    pub(crate) fn variable_type(&self, declaration: Span) -> Option<&str> {
        get(&self.variables, declaration)
    }

    /// Replacement for the declaration's `auto` token, excluding explicit
    /// pointer/reference declarators, so source qualifiers can be retained.
    pub(crate) fn auto_replacement(&self, declaration: Span) -> Option<&str> {
        get(&self.auto_types, declaration)
    }

    /// Actual inferred return at a function definition (not an overload guess).
    pub(crate) fn function_return(&self, declaration: Span) -> Option<&str> {
        get(&self.returns, declaration)
    }

    /// Actual result of a resolved call at the call expression's AST start.
    pub(crate) fn call_result(&self, expression: Span) -> Option<&str> {
        get(&self.calls, expression)
    }

    /// Call result at the actual callee/member name token. Unlike call_result,
    /// nested receiver calls do not share this position.
    pub(crate) fn call_name_result(&self, name: Span) -> Option<&str> {
        get(&self.named_calls, name)
    }

    /// The selected declaration, or a disagreement across specializations.
    pub(super) fn call_declaration(&self, callee: Span) -> Option<Option<Span>> {
        self.selected_calls
            .get(&key(callee))
            .map(|declaration| declaration.map(|(line, column)| Span { line, column }))
    }

    pub(super) fn selected_call(&mut self, callee: Span, declaration: Span) {
        if callee.line != 0 {
            merge_type(&mut self.selected_calls, key(callee), Some(key(declaration)));
        }
    }

    /// Absent when lowering could not determine a result. An observed
    /// disagreement is distinct: syntax recovery must not replace it.
    pub(super) fn index_result(&self, expression: Span, operand: Span) -> Option<Option<&str>> {
        self.indexes
            .get(&(key(expression), key(operand)))
            .map(Option::as_deref)
    }

    /// Whether concrete parameter types were available for a function body.
    pub(crate) fn has_function_context(&self, declaration: Span) -> bool {
        self.contexts.contains(&key(declaration))
    }

    pub(super) fn with_metadata(
        program: &parser::Program,
        metadata: &parser::SymbolMetadata,
    ) -> Self {
        Self {
            recovered_bodies: metadata.recovered_bodies.clone(),
            member_spans: metadata.member_spans.clone(),
            auto_parameters: program
                .functions
                .iter()
                .chain(
                    program
                        .classes
                        .iter()
                        .flat_map(|class| class.methods.iter()),
                )
                .flat_map(|function| &function.params)
                .filter(|parameter| parameter.ty.name.trim_end_matches('*') == "auto")
                .map(|parameter| (key(parameter.span), parameter.ty.name.len() - "auto".len()))
                .collect(),
            ..Self::default()
        }
    }

    pub(super) fn recovered_body(&self, body: Span) -> bool {
        self.recovered_bodies.contains(&key(body))
    }

    pub(super) fn auto_parameter_pointers(&self, parameter: Span) -> Option<usize> {
        self.auto_parameters.get(&key(parameter)).copied()
    }

    pub(super) fn variable(&mut self, span: Span, ty: Option<String>, auto: Option<String>) {
        merge(&mut self.variables, span, ty);
        merge(&mut self.auto_types, span, auto);
    }

    pub(super) fn returned(&mut self, span: Span, ty: Option<String>) {
        merge(&mut self.returns, span, ty);
    }

    pub(super) fn called(&mut self, expression: &parser::Expr, ty: Option<String>) {
        let parser::ExprKind::Call(callee, _) = &expression.kind else {
            return;
        };
        let name_span = match &callee.kind {
            parser::ExprKind::Var(_) => Some(callee.span),
            parser::ExprKind::Member(_, name) => self
                .member_spans
                .get(&(
                    callee.span.line,
                    callee.span.column,
                    name.split('<').next().unwrap_or(name).into(),
                ))
                .filter(|spans| spans.len() == 1)
                .map(|spans| spans[0]),
            _ => None,
        };
        if let Some(span) = name_span {
            merge(&mut self.named_calls, span, ty.clone());
        }
        merge(&mut self.calls, expression.span, ty);
    }

    pub(super) fn indexed(&mut self, expression: Span, operand: Span, ty: String) {
        if expression.line != 0 {
            merge_type(&mut self.indexes, (key(expression), key(operand)), Some(ty));
        }
    }

    pub(super) fn context(&mut self, span: Span) {
        self.contexts.insert(key(span));
    }
}

fn key(span: Span) -> Key {
    (span.line, span.column)
}

fn get(facts: &Facts, span: Span) -> Option<&str> {
    facts.get(&key(span))?.as_deref()
}

fn merge(facts: &mut Facts, span: Span, ty: Option<String>) {
    if span.line != 0 {
        merge_type(facts, key(span), ty);
    }
}

fn merge_type<K: Eq + std::hash::Hash, T: PartialEq>(
    facts: &mut HashMap<K, Option<T>>,
    key: K,
    ty: Option<T>,
) {
    facts
        .entry(key)
        .and_modify(|prior| {
            if *prior != ty {
                *prior = None;
            }
        })
        .or_insert(ty);
}

#[cfg(test)]
mod tests;
