use super::*;

impl Parser {
    pub(super) fn type_start(&self) -> bool {
        let s = self.peek().text.as_str();
        if [
            "const",
            "static",
            "constexpr",
            "inline",
            "extern",
            "volatile",
            "typename",
            "unsigned",
            "signed",
            "int",
            "long",
            "short",
            "char",
            "bool",
            "double",
            "float",
            "void",
            "auto",
            "__builtin_va_list",
            "__int128",
            "__int128_t",
            "__uint128_t",
        ]
        .contains(&s)
        {
            return true;
        }
        let mut end = self.pos;
        let mut name = String::new();
        if s == "::" {
            name.push_str("::");
            end += 1;
        }
        let Some(first) = self.tokens.get(end) else {
            return false;
        };
        name.push_str(&first.text);
        while self.tokens.get(end + 1).is_some_and(|t| t.text == "::") {
            let Some(member) = self.tokens.get(end + 2) else {
                break;
            };
            name.push_str("::");
            name.push_str(&member.text);
            end += 2;
        }
        !self.type_candidates(&name).is_empty()
            || self.tokens.get(end + 1).is_some_and(|token| {
                token.kind == 0
                    && token
                        .text
                        .as_bytes()
                        .first()
                        .is_some_and(|c| c.is_ascii_alphabetic() || *c == b'_')
            })
                && self.type_owner(&name).is_some()
    }
    pub(super) fn declaration_start(&self) -> bool {
        self.type_start()
    }
    pub(super) fn ty(&mut self) -> Result<Type> {
        #[cfg(feature = "lsp")]
        let checkpoint = self.symbol_metadata.type_occurrences.len();
        let result = self.type_definition();
        #[cfg(feature = "lsp")]
        if result.is_err() {
            self.symbol_metadata.type_occurrences.truncate(checkpoint);
        }
        result
    }
    fn type_definition(&mut self) -> Result<Type> {
        #[cfg(feature = "lsp")]
        let source_start = self.pos;
        let mut constant = false;
        let mut constexpr_object = false;
        while [
            "const",
            "static",
            "constexpr",
            "inline",
            "extern",
            "volatile",
            "typename",
        ]
        .iter()
        .any(|s| self.is(s))
        {
            match self.next().text.as_str() {
                "const" => constant = true,
                "constexpr" => constexpr_object = true,
                _ => {}
            }
        }
        let mut scalar_const = 0;
        #[cfg(feature = "lsp")]
        let mut type_token = None;
        let mut name = if self.take("__uint128_t") {
            "__wide_integer<0>".into()
        } else if self.is("__int128")
            || self.is("__int128_t")
            || (self.is("unsigned") || self.is("signed"))
                && self.tokens[self.pos + 1..].iter()
                    .find(|token| token.text != "const")
                    .is_some_and(|token| matches!(token.text.as_str(), "__int128" | "__int128_t"))
        {
            let unsigned = self.take("unsigned");
            if !unsigned {
                self.take("signed");
            }
            while self.take("const") {
                constant = true;
            }
            self.pos += 1;
            if unsigned {
                "__wide_integer<0>".into()
            } else {
                "__wide_integer<1>".into()
            }
        } else if let Some((scalar, words)) = crate::parser::Scalar::from_specifiers(
            self.tokens[self.pos..].iter().map(|token| token.text.as_str()).filter(|&word| {
                if word == "const" {
                    scalar_const += 1;
                    false
                } else {
                    true
                }
            }),
        ) {
            self.pos += words + scalar_const;
            constant |= scalar_const > 0;
            scalar.name().into()
        } else {
            let n = self.path()?;
            #[cfg(feature = "lsp")]
            if self.symbol_query && self.type_candidates(&n).len() == 1 {
                type_token = Some(self.pos - 1);
            }
            let n = self.type_path(&n)?;
            if self.is("<") {
                n
            } else {
                self.aliases.get(&n).cloned().unwrap_or(n)
            }
        };
        if name == "std::function" && self.take("<") {
            let result = self.ty()?;
            self.expect("(")?;
            let mut params = vec![];
            if !self.take(")") {
                loop {
                    if self.is("...") {
                        return error(self.peek().span, cpp_message!(VariadicClosure));
                    }
                    params.push(self.ty()?.spelling());
                    if self.take(")") {
                        break;
                    }
                    self.expect(",")?;
                }
            }
            if !self.close_angle() {
                return error(self.peek().span, cpp_message!(UnterminatedFunctionSignature));
            }
            name = format!("std::function<{}({})>", result.spelling(), params.join(","));
        } else if self.take("<") {
            let mut args = vec![];
            if !self.close_angle() {
                loop {
                    if self.type_start() {
                        args.push(self.ty()?.spelling());
                    } else {
                        let t = self.next();
                        if t.kind == 4 {
                            return error(t.span, cpp_message!(UnterminatedTemplateArguments));
                        }
                        args.push(
                            self.constants
                                .get(&t.text)
                                .copied().and_then(Constant::integer).map(|n| n.to_string())
                                .unwrap_or(t.text),
                        );
                    }
                    if self.close_angle() {
                        break;
                    }
                    self.expect(",")?;
                }
            }
            name = format!("{name}<{}>", args.join(","));
        }
        name = self.resolve_alias(&name)?;
        #[cfg(feature = "lsp")]
        if self.symbol_query {
            if let Some(token) = type_token {
                self.symbol_metadata.type_occurrences.push(TypeOccurrence {
                    token,
                    name: name.clone(),
                });
            }
        }
        while self.take("::") {
            name.push_str("::");
            name.push_str(&self.identifier()?.text);
        }
        constant |= self.take("const");
        let mut ty = Type::new(name);
        if constant {
            ty.qualify();
            ty.declarator_start = ty.name.len();
        }
        ty.constexpr_object = constexpr_object;
        #[cfg(feature = "lsp")]
        let declarator_start = self.pos;
        self.type_declarator(&mut ty);
        #[cfg(feature = "lsp")]
        if self.symbol_query {
            self.symbol_type = source_start..declarator_start;
        }
        Ok(ty)
    }

