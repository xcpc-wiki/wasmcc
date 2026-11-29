mod calls;
mod expressions;
mod objects;
mod static_values;
mod variadic;

use super::*;
use std::collections::HashMap;
use objects::{FileLayout, FileScope};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Type {
    Number(Scalar),
    Array(Scalar, ArrayLayout, bool),
    IncompleteArray(Scalar, bool),
    Pointer(Option<Scalar>, bool),
    VaList,
    Text(usize),
    Void,
}
impl Type {
    #[cfg(feature = "lsp")]
    fn name(self) -> String {
        fn scalar(scalar: Scalar) -> &'static str {
            if scalar == Scalar::Bool { "_Bool" } else { scalar.name() }
        }
        match self {
            Self::Number(ty) => scalar(ty).into(),
            Self::Array(ty, layout, constant) => format!(
                "{}{}[{}]",
                if constant { "const " } else { "" },
                scalar(ty),
                layout.length
            ),
            Self::IncompleteArray(ty, constant) => format!(
                "{}{}[]",
                if constant { "const " } else { "" },
                scalar(ty)
            ),
            Self::Pointer(ty, constant) => format!("{}{}*", if constant { "const " } else { "" }, ty.map_or("void", scalar)),
            Self::VaList => "va_list".into(),
            Self::Text(length) => format!("char[{length}]"),
            Self::Void => "void".into(),
        }
    }
    fn number(self, span: Span) -> Result<Scalar> {
        match self {
            Self::Number(scalar) => Ok(scalar),
            _ => error(span, core_message!(ExpectedNumber)),
        }
    }
    fn condition(self, span: Span) -> Result<()> {
        if matches!(self, Self::Void | Self::VaList) {
            error(span, core_message!(InvalidCondition))
        } else {
            Ok(())
        }
    }
    fn size(self, span: Span) -> Result<i32> {
        match self {
            Self::Number(scalar) => Ok(scalar.size()),
            Self::Array(_, layout, _) => Ok(layout.bytes),
            Self::IncompleteArray(..) => error(span, core_message!(SizeofIncompleteArray)),
            Self::Text(length) => Ok(length as i32),
            Self::Pointer(_, _) | Self::VaList => Ok(4),
            Self::Void => error(span, core_message!(SizeofVoid)),
        }
    }
    fn source(source: SourceType) -> Self {
        match source.argument {
            ArgumentType::Scalar(scalar) => Self::Number(scalar),
            ArgumentType::Pointer(pointee) => Self::Pointer(pointee, source.pointee_const),
            ArgumentType::VaList => Self::VaList,
        }
    }
    fn decay(self) -> Self {
        match self {
            Self::Array(scalar, _, constant) | Self::IncompleteArray(scalar, constant) => {
                Self::Pointer(Some(scalar), constant)
            }
            Self::Text(_) => Self::Pointer(Some(Scalar::Char), false),
            _ => self,
        }
    }
    fn physical(self, span: Span) -> Result<Scalar> {
        match self {
            Self::Number(scalar) => Ok(scalar),
            Self::Pointer(_, _) | Self::VaList => Ok(Scalar::Int),
            _ => error(span, core_message!(ExpectedScalar)),
        }
    }
}
struct Signature {
    result: Type,
    params: Vec<Type>,
    variadic: bool,
    declared: Span,
    defined: bool,
    native: Option<&'static crate::stdlib::Declaration>,
}
struct LocalBinding {
    ty: Type,
    constant: bool,
    last_parameter: bool,
}
struct Lower<'a> {
    signatures: &'a HashMap<String, Signature>,
    scopes: Vec<HashMap<String, LocalBinding>>,
    file_scope: &'a FileScope<'a>,
    static_offsets: Option<&'a [Option<i32>]>,
    unevaluated: bool,
    variadic: bool,
    return_type: Type,
    #[cfg(feature = "lsp")]
    operator_queries: Option<&'a mut crate::symbols::operators::Queries>,
}

