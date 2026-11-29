//! Reliable AST traversal with declaration order and lexical scope boundaries.
use super::{
    Binding, Query, parser,
    ranges::{identifier, same_span},
};
use crate::Span;
use crate::symbols::{COMPLETION_MARKER, OccurrenceRole};
use parser::{Decl, Expr, ExprKind, Program, Stmt, StmtKind};
use std::collections::{HashMap, HashSet};

impl Query<'_> {
    fn import_name(&mut self, target: &str, at: Span) {
        let leaf = target.rsplit("::").next().unwrap_or(target);
        if !identifier(leaf)
            || self
                .scopes
                .iter()
                .skip(1)
                .any(|scope| scope.contains_key(leaf))
        {
            return;
        }
        let location = self.resolve(target, at);
        let scope = self.scopes.last_mut().unwrap();
        if let Some(binding) = scope.get(leaf) {
            if binding
                .location()
                .zip(location.as_ref())
                .is_some_and(|(a, b)| same_span(a.span, b.span))
            {
                return;
            }
            scope.insert(leaf.into(), Binding::Imported(None));
        } else {
            scope.insert(leaf.into(), Binding::Imported(location));
        }
    }

    fn using(&mut self, using: &parser::Using, program: &Program, at: Span) {
        let parser::Using::Namespace(namespace) = using else {
            let parser::Using::Declaration(target) = using else {
                unreachable!()
            };
            self.import_name(target, at);
            return;
        };
        let mut pending = vec![namespace.trim_start_matches("::").to_string()];
        let mut visited = HashSet::new();
        while let Some(namespace) = pending.pop() {
            if !visited.insert(namespace.clone()) {
                continue;
            }
            let prefix = format!("{namespace}::");
            for name in program
                .functions
                .iter()
                .map(|function| function.name.as_str())
                .chain(
                    program
                        .globals
                        .iter()
                        .flat_map(|decl| decl.names.iter().map(String::as_str)),
                )
            {
                if let Some(leaf) = name.strip_prefix(&prefix).filter(|name| identifier(name))
                    && !self.functions.contains_key(leaf)
                    && !self.scopes[0]
                        .get(leaf)
                        .and_then(Binding::location)
                        .is_some_and(|range| super::ranges::before(range.span, at))
                {
                    self.import_name(name, at);
                }
            }
            for (_, using) in program
                .namespace_usings
                .get(&namespace)
                .into_iter()
                .flatten()
                .filter(|(span, _)| (span.line, span.column) <= (at.line, at.column))
            {
                match using {
                    parser::Using::Namespace(target) => {
                        pending.push(target.trim_start_matches("::").into())
                    }
                    parser::Using::Declaration(target) => self.import_name(target, at),
                }
            }
        }
    }

    pub(super) fn visit(&mut self, program: &Program) {
        if let Some(semantic) = &mut self.semantic {
            for function in &program.functions {
                semantic.kinds.insert(
                    (function.span.line, function.span.column),
                    crate::symbols::semantic::FUNCTION,
                );
            }
        }
        self.scopes.push(HashMap::new());
        for declaration in &program.globals {
            self.declaration(declaration);
        }
        let functions = program
            .functions
            .iter()
            .map(|function| (function, None))
            .chain(program.classes.iter().flat_map(|class| {
                class
                    .methods
                    .iter()
                    .map(move |function| (function, Some(class)))
            }));
        for (function, owner) in functions {
            let concrete = self
                .types
                .as_ref()
                .is_some_and(|types| types.has_function_context(function.span));
            if (!function.generics.is_empty() && !concrete)
                || (!self
                    .parameter_types
                    .contains_key(&(function.span.line, function.span.column))
                    && !concrete)
            {
                continue;
            }
            self.allow_functions = owner.is_none();
            if owner.is_none() && self.interested(&function.name, function.span) {
                self.occurrence(
                    &function.name,
                    function.span,
                    self.function(&function.name),
                    OccurrenceRole::Declaration,
                );
            }
            self.scopes.push(HashMap::new());
            if let Some((namespace, _)) = function.name.rsplit_once("::") {
                self.using(
                    &parser::Using::Namespace(namespace.into()),
                    program,
                    function.span,
                );
            }
            if let Some(owner) = owner {
                for name in owner
                    .fields
                    .iter()
                    .flat_map(|field| &field.names)
                    .chain(owner.methods.iter().map(|method| &method.name))
                {
                    self.scopes
                        .last_mut()
                        .unwrap()
                        .insert(name.clone(), Binding::Declaration(None));
                }
            }
            for using in &function.usings {
                self.using(using, program, function.span);
            }
            if let Some(semantic) = &mut self.semantic {
                semantic.declaration_kind = crate::symbols::semantic::PARAMETER;
            }
            for param in &function.params {
                self.declaration(param);
            }
            if let Some(semantic) = &mut self.semantic {
                semantic.declaration_kind = crate::symbols::semantic::VARIABLE;
            }
            self.in_body = true;
            // Parameters and the outermost function body share their scope.
            if let StmtKind::Block(body) = &function.body.kind {
                for statement in body {
                    self.statement(statement, program);
                }
            }
            self.scopes.pop();
            self.in_body = false;
        }
        self.scopes.pop();
    }

    fn declaration(&mut self, declaration: &Decl) {
        for dimension in &declaration.dims {
            self.expression(dimension);
        }
        for name in &declaration.names {
            // Completion collects every binding, including unsupported
            // declarations whose missing location blocks an outer name.
            if !self.completing
                && self.semantic.is_none()
                && name.rsplit("::").next() != Some(self.selected.text.as_str())
            {
                continue;
            }
            let location = if (self.completing || self.semantic.is_some())
                && matches!(
                    self.scopes.last().unwrap().get(name),
                    Some(Binding::Declaration(_))
                ) {
                None
            } else {
                self.location(name, declaration.span)
            };
            if let (Some(semantic), Some(location)) = (&mut self.semantic, &location) {
                semantic.kinds.insert(
                    (location.span.line, location.span.column),
                    semantic.declaration_kind,
                );
            }
            if self.interested(name, declaration.span) {
                self.occurrence(
                    name,
                    declaration.span,
                    location.clone(),
                    OccurrenceRole::Declaration,
                );
            }
            self.scopes
                .last_mut()
                .unwrap()
                .insert(name.clone(), Binding::Declaration(location));
        }
        for initializer in &declaration.init {
            self.expression(initializer);
        }
    }

    fn scoped_statement(&mut self, statement: &Stmt, program: &Program) {
        let allow_functions = self.allow_functions;
        self.scopes.push(HashMap::new());
        self.statement(statement, program);
        self.scopes.pop();
        self.allow_functions = allow_functions;
    }

    fn statement(&mut self, statement: &Stmt, program: &Program) {
        match &statement.kind {
            StmtKind::Using(using) => self.using(using, program, statement.span),
            StmtKind::Block(statements) => {
                let allow_functions = self.allow_functions;
                self.scopes.push(HashMap::new());
                for statement in statements {
                    self.statement(statement, program);
                }
                self.scopes.pop();
                self.allow_functions = allow_functions;
            }
            StmtKind::Declare(declarations) | StmtKind::Static(declarations) => {
                for declaration in declarations {
                    self.declaration(declaration);
                }
            }
            StmtKind::Expr(expression) | StmtKind::Return(Some(expression)) => {
                self.expression(expression);
            }
            StmtKind::If(condition, yes, no) | StmtKind::IfConstexpr(condition, yes, no) => {
                self.expression(condition);
                self.scoped_statement(yes, program);
                if let Some(no) = no {
                    self.scoped_statement(no, program);
                }
            }
            StmtKind::While(condition, body) => {
                self.expression(condition);
                self.scoped_statement(body, program);
            }
            StmtKind::Do(body, condition) => {
                self.scoped_statement(body, program);
                self.expression(condition);
            }
            StmtKind::For(initializer, condition, step, body) => {
                let allow_functions = self.allow_functions;
                self.scopes.push(HashMap::new());
                self.statement(initializer, program);
                if let Some(condition) = condition {
                    self.expression(condition);
                }
                if let Some(step) = step {
                    self.expression(step);
                }
                self.scoped_statement(body, program);
                self.scopes.pop();
                self.allow_functions = allow_functions;
            }
            StmtKind::Range(declaration, range, body) => {
                self.expression(range);
                self.scopes.push(HashMap::new());
                self.declaration(declaration);
                self.scoped_statement(body, program);
                self.scopes.pop();
            }
            StmtKind::Switch(value, cases) => {
                let allow_functions = self.allow_functions;
                self.expression(value);
                self.scopes.push(HashMap::new());
                for (case, body) in cases {
                    if let Some((first, last)) = case {
                        self.expression(first);
                        if let Some(last) = last {
                            self.expression(last);
                        }
                    }
                    for statement in body {
                        self.statement(statement, program);
                    }
                }
                self.scopes.pop();
                self.allow_functions = allow_functions;
            }
            StmtKind::Empty => {
                if let Some(name) = self
                    .scope_aliases
                    .get(&(statement.span.line, statement.span.column))
                {
                    self.scopes
                        .last_mut()
                        .unwrap()
                        .insert(name.clone(), Binding::Declaration(None));
                }
            }
            StmtKind::Initialize(_, _)
            | StmtKind::Defaulted
            | StmtKind::Deleted
            | StmtKind::Return(None)
            | StmtKind::Break
            | StmtKind::Continue => {}
        }
    }

    fn expression(&mut self, expression: &Expr) {
        match &expression.kind {
            ExprKind::Var(name) => {
                if self.completing && self.in_body && self.selected(name, expression.span) {
                    if let Some((namespace, leaf)) = name.rsplit_once("::") {
                        if leaf == COMPLETION_MARKER {
                            self.snapshot_namespace(expression.span, Some(namespace));
                        }
                    }
                }
                if self.completing
                    && self.in_body
                    && same_span(expression.span, self.selected.span)
                    && name != COMPLETION_MARKER
                {
                    // Explicit template/qualified identifiers must not become
                    // ordinary names when the fallback drops their suffix.
                    self.completion_blocked = true;
                }
                if self.completing
                    && self.in_body
                    && name == COMPLETION_MARKER
                    && self.selected(name, expression.span)
                    && self.location(name, expression.span).is_some()
                {
                    self.snapshot(expression.span);
                }
                if self.interested(name, expression.span) {
                    self.occurrence(
                        name,
                        expression.span,
                        self.resolve(name, expression.span),
                        OccurrenceRole::Reference,
                    );
                }
            }
            ExprKind::Unary(_, value)
            | ExprKind::SizeOf(value)
            | ExprKind::Cast(_, _, value)
            | ExprKind::VaArg(value, _)
            | ExprKind::Member(value, _) => self.expression(value),
            ExprKind::Binary(_, left, right) | ExprKind::Index(left, right) => {
                self.expression(left);
                self.expression(right);
            }
            ExprKind::Conditional(condition, yes, no) => {
                self.expression(condition);
                self.expression(yes);
                self.expression(no);
            }
            ExprKind::Call(callee, arguments) => {
                if let ExprKind::Var(name) = &callee.kind
                    && same_span(callee.span, self.selected.span)
                    && name == &self.selected.text
                    && identifier(name)
                {
                    self.selected_call = true;
                }
                self.expression(callee);
                for argument in arguments {
                    self.expression(argument);
                }
            }
            ExprKind::Construct(_, _)
                if self.completing
                    && self.in_body
                    && same_span(expression.span, self.selected.span) =>
            {
                self.completion_blocked = true;
            }
            ExprKind::Init(values) | ExprKind::Construct(_, values) => {
                for value in values {
                    self.expression(value);
                }
            }
            // Capture bindings and dependent/member lookup deliberately do not
            // reuse the enclosing scopes. Unsupported lookup yields no result.
            ExprKind::Lambda(_, _, _) | ExprKind::Literal(_, _) | ExprKind::SizeOfType(_) => {}
        }
    }
}