    pub(super) fn type_declarator(&mut self, ty: &mut Type) {
        while self.take("*") {
            ty.name.push('*');
            if self.take("const") {
                ty.qualify();
            }
            #[cfg(feature = "lsp")]
            if self.symbol_query {
                self.take("volatile");
            }
        }
        let reference = if self.take("&&") {
            Some(ReferenceKind::Rvalue)
        } else if self.take("&") {
            Some(ReferenceKind::Lvalue)
        } else {
            None
        };
        if let Some(kind) = reference {
            ty.reference = Some(ty.reference.map_or(kind, |inner| inner.collapse(kind)));
        }
        if ty.constexpr_object {
            ty.qualify();
        }
    }

    fn type_path(&self, name: &str) -> Result<String> {
        if name.contains("::") && self.type_candidates(name).is_empty() {
            // The parser binds the owner, not the member of a template instance.
            if let Some(owner) = self.type_owner(name) {
                let target = self.resolve_alias(&self.canonical_type(owner)?)?;
                return Ok(format!("{target}{}", &name[owner.len()..]));
            }
        }
        self.canonical_type(name)
    }

    fn type_owner<'a>(&self, mut path: &'a str) -> Option<&'a str> {
        while let Some((owner, _)) = path.rsplit_once("::") {
            if owner.is_empty() {
                break;
            }
            if !self.type_candidates(owner).is_empty() {
                return Some(owner);
            }
            path = owner;
        }
        None
    }

    pub(super) fn split_angle(&mut self) {
        #[cfg(feature = "lsp")]
        if self.symbol_query {
            self.symbol_angles.insert(self.pos);
        }
        self.tokens[self.pos].text = ">".into();
    }
    pub(super) fn close_angle(&mut self) -> bool {
        if self.take(">") {
            true
        } else if self.is(">>") {
            self.split_angle();
            true
        } else {
            false
        }
    }
    pub(super) fn resolve_alias(&self, name: &str) -> Result<String> {
        let mut name = name;
        for _ in 0..self.aliases.len() {
            let Some(target) = self.aliases.get(name) else {
                break;
            };
            if target == name {
                break;
            }
            name = target;
        }
        let (base, mut args) = crate::cpp::lower::split(name);
        let Some((generics, defaults, pattern)) = self.template_aliases.get(base) else {
            return Ok(name.into());
        };
        if args.len() > generics.len() {
            return error(self.peek().span, cpp_message!(TooManyAliasArguments));
        }
        while args.len() < generics.len() {
            let bound = generics.iter().cloned().zip(args.clone()).collect();
            let default =
                defaults
                    .get(args.len())
                    .and_then(Option::as_ref)
                    .ok_or_else(|| crate::Diagnostic {
                        span: self.peek().span,
                        message: cpp_message!(MissingAliasArguments),
                    })?;
            args.push(crate::cpp::templates::substitute(default, &bound));
        }
        Ok(crate::cpp::templates::substitute(
            pattern,
            &generics.iter().cloned().zip(args).collect(),
        ))
    }
}
