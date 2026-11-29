use super::super::type_queries::TypeQueries;
use super::*;
use std::collections::HashSet;

/// Lower only to the compiler's typed C AST. In particular this never checks
/// for main, invokes the Wasm backend, or compiles embedded runtime functions.
pub(in crate::cpp) fn query_types(
    program: &cpp::Program,
    metadata: &cpp::SymbolMetadata,
) -> TypeQueries {
    query_types_mode(program, metadata, false)
}

pub(in crate::cpp) fn query_operators(
    program: &cpp::Program,
    metadata: &cpp::SymbolMetadata,
) -> TypeQueries {
    query_types_mode(program, metadata, true)
}

fn query_types_mode(
    program: &cpp::Program,
    metadata: &cpp::SymbolMetadata,
    operators: bool,
) -> TypeQueries {
    let Ok(mut lowerer) = compilation::catalog(program) else {
        return TypeQueries::default();
    };
    lowerer.type_queries = Some(TypeQueries::with_metadata(program, metadata));
    if operators { lowerer.type_queries.as_mut().unwrap().enable_operators(program, metadata); }
    lowerer.vars = vec![HashMap::new()];
    lowerer.storage = vec![ScopeStorage::default()];
    lowerer.lifetimes = vec![vec![]];
    // Register explicit global types before lowering initializers, as compile
    // does. Failed declarations do not prevent independent functions working.
    for declaration in &program.globals {
        lowerer.query_global_context(program, declaration);
        if let Ok(mut ty) = lowerer.declared(&declaration.ty) {
            if ty == Ty::Auto {
                continue;
            }
            if !declaration.dims.is_empty() {
                let Ok(dimensions) = lowerer.dimensions(declaration) else {
                    continue;
                };
                ty = Ty::Array(Box::new(ty), dimensions);
            }
            for name in &declaration.names {
                if let Some(value) = lowerer.constant_initializer(declaration, &ty) {
                    lowerer.constants.insert(name.clone(), value);
                }
                lowerer.globals.insert(name.clone(), (None, ty.clone()));
            }
        }
    }
    for declaration in &program.globals {
        if program
            .extern_globals
            .contains(&(declaration.span.line, declaration.span.column))
        {
            continue;
        }
        lowerer.query_global_context(program, declaration);
        lowerer.vars = vec![HashMap::new()];
        lowerer.storage = vec![ScopeStorage::default()];
        lowerer.lifetimes = vec![vec![]];
        lowerer.owned_temporaries.clear();
        if lowerer
            .declarations(std::slice::from_ref(declaration), declaration.span)
            .is_ok()
        {
            for name in &declaration.names {
                if let Ok(ty) = lowerer.lookup(name) {
                    lowerer.globals.insert(name.clone(), (None, ty));
                }
            }
        }
    }
    // Non-template class methods also have concrete contexts without a call.
    for class in &program.classes {
        if !class.generics.is_empty() {
            continue;
        }
        lowerer.definition_span = class.methods.first().map(|f| f.span);
        if let Ok(layout) = lowerer.layout(&class.name) {
            for method in layout.methods.into_values().flatten() {
                if class
                    .methods
                    .iter()
                    .any(|f| f.span.line == method.span.line && f.span.column == method.span.column)
                {
                    lowerer.pending.push((method, Some(class.name.clone()), 0));
                }
            }
        }
    }
    let mut visited = HashSet::new();
    while let Some((function, owner, depth)) = lowerer.pending.pop() {
        if !visited.insert((function.name.clone(), owner.clone()))
            || lowerer.source_span(&function, owner.as_deref()).is_none()
            || matches!(
                function.body.kind,
                cpp::StmtKind::Empty | cpp::StmtKind::Deleted | cpp::StmtKind::Defaulted
            )
        {
            continue;
        }
        lowerer.template_depth = depth;
        // Each function resets its lexical state. A failure retains already
        // established declaration facts but cannot produce an inferred return.
        if lowerer.function(&function, owner).is_err() {
            lowerer
                .type_queries
                .as_mut()
                .unwrap()
                .returned(function.span, None);
        }
    }
    lowerer.type_queries.take().unwrap()
}

impl Lowerer {
    fn query_global_context(&mut self, program: &cpp::Program, declaration: &cpp::Decl) {
        self.span = declaration.span;
        self.definition_span = Some(declaration.span);
        self.owner = None;
        self.namespace = qualified_scope(&declaration.names[0]).unwrap_or("").into();
        self.usings = vec![
            program
                .global_usings
                .get(&(declaration.span.line, declaration.span.column))
                .cloned()
                .unwrap_or_default(),
        ];
    }

    pub(super) fn record_declaration(&mut self, declaration: &cpp::Decl) {
        if self.definition_span.is_none()
            || self.type_queries.is_none()
            || declaration.names.len() != 1
        {
            return;
        }
        let Ok(ty) = self.lookup(&declaration.names[0]) else {
            return;
        };
        let pointers = if declaration.ty.name.trim_end_matches('*') == "auto" {
            Some(declaration.ty.name.len() - "auto".len())
        } else {
            self.type_queries
                .as_ref()
                .unwrap()
                .auto_parameter_pointers(declaration.span)
        };
        let replacement = if let Some(pointers) = pointers {
            let Some(mut value) = type_name(&ty.value()) else {
                return;
            };
            let suffix = value.len().saturating_sub(pointers);
            if value.as_bytes()[suffix..].iter().all(|&byte| byte == b'*')
                && pointers <= value.len()
            {
                value.truncate(suffix);
                Some(value)
            } else {
                None
            }
        } else {
            None
        };
        self.type_queries
            .as_mut()
            .unwrap()
            .variable(declaration.span, type_name(&ty), replacement);
    }

    pub(super) fn record_return(&mut self, function: &cpp::Function) {
        if self.definition_span.is_some() {
            if let Some(queries) = &mut self.type_queries {
                let ty = if queries.recovered_body(function.body.span) {
                    None
                } else {
                    type_name(&self.result)
                };
                queries.returned(function.span, ty);
            }
        }
    }
}

pub(super) fn type_name(ty: &Ty) -> Option<String> {
    Some(match ty {
        Ty::Auto | Ty::FunctionSet(_) | Ty::Init(_) => return None,
        Ty::Ref(inner, kind) => format!("{}{}", type_name(inner)?, kind.suffix()),
        Ty::Const(inner) => {
            let name = type_name(inner)?;
            if matches!(inner.as_ref(), Ty::Pointer(_)) { format!("{name} const") } else { format!("const {name}") }
        }
        Ty::Xvalue(inner) => type_name(inner)?,
        Ty::Pointer(inner) => format!("{}*", type_name(inner)?),
        Ty::VaList => "va_list".into(),
        Ty::Null => "std::nullptr_t".into(),
        Ty::Capture(inner) | Ty::CopyCapture(inner) => type_name(inner)?,
        _ => ty.name(),
    })
}

/// Source-facing operand spelling, without changing canonical declaration facts.
pub(super) fn operator_type_name(ty: &Ty) -> Option<String> {
    match ty {
        Ty::Array(inner, dimensions) => {
            use std::fmt::Write;
            let mut name = operator_type_name(inner)?;
            for dimension in dimensions { write!(name, "[{dimension}]").unwrap(); }
            Some(name)
        }
        _ => type_name(ty),
    }
}
