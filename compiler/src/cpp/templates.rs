//! Compile-time function and class template substitution.
use super::parser::*;
use std::collections::HashMap;
pub fn instantiate(f: &mut Function, bindings: &HashMap<String, String>) {
    f.result.name = substitute(&f.result.name, bindings);
    for using in &mut f.usings {
        substitute_using(using, bindings);
    }
    for d in &mut f.params {
        decl(d, bindings);
    }
    statement(&mut f.body, bindings);
}
pub fn instantiate_decl(d: &mut Decl, bindings: &HashMap<String, String>) {
    decl(d, bindings);
}
pub fn substitute(s: &str, bindings: &HashMap<String, String>) -> String {
    let mut result = String::with_capacity(s.len());
    let mut word = String::new();
    let mut quote = None;
    let mut escaped = false;
    for c in s.chars() {
        if let Some(delimiter) = quote {
            result.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == delimiter {
                quote = None;
            }
        } else if c.is_ascii_alphanumeric() || c == '_' {
            word.push(c);
        } else {
            result.push_str(bindings.get(&word).unwrap_or(&word));
            word.clear();
            result.push(c);
            if c == '"' || c == '\'' {
                quote = Some(c);
            }
        }
    }
    result.push_str(bindings.get(&word).unwrap_or(&word));
    result
}
fn substitute_using(using: &mut Using, bindings: &HashMap<String, String>) {
    match using {
        Using::Namespace(target) | Using::Declaration(target) => {
            *target = substitute(target, bindings)
        }
    }
}
fn expr(e: &mut Expr, b: &HashMap<String, String>) {
    expression(e, b, false);
}
fn expression(e: &mut Expr, b: &HashMap<String, String>, statics: bool) {
    match &mut e.kind {
        ExprKind::Var(n) => {
            let end = n
                .find(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                .unwrap_or(n.len());
            let bound_root = !statics && end > 0 && b.contains_key(&n[..end]);
            let root = |value: String| {
                if bound_root && !value.starts_with("::") {
                    format!("::{value}")
                } else {
                    value
                }
            };
            let value = if statics {
                if let Some(value) = b.get(n) {
                    value.clone()
                } else if let Some((base, _)) = n.split_once('<') {
                    b.get(base)
                        .map_or_else(|| n.clone(), |value| format!("{value}{}", &n[base.len()..]))
                } else {
                    n.clone()
                }
            } else {
                substitute(n, b)
            };
            if !statics && value.parse::<i64>().is_ok() {
                e.kind = ExprKind::Literal(value, "int".into());
            } else if !statics
                && (value.contains('(')
                    || (value != *n
                        && (value.chars().next().is_some_and(|c| c.is_ascii_digit())
                            || value == "true"
                            || value == "false")))
            {
                if let Ok(mut expression) = super::parser::expression(&value) {
                    expression.span = e.span;
                    *e = expression;
                } else {
                    *n = root(value);
                }
            } else {
                *n = root(value);
            }
        }
        ExprKind::Lambda(_, captures, f) => {
            if statics {
                let mut bindings = b.clone();
                for capture in captures {
                    if let Some(value) = &mut capture.init {
                        expression(value, b, true);
                    }
                    bindings.remove(&capture.name);
                }
                qualify_static_members(f, &bindings);
            } else {
                for capture in captures {
                    if let Some(value) = &mut capture.init {
                        expr(value, b);
                    }
                }
                instantiate(f, b);
            }
        }
        ExprKind::SizeOfType(t) => {
            if !statics {
                t.name = substitute(&t.name, b);
            }
        }
        ExprKind::SizeOf(a) => expression(a, b, statics),
        ExprKind::Literal(_, _) => {}
        ExprKind::Unary(_, a) => expression(a, b, statics),
        ExprKind::Member(a, name) => {
            expression(a, b, statics);
            if !statics && name.contains('<') {
                *name = substitute(name, b);
            }
        }
        ExprKind::Binary(_, a, c) | ExprKind::Index(a, c) => {
            expression(a, b, statics);
            expression(c, b, statics);
        }
        ExprKind::Conditional(a, c, d) => {
            expression(a, b, statics);
            expression(c, b, statics);
            expression(d, b, statics);
        }
        ExprKind::Cast(_, t, a) | ExprKind::VaArg(a, t) => {
            if !statics {
                t.name = substitute(&t.name, b);
            }
            expression(a, b, statics);
        }
        ExprKind::Init(args) => {
            for a in args {
                expression(a, b, statics);
            }
        }
        ExprKind::Construct(name, args) => {
            if !statics {
                *name = substitute(name, b);
            }
            for a in args {
                expression(a, b, statics);
            }
        }
        ExprKind::Call(c, args) => {
            expression(c, b, statics);
            for a in args {
                expression(a, b, statics);
            }
        }
    }
}
fn decl(d: &mut Decl, b: &HashMap<String, String>) {
    d.ty.name = substitute(&d.ty.name, b);
    for a in d.init.iter_mut().chain(d.dims.iter_mut()) {
        expr(a, b);
    }
}
fn statement(s: &mut Stmt, b: &HashMap<String, String>) {
    match &mut s.kind {
        StmtKind::Using(using) => substitute_using(using, b),
        StmtKind::Block(ss) => {
            for s in ss {
                statement(s, b);
            }
        }
        StmtKind::Declare(ds) | StmtKind::Static(ds) => {
            for d in ds {
                decl(d, b);
            }
        }
        StmtKind::Expr(e) => expr(e, b),
        StmtKind::Initialize(name, args) => {
            *name = substitute(name, b);
            for a in args {
                expr(a, b);
            }
        }
        StmtKind::Return(e) => {
            if let Some(e) = e {
                expr(e, b);
            }
        }
        StmtKind::If(e, a, c) | StmtKind::IfConstexpr(e, a, c) => {
            expr(e, b);
            statement(a, b);
            if let Some(c) = c {
                statement(c, b);
            }
        }
        StmtKind::While(e, a) => {
            expr(e, b);
            statement(a, b);
        }
        StmtKind::Do(a, e) => {
            statement(a, b);
            expr(e, b);
        }
        StmtKind::Range(d, e, a) => {
            decl(d, b);
            expr(e, b);
            statement(a, b);
        }
        StmtKind::For(a, e, step, c) => {
            statement(a, b);
            if let Some(e) = e {
                expr(e, b);
            }
            if let Some(e) = step {
                expr(e, b);
            }
            statement(c, b);
        }
        StmtKind::Switch(value, cases) => {
            expr(value, b);
            for (label, body) in cases {
                if let Some((first, last)) = label {
                    expr(first, b);
                    if let Some(last) = last {
                        expr(last, b);
                    }
                }
                for statement_ in body {
                    statement(statement_, b);
                }
            }
        }
        _ => {}
    }
}

pub fn qualify_static_members(f: &mut Function, members: &HashMap<String, String>) {
    if members.is_empty() {
        return;
    }
    let mut bindings = members.clone();
    for parameter in &mut f.params {
        for value in &mut parameter.init {
            expression(value, &bindings, true);
        }
        for name in &parameter.names {
            bindings.remove(name);
        }
    }
    scoped_statement(&mut f.body, &mut bindings);
}

pub fn qualify_static_initializer(d: &mut Decl, members: &HashMap<String, String>) {
    if members.is_empty() {
        return;
    }
    for value in d.init.iter_mut().chain(&mut d.dims) {
        expression(value, members, true);
    }
}

fn static_decl(d: &mut Decl, bindings: &mut HashMap<String, String>) {
    for name in &d.names {
        bindings.remove(name);
    }
    for value in d.init.iter_mut().chain(&mut d.dims) {
        expression(value, bindings, true);
    }
}

fn scoped_statement(s: &mut Stmt, bindings: &mut HashMap<String, String>) {
    match &mut s.kind {
        StmtKind::Block(body) => {
            let mut scope = bindings.clone();
            for statement in body {
                scoped_statement(statement, &mut scope);
            }
        }
        StmtKind::Declare(declarations) | StmtKind::Static(declarations) => {
            for declaration in declarations {
                static_decl(declaration, bindings);
            }
        }
        StmtKind::Expr(value) | StmtKind::Return(Some(value)) => {
            expression(value, bindings, true);
        }
        StmtKind::Initialize(_, args) => {
            for value in args {
                expression(value, bindings, true);
            }
        }
        StmtKind::If(value, yes, no) | StmtKind::IfConstexpr(value, yes, no) => {
            expression(value, bindings, true);
            scoped_statement(yes, &mut bindings.clone());
            if let Some(no) = no {
                scoped_statement(no, &mut bindings.clone());
            }
        }
        StmtKind::While(value, body) => {
            expression(value, bindings, true);
            scoped_statement(body, &mut bindings.clone());
        }
        StmtKind::Do(body, value) => {
            scoped_statement(body, &mut bindings.clone());
            expression(value, bindings, true);
        }
        StmtKind::For(init, condition, step, body) => {
            let mut scope = bindings.clone();
            scoped_statement(init, &mut scope);
            if let Some(value) = condition {
                expression(value, &scope, true);
            }
            if let Some(value) = step {
                expression(value, &scope, true);
            }
            scoped_statement(body, &mut scope);
        }
        StmtKind::Range(declaration, value, body) => {
            expression(value, bindings, true);
            let mut scope = bindings.clone();
            static_decl(declaration, &mut scope);
            scoped_statement(body, &mut scope);
        }
        StmtKind::Switch(value, cases) => {
            expression(value, bindings, true);
            let mut scope = bindings.clone();
            for (label, body) in cases {
                if let Some((first, last)) = label {
                    expression(first, &scope, true);
                    if let Some(last) = last {
                        expression(last, &scope, true);
                    }
                }
                for statement in body {
                    scoped_statement(statement, &mut scope);
                }
            }
        }
        _ => {}
    }
}
