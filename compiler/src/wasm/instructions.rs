use super::*;

impl Generator<'_> {
    pub(super) fn constant(&mut self, n: i32) {
        constant(&mut self.code, n);
    }
    pub(super) fn local_get(&mut self, n: u32) {
        op_index(&mut self.code, 0x20, n);
    }
    pub(super) fn local_set(&mut self, n: u32) {
        op_index(&mut self.code, 0x21, n);
    }
    pub(super) fn call(&mut self, n: u32) {
        op_index(&mut self.code, 0x10, n);
    }
    pub(super) fn address(&mut self, offset: i32) {
        self.local_get(self.base);
        self.constant(offset);
        self.code.push(0x6a);
    }
    pub(super) fn static_address(&mut self, offset: i32) {
        self.code.extend([0x23, STATIC_BASE]);
        if offset != 0 {
            self.constant(offset);
            self.code.push(0x6a);
        }
    }
    pub(super) fn load(&mut self) {
        self.code.extend([0x28, 2, 0]);
    }
    pub(super) fn store(&mut self) {
        self.code.extend([0x36, 2, 0]);
    }
    pub(super) fn load_typed(&mut self, t: Scalar) {
        self.code.extend(match t {
            Scalar::Long | Scalar::ULong => [0x29, 3, 0],
            Scalar::Float => [0x2a, 2, 0],
            Scalar::Double => [0x2b, 3, 0],
            Scalar::Short => [0x2e, 1, 0],
            Scalar::UShort => [0x2f, 1, 0],
            Scalar::SChar => [0x2c, 0, 0],
            Scalar::Char | Scalar::UChar | Scalar::Bool => [0x2d, 0, 0],
            _ => [0x28, 2, 0],
        });
    }
    pub(super) fn store_typed(&mut self, t: Scalar) {
        self.code.extend(match t {
            Scalar::Long | Scalar::ULong => [0x37, 3, 0],
            Scalar::Float => [0x38, 2, 0],
            Scalar::Double => [0x39, 3, 0],
            Scalar::Short | Scalar::UShort => [0x3b, 1, 0],
            Scalar::Char | Scalar::SChar | Scalar::UChar | Scalar::Bool => [0x3a, 0, 0],
            _ => [0x36, 2, 0],
        });
    }
    pub(super) fn number(&mut self, x: &Expr, target: Scalar) -> Result<()> {
        let value = self.expression(x)?;
        let source = match value {
            Value::Int | Value::Text | Value::Pointer => Scalar::Int,
            Value::Numeric(t) => t,
            Value::Void => return error(x.span, core_message!(ExpectedIntegerOrNumber)),
        };
        self.convert(source, target);
        Ok(())
    }
    pub(super) fn convert(&mut self, from: Scalar, to: Scalar) {
        if from == to {
            return;
        }
        if to == Scalar::Bool {
            self.test_nonzero(from);
            return;
        }
        match (from.wasm(), to.wasm()) {
            (0x7f, 0x7e) => self.code.push(if from.unsigned() { 0xad } else { 0xac }),
            (0x7f, 0x7d) => self.code.push(if from.unsigned() { 0xb3 } else { 0xb2 }),
            (0x7f, 0x7c) => self.code.push(if from.unsigned() { 0xb8 } else { 0xb7 }),
            (0x7e, 0x7f) => self.code.push(0xa7),
            (0x7e, 0x7d) => self.code.push(if from.unsigned() { 0xb5 } else { 0xb4 }),
            (0x7e, 0x7c) => self.code.push(if from.unsigned() { 0xba } else { 0xb9 }),
            (0x7d, 0x7f) => self.code.push(if to.unsigned() { 0xa9 } else { 0xa8 }),
            (0x7d, 0x7e) => self.code.push(if to.unsigned() { 0xaf } else { 0xae }),
            (0x7d, 0x7c) => self.code.push(0xbb),
            (0x7c, 0x7f) => self.code.push(if to.unsigned() { 0xab } else { 0xaa }),
            (0x7c, 0x7e) => self.code.push(if to.unsigned() { 0xb1 } else { 0xb0 }),
            (0x7c, 0x7d) => self.code.push(0xb6),
            _ => {}
        }
        match to {
            Scalar::SChar => self.code.push(0xc0),
            Scalar::Short => self.code.push(0xc1),
            Scalar::Char | Scalar::UChar | Scalar::UShort => {
                self.constant(if to == Scalar::UShort { 65535 } else { 255 });
                self.code.push(0x71);
            }
            _ => {}
        }
    }
    pub(super) fn int(&mut self, e: &Expr) -> Result<()> {
        match self.expression(e)? {
            Value::Int | Value::Pointer | Value::Text => {}
            Value::Numeric(t) if t.wasm() == 0x7f => {}
            _ => return error(e.span, core_message!(ExpectedInteger)),
        }
        Ok(())
    }
    pub(super) fn truth(&mut self, e: &Expr) -> Result<()> {
        let scalar = match self.expression(e)? {
            Value::Numeric(scalar) => scalar,
            Value::Void => return error(e.span, core_message!(VoidCondition)),
            _ => Scalar::Int,
        };
        self.test_nonzero(scalar);
        Ok(())
    }
    fn test_nonzero(&mut self, t: Scalar) {
        match t {
            Scalar::Long | Scalar::ULong => self.code.extend([0x50, 0x45]),
            Scalar::Float | Scalar::Double => {
                self.zero(t);
                self.code.push(if t == Scalar::Float { 0x5c } else { 0x62 });
            }
            _ => self.code.extend([0x45, 0x45]),
        }
    }
    pub(super) fn zero(&mut self, t: Scalar) {
        match t.wasm() {
            0x7e => self.code.extend([0x42, 0]),
            0x7d => self.code.extend([0x43, 0, 0, 0, 0]),
            0x7c => {
                self.code.push(0x44);
                self.code.extend(0f64.to_le_bytes());
            }
            _ => self.constant(0),
        }
    }
    pub(super) fn typed_binary(&mut self, op: &str, t: Scalar) {
        let unsigned = t.unsigned();
        let opcode = match t.wasm() {
            0x7e => match op {
                "+" => 0x7c,
                "-" => 0x7d,
                "*" => 0x7e,
                "/" => {
                    if unsigned {
                        0x80
                    } else {
                        0x7f
                    }
                }
                "%" => {
                    if unsigned {
                        0x82
                    } else {
                        0x81
                    }
                }
                "==" => 0x51,
                "!=" => 0x52,
                "<" => {
                    if unsigned {
                        0x54
                    } else {
                        0x53
                    }
                }
                ">" => {
                    if unsigned {
                        0x56
                    } else {
                        0x55
                    }
                }
                "<=" => {
                    if unsigned {
                        0x58
                    } else {
                        0x57
                    }
                }
                ">=" => {
                    if unsigned {
                        0x5a
                    } else {
                        0x59
                    }
                }
                "&" => 0x83,
                "|" => 0x84,
                "^" => 0x85,
                "<<" => 0x86,
                ">>" => {
                    if unsigned {
                        0x88
                    } else {
                        0x87
                    }
                }
                _ => unreachable!(),
            },
            0x7d => match op {
                "+" => 0x92,
                "-" => 0x93,
                "*" => 0x94,
                "/" => 0x95,
                "==" => 0x5b,
                "!=" => 0x5c,
                "<" => 0x5d,
                ">" => 0x5e,
                "<=" => 0x5f,
                ">=" => 0x60,
                _ => unreachable!(),
            },
            0x7c => match op {
                "+" => 0xa0,
                "-" => 0xa1,
                "*" => 0xa2,
                "/" => 0xa3,
                "==" => 0x61,
                "!=" => 0x62,
                "<" => 0x63,
                ">" => 0x64,
                "<=" => 0x65,
                ">=" => 0x66,
                _ => unreachable!(),
            },
            _ => match op {
                "/" if unsigned => 0x6e,
                "%" if unsigned => 0x70,
                "<" if unsigned => 0x49,
                ">" if unsigned => 0x4b,
                "<=" if unsigned => 0x4d,
                ">=" if unsigned => 0x4f,
                ">>" if unsigned => 0x76,
                _ => binary_opcode(op),
            },
        };
        self.code.push(opcode);
    }
}
fn binary_opcode(op: &str) -> u8 {
    match op {
        "+" => 0x6a,
        "-" => 0x6b,
        "*" => 0x6c,
        "/" => 0x6d,
        "%" => 0x6f,
        "==" => 0x46,
        "!=" => 0x47,
        "<" => 0x48,
        ">" => 0x4a,
        "<=" => 0x4c,
        ">=" => 0x4e,
        "&" => 0x71,
        "|" => 0x72,
        "^" => 0x73,
        "<<" => 0x74,
        ">>" => 0x75,
        _ => unreachable!(),
    }
}
