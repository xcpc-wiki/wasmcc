use super::*;

impl Lowerer {
    pub(super) fn conditional_expr(
        &mut self,
        condition: &cpp::Expr,
        yes_expr: &cpp::Expr,
        no_expr: &cpp::Expr,
        s: Span,
    ) -> Lower<(c::Expr, Ty)> {
        // Unlike an if statement's condition, this is part of the enclosing
        // full-expression: its temporaries must outlive the selected branch.
        let (condition, _) = self.condition_value(condition)?;
        let mut yes = self.expr(yes_expr)?;
        let mut no = self.expr(no_expr)?;
        if let Ty::FunctionSet(n) = &yes.1 {
            yes = self.function_value(n, None, s)?;
        }
        if let Ty::FunctionSet(n) = &no.1 {
            no = self.function_value(n, None, s)?;
        }
        let xvalues = matches!(yes.1, Ty::Xvalue(_)) && matches!(no.1, Ty::Xvalue(_));
        let lvalues = self.argument_is_lvalue(&yes.0, &yes.1)
            && self.argument_is_lvalue(&no.0, &no.1);
        if yes.1.unqualified() == no.1.unqualified() && (lvalues || xvalues) {
            let ty = if yes.1.is_const() { yes.1 } else { no.1 };
            if !matches!(ty.unqualified(), Ty::Object(_) | Ty::Array(_, _)) {
                let selection = conditional(
                    Some(c::Scalar::Int), condition, address(yes.0, s)?, address(no.0, s)?, s,
                );
                return Ok((typed_mem(selection, &ty, s), ty));
            }
            return Ok((conditional(Some(c::Scalar::Int), condition, yes.0, no.0, s), ty));
        }
        yes.1 = yes.1.into_unqualified();
        no.1 = no.1.into_unqualified();

        if yes.1 != no.1 {
            for ty in [&mut yes.1, &mut no.1] {
                if let Ty::Array(element, dims) = ty {
                    if dims.len() == 1 {
                        *ty = Ty::Pointer(element.clone());
                    }
                }
            }
        }
        let ty = match (&yes.1, &no.1) {
            (a, b) if a == b => a.clone(),
            (a, b) if a.numeric() && b.numeric() => scalar_ty(a.scalar().common(b.scalar())),
            (t @ (Ty::Pointer(_) | Ty::Function(_, _)), other)
                if null_pointer_constant(no_expr, other) => t.clone(),
            (other, t @ (Ty::Pointer(_) | Ty::Function(_, _)))
                if null_pointer_constant(yes_expr, other) => t.clone(),
            (a @ Ty::Pointer(lhs), b @ Ty::Pointer(rhs)) => {
                if self.pointer_conversion(lhs, rhs)? {
                    b.clone()
                } else if self.pointer_conversion(rhs, lhs)? {
                    a.clone()
                } else {
                    return self.incompatible_conditional(a, b, s);
                }
            }
            (a @ Ty::Object(_), b) if b.numeric() || b.is_char_pointer() => {
                let ty = a.clone();
                no = (self.coerce(no, &ty, s)?, ty.clone());
                ty
            }
            (a, b @ Ty::Object(_)) if a.numeric() || a.is_char_pointer() => {
                let ty = b.clone();
                yes = (self.coerce(yes, &ty, s)?, ty.clone());
                ty
            }
            (a, b) => return self.incompatible_conditional(a, b, s),
        };
        if let Ty::Object(name) = &ty {
            let yes_owned = self.prvalue_roots(&yes.0, &ty).is_some();
            let no_owned = self.prvalue_roots(&no.0, &ty).is_some();
            // A mixed lvalue/prvalue result copies only the selected lvalue.
            if !yes_owned && no_owned {
                let value = self.construct(name, vec![(yes.0, yes.1)], s)?;
                yes.0 = self.own(value, &ty, s)?;
            } else if yes_owned && !no_owned {
                let value = self.construct(name, vec![(no.0, no.1)], s)?;
                no.0 = self.own(value, &ty, s)?;
            }
        }
        let result = (ty != Ty::Void).then(|| ty.scalar());
        Ok((conditional(result, condition, yes.0, no.0, s), ty))
    }

