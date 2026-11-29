use super::*;

impl Parser {
    pub(super) fn program(&mut self, nested: bool) -> Result<Program> {
        let p = self;
        let mut program = Program {
            globals: vec![],
            functions: vec![],
            deduction_guides: vec![],
            classes: vec![],
            global_usings: HashMap::new(),
            namespace_usings: HashMap::new(),
            declaration_spans: HashMap::new(),
            extern_globals: HashSet::new(),
        };
        let mut generics = vec![];
        let mut defaults = vec![];
        while p.peek().kind != 4 {
            if nested && p.take("}") {
                return Ok(program);
            }
            if p.take("namespace") {
                let namespace_span = p.peek().span;
                let name = p.path()?;
                p.expect("{")?;
                let outer = p.namespace.clone();
                let outer_namespace_scope = p.namespace_scope.clone();
                let outer_usings = p.usings.clone();
                let outer_constants = p.constants.clone();
                p.namespace = p.qualify(&name);
                p.namespace_scope = p.namespace.clone();
                program
                    .declaration_spans
                    .entry(p.namespace.clone())
                    .or_insert(namespace_span);
                let mut scope = p.namespace.as_str();
                let mut inherited = Vec::new();
                while !scope.is_empty() && scope != outer {
                    p.namespaces.insert(scope.into());
                    p.namespace_using_spans.entry(scope.into()).or_default();
                    if let Some(usings) = p.namespace_usings.get(scope) {
                        inherited.push(usings);
                    }
                    scope = scope.rsplit_once("::").map_or("", |(parent, _)| parent);
                }
                for usings in inherited.into_iter().rev() {
                    p.usings.extend(usings.iter().cloned());
                }
                let child = p.program(true);
                p.namespace = outer;
                p.namespace_scope = outer_namespace_scope;
                p.usings = outer_usings;
                p.constants = outer_constants;
                let mut child = child?;
                program.globals.append(&mut child.globals);
                program.functions.append(&mut child.functions);
                program.deduction_guides.append(&mut child.deduction_guides);
                program.classes.append(&mut child.classes);
                program.global_usings.extend(child.global_usings);
                program.extern_globals.extend(child.extern_globals);
                for (name, span) in child.declaration_spans {
                    program.declaration_spans.entry(name).or_insert(span);
                }
                continue;
            }
            if p.take(";") {
                continue;
            }
            if p.take("using") {
                if p.take("namespace") {
                    let target = p.path()?;
                    let target = p.canonical_using(&target, true)?;
                    p.add_using(Using::Namespace(target), true)?;
                    p.expect(";")?;
                } else {
                    let n = p.path()?;
                    #[cfg(feature = "lsp")]
                    let alias_token = p.pos - 1;
                    if p.take("=") {
                        let mut ty = p.ty()?;
                        let mut dims = Vec::new();
                        while p.take("[") {
                            let x = p.expr(2)?;
                            p.expect("]")?;
                            dims.push(constant(&x, &p.constants).ok_or_else(|| crate::Diagnostic {
                                span: x.span,
                                message: cpp_message!(AliasArrayLength),
                            })?);
                        }
                        if !dims.is_empty() {
                            ty.name = format!(
                                "__array_alias<{},{}>",
                                ty.name,
                                dims.iter()
                                    .map(i128::to_string)
                                    .collect::<Vec<_>>()
                                    .join(",")
                            );
                        }
                        if p.is("(") {
                            ty = p.function_pointer(ty, false)?.0;
                        }
                        #[cfg(feature = "lsp")]
                        if p.symbol_query
                            && p.type_candidates(ty.name.split('<').next().unwrap()).len() == 1
                        {
                            p.symbol_metadata.type_occurrences.push(TypeOccurrence {
                                token: alias_token,
                                name: ty.name.clone(),
                            });
                        }
                        if generics.is_empty() {
                            p.aliases.insert(p.qualify(&n), ty.spelling());
                        } else {
                            p.template_aliases.insert(
                                p.qualify(&n),
                                (
                                    std::mem::take(&mut generics),
                                    std::mem::take(&mut defaults),
                                    ty.spelling(),
                                ),
                            );
                        }
                    } else {
                        let target = p.canonical_using(&n, false)?;
                        #[cfg(feature = "lsp")]
                        p.record_using_type(alias_token, &target);
                        p.add_using(Using::Declaration(target), true)?;
                    }
                    while p.take(",") {
                        let target = p.path()?;
                        let target = p.canonical_using(&target, false)?;
                        #[cfg(feature = "lsp")]
                        p.record_using_type(p.pos - 1, &target);
                        p.add_using(Using::Declaration(target), true)?;
                    }
                    p.expect(";")?;
                }
                p.generic.clear();
                continue;
            }
            if p.take("typedef") {
                let ty = p.ty()?;
                let (ty, n) = if p.is("(") {
                    let (t, n) = p.function_pointer(ty, true)?;
                    (t, n)
                } else {
                    (ty, p.identifier()?)
                };
                p.expect(";")?;
                #[cfg(feature = "lsp")]
                if p.symbol_query
                    && p.type_candidates(ty.name.split('<').next().unwrap()).len() == 1
                {
                    if let Some(token) = p.tokens.iter().position(|token| {
                        token.span.line == n.span.line && token.span.column == n.span.column
                    }) {
                        p.symbol_metadata.type_occurrences.push(TypeOccurrence {
                            token,
                            name: ty.name.clone(),
                        });
                    }
                }
                p.aliases.insert(p.qualify(&n.text), ty.spelling());
                continue;
            }
            if p.take("template") {
                p.expect("<")?;
                if p.close_angle() {
                    continue;
                }
                (generics, defaults) = p.template_parameters()?;
                continue;
            }
            if p.is("struct") || p.is("class") {
                let class_span = p.peek().span;
                let mut class = p.class(
                    std::mem::take(&mut generics),
                    std::mem::take(&mut defaults),
                    0,
                )?;
                let terminated = p.take(";");
                #[cfg(feature = "lsp")]
                let terminated = terminated || (p.symbol_query && p.peek().kind == 4);
                if !terminated {
                    let declarations = p.decls(Type::new(class.name.clone()), None, true)?;
                    p.append_globals(&mut program, declarations, true, None);
                }
                program
                    .declaration_spans
                    .entry(class.name.clone())
                    .or_insert(class_span);
                for nested in &p.nested_classes {
                    program
                        .declaration_spans
                        .entry(nested.name.clone())
                        .or_insert(class_span);
                }
                program.functions.append(&mut class.friends);
                program.classes.append(&mut p.nested_classes);
                let statics = std::mem::take(&mut p.static_members);
                p.append_globals(&mut program, statics, false, Some(&class.usings));
                program.classes.push(class);
                p.generic.clear();
                continue;
            }
            #[cfg(feature = "lsp")]
            let declaration_start = p.pos;
            let external = p.is("extern");
            let ty = p.ty()?;
            if p.is("(")
                && p.classes.contains(&ty.name)
                && ty.reference.is_none()
                && !p.tokens.get(p.pos + 1).is_some_and(|t| t.text == "*")
            {
                let span = p.tokens[p.pos - 1].span;
                let (params, variadic) = p.parameters()?;
                p.expect("->")?;
                let result = p.ty()?;
                if result.reference.is_some()
                    || !result.name.ends_with('>')
                    || !result.name.strip_prefix(&ty.name).is_some_and(|suffix| suffix.starts_with('<'))
                {
                    return error(span, cpp_message!(InvalidDeductionGuideReturn));
                }
                p.expect(";")?;
                program.deduction_guides.push(Function {
                    name: ty.name,
                    params,
                    result,
                    variadic,
                    is_static: false,
                    generics: std::mem::take(&mut generics),
                    defaults: std::mem::take(&mut defaults),
                    usings: p.usings.clone(),
                    body: Stmt { span, kind: StmtKind::Empty },
                    span,
                });
                p.generic.clear();
                continue;
            }
            if p.is("(") {
                let (ty, name) = p.function_pointer(ty, true)?;
                let declarations = p.decls(ty, Some(name), true)?;
                p.record_extern_globals(&mut program, &declarations, external);
                p.append_globals(&mut program, declarations, true, None);
                continue;
            }
            let mut name = p.identifier()?;
            while p.take("::") {
                name.text.push_str("::");
                name.text.push_str(&p.identifier()?.text);
            }
            if name.text == "operator" {
                name.text = p.operator_name()?;
            }
            if p.is("<") {
                p.pos -= 1;
                name.text = p.ty()?.name;
            }
            #[cfg(feature = "lsp")]
            let parameters_start = p.pos;
            if let Some((params, variadic)) = p.function_parameters()? {
                p.declarations.insert(p.qualify(&name.text));
                program
                    .declaration_spans
                    .entry(p.qualify(&name.text))
                    .or_insert(name.span);
                #[cfg(feature = "lsp")]
                let parameters_end = p.pos;
                #[cfg(feature = "lsp")]
                if p.symbol_query {
                    // Parameter names and defaults do not change function identity.
                    let signature = p.function_signature(&params, variadic);
                    p.symbol_metadata
                        .parameter_types
                        .insert((name.span.line, name.span.column), signature);
                }
                p.take("const");
                p.take("noexcept");
                #[cfg(feature = "lsp")]
                if p.symbol_query {
                    let mut ranges = vec![declaration_start..parameters_start + 1];
                    let mut complete = true;
                    for (index, param) in params.iter().enumerate() {
                        if let Some(spelling) = p
                            .symbol_metadata
                            .declarations
                            .get(&(param.span.line, param.span.column))
                        {
                            if index > 0 {
                                let start = spelling[0].start;
                                ranges.push(start - 1..start);
                            }
                            ranges.extend(spelling.iter().cloned());
                        } else {
                            complete = false;
                        }
                    }
                    // The closing parenthesis and any supported suffixes.
                    let close =
                        if p.tokens[parameters_start + 1].text == "void" && params.is_empty() {
                            parameters_start + 1
                        } else {
                            parameters_end - 1
                        };
                    if variadic {
                        let ellipsis = parameters_end - 2;
                        ranges.push(
                            if params.is_empty() {
                                ellipsis
                            } else {
                                ellipsis - 1
                            }..ellipsis + 1,
                        );
                    }
                    ranges.push(close..p.pos);
                    if complete {
                        p.symbol_metadata
                            .declarations
                            .insert((name.span.line, name.span.column), ranges);
                    }
                }
                if p.take(";") {
                    // Prototypes belong to the translation unit too: they
                    // establish native visibility and participate in overloads.
                    program.functions.push(Function {
                        usings: p.usings.clone(),
                        variadic,
                        is_static: false,
                        generics: std::mem::take(&mut generics),
                        defaults: std::mem::take(&mut defaults),
                        name: p.qualify(&name.text),
                        params,
                        result: ty,
                        body: Stmt {
                            kind: StmtKind::Empty,
                            span: name.span,
                        },
                        span: name.span,
                    });
                    generics.clear();
                    defaults.clear();
                    p.generic.clear();
                    continue;
                }
                let body = p.function_body(&params)?;
                let function = Function {
                    usings: p.usings.clone(),
                    variadic,
                    is_static: false,
                    generics: std::mem::take(&mut generics),
                    defaults: std::mem::take(&mut defaults),
                    name: p.qualify(&name.text),
                    params,
                    result: ty,
                    body,
                    span: name.span,
                };
                if let Some((owner, member)) = function.name.rsplit_once("::") {
                    if let Some(class) = program.classes.iter_mut().find(|c| c.name == owner) {
                        let is_static = class
                            .methods
                            .iter()
                            .find(|f| f.name == member)
                            .is_some_and(|f| f.is_static);
                        for prototype in class.methods.extract_if(.., |method| {
                            method.name == member && matches!(method.body.kind, StmtKind::Empty)
                        }) {
                            #[cfg(feature = "lsp")]
                            if p.symbol_query {
                                p.symbol_metadata
                                    .callable_declarations
                                    .push((prototype, Some(owner.into())));
                            }
                            #[cfg(not(feature = "lsp"))]
                            let _ = prototype;
                        }
                        let mut method = function.clone();
                        method.name = member.into();
                        method.is_static = is_static;
                        class.methods.push(method);
                    } else {
                        program.functions.push(function);
                    }
                } else {
                    program.functions.push(function);
                }
                p.generic.clear();
                defaults.clear();
            } else {
                let ds = p.decls(ty, Some(name), true)?;
                p.record_extern_globals(&mut program, &ds, external);
                p.remember_constants(&ds);
                p.append_globals(&mut program, ds, true, None);
            }
        }
        if !nested {
            program.namespace_usings = std::mem::take(&mut p.namespace_using_spans);
        }
        Ok(program)
    }
    fn record_extern_globals(&self, program: &mut Program, declarations: &[Decl], external: bool) {
        if external {
            program.extern_globals.extend(
                declarations
                    .iter()
                    .filter(|declaration| declaration.init.is_empty())
                    .map(|declaration| (declaration.span.line, declaration.span.column)),
            );
        }
    }

