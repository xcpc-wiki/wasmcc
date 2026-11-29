use super::*;

impl Lowerer {
    pub(super) fn static_declarations(&mut self, ds: &[cpp::Decl], sp: Span) -> Lower<c::StmtKind> {
        let mut body = vec![];
        for d in ds {
            if d.names.len() != 1 {
                return self.fail(cpp_message!(StaticStructuredBinding));
            }
            let name = &d.names[0];
            let lifetime_start = self.lifetimes.last().unwrap().len();
            let (ty, value, temporary_cleanup) = if d.dims.is_empty() {
                let lowered = self.statement(&cpp::Stmt {
                    span: sp,
                    kind: cpp::StmtKind::Declare(vec![d.clone()]),
                })?;
                let (mut declarations, cleanup) = match lowered.kind {
                    c::StmtKind::Declare(declarations) => (declarations, vec![]),
                    c::StmtKind::Sequence(mut statements) => {
                        let first = statements.remove(0);
                        let c::StmtKind::Declare(declarations) = first.kind else {
                            return Err(None);
                        };
                        (declarations, statements)
                    }
                    _ => return Err(None),
                };
                let ty = self.lookup(name)?;
                let value = declarations
                    .remove(0)
                    .init
                    .map(|mut init| self.persistent_reference(init.remove(0), &ty, sp))
                    .transpose()?;
                (ty, value, cleanup)
            } else {
                let ty = Ty::Array(Box::new(self.declared(&d.ty)?), self.dimensions(d)?);
                if self
                    .vars
                    .last_mut()
                    .unwrap()
                    .insert(name.clone(), ty.clone())
                    .is_some()
                {
                    return Err(None);
                }
                (ty, None, vec![])
            };
            let slot = match self.reserve_static(&ty, 4) {
                Ok(slot) => slot,
                Err(_) => return self.fail(cpp_message!(StaticMemoryLimit)),
            };
            let offset = slot.offset;
            let guard = slot.guard_offset();
            self.storage
                .last_mut()
                .unwrap()
                .insert(name.clone(), offset);
            let initialization = if let Ty::Array(inner, dims) = &ty {
                Some(self.initialize_array(static_address(offset, sp), inner, dims, &d.init, sp)?)
            } else if let Some(value) = value {
                Some(stmt(
                    c::StmtKind::Expr(assign(
                        typed_mem(static_address(offset, sp), &ty, sp),
                        value,
                        sp,
                    )?),
                    sp,
                ))
            } else {
                None
            };
            let mut initialized = vec![];
            initialized.extend(initialization);
            let retained = self.lifetimes.last_mut().unwrap().split_off(lifetime_start);
            for (object, owner_ty) in retained {
                if !matches!(&object.kind,c::ExprKind::Var(owner) if owner==name) {
                    initialized.extend(self.register_exit(object, &owner_ty, sp)?);
                }
            }
            initialized.extend(self.register_exit_slot(offset, &ty, sp)?);
            initialized.extend(temporary_cleanup);
            initialized.push(stmt(
                c::StmtKind::Expr(assign(mem(static_address(guard, sp), sp), num(1, sp), sp)?),
                sp,
            ));
            body.push(stmt(
                c::StmtKind::If(
                    bin("==", mem(static_address(guard, sp), sp), num(0, sp), sp),
                    Box::new(stmt(c::StmtKind::Block(initialized), sp)),
                    None,
                ),
                sp,
            ));
        }
        Ok(c::StmtKind::Sequence(body))
    }