    fn incompatible_conditional(&mut self, a: &Ty, b: &Ty, s: Span) -> Lower<(c::Expr, Ty)> {
        self.span = s;
        self.fail(cpp_message!(
            IncompatibleConditionalBranches,
            a.name(),
            b.name()
        ))
    }

    pub(super) fn unary_expr(&mut self, op: &str, a: &cpp::Expr, s: Span) -> Lower<(c::Expr, Ty)> {
        let (a, t) = self.expr(a)?;
        let update = matches!(op, "++" | "--" | "post++" | "post--");
        if update && (t.is_const() || !matches!(t.unqualified(), Ty::Object(_))
            && !self.argument_is_lvalue(&a, &t))
        {
            return self.fail(cpp_message!(IncrementWritableLvalue));
        }
        if matches!(t.unqualified(), Ty::Function(_, _) | Ty::FunctionSet(_)) && matches!(op, "&" | "*") {
            return Ok((a, t.into_unqualified()));
        }
        if let Ty::Object(name) = t.unqualified() {
            #[cfg(feature = "lsp")]
            if self.type_queries.as_ref().is_some_and(|queries| queries.querying_operators()) {
                let operator = format!("operator{}", op.trim_start_matches("post"));
                let qualified_operator = format!("::{operator}");
                if !self.layout(name)?.methods.contains_key(&operator)
                    && (op != "&" || self.overloads.keys().chain(self.templates.keys())
                        .any(|name| name == &operator || name.ends_with(&qualified_operator)))
                {
                    let mut args = vec![(a, t)];
                    if op.starts_with("post") { args.push((num(0, s), Ty::Int)); }
                    return self.free_operator(&operator, args, s);
                }
            }
            if op == "&" && !self.layout(name)?.methods.contains_key("operator&") {
                if !self.argument_is_lvalue(&a, &t) {
                    return Err(None);
                }
                return Ok((a, Ty::Pointer(Box::new(t))));
            }
            return self.method(
                a,
                name,
                &format!("operator{}", op.trim_start_matches("post")),
                if op.starts_with("post") {
                    vec![(num(0, s), Ty::Int)]
                } else {
                    vec![]
                },
                s,
            );
        }
        let t = if op == "&" {
            if !self.argument_is_lvalue(&a, &t) {
                return Err(None);
            }
            t
        } else {
            t.into_unqualified()
        };
        Ok(if op == "*" {
            let Ty::Pointer(inner) = t else {
                return Err(None);
            };
            (StoragePlace::Inline.value_at(a, &inner, s), *inner)
        } else if op == "&" {
            let pointer = if matches!(t.unqualified(), Ty::Array(_, _)) {
                a
            } else {
                address(a, s)?
            };
            (pointer, Ty::Pointer(Box::new(t)))
        } else if update {
            let width = if let Ty::Pointer(inner) = &t {
                self.byte_size(inner)?
            } else if t.numeric() {
                1
            } else {
                return Err(None);
            };
            let delta = if op.ends_with("++") { width } else { -width };
            let scalar = t.scalar();
            let prefix = !op.starts_with("post");
            if !prefix || matches!(a.kind, c::ExprKind::Var(_)) {
                (e(c::ExprKind::TypedUpdate(delta, scalar, Box::new(a), prefix), s), t)
            } else {
                let pointer = self.fresh();
                self.temporaries.push((pointer.clone(), c::Scalar::Int));
                let saved = assign(var(&pointer, s), address(a, s)?, s)?;
                let place = typed_mem(var(&pointer, s), &t, s);
                let update = e(c::ExprKind::TypedUpdate(delta, scalar, Box::new(place), true), s);
                let location = e(c::ExprKind::Sequence(vec![saved, update, var(&pointer, s)]), s);
                (typed_mem(location, &t, s), t)
            }
        } else {
            if op == "!"
                && matches!(
                    t,
                    Ty::Pointer(_)
                        | Ty::Array(_, _)
                        | Ty::Null
                        | Ty::Function(_, _)
                        | Ty::FunctionSet(_)
                        | Ty::Closure(_, _)
                )
            {
                return Ok((bin("==", a, num(0, s), s), Ty::Scalar(c::Scalar::Bool)));
            }
            if !t.numeric() {
                return Err(None);
            }
            let scalar = t.scalar().promote();
            if scalar.is_float() && op == "~" {
                return self.fail(cpp_message!(FloatBitwiseNot));
            }
            (
                e(
                    c::ExprKind::TypedUnary(op.to_string(), scalar, Box::new(a)),
                    s,
                ),
                if op == "!" {
                    Ty::Scalar(c::Scalar::Bool)
                } else {
                    scalar_ty(scalar)
                },
            )
        })
    }

