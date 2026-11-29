use super::*;

impl Generator<'_> {
    pub(super) fn statement(&mut self, s: &Stmt) -> Result<()> {
        match &s.kind {
            StmtKind::Sequence(body) => {
                for s in body {
                    self.statement(s)?;
                }
            }
            StmtKind::Block(body) => {
                let slots = self.slot_cursor;
                self.scopes.push(HashMap::new());
                for s in body {
                    self.statement(s)?;
                }
                self.scopes.pop();
                self.slot_cursor = slots;
            }
            StmtKind::Declare(decls) => {
                for d in decls {
                    self.declaration(d)?;
                }
            }
            StmtKind::Expr(e) => {
                if self.expression(e)? != Value::Void {
                    self.code.push(0x1a);
                }
            }
            StmtKind::Empty => {}
            StmtKind::If(c, yes, no) => {
                self.truth(c)?;
                self.code.extend([0x04, 0x40]);
                self.labels.push(Label::Other);
                self.statement(yes)?;
                if let Some(no) = no {
                    self.code.push(0x05);
                    self.statement(no)?;
                }
                self.labels.pop();
                self.code.push(0x0b);
            }
            StmtKind::Switch(cases) => {
                let slots = self.slot_cursor;
                self.scopes.push(HashMap::new());
                self.code.extend([0x02, 0x40]);
                self.labels.push(Label::Break);
                // Branch out of the selected arm's entry block; subsequent arms
                // remain in the same scope and execute through normal fallthrough.
                for _ in cases {
                    self.code.extend([0x02, 0x40]);
                    self.labels.push(Label::Other);
                }
                for (i, (condition, _)) in cases.iter().enumerate() {
                    self.truth(condition)?;
                    op_index(&mut self.code, 0x0d, i as u32);
                }
                op_index(&mut self.code, 0x0c, cases.len() as u32);
                for (_, body) in cases {
                    self.code.push(0x0b);
                    self.labels.pop();
                    for statement in body {
                        self.statement(statement)?;
                    }
                }
                self.code.push(0x0b);
                self.labels.pop();
                self.scopes.pop();
                self.slot_cursor = slots;
            }
            StmtKind::While(c, body) => self.loop_body(Some(c), None, body)?,
            StmtKind::Do(body, condition) => {
                self.code.extend([0x02, 0x40, 0x03, 0x40, 0x02, 0x40]);
                self.labels
                    .extend([Label::Break, Label::Other, Label::Continue]);
                self.statement(body)?;
                self.labels.pop();
                self.code.push(0x0b);
                self.truth(condition)?;
                op_index(&mut self.code, 0x0d, 0);
                self.code.extend([0x0b, 0x0b]);
                self.labels.pop();
                self.labels.pop();
            }
            StmtKind::For(init, c, step, body) => {
                let slots = self.slot_cursor;
                self.scopes.push(HashMap::new());
                self.statement(init)?;
                self.loop_body(c.as_ref(), step.as_ref(), body)?;
                self.scopes.pop();
                self.slot_cursor = slots;
            }
            StmtKind::Return(e) => {
                match (self.is_void, e) {
                    (true, None) => {}
                    (false, Some(e)) => {
                        self.number(e, self.scalar)?;
                        self.local_set(self.result);
                    }
                    _ => {
                        return error(
                            s.span,
                            if self.is_void {
                                core_message!(VoidReturnValue)
                            } else {
                                core_message!(MissingIntegerReturn)
                            },
                        );
                    }
                }
                self.local_get(self.base);
                self.code.extend([0x24, 0]);
                if !self.is_void {
                    self.local_get(self.result);
                }
                self.code.push(0x0f);
            }
            StmtKind::Break | StmtKind::Continue => {
                let label = if matches!(s.kind, StmtKind::Break) {
                    Label::Break
                } else {
                    Label::Continue
                };
                let depth = match self.labels.iter().rev().position(|l| *l == label) {
                    Some(n) => n,
                    None => return error(s.span, core_message!(LoopControlOutsideLoop)),
                };
                op_index(&mut self.code, 0x0c, depth as u32);
            }
        }
        Ok(())
    }
    fn declaration(&mut self, d: &Decl) -> Result<()> {
        let layout = match d.length {
            Some(ArrayBound::Layout(layout)) => Some(layout),
            Some(ArrayBound::Expression(_) | ArrayBound::Incomplete) => unreachable!(),
            None => None,
        };
        let offset = self.declare_typed(&d.name, d.span, layout, d.scalar)?;
        let Some(init) = &d.init else {
            return Ok(());
        };
        let width = d.scalar.size();
        let (length, bytes) = layout.map_or((1, width), |array| (array.length, array.bytes));
        let initialized = init.len();
        for (i, e) in init.iter().enumerate() {
            self.address(offset + i as i32 * width);
            self.number(e, d.scalar)?;
            self.store_typed(d.scalar);
        }
        // An explicit array initializer zero-fills its remaining elements.
        if length - initialized > 8 {
            self.address(offset + initialized as i32 * width);
            self.constant(0);
            self.constant(bytes - initialized as i32 * width);
            self.code.extend([0xfc, 0x0b, 0x00]); // memory.fill
        } else {
            for i in initialized..length {
                self.address(offset + i as i32 * width);
                self.zero(d.scalar);
                self.store_typed(d.scalar);
            }
        }
        Ok(())
    }
    fn loop_body(
        &mut self,
        condition: Option<&Expr>,
        step: Option<&Expr>,
        body: &Stmt,
    ) -> Result<()> {
        self.code.extend([0x02, 0x40, 0x03, 0x40]);
        self.labels.push(Label::Break);
        self.labels.push(Label::Other);
        if let Some(c) = condition {
            self.truth(c)?;
            self.code.push(0x45);
            op_index(&mut self.code, 0x0d, 1);
        }
        self.code.extend([0x02, 0x40]);
        self.labels.push(Label::Continue);
        self.statement(body)?;
        self.labels.pop();
        self.code.push(0x0b);
        if let Some(e) = step {
            if self.expression(e)? != Value::Void {
                self.code.push(0x1a);
            }
        }
        op_index(&mut self.code, 0x0c, 0);
        self.code.extend([0x0b, 0x0b]);
        self.labels.pop();
        self.labels.pop();
        Ok(())
    }
}
