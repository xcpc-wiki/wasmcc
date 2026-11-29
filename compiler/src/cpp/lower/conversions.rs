use super::*;

pub(super) enum ReferenceBinding {
    Direct { derived: bool },
    Temporary,
}

impl Lowerer {
    pub(super) fn derives(&mut self, actual: &str, expected: &str) -> Lower<bool> {
        if actual == expected {
            return Ok(true);
        }
        if !self.layouts.contains_key(actual) {
            self.layout(actual)?;
        }
        let mut current = actual;
        // Every base already has a layout; more hops would mean a cycle.
        for _ in 0..self.layouts.len() {
            let Some(parent) = self.layouts.get(current).ok_or(None)?.parent.as_deref() else {
                return Ok(false);
            };
            if parent == expected {
                return Ok(true);
            }
            current = parent;
        }
        Err(None)
    }
    pub(super) fn coerce(
        &mut self,
        (x, t): (c::Expr, Ty),
        expected: &Ty,
        s: Span,
    ) -> Lower<c::Expr> {
        if let Ty::Ref(inner, kind) = expected {
            let lvalue = self.argument_is_lvalue(&x, &t);
            return match self.reference_binding(&t, inner, *kind, lvalue)? {
                Some(ReferenceBinding::Direct { .. }) => self.reference_address(x, inner, s),
                Some(ReferenceBinding::Temporary) => {
                    let value = self.coerce((x, t), inner, s)?;
                    if matches!(inner.unqualified(), Ty::Closure(_, _)) {
                        let value = self.own(value, inner.unqualified(), s)?;
                        return self.reference_address(value, inner, s);
                    }
                    if matches!(inner.unqualified(), Ty::Object(_) | Ty::Array(_, _)) {
                        Ok(value)
                    } else {
                        self.materialize_reference(value, inner, s)
                    }
                }
                None => self.conversion_error(&t, expected, s),
            };
        }
        let source = t.unqualified();
        let expected = expected.unqualified();
        if matches!(source, Ty::Closure(_, _)) && *expected == Ty::Scalar(c::Scalar::Bool) {
            return Ok(bin("!=", x, num(0, s), s));
        }
        if let Ty::Closure(_, _) = expected {
            if *source == Ty::Null {
                return Ok(num(0, s));
            }
            if source == expected {
                return self.copy_closure(x, s);
            }
            if let Ty::FunctionSet(name) = source {
                let Ty::Closure(params, result) = expected else {
                    return Err(None);
                };
                let value = self
                    .function_value(name, Some(&Ty::Function(params.clone(), result.clone())), s)?
                    .0;
                return self.function_pointer_closure(value, expected, s);
            }
            if let Ty::Function(params, result) = source {
                if *expected == Ty::Closure(params.clone(), result.clone()) {
                    return self.function_pointer_closure(x, expected, s);
                }
            }
            if let Ty::Object(name) = source {
                if self.layout(name)?.methods.contains_key("operator()") {
                    return self.closure_value(x, name, expected, s);
                }
            }
        }
        if matches!(expected, Ty::Function(_, _) | Ty::Pointer(_))
            && (*source == Ty::Null || t.numeric() && library::zero_literal(&x))
        {
            return Ok(num(0, s));
        }
        if let Ty::Object(name) = source {
            if split(name).0 == "__wide_integer" && expected.numeric() {
                let conversion = match expected.scalar() {
                    c::Scalar::Bool => "operator bool",
                    c::Scalar::Float | c::Scalar::Double => "operator double",
                    _ => "operator long long",
                };
                let value = self.method(x, name, conversion, vec![], s)?.0;
                return Ok(cast(value, expected.scalar(), s));
            }
            if expected.numeric() {
                let conversion = format!("operator {}", expected.value().name());
                let methods = self.layout(name)?.methods;
                if methods.contains_key(&conversion) {
                    let value = self.method(x, name, &conversion, vec![], s)?;
                    return self.coerce(value, expected, s);
                }
                for (member, choices) in &methods {
                    if !member.starts_with("operator ") {
                        continue;
                    }
                    for original in choices {
                        let mut f = original.clone();
                        if f.generics.len() == 1 && member == &format!("operator {}", f.generics[0])
                        {
                            let bindings =
                                HashMap::from([(f.generics[0].clone(), expected.value().name())]);
                            self.instantiate(&mut f, &bindings)?;
                            f.generics.clear();
                            f.name = format!("{}<{}>", f.name, expected.value().name());
                            let value =
                                self.invoke(f, Some((x.clone(), name.clone())), vec![], s)?;
                            return self.coerce(value, expected, s);
                        }
                        if f.generics.is_empty() {
                            let result = self.declared(&f.result)?;
                            if result.numeric() {
                                let value =
                                    self.invoke(f, Some((x.clone(), name.clone())), vec![], s)?;
                                return self.coerce(value, expected, s);
                            }
                        }
                    }
                }
            }
        }
        if let Ty::FunctionSet(n) = source {
            return Ok(self.function_value(n, Some(expected), s)?.0);
        }
        if let (Ty::Init(types), Ty::Object(n)) = (source, expected) {
            let c::ExprKind::Sequence(values) = x.kind else {
                return Err(None);
            };
            let value =
                self.construct_list(n, values.into_iter().zip(types.clone()).collect(), s)?;
            return self.own(value, &Ty::Object(n.clone()), s);
        }
        if let (Ty::Object(actual), Ty::Object(expected)) = (source, expected) {
            if self.derives(actual, expected)? {
                return Ok(x);
            }
        }
        if let Ty::Pointer(target) = expected {
            if let Ty::Pointer(pointee) | Ty::Array(pointee, _) = source {
                if self.pointer_conversion(pointee, target)? {
                    return Ok(x);
                }
            }
        }
        if let Ty::Object(n) = expected {
            if source != expected
                && (t.numeric()
                    || t.wide() && expected.wide()
                    || t.is_char_pointer())
            {
                let value = self.construct(n, vec![(x, t)], s)?;
                return self.own(value, expected, s);
            }
        }
        if source == expected {
            Ok(x)
        } else if t.numeric() && expected.numeric() {
            Ok(cast(x, expected.scalar(), s))
        } else {
            self.conversion_error(&t, expected, s)
        }
    }

