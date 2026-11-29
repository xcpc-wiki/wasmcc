use super::*;

impl Lowerer {
    pub(super) fn infer_return(&mut self, f: &cpp::Function, owner: Option<String>) -> Lower<Ty> {
        #[cfg(feature = "lsp")]
        if self.source_span(f, owner.as_deref()).is_some()
            && self
                .type_queries
                .as_ref()
                .is_some_and(|queries| queries.recovered_body(f.body.span))
        {
            return self.fail(cpp_message!(IncompleteBodyReturnType));
        }
        if let Some(t) = self.inferred.get(&f.name) {
            return Ok(t.clone());
        }
        if self.resolving.contains(&f.name) {
            return self.fail(cpp_message!(RecursiveReturnType));
        }
        if f.result.unqualified_name() == "auto" && matches!(f.body.kind, cpp::StmtKind::Empty) {
            return self.fail(cpp_message!(AutoReturnDefinition));
        }
        let saved = (
            self.vars.clone(),
            self.storage.clone(),
            self.owner.clone(),
            self.namespace.clone(),
            self.usings.clone(),
            self.definition_span,
            self.result.clone(),
            self.deducing_return,
            self.temporaries.clone(),
            self.span,
            self.lifetimes.clone(),
            self.loop_scopes.clone(),
            self.owned_temporaries.clone(),
            self.variadic_last.clone(),
        );
        self.resolving.push(f.name.clone());
        let lowered = self.function(f, owner);
        let result = self.result.clone();
        let failure_span = self.span;
        (
            self.vars,
            self.storage,
            self.owner,
            self.namespace,
            self.usings,
            self.definition_span,
            self.result,
            self.deducing_return,
            self.temporaries,
            self.span,
            self.lifetimes,
            self.loop_scopes,
            self.owned_temporaries,
            self.variadic_last,
        ) = saved;
        self.resolving.pop();
        if lowered.is_err() {
            self.span = failure_span;
        }
        lowered?;
        self.inferred.insert(f.name.clone(), result.clone());
        Ok(result)
    }
    pub(super) fn function(
        &mut self,
        f: &cpp::Function,
        owner: Option<String>,
    ) -> Lower<c::Function> {
        self.span = f.span;
        if f.variadic && f.params.is_empty() {
            return self.fail(cpp_message!(VariadicNamedParam));
        }
        self.variadic_last = if f.variadic {
            f.params.last().map(|p| (p.names[0].clone(), p.span))
        } else {
            None
        };
        self.vars = vec![HashMap::new()];
        self.storage = vec![ScopeStorage::default()];
        self.usings = vec![f.usings.clone()];
        self.temporaries.clear();
        self.owned_temporaries.clear();
        self.lifetimes = vec![vec![]];
        self.loop_scopes.clear();
        self.owner = owner;
        self.definition_span = self.source_span(f, self.owner.as_deref());
        self.namespace = self
            .generated_namespaces
            .get(self.owner.as_deref().unwrap_or(&f.name))
            .cloned()
            .unwrap_or_else(|| {
                qualified_scope(self.owner.as_deref().unwrap_or(&f.name))
                    .unwrap_or("")
                    .into()
            });
        self.result = self.declared(&f.result)?;
        if f.name == "main"
            && (self.result != Ty::Int || !f.params.is_empty() || f.variadic)
        {
            return self.fail(core_message!(ExpectedMain));
        }
        self.deducing_return = f.result.unqualified_name() == "auto";
        let mut params = Vec::with_capacity(f.params.len() + usize::from(self.owner.is_some() && !f.is_static));
        let mut prologue = vec![];
        if let Some(n) = &self.owner.clone().filter(|_| !f.is_static) {
            self.vars[0].insert("this".into(), Ty::Pointer(Box::new(Ty::Object(n.clone()))));
            params.push(c::Parameter { name: "this".into(), span: f.span, scalar: c::Scalar::Int });
        }
        for p in &f.params {
            if !p.dims.is_empty() {
                return Err(None);
            }
            let t = self.declared(&p.ty)?;
            let n = p.names[0].clone();
            self.vars[0].insert(n.clone(), t.clone());
            params.push(c::Parameter { name: n.clone(), span: p.span, scalar: t.scalar() });
            if matches!(t.unqualified(), Ty::Closure(_, _)) {
                self.lifetimes[0].push((var(&n, p.span), t.clone()));
            }
            if matches!(t.unqualified(), Ty::Object(_)) {
                self.lifetimes[0].push((var(&n, p.span), t));
            }
        }
        #[cfg(feature = "lsp")]
        if self.definition_span.is_some() {
            if let Some(queries) = &mut self.type_queries {
                queries.context(f.span);
            }
            for parameter in &f.params {
                self.record_declaration(parameter);
            }
        }
        let mut body = f.body.clone();
        if let Some(owner) = self.owner.clone() {
            let constructor = f.name.contains("::__constructor#");
            if matches!(body.kind, cpp::StmtKind::Defaulted)
                && (constructor && !f.params.is_empty() || f.name.contains("::operator=#"))
            {
                let layout = self.layout(&owner)?;
                let [parameter] = f.params.as_slice() else { return Err(None) };
                let source = self.lookup(&parameter.names[0])?;
                if !matches!(source.referent().unqualified(), Ty::Object(name) if name == &owner)
                    || constructor && !matches!(source, Ty::Ref(..))
                {
                    return self.fail(cpp_message!(UnexecutableDefinition));
                }
                prologue.extend(self.copy_members(&layout, &parameter.names[0], constructor, f.span)?);
                body.kind = if constructor {
                    cpp::StmtKind::Block(vec![])
                } else {
                    cpp::StmtKind::Return(Some(cpp::Expr {
                        span: f.span,
                        kind: cpp::ExprKind::Unary(
                            "*".into(),
                            Box::new(cpp::Expr {
                                span: f.span,
                                kind: cpp::ExprKind::Var("this".into()),
                            }),
                        ),
                    }))
                };
            } else if constructor {
                let layout = self.layout(&owner)?;
                if matches!(body.kind, cpp::StmtKind::Defaulted) {
                    body.kind = cpp::StmtKind::Block(vec![]);
                }
                let explicit = if let cpp::StmtKind::Block(items) = &f.body.kind {
                    items
                        .iter()
                        .filter_map(|s| {
                            if let cpp::StmtKind::Initialize(n, args) = &s.kind {
                                Some((n.clone(), args.clone()))
                            } else {
                                None
                            }
                        })
                        .map(|(name, args)| {
                            let name = if name != "__delegate" && !layout.fields.contains_key(&name)
                            {
                                let resolved = self.resolved_name(&name)?;
                                if self.known_class(&resolved) {
                                    self.ty(&resolved)?.name()
                                } else {
                                    name
                                }
                            } else {
                                name
                            };
                            Ok((name, args))
                        })
                        .collect::<Lower<HashMap<_, _>>>()?
                } else {
                    HashMap::new()
                };
                if let Some(name) = explicit.keys().find(|name| {
                    name.as_str() != "__delegate"
                        && layout.parent.as_deref() != Some(name.as_str())
                        && !layout.fields.contains_key(*name)
                }) {
                    return self.fail(cpp_message!(UndefinedInitializerTarget, name));
                }
                if let Some(args) = explicit.get("__delegate") {
                    let args = args
                        .iter()
                        .map(|x| self.expr(x))
                        .collect::<Lower<Vec<_>>>()?;
                    let value = self.construct_into(var("this", f.span), &owner, args, f.span)?;
                    let c::ExprKind::Call(target, _) = &value.kind else {
                        return Err(None);
                    };
                    self.delegations.insert(f.name.clone(), target.clone());
                    let mut current = target.clone();
                    for _ in 0..=self.delegations.len() {
                        if current == f.name {
                            return self.fail(cpp_message!(DelegationCycle));
                        }
                        let Some(next) = self.delegations.get(&current) else {
                            break;
                        };
                        current = next.clone();
                    }
                    prologue.push(stmt(c::StmtKind::Expr(value), f.span));
                    prologue.extend(self.temporary_cleanup(0, f.span)?);
                } else {
                    if let Some(parent) = &layout.parent {
                        let args = explicit.get(parent).map_or(&[][..], Vec::as_slice);
                        let args = args.iter().map(|x| self.expr(x)).collect::<Lower<Vec<_>>>()?;
                        let value = self.construct_into(var("this", f.span), parent, args, f.span)?;
                        prologue.push(stmt(c::StmtKind::Expr(value), f.span));
                        prologue.extend(self.temporary_cleanup(0, f.span)?);
                    }
                    for field in layout.own_fields() {
                        let args = explicit
                            .get(field)
                            .or_else(|| layout.defaults.get(field))
                            .cloned()
                            .unwrap_or_default();
                        prologue.push(self.statement(&cpp::Stmt {
                            span: f.span,
                            kind: cpp::StmtKind::Initialize(field.clone(), args),
                        })?);
                    }
                }
            }
        }
        if self.owner.is_some() && f.name.contains("::__constructor#") {
            if let cpp::StmtKind::Block(items) = &mut body.kind {
                // Initializer targets were resolved and emitted in the prologue.
                items.retain(|s| !matches!(s.kind, cpp::StmtKind::Initialize(..)));
            }
        }
        prologue.push(self.statement(&body)?);
        prologue.extend(self.cleanup(0, f.span)?);
        for (n, t) in self.temporaries.drain(..) {
            let mut d = decl(n, num(0, f.span), f.span);
            if let c::StmtKind::Declare(ds) = &mut d.kind {
                ds[0].scalar = t;
            }
            prologue.insert(0, d);
        }
        if self.result == Ty::Auto {
            self.result = Ty::Void;
        }
        if self.deducing_return {
            self.inferred.insert(f.name.clone(), self.result.clone());
        }
        #[cfg(feature = "lsp")]
        self.record_return(f);
        Ok(c::Function {
            variadic: f.variadic,
            scalar: self.result.scalar(),
            name: f.name.clone(),
            span: f.span,
            params,
            is_void: self.result == Ty::Void,
            body: stmt(c::StmtKind::Block(prologue), f.span),
        })
    }
    pub(super) fn function_value(
        &mut self,
        n: &str,
        expected: Option<&Ty>,
        s: Span,
    ) -> Lower<(c::Expr, Ty)> {
        let choices = self.overloads.get(n).ok_or(None)?;
        // Signature validation needs no clone of any function body.
        let signatures = choices
            .iter()
            .filter(|function| self.function_visible(function))
            .map(|function| {
                (
                    function.name.clone(),
                    function.variadic,
                    function
                        .params
                        .iter()
                        .map(|parameter| parameter.ty.clone())
                        .collect::<Vec<_>>(),
                    function.result.clone(),
                )
            })
            .collect::<Vec<_>>();
        let count = signatures.len();
        let mut found = None;
        for (name, variadic, parameters, result) in signatures {
            if variadic {
                if count == 1 {
                    return self.fail(cpp_message!(VariadicFunctionValue));
                }
                continue;
            }
            let params = parameters
                .iter()
                .map(|ty| self.declared(ty).map(Ty::into_unqualified))
                .collect::<Lower<Vec<_>>>()?;
            let ty = Ty::Function(params, Box::new(self.declared(&result)?));
            if expected.is_none() && count != 1 {
                return Ok((num(0, s), Ty::FunctionSet(n.into())));
            }
            if expected.is_none_or(|t| *t == ty) {
                if found.is_some() {
                    return self.fail(cpp_message!(AmbiguousFunctionAddress, n));
                }
                let address = self
                    .native_bindings
                    .get(&name)
                    .map_or(name.clone(), |declaration| {
                        declaration.runtime_name().into()
                    });
                found = Some((e(c::ExprKind::FunctionAddress(address), s), ty));
            }
        }
        found.ok_or(None)
    }
    pub(super) fn invoke(
        &mut self,
        f: cpp::Function,
        obj: Option<(c::Expr, String)>,
        args: Vec<(c::Expr, Ty)>,
        s: Span,
    ) -> Lower<(c::Expr, Ty)> {
        // Free specializations have an @template suffix; member specializations
        // append their arguments after the member ID or specialize the owner.
        let new_instance = !self.functions.contains_key(&f.name)
            && (f.name.contains("@template")
                || f.name.ends_with('>')
                || obj.as_ref().is_some_and(|(_, owner)| owner.contains('<')));
        self.instantiate_at_depth(new_instance, |lowerer| lowerer.invoke_inner(f, obj, args, s))
    }

