use super::*;

use crate::expression_syntax::{ASSIGNMENT, COMMA, CONDITIONAL, UNARY, infix_precedence, infix_rhs_min};

impl Parser {
    pub(super) fn expr(&mut self, min: u8) -> Result<Expr> {
        let mut a = self.unary()?;
        loop {
            if self.is("?") && min <= CONDITIONAL {
                #[cfg(feature = "lsp")]
                let question = self.peek().span;
                self.next();
                let b = self.expr(COMMA)?;
                #[cfg(feature = "lsp")]
                let colon = self.peek().span;
                self.expect(":")?;
                let c = self.expr(ASSIGNMENT)?;
                let span = a.span;
                #[cfg(feature = "lsp")]
                if self.symbol_query {
                    self.symbol_metadata.operator_spans.insert(
                        (span.line, span.column, "?:".into(), c.span.line, c.span.column), question,
                    );
                    self.symbol_metadata.operator_spans.insert(
                        (span.line, span.column, ":".into(), c.span.line, c.span.column), colon,
                    );
                }
                a = Expr {
                    span,
                    kind: ExprKind::Conditional(Box::new(a), Box::new(b), Box::new(c)),
                };
                continue;
            }
            if self.peek().kind != 0 {
                break;
            }
            let Some(prec) = infix_precedence(&self.peek().text).filter(|&prec| prec >= min) else {
                break;
            };
            #[cfg(feature = "lsp")]
            let operator_span = self.peek().span;
            let op = self.next().text;
            let b = self.expr(infix_rhs_min(prec))?;
            let span = a.span;
            #[cfg(feature = "lsp")]
            if self.symbol_query {
                self.symbol_metadata.operator_spans.insert(
                    (span.line, span.column, op.clone(), b.span.line, b.span.column),
                    operator_span,
                );
            }
            a = Expr {
                span,
                kind: ExprKind::Binary(op, Box::new(a), Box::new(b)),
            };
        }
        Ok(a)
    }
    pub(super) fn unary(&mut self) -> Result<Expr> {
        let span = self.peek().span;
        let global = self.take("::");
        if ["+", "-", "!", "~", "&", "*", "++", "--"]
            .iter()
            .any(|s| self.is(s))
        {
            let op = self.next().text;
            let operand = self.expr(UNARY)?;
            #[cfg(feature = "lsp")]
            if self.symbol_query {
                self.symbol_metadata.operator_spans.insert(
                    (span.line, span.column, op.clone(), operand.span.line, operand.span.column),
                    span,
                );
            }
            return Ok(Expr {
                span,
                kind: ExprKind::Unary(op, Box::new(operand)),
            });
        }
        if self.take("sizeof") {
            #[cfg(feature = "lsp")]
            if self.symbol_query {
                self.symbol_metadata.operator_spans.insert(
                    (span.line, span.column, "sizeof".into(), span.line, span.column), span,
                );
            }
            if self.take("(") {
                if self.type_start() && !self.is("auto") {
                    let cp = self.pos;
                    #[cfg(feature = "lsp")]
                    let type_checkpoint = self.symbol_metadata.type_occurrences.len();
                    if let Ok(t) = self.ty() {
                        if self.take(")") {
                            return Ok(Expr {
                                span,
                                kind: ExprKind::SizeOfType(t),
                            });
                        }
                    }
                    self.pos = cp;
                    #[cfg(feature = "lsp")]
                    self.symbol_metadata
                        .type_occurrences
                        .truncate(type_checkpoint);
                }
                let value = self.expr(COMMA)?;
                self.expect(")")?;
                return Ok(Expr {
                    span,
                    kind: ExprKind::SizeOf(Box::new(value)),
                });
            }
            return Ok(Expr {
                span,
                kind: ExprKind::SizeOf(Box::new(self.expr(UNARY)?)),
            });
        }
        let mut a = if self.take("static_cast") {
            self.expect("<")?;
            let ty = self.ty()?;
            self.expect(">")?;
            self.expect("(")?;
            let operand = self.expr(COMMA)?;
            self.expect(")")?;
            Expr { span, kind: ExprKind::Cast(CastKind::Static, ty, Box::new(operand)) }
        } else if self.take("[") {
            self.lambda(span)?
        } else if self.take("{") {
            Expr {
                span,
                kind: ExprKind::Init(self.args("}")?),
            }
        } else if self.take("(") {
            let cp = self.pos;
            #[cfg(feature = "lsp")]
            let type_checkpoint = self.symbol_metadata.type_occurrences.len();
            if self.type_start() {
                if let Ok(ty) = self.ty() {
                    if self.take(")") {
                        return Ok(Expr {
                            span,
                            kind: ExprKind::Cast(CastKind::CStyle, ty, Box::new(self.expr(UNARY)?)),
                        });
                    }
                }
                self.pos = cp;
                #[cfg(feature = "lsp")]
                self.symbol_metadata
                    .type_occurrences
                    .truncate(type_checkpoint);
            }
            let e = self.expr(COMMA)?;
            self.expect(")")?;
            e
        } else {
            self.atom(span, global)?
        };
        loop {
            if self.is("{") && matches!(&a.kind, ExprKind::Var(_)) {
                self.next();
                let ExprKind::Var(name) = a.kind else {
                    unreachable!()
                };
                let name = self.aliases.get(&name).cloned().unwrap_or(name);
                a = Expr {
                    span,
                    kind: ExprKind::Construct(self.resolve_alias(&name)?, self.args("}")?),
                };
            } else if self.take("(") {
                #[cfg(feature = "lsp")]
                let operator_span = self.tokens[self.pos - 1].span;
                if matches!(&a.kind, ExprKind::Var(name) if name == "__builtin_va_arg") {
                    let ap = self.expr(ASSIGNMENT)?;
                    self.expect(",")?;
                    let ty = self.ty()?;
                    self.expect(")")?;
                    a = Expr {
                        span,
                        kind: ExprKind::VaArg(Box::new(ap), ty),
                    };
                    continue;
                }
                let args = self.args(")")?;
                #[cfg(feature = "lsp")]
                if self.symbol_query {
                    self.symbol_metadata.operator_spans.insert(
                        (span.line, span.column, "()".into(), callable_depth(&a), 0), operator_span,
                    );
                }
                a = Expr {
                    span,
                    kind: ExprKind::Call(Box::new(a), args),
                };
            } else if self.take("[") {
                #[cfg(feature = "lsp")]
                let operator_span = self.tokens[self.pos - 1].span;
                let i = self.expr(COMMA)?;
                self.expect("]")?;
                #[cfg(feature = "lsp")]
                if self.symbol_query {
                    self.symbol_metadata.operator_spans.insert(
                        (span.line, span.column, "[]".into(), i.span.line, i.span.column), operator_span,
                    );
                }
                a = Expr {
                    span,
                    kind: ExprKind::Index(Box::new(a), Box::new(i)),
                };
            } else if self.take(".") || self.take("->") {
                let explicit_template = self.take("template");
                let member = self.identifier()?;
                #[cfg(feature = "lsp")]
                if self.symbol_query {
                    self.symbol_metadata
                        .member_spans
                        .entry((span.line, span.column, member.text.clone()))
                        .or_default()
                        .push(member.span);
                }
                let mut n = member.text;
                if self.is("<") {
                    let checkpoint = self.pos;
                    #[cfg(feature = "lsp")]
                    let type_checkpoint = self.symbol_metadata.type_occurrences.len();
                    self.next();
                    let arguments = (|| -> Result<Vec<String>> {
                        let mut arguments = Vec::new();
                        if !self.close_angle() {
                            loop {
                                arguments.push(if self.type_start() {
                                    self.ty()?.spelling()
                                } else {
                                    let token = self.next();
                                    if token.kind == 4 {
                                        return error(token.span, cpp_message!(UnterminatedMemberTemplateArgs));
                                    }
                                    self.constants
                                        .get(&token.text)
                                        .copied().and_then(Constant::integer).map(|n| n.to_string())
                                        .unwrap_or(token.text)
                                });
                                if self.close_angle() {
                                    break;
                                }
                                self.expect(",")?;
                            }
                        }
                        self.expect("(")?;
                        self.pos -= 1;
                        Ok(arguments)
                    })();
                    match arguments {
                        Ok(arguments) => n = format!("{n}<{}>", arguments.join(",")),
                        Err(error) if explicit_template => return Err(error),
                        Err(_) => {
                            self.pos = checkpoint;
                            #[cfg(feature = "lsp")]
                            self.symbol_metadata
                                .type_occurrences
                                .truncate(type_checkpoint);
                        }
                    }
                } else if explicit_template {
                    return error(self.peek().span, cpp_message!(ExpectedMemberTemplateArgs));
                }
                a = Expr {
                    span,
                    kind: ExprKind::Member(Box::new(a), n),
                };
            } else if self.is("++") || self.is("--") {
                #[cfg(feature = "lsp")]
                let operator_span = self.peek().span;
                let op = format!("post{}", self.next().text);
                #[cfg(feature = "lsp")]
                if self.symbol_query {
                    self.symbol_metadata.operator_spans.insert(
                        (span.line, span.column, op.clone(), a.span.line, a.span.column),
                        operator_span,
                    );
                }
                a = Expr {
                    span,
                    kind: ExprKind::Unary(op, Box::new(a)),
                };
            } else {
                break;
            }
        }
        Ok(a)
    }
    fn lambda(&mut self, span: Span) -> Result<Expr> {
        let mut default = None;
        let mut captures = vec![];
        if !self.take("]") {
            loop {
                let reference = self.take("&");
                if self.take("=") {
                    default = Some(false);
                } else if reference && (self.is(",") || self.is("]")) {
                    default = Some(true);
                } else {
                    let name = self.identifier()?.text;
                    let init = if self.take("=") {
                        Some(self.expr(ASSIGNMENT)?)
                    } else {
                        None
                    };
                    captures.push(Capture {
                        name,
                        reference,
                        init,
                    });
                }
                if self.take("]") {
                    break;
                }
                self.expect(",")?;
            }
        }
        let (params, variadic) = if self.is("(") {
            self.parameters()?
        } else {
            (vec![], false)
        };
        if variadic {
            return error(span, cpp_message!(VariadicClosure));
        }
        self.take("mutable");
        let result = if self.take("->") {
            self.ty()?
        } else {
            Type::new("auto")
        };
        let outer = self.scope();
        self.locals
            .extend(captures.iter().map(|capture| capture.name.clone()));
        let body = self.function_body(&params);
        self.restore_scope(outer);
        let body = body?;
        Ok(Expr {
            span,
            kind: ExprKind::Lambda(
                default,
                captures,
                Box::new(Function {
                    usings: self.usings.clone(),
                    variadic: false,
                    is_static: false,
                    generics: vec![],
                    defaults: vec![],
                    name: "operator()".into(),
                    params,
                    result,
                    body,
                    span,
                }),
            ),
        })
    }
    fn atom(&mut self, span: Span, global: bool) -> Result<Expr> {
        let t = self.next();
        Ok(match t.kind {
            1 => {
                let ty = super::super::number_type(&t.text, span)?;
                Expr {
                    span,
                    kind: ExprKind::Literal(t.text, ty.into()),
                }
            }
            2 => {
                let mut s = t.text;
                while self.peek().kind == 2 {
                    s.push_str(&self.next().text);
                }
                Expr {
                    span,
                    kind: ExprKind::Literal(s, "string".into()),
                }
            }
            3 => Expr {
                span,
                kind: ExprKind::Literal(
                    t.text.bytes().next().unwrap_or(0).to_string(),
                    "char".into(),
                ),
            },
            0 if t.text == "true" || t.text == "false" => Expr {
                span,
                kind: ExprKind::Literal(
                    if t.text == "true" { "1" } else { "0" }.into(),
                    "bool".into(),
                ),
            },
            0 if t.text == "nullptr" => Expr {
                span,
                kind: ExprKind::Literal("0".into(), "nullptr".into()),
            },
            0 if t
                .text
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic() || c == '_') =>
            {
                self.pos -= 1;
                let mut n = self.path()?;
                #[cfg(feature = "lsp")]
                let type_token = self.pos - 1;
                if global {
                    n = format!("::{n}");
                }
                if !self.type_candidates(&n).is_empty() {
                    let resolved = self.canonical_type(&n)?;
                    if self.aliases.contains_key(&resolved)
                        || self.template_aliases.contains_key(&resolved)
                    {
                        n = resolved;
                    }
                }
                if self.is("(") {
                    n = self.aliases.get(&n).cloned().unwrap_or(n);
                }
                if self.is("<") {
                    let cp = self.pos;
                    #[cfg(feature = "lsp")]
                    let type_checkpoint = self.symbol_metadata.type_occurrences.len();
                    self.next();
                    let r = (|| -> Result<()> {
                        let mut parts = vec![];
                        if !self.close_angle() {
                            loop {
                                if self.type_start() {
                                    parts.push(self.ty()?.spelling());
                                } else {
                                    let t = self.next().text;
                                    parts.push(
                                        self.constants.get(&t).copied().and_then(Constant::integer)
                                            .map(|n| n.to_string()).unwrap_or(t),
                                    );
                                }
                                if self.close_angle() {
                                    break;
                                }
                                self.expect(",")?;
                            }
                        }
                        if !self.is("(") && !self.is("{") && !self.is("::") {
                            return error(span, "not a template call");
                        }
                        n = format!("{n}<{}>", parts.join(","));
                        if self.take("::") {
                            n.push_str("::");
                            n.push_str(&self.identifier()?.text);
                        }
                        n = self.resolve_alias(&n)?;
                        Ok(())
                    })();
                    if r.is_err() {
                        self.pos = cp;
                        #[cfg(feature = "lsp")]
                        self.symbol_metadata
                            .type_occurrences
                            .truncate(type_checkpoint);
                    }
                }
                n = self.resolve_expression_qualifier(&n);
                #[cfg(feature = "lsp")]
                if self.symbol_query && (self.is("(") || self.is("{")) {
                    let end = n.find('<').unwrap_or(n.len());
                    let candidates = self.type_candidates(&n[..end]);
                    if candidates.len() == 1 {
                        let ty = self.resolve_alias(&format!("{}{}", candidates[0], &n[end..]))?;
                        self.symbol_metadata.type_occurrences.push(TypeOccurrence {
                            token: type_token,
                            name: ty,
                        });
                    }
                }
                Expr {
                    span,
                    kind: ExprKind::Var(n),
                }
            }
            _ => return error(span, cpp_message!(ExpectedExpression, t.text)),
        })
    }
    pub(super) fn args(&mut self, end: &str) -> Result<Vec<Expr>> {
        let mut a = vec![];
        if self.take(end) {
            return Ok(a);
        }
        loop {
            a.push(self.expr(ASSIGNMENT)?);
            if self.take(end) {
                break;
            }
            self.expect(",")?;
            if self.take(end) {
                break;
            }
        }
        Ok(a)
    }
}
