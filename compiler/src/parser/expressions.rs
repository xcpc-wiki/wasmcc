use super::*;

use crate::expression_syntax::{ASSIGNMENT, CONDITIONAL, UNARY, infix_precedence, infix_rhs_min};

impl Parser {
    pub(super) fn full_expression(&mut self) -> Result<Expr> {
        let first = self.assignment_expression()?;
        if !self.take(",") {
            return Ok(first);
        }
        let span = first.span;
        let mut values = vec![first];
        loop {
            values.push(self.assignment_expression()?);
            if !self.take(",") {
                break;
            }
        }
        Ok(Expr { span, kind: ExprKind::Sequence(values) })
    }

    pub(super) fn assignment_expression(&mut self) -> Result<Expr> {
        self.expression(ASSIGNMENT)
    }

    fn expression(&mut self, min: u8) -> Result<Expr> {
        let mut left = self.unary()?;
        loop {
            if min <= CONDITIONAL && self.is("?") {
                #[cfg(feature = "lsp")]
                let question = self.peek().span;
                self.pos += 1;
                let yes = self.full_expression()?;
                #[cfg(feature = "lsp")]
                let colon = self.peek().span;
                self.expect(":")?;
                let no = self.expression(CONDITIONAL)?;
                let span = left.span;
                #[cfg(feature = "lsp")]
                if self.recover_symbols {
                    self.operator_sites.insert(
                        (span.line, span.column, "?:".into(), no.span.line, no.span.column),
                        question,
                    );
                    self.operator_sites.insert(
                        (span.line, span.column, ":".into(), no.span.line, no.span.column),
                        colon,
                    );
                }
                left = Expr {
                    span,
                    kind: ExprKind::Conditional(Box::new(left), Box::new(yes), Box::new(no)),
                };
                continue;
            }
            let Kind::Symbol(op) = &self.peek().kind else {
                break;
            };
            let Some(prec) = infix_precedence(op).filter(|&prec| prec >= min) else {
                break;
            };
            let op = op.clone();
            #[cfg(feature = "lsp")]
            let operator_span = self.peek().span;
            self.pos += 1;
            let right = self.expression(infix_rhs_min(prec))?;
            let span = left.span;
            #[cfg(feature = "lsp")]
            if self.recover_symbols {
                self.operator_sites.insert(
                    (span.line, span.column, op.clone(), right.span.line, right.span.column),
                    operator_span,
                );
            }
            left = Expr {
                span,
                kind: if prec == ASSIGNMENT {
                    ExprKind::Assign(op, Box::new(left), Box::new(right))
                } else {
                    ExprKind::Binary(op, Box::new(left), Box::new(right))
                },
            };
        }
        Ok(left)
    }
    fn unary(&mut self) -> Result<Expr> {
        let span = self.peek().span;
        if self.take("sizeof") {
            let operand = if self.take("(") {
                if self.type_start(0) {
                    let base = self.base_type().ok_or_else(|| crate::Diagnostic {
                        span,
                        message: core_message!(ExpectedType),
                    })?;
                    let ty = self.declarator_type(base)?;
                    self.expect(")")?;
                    return Ok(Expr { span, kind: ExprKind::SizeofType(ty) });
                }
                let operand = self.full_expression()?;
                self.expect(")")?;
                operand
            } else {
                self.expression(UNARY)?
            };
            return Ok(Expr {
                span,
                kind: ExprKind::Call("<sizeof>".into(), vec![operand]),
            });
        }
        if self.is("(") && self.type_start(1) {
            self.pos += 1;
            let type_start = self.pos;
            let base = self.base_type().ok_or_else(|| crate::Diagnostic {
                span,
                message: core_message!(ExpectedType),
            })?;
            let discard = self.is(")")
                && self.tokens[type_start..self.pos]
                    .iter()
                    .any(|token| matches!(&token.kind, Kind::Word(word) if word == "void"));
            let ty = if discard { None } else { Some(self.declarator_type(base)?) };
            self.expect(")")?;
            let operand = Box::new(self.expression(UNARY)?);
            let kind = if let Some(ty) = ty {
                ExprKind::SourceCast(ty, operand)
            } else {
                ExprKind::Discard(operand)
            };
            return Ok(Expr { span, kind });
        }
        if ["+", "-", "!", "~", "&", "*", "++", "--"]
            .iter()
            .any(|s| self.is(s))
        {
            let op = match self.peek().kind.clone() {
                Kind::Symbol(s) => s,
                _ => unreachable!(),
            };
            self.pos += 1;
            let x = Box::new(self.expression(UNARY)?);
            #[cfg(feature = "lsp")]
            if self.recover_symbols {
                self.operator_sites.insert(
                    (span.line, span.column, op.clone(), x.span.line, x.span.column), span,
                );
            }
            return Ok(Expr {
                span,
                kind: if op == "++" || op == "--" {
                    ExprKind::Update(op, x, true)
                } else {
                    ExprKind::Unary(op, x)
                },
            });
        }
        let token = self.peek().clone();
        self.pos += 1;
        let mut e = match token.kind {
            Kind::Integer(value, scalar) => {
                let kind = if matches!(scalar, Scalar::Long | Scalar::ULong) {
                    ExprKind::Long(value as i64)
                } else {
                    ExprKind::Number(value as i32)
                };
                let kind = if !matches!(scalar, Scalar::Int | Scalar::Long) {
                    ExprKind::Cast(scalar, Box::new(Expr { span, kind }))
                } else {
                    kind
                };
                Expr { span, kind }
            }
            Kind::Float32(n) => Expr {
                span,
                kind: ExprKind::Float32(n),
            },
            Kind::Float(n) => Expr {
                span,
                kind: ExprKind::Float(n),
            },
            Kind::Text(mut s) => {
                while let Kind::Text(t) = &self.peek().kind {
                    s.push_str(t);
                    self.pos += 1;
                }
                Expr {
                    span,
                    kind: ExprKind::Text(s),
                }
            }
            Kind::Word(s) => {
                if self.take("(") {
                    if s == "__builtin_va_arg" {
                        let ap = self.assignment_expression()?;
                        self.expect(",")?;
                        let base = self.base_type().ok_or_else(|| crate::Diagnostic {
                            span: self.peek().span,
                            message: core_message!(ExpectedVaArgType),
                        })?;
                        let ty = self.declarator_type(base)?;
                        self.expect(")")?;
                        Expr {
                            span,
                            kind: ExprKind::SourceVaArg(Box::new(ap), ty),
                        }
                    } else {
                        let mut args = vec![];
                        if !self.take(")") {
                            loop {
                                args.push(self.assignment_expression()?);
                                if self.take(")") {
                                    break;
                                }
                                self.expect(",")?;
                            }
                        }
                        Expr {
                            span,
                            kind: ExprKind::Call(s, args),
                        }
                    }
                } else {
                    Expr {
                        span,
                        kind: ExprKind::Var(s),
                    }
                }
            }
            Kind::Symbol(s) if s == "(" => {
                let e = self.full_expression()?;
                self.expect(")")?;
                e
            }
            _ => return error(span, core_message!(ExpectedExpression)),
        };
        loop {
            if self.take("[") {
                #[cfg(feature = "lsp")]
                let operator_span = self.tokens[self.pos - 1].span;
                let index = self.full_expression()?;
                self.expect("]")?;
                #[cfg(feature = "lsp")]
                if self.recover_symbols {
                    self.operator_sites.insert(
                        (span.line, span.column, "[]".into(), index.span.line, index.span.column),
                        operator_span,
                    );
                }
                e = Expr {
                    span,
                    kind: ExprKind::Index(Box::new(e), Box::new(index)),
                };
            } else if self.is("++") || self.is("--") {
                let op = match self.peek().kind.clone() {
                    Kind::Symbol(s) => s,
                    _ => unreachable!(),
                };
                #[cfg(feature = "lsp")]
                if self.recover_symbols {
                    self.operator_sites.insert(
                        (span.line, span.column, op.clone(), e.span.line, e.span.column),
                        self.peek().span,
                    );
                }
                self.pos += 1;
                e = Expr {
                    span,
                    kind: ExprKind::Update(op, Box::new(e), false),
                };
            } else {
                break;
            }
        }
        Ok(e)
    }
}
