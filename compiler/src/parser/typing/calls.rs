use super::*;

impl Lower<'_> {
    pub(super) fn compatible(&self, expected: Type, actual: Type, value: &Expr) -> Result<()> {
        let valid = match (expected, actual) {
            (Type::Number(_), Type::Number(_)) | (Type::VaList, Type::VaList) => true,
            (Type::Pointer(wanted, constant), Type::Pointer(got, source_const)) => {
                (wanted.is_none() || got.is_none() || wanted == got) && (constant || !source_const)
            }
            (Type::Pointer(wanted, constant), Type::Array(got, _, source_const) | Type::IncompleteArray(got, source_const)) => {
                (wanted.is_none() || wanted == Some(got)) && (constant || !source_const)
            }
            (Type::Pointer(wanted, _), Type::Text(_)) => {
                wanted.is_none() || wanted == Some(Scalar::Char)
            }
            (Type::Pointer(_, _), Type::Number(_)) => null_pointer_constant(actual, value),
            _ => false,
        };
        if valid {
            Ok(())
        } else {
            error(value.span, core_message!(IncompatibleType))
        }
    }
    fn convert(&self, value: &mut Expr, scalar: Scalar, actual: Scalar) {
        if scalar != actual {
            let inner = std::mem::replace(&mut value.kind, ExprKind::Number(0));
            value.kind = ExprKind::Cast(
                scalar,
                Box::new(Expr {
                    kind: inner,
                    span: value.span,
                }),
            );
        }
    }
    fn fixed_argument(&mut self, arg: &mut Expr, expected: Type) -> Result<()> {
        let actual = self.expression(arg)?;
        self.compatible(expected, actual, arg)?;
        if let (Type::Number(target), Type::Number(source)) = (expected, actual) {
            self.convert(arg, target, source);
        }
        Ok(())
    }
    fn variadic_argument(&mut self, arg: &mut Expr) -> Result<()> {
        let actual = self.expression(arg)?;
        match actual {
            Type::Number(scalar) => {
                self.convert(arg, scalar.default_promote(), scalar);
            }
            Type::Void => return error(arg.span, core_message!(InvalidVariadicArgument)),
            _ => {}
        }
        Ok(())
    }
    pub(super) fn call(&mut self, name: &str, args: &mut [Expr], span: Span) -> Result<Type> {
        if crate::stdlib::is_private(name) {
            return error(span, core_message!(UndefinedFunction, name));
        }
        if self.binding(name).is_some() {
            return error(span, core_message!(NotAFunction, name));
        }
        if let Some((params, result)) = builtin(name) {
            arity(name, args, params.len(), span)?;
            for (arg, scalar) in args.iter_mut().zip(params) {
                let ty = self.expression(arg)?;
                if matches!(ty, Type::Void | Type::VaList)
                    || (!matches!(ty, Type::Number(_)) && *scalar != Scalar::Int)
                {
                    return error(arg.span, core_message!(ExpectedNumberOrAddress));
                }
            }
            return Ok(result);
        }
        let signatures = self.signatures;
        let Some(signature) = signatures.get(name) else {
            return error(span, core_message!(UndefinedFunction, name));
        };
        // Source definitions support forward calls; declaration-only functions
        // (including native imports) still require a preceding prototype.
        if !signature.defined
            && (signature.declared.line, signature.declared.column) > (span.line, span.column)
        {
            return error(span, core_message!(UndeclaredFunction, name));
        }
        if args.len() < signature.params.len()
            || (!signature.variadic && args.len() != signature.params.len())
        {
            return error(span, core_message!(FunctionArityMismatch, name));
        }
        let params = &signature.params;
        let result = signature.result;
        for (index, arg) in args.iter_mut().enumerate() {
            if let Some(expected) = params.get(index) {
                self.fixed_argument(arg, *expected)?;
            } else {
                self.variadic_argument(arg)?;
            }
        }
        Ok(result)
    }
}