    pub(super) fn binary_expr(
        &mut self,
        op: &str,
        a: &cpp::Expr,
        b: &cpp::Expr,
        s: Span,
    ) -> Lower<(c::Expr, Ty)> {
        let (a, mut t) = self.expr(a)?;
        let (mut b, mut u) = self.expr(b)?;
        let assignment = op == "=" || op.ends_with('=') && !matches!(op, "==" | "!=" | "<=" | ">=");
        if assignment && (t.is_const() || !matches!(t.unqualified(), Ty::Object(_))
            && !self.argument_is_lvalue(&a, &t))
        {
            return self.fail(cpp_message!(AssignmentWritableLvalue));
        }
        if matches!(op, "==" | "!=")
            && (matches!(t.unqualified(), Ty::Closure(_, _)) && u == Ty::Null
                || matches!(u.unqualified(), Ty::Closure(_, _)) && t == Ty::Null)
        {
            return Ok((bin(op, a, b, s), Ty::Scalar(c::Scalar::Bool)));
        }
        if op == "=" && matches!(t.unqualified(), Ty::Closure(_, _)) {
            let value = self.coerce((b, u), &t, s)?;
            let pointer = self.fresh();
            let saved = self.fresh();
            self.temporaries.push((pointer.clone(), c::Scalar::Int));
            self.temporaries.push((saved.clone(), c::Scalar::Int));
            let mut sequence = vec![
                assign(var(&pointer, s), address(a, s)?, s)?,
                assign(var(&saved, s), value, s)?,
            ];
            for statement in self.destroy(mem(var(&pointer, s), s), &t, s)? {
                let c::StmtKind::Expr(expression) = statement.kind else {
                    return Err(None);
                };
                sequence.push(expression);
            }
            sequence.push(assign(mem(var(&pointer, s), s), var(&saved, s), s)?);
            sequence.push(var(&pointer, s));
            return Ok((typed_mem(e(c::ExprKind::Sequence(sequence), s), &t, s), t));
        }
        if matches!(t.unqualified(), Ty::Pointer(_) | Ty::Array(_, _))
            && matches!(u.unqualified(), Ty::Pointer(_) | Ty::Array(_, _))
        {
            if let Ty::Array(inner, dims) = t.unqualified() {
                if dims.len() == 1 {
                    t = Ty::Pointer(inner.clone());
                }
            }
            if let Ty::Array(inner, dims) = u.unqualified() {
                if dims.len() == 1 {
                    u = Ty::Pointer(inner.clone());
                }
            }
        }
        if op == "=" && matches!(t.unqualified(), Ty::Pointer(_))
            || matches!(t.unqualified(), Ty::Function(_, _) | Ty::Pointer(_)) && u == Ty::Null
        {
            b = self.coerce((b, u), &t, s)?;
            u = t.clone();
        } else if matches!(u.unqualified(), Ty::Function(_, _) | Ty::Pointer(_))
            && t == Ty::Null
            && matches!(op, "==" | "!=")
        {
            let aa = self.coerce((a, t), &u, s)?;
            return Ok((bin(op, aa, b, s), Ty::Scalar(c::Scalar::Bool)));
        }
        if op == "=" && matches!(t.unqualified(), Ty::Function(_, _)) && matches!(u, Ty::FunctionSet(_)) {
            b = self.coerce((b, u), &t, s)?;
            u = t.clone();
        }
        if matches!(op, "&&" | "||")
            && (matches!(t.unqualified(), Ty::Object(_)) || matches!(u.unqualified(), Ty::Object(_)))
        {
            let operator = format!("operator{op}");
            let has_member = if let Ty::Object(name) = t.unqualified() {
                self.layout(name)?.methods.contains_key(&operator)
            } else {
                false
            };
            if !has_member {
                let args = [(a, t), (b, u)];
                let has_free = !self.lexical_names(&operator)?.is_empty()
                    || self
                        .associated_names(&operator, &args)
                        .iter()
                        .any(|name| self.has_name(name));
                if has_free {
                    return self.free_operator(&operator, Vec::from(args), s);
                }
                let [left, right] = args;
                let boolean = c::Scalar::Bool;
                let left = self.condition_operand(left, s)?.0;
                let right = self.condition_operand(right, s)?.0;
                return Ok((
                    e(
                        c::ExprKind::TypedBinary(
                            op.into(), boolean, Box::new(left), Box::new(right),
                        ),
                        s,
                    ),
                    Ty::Scalar(boolean),
                ));
            }
        }
        if t.wide() && u.wide() && t.unqualified() != u.unqualified() && !assignment {
            let target = Ty::Object("__wide_integer<0>".into());
            let a = self.coerce((a, t), &target, s)?;
            let b = self.coerce((b, u), &target, s)?;
            return self.method(
                a,
                "__wide_integer<0>",
                &format!("operator{op}"),
                vec![(b, target)],
                s,
            );
        }
        if t.numeric() && u.wide() && assignment {
            b = self.coerce((b, u), &t, s)?;
            u = t.clone();
        }
        Ok(if op == "," {
            if matches!(u.unqualified(), Ty::Object(_) | Ty::Array(_, _)) {
                (e(c::ExprKind::Sequence(vec![a, b]), s), u)
            } else if is_lvalue(&b) {
                let ptr = address(b, s)?;
                (
                    typed_mem(e(c::ExprKind::Sequence(vec![a, ptr]), s), &u, s),
                    u,
                )
            } else {
                (e(c::ExprKind::Sequence(vec![a, b]), s), u)
            }
        } else if let Ty::Object(n) = t.unqualified() {
            let (b, u) = if op == "=" && matches!(u, Ty::Init(_)) {
                (
                    self.coerce((b, u), &Ty::Object(n.clone()), s)?,
                    Ty::Object(n.clone()),
                )
            } else {
                (b, u)
            };
            let operator = format!("operator{op}");
            if self.layout(n)?.methods.contains_key(&operator) {
                self.method(a, n, &operator, vec![(b, u)], s)?
            } else {
                self.free_operator(&operator, vec![(a, t), (b, u)], s)?
            }
        } else if u.wide() && t.numeric() {
            let Ty::Object(name) = u.unqualified() else { unreachable!() };
            let name = name.clone();
            if op == "=" {
                let b = self.coerce((b, u), &t, s)?;
                return Ok((assign(a, b, s)?, t));
            }
            let a = self.construct(&name, vec![(a, t)], s)?;
            self.method(a, &name, &format!("operator{op}"), vec![(b, u)], s)?
        } else if matches!(u.unqualified(), Ty::Object(_))
            && (self.overloads.contains_key(&format!("operator{op}"))
                || self.templates.contains_key(&format!("operator{op}")))
        {
            self.free_operator(&format!("operator{op}"), vec![(a, t), (b, u)], s)?
        } else {
            let t = t.into_unqualified();
            let u = u.into_unqualified();
            // Built-in addition accepts the pointer on either side.
            let (mut a, t, b, u) =
                if op == "+" && t.numeric() && matches!(u, Ty::Pointer(_) | Ty::Array(..)) {
                    (b, u, a, t)
                } else {
                    (a, t, b, u)
                };
            let mut b = Box::new(b);
            let mut result = t.clone();
            let scalar =
                if matches!(t, Ty::Function(_, _)) && t == u && matches!(op, "=" | "==" | "!=") {
                    c::Scalar::Int
                } else if t.numeric() && u.numeric() {
                    if op == "=" {
                        t.scalar()
                    } else if matches!(op, "<<" | ">>" | "<<=" | ">>=") {
                        if u.scalar().is_float() {
                            return self.fail(cpp_message!(UnsupportedFloatOperation));
                        }
                        t.scalar().promote()
                    } else {
                        t.scalar().common(u.scalar())
                    }
                } else if let Ty::Pointer(inner) = &t {
                    if u.numeric() && !u.scalar().is_float() && matches!(op, "+" | "-" | "+=" | "-=") {
                        b = c::scale_index(b, self.byte_size(inner)?);
                    } else if let Ty::Pointer(other) = &u {
                        let comparable = self.pointer_conversion(inner, other)?
                            || self.pointer_conversion(other, inner)?;
                        if !comparable {
                            return Err(None);
                        }
                        if op == "-" {
                            return Ok((
                                bin("/", bin("-", a, *b, s), num(self.byte_size(inner)?, s), s),
                                Ty::Int,
                            ));
                        }
                    } else {
                        return Err(None);
                    }
                    c::Scalar::Int
                } else if let Ty::Array(inner, dims) = &t {
                    if !u.numeric() || u.scalar().is_float() || !matches!(op, "+" | "-") {
                        return Err(None);
                    }
                    let element = if dims.len() == 1 {
                        inner.clone()
                    } else {
                        Box::new(Ty::Array(inner.clone(), dims[1..].to_vec()))
                    };
                    b = c::scale_index(b, self.byte_size(&element)?);
                    result = Ty::Pointer(element);
                    c::Scalar::Int
                } else {
                    return Err(None);
                };
            if scalar.is_float()
                && matches!(
                    op.trim_end_matches('='),
                    "%" | "&" | "|" | "^" | "<<" | ">>"
                )
            {
                return self.fail(cpp_message!(UnsupportedFloatOperation));
            }
            if assignment {
                if !matches!(
                    a.kind,
                    c::ExprKind::Var(_) | c::ExprKind::TypedMemory(_, _)
                ) {
                    return self.fail(cpp_message!(AssignmentWritableLvalue));
                }
                let pointer = self.fresh();
                self.temporaries.push((pointer.clone(), c::Scalar::Int));
                let saved = assign(var(&pointer, s), address(a, s)?, s)?;
                let update = e(
                    c::ExprKind::TypedAssign(
                        op.to_string(),
                        t.scalar(),
                        scalar,
                        Box::new(typed_mem(var(&pointer, s), &t, s)),
                        b,
                    ),
                    s,
                );
                (
                    typed_mem(
                        e(
                            c::ExprKind::Sequence(vec![saved, update, var(&pointer, s)]),
                            s,
                        ),
                        &t,
                        s,
                    ),
                    result,
                )
            } else {
                if t.numeric() {
                    result = scalar_ty(scalar)
                }
                if matches!(op, "==" | "!=" | "<" | ">" | "<=" | ">=" | "&&" | "||") {
                    result = Ty::Scalar(c::Scalar::Bool);
                }
                // Logical operators convert each operand independently in the backend.
                if !matches!(op, "&&" | "||") {
                    a = cast(a, scalar, s);
                    b = Box::new(e(c::ExprKind::Cast(scalar, b), s));
                }
                (
                    e(
                        c::ExprKind::TypedBinary(op.to_string(), scalar, Box::new(a), b),
                        s,
                    ),
                    result,
                )
            }
        })
    }
}

fn conditional(
    result: Option<c::Scalar>,
    condition: c::Expr,
    yes: c::Expr,
    no: c::Expr,
    s: Span,
) -> c::Expr {
    e(
        c::ExprKind::TypedConditional(result, Box::new(condition), Box::new(yes), Box::new(no)),
        s,
    )
}

fn null_pointer_constant(expression: &cpp::Expr, ty: &Ty) -> bool {
    if *ty == Ty::Null {
        return true;
    }
    let cpp::ExprKind::Literal(spelling, kind) = &expression.kind else {
        return false;
    };
    matches!(
        ty.scalar(),
        c::Scalar::Int | c::Scalar::UInt | c::Scalar::Long32 | c::Scalar::ULong32 |
        c::Scalar::Long | c::Scalar::ULong
    ) && ty.numeric()
        && matches!(
            super::super::number_value(spelling, kind),
            Ok(super::super::NumberValue::Integer(0))
        )
}
