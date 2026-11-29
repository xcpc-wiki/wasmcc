use super::*;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Ty {
    Int,
    VaList,
    Scalar(c::Scalar),
    Init(Vec<Ty>),
    Void,
    Auto,
    Pointer(Box<Ty>),
    Function(Vec<Ty>, Box<Ty>),
    Closure(Vec<Ty>, Box<Ty>),
    FunctionSet(String),
    Null,
    Object(String),
    Ref(Box<Ty>, cpp::ReferenceKind),
    Const(Box<Ty>),
    Xvalue(Box<Ty>),
    Capture(Box<Ty>),
    CopyCapture(Box<Ty>),
    Array(Box<Ty>, Vec<usize>),
}
impl Ty {
    pub(super) fn reference(ty: Self, kind: cpp::ReferenceKind) -> Self {
        match ty {
            Self::Ref(inner, other) => Self::Ref(inner, other.collapse(kind)),
            ty => Self::Ref(Box::new(ty), kind),
        }
    }

    pub(super) fn qualified(self) -> Self {
        match self {
            Self::Const(_) | Self::Ref(_, _) => self,
            Self::Array(inner, dims) => Self::Array(Box::new(inner.qualified()), dims),
            ty => Self::Const(Box::new(ty)),
        }
    }

    pub(super) fn is_const(&self) -> bool {
        match self.without_xvalue() {
            Self::Const(_) => true,
            Self::Array(inner, _) => inner.is_const(),
            _ => false,
        }
    }
    pub(super) fn without_xvalue(&self) -> &Self {
        match self {
            Self::Xvalue(inner) => inner,
            _ => self,
        }
    }
    pub(super) fn into_without_xvalue(self) -> Self {
        match self {
            Self::Xvalue(inner) => *inner,
            _ => self,
        }
    }
    pub(super) fn unqualified(&self) -> &Self {
        match self.without_xvalue() {
            Self::Const(inner) => inner,
            ty => ty,
        }
    }
    pub(super) fn into_unqualified(self) -> Self {
        match self.into_without_xvalue() {
            Self::Const(inner) => *inner,
            ty => ty,
        }
    }
    pub(super) fn xvalue(self) -> Self {
        Self::Xvalue(Box::new(self))
    }
    pub(super) fn referent(&self) -> &Self {
        match self {
            Self::Ref(inner, _) => inner,
            _ => self,
        }
    }

    // When adding const below another pointer, that intermediate pointer
    // must also be const (int** cannot become const int**).
    pub(super) fn adds_const_to(&self, target: &Self) -> bool {
        if self == target {
            return true;
        }
        if self.is_const() && !target.is_const() {
            return false;
        }
        match (self.unqualified(), target.unqualified()) {
            (Self::Pointer(source), Self::Pointer(dest)) if source != dest => {
                target.is_const() && source.adds_const_to(dest)
            }
            (Self::Array(source, src_dims), Self::Array(dest, dst_dims)) => {
                src_dims == dst_dims && source.adds_const_to(dest)
            }
            (source, dest) => source == dest,
        }
    }
    pub(super) fn is_char_pointer(&self) -> bool {
        matches!(self.unqualified(), Self::Pointer(inner)
            if matches!(inner.unqualified(), Self::Scalar(c::Scalar::Char)))
    }

    pub(super) fn primitive(name: &str) -> Option<Self> {
        Some(match name {
            "__builtin_va_list" => Self::VaList,
            "auto" => Self::Auto,
            "void" => Self::Void,
            _ => scalar_ty(c::Scalar::from_name(name)?),
        })
    }

    pub(super) fn value(&self) -> Ty {
        self.referent().unqualified().clone()
    }
    pub(super) fn numeric(&self) -> bool {
        matches!(self.referent().unqualified(), Self::Int | Self::Scalar(_))
    }
    pub(super) fn wide(&self) -> bool {
        matches!(self.referent().unqualified(), Self::Object(n)
            if n.split('<').next() == Some("__wide_integer"))
    }
    pub(super) fn scalar(&self) -> c::Scalar {
        match self {
            Self::Scalar(t) => *t,
            Self::Const(inner) | Self::Xvalue(inner) => inner.scalar(),
            _ => c::Scalar::Int,
        }
    }
    pub(super) fn size(&self) -> i32 {
        self.scalar().size()
    }
    pub(super) fn name(&self) -> String {
        match self {
            Self::Int => "int".into(),
            Self::VaList => "__builtin_va_list".into(),
            Self::Scalar(t) => t.name().into(),
            Self::Init(_) => "initializer list".into(),
            Self::Closure(params, result) => format!(
                "std::function<{}({})>",
                result.name(),
                params.iter().map(Self::name).collect::<Vec<_>>().join(",")
            ),
            Self::Void => "void".into(),
            Self::Auto => "auto".into(),
            Self::Function(params, result) => format!(
                "__fn<{}>",
                std::iter::once(result.name())
                    .chain(params.iter().map(Self::name))
                .collect::<Vec<_>>()
                .join(",")
            ),
            Self::FunctionSet(n) => n.clone(),
            Self::Null => "nullptr".into(),
            Self::Pointer(t) => format!("{}*", t.name()),
            Self::Object(n) => n.clone(),
            Self::Ref(t, kind) => format!("{}{}", t.name(), kind.suffix()),
            Self::Const(t) => format!("{} const", t.name()),
            Self::Xvalue(t) | Self::Capture(t) | Self::CopyCapture(t) => t.name(),
            Self::Array(t, dims) => format!(
                "__array_alias<{},{}>",
                t.name(),
                dims.iter()
                    .map(usize::to_string)
                    .collect::<Vec<_>>()
                    .join(",")
            ),
        }
    }
}