    pub(super) fn declarations(&mut self, ds: &[cpp::Decl], sp: Span) -> Lower<c::StmtKind> {
        let mut decls = vec![];
        let mut statements = vec![];
        for d in ds {
            if d.names.len() != 1 {
                let (value, t) = self.expr(d.init.first().ok_or(None)?)?;
                decls.extend(self.binding(d, value, t, sp)?);
                continue;
            }
            if !d.dims.is_empty() {
                let inner = self.declared(&d.ty)?;
                if !inner.numeric()
                    && !matches!(inner.unqualified(), Ty::Object(_) | Ty::VaList)
                {
                    return Err(None);
                }
                let dims = self.dimensions(d)?;
                let (width, alignment) = self.storage_shape(&inner, StoragePlace::Inline)?;
                let mut layout =
                    storage_layout(&dims, width, crate::wasm::FRAME_BYTES_MAX).ok_or(None)?;
                layout.alignment = alignment;
                if d.init.len() > layout.length {
                    return Err(None);
                }
                if matches!(inner.unqualified(), Ty::Object(_)) {
                    let name = d.names[0].clone();
                    self.vars
                        .last_mut()
                        .unwrap()
                        .insert(name.clone(), Ty::Array(Box::new(inner.clone()), dims.clone()));
                    let array_ty = self.lookup(&name)?;
                    self.lifetimes.last_mut().unwrap().push((
                        e(c::ExprKind::Address(Box::new(var(&name, sp))), sp),
                        array_ty,
                    ));
                    let declaration = stmt(
                        c::StmtKind::Declare(vec![c::Decl {
                            scalar: c::Scalar::Int,
                            name: name.clone(),
                            span: sp,
                            length: Some(c::ArrayBound::Layout(layout)),
                            init: None,
                        }]),
                        sp,
                    );
                    statements.push(stmt(c::StmtKind::Declare(std::mem::take(&mut decls)), sp));
                    statements.push(declaration);
                    statements.push(self.initialize_array(
                        e(c::ExprKind::Address(Box::new(var(&name, sp))), sp),
                        &inner,
                        &dims,
                        &d.init,
                        sp,
                    )?);
                    #[cfg(feature = "lsp")]
                    self.record_declaration(d);
                    continue;
                }
                let init = d
                    .init
                    .iter()
                    .map(|x| self.expr(x).map(|a| a.0))
                    .collect::<Lower<Vec<_>>>()?;
                self.vars
                    .last_mut()
                    .unwrap()
                    .insert(d.names[0].clone(), Ty::Array(Box::new(inner.clone()), dims));
                decls.push(c::Decl {
                    scalar: inner.scalar(),
                    name: d.names[0].clone(),
                    span: d.span,
                    length: Some(c::ArrayBound::Layout(layout)),
                    init: (d.list || !init.is_empty()).then_some(init),
                });
                #[cfg(feature = "lsp")]
                self.record_declaration(d);
                continue;
            }
            let n = &d.names[0];
            let lambda = d
                .init
                .first()
                .is_some_and(|x| matches!(x.kind, cpp::ExprKind::Lambda(_, _, _)));
            let source_type = d.ty.unqualified_name();
            let infer_auto = d.ty.base_name() == "auto";
            let inferred = if lambda {
                Some(self.lambda(d.init.first().unwrap(), Some((n, &d.ty)))?)
            } else if self.needs_class_deduction(source_type) {
                let args = d
                    .init
                    .iter()
                    .map(|a| self.expr(a))
                    .collect::<Lower<Vec<_>>>()?;
                let Ty::Object(name) = self.deduced_class(source_type, &args, sp)? else {
                    return Err(None);
                };
                let ty = Ty::Object(name.clone());
                let value = self.construct(&name, args, sp)?;
                Some((self.own(value, &ty, sp)?, ty))
            } else if infer_auto {
                let value = if d.list {
                    self.expr(&cpp::Expr {
                        span: sp,
                        kind: cpp::ExprKind::Init(d.init.clone()),
                    })?
                } else {
                    self.expr(d.init.first().ok_or(None)?)?
                };
                Some(self.materialize_list(value, sp)?)
            } else {
                None
            };
            let t = if source_type.starts_with("std::function<") {
                self.declared(&d.ty)?
            } else if let Some((expression, actual)) = &inferred {
                if infer_auto {
                    self.deduce_auto(&d.ty, expression, actual)?
                } else if d.ty.is_const() {
                    actual.value().qualified()
                } else {
                    actual.value()
                }
            } else {
                self.declared(&d.ty)?
            };
            let prior = self.vars.last_mut().unwrap().insert(n.clone(), t.clone());
            if matches!(t.unqualified(), Ty::Object(_) | Ty::Closure(_, _)) {
                self.lifetimes
                    .last_mut()
                    .unwrap()
                    .push((var(n, sp), t.clone()));
            }
            if prior.is_some() && !(lambda && source_type.starts_with("std::function<")) {
                return Err(None);
            }
            if d.init.len() > 1 && !matches!(t.unqualified(), Ty::Object(_)) {
                return Err(None);
            }
            if let Some(value) = self.constant_initializer(d, &t) {
                self.storage.last_mut().unwrap().constants.insert(n.clone(), value);
            }
            let init = if let Ty::Object(name) = t.unqualified() {
                let inferred_value = inferred.is_some();
                let args = if let Some(arg) = inferred {
                    vec![arg]
                } else {
                    d.init
                        .iter()
                        .map(|a| self.expr(a))
                        .collect::<Lower<Vec<_>>>()?
                };
                Some(if d.list && !inferred_value {
                    self.construct_list(name, args, sp)?
                } else {
                    self.construct(name, args, sp)?
                })
            } else if let Some(arg) = inferred {
                Some(self.coerce(arg, &t, sp)?)
            } else if let Some(a) = d.init.first() {
                let a = self.expr(a)?;
                Some(self.coerce(a, &t, sp)?)
            } else if matches!(t, Ty::Ref(..)) {
                return Err(None);
            } else {
                d.list.then(|| num(0, sp))
            };
            if matches!(t, Ty::Ref(..)) {
                self.extend_reference(init.as_ref().unwrap());
            }
            decls.push(c::Decl {
                scalar: t.scalar(),
                name: n.clone(),
                span: d.span,
                length: None,
                init: init.map(|value| vec![value]),
            });
            #[cfg(feature = "lsp")]
            self.record_declaration(d);
        }
        Ok(if statements.is_empty() {
            c::StmtKind::Declare(decls)
        } else {
            statements.push(stmt(c::StmtKind::Declare(decls), sp));
            c::StmtKind::Sequence(statements)
        })
    }

