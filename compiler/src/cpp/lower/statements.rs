use super::*;

impl Lowerer {
    fn scoped_statement(&mut self, source: &cpp::Stmt) -> Lower<c::Stmt> {
        if matches!(source.kind, cpp::StmtKind::Block(_)) {
            return self.statement(source);
        }
        self.vars.push(HashMap::new());
        self.storage.push(ScopeStorage::default());
        self.usings.push(vec![]);
        self.lifetimes.push(vec![]);
        let lowered = (|| {
            let mut body = vec![self.statement(source)?];
            body.extend(self.cleanup(self.lifetimes.len() - 1, source.span)?);
            Ok(stmt(c::StmtKind::Block(body), source.span))
        })();
        self.vars.pop();
        self.storage.pop();
        self.usings.pop();
        self.lifetimes.pop();
        lowered
    }

    pub(super) fn statement(&mut self, s: &cpp::Stmt) -> Lower<c::Stmt> {
        let sp = s.span;
        self.span = sp;
        let temporary_start = self.owned_temporaries.len();
        let kind = match &s.kind {
            cpp::StmtKind::Using(import) => {
                self.usings.last_mut().ok_or(None)?.push(import.clone());
                c::StmtKind::Empty
            }
            cpp::StmtKind::Block(ss) => {
                self.vars.push(HashMap::new());
                self.usings.push(vec![]);
                self.storage.push(ScopeStorage::default());
                self.lifetimes.push(vec![]);
                let mut body = vec![];
                for s in ss {
                    body.push(self.statement(s)?);
                }
                body.extend(self.cleanup(self.lifetimes.len() - 1, sp)?);
                self.lifetimes.pop();
                self.vars.pop();
                self.usings.pop();
                self.storage.pop();
                c::StmtKind::Block(body)
            }
            cpp::StmtKind::Initialize(n, args) => {
                let owner = self.owner.clone().ok_or(None)?;
                let layout = self.layout(&owner)?;
                let (offset, t) = layout.fields.get(n).cloned().ok_or(None)?;
                let location = bin("+", var("this", sp), num(offset, sp), sp);
                if let Ty::Object(name) = t.unqualified() {
                    c::StmtKind::Expr(self.initialize_object_at(location, name, args, sp)?)
                } else {
                    let args = match args.as_slice() {
                        [cpp::Expr { kind: cpp::ExprKind::Init(args), .. }] => args.as_slice(),
                        _ => args.as_slice(),
                    };
                    if let Ty::Array(inner, dims) = t.unqualified() {
                        self.initialize_array(location, inner, dims, args, sp)?.kind
                    } else {
                        let value = match args {
                            [arg] => {
                                let arg = self.expr(arg)?;
                                self.coerce(arg, &t, sp)?
                            }
                            [] if !matches!(t, Ty::Ref(..)) => cast(num(0, sp), t.scalar(), sp),
                            _ => return Err(None),
                        };
                        c::StmtKind::Expr(assign(typed_mem(location, &t, sp), value, sp)?)
                    }
                }
            }
            cpp::StmtKind::Static(ds) => self.static_declarations(ds, sp)?,
            cpp::StmtKind::Declare(ds) => self.declarations(ds, sp)?,
            cpp::StmtKind::Expr(x) => c::StmtKind::Expr(self.expr(x)?.0),
            cpp::StmtKind::Empty => c::StmtKind::Empty,
            cpp::StmtKind::Defaulted | cpp::StmtKind::Deleted => {
                return self.fail(cpp_message!(UnexecutableDefinition));
            }
            cpp::StmtKind::IfConstexpr(x, a, b) => {
                let chosen = self.constant(x).ok_or(None)?.truth();
                if chosen {
                    self.statement(a)?.kind
                } else if let Some(b) = b {
                    self.statement(b)?.kind
                } else {
                    c::StmtKind::Empty
                }
            }
            cpp::StmtKind::Switch(x, cases) => {
                let (selector, ty) = self.full_expression(x)?;
                if !ty.numeric() {
                    return Err(None);
                }
                let saved = self.fresh();
                self.temporaries.push((saved.clone(), ty.scalar()));
                let save = e(
                    c::ExprKind::TypedAssign(
                        "=".into(),
                        ty.scalar(),
                        ty.scalar(),
                        Box::new(var(&saved, sp)),
                        Box::new(selector),
                    ),
                    sp,
                );
                let mut conditions = vec![];
                let mut any = num(0, sp);
                for (label, _) in cases {
                    let condition = if let Some((low, high)) = label {
                        let low = self.expr(low)?;
                        let low = self.coerce(low, &ty, sp)?;
                        if let Some(high) = high {
                            let high = self.expr(high)?;
                            let high = self.coerce(high, &ty, sp)?;
                            bin(
                                "&&",
                                e(
                                    c::ExprKind::TypedBinary(
                                        ">=".into(),
                                        ty.scalar(),
                                        Box::new(var(&saved, sp)),
                                        Box::new(low),
                                    ),
                                    sp,
                                ),
                                e(
                                    c::ExprKind::TypedBinary(
                                        "<=".into(),
                                        ty.scalar(),
                                        Box::new(var(&saved, sp)),
                                        Box::new(high),
                                    ),
                                    sp,
                                ),
                                sp,
                            )
                        } else {
                            e(
                                c::ExprKind::TypedBinary(
                                    "==".into(),
                                    ty.scalar(),
                                    Box::new(var(&saved, sp)),
                                    Box::new(low),
                                ),
                                sp,
                            )
                        }
                    } else {
                        num(0, sp)
                    };
                    any = bin("||", any, condition.clone(), sp);
                    conditions.push(condition);
                }
                let mut lowered = vec![];
                self.vars.push(HashMap::new());
                self.usings.push(vec![]);
                self.storage.push(ScopeStorage::default());
                self.lifetimes.push(vec![]);
                self.loop_scopes.push((self.lifetimes.len(), false));
                for ((label, body), condition) in cases.iter().zip(conditions) {
                    let condition = if label.is_none() {
                        bin("==", any.clone(), num(0, sp), sp)
                    } else {
                        condition
                    };
                    lowered.push((
                        condition,
                        body.iter()
                            .map(|s| self.statement(s))
                            .collect::<Lower<Vec<_>>>()?,
                    ));
                }
                self.loop_scopes.pop();
                let cleanup = self.cleanup(self.lifetimes.len() - 1, sp)?;
                self.lifetimes.pop();
                self.vars.pop();
                self.usings.pop();
                self.storage.pop();
                c::StmtKind::Sequence(
                    std::iter::once(stmt(c::StmtKind::Expr(save), sp))
                        .chain(std::iter::once(stmt(c::StmtKind::Switch(lowered), sp)))
                        .chain(cleanup)
                        .collect(),
                )
            }
            cpp::StmtKind::If(x, a, b) => c::StmtKind::If(
                self.condition(x)?,
                Box::new(self.scoped_statement(a)?),
                b.as_ref()
                    .map(|b| self.scoped_statement(b).map(Box::new))
                    .transpose()?,
            ),
            cpp::StmtKind::While(x, b) => {
                let condition = self.condition(x)?;
                self.loop_scopes.push((self.lifetimes.len(), true));
                let body = self.scoped_statement(b)?;
                self.loop_scopes.pop();
                c::StmtKind::While(condition, Box::new(body))
            }
            cpp::StmtKind::Do(b, x) => {
                self.loop_scopes.push((self.lifetimes.len(), true));
                let body = self.scoped_statement(b)?;
                self.loop_scopes.pop();
                c::StmtKind::Do(Box::new(body), self.condition(x)?)
            }
            cpp::StmtKind::For(i, x, step, b) => {
                self.vars.push(HashMap::new());
                self.usings.push(vec![]);
                self.storage.push(ScopeStorage::default());
                self.lifetimes.push(vec![]);
                self.loop_scopes.push((self.lifetimes.len(), true));
                let initialization = self.statement(i)?;
                let k = c::StmtKind::For(
                    Box::new(stmt(c::StmtKind::Empty, sp)),
                    x.as_ref().map(|x| self.condition(x)).transpose()?,
                    step.as_ref()
                        .map(|x| self.full_expression(x).map(|r| r.0))
                        .transpose()?,
                    Box::new(self.scoped_statement(b)?),
                );
                self.loop_scopes.pop();
                let cleanup = self.cleanup(self.lifetimes.len() - 1, sp)?;
                self.lifetimes.pop();
                self.vars.pop();
                self.usings.pop();
                self.storage.pop();
                c::StmtKind::Block(
                    std::iter::once(initialization)
                        .chain(std::iter::once(stmt(k, sp)))
                        .chain(cleanup)
                        .collect(),
                )
            }
            cpp::StmtKind::Range(d, x, b) => {
                let value = self.expr(x)?;
                let (obj, t) = self.materialize_list(value, sp)?;
                let range = self.fresh();
                let (begin, end, element) = match t.unqualified() {
                    Ty::Object(name) => {
                        let begin = self.method(var(&range, sp), name, "begin", vec![], sp)?;
                        let end = self.method(var(&range, sp), name, "end", vec![], sp)?;
                        let Ty::Pointer(element) = begin.1 else { return Err(None) };
                        (begin.0, end.0, *element)
                    }
                    Ty::Array(inner, dims) => {
                        let element = if dims.len() == 1 {
                            *inner.clone()
                        } else {
                            Ty::Array(inner.clone(), dims[1..].to_vec())
                        };
                        let end = bin("+", var(&range, sp), num(self.byte_size(&t)?, sp), sp);
                        (var(&range, sp), end, element)
                    }
                    _ => return Err(None),
                };
                let stride = self.byte_size(&element)?;
                let it = self.fresh();
                let last = self.fresh();
                self.vars.push(HashMap::new());
                self.usings.push(vec![]);
                self.storage.push(ScopeStorage::default());
                self.lifetimes.push(vec![]);
                self.loop_scopes.push((self.lifetimes.len() - 1, true));
                let value = StoragePlace::Inline.value_at(var(&it, sp), &element, sp);
                let declarations = if d.names.len() != 1 {
                    self.binding(d, value, element, sp)?
                } else {
                    let n = d.names[0].clone();
                    let t = if d.ty.base_name() == "auto" {
                        self.deduce_auto(&d.ty, &value, &element)?
                    } else {
                        self.declared(&d.ty)?
                    };
                    self.vars.last_mut().unwrap().insert(n.clone(), t.clone());
                    if matches!(t.unqualified(), Ty::Object(_) | Ty::Closure(_, _)) {
                        self.lifetimes
                            .last_mut()
                            .unwrap()
                            .push((var(&n, sp), t.clone()));
                    }
                    let value = self.argument((value, element), &t, sp)?;
                    vec![c::Decl {
                        scalar: t.scalar(),
                        name: n,
                        span: sp,
                        length: None,
                        init: Some(vec![value]),
                    }]
                };
                #[cfg(feature = "lsp")]
                self.record_declaration(d);
                let mut body = vec![
                    stmt(c::StmtKind::Declare(declarations), sp),
                    self.scoped_statement(b)?,
                ];
                body.extend(self.cleanup(self.lifetimes.len() - 1, sp)?);
                let body = stmt(c::StmtKind::Block(body), sp);
                self.loop_scopes.pop();
                self.lifetimes.pop();
                self.vars.pop();
                self.usings.pop();
                self.storage.pop();
                let mut range_body = vec![
                    decl(range, obj, sp),
                    decl(last.clone(), end, sp),
                    stmt(
                        c::StmtKind::For(
                            Box::new(decl(it.clone(), begin, sp)),
                            Some(bin("!=", var(&it, sp), var(&last, sp), sp)),
                            Some(e(
                                c::ExprKind::TypedAssign(
                                    "+=".into(),
                                    c::Scalar::Int,
                                    c::Scalar::Int,
                                    Box::new(var(&it, sp)),
                                    Box::new(num(stride, sp)),
                                ),
                                sp,
                            )),
                            Box::new(body),
                        ),
                        sp,
                    ),
                ];
                range_body.extend(self.temporary_cleanup(temporary_start, sp)?);
                c::StmtKind::Block(range_body)
            }
            cpp::StmtKind::Return(x) => {
                let value = x.as_ref().map(|x| self.expr(x)).transpose()?;
                let actual = value.as_ref().map_or(Ty::Void, |a| a.1.value());
                if self.result.referent().unqualified() == &Ty::Auto {
                    let mut declaration = cpp::Type::new(if self.result.referent().is_const() {
                        "auto const"
                    } else {
                        "auto"
                    });
                    if let Ty::Ref(_, kind) = self.result {
                        declaration.reference = Some(kind);
                    }
                    self.result = if let Some((expression, ty)) = &value {
                        self.deduce_auto(&declaration, expression, ty)?
                    } else {
                        Ty::Void
                    };
                } else if self.deducing_return && self.result.value() != actual {
                    return self.fail(cpp_message!(InconsistentAutoReturnType));
                }
                let t = self.result.clone();
                let value = value.map(|a| self.argument(a, &t, sp)).transpose()?;
                let persistent = self.owned_temporaries[..temporary_start].to_vec();
                let mut cleanup = self.temporary_cleanup(temporary_start, sp)?;
                for (name, ty) in persistent.into_iter().rev() {
                    cleanup.extend(self.destroy(var(&name, sp), &ty, sp)?);
                    cleanup.push(stmt(
                        c::StmtKind::Expr(assign(var(&name, sp), num(0, sp), sp)?),
                        sp,
                    ));
                }
                cleanup.extend(self.cleanup(0, sp)?);
                if cleanup.is_empty() {
                    c::StmtKind::Return(value)
                } else {
                    let mut body = vec![];
                    let value = if let Some(value) = value {
                        let saved = self.fresh();
                        let mut declaration = decl(saved.clone(), value, sp);
                        if let c::StmtKind::Declare(ds) = &mut declaration.kind {
                            ds[0].scalar = t.scalar();
                        }
                        body.push(declaration);
                        Some(var(&saved, sp))
                    } else {
                        None
                    };
                    body.extend(cleanup);
                    body.push(stmt(c::StmtKind::Return(value), sp));
                    c::StmtKind::Block(body)
                }
            }
            cpp::StmtKind::Break | cpp::StmtKind::Continue => {
                let continuing = matches!(s.kind, cpp::StmtKind::Continue);
                let start = self
                    .loop_scopes
                    .iter()
                    .rev()
                    .find(|(_, is_loop)| !continuing || *is_loop)
                    .map(|(scope, _)| *scope)
                    .ok_or(None)?;
                let mut body = self.cleanup(start, sp)?;
                body.push(stmt(
                    if continuing {
                        c::StmtKind::Continue
                    } else {
                        c::StmtKind::Break
                    },
                    sp,
                ));
                c::StmtKind::Sequence(body)
            }
        };
        let mut statement = stmt(kind, sp);
        if matches!(
            s.kind,
            cpp::StmtKind::Declare(_)
                | cpp::StmtKind::Initialize(_, _)
                | cpp::StmtKind::Expr(_)
                | cpp::StmtKind::Static(_)
        ) {
            let cleanup = self.temporary_cleanup(temporary_start, sp)?;
            if !cleanup.is_empty() {
                statement = stmt(
                    c::StmtKind::Sequence(std::iter::once(statement).chain(cleanup).collect()),
                    sp,
                );
            }
        }
        Ok(statement)
    }
}