    pub(super) fn pointer_conversion(&mut self, source: &Ty, target: &Ty) -> Lower<bool> {
        if source.adds_const_to(target) {
            return Ok(true);
        }
        if source.is_const() && !target.is_const() {
            return Ok(false);
        }
        match (source.unqualified(), target.unqualified()) {
            (_, Ty::Void) => Ok(true),
            (Ty::Object(source), Ty::Object(target)) => self.derives(source, target),
            _ => Ok(false),
        }
    }

    pub(super) fn argument_is_lvalue(&self, value: &c::Expr, ty: &Ty) -> bool {
        if let Ty::Xvalue(_) = ty {
            return false;
        }
        match ty.unqualified() {
            Ty::Array(_, _) => true,
            Ty::Object(_) => !self.owned_prvalue(value),
            _ => is_lvalue(value),
        }
    }

    fn owned_prvalue(&self, value: &c::Expr) -> bool {
        match &value.kind {
            c::ExprKind::Var(name) => self.owned_temporaries.iter().rev().any(|(owned, _)| owned == name),
            c::ExprKind::Sequence(values) => values.last().is_some_and(|value| self.owned_prvalue(value)),
            c::ExprKind::TypedConditional(_, _, yes, no) => {
                self.owned_prvalue(yes) || self.owned_prvalue(no)
            }
            _ => false,
        }
    }

    pub(super) fn reference_binding(
        &mut self,
        actual: &Ty,
        referent: &Ty,
        kind: cpp::ReferenceKind,
        lvalue: bool,
    ) -> Lower<Option<ReferenceBinding>> {
        let source = actual.without_xvalue();
        let same = source.unqualified() == referent.unqualified();
        let compatible = source.adds_const_to(referent);
        let derived = if let (Ty::Object(source), Ty::Object(target)) =
            (source.unqualified(), referent.unqualified())
        {
            !same && self.derives(source, target)?
        } else {
            false
        };
        if same || compatible || derived {
            if source.is_const() && !referent.is_const() {
                return Ok(None);
            }
            return Ok(match kind {
                cpp::ReferenceKind::Lvalue if lvalue || referent.is_const() => {
                    Some(ReferenceBinding::Direct { derived })
                }
                cpp::ReferenceKind::Rvalue if !lvalue => Some(ReferenceBinding::Direct { derived }),
                _ => None,
            });
        }
        Ok(match kind {
            cpp::ReferenceKind::Lvalue if referent.is_const() => Some(ReferenceBinding::Temporary),
            cpp::ReferenceKind::Rvalue => Some(ReferenceBinding::Temporary),
            _ => None,
        })
    }

    pub(super) fn reference_address(&mut self, value: c::Expr, ty: &Ty, s: Span) -> Lower<c::Expr> {
        if matches!(ty.unqualified(), Ty::Object(_) | Ty::Array(_, _)) {
            Ok(value)
        } else if is_lvalue(&value) {
            address(value, s)
        } else if matches!(ty.unqualified(), Ty::Closure(..)) && self.owned_prvalue(&value) {
            // Use the owning slot itself: a local reference extends the
            // closure temporary's lifetime by retaining that slot.
            closure_address(value, s)
        } else {
            self.materialize_reference(value, ty, s)
        }
    }

