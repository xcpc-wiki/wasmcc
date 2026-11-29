use super::{calls::{float_to_integer, fold_binary, integer_result, truncate_integer}, *};

#[derive(Clone, Copy)]
enum Constant<'a> {
    Integer(i128),
    Float(f64),
    Pointer(i32),
    Object(i32),
    String(&'a str, i32),
}

impl Constant<'_> {
    fn integer(self) -> Option<i128> {
        match self {
            Self::Integer(value) => Some(value),
            _ => None,
        }
    }

    fn single(self) -> Option<f32> {
        match self {
            Self::Integer(value) => Some(value as f32),
            Self::Float(value) => Some(value as f32),
            _ => None,
        }
    }

    fn double(self) -> Option<f64> {
        match self {
            Self::Integer(value) => Some(value as f64),
            Self::Float(value) => Some(value),
            _ => None,
        }
    }

    fn truth(self) -> Option<bool> {
        Some(match self {
            Self::Integer(value) => value != 0,
            Self::Float(value) => value != 0.0,
            // Scalar arithmetic constants cannot depend on an object's address.
            _ => return None,
        })
    }

    fn cast(self, scalar: Scalar) -> Option<Self> {
        if scalar.is_float() {
            let result = if scalar == Scalar::Float {
                f64::from(self.single()?)
            } else {
                self.double()?
            };
            return result.is_finite().then_some(Self::Float(result));
        }
        Some(Self::Integer(match self {
            Self::Integer(value) => truncate_integer(value, scalar),
            Self::Float(value) => float_to_integer(value, scalar)?,
            _ => return None,
        }))
    }

    fn pointer(self) -> Option<Self> {
        match self {
            Self::Integer(value) => Some(Self::Pointer(value as i32)),
            Self::Float(_) => None,
            _ => Some(self),
        }
    }

    fn add_bytes(self, delta: i32) -> Option<Self> {
        Some(match self {
            Self::Pointer(value) => Self::Pointer(value.wrapping_add(delta)),
            Self::Object(value) => Self::Object(value.wrapping_add(delta)),
            Self::String(text, value) => Self::String(text, value.wrapping_add(delta)),
            _ => return None,
        })
    }
}

pub(super) fn value(expr: &Expr, expected: Type) -> Option<FileValue> {
    let constant = fold(expr, true)?;
    match expected {
        Type::Number(scalar) => {
            let bits = match constant.cast(scalar)? {
                Constant::Integer(value) => value as u64,
                Constant::Float(value) if scalar == Scalar::Float => u64::from((value as f32).to_bits()),
                Constant::Float(value) => value.to_bits(),
                _ => unreachable!(),
            };
            Some(FileValue::Bits(bits))
        }
        Type::Pointer(..) => match constant {
            Constant::Integer(0) => Some(FileValue::Bits(0)),
            Constant::Pointer(value) => Some(FileValue::Bits(u64::from(value as u32))),
            Constant::Object(offset) => Some(FileValue::Address(offset)),
            Constant::String(text, delta) => Some(FileValue::String(text.to_owned(), delta)),
            _ => None,
        },
        _ => None,
    }
}

