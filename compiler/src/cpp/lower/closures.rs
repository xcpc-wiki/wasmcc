use super::*;

impl Lowerer {
    pub(super) fn callable(
        &mut self,
        value: (c::Expr, Ty),
        args: Vec<(c::Expr, Ty)>,
        s: Span,
    ) -> Lower<(c::Expr, Ty)> {
        let (callee, ty) = value;
        match ty.into_unqualified() {
            Ty::Closure(params, result) => {
                if params.len() != args.len() {
                    return Err(None);
                }
                let saved = self.fresh();
                self.temporaries.push((saved.clone(), c::Scalar::Int));
                let mut values = vec![mem(bin("+", var(&saved, s), num(12, s), s), s)];
                values.extend(
                    args.into_iter()
                        .zip(&params)
                        .map(|(a, t)| self.argument(a, t, s))
                        .collect::<Lower<Vec<_>>>()?,
                );
                let mut types = vec![c::Scalar::Int];
                types.extend(params.iter().map(Ty::scalar));
                let invoke = e(
                    c::ExprKind::IndirectCall(
                        Box::new(mem(var(&saved, s), s)),
                        values,
                        types,
                        result.scalar(),
                        *result == Ty::Void,
                    ),
                    s,
                );
                let expression = e(
                    c::ExprKind::Sequence(vec![
                        assign(var(&saved, s), callee, s)?,
                        bin(
                            "&&",
                            bin("==", var(&saved, s), num(0, s), s),
                            call("__builtin_trap", vec![], s),
                            s,
                        ),
                        invoke,
                    ]),
                    s,
                );
                self.call_result(expression, *result, s)
            }
            Ty::Object(name) => self.method(callee, &name, "operator()", args, s),
            Ty::Function(params, result) => {
                if params.len() != args.len() {
                    return Err(None);
                }
                let values = args
                    .into_iter()
                    .zip(&params)
                    .map(|(a, t)| self.argument(a, t, s))
                    .collect::<Lower<Vec<_>>>()?;
                let call = e(
                    c::ExprKind::IndirectCall(
                        Box::new(callee),
                        values,
                        params.iter().map(Ty::scalar).collect(),
                        result.scalar(),
                        *result == Ty::Void,
                    ),
                    s,
                );
                self.call_result(call, *result, s)
            }
            _ => Err(None),
        }
    }
    pub(super) fn closure_value(
        &mut self,
        value: c::Expr,
        name: &str,
        signature: &Ty,
        s: Span,
    ) -> Lower<c::Expr> {
        let Ty::Closure(parameters, result) = signature else {
            return Err(None);
        };
        let key = (name.to_string(), signature.name());
        let (invoke_name, copy_name, destroy_name) =
            if let Some(names) = self.closure_wrappers.get(&key) {
                names.clone()
            } else {
                let prefix = self.fresh();
                let invoke_name = format!("{prefix}_invoke");
                let copy_name = format!("{prefix}_copy");
                let destroy_name = format!("{prefix}_destroy");
                let declaration = |name: String, ty: &Ty| cpp::Decl {
                    names: vec![name],
                    ty: cpp::Type::new(ty.name()),
                    dims: vec![],
                    init: vec![],
                    list: false,
                    span: s,
                };
                let environment = declaration(
                    "__environment".into(),
                    &Ty::reference(Ty::Object(name.into()), cpp::ReferenceKind::Lvalue),
                );
                let mut params = vec![environment.clone()];
                params.extend(
                    parameters
                        .iter()
                        .enumerate()
                        .map(|(i, ty)| declaration(format!("__argument{i}"), ty)),
                );
                let arguments = parameters
                    .iter()
                    .enumerate()
                    .map(|(i, _)| cpp::Expr {
                        span: s,
                        kind: cpp::ExprKind::Var(format!("__argument{i}")),
                    })
                    .collect();
                let call = cpp::Expr {
                    span: s,
                    kind: cpp::ExprKind::Call(
                        Box::new(cpp::Expr {
                            span: s,
                            kind: cpp::ExprKind::Var("__environment".into()),
                        }),
                        arguments,
                    ),
                };
                let body = if **result == Ty::Void {
                    cpp::StmtKind::Expr(call)
                } else {
                    cpp::StmtKind::Return(Some(call))
                };
                self.definition_sources.insert(invoke_name.clone(), false);
                self.definition_sources.insert(copy_name.clone(), false);
                self.pending.push((
                    cpp::Function {
                        usings: vec![],
                        variadic: false,
                        is_static: false,
                        generics: vec![],
                        defaults: vec![],
                        name: invoke_name.clone(),
                        params,
                        result: cpp::Type::new(result.name()),
                        body: cpp::Stmt {
                            span: s,
                            kind: cpp::StmtKind::Block(vec![cpp::Stmt {
                                span: s,
                                kind: body,
                            }]),
                        },
                        span: s,
                    },
                    None,
                    self.template_depth,
                ));
                self.pending.push((
                    cpp::Function {
                        usings: vec![],
                        variadic: false,
                        is_static: false,
                        generics: vec![],
                        defaults: vec![],
                        name: copy_name.clone(),
                        params: vec![environment],
                        result: cpp::Type::new(name),
                        body: cpp::Stmt {
                            span: s,
                            kind: cpp::StmtKind::Return(Some(cpp::Expr {
                                span: s,
                                kind: cpp::ExprKind::Var("__environment".into()),
                            })),
                        },
                        span: s,
                    },
                    None,
                    self.template_depth,
                ));
                let body = self.destroy(var("__environment", s), &Ty::Object(name.into()), s)?;
                self.native_functions.push(c::Function {
                    variadic: false,
                    scalar: c::Scalar::Int,
                    name: destroy_name.clone(),
                    span: s,
                    params: vec![c::Parameter { name: "__environment".into(), span: s, scalar: c::Scalar::Int }],
                    is_void: true,
                    body: stmt(c::StmtKind::Block(body), s),
                });
                let names = (invoke_name, copy_name, destroy_name);
                self.closure_wrappers.insert(key, names.clone());
                names
            };
        let environment = self.construct(name, vec![(value, Ty::Object(name.into()))], s)?;
        let record = self.fresh();
        self.temporaries.push((record.clone(), c::Scalar::Int));
        let mut sequence = vec![assign(
            var(&record, s),
            call("__builtin_allocate", vec![num(16, s)], s),
            s,
        )?];
        for (offset, value) in [
            (0, e(c::ExprKind::FunctionAddress(invoke_name), s)),
            (4, e(c::ExprKind::FunctionAddress(copy_name), s)),
            (8, e(c::ExprKind::FunctionAddress(destroy_name), s)),
            (12, environment),
        ] {
            sequence.push(assign(
                mem(bin("+", var(&record, s), num(offset, s), s), s),
                value,
                s,
            )?);
        }
        sequence.push(var(&record, s));
        Ok(e(c::ExprKind::Sequence(sequence), s))
    }
    pub(super) fn function_pointer_closure(
        &mut self,
        value: c::Expr,
        signature: &Ty,
        s: Span,
    ) -> Lower<c::Expr> {
        let Ty::Closure(params, result) = signature else {
            return Err(None);
        };
        let key = ("__function_pointer".into(), signature.name());
        let (invoke_name, copy_name, destroy_name) =
            if let Some(names) = self.closure_wrappers.get(&key) {
                names.clone()
            } else {
                let invoke_name = format!("{}_invoke", self.fresh());
                let copy_name = format!("{}_copy", self.fresh());
                let destroy_name = format!("{}_destroy", self.fresh());
                let arguments = (0..params.len())
                    .map(|i| format!("__argument{i}"))
                    .collect::<Vec<_>>();
                let invocation = e(
                    c::ExprKind::IndirectCall(
                        Box::new(mem(var("__environment", s), s)),
                        arguments.iter().map(|name| var(name, s)).collect(),
                        params.iter().map(Ty::scalar).collect(),
                        result.scalar(),
                        **result == Ty::Void,
                    ),
                    s,
                );
                let body = if **result == Ty::Void {
                    c::StmtKind::Expr(invocation)
                } else {
                    c::StmtKind::Return(Some(invocation))
                };
                self.native_functions.push(c::Function {
                    variadic: false,
                    scalar: result.scalar(),
                    name: invoke_name.clone(),
                    span: s,
                    params: std::iter::once(c::Parameter { name: "__environment".into(), span: s, scalar: c::Scalar::Int })
                        .chain(arguments.into_iter().zip(params).map(|(name, ty)| c::Parameter {
                            name, span: s, scalar: ty.scalar(),
                        }))
                        .collect(),
                    is_void: **result == Ty::Void,
                    body: stmt(body, s),
                });
                self.native_functions.push(c::Function {
                    variadic: false,
                    scalar: c::Scalar::Int,
                    name: copy_name.clone(),
                    span: s,
                    params: vec![c::Parameter { name: "__environment".into(), span: s, scalar: c::Scalar::Int }],
                    is_void: false,
                    body: stmt(
                        c::StmtKind::Block(vec![
                            decl(
                                "__copy".into(),
                                call("__builtin_allocate", vec![num(4, s)], s),
                                s,
                            ),
                            stmt(
                                c::StmtKind::Expr(assign(
                                    mem(var("__copy", s), s),
                                    mem(var("__environment", s), s),
                                    s,
                                )?),
                                s,
                            ),
                            stmt(c::StmtKind::Return(Some(var("__copy", s))), s),
                        ]),
                        s,
                    ),
                });
                self.native_functions.push(c::Function {
                    variadic: false,
                    scalar: c::Scalar::Int,
                    name: destroy_name.clone(),
                    span: s,
                    params: vec![c::Parameter { name: "__environment".into(), span: s, scalar: c::Scalar::Int }],
                    is_void: true,
                    body: stmt(
                        c::StmtKind::Expr(call(
                            "__builtin_deallocate",
                            vec![var("__environment", s)],
                            s,
                        )),
                        s,
                    ),
                });
                let names = (invoke_name, copy_name, destroy_name);
                self.closure_wrappers.insert(key, names.clone());
                names
            };
        let pointer = self.fresh();
        let record = self.fresh();
        let environment = self.fresh();
        for name in [&pointer, &record, &environment] {
            self.temporaries.push((name.clone(), c::Scalar::Int));
        }
        let mut initialized = vec![
            assign(
                var(&environment, s),
                call("__builtin_allocate", vec![num(4, s)], s),
                s,
            )?,
            assign(mem(var(&environment, s), s), var(&pointer, s), s)?,
            assign(
                var(&record, s),
                call("__builtin_allocate", vec![num(16, s)], s),
                s,
            )?,
        ];
        for (offset, value) in [
            (0, e(c::ExprKind::FunctionAddress(invoke_name), s)),
            (4, e(c::ExprKind::FunctionAddress(copy_name), s)),
            (8, e(c::ExprKind::FunctionAddress(destroy_name), s)),
            (12, var(&environment, s)),
        ] {
            initialized.push(assign(
                mem(bin("+", var(&record, s), num(offset, s), s), s),
                value,
                s,
            )?);
        }
        initialized.push(var(&record, s));
        Ok(e(
            c::ExprKind::Sequence(vec![
                assign(var(&pointer, s), value, s)?,
                e(
                    c::ExprKind::TypedConditional(
                        Some(c::Scalar::Int),
                        Box::new(var(&pointer, s)),
                        Box::new(e(c::ExprKind::Sequence(initialized), s)),
                        Box::new(num(0, s)),
                    ),
                    s,
                ),
            ]),
            s,
        ))
    }
    pub(super) fn closure_compatible(&mut self, actual: &Ty, expected: &Ty) -> Lower<bool> {
        let Ty::Closure(params, result) = expected.value() else {
            return Ok(false);
        };
        Ok(match actual.value() {
            Ty::Null | Ty::FunctionSet(_) => true,
            Ty::Closure(actual_params, actual_result)
            | Ty::Function(actual_params, actual_result) => {
                actual_params == params && actual_result == result
            }
            Ty::Object(name) => self.layout(&name)?.methods.contains_key("operator()"),
            _ => false,
        })
    }
    pub(super) fn copy_closure(&mut self, value: c::Expr, s: Span) -> Lower<c::Expr> {
        let source = self.fresh();
        let destination = self.fresh();
        self.temporaries.push((source.clone(), c::Scalar::Int));
        self.temporaries.push((destination.clone(), c::Scalar::Int));
        let environment = e(
            c::ExprKind::IndirectCall(
                Box::new(mem(bin("+", var(&source, s), num(4, s), s), s)),
                vec![mem(bin("+", var(&source, s), num(12, s), s), s)],
                vec![c::Scalar::Int],
                c::Scalar::Int,
                false,
            ),
            s,
        );
        let mut copy = vec![assign(
            var(&destination, s),
            call("__builtin_allocate", vec![num(16, s)], s),
            s,
        )?];
        for offset in [0, 4, 8] {
            copy.push(assign(
                mem(bin("+", var(&destination, s), num(offset, s), s), s),
                mem(bin("+", var(&source, s), num(offset, s), s), s),
                s,
            )?);
        }
        copy.push(assign(
            mem(bin("+", var(&destination, s), num(12, s), s), s),
            environment,
            s,
        )?);
        copy.push(var(&destination, s));
        Ok(e(
            c::ExprKind::Sequence(vec![
                assign(var(&source, s), value, s)?,
                e(
                    c::ExprKind::TypedConditional(
                        Some(c::Scalar::Int),
                        Box::new(var(&source, s)),
                        Box::new(e(c::ExprKind::Sequence(copy), s)),
                        Box::new(num(0, s)),
                    ),
                    s,
                ),
            ]),
            s,
        ))
    }
}