pub(super) fn native_type(ty: crate::stdlib::NativeType) -> Type {
    match ty {
        crate::stdlib::NativeType::Scalar(scalar) => Type::Number(scalar),
        crate::stdlib::NativeType::Pointer(pointee, constant) => Type::Pointer(pointee, constant),
        crate::stdlib::NativeType::VaList => Type::VaList,
        crate::stdlib::NativeType::Void => Type::Void,
    }
}
fn arity(name: &str, args: &[Expr], count: usize, span: Span) -> Result<()> {
    if args.len() != count {
        error(span, core_message!(FunctionArity, name, count))
    } else {
        Ok(())
    }
}
fn builtin(name: &str) -> Option<(&'static [Scalar], Type)> {
    use Scalar::{Double, Int, ULong};
    let (params, result): (&[Scalar], Scalar) = match name {
        "__builtin_stdio_address" | "__builtin_trap" => (&[], Int),
        "__builtin_allocate" | "__builtin_try_allocate_raw" => (&[ULong], Int),
        "__builtin_exit" | "__builtin_deallocate" | "__builtin_load" => (&[Int], Int),
        "__builtin_zero" | "__builtin_store" => (&[Int, Int], Int),
        "__builtin_allocate_array" => (&[Scalar::UInt, Scalar::UInt], Int),
        "__builtin_copy_bytes" | "__builtin_fill_bytes" => (&[Int, Int, Int], Int),
        "__builtin_sqrt" | "__builtin_floor" | "__builtin_ceil" => (&[Double], Double),
        "__builtin_f32_from_bits" => (&[Scalar::UInt], Scalar::Float),
        "__builtin_f64_bits" => (&[Double], ULong),
        "__builtin_f64_from_bits" => (&[ULong], Double),
        _ => return None,
    };
    Some((params, Type::Number(result)))
}

pub(super) fn null_pointer_constant(ty: Type, expression: &Expr) -> bool {
    match ty {
        Type::Number(scalar) if !scalar.is_float() => integer_constant(expression) == Some(0),
        Type::Pointer(None, false) => match &expression.kind {
            ExprKind::Pointer(cast) => matches!(&cast.kind,
                ExprKind::Cast(Scalar::Int, operand) if integer_constant(operand) == Some(0)),
            _ => false,
        },
        _ => false,
    }
}

// C null pointer constants and array bounds require integer constant expressions,
// not merely expressions whose value is known at compile time.
pub(super) fn integer_constant(expression: &Expr) -> Option<i128> {
    fold_integer(expression, true)
}

// An unselected operand must still have constant-expression operands, but its
// arithmetic need not be defined.
fn fold_integer(expression: &Expr, evaluate: bool) -> Option<i128> {
    match &expression.kind {
        ExprKind::Number(value) => Some(i128::from(*value)),
        ExprKind::Long(value) => Some(i128::from(*value)),
        ExprKind::Cast(scalar, operand) if !scalar.is_float() => {
            let float = match operand.kind {
                ExprKind::Float32(value) => Some(f64::from(value)),
                ExprKind::Float(value) => Some(value),
                _ => None,
            };
            if let Some(value) = float {
                return if evaluate {
                    float_to_integer(value, *scalar)
                } else {
                    Some(0)
                };
            }
            Some(truncate_integer(fold_integer(operand, evaluate)?, *scalar))
        }
        ExprKind::TypedUnary(op, scalar, operand) if !scalar.is_float() => {
            let value = fold_integer(operand, evaluate)?;
            if !evaluate {
                return Some(0);
            }
            if op == "!" {
                return Some(i128::from(value == 0));
            }
            let value = truncate_integer(value, *scalar);
            let result = match op.as_str() {
                "+" => value,
                "-" => -value,
                "~" => !value,
                _ => return None,
            };
            integer_result(result, *scalar)
        }
        ExprKind::TypedBinary(op, scalar, left, right) if !scalar.is_float() => {
            let left = fold_integer(left, evaluate)?;
            if matches!(op.as_str(), "&&" | "||") {
                let and = op == "&&";
                let right = fold_integer(right, evaluate && ((left != 0) == and))?;
                return Some(i128::from(if and {
                    left != 0 && right != 0
                } else {
                    left != 0 || right != 0
                }));
            }
            let right = fold_integer(right, evaluate)?;
            if !evaluate {
                return Some(0);
            }
            fold_binary(op, *scalar, left, right)
        }
        ExprKind::TypedConditional(Some(scalar), condition, yes, no) if !scalar.is_float() => {
            let condition = fold_integer(condition, evaluate)? != 0;
            let yes = fold_integer(yes, evaluate && condition)?;
            let no = fold_integer(no, evaluate && !condition)?;
            Some(truncate_integer(if condition { yes } else { no }, *scalar))
        }
        _ => None,
    }
}

