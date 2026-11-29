use super::{Expr, ExprKind, Type};
use crate::{cpp::{NumberValue, number_value}, parser::Scalar};
use std::collections::HashMap;

#[derive(Clone, Copy)]
pub(in crate::cpp) enum Constant {
    Integer(i128, Scalar),
    Float(f64, Scalar),
}

impl Constant {
    pub(in crate::cpp) fn integer(self) -> Option<i128> {
        match self {
            Self::Integer(value, _) => Some(value),
            Self::Float(..) => None,
        }
    }

    fn scalar(self) -> Scalar {
        match self {
            Self::Integer(_, scalar) | Self::Float(_, scalar) => scalar,
        }
    }

    fn floating(self) -> f64 {
        match self {
            Self::Integer(value, _) => value as f64,
            Self::Float(value, _) => value,
        }
    }

    pub(in crate::cpp) fn truth(self) -> bool {
        match self {
            Self::Integer(value, _) => value != 0,
            Self::Float(value, _) => value != 0.0,
        }
    }

    pub(in crate::cpp) fn convert(self, scalar: Scalar) -> Option<Self> {
        if self.scalar() == scalar {
            return Some(self);
        }
        if scalar == Scalar::Bool {
            return Some(boolean(self.truth()));
        }
        if scalar.is_float() {
            let value = if scalar == Scalar::Float {
                match self {
                    Self::Integer(value, _) => f64::from(value as f32),
                    Self::Float(value, _) => f64::from(value as f32),
                }
            } else {
                self.floating()
            };
            return Some(Self::Float(value, scalar));
        }
        match self {
            Self::Integer(value, _) => Some(Self::Integer(narrow(value, scalar), scalar)),
            Self::Float(value, _) => {
                let value = value.trunc();
                let upper = (1_u128 << (scalar.size() * 8 - i32::from(!scalar.unsigned()))) as f64;
                let lower = if scalar.unsigned() { 0.0 } else { -upper };
                (value >= lower && value < upper).then_some(Self::Integer(value as i128, scalar))
            }
        }
    }
}

fn boolean(value: bool) -> Constant {
    Constant::Integer(i128::from(value), Scalar::Bool)
}

fn narrow(value: i128, scalar: Scalar) -> i128 {
    let end = 1_i128 << (scalar.size() * 8);
    let masked = value & (end - 1);
    if !scalar.unsigned() && masked >= end / 2 { masked - end } else { masked }
}

fn arithmetic(value: i128, scalar: Scalar) -> Option<Constant> {
    let narrowed = narrow(value, scalar);
    (scalar.unsigned() || narrowed == value).then_some(Constant::Integer(narrowed, scalar))
}

pub(in crate::cpp) trait ConstantContext {
    fn constant_variable(&mut self, name: &str) -> Option<Constant>;
    fn constant_cast_type(&mut self, ty: &Type) -> Option<Scalar>;
    fn constant_sizeof(&mut self, expr: &Expr) -> Option<i32>;
    fn constant_typeof(&mut self, _expr: &Expr) -> Option<Scalar> { None }
}

impl ConstantContext for &HashMap<String, Constant> {
    fn constant_variable(&mut self, name: &str) -> Option<Constant> {
        self.get(name).copied()
    }

    fn constant_cast_type(&mut self, ty: &Type) -> Option<Scalar> {
        if ty.reference.is_some() {
            return None;
        }
        Scalar::from_name(ty.unqualified_name())
    }

    fn constant_sizeof(&mut self, expr: &Expr) -> Option<i32> {
        match &expr.kind {
            ExprKind::SizeOfType(ty) => Some(if ty.unqualified_name().ends_with('*') {
                4
            } else {
                Scalar::from_name(ty.unqualified_name())?.size()
            }),
            ExprKind::SizeOf(value) => {
                if let ExprKind::Literal(text, kind) = &value.kind && kind == "string" {
                    return i32::try_from(text.len() + 1).ok();
                }
                Some(scalar_of(value, self)?.size())
            }
            _ => None,
        }
    }
}

fn comparison(op: &str) -> bool {
    matches!(op, "==" | "!=" | "<" | ">" | "<=" | ">=")
}

fn scalar_of(expr: &Expr, cx: &mut impl ConstantContext) -> Option<Scalar> {
    Some(match &expr.kind {
        ExprKind::Literal(_, kind) => Scalar::from_name(kind)?,
        ExprKind::Var(name) => cx.constant_variable(name).map(Constant::scalar)
            .or_else(|| cx.constant_typeof(expr))?,
        ExprKind::SizeOf(_) | ExprKind::SizeOfType(_) => Scalar::UInt,
        ExprKind::Cast(_, ty, _) => cx.constant_cast_type(ty)?,
        ExprKind::Unary(op, operand) => match op.as_str() {
            "!" => Scalar::Bool,
            "+" | "-" | "~" => scalar_of(operand, cx)?.promote(),
            _ => return cx.constant_typeof(expr),
        },
        ExprKind::Binary(op, left, right) => match op.as_str() {
            "&&" | "||" => Scalar::Bool,
            "<<" | ">>" => scalar_of(left, cx)?.promote(),
            "," => scalar_of(right, cx)?,
            op if comparison(op) => Scalar::Bool,
            _ => scalar_of(left, cx)?.common(scalar_of(right, cx)?),
        },
        ExprKind::Conditional(_, yes, no) => {
            let yes = scalar_of(yes, cx)?;
            let no = scalar_of(no, cx)?;
            if yes == no { yes } else { yes.common(no) }
        }
        _ => return cx.constant_typeof(expr),
    })
}

