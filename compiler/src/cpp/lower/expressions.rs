use super::*;

impl Lowerer {
    pub(super) fn expr(&mut self, x: &cpp::Expr) -> Lower<(c::Expr, Ty)> {
        #[cfg(feature = "lsp")]
        if self.type_queries.is_some() {
            let source_call =
                self.definition_span.is_some() && matches!(x.kind, cpp::ExprKind::Call(_, _));
            let operator_query = self.type_queries.as_ref().unwrap().querying_operators();
            if operator_query { self.type_queries.as_mut().unwrap().begin_expression(x); }
            let result = self.expr_inner(x);
            if operator_query {
                self.type_queries.as_mut().unwrap().end_expression(
                    result.as_ref().ok().and_then(|(_, ty)| queries::operator_type_name(ty)),
                );
            }
            if source_call {
                self.type_queries.as_mut().unwrap().called(
                    x,
                    result
                        .as_ref()
                        .ok()
                        .and_then(|(_, ty)| queries::type_name(ty)),
                );
            }
            if let cpp::ExprKind::Index(_, operand) = &x.kind
                && let Some(ty) = result.as_ref().ok().and_then(|(_, ty)| queries::type_name(ty))
            {
                self.type_queries.as_mut().unwrap().indexed(x.span, operand.span, ty);
            }
            return result;
        }
        self.expr_inner(x)
    }

    pub(super) fn sizeof(&mut self, expr: &cpp::Expr) -> Lower<i32> {
        let ty = match &expr.kind {
            cpp::ExprKind::SizeOfType(ty) => {
                let ty = self.declared(ty)?;
                #[cfg(feature = "lsp")]
                if let Some(queries) = self.type_queries.as_mut().filter(|queries| queries.querying_operators()) {
                    queries.type_operand(queries::operator_type_name(&ty));
                }
                ty
            }
            cpp::ExprKind::SizeOf(operand) => {
                if let cpp::ExprKind::Literal(text, kind) = &operand.kind && kind == "string" {
                    let size = text.len() + 1;
                    #[cfg(feature = "lsp")]
                    if let Some(queries) = self.type_queries.as_mut().filter(|queries| queries.querying_operators()) {
                        queries.type_operand(Some(format!("const char[{size}]")));
                    }
                    return i32::try_from(size).map_err(|_| None);
                }
                self.unevaluated_type(operand)?
            }
            _ => unreachable!(),
        };
        self.byte_size(&ty)
    }

    pub(super) fn unevaluated_type(&mut self, expr: &cpp::Expr) -> Lower<Ty> {
        let temporaries = self.temporaries.len();
        let owned = self.owned_temporaries.len();
        let result = self.expr(expr).map(|(_, ty)| ty);
        self.temporaries.truncate(temporaries);
        self.owned_temporaries.truncate(owned);
        result
    }

