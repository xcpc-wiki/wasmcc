use super::*;

impl Parser {
    pub(super) fn function_pointer(&mut self, result: Type, named: bool) -> Result<(Type, Token)> {
        self.expect("(")?;
        self.expect("*")?;
        let name = if named && !self.is(")") {
            self.identifier()?
        } else {
            Token {
                text: String::new(),
                kind: 0,
                span: self.peek().span,
                #[cfg(feature = "lsp")]
                source_length: 0,
            }
        };
        self.expect(")")?;
        let (params, variadic) = self.parameters()?;
        if variadic {
            return error(name.span, cpp_message!(VariadicFunctionPointer));
        }
        let mut types = vec![result.spelling()];
        types.extend(params.iter().map(|p| p.ty.spelling()));
        Ok((Type::new(format!("__fn<{}>", types.join(","))), name))
    }
    pub(super) fn decls(
        &mut self,
        mut ty: Type,
        first: Option<Token>,
        semicolon: bool,
    ) -> Result<Vec<Decl>> {
        #[cfg(feature = "lsp")]
        let source_type = self.symbol_type.clone();
        #[cfg(feature = "lsp")]
        let mut declarator_start = source_type.end;
        let mut ds = vec![];
        let mut first = first;
        loop {
            let span = self.peek().span;
            let mut base = None;
            if first.is_none() && self.is("(") {
                base = Some(ty.declarator_base());
                let (t, n) = self.function_pointer(ty, true)?;
                ty = t;
                first = Some(n);
            }
            let span = first.as_ref().map_or(span, |name| name.span);
            let names = if first.is_none() && self.take("[") {
                let mut ns = vec![];
                loop {
                    ns.push(self.identifier()?.text);
                    if self.take("]") {
                        break;
                    }
                    self.expect(",")?;
                }
                ns
            } else {
                vec![match first.take() {
                    Some(n) => n.text,
                    None => self.identifier()?.text,
                }]
            };
            if self.function_depth > 0 {
                for name in &names {
                    self.local_types.remove(name);
                    self.constants.remove(name);
                    self.locals.insert(name.clone());
                }
            }
            let mut dims = vec![];
            while self.take("[") {
                if self.take("]") {
                    dims.push(Expr {
                        span,
                        kind: ExprKind::Literal("-1".into(), "unsized".into()),
                    });
                    continue;
                }
                dims.push(self.expr(2)?);
                self.expect("]")?;
            }
            #[cfg(feature = "lsp")]
            if self.symbol_query && names.len() == 1 {
                self.symbol_metadata.declarations.insert(
                    (span.line, span.column),
                    vec![source_type.clone(), declarator_start..self.pos],
                );
            }
            let mut list = false;
            let mut init = if self.take("=") {
                let e = self.expr(2)?;
                list = matches!(e.kind, ExprKind::Init(_));
                if let ExprKind::Init(args) = e.kind {
                    args
                } else {
                    vec![e]
                }
            } else if self.take("(") {
                self.args(")")?
            } else if self.take("{") {
                list = true;
                self.args("}")?
            } else {
                vec![]
            };
            if !dims.is_empty() && ty.unqualified_name() == "char" && init.len() == 1 {
                if let ExprKind::Literal(text, kind) = &init[0].kind {
                    if kind == "string" {
                        init = text
                            .bytes()
                            .chain(std::iter::once(0))
                            .map(|byte| Expr {
                                span,
                                kind: ExprKind::Literal(byte.to_string(), "int".into()),
                            })
                            .collect();
                    }
                }
            }
            let more = self.take(",");
            let next = more.then(|| base.unwrap_or_else(|| ty.declarator_base()));
            ds.push(Decl {
                names,
                span,
                ty,
                init,
                dims,
                list,
            });
            let Some(mut next) = next else { break };
            #[cfg(feature = "lsp")]
            {
                declarator_start = self.pos;
            }
            self.type_declarator(&mut next);
            ty = next;
        }
        if semicolon {
            self.expect(";")?;
        }
        Ok(ds)
    }
    pub(super) fn remember_constants(&mut self, ds: &[Decl]) {
        for d in ds {
            if d.names.len() == 1
                && d.dims.is_empty()
                && let [init] = d.init.as_slice()
                && let Some(scalar) = crate::parser::Scalar::from_name(d.ty.unqualified_name())
                && d.ty.is_constant_candidate(scalar)
                && let Some(value) = evaluate_constant(init, &mut &self.constants)
                    .and_then(|value| value.convert(scalar))
            {
                self.constants.insert(d.names[0].clone(), value);
            }
        }
    }
}