pub(in crate::cpp) fn evaluate(expr: &Expr, cx: &mut impl ConstantContext) -> Option<Constant> {
    match &expr.kind {
        ExprKind::Literal(text, kind) => {
            let scalar = Scalar::from_name(kind)?;
            Some(match number_value(text, kind).ok()? {
                NumberValue::Integer(value) => Constant::Integer(i128::from(value), scalar),
                NumberValue::Float(value) => Constant::Float(value, scalar),
            })
        }
        ExprKind::Var(name) => cx.constant_variable(name),
        ExprKind::SizeOf(_) | ExprKind::SizeOfType(_) => {
            Some(Constant::Integer(i128::from(cx.constant_sizeof(expr)?), Scalar::UInt))
        }
        ExprKind::Cast(_, ty, value) => evaluate(value, cx)?.convert(cx.constant_cast_type(ty)?),
        ExprKind::Unary(op, operand) => {
            let value = evaluate(operand, cx)?;
            if op == "!" { return Some(boolean(!value.truth())); }
            let scalar = value.scalar().promote();
            match (op.as_str(), value.convert(scalar)?) {
                ("+", value) => Some(value),
                ("-", Constant::Float(value, _)) => Some(Constant::Float(-value, scalar)),
                ("-", Constant::Integer(value, _)) => arithmetic(-value, scalar),
                ("~", Constant::Integer(value, _)) => Some(Constant::Integer(narrow(!value, scalar), scalar)),
                _ => None,
            }
        }
        ExprKind::Binary(op, left, right) => {
            let left = evaluate(left, cx)?;
            match op.as_str() {
                "&&" => Some(boolean(left.truth() && evaluate(right, cx)?.truth())),
                "||" => Some(boolean(left.truth() || evaluate(right, cx)?.truth())),
                "," => evaluate(right, cx),
                op => binary(op, left, evaluate(right, cx)?),
            }
        }
        ExprKind::Conditional(condition, yes, no) => {
            let selected = if evaluate(condition, cx)?.truth() { yes } else { no };
            evaluate(selected, cx)?.convert(scalar_of(expr, cx)?)
        }
        _ => None,
    }
}

fn binary(op: &str, a: Constant, b: Constant) -> Option<Constant> {
    if matches!(op, "<<" | ">>") {
        let scalar = a.scalar().promote();
        let left = a.convert(scalar)?.integer()?;
        let shift = u32::try_from(b.integer()?).ok()?;
        if shift >= scalar.size() as u32 * 8 { return None; }
        return Some(Constant::Integer(
            if op == "<<" { narrow(left << shift, scalar) } else { left >> shift }, scalar,
        ));
    }
    let scalar = a.scalar().common(b.scalar());
    match (a.convert(scalar)?, b.convert(scalar)?) {
        (Constant::Integer(a, _), Constant::Integer(b, _)) => match op {
            "+" => arithmetic(a + b, scalar),
            "-" => arithmetic(a - b, scalar),
            "*" => arithmetic(a.wrapping_mul(b), scalar),
            "/" | "%" => {
                let quotient = arithmetic(a.checked_div(b)?, scalar)?;
                if op == "/" { Some(quotient) } else { arithmetic(a % b, scalar) }
            }
            "&" => arithmetic(a & b, scalar),
            "|" => arithmetic(a | b, scalar),
            "^" => arithmetic(a ^ b, scalar),
            _ => compare(op, a, b),
        },
        (Constant::Float(a, _), Constant::Float(b, _)) => {
            if comparison(op) { return compare(op, a, b); }
            if op == "/" && b == 0.0 { return None; }
            let result = if scalar == Scalar::Float {
                f64::from(float_operation(op, a as f32, b as f32)?)
            } else {
                float_operation(op, a, b)?
            };
            result.is_finite().then_some(Constant::Float(result, scalar))
        }
        _ => unreachable!(),
    }
}

fn compare<T: PartialOrd>(op: &str, a: T, b: T) -> Option<Constant> {
    Some(boolean(match op {
        "==" => a == b,
        "!=" => a != b,
        "<" => a < b,
        "<=" => a <= b,
        ">" => a > b,
        ">=" => a >= b,
        _ => return None,
    }))
}

fn float_operation<T>(op: &str, a: T, b: T) -> Option<T>
where T: std::ops::Add<Output = T> + std::ops::Sub<Output = T> + std::ops::Mul<Output = T> + std::ops::Div<Output = T>,
{
    Some(match op {
        "+" => a + b,
        "-" => a - b,
        "*" => a * b,
        "/" => a / b,
        _ => return None,
    })
}
