mod classes;
mod constant;
mod declarations;
mod declarators;
mod expressions;
mod library_declarations;
mod lookup;
mod parameters;
mod statements;
#[cfg(feature = "lsp")]
mod symbol_metadata;
#[cfg(test)]
mod tests;
mod types;

pub(super) use constant::{Constant, ConstantContext, evaluate as evaluate_constant};
use super::token::Token;
use crate::{Result, Span, error};
pub(crate) use lookup::parse_runtime;
use std::collections::{HashMap, HashSet};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReferenceKind {
    Lvalue,
    Rvalue,
}
impl ReferenceKind {
    pub fn suffix(self) -> &'static str {
        match self {
            Self::Lvalue => "&",
            Self::Rvalue => "&&",
        }
    }
    pub fn split(name: &str) -> Option<(&str, Self)> {
        name.strip_suffix("&&")
            .map(|name| (name, Self::Rvalue))
            .or_else(|| name.strip_suffix('&').map(|name| (name, Self::Lvalue)))
    }
    pub fn collapse(self, other: Self) -> Self {
        if self == Self::Lvalue || other == Self::Lvalue {
            Self::Lvalue
        } else {
            Self::Rvalue
        }
    }
}

#[derive(Clone, Debug)]
pub struct Type {
    // Type names are also used as template arguments and alias targets. Keep
    // the same postfix declarator spelling at those boundaries and in lowering.
    pub name: String,
    pub reference: Option<ReferenceKind>,
    declarator_start: usize,
    base_reference: Option<ReferenceKind>,
    constexpr_object: bool,
}
impl Type {
    pub fn new(name: impl Into<String>) -> Self {
        let mut name = name.into();
        let mut reference = None;
        while let Some((base, kind)) = ReferenceKind::split(&name) {
            let end = base.len();
            reference = Some(reference.map_or(kind, |outer| kind.collapse(outer)));
            name.truncate(end);
        }
        Self {
            declarator_start: name.len(),
            name,
            reference,
            base_reference: reference,
            constexpr_object: false,
        }
    }
    pub fn with_reference(mut self, kind: ReferenceKind) -> Self {
        self.reference = Some(self.reference.map_or(kind, |inner| inner.collapse(kind)));
        self
    }
    pub fn strip_const(name: &str) -> Option<&str> {
        name.strip_suffix(" const")
            .or_else(|| name.strip_suffix("*const").map(|_| &name[..name.len() - "const".len()]))
            .or_else(|| if name.ends_with('*') { None } else { name.strip_prefix("const ") })
    }
    pub fn unqualified_name(&self) -> &str {
        Self::strip_const(&self.name).unwrap_or(&self.name)
    }
    pub fn base_name(&self) -> &str {
        let mut name = self.name.as_str();
        while let Some(inner) = Self::strip_const(name).or_else(|| name.strip_suffix('*')) {
            name = inner;
        }
        name
    }
    pub fn is_const(&self) -> bool {
        self.reference.is_none() && Self::strip_const(&self.name).is_some()
    }
    pub(super) fn is_constant_candidate(&self, scalar: crate::parser::Scalar) -> bool {
        self.is_const() && (!scalar.is_float() || self.constexpr_object)
    }
    pub fn spelling(&self) -> String {
        let mut name = self.name.clone();
        if let Some(kind) = self.reference {
            name.push_str(kind.suffix());
        }
        name
    }
    pub fn parameter_name(&self) -> &str {
        if self.reference.is_some() { &self.name } else { self.unqualified_name() }
    }
    fn qualify(&mut self) {
        if self.reference.is_none() && !self.is_const() {
            self.name.push_str(" const");
        }
    }
    fn declarator_base(&self) -> Self {
        let mut base = Self::new(&self.name[..self.declarator_start]);
        base.reference = self.base_reference;
        base.base_reference = self.base_reference;
        base.constexpr_object = self.constexpr_object;
        base
    }
}
#[derive(Clone)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CastKind {
    CStyle,
    Static,
}
#[derive(Clone)]
pub enum ExprKind {
    Literal(String, String),
    SizeOfType(Type),
    SizeOf(Box<Expr>),
    VaArg(Box<Expr>, Type),
    Var(String),
    Unary(String, Box<Expr>),
    Binary(String, Box<Expr>, Box<Expr>),
    Conditional(Box<Expr>, Box<Expr>, Box<Expr>),
    Call(Box<Expr>, Vec<Expr>),
    Member(Box<Expr>, String),
    Index(Box<Expr>, Box<Expr>),
    Init(Vec<Expr>),
    Construct(String, Vec<Expr>),
    Lambda(Option<bool>, Vec<Capture>, Box<Function>),
    Cast(CastKind, Type, Box<Expr>),
}
#[cfg(feature = "lsp")]
pub(super) fn callable_depth(expression: &Expr) -> usize {
    match &expression.kind {
        ExprKind::Call(base, _) | ExprKind::Index(base, _) | ExprKind::Member(base, _)
        | ExprKind::Unary(_, base) | ExprKind::Cast(_, _, base) => 1 + callable_depth(base),
        _ => 0,
    }
}
#[derive(Clone)]
pub struct Capture {
    pub name: String,
    pub reference: bool,
    pub init: Option<Expr>,
}
#[derive(Clone)]
pub struct Decl {
    pub names: Vec<String>,
    pub ty: Type,
    pub init: Vec<Expr>,
    pub dims: Vec<Expr>,
    pub list: bool,
    pub span: Span,
}
#[derive(Clone)]
pub struct Stmt {
    pub kind: StmtKind,
    pub span: Span,
}
#[derive(Clone, Debug)]
pub enum Using {
    Namespace(String),
    Declaration(String),
}
#[derive(Clone)]
pub enum StmtKind {
    Using(Using),
    Block(Vec<Stmt>),
    Declare(Vec<Decl>),
    Static(Vec<Decl>),
    Expr(Expr),
    Initialize(String, Vec<Expr>),
    Defaulted,
    Deleted,
    Switch(Expr, Vec<(Option<(Expr, Option<Expr>)>, Vec<Stmt>)>),
    Empty,
    If(Expr, Box<Stmt>, Option<Box<Stmt>>),
    IfConstexpr(Expr, Box<Stmt>, Option<Box<Stmt>>),
    While(Expr, Box<Stmt>),
    Do(Box<Stmt>, Expr),
    For(Box<Stmt>, Option<Expr>, Option<Expr>, Box<Stmt>),
    Range(Decl, Expr, Box<Stmt>),
    Return(Option<Expr>),
    Break,
    Continue,
}
#[derive(Clone)]
pub struct Function {
    pub usings: Vec<Using>,
    pub is_static: bool,
    pub generics: Vec<String>,
    pub defaults: Vec<Option<String>>,
    pub name: String,
    pub params: Vec<Decl>,
    pub variadic: bool,
    pub result: Type,
    pub body: Stmt,
    pub span: Span,
}
pub struct Program {
    pub global_usings: HashMap<(usize, usize), Vec<Using>>,
    pub namespace_usings: HashMap<String, Vec<(Span, Using)>>,
    pub declaration_spans: HashMap<String, Span>,
    pub extern_globals: HashSet<(usize, usize)>,
    pub globals: Vec<Decl>,
    pub functions: Vec<Function>,
    pub deduction_guides: Vec<Function>,
    pub classes: Vec<Class>,
}
#[derive(Clone)]
pub struct Class {
    pub name: String,
    pub span: Span,
    pub usings: Vec<Using>,
    pub base: Option<Type>,
    pub inherit_constructors: bool,
    pub generics: Vec<String>,
    pub defaults: Vec<Option<String>>,
    pub aliases: HashMap<String, Type>,
    pub fields: Vec<Decl>,
    pub methods: Vec<Function>,
    pub friends: Vec<Function>,
}
pub fn parse(tokens: Vec<Token>) -> Result<Program> {
    Parser::bare(tokens)?.program(false)
}
pub(crate) fn parse_library_declarations(
    source: &str,
    runtime_prefix: &str,
) -> Result<Vec<crate::stdlib::Declaration>> {
    library_declarations::parse(super::token::preprocess(source)?, runtime_prefix)
}
#[cfg(feature = "lsp")]
#[derive(Default)]
pub(super) struct SymbolMetadata {
    pub parameter_types: HashMap<(usize, usize), Vec<String>>,
    pub declarations: HashMap<(usize, usize), Vec<std::ops::Range<usize>>>,
    pub scope_aliases: HashMap<(usize, usize), String>,
    pub member_spans: HashMap<(usize, usize, String), Vec<Span>>,
    pub operator_spans: HashMap<(usize, usize, String, usize, usize), Span>,
    pub private_methods: HashSet<(usize, usize)>,
    /// Body-opening spans whose AST omits a syntactically invalid/incomplete tail.
    pub recovered_bodies: HashSet<(usize, usize)>,
    recoveries: usize,
    /// Type names recorded only at successful grammar positions.
    pub type_occurrences: Vec<TypeOccurrence>,
    pub class_declarations: HashMap<String, ClassDeclaration>,
    pub callable_declarations: Vec<(Function, Option<String>)>,
}
#[cfg(feature = "lsp")]
pub(super) struct TypeOccurrence {
    pub token: usize,
    pub name: String,
}
#[cfg(feature = "lsp")]
pub(super) struct ClassDeclaration {
    pub kind: &'static str,
    pub definition: bool,
    pub base_access: Option<&'static str>,
    pub fields: Vec<Vec<String>>,
    pub methods: HashMap<(usize, usize), (String, Vec<String>)>,
}
#[cfg(feature = "lsp")]
pub(super) fn parse_for_symbols(tokens: &mut Vec<Token>) -> Result<(Program, SymbolMetadata)> {
    let mut parser = Parser::bare(std::mem::take(tokens))?;
    parser.symbol_query = true;
    let program = parser.program(false);
    *tokens = parser.tokens;
    Ok((program?, parser.symbol_metadata))
}
pub fn expression(source: &str) -> Result<Expr> {
    let mut program = parse(super::token::scan(&format!(
        "auto __value(){{return {source};}}"
    ))?)?;
    let StmtKind::Block(mut body) = program.functions.remove(0).body.kind else {
        unreachable!()
    };
    let StmtKind::Return(Some(value)) = body.remove(0).kind else {
        unreachable!()
    };
    Ok(value)
}
struct Parser {
    tokens: Vec<Token>,
    pos: usize,
    aliases: HashMap<String, String>,
    template_aliases: HashMap<String, (Vec<String>, Vec<Option<String>>, String)>,
    namespace: String,
    namespace_scope: String,
    generic: HashSet<String>,
    usings: Vec<Using>,
    namespace_usings: HashMap<String, Vec<Using>>,
    namespace_using_spans: HashMap<String, Vec<(Span, Using)>>,
    using_aliases: HashMap<String, String>,
    values: HashSet<String>,
    local_types: HashSet<String>,
    locals: HashSet<String>,
    local_imports: HashMap<String, String>,
    function_depth: usize,
    namespaces: HashSet<String>,
    declarations: HashSet<String>,
    constants: HashMap<String, Constant>,
    classes: HashSet<String>,
    nested_classes: Vec<Class>,
    static_members: Vec<Decl>,
    #[cfg(feature = "lsp")]
    symbol_query: bool,
    #[cfg(feature = "lsp")]
    symbol_metadata: SymbolMetadata,
    #[cfg(feature = "lsp")]
    symbol_type: std::ops::Range<usize>,
    #[cfg(feature = "lsp")]
    symbol_angles: HashSet<usize>,
}
impl Parser {
    fn bare(tokens: Vec<Token>) -> Result<Self> {
        Ok(Self {
            tokens,
            pos: 0,
            aliases: HashMap::new(),
            template_aliases: HashMap::new(),
            namespace: String::new(),
            namespace_scope: String::new(),
            generic: HashSet::new(),
            usings: Vec::new(),
            namespace_usings: HashMap::new(),
            namespace_using_spans: HashMap::new(),
            using_aliases: HashMap::new(),
            values: HashSet::new(),
            local_types: HashSet::new(),
            locals: HashSet::new(),
            local_imports: HashMap::new(),
            function_depth: 0,
            namespaces: HashSet::new(),
            declarations: HashSet::new(),
            constants: HashMap::new(),
            classes: HashSet::new(),
            nested_classes: Vec::new(),
            static_members: Vec::new(),
            #[cfg(feature = "lsp")]
            symbol_query: false,
            #[cfg(feature = "lsp")]
            symbol_metadata: SymbolMetadata::default(),
            #[cfg(feature = "lsp")]
            symbol_type: 0..0,
            #[cfg(feature = "lsp")]
            symbol_angles: HashSet::new(),
        })
    }
    fn qualify(&self, name: &str) -> String {
        if let Some(name) = name.strip_prefix("::") {
            name.into()
        } else if self.namespace.is_empty() {
            name.into()
        } else {
            format!("{}::{name}", self.namespace)
        }
    }
    fn resolve_name(&self, name: &str) -> String {
        let candidates = self.type_candidates(name);
        if candidates.len() == 1 {
            candidates[0].clone()
        } else {
            name.strip_prefix("::").unwrap_or(name).into()
        }
    }
    fn resolve_expression_qualifier(&self, name: &str) -> String {
        let (global, spelling) = name
            .strip_prefix("::")
            .map_or(("", name), |name| ("::", name));
        let mut prefix = spelling;
        while let Some((parent, _)) = prefix.rsplit_once("::") {
            prefix = parent;
            let resolved = if global.is_empty() {
                self.resolve_name(prefix)
            } else {
                prefix.into()
            };
            if let Some(target) = self.aliases.get(&resolved) {
                return format!("{global}{target}{}", &spelling[prefix.len()..]);
            }
        }
        name.into()
    }
    fn peek(&self) -> &Token {
        &self.tokens[self.pos.min(self.tokens.len() - 1)]
    }
    fn is(&self, s: &str) -> bool {
        self.peek().kind == 0 && self.peek().text == s
    }
    fn next(&mut self) -> Token {
        let t = self.peek().clone();
        if t.kind != 4 {
            self.pos += 1;
        }
        t
    }
    fn take(&mut self, s: &str) -> bool {
        if self.is(s) {
            self.next();
            true
        } else {
            false
        }
    }
    fn expect(&mut self, s: &str) -> Result<()> {
        if self.take(s) {
            Ok(())
        } else {
            error(
                self.peek().span,
                cpp_message!(ExpectedToken, s, self.peek().text),
            )
        }
    }
    fn identifier(&mut self) -> Result<Token> {
        let t = self.next();
        if t.kind == 0
            && t.text
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        {
            Ok(t)
        } else {
            error(t.span, cpp_message!(ExpectedIdentifier))
        }
    }
    #[cfg(feature = "lsp")]
    fn record_using_type(&mut self, token: usize, target: &str) {
        if !self.symbol_query {
            return;
        }
        let candidates = self.type_candidates(target);
        if candidates.len() == 1 {
            if let Ok(name) = self.resolve_alias(&candidates[0]) {
                self.symbol_metadata
                    .type_occurrences
                    .push(TypeOccurrence { token, name });
            }
        }
    }
    fn path(&mut self) -> Result<String> {
        let global = self.take("::");
        let mut n = if global { "::".into() } else { String::new() };
        n.push_str(&self.identifier()?.text);
        while self.take("::") {
            n.push_str("::");
            n.push_str(&self.identifier()?.text);
        }
        Ok(n)
    }
}

fn constant(expr: &Expr, mut vars: &HashMap<String, Constant>) -> Option<i128> {
    evaluate_constant(expr, &mut vars)?.integer()
}