    pub(super) fn deduce_auto(&mut self, declaration: &cpp::Type, value: &c::Expr, actual: &Ty) -> Lower<Ty> {
        let mut kind = declaration.reference;
        let base = declaration.unqualified_name();
        let inferred = if base == "auto" {
            let ty = if kind.is_some() { actual.without_xvalue() } else { actual.unqualified() };
            let ty = match (kind, ty) {
                (None, Ty::Array(element, _)) => Ty::Pointer(element.clone()),
                _ => ty.clone(),
            };
            if cpp::Type::strip_const(&declaration.name).is_some() {
                ty.qualified()
            } else {
                if kind == Some(cpp::ReferenceKind::Rvalue) && self.argument_is_lvalue(value, actual) {
                    kind = Some(cpp::ReferenceKind::Lvalue);
                }
                ty
            }
        } else {
            let generics = ["auto".into()];
            let mut bindings = HashMap::new();
            deduce(&declaration.name, &argument_name(declaration, actual), &generics, &mut bindings)
                .map_err(|()| None)?;
            let name = bindings.get("auto").ok_or(None)?;
            let ty = self.identity_ty(name)?;
            bindings.insert("auto".into(), self.bound_type(&ty));
            self.ty(&templates::substitute(&declaration.name, &bindings))?
        };
        Ok(match kind {
            Some(kind) => Ty::reference(inferred, kind),
            None => inferred,
        })
    }
}