pub(super) fn lower(unit: TranslationUnit) -> Result<CompiledUnit> {
    lower_impl(unit, #[cfg(feature = "lsp")] None)
}

pub(super) fn lower_impl(
    mut unit: TranslationUnit,
    #[cfg(feature = "lsp")] mut operator_queries: Option<&mut crate::symbols::operators::Queries>,
) -> Result<CompiledUnit> {
    let mut signatures = HashMap::new();
    for item in &unit.items {
        let FileItem::Function(function) = item else { continue };
        let defined = function.body.is_some();
        if crate::stdlib::is_private(&function.name) {
            return error(
                function.span,
                core_message!(ReservedFunctionName, function.name),
            );
        }
        if function.name == "main"
            && (!function.result.is_some_and(|ty| ty.argument == ArgumentType::Scalar(Scalar::Int))
                || !function.params.is_empty()
                || function.variadic)
        {
            return error(function.span, core_message!(ExpectedMain));
        }
        let mut signature = Signature {
            result: function.result.map_or(Type::Void, Type::source),
            params: function
                .params
                .iter()
                .map(|param| Type::source(param.ty))
                .collect(),
            variadic: function.variadic,
            declared: function.span,
            defined,
            native: None,
        };
        if let Some(existing) = signatures.get_mut(&function.name) {
            let existing: &mut Signature = existing;
            if existing.result != signature.result
                || existing.params != signature.params
                || existing.variadic != signature.variadic
                || existing.defined && defined
            {
                return error(
                    function.span,
                    core_message!(ConflictingFunction, function.name),
                );
            }
            existing.defined |= defined;
        } else {
            signature.native = crate::stdlib::lookup(&function.name)?;
            signatures.insert(function.name.clone(), signature);
        }
    }
    for (name, signature) in &mut signatures {
        if signature.defined {
            signature.native = None;
            continue;
        }
        if let Some(native) = signature.native {
            if signature.result != calls::native_type(native.result)
                || signature.variadic != native.variadic
                || signature.params
                    != native
                        .parameters
                        .iter()
                        .map(|ty| calls::native_type(*ty))
                        .collect::<Vec<_>>()
            {
                return error(
                    signature.declared,
                    core_message!(ConflictingLibraryFunction, name),
                );
            }
        }
    }
    let FileLayout { bindings, offsets, end } = objects::layout(
        &mut unit.items,
        &signatures,
        #[cfg(feature = "lsp")]
        operator_queries.as_deref_mut(),
    )?;
    let mut bindings = bindings.into_iter();
    let mut file_scope = FileScope::new();
    let mut initializers = vec![];
    let mut functions = vec![];
    for item in &mut unit.items {
        match item {
            FileItem::Object(file) => {
                let binding = bindings.next().unwrap();
                let declaration = &mut file.declaration;
                let name = declaration.name.as_str();
                let incomplete_in_initializer = declaration.init.is_some()
                    && matches!(declaration.length, Some(ArrayBound::Incomplete))
                    && !file_scope.get(name).is_some_and(|prior| matches!(prior.ty, Type::Array(..)));
                if incomplete_in_initializer {
                    let ty = Type::IncompleteArray(
                        declaration.ty.argument.scalar(), declaration.ty.constant,
                    );
                    file_scope.insert(name, objects::FileBinding { ty, ..binding });
                } else {
                    file_scope.insert(name, binding);
                }
                if let Some(init) = &mut declaration.init {
                    let mut lower = Lower::new(
                        &signatures, &file_scope, Some(&offsets),
                        #[cfg(feature = "lsp")]
                        operator_queries.as_deref_mut(),
                    );
                    lower.initialize_object(
                        binding.ty, offsets[binding.index].unwrap(), declaration.span,
                        init, &mut initializers,
                    )?;
                }
                if incomplete_in_initializer {
                    file_scope.insert(name, binding);
                }
            }
            FileItem::Function(function) => {
                let Some(body) = function.body.take() else { continue };
                let mut lower = Lower::new(
                    &signatures, &file_scope, Some(&offsets),
                    #[cfg(feature = "lsp")]
                    operator_queries.as_deref_mut(),
                );
                functions.push(lower.lower_function(function, body)?);
            }
        }
    }
    Ok(CompiledUnit { functions, static_end: end, initializers })
}

impl<'a> Lower<'a> {
    fn new(
        signatures: &'a HashMap<String, Signature>,
        file_scope: &'a FileScope<'a>,
        static_offsets: Option<&'a [Option<i32>]>,
        #[cfg(feature = "lsp")] operator_queries: Option<&'a mut crate::symbols::operators::Queries>,
    ) -> Self {
        Self {
            signatures,
            scopes: vec![],
            file_scope,
            static_offsets,
            unevaluated: false,
            variadic: false,
            return_type: Type::Void,
            #[cfg(feature = "lsp")]
            operator_queries,
        }
    }

    fn lower_function(&mut self, function: &mut SourceFunction, body: SourceStmt) -> Result<Function> {
        self.scopes.push(HashMap::new());
        self.variadic = function.variadic;
        self.return_type = function.result.map_or(Type::Void, Type::source);
        let last_index = function.params.len().checked_sub(1);
        let params = std::mem::take(&mut function.params)
            .into_iter()
            .enumerate()
            .map(|(index, SourceParameter { name, span, ty })| {
                self.declare(&name, span, Type::source(ty), ty.constant, Some(index) == last_index)?;
                Ok(Parameter { name, span, scalar: ty.argument.scalar() })
            })
            .collect::<Result<_>>()?;
        // The backend shares the outer function block with its parameters.
        let body = match body {
            Stmt { kind: StmtKind::Block(statements), span } => Stmt {
                kind: StmtKind::Block(self.statements(statements)?),
                span,
            },
            body => self.statement(body)?,
        };
        Ok(Function {
            scalar: function.result.map_or(Scalar::Int, |ty| ty.argument.scalar()),
            name: std::mem::take(&mut function.name),
            span: function.span,
            params,
            is_void: function.result.is_none(),
            variadic: function.variadic,
            body,
        })
    }

    fn declare(
        &mut self, name: &str, span: Span, ty: Type, constant: bool, last_parameter: bool,
    ) -> Result<()> {
        let scope = self.scopes.last_mut().unwrap();
        if scope.contains_key(name) {
            return error(span, core_message!(DuplicateVariable, name));
        }
        scope.insert(name.into(), LocalBinding { ty, constant, last_parameter });
        Ok(())
    }

    fn local_binding(&self, name: &str) -> Option<&LocalBinding> {
        self.scopes.iter().rev().find_map(|scope| scope.get(name))
    }

    fn binding(&self, name: &str) -> Option<(Type, bool, Option<usize>)> {
        self.local_binding(name)
            .map(|binding| (binding.ty, binding.constant, None))
            .or_else(|| self.file_scope.get(name).map(|b| (b.ty, b.constant, Some(b.index))))
    }

    fn statements(&mut self, statements: Vec<SourceStmt>) -> Result<Vec<Stmt>> {
        statements.into_iter().map(|statement| self.statement(statement)).collect()
    }

    fn statement(&mut self, statement: SourceStmt) -> Result<Stmt> {
        let Stmt { kind, span } = statement;
        let kind = match kind {
            StmtKind::Block(body) => {
                self.scopes.push(HashMap::new());
                let body = self.statements(body)?;
                self.scopes.pop();
                StmtKind::Block(body)
            }
            StmtKind::Sequence(body) => StmtKind::Sequence(self.statements(body)?),
            StmtKind::Declare(declarations) => StmtKind::Declare(
                declarations.into_iter()
                    .map(|declaration| self.declaration(declaration))
                    .collect::<Result<_>>()?,
            ),
            StmtKind::Expr(mut expression) => {
                self.expression(&mut expression)?;
                StmtKind::Expr(expression)
            }
            StmtKind::If(mut condition, yes, no) => {
                self.condition(&mut condition)?;
                let yes = Box::new(self.statement(*yes)?);
                let no = no.map(|no| self.statement(*no).map(Box::new)).transpose()?;
                StmtKind::If(condition, yes, no)
            }
            StmtKind::While(mut condition, body) => {
                self.condition(&mut condition)?;
                StmtKind::While(condition, Box::new(self.statement(*body)?))
            }
            StmtKind::Do(body, mut condition) => {
                let body = Box::new(self.statement(*body)?);
                self.condition(&mut condition)?;
                StmtKind::Do(body, condition)
            }
            StmtKind::For(init, mut condition, mut step, body) => {
                self.scopes.push(HashMap::new());
                let init = Box::new(self.statement(*init)?);
                if let Some(condition) = &mut condition {
                    self.condition(condition)?;
                }
                if let Some(step) = &mut step {
                    self.expression(step)?;
                }
                let body = Box::new(self.statement(*body)?);
                self.scopes.pop();
                StmtKind::For(init, condition, step, body)
            }
            StmtKind::Return(mut value) => {
                match (self.return_type, &mut value) {
                    (Type::Void, None) => {}
                    (Type::Void, Some(_)) => return error(span, core_message!(VoidReturnValue)),
                    (_, None) => return error(span, core_message!(MissingReturnValue)),
                    (expected, Some(value)) => {
                        let actual = self.expression(value)?;
                        self.compatible(expected, actual, value)?;
                    }
                }
                StmtKind::Return(value)
            }
            StmtKind::Switch(cases) => {
                self.scopes.push(HashMap::new());
                let cases = cases.into_iter().map(|(mut condition, body)| {
                    self.condition(&mut condition)?;
                    Ok((condition, self.statements(body)?))
                }).collect::<Result<_>>()?;
                self.scopes.pop();
                StmtKind::Switch(cases)
            }
            StmtKind::Empty => StmtKind::Empty,
            StmtKind::Break => StmtKind::Break,
            StmtKind::Continue => StmtKind::Continue,
        };
        Ok(Stmt { kind, span })
    }

    fn declaration(&mut self, declaration: SourceDecl) -> Result<Decl> {
        let SourceDecl { ty: source, name, span, length, mut init } = declaration;
        let scalar = source.argument.scalar();
        let (ty, length) = match length {
            Some(ArrayBound::Expression(mut bound)) => {
                let ty = self.expression(&mut bound)?;
                let length = match ty {
                    Type::Number(scalar) if !scalar.is_float() => {
                        calls::integer_constant(&bound).filter(|&value| value > 0)
                    }
                    _ => None,
                }
                .ok_or_else(|| crate::Diagnostic {
                    span: bound.span,
                    message: core_message!(InvalidArrayLength),
                })?;
                let layout = ArrayLayout::local(length as u64, scalar, span)?;
                if let Some(init) = &mut init {
                    if scalar.is_char()
                        && let [Expr {
                            kind: ExprKind::Text(text),
                            span,
                        }] = init.as_slice()
                    {
                        if text.len() > layout.length {
                            return error(*span, core_message!(ArrayStringTooLong));
                        }
                        let span = *span;
                        *init = text
                            .bytes()
                            .map(|byte| Expr { span, kind: ExprKind::Number(i32::from(byte)) })
                            .collect();
                    } else if init.len() > layout.length {
                        return error(span, core_message!(TooManyInitializers));
                    }
                }
                (Type::Array(scalar, layout, source.constant), Some(ArrayBound::Layout(layout)))
            }
            Some(ArrayBound::Layout(_) | ArrayBound::Incomplete) => unreachable!(),
            None => (Type::source(source), None),
        };
        self.declare(&name, span, ty, source.constant, false)?;
        let expected = match ty {
            Type::Array(scalar, _, _) => Type::Number(scalar),
            _ => ty,
        };
        for value in init.iter_mut().flatten() {
            let actual = self.expression(value)?;
            self.compatible(expected, actual, value)?;
        }
        Ok(Decl { scalar, name, span, length, init })
    }

    fn condition(&mut self, expression: &mut Expr) -> Result<()> {
        self.expression(expression)?.condition(expression.span)
    }
    fn lvalue_type(&mut self, expression: &mut Expr) -> Result<Type> {
        let (ty, constant) = self.expression_with_const(expression)?;
        if constant {
            return error(expression.span, core_message!(NotWritable));
        }
        if !matches!(
            expression.kind,
            ExprKind::Var(_) | ExprKind::TypedMemory(_, _)
        ) {
            return error(expression.span, core_message!(ExpectedLvalue));
        }
        ty.physical(expression.span)?;
        Ok(ty)
    }
}
fn integer_only(op: &str, scalar: Scalar, span: Span) -> Result<()> {
    if scalar.is_float() && matches!(op, "%" | "&" | "|" | "^" | "<<" | ">>" | "~") {
        error(span, core_message!(IntegerOperandsOnly, op))
    } else {
        Ok(())
    }
}
