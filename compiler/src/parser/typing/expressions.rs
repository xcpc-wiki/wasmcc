use super::*;

impl Lower<'_> {
    pub(super) fn expression(&mut self, expression: &mut Expr) -> Result<Type> {
        self.expression_with_const(expression).map(|(ty, _)| ty)
    }

    pub(super) fn expression_with_const(&mut self, expression: &mut Expr) -> Result<(Type, bool)> {
        #[cfg(feature = "lsp")]
        if self.operator_queries.is_some() {
            let type_operand = match expression.kind {
                ExprKind::SizeofType(ty) => Some(Type::source(ty).name()),
                _ => None,
            };
            self.operator_queries.as_mut().unwrap().begin(expression, type_operand);
            let result = self.expression_inner(expression);
            self.operator_queries.as_mut().unwrap().end(result.as_ref().ok().map(|(ty, _)| ty.name()));
            return result;
        }
        self.expression_inner(expression)
    }

    fn expression_inner(&mut self, expression: &mut Expr) -> Result<(Type, bool)> {
        let span = expression.span;
        let kind = std::mem::replace(&mut expression.kind, ExprKind::Number(0));
        let mut constant_lvalue = false;
        let (kind, ty) = match kind {
            ExprKind::Number(value) => (ExprKind::Number(value), Type::Number(Scalar::Int)),
            ExprKind::Long(value) => (ExprKind::Long(value), Type::Number(Scalar::Long)),
            ExprKind::Float32(value) => (ExprKind::Float32(value), Type::Number(Scalar::Float)),
            ExprKind::Float(value) => (ExprKind::Float(value), Type::Number(Scalar::Double)),
            ExprKind::Text(value) => {
                let length = value.len() + 1;
                (ExprKind::Text(value), Type::Text(length))
            }
            ExprKind::Var(name) => {
                let Some((ty, constant, index)) = self.binding(&name) else {
                    if self.signatures.get(&name).is_some_and(|signature| signature.variadic) {
                        return error(span, core_message!(UnsupportedVariadicPointer));
                    }
                    return error(span, core_message!(UndeclaredVariable, name));
                };
                constant_lvalue = constant;
                let offset = match (index, self.static_offsets) {
                    (Some(index), Some(offsets)) => {
                        let offset = offsets[index];
                        if offset.is_none() && !self.unevaluated {
                            return error(span, core_message!(UndefinedObject, name));
                        }
                        offset
                    }
                    _ => None,
                };
                let array = matches!(ty, Type::Array(..) | Type::IncompleteArray(..));
                let kind = match (array, offset) {
                    (true, Some(offset)) => ExprKind::Pointer(Box::new(Expr {
                        span, kind: ExprKind::StaticAddress(offset),
                    })),
                    (true, None) => ExprKind::Pointer(Box::new(Expr {
                        span,
                        kind: ExprKind::Address(Box::new(Expr { span, kind: ExprKind::Var(name) })),
                    })),
                    (false, Some(offset)) => ExprKind::TypedMemory(
                        ty.physical(span)?, Box::new(Expr { span, kind: ExprKind::StaticAddress(offset) }),
                    ),
                    (false, None) => ExprKind::Var(name),
                };
                (kind, ty)
            }
            ExprKind::Index(mut base, mut index) => {
                let (scalar, constant) = match self.expression(&mut base)? {
                    Type::Array(scalar, _, constant)
                    | Type::IncompleteArray(scalar, constant)
                    | Type::Pointer(Some(scalar), constant) => (scalar, constant),
                    Type::Text(_) => (Scalar::Char, true),
                    _ => return error(base.span, core_message!(CannotSubscript)),
                };
                if self.expression(&mut index)?.number(index.span)?.is_float() {
                    return error(index.span, core_message!(NonIntegerSubscript));
                }
                constant_lvalue = constant;
                let address = indexed_address(base, index, scalar.size(), span);
                (
                    ExprKind::TypedMemory(scalar, Box::new(address)),
                    Type::Number(scalar),
                )
            }
            // Integer literals with a width or signedness suffix can be
            // parsed with their representation cast already in place.
            ExprKind::Cast(scalar, operand) => (ExprKind::Cast(scalar, operand), Type::Number(scalar)),
            ExprKind::SourceCast(source, mut operand) => {
                let actual = self.expression(&mut operand)?;
                let target = Type::source(source);
                match (target, actual) {
                    (Type::Number(_), Type::Number(_)) => {}
                    (Type::Pointer(..), Type::Number(source)) if !source.is_float() => {}
                    (
                        Type::Pointer(_, _),
                        Type::Pointer(_, _)
                        | Type::Array(_, _, _)
                        | Type::IncompleteArray(..)
                        | Type::Text(_),
                    ) => {}
                    (
                        Type::Number(target),
                        Type::Pointer(_, _) | Type::Array(..) | Type::IncompleteArray(..) | Type::Text(_),
                    ) if !target.is_float() => {}
                    _ => return error(span, core_message!(InvalidCast)),
                }
                let cast = ExprKind::Cast(source.argument.scalar(), operand);
                // A pointer cast shares i32's runtime representation, but is
                // not itself an integer constant expression.
                let kind = if matches!(target, Type::Pointer(..)) {
                    ExprKind::Pointer(Box::new(Expr { span, kind: cast }))
                } else {
                    cast
                };
                (kind, target)
            }
            ExprKind::Discard(mut operand) => {
                self.expression(&mut operand)?;
                (ExprKind::Discard(operand), Type::Void)
            }
            ExprKind::Unary(op, mut operand) if op == "&" => {
                let (ty, constant) = self.expression_with_const(&mut operand)?;
                if let Type::Array(scalar, _, constant) | Type::IncompleteArray(scalar, constant) = ty {
                    (operand.kind, Type::Pointer(Some(scalar), constant))
                } else {
                    if !matches!(operand.kind, ExprKind::Var(_) | ExprKind::TypedMemory(_, _)) {
                        return error(operand.span, core_message!(ExpectedLvalue));
                    }
                    let scalar = ty.physical(operand.span)?;
                    let address = Expr {
                        span,
                        kind: ExprKind::Address(operand),
                    };
                    (
                        ExprKind::Pointer(Box::new(address)),
                        Type::Pointer(Some(scalar), constant),
                    )
                }
            }
            ExprKind::Unary(op, mut operand) if op == "*" => {
                let (scalar, constant) = match self.expression(&mut operand)? {
                    Type::Pointer(Some(scalar), constant)
                    | Type::Array(scalar, _, constant)
                    | Type::IncompleteArray(scalar, constant) => (scalar, constant),
                    Type::Text(_) => (Scalar::Char, true),
                    _ => return error(span, core_message!(CannotDereference)),
                };
                constant_lvalue = constant;
                (ExprKind::TypedMemory(scalar, operand), Type::Number(scalar))
            }
            ExprKind::Unary(op, mut operand) => {
                let ty = self.expression(&mut operand)?;
                let scalar = if op == "!" {
                    ty.condition(operand.span)?;
                    Scalar::Int
                } else {
                    let scalar = ty.number(operand.span)?.promote();
                    integer_only(&op, scalar, span)?;
                    scalar
                };
                (
                    ExprKind::TypedUnary(op, scalar, operand),
                    Type::Number(scalar),
                )
            }
            ExprKind::Binary(op, mut left, mut right) => {
                let left_type = self.expression(&mut left)?.decay();
                let right_type = self.expression(&mut right)?.decay();
                if matches!(op.as_str(), "&&" | "||") {
                    left_type.condition(left.span)?;
                    right_type.condition(right.span)?;
                    (
                        ExprKind::TypedBinary(op, Scalar::Int, left, right),
                        Type::Number(Scalar::Int),
                    )
                } else if matches!(left_type, Type::Pointer(..)) || matches!(right_type, Type::Pointer(..)) {
                    pointer_binary(op, (left_type, left), (right_type, right), span)?
                } else {
                    let lhs = left_type.number(left.span)?;
                    let rhs = right_type.number(right.span)?;
                    let scalar = if matches!(op.as_str(), "<<" | ">>") {
                        integer_only(&op, rhs, span)?;
                        lhs.promote()
                    } else {
                        lhs.common(rhs)
                    };
                    integer_only(&op, scalar, span)?;
                    let comparison = matches!(op.as_str(), "==" | "!=" | "<" | ">" | "<=" | ">=");
                    (
                        ExprKind::TypedBinary(op, scalar, left, right),
                        Type::Number(if comparison { Scalar::Int } else { scalar }),
                    )
                }
            }
            ExprKind::Conditional(mut condition, mut yes, mut no) => {
                self.condition(&mut condition)?;
                let yes_type = self.expression(&mut yes)?.decay();
                let no_type = self.expression(&mut no)?.decay();
                let ty = match (yes_type, no_type) {
                    (Type::Number(left), Type::Number(right)) => Type::Number(left.common(right)),
                    (Type::Void, Type::Void) => Type::Void,
                    (Type::Pointer(_, _), _) if calls::null_pointer_constant(no_type, &no) => {
                        yes_type
                    }
                    (_, Type::Pointer(_, _)) if calls::null_pointer_constant(yes_type, &yes) => {
                        no_type
                    }
                    (Type::Pointer(left, left_const), Type::Pointer(right, right_const))
                        if left == right || left.is_none() || right.is_none() =>
                    {
                        Type::Pointer(if left == right { left } else { None }, left_const || right_const)
                    }
                    _ => return error(span, core_message!(IncompatibleConditional)),
                };
                let scalar = if ty == Type::Void { None } else { Some(ty.physical(span)?) };
                (ExprKind::TypedConditional(scalar, condition, yes, no), ty)
            }
            ExprKind::Sequence(mut values) => {
                let mut ty = Type::Void;
                for value in &mut values {
                    ty = self.expression(value)?;
                }
                (ExprKind::Sequence(values), ty.decay())
            }
            ExprKind::Assign(op, mut left, mut right) => {
                let target = self.lvalue_type(&mut left)?;
                let scalar = target.physical(left.span)?;
                let actual = self.expression(&mut right)?;
                let calculation = if op == "=" {
                    self.compatible(target, actual, &right)?;
                    scalar
                } else if let Type::Pointer(pointee, _) = target {
                    if let Some(element) = pointee
                        && matches!(op.as_str(), "+=" | "-=")
                        && is_integer(actual)
                    {
                        right = scale_index(right, element.size());
                        Scalar::Int
                    } else {
                        return error(span, core_message!(InvalidPointerOperands, op));
                    }
                } else if matches!(target, Type::Number(_)) {
                    self.compatible(target, actual, &right)?;
                    let rhs = actual.physical(right.span)?;
                    if matches!(op.as_str(), "<<=" | ">>=") {
                        integer_only(op.trim_end_matches('='), rhs, span)?;
                        scalar.promote()
                    } else {
                        scalar.common(rhs)
                    }
                } else {
                    return error(span, core_message!(UnsupportedCompoundAssignment));
                };
                integer_only(op.trim_end_matches('='), calculation, span)?;
                (
                    ExprKind::TypedAssign(op, scalar, calculation, left, right),
                    target,
                )
            }
            ExprKind::Update(op, mut operand, prefix) => {
                let target = self.lvalue_type(&mut operand)?;
                let (scalar, step) = match target {
                    Type::Pointer(Some(element), _) => (Scalar::Int, element.size()),
                    Type::Pointer(None, _) => {
                        return error(span, core_message!(InvalidPointerOperands, op));
                    }
                    _ => (target.number(operand.span)?, 1),
                };
                let delta = if op == "++" { step } else { -step };
                (ExprKind::TypedUpdate(delta, scalar, operand, prefix), target)
            }
            ExprKind::Call(name, mut args) if name == "<sizeof>" => {
                if args.len() != 1 {
                    return error(span, core_message!(SizeofArity));
                }
                let previous = std::mem::replace(&mut self.unevaluated, true);
                let ty = self.expression(&mut args[0]);
                self.unevaluated = previous;
                let ty = ty?;
                let bytes = ty.size(span)?;
                (
                    ExprKind::Cast(
                        Scalar::UInt,
                        Box::new(Expr { span, kind: ExprKind::Number(bytes) }),
                    ),
                    Type::Number(Scalar::UInt),
                )
            }
            ExprKind::SizeofType(source) => (
                ExprKind::Cast(
                    Scalar::UInt,
                    Box::new(Expr { span, kind: ExprKind::Number(source.argument.scalar().size()) }),
                ),
                Type::Number(Scalar::UInt),
            ),
            ExprKind::SourceVaArg(mut ap, requested) => {
                self.va_destination(&mut ap)?;
                (ExprKind::VaArg(ap, requested.argument), Type::source(requested))
            }
            ExprKind::Call(name, args)
                if matches!(
                    name.as_str(),
                    "__builtin_va_start" | "__builtin_va_copy" | "__builtin_va_end"
                ) =>
            {
                (self.va_intrinsic(&name, args, span)?, Type::Void)
            }
            ExprKind::Call(name, mut args) => {
                let ty = self.call(&name, &mut args, span)?;
                let target = self
                    .signatures
                    .get(&name)
                    .and_then(|signature| signature.native)
                    .map(|native| native.runtime_name().to_owned())
                    .unwrap_or(name);
                (ExprKind::Call(target, args), ty)
            }
            _ => return error(span, core_message!(UnsupportedCNode)),
        };
        expression.kind = kind;
        Ok((ty, constant_lvalue))
    }
}

