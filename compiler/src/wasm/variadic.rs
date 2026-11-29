use super::*;
use crate::parser::ArgumentType;

const SLOT_BYTES: i32 = 8;

impl Generator<'_> {
    pub(super) fn call_arguments(
        &mut self,
        signature: &Signature<'_>,
        arguments: &[Expr],
        span: Span,
    ) -> Result<()> {
        let fixed = signature.params.len();
        if arguments.len() < fixed || !signature.variadic && arguments.len() != fixed
        {
            return error(
                span,
                if signature.variadic {
                    core_message!(CallVariadicArity, fixed, arguments.len())
                } else {
                    core_message!(CallArity, fixed, arguments.len())
                },
            );
        }
        for (argument, parameter) in arguments.iter().zip(signature.params) {
            self.number(argument, parameter.scalar)?;
        }
        if signature.variadic {
            let tail = &arguments[fixed..];
            let offset = self.reserve_slot(tail.len() as u64 * SLOT_BYTES as u64, SLOT_BYTES, span)?;
            for (index, argument) in tail.iter().enumerate() {
                self.variadic_slot(argument, offset + index as i32 * SLOT_BYTES)?;
            }
            self.address(offset);
        }
        Ok(())
    }

    fn variadic_slot(&mut self, argument: &Expr, offset: i32) -> Result<()> {
        self.address(offset);
        let scalar = match self.expression(argument)? {
            Value::Int | Value::Text | Value::Pointer => Scalar::Int,
            Value::Numeric(scalar) => scalar,
            Value::Void => return error(argument.span, core_message!(ExpectedVariadicNumberOrPointer)),
        };
        let promoted = scalar.default_promote();
        self.convert(scalar, promoted);
        self.store_typed(promoted);
        Ok(())
    }

    pub(super) fn va_start(&mut self, ap: &Expr, span: Span) -> Result<Value> {
        let parameter = self.variadic_parameter.ok_or_else(|| crate::Diagnostic {
            span,
            message: core_message!(VaStartOutsideVariadicBackend),
        })?;
        self.lvalue(ap)?;
        self.local_get(parameter);
        self.store();
        Ok(Value::Void)
    }

    pub(super) fn va_arg(&mut self, ap: &Expr, requested: ArgumentType) -> Result<Value> {
        // Capture the lvalue address before advancing, so an indexed cursor with
        // side effects is evaluated exactly once.
        let address = self.temp();
        let cursor = self.temp();
        self.lvalue(ap)?;
        self.local_set(address);
        self.local_get(address);
        self.load();
        self.local_set(cursor);
        self.local_get(address);
        self.local_get(cursor);
        self.constant(SLOT_BYTES);
        self.code.push(0x6a);
        self.store();
        self.local_get(cursor);
        self.load_typed(requested.scalar());
        Ok(match requested {
            ArgumentType::Pointer(_) => Value::Pointer,
            ArgumentType::VaList | ArgumentType::Scalar(Scalar::Int) => Value::Int,
            ArgumentType::Scalar(scalar) => Value::Numeric(scalar),
        })
    }
}
