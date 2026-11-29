use super::*;

impl Lowerer {
    pub(super) fn reserve_static(&mut self, ty: &Ty, guard_bytes: i32) -> Lower<StaticSlot> {
        let (width, alignment, dims) = match ty {
            Ty::Array(inner, dims) => {
                let (width, alignment) = self.storage_shape(inner, StoragePlace::Inline)?;
                (width, alignment, dims.as_slice())
            }
            _ => (ty.size(), ty.size(), &[][..]),
        };
        let offset = (self.next_global + alignment - 1) & -alignment;
        let mut layout = storage_layout(
            dims,
            width,
            crate::wasm::STATIC_BYTES_MAX - offset - guard_bytes,
        )
        .ok_or(None)?;
        layout.alignment = alignment;
        let slot = StaticSlot { offset, layout };
        self.next_global = if guard_bytes == 0 {
            offset + layout.bytes
        } else {
            slot.guard_offset() + guard_bytes
        };
        Ok(slot)
    }

    pub(super) fn static_global(&mut self, name: &str, s: Span) -> Lower<Option<c::Expr>> {
        if !self.globals.contains_key(name) {
            for index in 0..self.static_templates.len() {
                let (generics, declaration, _) = &self.static_templates[index];
                let mut bindings = HashMap::new();
                deduce(&declaration.names[0], name, generics, &mut bindings).map_err(|()| None)?;
                if generics.iter().any(|g| !bindings.contains_key(g))
                    || super::templates::substitute(&declaration.names[0], &bindings) != name
                {
                    continue;
                }
                let (_, mut d, imports) = self.static_templates[index].clone();
                let bindings = self.bound_bindings(&bindings)?;
                super::templates::instantiate_decl(&mut d, &bindings);
                let ty = self.declared(&d.ty)?;
                let ty = if d.dims.is_empty() {
                    ty
                } else {
                    Ty::Array(Box::new(ty), self.dimensions(&d)?)
                };
                let slot = self.reserve_static(&ty, 4)?;
                self.globals.insert(name.into(), (Some(slot), ty));
                if !d.init.is_empty() {
                    self.static_initializers
                        .insert(name.into(), (slot.guard_offset(), d, imports));
                }
                break;
            }
        }
        let Some((guard, d, imports)) = self.static_initializers.get(name).cloned() else {
            return Ok(None);
        };
        let (slot, ty) = self.globals[name].clone();
        let offset = slot.unwrap().offset;
        let saved = (
            std::mem::replace(
                &mut self.namespace,
                qualified_scope(&d.names[0]).unwrap_or("").into(),
            ),
            std::mem::replace(&mut self.usings, vec![imports]),
            std::mem::replace(&mut self.definition_span, Some(d.span)),
            self.owner.take(),
            std::mem::replace(&mut self.vars, vec![HashMap::new()]),
            std::mem::replace(&mut self.storage, vec![ScopeStorage::default()]),
        );
        let value = (|| {
            let values = d
                .init
                .iter()
                .map(|x| self.expr(x))
                .collect::<Lower<Vec<_>>>()?;
            if let Ty::Object(object) = &ty {
                if d.list {
                    self.construct_list(object, values, s)
                } else {
                    self.construct(object, values, s)
                }
            } else if values.len() == 1 {
                self.coerce(values.into_iter().next().unwrap(), &ty, s)
            } else {
                Err(None)
            }
        })();
        (
            self.namespace,
            self.usings,
            self.definition_span,
            self.owner,
            self.vars,
            self.storage,
        ) = saved;
        let value = value?;
        Ok(Some(e(
            c::ExprKind::TypedConditional(
                Some(c::Scalar::Int),
                Box::new(bin("==", mem(static_address(guard, s), s), num(0, s), s)),
                Box::new(e(
                    c::ExprKind::Sequence(vec![
                        assign(mem(static_address(guard, s), s), num(1, s), s)?,
                        assign(typed_mem(static_address(offset, s), &ty, s), value, s)?,
                        num(0, s),
                    ]),
                    s,
                )),
                Box::new(num(0, s)),
            ),
            s,
        )))
    }
    pub(super) fn initialize_exit_queue(&mut self) -> Lower<()> {
        let s = self.span;
        self.exit_head = self.reserve_static(&Ty::Int, 0)?.offset;
        self.exit_register = format!("{}_on_exit", self.fresh());
        self.exit_run = format!("{}_exit", self.fresh());
        let node = var("__node", s);
        let head = static_address(self.exit_head, s);
        let registration = vec![
            decl(
                "__node".into(),
                call("__builtin_allocate", vec![num(12, s)], s),
                s,
            ),
            stmt(
                c::StmtKind::Expr(assign(mem(node.clone(), s), mem(head.clone(), s), s).unwrap()),
                s,
            ),
            stmt(
                c::StmtKind::Expr(
                    assign(
                        mem(bin("+", node.clone(), num(4, s), s), s),
                        var("__object", s),
                        s,
                    )
                    .unwrap(),
                ),
                s,
            ),
            stmt(
                c::StmtKind::Expr(
                    assign(
                        mem(bin("+", node.clone(), num(8, s), s), s),
                        var("__destructor", s),
                        s,
                    )
                    .unwrap(),
                ),
                s,
            ),
            stmt(
                c::StmtKind::Expr(assign(mem(head.clone(), s), node.clone(), s).unwrap()),
                s,
            ),
        ];
        self.native_functions.push(c::Function {
            variadic: false,
            scalar: c::Scalar::Int,
            name: self.exit_register.clone(),
            span: s,
            params: vec![
                c::Parameter { name: "__object".into(), span: s, scalar: c::Scalar::Int },
                c::Parameter { name: "__destructor".into(), span: s, scalar: c::Scalar::Int },
            ],
            is_void: true,
            body: stmt(c::StmtKind::Block(registration), s),
        });
        let destruction = vec![
            decl("__node".into(), mem(head.clone(), s), s),
            stmt(
                c::StmtKind::Expr(assign(mem(head.clone(), s), mem(node.clone(), s), s).unwrap()),
                s,
            ),
            stmt(
                c::StmtKind::Expr(e(
                    c::ExprKind::IndirectCall(
                        Box::new(mem(bin("+", node.clone(), num(8, s), s), s)),
                        vec![mem(bin("+", node.clone(), num(4, s), s), s)],
                        vec![c::Scalar::Int],
                        c::Scalar::Int,
                        true,
                    ),
                    s,
                )),
                s,
            ),
            stmt(
                c::StmtKind::Expr(call("__builtin_deallocate", vec![node], s)),
                s,
            ),
        ];
        self.native_functions.push(c::Function {
            variadic: false,
            scalar: c::Scalar::Int,
            name: self.exit_run.clone(),
            span: s,
            params: vec![],
            is_void: true,
            body: stmt(
                c::StmtKind::For(
                    Box::new(stmt(c::StmtKind::Empty, s)),
                    Some(mem(head, s)),
                    None,
                    Box::new(stmt(c::StmtKind::Block(destruction), s)),
                ),
                s,
            ),
        });
        Ok(())
    }
    pub(super) fn register_exit(
        &mut self,
        object: c::Expr,
        ty: &Ty,
        s: Span,
    ) -> Lower<Vec<c::Stmt>> {
        let body = self.destroy(var("__object", s), ty, s)?;
        if body.is_empty() {
            return Ok(vec![]);
        }
        let helper = if matches!(ty, Ty::Array(_, _)) {
            let key = ty.name();
            if let Some(helper) = self.exit_array_functions.get(&key) {
                helper.clone()
            } else {
                let helper = format!("{}_array_exit", self.fresh());
                self.exit_array_functions.insert(key, helper.clone());
                self.native_functions.push(c::Function {
                    variadic: false,
                    scalar: c::Scalar::Int,
                    name: helper.clone(),
                    span: s,
                    params: vec![c::Parameter { name: "__object".into(), span: s, scalar: c::Scalar::Int }],
                    is_void: true,
                    body: stmt(c::StmtKind::Block(body), s),
                });
                helper
            }
        } else {
            self.release_functions[&(ty.unqualified().name(), StoragePlace::Slot)]
                .clone().ok_or(None)?
        };
        Ok(vec![stmt(
            c::StmtKind::Expr(call(
                &self.exit_register,
                vec![object, e(c::ExprKind::FunctionAddress(helper), s)],
                s,
            )),
            s,
        )])
    }
    pub(super) fn register_exit_slot(
        &mut self,
        offset: i32,
        ty: &Ty,
        s: Span,
    ) -> Lower<Vec<c::Stmt>> {
        if matches!(ty, Ty::Array(_, _)) {
            return self.register_exit(static_address(offset, s), ty, s);
        }
        if !matches!(ty.unqualified(), Ty::Object(_) | Ty::Closure(_, _)) {
            return Ok(vec![]);
        }
        let key = format!("slot:{}", ty.name());
        let helper = if let Some(helper) = self.exit_array_functions.get(&key) {
            helper.clone()
        } else {
            let helper = format!("{}_slot_exit", self.fresh());
            let body = self.destroy(typed_mem(var("__slot", s), ty, s), ty, s)?;
            self.native_functions.push(c::Function {
                variadic: false,
                scalar: c::Scalar::Int,
                name: helper.clone(),
                span: s,
                params: vec![c::Parameter { name: "__slot".into(), span: s, scalar: c::Scalar::Int }],
                is_void: true,
                body: stmt(c::StmtKind::Block(body), s),
            });
            self.exit_array_functions.insert(key, helper.clone());
            helper
        };
        Ok(vec![stmt(
            c::StmtKind::Expr(call(
                &self.exit_register,
                vec![
                    static_address(offset, s),
                    e(c::ExprKind::FunctionAddress(helper), s),
                ],
                s,
            )),
            s,
        )])
    }
    pub(super) fn persistent_reference(
        &mut self,
        value: c::Expr,
        ty: &Ty,
        s: Span,
    ) -> Lower<c::Expr> {
        let Ty::Ref(inner, _) = ty else {
            return Ok(value);
        };
        if matches!(inner.unqualified(), Ty::Object(_) | Ty::Array(_, _)) {
            return Ok(value);
        }
        fn temporary_address(value: &c::Expr) -> Option<&str> {
            match &value.kind {
                c::ExprKind::Sequence(values) => values.last().and_then(temporary_address),
                c::ExprKind::Address(value) => match &value.kind {
                    c::ExprKind::Var(name) => Some(name),
                    _ => None,
                },
                _ => None,
            }
        }
        if !temporary_address(&value).is_some_and(|name| {
            self.temporaries
                .iter()
                .any(|(temporary, _)| name == temporary)
        }) {
            return Ok(value);
        }
        let offset = self.reserve_static(inner, 0)?.offset;
        Ok(e(
            c::ExprKind::Sequence(vec![
                assign(
                    typed_mem(static_address(offset, s), inner, s),
                    typed_mem(value, inner, s),
                    s,
                )?,
                static_address(offset, s),
            ]),
            s,
        ))
    }
}