    fn expr_inner(&mut self, x: &cpp::Expr) -> Lower<(c::Expr, Ty)> {
        let s = x.span;
        self.span = s;
        Ok(match &x.kind {
            cpp::ExprKind::VaArg(ap, ty) => self.va_arg(ap, ty, s)?,
            cpp::ExprKind::Construct(name, args) => {
                let args = args
                    .iter()
                    .map(|a| self.expr(a))
                    .collect::<Lower<Vec<_>>>()?;
                let ty = self.ty(name)?;
                let value = if let Ty::Object(n) = &ty {
                    self.construct_list(n, args, s)?
                } else if args.len() == 1 {
                    self.coerce(args.into_iter().next().unwrap(), &ty, s)?
                } else if args.is_empty() {
                    cast(num(0, s), ty.scalar(), s)
                } else {
                    return Err(None);
                };
                let value = if matches!(ty, Ty::Object(_) | Ty::Closure(_, _)) {
                    self.own(value, &ty, s)?
                } else {
                    value
                };
                (value, ty)
            }
            cpp::ExprKind::Lambda(_, _, _) => return self.lambda(x, None),
            cpp::ExprKind::Init(args) => {
                let values = args
                    .iter()
                    .map(|a| self.expr(a))
                    .collect::<Lower<Vec<_>>>()?;
                let (expressions, types) = values.into_iter().unzip();
                (e(c::ExprKind::Sequence(expressions), s), Ty::Init(types))
            }
            cpp::ExprKind::SizeOfType(_) | cpp::ExprKind::SizeOf(_) => {
                (num(self.sizeof(x)?, s), Ty::Scalar(c::Scalar::UInt))
            }
            cpp::ExprKind::Conditional(condition, yes, no) => {
                self.conditional_expr(condition, yes, no, s)?
            }
            cpp::ExprKind::Literal(v, t) if t == "string" => (
                e(c::ExprKind::Text(v.clone()), s),
                Ty::Pointer(Box::new(Ty::Scalar(c::Scalar::Char).qualified())),
            ),
            cpp::ExprKind::Literal(n, t) => {
                if t == "nullptr" {
                    return Ok((num(0, s), Ty::Null));
                }
                let ty = self.ty(t)?;
                let value = match super::super::number_value(n, t).map_err(|()| None)? {
                    super::super::NumberValue::Float(value) => {
                        return Ok((e(if ty.scalar() == c::Scalar::Float {
                            c::ExprKind::Float32(value as f32)
                        } else {
                            c::ExprKind::Float(value)
                        }, s), ty));
                    }
                    super::super::NumberValue::Integer(value) => {
                        if ty.scalar().wasm() == 0x7e {
                            e(c::ExprKind::Long(value as i64), s)
                        } else {
                            num(value as i32, s)
                        }
                    }
                };
                (cast(value, ty.scalar(), s), ty)
            }
            cpp::ExprKind::Var(n) => {
                let qualified = n.starts_with("::") || qualified_scope(n).is_some();
                let local = !qualified && self.lookup(n).is_ok();
                if self.lookup(n).is_err() && qualified_scope(n).is_none() {
                    if let Some(owner) = self.owner.clone() {
                        if self.layout(&owner)?.fields.contains_key(n) {
                            return self.member(var("this", s), Ty::Object(owner), n, s);
                        }
                    }
                }
                let resolved = if local {
                    n.clone()
                } else {
                    self.resolved_name(n)?
                };
                let n = &resolved;
                if !local && !self.name_visible(n) {
                    return self.fail(cpp_message!(UndefinedName, n));
                }
                let bound_name = qualified_scope(n).and_then(|owner| {
                    if let Some(Ty::Object(class)) = self.bound_types.get(owner).map(Ty::unqualified) {
                        Some(format!("{class}::{}", &n[owner.len() + 2..]))
                    } else {
                        None
                    }
                });
                let n = bound_name.as_ref().unwrap_or(n);
                let static_init = if local {
                    None
                } else {
                    self.static_global(n, s)?
                };
                if local {
                    let t = self.lookup(n)?;
                    let scope = self.vars.iter().rposition(|v| v.contains_key(n)).unwrap();
                    let local = self.storage[scope].get(n).map_or_else(
                        || var(n, s),
                        |offset| typed_mem(static_address(*offset, s), &t, s),
                    );
                    if let Ty::Ref(inner, _) = t {
                        // Naming a reference always supplies an lvalue, even for T&&.
                        reference_result(local, *inner, cpp::ReferenceKind::Lvalue, s)
                    } else if matches!(t, Ty::Array(_, _)) {
                        let value = if let Some(offset) = self.storage[scope].get(n) {
                            static_address(*offset, s)
                        } else {
                            e(c::ExprKind::Address(Box::new(var(n, s))), s)
                        };
                        (value, t)
                    } else {
                        (local, t)
                    }
                } else if let Some((slot, t)) = self.globals.get(n).cloned() {
                    let address = static_address(slot.map_or(0, |slot| slot.offset), s);
                    let location = if let Some(init) = static_init {
                        e(c::ExprKind::Sequence(vec![init, address]), s)
                    } else {
                        address
                    };
                    if matches!(t, Ty::Array(_, _)) {
                        (location, t)
                    } else if let Ty::Ref(inner, _) = t {
                        reference_result(mem(location, s), *inner, cpp::ReferenceKind::Lvalue, s)
                    } else {
                        (typed_mem(location, &t, s), t)
                    }
                } else if self.overloads.contains_key(n) {
                    self.function_value(n, None, s)?
                } else if let Some(owner) = self.owner.clone() {
                    self.member(var("this", s), Ty::Object(owner), n, s)?
                } else {
                    return self.fail(cpp_message!(UndefinedVariable, n));
                }
            }
            cpp::ExprKind::Member(a, n) => {
                let (a, t) = self.expr(a)?;
                self.member(a, t, n, s)?
            }
            cpp::ExprKind::Index(a, b) => {
                let (a, t) = self.expr(a)?;
                let (b, bt) = self.expr(b)?;
                let xvalue = matches!(t, Ty::Xvalue(_));
                match t.into_unqualified() {
                    Ty::Array(inner, dims) => {
                        if !bt.numeric() || bt.scalar().is_float() {
                            return Err(None);
                        }
                        let stride = self.byte_size(&inner)?
                            * dims.iter().skip(1).product::<usize>() as i32;
                        let ptr = c::indexed_address(Box::new(a), Box::new(b), stride, s);
                        if dims.len() == 1 {
                            let item = StoragePlace::Inline.value_at(ptr, &inner, s);
                            (item, if xvalue { inner.xvalue() } else { *inner })
                        } else {
                            let item = Ty::Array(inner, dims[1..].to_vec());
                            (ptr, if xvalue { item.xvalue() } else { item })
                        }
                    }
                    Ty::Pointer(inner)
                        if !matches!(inner.unqualified(), Ty::Void) && bt.numeric() && !bt.scalar().is_float() =>
                    {
                        let stride = self.byte_size(&inner)?;
                        let ptr = c::indexed_address(Box::new(a), Box::new(b), stride, s);
                        (StoragePlace::Inline.value_at(ptr, &inner, s), *inner)
                    }
                    Ty::Object(n) => self.method(a, &n, "operator[]", vec![(b, bt)], s)?,
                    _ => return Err(None),
                }
            }
            cpp::ExprKind::Cast(cast_kind, t, a) => {
                let (a, at) = self.expr(a)?;
                let t = self.declared(t)?;
                if let Ty::Ref(inner, kind) = &t {
                    // An explicit cast to a reference-compatible T&& can turn an
                    // lvalue into an xvalue without copying the referred-to object.
                    let pointer = if *kind == cpp::ReferenceKind::Rvalue
                        && self.argument_is_lvalue(&a, &at)
                        && matches!(
                            self.reference_binding(&at, inner, *kind, false)?,
                            Some(conversions::ReferenceBinding::Direct { .. })
                        )
                    {
                        self.reference_address(a, inner, s)?
                    } else {
                        self.coerce((a, at), &t, s)?
                    };
                    let Ty::Ref(inner, kind) = t else { unreachable!() };
                    return Ok(reference_result(pointer, *inner, kind, s));
                }
                let t = t.into_unqualified();
                if t == Ty::Void {
                    return Ok((e(c::ExprKind::Discard(Box::new(a)), s), Ty::Void));
                }
                if at.value() == Ty::VaList || t.value() == Ty::VaList {
                    return self.fail(cpp_message!(VaListCast));
                }
                if *cast_kind == cpp::CastKind::Static {
                    if let Ty::Pointer(target) = &t {
                        if let Ty::Pointer(source) = at.unqualified() {
                            if !source.is_const() || target.is_const() {
                                let downcast = match (source.unqualified(), target.unqualified()) {
                                    (Ty::Void, _) => true,
                                    (Ty::Object(base), Ty::Object(derived)) => self.derives(derived, base)?,
                                    _ => false,
                                };
                                if downcast {
                                    return Ok((a, t));
                                }
                            }
                        }
                        let conversion = self.coerce((a, at), &t, s)?;
                        return Ok((conversion, t));
                    }
                    if matches!(at.unqualified(), Ty::Pointer(_) | Ty::Null) && t.numeric() {
                        if t.scalar() == c::Scalar::Bool {
                            return Ok((bin("!=", a, num(0, s), s), t));
                        }
                        return self.fail(cpp_message!(Conversion, at.name(), t.name()));
                    }
                }
                if at.wide() && t.wide() {
                    return Ok((self.coerce((a, at), &t, s)?, t));
                }
                if let Ty::Object(name) = at.unqualified() {
                    if split(name).0 == "__wide_integer" && t.numeric() {
                        return Ok((self.coerce((a, at), &t, s)?, t));
                    }
                    if !t.numeric() {
                        return Err(None);
                    }
                    let target = format!("operator {}", t.value().name());
                    return self.method(a, name, &target, vec![], s);
                }
                if let Ty::Object(name) = &t {
                    let value = self.construct(name, vec![(a, at)], s)?;
                    return Ok((self.own(value, &t, s)?, t));
                }
                if !(at.numeric() || matches!(at.unqualified(), Ty::Pointer(_)))
                    || !(t.numeric() || matches!(t, Ty::Pointer(_)))
                    || at.scalar().is_float() && matches!(t, Ty::Pointer(_))
                    || t.scalar().is_float() && matches!(at.unqualified(), Ty::Pointer(_))
                {
                    return Err(None);
                }
                (cast(a, t.scalar(), s), t)
            }
            cpp::ExprKind::Unary(op, a) => self.unary_expr(op, a, s)?,
            cpp::ExprKind::Binary(op, a, b) => self.binary_expr(op, a, b, s)?,
            cpp::ExprKind::Call(callee, args) => {
                if let cpp::ExprKind::Var(name) = &callee.kind {
                    if matches!(
                        name.as_str(),
                        "__builtin_va_start" | "__builtin_va_copy" | "__builtin_va_end"
                    ) {
                        return self.va_builtin(name, args, s);
                    }
                }
                let args = args
                    .iter()
                    .map(|a| self.expr(a))
                    .collect::<Lower<Vec<_>>>()?;
                match &callee.kind {
                    cpp::ExprKind::Var(n) => {
                        let resolved = self.resolved_name(n)?;
                        let member = self
                            .owner
                            .clone()
                            .map(|owner| {
                                self.layout(&owner).map(|layout| {
                                    layout.fields.contains_key(n)
                                        || layout.methods.contains_key(split(n).0)
                                })
                            })
                            .transpose()?
                            .unwrap_or(false);
                        if self.lookup(n).is_ok() || self.globals.contains_key(&resolved) && !member
                        {
                            let value = self.expr(callee)?;
                            self.callable(value, args, s)?
                        } else if let Some(owner) = self.owner.clone() {
                            let layout = self.layout(&owner)?;
                            if layout.fields.contains_key(n) {
                                let value = self.member(var("this", s), Ty::Object(owner), n, s)?;
                                self.callable(value, args, s)?
                            } else {
                                self.named_call(n, args, s, Some(callee.span))?
                            }
                        } else {
                            self.named_call(n, args, s, Some(callee.span))?
                        }
                    }
                    cpp::ExprKind::Member(a, n) => {
                        let (a, t) = self.expr(a)?;
                        let t = match t.unqualified() {
                            Ty::Pointer(inner) => inner.as_ref(),
                            t => t,
                        };
                        let Ty::Object(name) = t.unqualified() else { return Err(None) };
                        let layout = self.layout(name)?;
                        if layout.fields.contains_key(n) {
                            let value = self.member(a, t.clone(), n, s)?;
                            self.callable(value, args, s)?
                        } else if layout.methods.contains_key(split(n).0) {
                            self.method(a, name, n, args, s)?
                        } else {
                            self.span = s;
                            return self.fail(cpp_message!(MissingMemberFunction, name, n));
                        }
                    }
                    _ => {
                        let value = self.expr(callee)?;
                        self.callable(value, args, s)?
                    }
                }
            }
        })
    }
}
