use super::*;

impl Lowerer {
    pub(super) fn destroy(&mut self, object: c::Expr, ty: &Ty, s: Span) -> Lower<Vec<c::Stmt>> {
        self.destroy_at(object, ty, StoragePlace::Slot, s)
    }

    pub(super) fn destroy_at(
        &mut self,
        object: c::Expr,
        ty: &Ty,
        place: StoragePlace,
        s: Span,
    ) -> Lower<Vec<c::Stmt>> {
        let ty = ty.unqualified();
        if let Ty::Array(inner, dims) = ty {
            let index = self.fresh();
            let width = self.byte_size(inner)?;
            let location = bin(
                "+",
                object,
                bin("*", var(&index, s), num(width, s), s),
                s,
            );
            let body = self.destroy_at(
                StoragePlace::Inline.value_at(location, inner, s),
                inner,
                StoragePlace::Inline,
                s,
            )?;
            if body.is_empty() {
                return Ok(vec![]);
            }
            return Ok(vec![stmt(
                c::StmtKind::For(
                    Box::new(decl(
                        index.clone(),
                        num(dims.iter().product::<usize>() as i32, s),
                        s,
                    )),
                    Some(bin(">", var(&index, s), num(0, s), s)),
                    None,
                    Box::new(stmt(
                        c::StmtKind::Block(
                            std::iter::once(stmt(
                                c::StmtKind::Expr(e(
                                    c::ExprKind::TypedAssign(
                                        "-=".into(),
                                        c::Scalar::Int,
                                        c::Scalar::Int,
                                        Box::new(var(&index, s)),
                                        Box::new(num(1, s)),
                                    ),
                                    s,
                                )),
                                s,
                            ))
                            .chain(body)
                            .collect(),
                        ),
                        s,
                    )),
                ),
                s,
            )]);
        }
        if !matches!(ty, Ty::Object(_) | Ty::Closure(_, _)) {
            return Ok(vec![]);
        }
        // Closures are handles even when their slots are embedded in a class.
        let place = if matches!(ty, Ty::Closure(_, _)) { StoragePlace::Slot } else { place };
        let key = (ty.name(), place);
        let helper = if let Some(helper) = self.release_functions.get(&key) {
            helper.clone()
        } else {
            let helper = format!("{}_release", self.fresh());
            self.release_functions.insert(key.clone(), Some(helper.clone()));
            let pointer = var("__object", s);
            let mut body = if let Ty::Object(name) = ty {
                if place == StoragePlace::Inline {
                    self.destroy_contents(pointer.clone(), name, s)?
                } else {
                    self.destroy_at(pointer.clone(), ty, StoragePlace::Inline, s)?
                }
            } else {
                vec![stmt(
                    c::StmtKind::Expr(e(
                        c::ExprKind::IndirectCall(
                            Box::new(mem(bin("+", pointer.clone(), num(8, s), s), s)),
                            vec![mem(bin("+", pointer.clone(), num(12, s), s), s)],
                            vec![c::Scalar::Int],
                            c::Scalar::Int,
                            true,
                        ),
                        s,
                    )),
                    s,
                )]
            };
            if place == StoragePlace::Slot {
                body.push(stmt(
                    c::StmtKind::Expr(call("__builtin_deallocate", vec![pointer.clone()], s)),
                    s,
                ));
            } else if body.is_empty() {
                self.release_functions.insert(key, None);
                return Ok(vec![]);
            }
            let body = stmt(c::StmtKind::Block(body), s);
            let body = if place == StoragePlace::Slot {
                stmt(c::StmtKind::If(pointer, Box::new(body), None), s)
            } else {
                body
            };
            self.native_functions.push(c::Function {
                variadic: false,
                scalar: c::Scalar::Int,
                name: helper.clone(),
                span: s,
                params: vec![c::Parameter { name: "__object".into(), span: s, scalar: c::Scalar::Int }],
                is_void: true,
                body,
            });
            Some(helper)
        };
        Ok(if let Some(helper) = helper {
            vec![stmt(c::StmtKind::Expr(call(&helper, vec![object], s)), s)]
        } else {
            vec![]
        })
    }
    fn destroy_contents(
        &mut self,
        object: c::Expr,
        name: &str,
        s: Span,
    ) -> Lower<Vec<c::Stmt>> {
        let layout = self.layout(name)?;
        let member = qualified_scope(name).map_or(name, |scope| &name[scope.len() + 2..]);
        let primary = split(member).0;
        let destructor = format!("~{primary}");
        let mut body = vec![];
        if layout.methods.get(&destructor).is_some_and(|methods| {
            methods.iter().any(|method| !matches!(method.body.kind, cpp::StmtKind::Defaulted))
        }) {
            body.push(stmt(
                c::StmtKind::Expr(self.method(object.clone(), name, &destructor, vec![], s)?.0),
                s,
            ));
        }
        for field in layout.own_fields().iter().rev() {
            let (offset, ty) = &layout.fields[field];
            let location = bin("+", object.clone(), num(*offset, s), s);
            let value = layout.place.value_at(location, ty, s);
            if let Ty::CopyCapture(inner) = ty {
                body.extend(self.destroy(value.clone(), inner, s)?);
                body.push(stmt(
                    c::StmtKind::Expr(call("__builtin_deallocate", vec![value], s)),
                    s,
                ));
            } else {
                body.extend(self.destroy_at(value, ty, layout.place, s)?);
            }
        }
        if let Some(parent) = layout.parent {
            body.extend(self.destroy_at(object, &Ty::Object(parent), StoragePlace::Inline, s)?);
        }
        Ok(body)
    }
    pub(super) fn own(&mut self, value: c::Expr, ty: &Ty, s: Span) -> Lower<c::Expr> {
        let name = self.fresh();
        self.temporaries.push((name.clone(), c::Scalar::Int));
        self.owned_temporaries.push((name.clone(), ty.clone()));
        Ok(e(
            c::ExprKind::Sequence(vec![assign(var(&name, s), value, s)?, var(&name, s)]),
            s,
        ))
    }
    pub(super) fn prvalue_roots(&self, value: &c::Expr, ty: &Ty) -> Option<Vec<String>> {
        match &value.kind {
            c::ExprKind::Var(name)
                if self
                    .owned_temporaries
                    .iter()
                    .any(|(owned, t)| owned == name && t == ty) =>
            {
                Some(vec![name.clone()])
            }
            c::ExprKind::Sequence(values) => self.prvalue_roots(values.last()?, ty),
            c::ExprKind::TypedConditional(_, _, yes, no) => {
                let mut roots = self.prvalue_roots(yes, ty)?;
                roots.extend(self.prvalue_roots(no, ty)?);
                Some(roots)
            }
            _ => None,
        }
    }
    pub(super) fn transfer_prvalue(
        &mut self,
        value: &c::Expr,
        ty: &Ty,
        s: Span,
    ) -> Lower<Option<c::Expr>> {
        let Some(roots) = self.prvalue_roots(value, ty) else {
            return Ok(None);
        };
        let saved = self.fresh();
        self.temporaries.push((saved.clone(), ty.scalar()));
        let mut sequence = vec![assign(var(&saved, s), value.clone(), s)?];
        // Keep cleanup records and their indices intact; zero guards relinquish
        // ownership only when this expression actually executes.
        for root in roots {
            sequence.push(assign(var(&root, s), num(0, s), s)?);
        }
        sequence.push(var(&saved, s));
        Ok(Some(e(c::ExprKind::Sequence(sequence), s)))
    }
    pub(super) fn argument(&mut self, value: (c::Expr, Ty), ty: &Ty, s: Span) -> Lower<c::Expr> {
        if let Ty::Object(name) = ty.unqualified() {
            // Value parameters own their allocation. Copies happen at the call
            // site; same-type prvalues transfer it without a constructor call.
            self.construct(name, vec![value], s)
        } else {
            self.coerce(value, ty, s)
        }
    }
    pub(super) fn temporary_cleanup(&mut self, start: usize, s: Span) -> Lower<Vec<c::Stmt>> {
        let temporaries = self.owned_temporaries.split_off(start);
        let mut body = vec![];
        for (name, ty) in temporaries.into_iter().rev() {
            body.extend(self.destroy(var(&name, s), &ty, s)?);
            body.push(stmt(
                c::StmtKind::Expr(assign(var(&name, s), num(0, s), s)?),
                s,
            ));
        }
        Ok(body)
    }
    pub(super) fn extend_reference(&mut self, expression: &c::Expr) {
        fn roots(expression: &c::Expr, names: &mut Vec<String>) {
            match &expression.kind {
                c::ExprKind::Var(name) => names.push(name.clone()),
                c::ExprKind::Sequence(expressions) => {
                    if let Some(last) = expressions.last() {
                        roots(last, names);
                    }
                }
                c::ExprKind::TypedConditional(_, _, yes, no) => {
                    roots(yes, names);
                    roots(no, names);
                }
                c::ExprKind::TypedMemory(_, pointer)
                | c::ExprKind::Address(pointer)
                | c::ExprKind::Cast(_, pointer) => roots(pointer, names),
                c::ExprKind::TypedBinary(_, _, left, right) => {
                    roots(left, names);
                    roots(right, names);
                }
                _ => {}
            }
        }
        let mut names = vec![];
        roots(expression, &mut names);
        let mut retained = vec![];
        for (name, ty) in self.owned_temporaries.drain(..) {
            if names.contains(&name) {
                self.lifetimes
                    .last_mut()
                    .unwrap()
                    .push((var(&name, expression.span), ty));
            } else {
                retained.push((name, ty));
            }
        }
        self.owned_temporaries = retained;
    }
    pub(super) fn cleanup(&mut self, start: usize, s: Span) -> Lower<Vec<c::Stmt>> {
        let objects = self.lifetimes[start..]
            .iter()
            .flat_map(|scope| scope.iter())
            .cloned()
            .collect::<Vec<_>>();
        let mut body = vec![];
        for (object, ty) in objects.into_iter().rev() {
            body.extend(self.destroy(object.clone(), &ty, s)?);
            if let c::ExprKind::Var(name) = object.kind {
                body.push(stmt(
                    c::StmtKind::Expr(assign(var(&name, s), num(0, s), s)?),
                    s,
                ));
            }
        }
        Ok(body)
    }
}