pub(super) fn fold_binary(op: &str, scalar: Scalar, left: i128, right: i128) -> Option<i128> {
    let left = truncate_integer(left, scalar);
    let width = scalar.size() * 8;
    if matches!(op, "<<" | ">>") {
        // Each shift operand is promoted independently. Do not narrow the count.
        if right < 0 || right >= i128::from(width) {
            return None;
        }
        return if op == ">>" {
            Some(left >> right)
        } else if left >= 0 {
            integer_result(left << right, scalar)
        } else {
            None
        };
    }
    let right = truncate_integer(right, scalar);
    let result = match op {
        "+" => left + right,
        "-" => left - right,
        // Only an unsigned 64-bit product can exceed i128. Its low bits suffice.
        "*" => left.wrapping_mul(right),
        "/" => left.checked_div(right)?,
        "%" => {
            if !scalar.unsigned() && left == -(1_i128 << (width - 1)) && right == -1 {
                return None;
            }
            left.checked_rem(right)?
        }
        "&" => left & right,
        "|" => left | right,
        "^" => left ^ right,
        "==" => return Some(i128::from(left == right)),
        "!=" => return Some(i128::from(left != right)),
        "<" => return Some(i128::from(left < right)),
        "<=" => return Some(i128::from(left <= right)),
        ">" => return Some(i128::from(left > right)),
        ">=" => return Some(i128::from(left >= right)),
        _ => return None,
    };
    integer_result(result, scalar)
}

pub(super) fn integer_result(value: i128, scalar: Scalar) -> Option<i128> {
    let truncated = truncate_integer(value, scalar);
    (scalar.unsigned() || value == truncated).then_some(truncated)
}

pub(super) fn truncate_integer(value: i128, scalar: Scalar) -> i128 {
    match scalar {
        Scalar::Short => i128::from(value as i16),
        Scalar::UShort => i128::from(value as u16),
        Scalar::Int | Scalar::Long32 => i128::from(value as i32),
        Scalar::UInt | Scalar::ULong32 => i128::from(value as u32),
        Scalar::Long => i128::from(value as i64),
        Scalar::ULong => i128::from(value as u64),
        Scalar::SChar => i128::from(value as i8),
        Scalar::Char | Scalar::UChar => i128::from(value as u8),
        Scalar::Bool => i128::from(value != 0),
        Scalar::Float | Scalar::Double => unreachable!(),
    }
}

pub(super) fn float_to_integer(value: f64, scalar: Scalar) -> Option<i128> {
    if scalar == Scalar::Bool {
        return Some(i128::from(value != 0.0));
    }
    let value = value.trunc();
    let width = scalar.size() * 8;
    let (min, end) = if scalar.unsigned() {
        (0.0, (1_u128 << width) as f64)
    } else {
        let end = (1_u128 << (width - 1)) as f64;
        (-end, end)
    };
    (value >= min && value < end).then_some(value as i128)
}