    fn append_globals(
        &mut self,
        program: &mut Program,
        declarations: Vec<Decl>,
        qualify: bool,
        usings: Option<&[Using]>,
    ) {
        for mut declaration in declarations {
            if qualify {
                for name in &mut declaration.names {
                    *name = self.qualify(name);
                }
            }
            for name in &declaration.names {
                program
                    .declaration_spans
                    .entry(name.clone())
                    .or_insert(declaration.span);
            }
            program.global_usings.insert(
                (declaration.span.line, declaration.span.column),
                usings.unwrap_or(&self.usings).to_vec(),
            );
            self.declarations.extend(declaration.names.iter().cloned());
            self.values.extend(declaration.names.iter().cloned());
            program.globals.push(declaration);
        }
    }
    pub(super) fn operator_name(&mut self) -> Result<String> {
        let op = self.next();
        let symbol = match op.text.as_str() {
            "[" => {
                self.expect("]")?;
                "[]"
            }
            "(" => {
                self.expect(")")?;
                "()"
            }
            "+" | "-" | "*" | "/" | "%" | "&" | "|" | "^" | "<<" | ">>" | "++" | "--" | "="
            | "+=" | "-=" | "*=" | "/=" | "%=" | "&=" | "|=" | "^=" | "<<=" | ">>=" | "=="
            | "!=" | "<" | ">" | "<=" | ">=" | "!" | "~" => &op.text,
            _ => return error(op.span, cpp_message!(UnsupportedOverloadedOperator)),
        };
        Ok(format!("operator{symbol}"))
    }
}
