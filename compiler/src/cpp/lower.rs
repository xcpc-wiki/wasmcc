//! Static C++ lowering. Templates and class methods become ordinary Wasm
//! functions; values and object fields live in linear memory.
use super::{parser as cpp, templates, token};
use crate::{Result, Span, parser as c};
use std::collections::HashMap;
// Some lowering paths decline without producing a user-facing diagnostic.
type Lower<T> = std::result::Result<T, Option<crate::Diagnostic>>;

mod calls;
mod class_layouts;
mod class_templates;
mod closures;
mod compilation;
mod conversions;
mod declarations;
mod expressions;
mod functions;
mod globals;
mod lambdas;
mod library;
mod lifetimes;
mod lookup;
mod named_calls;
mod nodes;
mod objects;
mod operations;
#[cfg(feature = "lsp")]
mod queries;
mod resolution;
mod statements;
mod types;
mod variadic;

#[cfg(feature = "lsp")]
pub(super) use class_templates::select_class;
pub use compilation::compile;
pub(crate) use compilation::compile_runtime;
use nodes::*;
#[cfg(feature = "lsp")]
pub(super) use queries::{query_operators, query_types};
use resolution::*;
use types::Ty;

// Successive template specializations can exhaust the Wasm compiler stack.
pub(super) const MAX_TEMPLATE_DEPTH: usize = 64;

const GLOBAL_INIT_OFFSET: i32 = crate::wasm::STDIO_BYTES;
const GLOBALS_START: i32 = GLOBAL_INIT_OFFSET + 4;

/// Object expressions carry their byte address, but a storage location can
/// contain either the object itself or a handle to a separate allocation.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum StoragePlace {
    Slot,
    Inline,
}

impl StoragePlace {
    fn value_at(self, location: c::Expr, ty: &Ty, span: Span) -> c::Expr {
        if matches!(self, Self::Inline)
            && matches!(ty.unqualified(), Ty::Object(_) | Ty::Array(_, _))
        {
            location
        } else {
            typed_mem(location, ty, span)
        }
    }
}

#[derive(Clone)]
struct Layout {
    place: StoragePlace,
    fields: HashMap<String, (i32, Ty)>,
    order: Vec<String>,
    inherited_count: usize,
    defaults: HashMap<String, Vec<cpp::Expr>>,
    parent: Option<String>,
    methods: HashMap<String, Vec<cpp::Function>>,
    aggregate: Option<String>,
    size: i32,
    alignment: i32,
}

impl Layout {
    fn own_fields(&self) -> &[String] {
        &self.order[self.inherited_count..]
    }

    fn add_field(
        &mut self,
        name: String,
        ty: Ty,
        width: i32,
        alignment: i32,
        dims: &[usize],
    ) -> Lower<()> {
        let offset = (self.size + alignment - 1) & -alignment;
        let storage = storage_layout(dims, width, crate::wasm::MEMORY_BYTES - offset).ok_or(None)?;
        self.size = offset + storage.bytes;
        self.alignment = self.alignment.max(alignment);
        self.order.push(name.clone());
        self.fields.insert(name, (offset, ty));
        Ok(())
    }

    fn finish(&mut self) {
        self.size = (self.size.max(1) + self.alignment - 1) & -self.alignment;
    }
}

#[derive(Clone, Copy)]
struct StaticSlot {
    offset: i32,
    layout: c::ArrayLayout,
}

impl StaticSlot {
    fn guard_offset(self) -> i32 {
        (self.offset + self.layout.bytes + 3) & !3
    }
}

#[derive(Clone, Default)]
struct ScopeStorage {
    slots: HashMap<String, i32>,
    constants: HashMap<String, cpp::Constant>,
}
impl ScopeStorage {
    fn get(&self, name: &str) -> Option<&i32> {
        self.slots.get(name)
    }
    fn insert(&mut self, name: String, offset: i32) {
        self.slots.insert(name, offset);
    }
    fn contains_key(&self, name: &str) -> bool {
        self.slots.contains_key(name)
    }
}

struct Lowerer {
    delegations: HashMap<String, String>,
    vars: Vec<HashMap<String, Ty>>,
    storage: Vec<ScopeStorage>,
    next_global: i32,
    functions: HashMap<String, cpp::Function>,
    overloads: HashMap<String, Vec<cpp::Function>>,
    templates: HashMap<String, Vec<cpp::Function>>,
    native_bindings: HashMap<String, &'static crate::stdlib::Declaration>,
    classes: HashMap<String, cpp::Class>,
    deduction_guides: HashMap<String, std::rc::Rc<[cpp::Function]>>,
    layouts: HashMap<String, Layout>,
    pending: Vec<(cpp::Function, Option<String>, usize)>,
    template_depth: usize,
    owner: Option<String>,
    namespace: String,
    usings: Vec<Vec<cpp::Using>>,
    namespace_usings: HashMap<String, Vec<(Span, cpp::Using)>>,
    declaration_spans: HashMap<String, Span>,
    function_declarations: HashMap<(usize, usize), Span>,
    bound_types: HashMap<String, Ty>,
    type_identities: HashMap<String, Ty>,
    type_bindings: HashMap<String, String>,
    definition_sources: HashMap<String, bool>,
    definition_span: Option<Span>,
    generated_namespaces: HashMap<String, String>,
    scalar_runtime: bool,
    result: Ty,
    exit_array_functions: HashMap<String, String>,
    inferred: HashMap<String, Ty>,
    deducing_return: bool,
    resolving: Vec<String>,
    resolving_member_types: Vec<(String, String)>,
    serial: usize,
    temporaries: Vec<(String, c::Scalar)>,
    span: Span,
    globals: HashMap<String, (Option<StaticSlot>, Ty)>,
    constants: HashMap<String, cpp::Constant>,
    lifetimes: Vec<Vec<(c::Expr, Ty)>>,
    loop_scopes: Vec<(usize, bool)>,
    exit_head: i32,
    exit_register: String,
    exit_run: String,
    static_templates: Vec<(Vec<String>, cpp::Decl, Vec<cpp::Using>)>,
    static_initializers: HashMap<String, (i32, cpp::Decl, Vec<cpp::Using>)>,
    native_functions: Vec<c::Function>,
    closure_wrappers: HashMap<(String, String), (String, String, String)>,
    release_functions: HashMap<(String, StoragePlace), Option<String>>,
    owned_temporaries: Vec<(String, Ty)>,
    variadic_last: Option<(String, Span)>,
    #[cfg(feature = "lsp")]
    type_queries: Option<super::type_queries::TypeQueries>,
}
pub(super) fn split(n: &str) -> (&str, Vec<String>) {
    let Some(i) = n.find('<') else {
        return (n, vec![]);
    };
    let mut args = vec![];
    let mut depth = 0;
    let mut start = i + 1;
    for (j, ch) in n.char_indices().skip(i + 1) {
        match ch {
            '<' => depth += 1,
            '>' if depth > 0 => depth -= 1,
            ',' if depth == 0 => {
                args.push(n[start..j].into());
                start = j + 1;
            }
            '>' if depth == 0 => {
                if start < j {
                    args.push(n[start..j].into());
                }
                break;
            }
            _ => {}
        }
    }
    (&n[..i], args)
}

