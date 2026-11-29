use super::*;

impl Parser {
    pub(super) fn class(
        &mut self,
        generics: Vec<String>,
        defaults: Vec<Option<String>>,
        inherited: usize,
    ) -> Result<Class> {
        let scope = self.scope();
        let namespace = self.namespace.clone();
        let result = self.class_definition(generics, defaults, inherited);
        let classes = self.classes.clone();
        let aliases = self
            .aliases
            .iter()
            .filter(|(name, _)| {
                name.contains("::")
                    && result
                        .as_ref()
                        .is_ok_and(|class| name.as_str() != class.name)
            })
            .map(|(name, target)| (name.clone(), target.clone()))
            .collect::<Vec<_>>();
        let template_aliases = self
            .template_aliases
            .iter()
            .filter(|(name, _)| name.contains("::"))
            .map(|(name, target)| (name.clone(), target.clone()))
            .collect::<Vec<_>>();
        self.restore_scope(scope);
        self.namespace = namespace;
        if result.is_ok() {
            self.classes.extend(classes);
            self.aliases.extend(aliases);
            self.template_aliases.extend(template_aliases);
        }
        result
    }
    fn class_definition(
        &mut self,
        generics: Vec<String>,
        defaults: Vec<Option<String>>,
        inherited: usize,
    ) -> Result<Class> {
        let outer_namespace = self.namespace.clone();
        let outer_generic = self.generic.clone();
        let usings = self.usings.clone();
        #[cfg(feature = "lsp")]
        let kind = if self.is("struct") { "struct" } else { "class" };
        #[cfg(feature = "lsp")]
        let mut public = kind == "struct";
        self.next();
        #[cfg(feature = "lsp")]
        let primary_index = self.pos;
        let primary_token = self.identifier()?;
        let primary = primary_token.text;
        let mut name = self.qualify(&primary);
        self.classes.insert(name.clone());
        let specialized = self.is("<");
        if self.is("<") {
            self.pos -= 1;
            name = self.ty()?.name;
        }
        let instance = if specialized || generics.len() == inherited {
            name.clone()
        } else {
            format!("{name}<{}>", generics[inherited..].join(","))
        };
        self.classes.insert(name.clone());
        #[cfg(feature = "lsp")]
        let mut declaration = self.class_metadata(primary_index, &name, kind);
        if self.is(";") {
            #[cfg(feature = "lsp")]
            self.finish_class_metadata(&name, declaration);
            return Ok(Class {
                usings,
                name,
                span: primary_token.span,
                base: None,
                inherit_constructors: false,
                generics,
                defaults,
                aliases: HashMap::new(),
                fields: vec![],
                methods: vec![],
                friends: vec![],
            });
        }
        let base = if self.take(":") {
            #[cfg(feature = "lsp")]
            if let Some(declaration) = &mut declaration {
                declaration.record_base_access(&self.peek().text);
            }
            self.take("public");
            self.take("protected");
            self.take("private");
            Some(self.ty()?)
        } else {
            None
        };
        self.expect("{")?;
        #[cfg(feature = "lsp")]
        if let Some(declaration) = &mut declaration {
            declaration.definition = true;
        }
        self.namespace = instance.clone();
        self.aliases.insert(primary.clone(), instance.clone());
        self.aliases.insert(name.clone(), instance.clone());
        let mut aliases = HashMap::new();
        let mut fields: Vec<Decl> = vec![];
        let mut methods: Vec<Function> = vec![];
        let mut friends = vec![];
        let mut inherit_constructors = false;
        let mut statics = Vec::new();
        let mut member_generics = vec![];
        let mut member_defaults = vec![];
        #[cfg(feature = "lsp")]
        let mut member_template = None;
        while !self.take("}") {
            #[cfg(feature = "lsp")]
            if self.symbol_query && self.peek().kind == 4 {
                break;
            }
            if self.take(";") {
                continue;
            }
            if self.is("public") || self.is("private") || self.is("protected") {
                #[cfg(feature = "lsp")]
                {
                    public = self.peek().text == "public";
                }
                self.next();
                self.expect(":")?;
                continue;
            }
            if self.take("template") {
                #[cfg(feature = "lsp")]
                {
                    member_template = Some(self.pos - 1);
                }
                self.expect("<")?;
                (member_generics, member_defaults) = self.template_parameters()?;
                continue;
            }
            if self.is("struct") || self.is("class") {
                #[cfg(feature = "lsp")]
                {
                    member_template = None;
                }
                let mut nested_generics = generics.clone();
                nested_generics.append(&mut member_generics);
                let mut nested_defaults = defaults.clone();
                nested_defaults.append(&mut member_defaults);
                let mut nested = self.class(nested_generics, nested_defaults, generics.len())?;
                let declarations = if self.take(";") {
                    Vec::new()
                } else {
                    #[cfg(feature = "lsp")]
                    {
                        self.symbol_type = self.pos..self.pos;
                    }
                    self.decls(Type::new(nested.name.clone()), None, true)?
                };
                #[cfg(feature = "lsp")]
                self.nested_field_metadata(&mut declaration, public, &declarations, &nested.name);
                fields.extend(declarations);
                friends.append(&mut nested.friends);
                self.nested_classes.push(nested);
                self.generic = outer_generic.clone();
                continue;
            }
            if self.take("typedef") {
                let ty = self.ty()?;
                let (ty, member) = if self.is("(") {
                    self.function_pointer(ty, true)?
                } else {
                    (ty, self.identifier()?)
                };
                self.expect(";")?;
                self.aliases.insert(self.qualify(&member.text), ty.spelling());
                aliases.insert(member.text, ty);
                continue;
            }
            if self.take("using") {
                #[cfg(feature = "lsp")]
                {
                    member_template = None;
                }
                let member = self.path()?;
                #[cfg(feature = "lsp")]
                let alias_token = self.pos - 1;
                if self.take("=") {
                    let mut ty = self.ty()?;
                    if self.is("(") {
                        ty = self.function_pointer(ty, false)?.0;
                    }
                    #[cfg(feature = "lsp")]
                    if self.symbol_query
                        && self
                            .type_candidates(ty.name.split('<').next().unwrap())
                            .len()
                            == 1
                    {
                        self.symbol_metadata.type_occurrences.push(TypeOccurrence {
                            token: alias_token,
                            name: ty.name.clone(),
                        });
                    }
                    if member_generics.is_empty() {
                        self.aliases.insert(self.qualify(&member), ty.spelling());
                        aliases.insert(member, ty);
                    } else {
                        self.template_aliases.insert(
                            self.qualify(&member),
                            (
                                std::mem::take(&mut member_generics),
                                std::mem::take(&mut member_defaults),
                                ty.spelling(),
                            ),
                        );
                    }
                    self.generic = outer_generic.clone();
                    self.expect(";")?;
                    continue;
                }
                let inherited_constructor = base.as_ref().is_some_and(|base| {
                    let primary_base = base.name.split('<').next().unwrap();
                    let short = primary_base.rsplit("::").next().unwrap();
                    member == format!("{primary_base}::{short}")
                        || member == format!("{short}::{short}")
                });
                if inherited_constructor {
                    inherit_constructors = true;
                } else {
                    let target = self.canonical_using(&member, false)?;
                    #[cfg(feature = "lsp")]
                    self.record_using_type(alias_token, &target);
                    self.add_using(Using::Declaration(target), false)?;
                }
                self.expect(";")?;
                continue;
            }
            #[cfg(feature = "lsp")]
            let member_start = member_template.take().unwrap_or(self.pos);
            while self.take("inline") || self.take("constexpr") {}
            let friend = self.take("friend");
            let is_static = self.take("static");
            while self.take("inline") || self.take("constexpr") {}
            self.take("explicit");
            let conversion = self.take("operator");
            let destructor = self.take("~");
            let constructor = !destructor
                && self.is(&primary)
                && self.tokens.get(self.pos + 1).is_some_and(|t| t.text == "(");
            let result = if conversion {
                self.ty()?
            } else if constructor || destructor {
                Type::new("void")
            } else {
                self.ty()?
            };
            #[cfg(feature = "lsp")]
            let field_type = self.symbol_type.clone();
            if !conversion && !constructor && self.is("(") {
                let (ty, member) = self.function_pointer(result, true)?;
                #[cfg(feature = "lsp")]
                {
                    self.symbol_type = field_type.clone();
                }
                let declarations = self.decls(ty, Some(member), true)?;
                #[cfg(feature = "lsp")]
                self.field_metadata(
                    &mut declaration,
                    public,
                    &declarations,
                    member_start..field_type.start,
                );
                fields.extend(declarations);
                continue;
            }
            let mut member = if conversion {
                Token {
                    text: "operator ".to_string() + &result.name,
                    kind: 0,
                    span: self.peek().span,
                    #[cfg(feature = "lsp")]
                    source_length: 0,
                }
            } else {
                let mut member = self.identifier()?;
                if destructor {
                    if member.text != primary {
                        return error(member.span, cpp_message!(DestructorName));
                    }
                    member.text.insert(0, '~');
                }
                member
            };
            if member.text == "operator" {
                member.text = self.operator_name()?;
            }
            if self.is("(") {
                let (params, variadic) = self.parameters()?;
                let method_scope = self.scope();
                self.locals
                    .extend(params.iter().flat_map(|param| param.names.iter().cloned()));
                self.take("const");
                self.take("noexcept");
                #[cfg(feature = "lsp")]
                let header_end = self.pos;
                let mut prefix = Vec::new();
                if constructor && self.take(":") {
                    loop {
                        let mut field = self.identifier()?;
                        if self.is("<") {
                            self.pos -= 1;
                            field.text = self.ty()?.name;
                        }
                        let args = if self.take("{") {
                            vec![Expr {
                                span: field.span,
                                kind: ExprKind::Init(self.args("}")?),
                            }]
                        } else {
                            self.expect("(")?;
                            self.args(")")?
                        };
                        if field.text == primary || field.text == name {
                            field.text = "__delegate".into();
                        }
                        prefix.push(Stmt {
                            span: field.span,
                            kind: StmtKind::Initialize(field.text, args),
                        });
                        if !self.take(",") {
                            break;
                        }
                    }
                }
                if prefix.len() > 1
                    && prefix
                        .iter()
                        .any(|s| matches!(&s.kind,StmtKind::Initialize(n,_) if n=="__delegate"))
                {
                    return error(member.span, cpp_message!(DelegationWithOtherInitializers));
                }
                let mut body = if self.take("=") {
                    let kind = if self.take("default") {
                        StmtKind::Defaulted
                    } else if self.take("delete") {
                        StmtKind::Deleted
                    } else {
                        return error(self.peek().span, cpp_message!(ExpectedDefaultOrDelete));
                    };
                    self.expect(";")?;
                    Stmt {
                        span: member.span,
                        kind,
                    }
                } else if self.take(";") {
                    Stmt {
                        span: member.span,
                        kind: StmtKind::Empty,
                    }
                } else {
                    self.function_body(&params)?
                };
                self.restore_scope(method_scope);
                if let StmtKind::Block(items) = &mut body.kind {
                    prefix.append(items);
                    *items = prefix;
                }
                let mut function = Function {
                    usings: self.usings.clone(),
                    variadic,
                    is_static,
                    generics: std::mem::take(&mut member_generics),
                    defaults: std::mem::take(&mut member_defaults),
                    name: if constructor {
                        name.clone()
                    } else {
                        member.text
                    },
                    params,
                    result,
                    body,
                    span: member.span,
                };
                if friend {
                    if !self.namespace_scope.is_empty() {
                        function.name = format!("{}::{}", self.namespace_scope, function.name);
                    }
                    function.generics.splice(0..0, generics.iter().cloned());
                    function.defaults.splice(0..0, defaults.iter().cloned());
                    self.declarations.insert(function.name.clone());
                    friends.push(function);
                } else {
                    #[cfg(feature = "lsp")]
                    self.method_metadata(
                        &mut declaration,
                        public,
                        &function,
                        member_start..header_end,
                    );
                    methods.push(function);
                }
            } else {
                #[cfg(feature = "lsp")]
                {
                    self.symbol_type = field_type.clone();
                }
                let declarations = self.decls(result, Some(member), true)?;
                #[cfg(feature = "lsp")]
                self.field_metadata(
                    &mut declaration,
                    public,
                    &declarations,
                    member_start..field_type.start,
                );
                for declaration in &declarations {
                    for name in &declaration.names {
                        self.values.insert(self.qualify(name));
                    }
                }
                if is_static {
                    statics.extend(declarations);
                } else {
                    fields.extend(declarations);
                }
            }
            self.generic = outer_generic.clone();
        }
        // Fields may be declared after constructors. Resolve and order member
        // initializers only after the complete class definition is available.
        for method in &mut methods {
            if method.name != name {
                continue;
            }
            if let StmtKind::Block(body) = &mut method.body.kind {
                let count = body
                    .iter()
                    .take_while(|statement| matches!(statement.kind, StmtKind::Initialize(_, _)))
                    .count();
                for statement in &body[..count] {
                    if let StmtKind::Initialize(field, _) = &statement.kind {
                        if !fields.iter().any(|d| d.names.contains(field))
                            && base.as_ref().is_none_or(|b| b.name != *field)
                            && field != "__delegate"
                        {
                            return error(statement.span, cpp_message!(UnknownInitializerField));
                        }
                    }
                }
                body[..count].sort_by_key(|statement| {
                    let StmtKind::Initialize(field, _) = &statement.kind else {
                        unreachable!()
                    };
                    if base.as_ref().is_some_and(|base| base.name == *field) {
                        0
                    } else {
                        fields
                            .iter()
                            .flat_map(|d| &d.names)
                            .position(|name| name == field)
                            .map_or(usize::MAX, |position| position + 1)
                    }
                });
            }
        }
        let static_names = statics
            .iter()
            .flat_map(|d| &d.names)
            .chain(
                methods
                    .iter()
                    .filter(|method| method.is_static)
                    .map(|method| &method.name),
            )
            .map(|member| (member.clone(), format!("{instance}::{member}")))
            .collect();
        for function in methods.iter_mut().chain(&mut friends) {
            crate::cpp::templates::qualify_static_members(function, &static_names);
        }
        for declaration in fields.iter_mut().chain(&mut statics) {
            crate::cpp::templates::qualify_static_initializer(declaration, &static_names);
        }
        for mut declaration in statics {
            for field in &mut declaration.names {
                *field = format!("{instance}::{field}");
            }
            self.static_members.push(declaration);
        }
        let class_usings = self.usings.clone();
        self.namespace = outer_namespace;
        self.generic = outer_generic;
        self.usings = usings.clone();
        #[cfg(feature = "lsp")]
        self.finish_class_metadata(&name, declaration);
        Ok(Class {
            usings: class_usings,
            name,
            span: primary_token.span,
            base,
            inherit_constructors,
            generics,
            defaults,
            aliases,
            fields,
            methods,
            friends,
        })
    }
}
