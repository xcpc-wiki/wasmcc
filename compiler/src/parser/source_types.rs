use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct SourceType {
    pub argument: ArgumentType,
    pub constant: bool,
    pub pointee_const: bool,
}

#[cfg(feature = "lsp")]
impl SourceFunction {
    pub(crate) fn can_redeclare(&self, other: &Self) -> bool {
        // Top-level const qualifies the local parameter object, not its
        // signature type. Pointee const is part of the signature.
        let value_type = |ty: SourceType| (ty.argument, ty.pointee_const);
        self.result.map(value_type) == other.result.map(value_type)
            && self.variadic == other.variadic
            && self.params.iter().map(|p| value_type(p.ty))
                .eq(other.params.iter().map(|p| value_type(p.ty)))
            && (self.body.is_none() || other.body.is_none())
    }
}

impl Parser {
    pub(super) fn type_start(&self, offset: usize) -> bool {
        matches!(self.tokens.get(self.pos + offset).map(|token| &token.kind), Some(Kind::Word(word))
            if matches!(word.as_str(), "const" | "void" | "int" | "short" | "char" | "_Bool" | "float" | "double" | "long" | "signed" | "unsigned" | "__builtin_va_list") || self.aliases.iter().rev().any(|scope| scope.contains_key(word)))
    }
    pub(super) fn base_type(&mut self) -> Option<SourceType> {
        let constant = self.take("const");
        let alias = match &self.peek().kind {
            Kind::Word(word) => self
                .aliases
                .iter()
                .rev()
                .find_map(|scope| scope.get(word).copied()),
            _ => None,
        };
        if let Some(mut alias) = alias {
            self.pos += 1;
            alias.constant |= constant || self.take("const");
            return Some(alias);
        }
        let argument = if self.take("__builtin_va_list") {
            ArgumentType::VaList
        } else if self.take("void") {
            // Void is accepted here only as the base of a pointer declarator.
            ArgumentType::Pointer(None)
        } else if let Some((scalar, words)) = Scalar::from_specifiers(
            self.tokens[self.pos..].iter().map_while(|token| match &token.kind {
                Kind::Word(word) if word != "bool" => Some(word.as_str()),
                _ => None,
            }),
        ) {
            self.pos += words;
            ArgumentType::Scalar(scalar)
        } else {
            return None;
        };
        let trailing_const = self.take("const");
        Some(SourceType {
            argument,
            constant: constant || trailing_const,
            pointee_const: false,
        })
    }
    pub(super) fn declarator_type(&mut self, base: SourceType) -> Result<SourceType> {
        let was_void = matches!(base.argument, ArgumentType::Pointer(None));
        if self.take("*") {
            let pointee = match base.argument {
                ArgumentType::Scalar(scalar) => Some(scalar),
                ArgumentType::Pointer(None) if was_void => None,
                _ => return error(self.peek().span, core_message!(UnsupportedPointerType)),
            };
            let constant = self.take("const");
            if self.is("*") {
                return error(self.peek().span, core_message!(UnsupportedNestedPointer));
            }
            if self.is("(") {
                return error(
                    self.peek().span,
                    core_message!(UnsupportedFunctionPointerDeclaration),
                );
            }
            Ok(SourceType {
                argument: ArgumentType::Pointer(pointee),
                constant,
                pointee_const: base.constant,
            })
        } else if was_void {
            error(self.peek().span, core_message!(InvalidVoidType))
        } else if self.is("(") {
            error(
                self.peek().span,
                core_message!(UnsupportedFunctionPointerDeclaration),
            )
        } else {
            Ok(base)
        }
    }
}
