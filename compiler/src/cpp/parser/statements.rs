use super::*;

impl Parser {
    pub(super) fn statement(&mut self) -> Result<Stmt> {
        let outer = ["if", "while", "do", "for", "switch"]
            .iter()
            .any(|keyword| self.is(keyword))
            .then(|| self.scope());
        let span = self.peek().span;
        #[cfg(feature = "lsp")]
        let type_checkpoint = self.symbol_metadata.type_occurrences.len();
        let r = if self.take("{") {
            self.block(span).map(|body| Stmt {
                span,
                kind: StmtKind::Block(body),
            })
        } else {
            self.stmt()
        };
        if let Some(outer) = outer {
            self.restore_scope(outer);
        }
        #[cfg(feature = "lsp")]
        if r.is_err() {
            self.symbol_metadata
                .type_occurrences
                .truncate(type_checkpoint);
        }
        r
    }
    pub(super) fn stmt(&mut self) -> Result<Stmt> {
        let span = self.peek().span;
        let kind = if self.take("using") {
            self.using_statement()?
        } else if self.take(";") {
            StmtKind::Empty
        } else if self.take("if") {
            let is_constexpr = self.take("constexpr");
            self.expect("(")?;
            let c = self.expr(1)?;
            self.expect(")")?;
            let y = Box::new(self.statement()?);
            let n = if self.take("else") {
                Some(Box::new(self.statement()?))
            } else {
                None
            };
            if is_constexpr {
                StmtKind::IfConstexpr(c, y, n)
            } else {
                StmtKind::If(c, y, n)
            }
        } else if self.take("switch") {
            self.switch_statement()?
        } else if self.take("while") {
            self.expect("(")?;
            let c = self.expr(1)?;
            self.expect(")")?;
            StmtKind::While(c, Box::new(self.statement()?))
        } else if self.take("do") {
            let b = Box::new(self.statement()?);
            self.expect("while")?;
            self.expect("(")?;
            let c = self.expr(1)?;
            self.expect(")")?;
            self.expect(";")?;
            StmtKind::Do(b, c)
        } else if self.take("for") {
            self.for_statement(span)?
        } else if self.take("return") {
            let e = if self.take(";") {
                None
            } else {
                let e = self.expr(1)?;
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
        } else if self.declaration_start() {
            let storage = self.tokens[self.pos..]
                .iter()
                .take_while(|t| {
                    ["const", "static", "constexpr", "volatile"].contains(&t.text.as_str())
                })
                .any(|t| t.text == "static");
            let t = self.ty()?;
            let ds = self.decls(t, None, true)?;
            self.remember_constants(&ds);
            if storage {
                StmtKind::Static(ds)
            } else {
                StmtKind::Declare(ds)
            }
        } else {
            let e = self.expr(1)?;
            self.expect(";")?;
            StmtKind::Expr(e)
        };
        Ok(Stmt { span, kind })
    }
    fn using_statement(&mut self) -> Result<StmtKind> {
        #[cfg(feature = "lsp")]
        let span = self.tokens[self.pos - 1].span;
        if self.take("namespace") {
            let target = self.path()?;
            let target = self.canonical_using(&target, true)?;
            let using = Using::Namespace(target);
            self.expect(";")?;
            self.add_using(using.clone(), false)?;
            Ok(StmtKind::Using(using))
        } else {
            let n = self.path()?;
            #[cfg(feature = "lsp")]
            let alias_token = self.pos - 1;
            if self.take("=") {
                let mut ty = self.ty()?;
                if self.is("(") {
                    ty = self.function_pointer(ty, false)?.0;
                }
                #[cfg(feature = "lsp")]
                if self.symbol_query {
                    self.symbol_metadata
                        .scope_aliases
                        .insert((span.line, span.column), n.clone());
                    if self
                        .type_candidates(ty.name.split('<').next().unwrap())
                        .len()
                        == 1
                    {
                        self.symbol_metadata.type_occurrences.push(TypeOccurrence {
                            token: alias_token,
                            name: ty.name.clone(),
                        });
                    }
                }
                self.values.remove(&n);
                self.local_types.insert(n.clone());
                self.aliases.insert(n, ty.spelling());
                self.expect(";")?;
                Ok(StmtKind::Empty)
            } else {
                let target = self.canonical_using(&n, false)?;
                #[cfg(feature = "lsp")]
                self.record_using_type(alias_token, &target);
                let using = Using::Declaration(target);
                self.expect(";")?;
                self.add_using(using.clone(), false)?;
                Ok(StmtKind::Using(using))
            }
        }
    }
    fn switch_statement(&mut self) -> Result<StmtKind> {
        self.expect("(")?;
        let value = self.expr(1)?;
        self.expect(")")?;
        self.expect("{")?;
        #[cfg(feature = "lsp")]
        let start = self.pos;
        let outer = self.scope();
        let mut cases: Vec<(Option<(Expr, Option<Expr>)>, Vec<Stmt>)> = Vec::new();
        while !self.take("}") {
            #[cfg(feature = "lsp")]
            let type_checkpoint = self.symbol_metadata.type_occurrences.len();
            let result = (|| -> Result<()> {
                if self.take("case") {
                    let first = self.expr(2)?;
                    let last = if self.take("...") {
                        Some(self.expr(2)?)
                    } else {
                        None
                    };
                    self.expect(":")?;
                    cases.push((Some((first, last)), Vec::new()));
                } else if self.take("default") {
                    self.expect(":")?;
                    cases.push((None, Vec::new()));
                } else if let Some((_, body)) = cases.last_mut() {
                    body.push(self.statement()?);
                } else {
                    return error(self.peek().span, cpp_message!(ExpectedSwitchLabel));
                }
                Ok(())
            })();
            if let Err(error) = result {
                #[cfg(feature = "lsp")]
                if self.symbol_query {
                    self.symbol_metadata.recoveries += 1;
                    self.symbol_metadata
                        .type_occurrences
                        .truncate(type_checkpoint);
                    self.discard_block_tail(start);
                    break;
                }
                return Err(error);
            }
        }
        self.restore_scope(outer);
        Ok(StmtKind::Switch(value, cases))
    }
    fn for_statement(&mut self, span: Span) -> Result<StmtKind> {
        self.expect("(")?;
        let init = if self.declaration_start() {
            let t = self.ty()?;
            let ds = self.decls(t, None, false)?;
            if self.take(":") {
                if ds.len() != 1 {
                    return error(span, cpp_message!(RangeForDeclaration));
                }
                let e = self.expr(1)?;
                self.expect(")")?;
                return Ok(StmtKind::Range(
                    ds[0].clone(),
                    e,
                    Box::new(self.statement()?),
                ));
            }
            self.expect(";")?;
            Stmt {
                span,
                kind: StmtKind::Declare(ds),
            }
        } else if self.take(";") {
            Stmt {
                span,
                kind: StmtKind::Empty,
            }
        } else {
            let e = self.expr(1)?;
            self.expect(";")?;
            Stmt {
                span,
                kind: StmtKind::Expr(e),
            }
        };
        let c = if self.take(";") {
            None
        } else {
            let e = self.expr(1)?;
            self.expect(";")?;
            Some(e)
        };
        let step = if self.take(")") {
            None
        } else {
            let e = self.expr(1)?;
            self.expect(")")?;
            Some(e)
        };
        Ok(StmtKind::For(
            Box::new(init),
            c,
            step,
            Box::new(self.statement()?),
        ))
    }
    fn block(&mut self, span: Span) -> Result<Vec<Stmt>> {
        #[cfg(feature = "lsp")]
        let start = self.pos;
        #[cfg(feature = "lsp")]
        let recoveries = self.symbol_metadata.recoveries;
        let outer = self.scope();
        let mut body = Vec::new();
        while !self.take("}") {
            if self.peek().kind == 4 {
                #[cfg(feature = "lsp")]
                if self.symbol_query {
                    self.symbol_metadata.recoveries += 1;
                    break;
                }
                return error(span, cpp_message!(MissingClosingBrace));
            }
            match self.statement() {
                Ok(statement) => body.push(statement),
                Err(error) => {
                    #[cfg(feature = "lsp")]
                    if self.symbol_query {
                        self.symbol_metadata.recoveries += 1;
                        self.discard_block_tail(start);
                        break;
                    }
                    return Err(error);
                }
            }
        }
        self.restore_scope(outer);
        #[cfg(feature = "lsp")]
        if self.symbol_query && self.symbol_metadata.recoveries != recoveries {
            self.symbol_metadata
                .recovered_bodies
                .insert((span.line, span.column));
        }
        Ok(body)
    }

    #[cfg(feature = "lsp")]
    fn discard_block_tail(&mut self, start: usize) {
        // The failed grammar may have consumed a brace already. Reconstruct
        // this block's lexical boundary from just after its opening token,
        // never guess a statement boundary from identifiers or semicolons.
        let mut depth = 0;
        for (index, token) in self.tokens.iter().enumerate().skip(start) {
            if token.kind == 4 {
                self.pos = index;
                return;
            }
            if token.kind != 0 {
                continue;
            }
            match token.text.as_str() {
                "{" => depth += 1,
                "}" if depth == 0 => {
                    self.pos = index + 1;
                    return;
                }
                "}" => depth -= 1,
                _ => {}
            }
        }
    }
}
