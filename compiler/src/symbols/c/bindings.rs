use super::super::{OccurrenceRole, SourceRange};
use super::{
    completion::CompletionSnapshot,
    declarations::{Declaration, function_definition, same_span},
};
use crate::{
    Span,
    lexer::Token,
    parser::{ArrayBound, Expr, ExprKind, FileItem, SourceDecl, SourceStmt, StmtKind, TranslationUnit},
};

pub(super) struct Selected<'a> {
    pub(super) name: &'a str,
    pub(super) definition: SourceRange,
    pub(super) occurrence: SourceRange,
    pub(super) declaration: Declaration<'a>,
}

pub(super) struct Occurrences<'a> {
    pub(super) name: &'a str,
    pub(super) definition: Span,
    pub(super) ranges: Vec<SourceRange>,
    pub(super) ambiguous: bool,
    pub(super) include_declarations: bool,
}

pub(super) struct Binding<'a> {
    pub(super) name: &'a str,
    pub(super) definition: Option<(SourceRange, Declaration<'a>)>,
    initialized_global: bool,
}

pub(super) struct Bindings<'a> {
    target: Span,
    pub(super) scopes: Vec<Vec<Binding<'a>>>,
    pub(super) result: Option<Selected<'a>>,
    // Only occurrence queries allocate occurrence storage. Definition and hover
    // still resolve just the selected token and render just its declaration.
    pub(super) occurrences: Option<Occurrences<'a>>,
    pub(super) completion: Option<CompletionSnapshot<'a>>,
    pub(super) semantic: Option<Vec<super::super::SemanticToken>>,
}

impl<'a> Bindings<'a> {
    pub(super) fn new(target: Span) -> Self {
        Self {
            target,
            scopes: vec![vec![]],
            result: None,
            occurrences: None,
            completion: None,
            semantic: None,
        }
    }

    pub(super) fn translation_unit(&mut self, unit: &'a TranslationUnit, tokens: &[Token]) {
        self.register_functions(unit, tokens);
        self.visit_declarations(unit, tokens);
    }

    pub(super) fn register_functions(&mut self, unit: &'a TranslationUnit, tokens: &[Token]) {
        for item in &unit.items {
            let FileItem::Function(function) = item else { continue };
            // Resolve the original name token after the complete return type.
            let Some(declaration) = function_definition(function, tokens) else {
                continue;
            };
            self.register(
                &function.name,
                declaration.span,
                Declaration::Function(function),
            );
        }
    }

    pub(super) fn visit_declarations(&mut self, unit: &'a TranslationUnit, tokens: &[Token]) {
        // Functions retain their forward-definition catalog for editor recovery.
        // File-scope objects become visible only after their declarator.
        for item in &unit.items {
            let function = match item {
                FileItem::Object(file) => {
                    self.variable_declaration(&file.declaration, Declaration::FileObject(file));
                    continue;
                }
                FileItem::Function(function) => function,
            };
            if let Some(declaration) = function_definition(function, tokens) {
                self.occurrence(
                    &function.name,
                    declaration.span,
                    OccurrenceRole::Declaration,
                );
            }
            self.scopes.push(vec![]);
            for param in &function.params {
                self.declare(&param.name, param.span, Declaration::Parameter(param));
            }
            // Parameters and the outermost function block share one C scope.
            if let Some(body) = &function.body {
                if let StmtKind::Block(statements) = &body.kind {
                    self.statements(statements);
                } else {
                    self.statement(body);
                }
            }
            self.scopes.pop();
        }
    }

    pub(super) fn at_target(&self, span: Span) -> bool {
        same_span(self.target, span)
    }

