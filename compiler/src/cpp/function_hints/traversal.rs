use super::*;
use query::Query;

fn key(span: Span) -> (usize, usize) {
    (span.line, span.column)
}

impl Query<'_> {
    pub fn visit(&mut self) {
        if self.scopes.is_empty() {
            self.push();
        }
        for declaration in &self.program.globals {
            self.namespace = declaration
                .names
                .first()
                .and_then(|name| name.rsplit_once("::"))
                .map_or("", |(namespace, _)| namespace)
                .into();
            self.set_imports(
                self.program
                    .global_usings
                    .get(&key(declaration.span))
                    .map_or(&[], Vec::as_slice),
            );
            self.declaration(declaration);
        }
        self.set_imports(&[]);
        for function in &self.program.functions {
            self.namespace = function
                .name
                .rsplit_once("::")
                .map_or("", |(namespace, _)| namespace)
                .into();
            self.push();
            for using in &function.usings {
                self.using(using);
            }
            for parameter in &function.params {
                self.declaration(parameter);
            }
            self.statement(&function.body);
            self.pop();
        }
        for class in &self.program.classes {
            self.namespace = class
                .name
                .rsplit_once("::")
                .map_or("", |(namespace, _)| namespace)
                .into();
            for method in &class.methods {
                self.push();
                self.bind("this", Some(format!("{}*", class.name)));
                for field in &class.fields {
                    for name in &field.names {
                        self.bind(name, Some(field.ty.name.clone()));
                        self.bind(
                            &format!("{}::{name}", class.name),
                            Some(field.ty.name.clone()),
                        );
                    }
                }
                for using in &method.usings {
                    self.using(using);
                }
                for parameter in &method.params {
                    self.declaration(parameter);
                }
                self.statement(&method.body);
                self.pop();
            }
        }
    }

    fn declaration(&mut self, declaration: &parser::Decl) {
        for dimension in &declaration.dims {
            self.expression(dimension);
        }
        let automatic = declaration.ty.name.trim_end_matches('*') == "auto";
        let mut ty = if automatic {
            self.types()
                .variable_type(declaration.span)
                .map(|ty| ty.trim_end_matches('&').to_string())
                .or_else(|| {
                    declaration
                        .init
                        .first()
                        .and_then(|init| self.infer(init))
                })
        } else {
            Some(declaration.ty.name.clone())
        };
        for _ in &declaration.dims {
            ty = ty.map(|ty| format!("{ty}*"));
        }
        for name in &declaration.names {
            self.bind(name, ty.clone());
        }
        for init in &declaration.init {
            self.expression(init);
        }
    }

    fn scoped(&mut self, statement: &parser::Stmt) {
        self.push();
        self.statement(statement);
        self.pop();
    }

    fn statement(&mut self, statement: &parser::Stmt) {
        use parser::StmtKind::*;
        match &statement.kind {
            Using(using) => self.using(using),
            Block(statements) => {
                self.push();
                for statement in statements {
                    self.statement(statement);
                }
                self.pop();
            }
            Declare(declarations) | Static(declarations) => {
                for declaration in declarations {
                    self.declaration(declaration);
                }
            }
            Expr(expression) | Return(Some(expression)) => self.expression(expression),
            If(condition, yes, no) | IfConstexpr(condition, yes, no) => {
                self.expression(condition);
                self.scoped(yes);
                if let Some(no) = no {
                    self.scoped(no);
                }
            }
            While(condition, body) => {
                self.expression(condition);
                self.scoped(body);
            }
            Do(body, condition) => {
                self.scoped(body);
                self.expression(condition);
            }
            For(init, condition, step, body) => {
                self.push();
                self.statement(init);
                if let Some(condition) = condition {
                    self.expression(condition);
                }
                if let Some(step) = step {
                    self.expression(step);
                }
                self.scoped(body);
                self.pop();
            }
            Range(declaration, range, body) => {
                self.expression(range);
                self.push();
                let ty = self
                    .types()
                    .variable_type(declaration.span)
                    .map(|ty| ty.trim_end_matches('&').to_string())
                    .or_else(|| self.infer(range).and_then(|ty| self.element_type(&ty)));
                for name in &declaration.names {
                    self.bind(
                        name,
                        if declaration.ty.name == "auto" {
                            ty.clone()
                        } else {
                            Some(declaration.ty.name.clone())
                        },
                    );
                }
                self.scoped(body);
                self.pop();
            }
            Switch(value, cases) => {
                self.expression(value);
                self.push();
                for (case, body) in cases {
                    if let Some((first, last)) = case {
                        self.expression(first);
                        if let Some(last) = last {
                            self.expression(last);
                        }
                    }
                    for statement in body {
                        self.statement(statement);
                    }
                }
                self.pop();
            }
            Initialize(_, args) => {
                for arg in args {
                    self.expression(arg);
                }
            }
            Empty => {
                if let Some(name) = self.metadata.scope_aliases.get(&key(statement.span)) {
                    self.bind(name, None);
                }
            }
            Defaulted | Deleted | Return(None) | Break | Continue => {}
        }
    }

    pub(super) fn selected_name(&self, span: Span, name: &str) -> bool {
        let selected = &self.tokens[self.selected];
        if key(span) > key(selected.span) {
            return false;
        }
        if declarations::unqualified(name).split('<').next() != Some(selected.text.as_str()) {
            return false;
        }
        let Some(start) = self
            .tokens
            .iter()
            .position(|token| key(token.span) == key(span))
        else {
            return false;
        };
        if start > self.selected {
            return false;
        }
        // The parser has already distinguished paths/templates from operators.
        // Require the selected token to lie in this Var's lexical path, not a later expression.
        let mut index = start;
        if self.tokens[index].text == "::" {
            index += 1;
        }
        while index < self.tokens.len() {
            if index == self.selected {
                return true;
            }
            index += 1;
            if self
                .tokens
                .get(index)
                .is_some_and(|token| token.text == "::")
            {
                index += 1;
                continue;
            }
            if self
                .tokens
                .get(index)
                .is_some_and(|token| token.text == "<")
                && name.contains('<')
            {
                let mut depth = 1isize;
                index += 1;
                while index < self.tokens.len() && depth > 0 {
                    match self.tokens[index].text.as_str() {
                        "<" => depth += 1,
                        ">" => depth -= 1,
                        ">>" => depth -= 2,
                        _ => {}
                    }
                    index += 1;
                }
                if self
                    .tokens
                    .get(index)
                    .is_some_and(|token| token.text == "::")
                {
                    index += 1;
                    continue;
                }
            }
            break;
        }
        false
    }

    fn expression(&mut self, expr: &Expr) {
        enum Work<'a> {
            Visit(&'a Expr),
            AfterChild(&'a Expr),
        }
        use Work::*;

        let mut pending = Vec::new();
        let mut current = Visit(expr);
        loop {
            let next = match current {
                Visit(expr) => match &expr.kind {
                    ExprKind::Var(name) => {
                        if self.selected_name(expr.span, name) {
                            if self.completing {
                                let qualifier = name.rsplit_once("::").map_or(
                                    "",
                                    |(namespace, _)| &name[..namespace.len() + 2],
                                );
                                self.answer =
                                    Some(self.ordinary(self.completion_prefix, qualifier));
                            } else {
                                self.answer = Some(self.named(name));
                            }
                        }
                        None
                    }
                    ExprKind::Member(receiver, _) | ExprKind::Call(receiver, _) => {
                        pending.push(AfterChild(expr));
                        Some(receiver.as_ref())
                    }
                    ExprKind::Unary(_, value)
                    | ExprKind::SizeOf(value)
                    | ExprKind::Cast(_, _, value)
                    | ExprKind::VaArg(value, _) => Some(value.as_ref()),
                    ExprKind::Binary(_, left, right) | ExprKind::Index(left, right) => {
                        pending.push(Visit(right));
                        Some(left.as_ref())
                    }
                    ExprKind::Conditional(condition, yes, no) => {
                        pending.push(Visit(no));
                        pending.push(Visit(yes));
                        Some(condition.as_ref())
                    }
                    ExprKind::Construct(_, args) | ExprKind::Init(args) => {
                        args.split_first().map(|(first, rest)| {
                            pending.extend(rest.iter().rev().map(Visit));
                            first
                        })
                    }
                    ExprKind::Lambda(default, captures, function) => {
                        self.lambda(*default, captures, function);
                        None
                    }
                    ExprKind::Literal(..) | ExprKind::SizeOfType(_) => None,
                },
                AfterChild(expr) => match &expr.kind {
                    ExprKind::Member(receiver, name) => {
                        self.member_expression(expr.span, receiver, name);
                        None
                    }
                    ExprKind::Call(callee, args) => {
                        self.call_expression(expr, callee);
                        pending.extend(args.iter().rev().map(Visit));
                        None
                    }
                    _ => unreachable!(),
                },
            };

            let Some(next) = next.map(Visit).or_else(|| pending.pop()) else {
                return;
            };
            current = next;
        }
    }

    fn member_expression(&mut self, expr_span: Span, receiver: &Expr, name: &str) {
        let member = declarations::template_parts(name).0;
        let map_key = (expr_span.line, expr_span.column, member.to_string());
        let count = self.member_counts.entry(map_key.clone()).or_default();
        let span = self
            .metadata
            .member_spans
            .get(&map_key)
            .and_then(|spans| spans.get(*count))
            .copied();
        *count += 1;
        if span.is_some_and(|span| key(span) == key(self.tokens[self.selected].span)) {
            self.member = true;
            let separator = if self.selected > 0 && self.tokens[self.selected - 1].text == "template" {
                self.selected.checked_sub(2)
            } else {
                self.selected.checked_sub(1)
            };
            let arrow = separator.is_some_and(|index| self.tokens[index].text == "->");
            let ty = self.infer(receiver).and_then(|ty| {
                if arrow {
                    ty.trim_end()
                        .strip_suffix('*')
                        .map(|ty| ty.trim().to_string())
                        .filter(|ty| !ty.ends_with('*'))
                } else {
                    (!ty.ends_with('*')).then_some(ty)
                }
            });
            self.answer = Some(ty.map_or_else(Vec::new, |ty| {
                self.members(&ty, if self.completing { None } else { Some(name) })
            }));
        }
    }

    fn call_expression(&mut self, expr: &Expr, callee: &Expr) {
        if self.completing {
            return;
        }
        let selected = match &callee.kind {
            ExprKind::Var(name) => self.selected_name(callee.span, name),
            ExprKind::Member(_, name) => self
                .metadata
                .member_spans
                .get(&(
                    callee.span.line,
                    callee.span.column,
                    declarations::template_parts(name).0.into(),
                ))
                .is_some_and(|spans| {
                    spans
                        .iter()
                        .any(|span| key(*span) == key(self.tokens[self.selected].span))
                }),
            _ => false,
        };
        if selected {
            let result = self.call_type(expr).map(str::to_string);
            if let (Some(result), Some(functions)) = (result, &mut self.answer) {
                // The fact resolves this call, not every candidate in an overload set.
                if functions.len() == 1 {
                    functions[0].deduce(&result);
                }
            }
        }
    }

    fn lambda(
        &mut self,
        default: Option<bool>,
        captures: &[parser::Capture],
        function: &parser::Function,
    ) {
        let captures: Vec<_> = captures
            .iter()
            .map(|capture| {
                (
                    capture.name.clone(),
                    capture
                        .init
                        .as_ref()
                        .and_then(|init| self.infer(init))
                        .or_else(|| self.binding(&capture.name).cloned().flatten()),
                )
            })
            .collect();
        let saved = if default.is_none() {
            Some(std::mem::take(&mut self.scopes))
        } else {
            None
        };
        self.push();
        for (name, ty) in captures {
            self.bind(&name, ty);
        }
        for parameter in &function.params {
            self.declaration(parameter);
        }
        self.statement(&function.body);
        self.pop();
        if let Some(saved) = saved {
            self.scopes = saved;
        }
    }
}