    fn materialize_reference(&mut self, value: c::Expr, ty: &Ty, s: Span) -> Lower<c::Expr> {
        let temp = self.fresh();
        let scalar = ty.scalar();
        self.temporaries.push((temp.clone(), scalar));
        Ok(e(
            c::ExprKind::Sequence(vec![
                e(
                    c::ExprKind::TypedAssign(
                        "=".into(),
                        scalar,
                        scalar,
                        Box::new(var(&temp, s)),
                        Box::new(value),
                    ),
                    s,
                ),
                address(var(&temp, s), s)?,
            ]),
            s,
        ))
    }

    fn conversion_error<T>(&mut self, actual: &Ty, expected: &Ty, s: Span) -> Lower<T> {
        self.span = s;
        self.fail(cpp_message!(Conversion, actual.name(), expected.name()))
    }
    pub(super) fn numeric_conversion(&mut self, ty: &Ty) -> Lower<bool> {
        let Ty::Object(name) = ty.value() else {
            return Ok(false);
        };
        for (member, functions) in self.layout(&name)?.methods {
            if member.starts_with("operator ") {
                for function in functions {
                    if function.generics.is_empty() && self.declared(&function.result)?.numeric() {
                        return Ok(true);
                    }
                }
            }
        }
        Ok(false)
    }
    pub(super) fn condition(&mut self, x: &cpp::Expr) -> Lower<c::Expr> {
        let start = self.owned_temporaries.len();
        let value = self.condition_value(x)?;
        Ok(self.finish_expression(value, start, x.span)?.0)
    }
    pub(super) fn condition_value(&mut self, x: &cpp::Expr) -> Lower<(c::Expr, Ty)> {
        let value = self.expr(x)?;
        self.condition_operand(value, x.span)
    }

    pub(super) fn condition_operand(
        &mut self,
        value: (c::Expr, Ty),
        span: Span,
    ) -> Lower<(c::Expr, Ty)> {
        if value.1.value() == Ty::VaList {
            return self.fail(cpp_message!(VaListCondition));
        }
        if value.1 == Ty::Void {
            return self.fail(cpp_message!(VoidCondition));
        }
        if matches!(value.1.unqualified(), Ty::Object(_)) {
            let boolean = Ty::Scalar(c::Scalar::Bool);
            Ok((self.coerce(value, &boolean, span)?, boolean))
        } else {
            Ok(value)
        }
    }
    pub(super) fn finish_expression(
        &mut self,
        value: (c::Expr, Ty),
        start: usize,
        s: Span,
    ) -> Lower<(c::Expr, Ty)> {
        let cleanup = self.temporary_cleanup(start, s)?;
        if cleanup.is_empty() {
            return Ok(value);
        }
        let (expression, ty) = value;
        let mut sequence = vec![];
        let result = if ty == Ty::Void {
            sequence.push(expression);
            num(0, s)
        } else {
            let saved = self.fresh();
            self.temporaries.push((saved.clone(), ty.scalar()));
            sequence.push(e(
                c::ExprKind::TypedAssign(
                    "=".into(),
                    ty.scalar(),
                    ty.scalar(),
                    Box::new(var(&saved, s)),
                    Box::new(expression),
                ),
                s,
            ));
            var(&saved, s)
        };
        for statement in cleanup {
            let c::StmtKind::Expr(expression) = statement.kind else {
                return Err(None);
            };
            sequence.push(expression);
        }
        sequence.push(result);
        Ok((e(c::ExprKind::Sequence(sequence), s), ty))
    }
    pub(super) fn full_expression(&mut self, expression: &cpp::Expr) -> Lower<(c::Expr, Ty)> {
        let start = self.owned_temporaries.len();
        let value = self.expr(expression)?;
        self.finish_expression(value, start, expression.span)
    }
}

fn closure_address(value: c::Expr, s: Span) -> Lower<c::Expr> {
    match value.kind {
        c::ExprKind::Sequence(mut values) => {
            let last = values.pop().ok_or(None)?;
            values.push(closure_address(last, s)?);
            Ok(e(c::ExprKind::Sequence(values), s))
        }
        c::ExprKind::TypedConditional(_, condition, yes, no) => Ok(e(
            c::ExprKind::TypedConditional(
                Some(c::Scalar::Int),
                condition,
                Box::new(closure_address(*yes, s)?),
                Box::new(closure_address(*no, s)?),
            ),
            s,
        )),
        _ => address(value, s),
    }
}
