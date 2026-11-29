use super::*;

impl Generator<'_> {
    fn exit_return(&mut self) {
        self.local_get(self.base);
        self.code.extend([0x24, 0]);
        if !self.is_void {
            if self.main {
                self.code.extend([0x23, 3]);
            } else {
                self.zero(self.scalar);
            }
        }
        self.code.push(0x0f);
    }
    pub(super) fn function_call(&mut self, name: &str, args: &[Expr], span: Span) -> Result<Value> {
        if let Some(signature) = self.signatures.get(name) {
            self.call_arguments(signature, args, span)?;
            self.call(signature.index);
            return Ok(self.finish_call((!signature.is_void).then_some(signature.scalar)));
        }
        if name == "__builtin_exit" {
            if args.len() != 1 {
                return error(span, core_message!(ExitArity));
            }
            self.number(&args[0], Scalar::Int)?;
            self.code.extend([0x24, 3]);
            self.constant(1);
            self.code.extend([0x24, 2]);
            self.exit_return();
            self.constant(0);
            return Ok(Value::Int);
        }
        if name == "__builtin_trap" {
            self.code.push(0x00);
            self.constant(0);
            return Ok(Value::Int);
        }
        if name == "__builtin_zero" {
            if args.len() != 2 {
                return error(span, core_message!(ZeroArity));
            }
            self.number(&args[0], Scalar::Int)?;
            self.constant(0);
            self.number(&args[1], Scalar::Int)?;
            self.code.extend([0xfc, 0x0b, 0x00]); // memory.fill
            self.constant(0);
            return Ok(Value::Int);
        }
        if let Some((input, output, opcode)) = match name {
            "__builtin_f32_from_bits" => Some((Scalar::UInt, Scalar::Float, 0xbe)),
            "__builtin_f64_bits" => Some((Scalar::Double, Scalar::ULong, 0xbd)),
            "__builtin_f64_from_bits" => Some((Scalar::ULong, Scalar::Double, 0xbf)),
            _ => None,
        } {
            if args.len() != 1 {
                return error(span, core_message!(ReinterpretArity));
            }
            self.number(&args[0], input)?;
            self.code.push(opcode);
            return Ok(Value::Numeric(output));
        }
        if name == "__builtin_stdio_address" && args.is_empty() {
            self.static_address(0);
            return Ok(Value::Int);
        }
        if args.len() == 3 {
            let opcode = match name {
                "__builtin_copy_bytes" => Some(&[0xfc, 0x0a, 0, 0][..]),
                "__builtin_fill_bytes" => Some(&[0xfc, 0x0b, 0][..]),
                _ => None,
            };
            if let Some(opcode) = opcode {
                for arg in args {
                    self.int(arg)?;
                }
                self.code.extend_from_slice(opcode);
                self.constant(0);
                return Ok(Value::Int);
            }
        }
        if matches!(
            name,
            "__builtin_sqrt" | "__builtin_floor" | "__builtin_ceil"
        ) {
            if args.len() != 1 {
                return error(span, core_message!(FloatBuiltinArity));
            }
            self.number(&args[0], Scalar::Double)?;
            self.code.push(match name {
                "__builtin_sqrt" => 0x9f,
                "__builtin_floor" => 0x9c,
                _ => 0x9b,
            });
            return Ok(Value::Numeric(Scalar::Double));
        }
        if name == "__builtin_deallocate" {
            if args.len() != 1 {
                return error(span, core_message!(BuiltinArity, name, 1));
            }
            self.int(&args[0])?;
            self.call(self.signatures.len() as u32 + 1);
            return Ok(Value::Int);
        }
        if matches!(
            name,
            "__builtin_allocate" | "__builtin_try_allocate_raw" | "__builtin_allocate_array"
        ) {
            let array = name == "__builtin_allocate_array";
            let arity = if array { 2 } else { 1 };
            if args.len() != arity {
                return error(span, core_message!(BuiltinArity, name, arity));
            }
            if array {
                for arg in args {
                    self.number(arg, Scalar::UInt)?;
                    self.code.push(0xad); // i64.extend_i32_u
                }
                self.code.push(0x7e); // i64.mul: a product of two u32s fits u64.
            } else {
                self.number(&args[0], Scalar::ULong)?;
            }
            let allocate = self.signatures.len() as u32;
            if name == "__builtin_try_allocate_raw" {
                self.call(allocate + 3);
            } else {
                let size = self.temp_typed(Scalar::ULong);
                let pointer = self.temp();
                op_index(&mut self.code, 0x22, size);
                self.call(allocate);
                op_index(&mut self.code, 0x22, pointer);
                self.constant(0);
                self.local_get(size);
                self.code.extend([0xa7, 0xfc, 0x0b, 0]); // i32.wrap_i64; memory.fill
                self.local_get(pointer);
            }
            return Ok(Value::Int);
        }
        if name == "__builtin_load" {
            if args.len() != 1 {
                return error(span, core_message!(ReadArity));
            }
            self.int(&args[0])?;
            self.load();
            return Ok(Value::Int);
        }
        if name == "__builtin_store" {
            if args.len() != 2 {
                return error(span, core_message!(WriteArity));
            }
            self.int(&args[0])?;
            self.int(&args[1])?;
            self.store();
            self.constant(0);
            return Ok(Value::Int);
        }
        error(span, core_message!(UndefinedFunction, name))
    }
    pub(super) fn finish_call(&mut self, scalar: Option<Scalar>) -> Value {
        let result = scalar.map(|scalar| {
            let local = self.temp_typed(scalar);
            self.local_set(local);
            local
        });
        self.code.extend([0x23, 2, 0x04, 0x40]);
        self.exit_return();
        self.code.push(0x0b);
        if let Some(local) = result {
            self.local_get(local);
        }
        match scalar {
            None => Value::Void,
            Some(Scalar::Int) => Value::Int,
            Some(scalar) => Value::Numeric(scalar),
        }
    }
}
