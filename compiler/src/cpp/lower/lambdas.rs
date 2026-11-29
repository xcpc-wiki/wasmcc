use super::*;

impl Lowerer {
    pub(super) fn copy_array(&mut self, value: c::Expr, t: &Ty, s: Span) -> Lower<c::Expr> {
        let Ty::Array(inner, dims) = t else {
            return Err(None);
        };
        let count = dims
            .iter()
            .try_fold(1usize, |n, size| n.checked_mul(*size))
            .ok_or(None)?;
        self.implementation("__wasmcc/array_capture")?;
        Ok(self
            .named_call(
                &format!("__copy_array<{}>", inner.name()),
                vec![
                    (value, t.clone()),
                    (num(i32::try_from(count).map_err(|_| None)?, s), Ty::Int),
                ],
                s,
                None,
            )?
            .0)
    }
    pub(super) fn lambda(
        &mut self,
        x: &cpp::Expr,
        binding: Option<(&str, &cpp::Type)>,
    ) -> Lower<(c::Expr, Ty)> {
        let cpp::ExprKind::Lambda(default, explicit, f) = &x.kind else {
            return Err(None);
        };
        let s = x.span;
        let name = format!("__lambda{}", self.fresh());
        let mut captured = HashMap::new();
        if let Some(reference) = default {
            for (index, scope) in self.vars.iter().enumerate() {
                for (n, t) in scope {
                    if n != "this" && self.lookup(n).is_ok() {
                        captured.insert(
                            n.clone(),
                            (t.clone(), *reference || self.storage[index].contains_key(n)),
                        );
                    }
                }
            }
            if let Some(owner) = self.owner.clone().filter(|n| n.starts_with("__lambda")) {
                for field in self.layout(&owner)?.order {
                    if field != "__enclosing_this" && !captured.contains_key(&field) {
                        let value = self.expr(&cpp::Expr {
                            span: s,
                            kind: cpp::ExprKind::Var(field.clone()),
                        })?;
                        captured.insert(field, (value.1, *reference));
                    }
                }
            }
        }
        let mut initializers = HashMap::new();
        if default.is_some() {
            if let Some(owner) = self.owner.clone() {
                if self.lookup("this").is_ok() {
                    let value = if owner.starts_with("__lambda") {
                        if self.layout(&owner)?.fields.contains_key("__enclosing_this") {
                            Some(self.member(
                                var("this", s),
                                Ty::Object(owner),
                                "__enclosing_this",
                                s,
                            )?)
                        } else {
                            None
                        }
                    } else {
                        Some((var("this", s), Ty::Pointer(Box::new(Ty::Object(owner)))))
                    };
                    if let Some((value, ty)) = value {
                        captured.insert("__enclosing_this".into(), (ty, false));
                        initializers.insert("__enclosing_this".into(), value);
                    }
                }
            }
        }
        for capture in explicit {
            let ty = if let Some(init) = &capture.init {
                let value = self.expr(init)?;
                let ty = if capture.reference {
                    value.1.into_without_xvalue()
                } else {
                    value.1.into_unqualified()
                };
                initializers.insert(capture.name.clone(), value.0);
                ty
            } else {
                self.expr(&cpp::Expr {
                    span: s,
                    kind: cpp::ExprKind::Var(capture.name.clone()),
                })?
                .1
            };
            captured.insert(capture.name.clone(), (ty, capture.reference));
        }
        let mut f = (**f).clone();
        f.usings = self.usings.iter().flatten().cloned().collect();
        self.generated_namespaces
            .insert(name.clone(), self.namespace.clone());
        self.definition_sources
            .insert(name.clone(), self.definition_span.is_some());
        if let Some((variable, ty)) = binding {
            if let Some(signature) = ty.unqualified_name().strip_prefix("std::function<") {
                let result = signature.split('(').next().ok_or(None)?;
                if f.result.name == "auto" {
                    f.result = cpp::Type::new(result)
                }
                let closure = self.ty(&ty.name)?;
                captured.insert(variable.into(), (closure.clone(), true));
                self.vars
                    .last_mut()
                    .unwrap()
                    .insert(variable.into(), closure);
            }
        }
        f.name = format!("{name}::operator()#0");
        let mut layout = Layout {
            place: StoragePlace::Slot,
            fields: HashMap::new(),
            order: vec![],
            inherited_count: 0,
            defaults: HashMap::new(),
            parent: None,
            methods: HashMap::from([("operator()".into(), vec![f])]),
            aggregate: None,
            size: 0,
            alignment: 1,
        };
        let mut entries = captured.into_iter().collect::<Vec<_>>();
        entries.sort_by_key(|(name, _)| {
            (
                explicit
                    .iter()
                    .position(|capture| capture.name == *name)
                    .unwrap_or(usize::MAX),
                name.clone(),
            )
        });
        for (n, (t, reference)) in &entries {
            let t = t.referent().without_xvalue();
            let stored = if *reference {
                Ty::Capture(Box::new(t.clone()))
            } else if matches!(t, Ty::Array(_, _)) {
                Ty::CopyCapture(Box::new(t.clone()))
            } else {
                t.clone()
            };
            let (width, alignment) = self.storage_shape(&stored, layout.place)?;
            layout.add_field(n.clone(), stored, width, alignment, &[])?;
        }
        layout.finish();
        self.layouts.insert(name.clone(), layout.clone());
        let temp = self.fresh();
        self.temporaries.push((temp.clone(), c::Scalar::Int));
        let mut seq = vec![assign(
            var(&temp, s),
            call("__builtin_allocate", vec![num(layout.size, s)], s),
            s,
        )?];
        for (n, (t, reference)) in entries {
            let t = t.referent().without_xvalue();
            let local = cpp::Expr {
                span: s,
                kind: cpp::ExprKind::Var(n.clone()),
            };
            let v = if let Some(value) = initializers.remove(&n) {
                value
            } else {
                self.expr(&local)?.0
            };
            let value = if matches!(t, Ty::Array(_, _)) {
                if reference {
                    v
                } else {
                    self.copy_array(v, t, s)?
                }
            } else if reference {
                if matches!(t.unqualified(), Ty::Object(_)) {
                    v
                } else {
                    address(v, s)?
                }
            } else if let Ty::Object(child) = t.unqualified() {
                self.construct(child, vec![(v, t.clone())], s)?
            } else if matches!(t.unqualified(), Ty::Closure(_, _)) {
                self.copy_closure(v, s)?
            } else {
                v
            };
            let (offset, stored) = &layout.fields[&n];
            seq.push(assign(
                typed_mem(bin("+", var(&temp, s), num(*offset, s), s), stored, s),
                value,
                s,
            )?);
        }
        seq.push(var(&temp, s));
        let ty = Ty::Object(name);
        Ok((self.own(e(c::ExprKind::Sequence(seq), s), &ty, s)?, ty))
    }
}