impl Lowerer {
    fn new() -> Self {
        Self {
            delegations: HashMap::new(),
            vars: vec![],
            storage: vec![],
            next_global: GLOBALS_START,
            functions: HashMap::new(),
            templates: HashMap::new(),
            overloads: HashMap::new(),
            native_bindings: HashMap::new(),
            classes: HashMap::new(),
            deduction_guides: HashMap::new(),
            layouts: HashMap::new(),
            pending: vec![],
            template_depth: 0,
            owner: None,
            namespace: String::new(),
            usings: vec![vec![]],
            namespace_usings: HashMap::new(),
            declaration_spans: HashMap::new(),
            function_declarations: HashMap::new(),
            bound_types: HashMap::new(),
            type_identities: HashMap::new(),
            type_bindings: HashMap::new(),
            definition_sources: HashMap::new(),
            definition_span: None,
            generated_namespaces: HashMap::new(),
            scalar_runtime: false,
            result: Ty::Void,
            inferred: HashMap::new(),
            deducing_return: false,
            exit_array_functions: HashMap::new(),
            resolving: vec![],
            resolving_member_types: vec![],
            serial: 0,
            temporaries: vec![],
            span: Span { line: 1, column: 1 },
            globals: HashMap::new(),
            constants: HashMap::new(),
            lifetimes: vec![],
            loop_scopes: vec![],
            exit_head: 0,
            exit_register: String::new(),
            exit_run: String::new(),
            static_templates: vec![],
            static_initializers: HashMap::new(),
            native_functions: vec![],
            closure_wrappers: HashMap::new(),
            release_functions: HashMap::new(),
            owned_temporaries: vec![],
            variadic_last: None,
            #[cfg(feature = "lsp")]
            type_queries: None,
        }
    }
    pub(super) fn fail<T>(&self, message: impl Into<String>) -> Lower<T> {
        Err(Some(crate::Diagnostic {
            span: self.span,
            message: message.into(),
        }))
    }
    pub(super) fn fresh(&mut self) -> String {
        self.serial += 1;
        format!("__local{}", self.serial)
    }
    pub(super) fn lookup(&self, n: &str) -> Lower<Ty> {
        for (index, scope) in self.vars.iter().enumerate().rev() {
            if let Some(ty) = scope.get(n) {
                return Ok(ty.clone());
            }
            if index != 0 && self.usings.get(index).is_some_and(|imports| imports.iter().any(|import| {
                matches!(import, cpp::Using::Declaration(target) if target.rsplit("::").next() == Some(n))
            })) {
                break;
            }
        }
        Err(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_overload_visibility_uses_individual_declarations() {
        let program = cpp::parse(
            token::scan(
                "namespace algorithms {
                 template<class T> int repeat(T value) { return value; }
                 template<class T, class U> int repeat(T value, U count) { return count; }
                 }",
            )
            .unwrap(),
        )
        .unwrap();
        let mut lowerer = compilation::catalog(&program).unwrap();
        lowerer.definition_span = Some(program.functions[0].span);
        lowerer.namespace = "algorithms".into();
        assert!(lowerer.function_visible(&program.functions[0]));
        assert!(!lowerer.function_visible(&program.functions[1]));
        assert_eq!(
            lowerer.resolved_name("repeat<int>").unwrap(),
            "algorithms::repeat<int>"
        );
    }

    #[test]
    fn bound_type_identity_does_not_change_nondependent_visibility() {
        let program = cpp::parse(
            token::scan(
                "template<class T> int identity(T value) { return 0; }
                 struct Later { int value; };",
            )
            .unwrap(),
        )
        .unwrap();
        let mut lowerer = compilation::catalog(&program).unwrap();
        let identity = lowerer.ty("Later").unwrap();
        assert_eq!(identity, Ty::Object("Later".into()));
        let binding = lowerer.bound_type(&identity);
        lowerer.definition_span = Some(program.functions[0].span);
        assert_eq!(lowerer.ty(&binding).unwrap(), identity);
        let diagnostic = lowerer.ty("Later").unwrap_err().unwrap();
        assert!(diagnostic.message.contains("Later"));
        assert!(matches!(lowerer.lookup("missing"), Err(None)));
    }
}