    fn invoke_inner(
        &mut self,
        f: cpp::Function,
        obj: Option<(c::Expr, String)>,
        mut args: Vec<(c::Expr, Ty)>,
        s: Span,
    ) -> Lower<(c::Expr, Ty)> {
        #[cfg(feature = "lsp")]
        if let Some(queries) = self.type_queries.as_mut() {
            queries.selected_operator(&f);
        }
        if let Some(declaration) = self.native_bindings.get(&f.name).copied() {
            return self.library_call(declaration, args, s);
        }
        if matches!(f.body.kind, cpp::StmtKind::Empty) {
            #[cfg(feature = "lsp")]
            if let Some(queries) = &self.type_queries {
                let unwrap_reference = obj.is_some() || queries.querying_operators();
                let result = self.declared(&f.result)?;
                let result = if unwrap_reference {
                    match result {
                        Ty::Ref(inner, _) => *inner,
                        result => result,
                    }
                } else {
                    result
                };
                return Ok((num(0, s), result));
            }
            return self.fail(cpp_message!(MissingCallableDefinition, f.name));
        }
        if matches!(f.body.kind, cpp::StmtKind::Deleted) {
            return self.fail(cpp_message!(DeletedFunctionCall, f.name));
        }
        if !f.variadic && args.len() > f.params.len() {
            return Err(None);
        }
        if args.len() < f.params.len() {
            let scope = self
                .generated_namespaces
                .get(
                    obj.as_ref()
                        .map_or(f.name.as_str(), |(_, owner)| owner.as_str()),
                )
                .cloned()
                .unwrap_or_else(|| {
                    qualified_scope(
                        obj.as_ref()
                            .map_or(f.name.as_str(), |(_, owner)| owner.as_str()),
                    )
                    .unwrap_or("")
                    .into()
                });
            let source_span = self.source_span(&f, obj.as_ref().map(|(_, owner)| owner.as_str()));
            let saved = (
                std::mem::replace(&mut self.namespace, scope),
                std::mem::replace(&mut self.usings, vec![f.usings.clone()]),
                std::mem::replace(&mut self.definition_span, source_span),
                self.owner.take(),
                std::mem::replace(&mut self.vars, vec![HashMap::new()]),
                std::mem::replace(&mut self.storage, vec![ScopeStorage::default()]),
            );
            let defaults = f
                .params
                .iter()
                .skip(args.len())
                .map(|parameter| {
                    if parameter.init.len() != 1 {
                        return Err(None);
                    }
                    self.expr(&parameter.init[0])
                })
                .collect::<Lower<Vec<_>>>();
            (
                self.namespace,
                self.usings,
                self.definition_span,
                self.owner,
                self.vars,
                self.storage,
            ) = saved;
            args.extend(defaults?);
        }
        let (receiver, owner) = obj.unzip();
        let mut lowered =
            Vec::with_capacity(args.len() + usize::from(!f.is_static && receiver.is_some()));
        let static_receiver = if f.is_static {
            receiver
        } else {
            lowered.extend(receiver);
            None
        };
        for (index, arg) in args.into_iter().enumerate() {
            lowered.push(if let Some(p) = f.params.get(index) {
                let t = self.declared(&p.ty)?;
                self.argument(arg, &t, s)?
            } else {
                self.variadic_argument(arg, s)?
            });
        }
        let result = if f.result.unqualified_name() == "auto" {
            self.infer_return(&f, owner.clone())?
        } else {
            self.declared(&f.result)?
        };
        if !self.functions.contains_key(&f.name) {
            self.functions.insert(f.name.clone(), f.clone());
            self.pending.push((f.clone(), owner, self.template_depth));
        }
        let mut x = call(&f.name, lowered, s);
        if let Some(receiver) = static_receiver {
            // A static call through an expression evaluates the receiver
            // without reading its value (including calls through a pointer).
            let discarded = match receiver.kind {
                c::ExprKind::Number(_) | c::ExprKind::StaticAddress(_) | c::ExprKind::Var(_) => None,
                c::ExprKind::TypedMemory(_, address) => Some(*address),
                _ => Some(receiver),
            };
            if let Some(discarded) = discarded {
                x = e(c::ExprKind::Sequence(vec![discarded, x]), s);
            }
        }
        self.call_result(x, result, s)
    }

    pub(super) fn call_result(&mut self, value: c::Expr, result: Ty, s: Span) -> Lower<(c::Expr, Ty)> {
        if let Ty::Ref(inner, kind) = result {
            return Ok(reference_result(value, *inner, kind, s));
        }
        let value = if matches!(result.unqualified(), Ty::Object(_) | Ty::Closure(_, _)) {
            self.own(value, &result, s)?
        } else {
            value
        };
        Ok((value, result))
    }
}
