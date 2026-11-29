mod expressions;
mod file_scope;
mod source_types;
mod statements;
mod typing;

#[cfg(test)]
mod include_tests;

pub(crate) use source_types::SourceType;
pub(crate) use file_scope::{CompiledUnit, FileInitializer, FileObject, FileValue};
use file_scope::FileStorage;

use crate::{
    Result, Span, error,
    lexer::{Kind, Token},
};

#[derive(Clone)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

pub(crate) fn scale_index(index: Box<Expr>, stride: i32) -> Box<Expr> {
    if stride == 1 {
        return index;
    }
    let span = index.span;
    Box::new(Expr {
        span,
        kind: ExprKind::TypedBinary(
            "*".into(),
            Scalar::Int,
            index,
            Box::new(Expr { span, kind: ExprKind::Number(stride) }),
        ),
    })
}

pub(crate) fn indexed_address(base: Box<Expr>, index: Box<Expr>, stride: i32, span: Span) -> Expr {
    Expr {
        span,
        kind: ExprKind::TypedBinary("+".into(), Scalar::Int, base, scale_index(index, stride)),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scalar {
    Short,
    UShort,
    Int,
    UInt,
    Long32,
    ULong32,
    Long,
    ULong,
    Float,
    Double,
    Char,
    SChar,
    UChar,
    Bool,
}
impl Scalar {
    pub fn wasm(self) -> u8 {
        match self {
            Self::Long | Self::ULong => 0x7e,
            Self::Float => 0x7d,
            Self::Double => 0x7c,
            _ => 0x7f,
        }
    }
    pub fn size(self) -> i32 {
        match self {
            Self::Long | Self::ULong | Self::Double => 8,
            Self::Short | Self::UShort => 2,
            Self::Char | Self::SChar | Self::UChar | Self::Bool => 1,
            _ => 4,
        }
    }
    pub fn unsigned(self) -> bool {
        matches!(
            self,
            Self::UShort | Self::UInt | Self::ULong32 | Self::ULong | Self::Char | Self::UChar | Self::Bool
        )
    }
    pub fn is_char(self) -> bool {
        matches!(self, Self::Char | Self::SChar | Self::UChar)
    }
    pub fn is_float(self) -> bool {
        matches!(self, Self::Float | Self::Double)
    }
    pub fn promote(self) -> Self {
        match self {
            Self::Char | Self::SChar | Self::UChar | Self::Bool | Self::Short | Self::UShort => Self::Int,
            _ => self,
        }
    }
    pub fn default_promote(self) -> Self {
        if self == Self::Float { Self::Double } else { self.promote() }
    }
    pub fn common(self, other: Self) -> Self {
        use Scalar::*;
        match (self.promote(), other.promote()) {
            (Double, _) | (_, Double) => Double,
            (Float, _) | (_, Float) => Float,
            (ULong, _) | (_, ULong) => ULong,
            (Long, _) | (_, Long) => Long,
            (ULong32, _) | (_, ULong32) | (Long32, UInt) | (UInt, Long32) => ULong32,
            (Long32, _) | (_, Long32) => Long32,
            (UInt, _) | (_, UInt) => UInt,
            _ => Int,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Short => "short",
            Self::UShort => "unsigned short",
            Self::Int => "int",
            Self::UInt => "unsigned int",
            Self::Long32 => "long",
            Self::ULong32 => "unsigned long",
            Self::Long => "long long",
            Self::ULong => "unsigned long long",
            Self::Float => "float",
            Self::Double => "double",
            Self::Char => "char",
            Self::SChar => "signed char",
            Self::UChar => "unsigned char",
            Self::Bool => "bool",
        }
    }
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "short" => Self::Short,
            "unsigned short" => Self::UShort,
            "int" => Self::Int,
            "unsigned int" => Self::UInt,
            "long" => Self::Long32,
            "unsigned long" => Self::ULong32,
            "long long" => Self::Long,
            "unsigned long long" => Self::ULong,
            "float" => Self::Float,
            "double" => Self::Double,
            "char" => Self::Char,
            "signed char" => Self::SChar,
            "unsigned char" => Self::UChar,
            "bool" | "_Bool" => Self::Bool,
            _ => return None,
        })
    }
    pub(crate) fn from_specifiers<'a>(words: impl Iterator<Item = &'a str>) -> Option<(Self, usize)> {
        let mut count = 0;
        let mut unsigned = None;
        let mut longs = 0;
        let mut int = false;
        let mut base = None;
        for word in words {
            match word {
                "signed" | "unsigned" => {
                    if unsigned.replace(word == "unsigned").is_some() {
                        return None;
                    }
                }
                "long" => longs += 1,
                "int" => {
                    if int {
                        return None;
                    }
                    int = true;
                }
                "short" | "char" | "float" | "double" | "bool" | "_Bool" => {
                    if base.replace(word).is_some() {
                        return None;
                    }
                }
                _ => break,
            }
            count += 1;
        }
        if count == 0 {
            return None;
        }
        let scalar = match (base, longs, int, unsigned) {
            (None, 0, _, Some(true)) => Self::UInt,
            (None, 0, _, _) => Self::Int,
            (None, 1, _, Some(true)) => Self::ULong32,
            (None, 1, _, _) => Self::Long32,
            (None, 2, _, Some(true)) => Self::ULong,
            (None, 2, _, _) => Self::Long,
            (Some("short"), 0, _, Some(true)) => Self::UShort,
            (Some("short"), 0, _, _) => Self::Short,
            (Some("char"), 0, false, Some(true)) => Self::UChar,
            (Some("char"), 0, false, Some(false)) => Self::SChar,
            (Some("char"), 0, false, None) => Self::Char,
            (Some("float"), 0, false, None) => Self::Float,
            // Retain the existing approximation of long double as binary64.
            (Some("double"), 0 | 1, false, None) => Self::Double,
            (Some("bool" | "_Bool"), 0, false, None) => Self::Bool,
            _ => return None,
        };
        Some((scalar, count))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArgumentType {
    Scalar(Scalar),
    Pointer(Option<Scalar>),
    VaList,
}
impl ArgumentType {
    pub fn scalar(self) -> Scalar {
        match self {
            Self::Scalar(scalar) => scalar,
            Self::Pointer(_) | Self::VaList => Scalar::Int,
        }
    }
}
#[derive(Clone)]
pub enum ExprKind {
    Number(i32),
    Long(i64),
    Float32(f32),
    Float(f64),
    Cast(Scalar, Box<Expr>),
    Discard(Box<Expr>),
    TypedBinary(String, Scalar, Box<Expr>, Box<Expr>),
    TypedConditional(Option<Scalar>, Box<Expr>, Box<Expr>, Box<Expr>),
    TypedUnary(String, Scalar, Box<Expr>),
    TypedMemory(Scalar, Box<Expr>),
    TypedAssign(String, Scalar, Scalar, Box<Expr>, Box<Expr>),
    TypedUpdate(i32, Scalar, Box<Expr>, bool),
    Text(String),
    Var(String),
    SourceCast(SourceType, Box<Expr>),
    SourceVaArg(Box<Expr>, SourceType),
    SizeofType(SourceType),
    Index(Box<Expr>, Box<Expr>),
    Unary(String, Box<Expr>),
    Binary(String, Box<Expr>, Box<Expr>),
    Conditional(Box<Expr>, Box<Expr>, Box<Expr>),
    Assign(String, Box<Expr>, Box<Expr>),
    Update(String, Box<Expr>, bool),
    StaticAddress(i32),
    Address(Box<Expr>),
    Pointer(Box<Expr>),
    Sequence(Vec<Expr>),
    Call(String, Vec<Expr>),
    FunctionAddress(String),
    IndirectCall(Box<Expr>, Vec<Expr>, Vec<Scalar>, Scalar, bool),
    VaStart(Box<Expr>),
    VaArg(Box<Expr>, ArgumentType),
    VaCopy(Box<Expr>, Box<Expr>),
    VaEnd(Box<Expr>),
}

pub enum ArrayBound {
    Expression(Expr),
    Incomplete,
    Layout(ArrayLayout),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ArrayLayout {
    pub(crate) length: usize,
    pub(crate) bytes: i32,
    pub(crate) alignment: i32,
}

impl ArrayLayout {
    pub(crate) fn local(length: u64, scalar: Scalar, span: Span) -> Result<Self> {
        let width = scalar.size();
        if length > (crate::wasm::FRAME_BYTES_MAX / width) as u64 {
            return error(span, core_message!(FrameSizeOutOfRange));
        }
        Ok(Self {
            length: length as usize,
            bytes: length as i32 * width,
            alignment: width,
        })
    }
}

pub struct Decl {
    pub scalar: Scalar,
    pub name: String,
    pub span: Span,
    pub length: Option<ArrayBound>,
    pub init: Option<Vec<Expr>>,
}

// C source and the backend share statement structure, but not declaration types.
pub struct Stmt<D = Decl> {
    pub kind: StmtKind<D>,
    pub span: Span,
}
pub enum StmtKind<D = Decl> {
    Block(Vec<Stmt<D>>),
    Sequence(Vec<Stmt<D>>),
    Declare(Vec<D>),
    Expr(Expr),
    Empty,
    If(Expr, Box<Stmt<D>>, Option<Box<Stmt<D>>>),
    Switch(Vec<(Expr, Vec<Stmt<D>>)>),
    While(Expr, Box<Stmt<D>>),
    Do(Box<Stmt<D>>, Expr),
    For(Box<Stmt<D>>, Option<Expr>, Option<Expr>, Box<Stmt<D>>),
    Return(Option<Expr>),
    Break,
    Continue,
}

pub(crate) struct SourceDecl {
    pub(crate) ty: SourceType,
    pub(crate) name: String,
    pub(crate) span: Span,
    pub(crate) length: Option<ArrayBound>,
    pub(crate) init: Option<Vec<Expr>>,
}

pub(crate) type SourceStmt = Stmt<SourceDecl>;

pub(crate) struct SourceParameter {
    pub(crate) name: String,
    pub(crate) span: Span,
    pub(crate) ty: SourceType,
}

pub(crate) struct SourceFunction {
    pub(crate) result: Option<SourceType>,
    pub(crate) name: String,
    pub(crate) span: Span,
    pub(crate) params: Vec<SourceParameter>,
    pub(crate) variadic: bool,
    pub(crate) body: Option<SourceStmt>,
}

pub struct Parameter {
    pub name: String,
    pub span: Span,
    pub scalar: Scalar,
}

pub struct Function {
    pub scalar: Scalar,
    pub name: String,
    pub span: Span,
    pub params: Vec<Parameter>,
    pub is_void: bool,
    pub variadic: bool,
    pub body: Stmt,
}

pub(crate) struct TranslationUnit {
    pub(crate) items: Vec<FileItem>,
}

pub(crate) enum FileItem {
    Function(SourceFunction),
    Object(FileObject),
}

pub(crate) fn parse(tokens: Vec<Token>) -> Result<CompiledUnit> {
    let mut parser = Parser::new(tokens)?;
    let unit = parser.translation_unit()?;
    typing::lower(unit)
}

// Queries parse the current token stream with the same grammar as compilation.
// Only lexical blocks recover; a malformed top-level signature still fails.
#[cfg(feature = "lsp")]
pub(crate) fn parse_symbols(tokens: Vec<Token>) -> Result<TranslationUnit> {
    let mut parser = Parser::new(tokens)?;
    parser.recover_symbols = true;
    parser.translation_unit()
}

#[cfg(feature = "lsp")]
pub(crate) fn operator_queries(tokens: Vec<Token>) -> Option<crate::symbols::operators::Queries> {
    let mut parser = Parser::new(tokens).ok()?;
    parser.recover_symbols = true;
    let unit = parser.translation_unit().ok()?;
    let mut queries = crate::symbols::operators::Queries::new(parser.operator_sites);
    let _ = typing::lower_impl(unit, Some(&mut queries));
    Some(queries)
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
    aliases: Vec<std::collections::HashMap<String, SourceType>>,
    file_names: std::collections::HashSet<String>,
    #[cfg(feature = "lsp")]
    recover_symbols: bool,
    #[cfg(feature = "lsp")]
    operator_sites: crate::symbols::operators::Sites,
}
impl Parser {
    fn new(tokens: Vec<Token>) -> Result<Self> {
        Ok(Self {
            tokens,
            pos: 0,
            aliases: vec![std::collections::HashMap::new()],
            file_names: std::collections::HashSet::new(),
            #[cfg(feature = "lsp")]
            recover_symbols: false,
            #[cfg(feature = "lsp")]
            operator_sites: Default::default(),
        })
    }
    fn translation_unit(&mut self) -> Result<TranslationUnit> {
        let mut items = vec![];
        while self.peek().kind != Kind::End {
            if self.take("typedef") {
                self.typedef()?;
                continue;
            }
            let span = self.peek().span;
            let mut storage = self.file_storage()?;
            let is_void = self.is("void")
                && self
                    .tokens
                    .get(self.pos + 1)
                    .is_some_and(|token| matches!(token.kind, Kind::Word(_)));
            let base = if is_void {
                self.pos += 1;
                None
            } else {
                Some(self.base_type().ok_or_else(|| crate::Diagnostic {
                    span,
                    message: core_message!(ExpectedFileDeclaration),
                })?)
            };
            let trailing_storage = self.file_storage()?;
            if trailing_storage != FileStorage::Default {
                if storage != FileStorage::Default {
                    return error(span, core_message!(ConflictingStorageClass));
                }
                storage = trailing_storage;
            }
            let result = base.map(|base| self.declarator_type(base)).transpose()?;
            let (name, name_span) = self.name()?;
            self.register_file_name(&name, name_span)?;
            if !self.take("(") {
                let (Some(base), Some(ty)) = (base, result) else {
                    return error(name_span, core_message!(InvalidVoidType));
                };
                items.push(FileItem::Object(self.file_object(storage, ty, name, name_span)?));
                while self.take(",") {
                    let ty = self.declarator_type(base)?;
                    let (name, span) = self.name()?;
                    self.register_file_name(&name, span)?;
                    items.push(FileItem::Object(self.file_object(storage, ty, name, span)?));
                }
                self.expect(";")?;
                continue;
            }
            let mut params = vec![];
            let mut variadic = false;
            if self.is("void")
                && self.tokens.get(self.pos + 1).is_some_and(
                    |token| matches!(&token.kind, Kind::Symbol(symbol) if symbol == ")"),
                )
            {
                self.pos += 1;
                self.expect(")")?;
            } else if !self.take(")") {
                loop {
                    if self.take("...") {
                        if params.is_empty() {
                            return error(self.peek().span, core_message!(VariadicNeedsParameter));
                        }
                        variadic = true;
                        self.expect(")")?;
                        break;
                    }
                    let parameter_span = self.peek().span;
                    let base = self.base_type().ok_or_else(|| crate::Diagnostic {
                        span: self.peek().span,
                        message: core_message!(ExpectedParameterType),
                    })?;
                    let ty = self.declarator_type(base)?;
                    let (name, span) = if self.is(",") || self.is(")") {
                        (String::new(), parameter_span)
                    } else {
                        self.name()?
                    };
                    params.push(SourceParameter { name, span, ty });
                    if self.take(")") {
                        break;
                    }
                    self.expect(",")?;
                }
            }
            let body = if self.take(";") {
                None
            } else {
                if params.iter().any(|param| param.name.is_empty()) {
                    return error(self.peek().span, core_message!(ExpectedParameterName));
                }
                if !self.is("{") {
                    return error(self.peek().span, core_message!(ExpectedFunction));
                }
                Some(self.statement()?)
            };
            items.push(FileItem::Function(SourceFunction {
                result,
                name,
                span,
                params,
                variadic,
                body,
            }));
        }
        Ok(TranslationUnit { items })
    }
    fn typedef(&mut self) -> Result<()> {
        let span = self.peek().span;
        let base = self.base_type().ok_or_else(|| crate::Diagnostic {
            span,
            message: core_message!(ExpectedTypedefType),
        })?;
        loop {
            let ty = self.declarator_type(base)?;
            let (name, span) = self.name()?;
            if self.aliases.len() == 1 && self.file_names.contains(&name) {
                return error(span, core_message!(ConflictingFileName, name));
            }
            if let Some(existing) = self.aliases.last().unwrap().get(&name) {
                if existing.argument != ty.argument
                    || existing.constant != ty.constant
                    || existing.pointee_const != ty.pointee_const
                {
                    return error(span, core_message!(ConflictingTypedef, name));
                }
            }
            self.aliases.last_mut().unwrap().insert(name, ty);
            if !self.take(",") {
                return self.expect(";");
            }
        }
    }
    fn peek(&self) -> &Token {
        &self.tokens[self.pos]
    }
    fn is(&self, s: &str) -> bool {
        matches!(&self.peek().kind, Kind::Word(x) | Kind::Symbol(x) if x==s)
    }
    fn take(&mut self, s: &str) -> bool {
        if self.is(s) {
            self.pos += 1;
            true
        } else {
            false
        }
    }
    fn expect(&mut self, s: &str) -> Result<()> {
        if self.take(s) {
            Ok(())
        } else {
            error(self.peek().span, core_message!(ExpectedToken, s))
        }
    }
    fn name(&mut self) -> Result<(String, Span)> {
        let t = self.peek().clone();
        match t.kind {
            Kind::Word(s)
                if ![
                    "int", "void", "if", "else", "while", "for", "return", "break", "continue",
                    "sizeof", "char", "float", "double", "struct", "switch", "do", "const",
                    "signed", "unsigned", "long", "short", "_Bool", "typedef", "static", "extern",
                ]
                .contains(&s.as_str()) =>
            {
                self.pos += 1;
                Ok((s, t.span))
            }
            _ => error(t.span, core_message!(ExpectedIdentifier)),
        }
    }
}
