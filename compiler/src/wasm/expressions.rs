use super::*;

impl Generator<'_> {
    pub(super) fn lvalue(&mut self, e: &Expr) -> Result<()> {
        match &e.kind {
            ExprKind::TypedMemory(_, address) => self.int(address)?,
            ExprKind::Var(name) => {
                let v = self.variable(name, e.span)?;
                if v.array {
                    return error(e.span, core_message!(ArrayAssignment));
                }
                self.address(v.offset);
            }
            _ => return error(e.span, core_message!(ExpectedLvalue)),
        }
        Ok(())
    }
    pub(super) fn expression(&mut self, e: &Expr) -> Result<Value> {
        match &e.kind {
            ExprKind::VaStart(ap) => return self.va_start(ap, e.span),
            ExprKind::VaArg(ap, requested) => return self.va_arg(ap, *requested),
            ExprKind::VaCopy(destination, source) => {
                self.lvalue(destination)?;
                self.int(source)?;
                self.store();
                return Ok(Value::Void);
            }
            ExprKind::VaEnd(ap) => {
                self.lvalue(ap)?;
                self.constant(0);
                self.store();
                return Ok(Value::Void);
            }
            ExprKind::Long(n) => {
                self.code.push(0x42);
                encoding::sleb64(&mut self.code, *n);
                return Ok(Value::Numeric(Scalar::Long));
            }
            ExprKind::Float32(n) => {
                self.code.push(0x43);
                self.code.extend(n.to_le_bytes());
                return Ok(Value::Numeric(Scalar::Float));
            }
            ExprKind::Float(n) => {
                self.code.push(0x44);
                self.code.extend(n.to_le_bytes());
                return Ok(Value::Numeric(Scalar::Double));
            }
            ExprKind::Cast(t, x) => {
                self.number(x, *t)?;
                return Ok(if *t == Scalar::Int {
                    Value::Int
                } else {
                    Value::Numeric(*t)
                });
            }
            ExprKind::Discard(x) => {
                let constant = match &x.kind {
                    ExprKind::Number(_) | ExprKind::Long(_) | ExprKind::Float32(_) | ExprKind::Float(_) => true,
                    ExprKind::Cast(_, operand) => {
                        matches!(operand.kind, ExprKind::Number(_) | ExprKind::Long(_))
                    }
                    _ => false,
                };
                if !constant && self.expression(x)? != Value::Void {
                    self.code.push(0x1a);
                }
                return Ok(Value::Void);
            }
            ExprKind::TypedMemory(t, a) => {
                self.int(a)?;
                self.load_typed(*t);
                return Ok(if *t == Scalar::Int {
                    Value::Int
                } else {
                    Value::Numeric(*t)
                });
            }
            ExprKind::TypedBinary(op, t, a, b) => {
                if op == "&&" || op == "||" {
                    self.truth(a)?;
                    self.code.extend([0x04, 0x7f]);
                    self.labels.push(Label::Other);
                    if op == "&&" {
                        self.truth(b)?;
                        self.code.push(0x05);
                        self.constant(0);
                    } else {
                        self.constant(1);
                        self.code.push(0x05);
                        self.truth(b)?;
                    }
                    self.code.push(0x0b);
                    self.labels.pop();
                    return Ok(Value::Int);
                }
                self.number(a, *t)?;
                self.number(b, *t)?;
                self.typed_binary(op, *t);
                return Ok(
                    if matches!(op.as_str(), "==" | "!=" | "<" | ">" | "<=" | ">=") {
                        Value::Int
                    } else {
                        Value::Numeric(*t)
                    },
                );
            }
            ExprKind::TypedUnary(op, t, x) => {
                match op.as_str() {
                    "!" => {
                        self.truth(x)?;
                        self.code.push(0x45);
                        return Ok(Value::Int);
                    }
                    "-" => {
                        if t.is_float() {
                            self.number(x, *t)?;
                            self.code.push(if *t == Scalar::Float { 0x8c } else { 0x9a });
                        } else {
                            self.zero(*t);
                            self.number(x, *t)?;
                            self.typed_binary("-", *t);
                        }
                    }
                    "~" => {
                        self.number(x, *t)?;
                        if t.wasm() == 0x7e {
                            self.code.extend([0x42, 0x7f]);
                        } else {
                            self.constant(-1);
                        }
                        self.typed_binary("^", *t);
                    }
                    _ => self.number(x, *t)?,
                }
                return Ok(Value::Numeric(*t));
            }
            ExprKind::TypedAssign(op, t, calculation, left, right) => {
                let addr = self.temp();
                let value = self.temp_typed(*t);
                self.lvalue(left)?;
                self.local_set(addr);
                if op != "=" {
                    self.local_get(addr);
                    self.load_typed(*t);
                    self.convert(*t, *calculation);
                }
                self.number(right, *calculation)?;
                if op != "=" {
                    self.typed_binary(op.trim_end_matches('='), *calculation);
                }
                self.convert(*calculation, *t);
                self.local_set(value);
                self.local_get(addr);
                self.local_get(value);
                self.store_typed(*t);
                self.local_get(value);
                return Ok(Value::Numeric(*t));
            }
            ExprKind::TypedUpdate(delta, t, x, prefix) => {
                let addr = self.temp();
                let old = self.temp_typed(*t);
                let new = self.temp_typed(*t);
                self.lvalue(x)?;
                self.local_set(addr);
                self.local_get(addr);
                self.load_typed(*t);
                self.local_set(old);
                let calculation = t.promote();
                self.local_get(old);
                self.convert(*t, calculation);
                self.constant(*delta);
                self.convert(Scalar::Int, calculation);
                self.typed_binary("+", calculation);
                self.convert(calculation, *t);
                self.local_set(new);
                self.local_get(addr);
                self.local_get(new);
                self.store_typed(*t);
                self.local_get(if *prefix { new } else { old });
                return Ok(Value::Numeric(*t));
            }
            ExprKind::TypedConditional(result, condition, yes, no) => {
                self.truth(condition)?;
                self.code.extend([0x04, result.map_or(0x40, Scalar::wasm)]);
                self.labels.push(Label::Other);
                for (index, branch) in [yes, no].into_iter().enumerate() {
                    if index == 1 {
                        self.code.push(0x05);
                    }
                    if let Some(t) = result {
                        self.number(branch, *t)?;
                    } else if self.expression(branch)? != Value::Void {
                        self.code.push(0x1a);
                    }
                }
                self.code.push(0x0b);
                self.labels.pop();
                return Ok(result.map_or(Value::Void, Value::Numeric));
            }
            ExprKind::Pointer(x) => {
                self.int(x)?;
                return Ok(Value::Pointer);
            }
            ExprKind::Address(value) => {
                if let ExprKind::Var(n) = &value.kind {
                    let v = self.variable(n, e.span)?;
                    self.address(v.offset);
                } else {
                    self.lvalue(value)?;
                }
            }
            ExprKind::Sequence(values) => {
                for (i, value) in values.iter().enumerate() {
                    let ty = self.expression(value)?;
                    if i + 1 == values.len() {
                        return Ok(ty);
                    }
                    if ty != Value::Void {
                        self.code.push(0x1a);
                    }
                }
                self.constant(0);
            }
            ExprKind::Number(n) => self.constant(*n),
            ExprKind::StaticAddress(offset) => self.static_address(*offset),
            ExprKind::Text(s) => {
                let offset = self.data.string(s)?;
                self.static_address(offset);
                return Ok(Value::Text);
            }
            ExprKind::Var(name) => {
                let v = self.variable(name, e.span)?;
                self.address(v.offset);
                self.load_typed(v.scalar);
                if v.scalar != Scalar::Int {
                    return Ok(Value::Numeric(v.scalar));
                }
            }
            ExprKind::Index(..)
            | ExprKind::SourceCast(..)
            | ExprKind::SourceVaArg(..)
            | ExprKind::SizeofType(..)
            | ExprKind::Conditional(..)
            | ExprKind::Unary(..)
            | ExprKind::Binary(..)
            | ExprKind::Assign(..)
            | ExprKind::Update(..) => unreachable!("source expressions must be lowered before code generation"),
            ExprKind::FunctionAddress(name) => {
                let signature = self.signatures.get(name.as_str()).ok_or_else(|| crate::Diagnostic {
                    span: e.span,
                    message: core_message!(UndefinedFunction, name),
                })?;
                if signature.variadic {
                    return error(e.span, core_message!(UnsupportedVariadicPointer));
                }
                self.constant((signature.index + 1) as i32);
            }
            ExprKind::IndirectCall(callee, args, params, result, is_void) => {
                let result = (!is_void).then_some(*result);
                let index = if let Some(signature) = self.signatures.values().find(|sig| {
                    !sig.variadic
                        && (!sig.is_void).then_some(sig.scalar) == result
                        && sig.params.iter().map(|p| p.scalar).eq(params.iter().copied())
                }) {
                    signature.index
                } else {
                    let index = self.indirect_types.iter().position(|sig| sig.params == *params && sig.result == result)
                        .unwrap_or_else(|| {
                            let index = self.indirect_types.len();
                            self.indirect_types.push(IndirectSignature { params: params.clone(), result });
                            index
                        });
                    (self.signatures.len() + index) as u32
                };
                for (arg, ty) in args.iter().zip(params) {
                    self.number(arg, *ty)?;
                }
                self.int(callee)?;
                self.code.push(0x11);
                uleb(&mut self.code, FUNCTION_TYPE_BASE + index);
                self.code.push(0);
                return Ok(self.finish_call(result));
            }
            ExprKind::Call(name, args) => return self.function_call(name, args, e.span),
        }
        Ok(Value::Int)
    }
}
