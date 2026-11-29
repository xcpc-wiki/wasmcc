use super::*;

pub(super) fn e(kind: c::ExprKind, span: Span) -> c::Expr {
    c::Expr { kind, span }
}
pub(super) fn num(n: i32, s: Span) -> c::Expr {
    e(c::ExprKind::Number(n), s)
}
pub(super) fn static_address(offset: i32, s: Span) -> c::Expr {
    e(c::ExprKind::StaticAddress(offset), s)
}
pub(super) fn var(n: &str, s: Span) -> c::Expr {
    e(c::ExprKind::Var(n.into()), s)
}
pub(super) fn call(n: &str, args: Vec<c::Expr>, s: Span) -> c::Expr {
    e(c::ExprKind::Call(n.into(), args), s)
}
pub(super) fn bin(op: &str, a: c::Expr, b: c::Expr, s: Span) -> c::Expr {
    e(c::ExprKind::TypedBinary(op.into(), c::Scalar::Int, Box::new(a), Box::new(b)), s)
}
pub(super) fn mem(a: c::Expr, s: Span) -> c::Expr {
    e(c::ExprKind::TypedMemory(c::Scalar::Int, Box::new(a)), s)
}
pub(super) fn typed_mem(a: c::Expr, t: &Ty, s: Span) -> c::Expr {
    e(c::ExprKind::TypedMemory(t.scalar(), Box::new(a)), s)
}
pub(super) fn reference_result(
    pointer: c::Expr,
    ty: Ty,
    kind: cpp::ReferenceKind,
    s: Span,
) -> (c::Expr, Ty) {
    let value = StoragePlace::Inline.value_at(pointer, &ty, s);
    let ty = if kind == cpp::ReferenceKind::Rvalue { ty.xvalue() } else { ty };
    (value, ty)
}
pub(super) fn cast(a: c::Expr, t: c::Scalar, s: Span) -> c::Expr {
    e(c::ExprKind::Cast(t, Box::new(a)), s)
}
pub(super) fn scalar_ty(t: c::Scalar) -> Ty {
    if t == c::Scalar::Int {
        Ty::Int
    } else {
        Ty::Scalar(t)
    }
}
pub(super) fn is_lvalue(value: &c::Expr) -> bool {
    matches!(
        value.kind,
        c::ExprKind::Var(_)
            | c::ExprKind::TypedMemory(_, _)
            | c::ExprKind::TypedUpdate(_, _, _, true)
    )
}
pub(super) fn address(a: c::Expr, s: Span) -> Lower<c::Expr> {
    match a.kind {
        c::ExprKind::TypedMemory(_, a) => Ok(*a),
        c::ExprKind::Var(_) => {
            Ok(e(c::ExprKind::Address(Box::new(a)), s))
        }
        c::ExprKind::TypedUpdate(delta, scalar, place, true) => {
            // Prefix updates of a simple variable keep its place so the
            // address is formed only when the surrounding expression needs it.
            let c::ExprKind::Var(name) = &place.kind else { return Err(None) };
            let pointer = e(c::ExprKind::Address(Box::new(var(name, s))), s);
            let update = e(c::ExprKind::TypedUpdate(delta, scalar, place, true), a.span);
            Ok(e(c::ExprKind::Sequence(vec![update, pointer]), s))
        }
        _ => Err(None),
    }
}
pub(super) fn assign(a: c::Expr, b: c::Expr, s: Span) -> Lower<c::Expr> {
    let a = match a.kind {
        c::ExprKind::TypedUpdate(_, scalar, _, true) => typed_mem(address(a, s)?, &scalar_ty(scalar), s),
        _ => a,
    };
    if !is_lvalue(&a) {
        return Err(None);
    }
    let scalar = if let c::ExprKind::TypedMemory(t, _) = &a.kind {
        *t
    } else {
        c::Scalar::Int
    };
    Ok(e(
        c::ExprKind::TypedAssign("=".into(), scalar, scalar, Box::new(a), Box::new(b)),
        s,
    ))
}
pub(super) fn stmt(kind: c::StmtKind, span: Span) -> c::Stmt {
    c::Stmt { kind, span }
}
pub(super) fn decl(name: String, init: c::Expr, span: Span) -> c::Stmt {
    stmt(
        c::StmtKind::Declare(vec![c::Decl {
            scalar: c::Scalar::Int,
            name,
            span,
            length: None,
            init: Some(vec![init]),
        }]),
        span,
    )
}
