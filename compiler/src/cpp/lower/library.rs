use super::*;

impl Lowerer {
    /// Intrinsic implementation details, never a public library prelude.
    pub(super) fn implementation(&mut self, name: &str) -> Lower<()> {
        let loaded = match name {
            "__wasmcc/wide_integer" => self.classes.contains_key("__wide_integer"),
            "__wasmcc/array_capture" => self.templates.contains_key("__copy_array"),
            _ => return Err(None),
        };
        if loaded {
            return Ok(());
        }
        let (_, source) = super::super::headers::implementation_source(name).ok_or(None)?;
        // These restricted sources contain only guards and intrinsic helpers.
        // Do not preprocess a public include or recursively initialize native ABI metadata.
        let mut text = String::with_capacity(source.len());
        for line in source.lines() {
            if !line.trim_start().starts_with('#') {
                text.push_str(line);
            }
            text.push('\n');
        }
        let program = token::scan(&text)
            .and_then(cpp::parse_runtime)
            .map_err(Some)?;
        for class in program.classes {
            self.definition_sources.insert(class.name.clone(), false);
            self.classes.entry(class.name.clone()).or_insert(class);
        }
        for function in program.functions {
            self.definition_sources.insert(function.name.clone(), false);
            self.templates
                .entry(function.name.clone())
                .or_default()
                .push(function);
        }
        Ok(())
    }

    pub(super) fn library_call(
        &mut self,
        declaration: &crate::stdlib::Declaration,
        args: Vec<(c::Expr, Ty)>,
        s: Span,
    ) -> Lower<(c::Expr, Ty)> {
        declaration
            .check_arity(args.len(), s)
            .map_err(Some)?;
        let name = declaration.runtime_name();
        self.span = s;
        let mut values = Vec::with_capacity(args.len());
        for (index, (arg, ty)) in args.into_iter().enumerate() {
            let actual = ty.referent().unqualified();
            let pointer = matches!(actual, Ty::Pointer(_) | Ty::Array(_, _));
            let value = match declaration.parameters.get(index) {
                Some(crate::stdlib::NativeType::Scalar(scalar)) => {
                    self.coerce((arg, ty), &scalar_ty(*scalar), s)?
                }
                Some(crate::stdlib::NativeType::Pointer(pointee, constant)) => {
                    let wanted = pointee.map(scalar_ty).unwrap_or(Ty::Void);
                    let wanted = if *constant { wanted.qualified() } else { wanted };
                    let null = matches!(actual, Ty::Null)
                        || (matches!(actual, Ty::Int | Ty::Scalar(_))
                            && !actual.scalar().is_float()
                            && zero_literal(&arg));
                    let compatible = match actual {
                        Ty::Pointer(inner) => self.pointer_conversion(inner, &wanted)?,
                        Ty::Array(inner, dimensions) if dimensions.len() == 1 || pointee.is_none() => {
                            self.pointer_conversion(inner, &wanted)?
                        }
                        _ => false,
                    };
                    if !compatible && !null {
                        return self.fail(cpp_message!(CompatiblePointer));
                    }
                    if null { num(0, s) } else { arg }
                }
                Some(crate::stdlib::NativeType::VaList) => {
                    if actual.value() != Ty::VaList {
                        return self.fail(cpp_message!(VaListRequired));
                    }
                    arg
                }
                Some(crate::stdlib::NativeType::Void) => unreachable!("void parameter"),
                None => self.variadic_argument((arg, ty), s)?,
            };
            values.push(
                if ((index < declaration.parameters.len() && pointer)
                    || matches!(
                        declaration.parameters.get(index),
                        Some(crate::stdlib::NativeType::Pointer(_, _))
                    ))
                    && !matches!(value.kind, c::ExprKind::Text(_) | c::ExprKind::Pointer(_))
                {
                    e(c::ExprKind::Pointer(Box::new(value)), s)
                } else {
                    value
                },
            );
        }
        Ok((call(name, values, s), native_ty(declaration.result)))
    }
}

pub(super) fn native_ty(ty: crate::stdlib::NativeType) -> Ty {
    match ty {
        crate::stdlib::NativeType::Scalar(scalar) => scalar_ty(scalar),
        crate::stdlib::NativeType::Pointer(pointee, constant) => {
            let pointee = pointee.map(scalar_ty).unwrap_or(Ty::Void);
            Ty::Pointer(Box::new(if constant { pointee.qualified() } else { pointee }))
        }
        crate::stdlib::NativeType::VaList => Ty::VaList,
        crate::stdlib::NativeType::Void => Ty::Void,
    }
}

// Lowered integer literals carry a scalar cast; other numeric expressions are
// not C++ null pointer constants, even when their runtime value happens to be 0.
pub(super) fn zero_literal(expression: &c::Expr) -> bool {
    match &expression.kind {
        c::ExprKind::Number(0) | c::ExprKind::Long(0) => true,
        c::ExprKind::Cast(scalar, value) if !scalar.is_float() => zero_literal(value),
        _ => false,
    }
}