fn fold(expr: &Expr, evaluate: bool) -> Option<Constant<'_>> {
    use Constant::{Float, Integer};
    match &expr.kind {
        ExprKind::Number(value) => Some(Integer(i128::from(*value))),
        ExprKind::Long(value) => Some(Integer(i128::from(*value))),
        ExprKind::Float32(value) => Some(Float(f64::from(*value))),
        ExprKind::Float(value) => Some(Float(*value)),
        ExprKind::StaticAddress(offset) => Some(Constant::Object(*offset)),
        ExprKind::Text(text) => Some(Constant::String(text, 0)),
        ExprKind::Address(lvalue) => match &lvalue.kind {
            ExprKind::TypedMemory(_, address) => fold(address, evaluate)?.pointer(),
            _ => None,
        },
        ExprKind::Pointer(operand) => match &operand.kind {
            // A cast to a pointer uses a dedicated pointer wrapper around its i32 cast.
            ExprKind::Cast(Scalar::Int, source) => fold(source, evaluate)?.pointer(),
            _ => fold(operand, evaluate)?.pointer(),
        },
        ExprKind::Cast(scalar, operand) => {
            let value = fold(operand, evaluate)?;
            if evaluate { value.cast(*scalar) } else { Some(Integer(0)) }
        }
        ExprKind::TypedUnary(op, scalar, operand) => {
            let value = fold(operand, evaluate)?;
            if !evaluate {
                return Some(Integer(0));
            }
            if op == "!" {
                return Some(Integer(i128::from(!value.truth()?)));
            }
            if scalar.is_float() {
                let value = value.cast(*scalar)?.double()?;
                return match op.as_str() {
                    "+" => Some(Float(value)),
                    "-" => Some(Float(-value)),
                    _ => None,
                };
            }
            let value = truncate_integer(value.integer()?, *scalar);
            let result = match op.as_str() {
                "+" => value,
                "-" => -value,
                "~" => !value,
                _ => return None,
            };
            integer_result(result, *scalar).map(Integer)
        }
        ExprKind::TypedBinary(op, scalar, left, right) => {
            let left = fold(left, evaluate)?;
            if matches!(op.as_str(), "&&" | "||") {
                let and = op == "&&";
                let left = evaluate && left.truth()?;
                let take_right = evaluate && left == and;
                let right = fold(right, take_right)?;
                return Some(Integer(i128::from(if take_right { right.truth()? } else { left })));
            }
            let right = fold(right, evaluate)?;
            if !evaluate {
                return Some(Integer(0));
            }
            if scalar.is_float() {
                return floating_binary(op, *scalar, left, right);
            }
            match (left.integer(), right.integer(), op.as_str()) {
                (Some(left), Some(right), _) => fold_binary(op, *scalar, left, right).map(Integer),
                (None, Some(delta), "+") => left.add_bytes(delta as i32),
                (Some(delta), None, "+") => right.add_bytes(delta as i32),
                (None, Some(delta), "-") => left.add_bytes((delta as i32).wrapping_neg()),
                _ => None,
            }
        }
        ExprKind::TypedConditional(Some(scalar), condition, yes, no) => {
            let test = fold(condition, evaluate)?;
            let yes_selected = evaluate && test.truth()?;
            let yes = fold(yes, yes_selected)?;
            let no = fold(no, evaluate && !yes_selected)?;
            let selected = if yes_selected { yes } else { no };
            match selected {
                Integer(_) | Float(_) if evaluate => selected.cast(*scalar),
                _ => Some(selected),
            }
        }
        _ => None,
    }
}

fn floating_binary<'a>(op: &str, scalar: Scalar, left: Constant<'a>, right: Constant<'a>) -> Option<Constant<'a>> {
    macro_rules! operate {
        ($left:expr, $right:expr) => {{
            let (left, right) = ($left, $right);
            let value = match op {
                "+" => left + right,
                "-" => left - right,
                "*" => left * right,
                "/" => left / right,
                "==" => return Some(Constant::Integer(i128::from(left == right))),
                "!=" => return Some(Constant::Integer(i128::from(left != right))),
                "<" => return Some(Constant::Integer(i128::from(left < right))),
                "<=" => return Some(Constant::Integer(i128::from(left <= right))),
                ">" => return Some(Constant::Integer(i128::from(left > right))),
                ">=" => return Some(Constant::Integer(i128::from(left >= right))),
                _ => return None,
            };
            value.is_finite().then_some(Constant::Float(f64::from(value)))
        }};
    }
    if scalar == Scalar::Float {
        operate!(left.single()?, right.single()?)
    } else {
        operate!(left.double()?, right.double()?)
    }
}