fn is_integer(ty: Type) -> bool {
    matches!(ty, Type::Number(scalar) if !scalar.is_float())
}

fn pointer_binary(
    op: String,
    (left_type, left): (Type, Box<Expr>),
    (right_type, right): (Type, Box<Expr>),
    span: Span,
) -> Result<(ExprKind, Type)> {
    let result_int = Type::Number(Scalar::Int);
    let equality = matches!(op.as_str(), "==" | "!=");
    let ordered = matches!(op.as_str(), "<" | ">" | "<=" | ">=");
    match (left_type, right_type) {
        (Type::Pointer(Some(element), _), ty)
            if matches!(op.as_str(), "+" | "-") && is_integer(ty) =>
        {
            Ok((
                ExprKind::TypedBinary(op, Scalar::Int, left, scale_index(right, element.size())),
                left_type,
            ))
        }
        (ty, Type::Pointer(Some(element), _)) if op == "+" && is_integer(ty) => Ok((
            ExprKind::TypedBinary(op, Scalar::Int, scale_index(left, element.size()), right),
            right_type,
        )),
        (Type::Pointer(Some(element), _), Type::Pointer(Some(other), _))
            if op == "-" && element == other =>
        {
            // Linear memory is at most 1 GiB, so a valid byte difference fits in i32.
            let difference = ExprKind::TypedBinary(op, Scalar::Int, left, right);
            let size = element.size();
            let elements = if size == 1 {
                difference
            } else {
                ExprKind::TypedBinary(
                    "/".into(),
                    Scalar::Int,
                    Box::new(Expr { span, kind: difference }),
                    Box::new(Expr { span, kind: ExprKind::Number(size) }),
                )
            };
            Ok((elements, result_int))
        }
        (Type::Pointer(a, _), Type::Pointer(b, _))
            if (equality && (a == b || a.is_none() || b.is_none()))
                || (ordered && a.is_some() && a == b) =>
        {
            Ok((ExprKind::TypedBinary(op, Scalar::UInt, left, right), result_int))
        }
        (Type::Pointer(..), ty) if equality && calls::null_pointer_constant(ty, &right) => {
            Ok((ExprKind::TypedBinary(op, Scalar::UInt, left, right), result_int))
        }
        (ty, Type::Pointer(..)) if equality && calls::null_pointer_constant(ty, &left) => {
            Ok((ExprKind::TypedBinary(op, Scalar::UInt, left, right), result_int))
        }
        _ => error(span, core_message!(InvalidPointerOperands, op)),
    }
}
