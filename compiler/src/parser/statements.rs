use super::*;

impl Parser {
    pub(super) fn statement(&mut self) -> Result<SourceStmt> {
        let alias_depth = self.aliases.len();
        let result = self.statement_inner();
        if result.is_err() {
            self.aliases.truncate(alias_depth);
        }
        result
    }
    fn statement_inner(&mut self) -> Result<SourceStmt> {
        let span = self.peek().span;
        let kind = if self.take("{") {
            self.aliases.push(std::collections::HashMap::new());
            #[cfg(feature = "lsp")]
            if self.recover_symbols {
                let body = self.symbol_block();
                self.aliases.pop();
                return Ok(Stmt {
                    kind: StmtKind::Block(body),
                    span,
                });
            }
            let mut body = vec![];
            while !self.take("}") {
                if self.peek().kind == Kind::End {
                    return error(self.peek().span, core_message!(MissingClosingBrace));
                }
                body.push(self.statement()?);
            }
            self.aliases.pop();
            StmtKind::Block(body)
        } else if self.take(";") {
            StmtKind::Empty
        } else if self.take("typedef") {
            self.typedef()?;
            StmtKind::Empty
        } else if self.type_start(0) {
            let base = self.base_type().ok_or_else(|| crate::Diagnostic {
                span,
                message: core_message!(ExpectedDeclarationType),
            })?;
            StmtKind::Declare(self.declarations(base)?)
        } else if self.take("if") {
            self.expect("(")?;
            let c = self.full_expression()?;
            self.expect(")")?;
            let yes = Box::new(self.statement()?);
            let no = if self.take("else") {
                Some(Box::new(self.statement()?))
            } else {
                None
            };
            StmtKind::If(c, yes, no)
        } else if self.take("while") {
            self.expect("(")?;
            let c = self.full_expression()?;
            self.expect(")")?;
            StmtKind::While(c, Box::new(self.statement()?))
        } else if self.take("for") {
            self.expect("(")?;
            let init = Box::new(self.statement()?);
            if !matches!(
                init.kind,
                StmtKind::Declare(_) | StmtKind::Expr(_) | StmtKind::Empty
            ) {
                return error(init.span, core_message!(InvalidForInitializer));
            }
            let c = if self.take(";") {
                None
            } else {
                let e = self.full_expression()?;
                self.expect(";")?;
                Some(e)
            };
            let step = if self.take(")") {
                None
            } else {
                let e = self.full_expression()?;
                self.expect(")")?;
                Some(e)
            };
            StmtKind::For(init, c, step, Box::new(self.statement()?))
        } else if self.take("return") {
            let e = if self.take(";") {
                None
            } else {
                let e = self.full_expression()?;
                self.expect(";")?;
                Some(e)
            };
            StmtKind::Return(e)
        } else if self.take("break") {
            self.expect(";")?;
            StmtKind::Break
        } else if self.take("continue") {
            self.expect(";")?;
            StmtKind::Continue
        } else {
            let e = self.full_expression()?;
            self.expect(";")?;
            StmtKind::Expr(e)
        };
        Ok(Stmt { kind, span })
    }
    #[cfg(feature = "lsp")]
    fn symbol_block(&mut self) -> Vec<SourceStmt> {
        let mut body = vec![];
        while !self.take("}") && self.peek().kind != Kind::End {
            let start = self.pos;
            match self.statement() {
                Ok(statement) => body.push(statement),
                Err(_) => {
                    // Parsing may have consumed a brace before failing. Scan
                    // from the failed statement's start, not its error token,
                    // and discard the whole tail of this lexical block.
                    self.pos = start;
                    let mut braces = 0usize;
                    while self.peek().kind != Kind::End {
                        if self.take("{") {
                            braces += 1;
                        } else if self.take("}") {
                            if braces == 0 {
                                return body;
                            }
                            braces -= 1;
                        } else {
                            self.pos += 1;
                        }
                    }
                    break;
                }
            }
        }
        body
    }
    fn declarations(&mut self, base: SourceType) -> Result<Vec<SourceDecl>> {
        let mut decls = vec![];
        loop {
            let ty = self.declarator_type(base)?;
            let (name, span) = self.name()?;
            decls.push(self.object_declarator(ty, name, span, false)?);
            if self.take(";") {
                break;
            }
            if !self.is(",") {
                return error(self.peek().span, core_message!(ExpectedSemicolon));
            }
            self.expect(",")?;
        }
        Ok(decls)
    }

    pub(super) fn object_declarator(
        &mut self,
        ty: SourceType,
        name: String,
        span: Span,
        file_scope: bool,
    ) -> Result<SourceDecl> {
        let length = if self.take("[") {
            if file_scope && self.take("]") {
                Some(ArrayBound::Incomplete)
            } else {
                let bound = self.assignment_expression()?;
                self.expect("]")?;
                Some(ArrayBound::Expression(bound))
            }
        } else {
            None
        };
        if length.is_some() && !matches!(ty.argument, ArgumentType::Scalar(_)) {
            return error(span, core_message!(UnsupportedArrayType));
        }
        let init = if self.take("=") {
            let mut init = vec![];
            if length.is_some()
                && ty.argument.scalar().is_char()
                && matches!(self.peek().kind, Kind::Text(_))
            {
                let literal = self.assignment_expression()?;
                if !matches!(literal.kind, ExprKind::Text(_)) {
                    return error(literal.span, core_message!(ExpectedArrayString));
                }
                init.push(literal);
            } else if length.is_some() || file_scope && self.is("{") {
                self.expect("{")?;
                while !self.take("}") {
                    init.push(self.assignment_expression()?);
                    if self.take("}") {
                        break;
                    }
                    self.expect(",")?;
                }
                if length.is_none() && init.len() != 1 {
                    return error(span, core_message!(ScalarInitializerCount));
                }
            } else {
                init.push(self.assignment_expression()?);
            }
            Some(init)
        } else {
            None
        };
        Ok(SourceDecl {
            ty,
            name,
            span,
            length,
            init,
        })
    }
}