    fn register(&mut self, name: &'a str, span: Span, declaration: Declaration<'a>) {
        let initialized = matches!(declaration, Declaration::FileObject(file) if file.declaration.init.is_some());
        let scope = self.scopes.last_mut().unwrap();
        if let Some(existing) = scope.iter_mut().find(|binding| binding.name == name) {
            if let (Some((_, Declaration::Function(previous))), Declaration::Function(next)) =
                (&existing.definition, declaration)
            {
                if previous.can_redeclare(next) {
                    if previous.body.is_none() && next.body.is_some() {
                        existing.definition = Some((
                            SourceRange {
                                span,
                                length: name.len(),
                            },
                            declaration,
                        ));
                    }
                    return;
                }
            }
            if let (Some((_, Declaration::FileObject(previous))), Declaration::FileObject(next)) =
                (&existing.definition, declaration)
                && previous.can_redeclare(next)
                && !(existing.initialized_global && initialized)
            {
                // Use the first declaration as the stable identity of this object.
                existing.initialized_global |= initialized;
                return;
            }
            // A repeated declaration in the same scope is not a new shadowing
            // scope. Do not pick either declaration for subsequent references.
            if let Some(occurrences) = &mut self.occurrences {
                if existing.definition.as_ref().is_some_and(|(definition, _)| {
                    same_span(definition.span, occurrences.definition)
                }) {
                    // Even a selection before the duplicate cannot reliably
                    // identify this binding in the current document.
                    occurrences.ambiguous = true;
                }
            }
            existing.definition = None;
        } else {
            scope.push(Binding {
                name,
                initialized_global: initialized,
                definition: Some((
                    SourceRange {
                        span,
                        length: name.len(),
                    },
                    declaration,
                )),
            });
        }
    }

    fn declare(&mut self, name: &'a str, span: Span, declaration: Declaration<'a>) {
        self.register(name, span, declaration);
        self.occurrence(name, span, OccurrenceRole::Declaration);
    }

    fn variable_declaration(&mut self, decl: &'a SourceDecl, declaration: Declaration<'a>) {
        if let Some(ArrayBound::Expression(bound)) = &decl.length {
            self.expression(bound);
        }
        self.declare(&decl.name, decl.span, declaration);
        for initializer in decl.init.iter().flatten() {
            self.expression(initializer);
        }
    }

    fn reference(&mut self, name: &str, span: Span) {
        self.occurrence(name, span, OccurrenceRole::Reference);
    }

    fn occurrence(&mut self, name: &str, span: Span, role: OccurrenceRole) {
        let at_target = self.at_target(span);
        let collect = self
            .occurrences
            .as_ref()
            .is_some_and(|occurrences| occurrences.name == name);
        if !at_target && !collect && self.semantic.is_none() {
            return;
        }
        let binding = self
            .scopes
            .iter()
            .rev()
            .find_map(|scope| scope.iter().find(|binding| binding.name == name));
        // An ambiguous inner declaration still hides outer names.
        let selected = binding.and_then(|binding| {
            binding
                .definition
                .as_ref()
                .filter(|(definition, declaration)| declaration.visible_at(definition.span, span))
                .map(|(definition, declaration)| (binding.name, definition, declaration))
        });
        if let (Some(tokens), Some((_, _, declaration))) = (&mut self.semantic, selected) {
            use super::super::semantic::{FUNCTION, PARAMETER, VARIABLE};
            let kind = match declaration {
                Declaration::Variable(_) | Declaration::FileObject(_) => VARIABLE,
                Declaration::Parameter(_) => PARAMETER,
                Declaration::Function(_) => FUNCTION,
            };
            tokens.push(super::super::SemanticToken {
                range: SourceRange {
                    span,
                    length: name.len(),
                },
                kind,
            });
        }
        if let (Some(occurrences), Some((_, definition, _))) = (&mut self.occurrences, selected) {
            if same_span(occurrences.definition, definition.span)
                && (occurrences.include_declarations || matches!(role, OccurrenceRole::Reference))
            {
                occurrences.ranges.push(SourceRange {
                    span,
                    length: name.len(),
                });
            }
        }
        if at_target {
            self.result = selected.map(|(name, definition, declaration)| Selected {
                name,
                definition: definition.clone(),
                occurrence: SourceRange {
                    span,
                    length: name.len(),
                },
                declaration: *declaration,
            });
        }
    }

    fn statements(&mut self, statements: &'a [SourceStmt]) {
        for statement in statements {
            self.statement(statement);
        }
    }

    fn scoped_statement(&mut self, statement: &'a SourceStmt) {
        self.scopes.push(vec![]);
        self.statement(statement);
        self.scopes.pop();
    }

