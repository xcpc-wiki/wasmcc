use super::*;

impl Lowerer {
    pub(super) fn variadic_argument(
        &mut self,
        (value, ty): (c::Expr, Ty),
        s: Span,
    ) -> Lower<c::Expr> {
        Ok(match ty.value() {
            Ty::Int => value,
            Ty::Scalar(scalar) => {
                let promoted = scalar.default_promote();
                if scalar == promoted { value } else { cast(value, promoted, s) }
            }
            Ty::Pointer(_) | Ty::Array(_, _) | Ty::Function(_, _) | Ty::Null | Ty::VaList => value,
            _ => return self.fail(cpp_message!(VariadicArgument)),
        })
    }

    fn va_lvalue(&mut self, source: &cpp::Expr) -> Lower<c::Expr> {
        let (value, ty) = self.expr(source)?;
        if ty.value() != Ty::VaList
            || ty.referent().is_const()
            || !is_lvalue(&value)
        {
            return self.fail(cpp_message!(StdargDestination));
        }
        Ok(value)
    }

    pub(super) fn va_arg(
        &mut self,
        ap: &cpp::Expr,
        requested: &cpp::Type,
        s: Span,
    ) -> Lower<(c::Expr, Ty)> {
        let ap = self.va_lvalue(ap)?;
        let ty = self.declared(requested)?;
        let kind = match ty.unqualified() {
            Ty::Int => c::ArgumentType::Scalar(c::Scalar::Int),
            Ty::Scalar(scalar) => c::ArgumentType::Scalar(*scalar),
            Ty::Pointer(inner) => c::ArgumentType::Pointer(match inner.unqualified() {
                Ty::Void | Ty::Object(_) => None,
                _ => Some(inner.scalar()),
            }),
            Ty::VaList => c::ArgumentType::VaList,
            _ => return self.fail(cpp_message!(VaArgType)),
        };
        Ok((e(c::ExprKind::VaArg(Box::new(ap), kind), s), ty))
    }

    pub(super) fn va_builtin(
        &mut self,
        name: &str,
        args: &[cpp::Expr],
        s: Span,
    ) -> Lower<(c::Expr, Ty)> {
        let expected = if matches!(name, "__builtin_va_start" | "__builtin_va_copy") {
            2
        } else {
            1
        };
        if args.len() != expected {
            return self.fail(cpp_message!(StdargArgumentCount));
        }
        let ap = self.va_lvalue(&args[0])?;
        let kind = match name {
            "__builtin_va_start" => {
                let Some((last, _)) = self.variadic_last.as_ref() else {
                    return self
                        .fail(cpp_message!(VaStartContext));
                };
                if !matches!(&args[1].kind, cpp::ExprKind::Var(name) if name == last)
                    || self
                        .vars
                        .iter()
                        .skip(1)
                        .any(|scope| scope.contains_key(last))
                {
                    return self
                        .fail(cpp_message!(VaStartSecondArgument));
                }
                c::ExprKind::VaStart(Box::new(ap))
            }
            "__builtin_va_copy" => {
                let (source, ty) = self.expr(&args[1])?;
                if ty.value() != Ty::VaList {
                    return self.fail(cpp_message!(VaCopySource));
                }
                c::ExprKind::VaCopy(Box::new(ap), Box::new(source))
            }
            "__builtin_va_end" => c::ExprKind::VaEnd(Box::new(ap)),
            _ => return Err(None),
        };
        Ok((e(kind, s), Ty::Void))
    }
}
