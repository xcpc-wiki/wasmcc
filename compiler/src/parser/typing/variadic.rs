use super::*;

impl Lower<'_> {
    pub(super) fn va_destination(&mut self, ap: &mut Expr) -> Result<()> {
        if !matches!(self.lvalue_type(ap)?, Type::VaList) {
            return error(ap.span, core_message!(ExpectedWritableVaList));
        }
        Ok(())
    }
    pub(super) fn va_intrinsic(
        &mut self,
        name: &str,
        mut args: Vec<Expr>,
        span: Span,
    ) -> Result<ExprKind> {
        let count = if name == "__builtin_va_end" { 1 } else { 2 };
        if args.len() != count {
            return error(span, core_message!(StdargArity));
        }
        self.va_destination(&mut args[0])?;
        match name {
            "__builtin_va_start" => {
                if !self.variadic {
                    return error(span, core_message!(VaStartOutsideVariadic));
                }
                let valid = matches!(&args[1].kind, ExprKind::Var(name)
                    if self.local_binding(name).is_some_and(|binding| binding.last_parameter));
                if !valid {
                    return error(
                        args[1].span,
                        core_message!(VaStartLastParameter),
                    );
                }
                Ok(ExprKind::VaStart(Box::new(
                    args.into_iter().next().unwrap(),
                )))
            }
            "__builtin_va_copy" => {
                if !matches!(self.expression(&mut args[1])?, Type::VaList) {
                    return error(args[1].span, core_message!(ExpectedVaListSource));
                }
                let source = args.pop().unwrap();
                Ok(ExprKind::VaCopy(
                    Box::new(args.pop().unwrap()),
                    Box::new(source),
                ))
            }
            "__builtin_va_end" => Ok(ExprKind::VaEnd(Box::new(args.pop().unwrap()))),
            _ => unreachable!(),
        }
    }
}