    fn statement(&mut self, statement: &'a SourceStmt) {
        match &statement.kind {
            StmtKind::Block(statements) => {
                self.scopes.push(vec![]);
                self.statements(statements);
                self.scopes.pop();
            }
            StmtKind::Sequence(statements) => self.statements(statements),
            StmtKind::Declare(declarations) => {
                for declaration in declarations {
                    self.variable_declaration(declaration, Declaration::Variable(declaration));
                }
            }
            StmtKind::Expr(expression) => self.expression(expression),
            StmtKind::If(condition, yes, no) => {
                self.expression(condition);
                self.scoped_statement(yes);
                if let Some(no) = no {
                    self.scoped_statement(no);
                }
            }
            StmtKind::While(condition, body) => {
                self.expression(condition);
                self.scoped_statement(body);
            }
            StmtKind::Do(body, condition) => {
                self.scoped_statement(body);
                self.expression(condition);
            }
            StmtKind::For(initializer, condition, step, body) => {
                self.scopes.push(vec![]);
                self.statement(initializer);
                if let Some(condition) = condition {
                    self.expression(condition);
                }
                if let Some(step) = step {
                    self.expression(step);
                }
                self.scoped_statement(body);
                self.scopes.pop();
            }
            StmtKind::Return(expression) => {
                if let Some(expression) = expression {
                    self.expression(expression);
                }
            }
            StmtKind::Switch(cases) => {
                for (condition, body) in cases {
                    self.expression(condition);
                    self.statements(body);
                }
            }
            StmtKind::Empty | StmtKind::Break | StmtKind::Continue => {}
        }
    }

    fn expression(&mut self, expression: &'a Expr) {
        match &expression.kind {
            ExprKind::Var(name) => {
                self.completion_expression(name, expression.span);
                self.reference(name, expression.span);
            }
            ExprKind::Call(name, arguments) => {
                // A local/parameter can hide a function name even when calling
                // it would subsequently be rejected by semantic analysis.
                // sizeof retains its operand for source queries, but its
                // private parsed intrinsic is not a source-level reference.
                if name != "<sizeof>" && !name.starts_with("__builtin_va_") {
                    self.completion_expression(name, expression.span);
                    self.reference(name, expression.span);
                }
                for argument in arguments {
                    self.expression(argument);
                }
            }
            ExprKind::Index(left, right)
            | ExprKind::Binary(_, left, right)
            | ExprKind::Assign(_, left, right)
            | ExprKind::TypedBinary(_, _, left, right)
            | ExprKind::TypedAssign(_, _, _, left, right)
            | ExprKind::VaCopy(left, right) => {
                self.expression(left);
                self.expression(right);
            }
            ExprKind::Unary(_, operand)
            | ExprKind::Update(_, operand, _)
            | ExprKind::Cast(_, operand)
            | ExprKind::SourceCast(_, operand)
            | ExprKind::Discard(operand)
            | ExprKind::TypedUnary(_, _, operand)
            | ExprKind::TypedMemory(_, operand)
            | ExprKind::TypedUpdate(_, _, operand, _)
            | ExprKind::Address(operand)
            | ExprKind::Pointer(operand)
            | ExprKind::VaArg(operand, _)
            | ExprKind::SourceVaArg(operand, _)
            | ExprKind::VaStart(operand)
            | ExprKind::VaEnd(operand) => {
                self.expression(operand);
            }
            ExprKind::Sequence(expressions) => {
                for expression in expressions {
                    self.expression(expression);
                }
            }
            ExprKind::Conditional(condition, yes, no)
            | ExprKind::TypedConditional(_, condition, yes, no) => {
                self.expression(condition);
                self.expression(yes);
                self.expression(no);
            }
            ExprKind::IndirectCall(callee, arguments, _, _, _) => {
                self.expression(callee);
                for argument in arguments {
                    self.expression(argument);
                }
            }
            ExprKind::FunctionAddress(name) => self.reference(name, expression.span),
            ExprKind::Number(_)
            | ExprKind::Long(_)
            | ExprKind::Float32(_)
            | ExprKind::Float(_)
            | ExprKind::Text(_)
            | ExprKind::SizeofType(_)
            | ExprKind::StaticAddress(_) => {}
        }
    }
}
