use super::super::token;
use super::*;

/// The runtime compiler and editor queries share exactly one declaration catalog.
pub(super) fn catalog(p: &cpp::Program) -> Result<Lowerer> {
    let mut l = Lowerer::new();
    l.declaration_spans = p.declaration_spans.clone();
    l.namespace_usings = p.namespace_usings.clone();
    for cl in &p.classes {
        l.definition_sources.insert(cl.name.clone(), true);
        l.classes.insert(cl.name.clone(), cl.clone());
    }
    let mut guides = HashMap::<String, Vec<_>>::new();
    for guide in &p.deduction_guides {
        guides
            .entry(guide.name.clone())
            .or_default()
            .push(guide.clone());
    }
    l.deduction_guides = guides
        .into_iter()
        .map(|(name, guides)| (name, guides.into()))
        .collect();
    for mut f in p
        .functions
        .iter()
        .filter(|function| !redundant_prototype(function, p))
        .cloned()
    {
        let first_span = if p
            .declaration_spans
            .get(&f.name)
            .is_some_and(|span| (span.line, span.column) < (f.span.line, f.span.column))
        {
            p.functions
                .iter()
                .filter(|other| same_function_signature(other, &f))
                .map(|other| other.span)
                .min_by_key(|span| (span.line, span.column))
                .unwrap_or(f.span)
        } else {
            f.span
        };
        let native = if matches!(f.body.kind, cpp::StmtKind::Empty) {
            crate::stdlib::lookup(&f.name)?.filter(|declaration| {
                declaration.variadic == f.variadic
                    && declaration.parameters.len() == f.params.len()
                    && native_signature_type(&f.result, declaration.result)
                    && f.params
                        .iter()
                        .zip(&declaration.parameters)
                        .all(|(parameter, native)| native_signature_type(&parameter.ty, *native))
            })
        } else {
            None
        };
        if f.generics.is_empty() && f.name != "main" {
            let group = f.name.clone();
            let list = l.overloads.entry(group.clone()).or_default();
            f.name = format!("{group}@{}", list.len());
            list.push(f.clone());
        }
        l.function_declarations
            .insert((f.span.line, f.span.column), first_span);
        l.declaration_spans
            .entry(f.name.clone())
            .and_modify(|span| {
                if (first_span.line, first_span.column) < (span.line, span.column) {
                    *span = first_span;
                }
            })
            .or_insert(first_span);
        l.definition_sources.insert(f.name.clone(), true);
        if let Some(native) = native {
            l.native_bindings.insert(f.name.clone(), native);
        }
        if f.generics.is_empty() {
            if !matches!(
                f.body.kind,
                cpp::StmtKind::Deleted | cpp::StmtKind::Defaulted | cpp::StmtKind::Empty
            ) && !f.params.iter().any(|p| p.ty.base_name() == "auto")
            {
                l.pending.push((f.clone(), None, 0));
            }
            l.functions.insert(f.name.clone(), f);
        } else {
            l.templates.entry(f.name.clone()).or_default().push(f);
        }
    }
    Ok(l)
}

fn native_signature_type(ty: &cpp::Type, native: crate::stdlib::NativeType) -> bool {
    let name = ty.unqualified_name();
    ty.reference.is_none()
        && match native {
            crate::stdlib::NativeType::VaList => name == "__builtin_va_list",
            crate::stdlib::NativeType::Void => name == "void",
            crate::stdlib::NativeType::Scalar(scalar) => {
                Ty::primitive(name).is_some_and(|ty| ty.numeric() && ty.scalar() == scalar)
            }
            crate::stdlib::NativeType::Pointer(pointee, constant) => {
                name.strip_suffix('*').is_some_and(|name| {
                    let bare = cpp::Type::strip_const(name);
                    bare.is_some() == constant
                        && match pointee {
                            None => bare.unwrap_or(name) == "void",
                            Some(scalar) => Ty::primitive(bare.unwrap_or(name))
                                .is_some_and(|ty| ty.numeric() && ty.scalar() == scalar),
                        }
                })
            }
        }
}

// A redeclaration must not become a second, ambiguous callable overload.
fn redundant_prototype(function: &cpp::Function, program: &cpp::Program) -> bool {
    matches!(function.body.kind, cpp::StmtKind::Empty)
        && program.functions.iter().any(|other| {
            same_function_signature(other, function)
                && (!matches!(other.body.kind, cpp::StmtKind::Empty)
                    || (other.span.line, other.span.column)
                        < (function.span.line, function.span.column))
        })
}

fn same_function_signature(other: &cpp::Function, function: &cpp::Function) -> bool {
    other.name == function.name
        && other.generics == function.generics
        && other.variadic == function.variadic
        && other.result.name == function.result.name
        && other.result.reference == function.result.reference
        && other.params.len() == function.params.len()
        && other.params.iter().zip(&function.params).all(|(a, b)| {
            a.ty.parameter_name() == b.ty.parameter_name()
                && a.ty.reference == b.ty.reference
                && a.dims.len() == b.dims.len()
        })
}

pub fn compile(p: &cpp::Program, emit: bool) -> Result<Vec<u8>> {
    for function in &p.functions {
        if !matches!(function.body.kind, cpp::StmtKind::Empty)
            && !function.name.contains("::")
            && crate::stdlib::is_private(&function.name)
        {
            return crate::error(
                function.span,
                cpp_message!(BuiltinConflict, function.name),
            );
        }
    }
    let mut l = catalog(p)?;
    let has_global_definitions = p.globals.iter().any(|declaration| {
        !p.extern_globals
            .contains(&(declaration.span.line, declaration.span.column))
    });
    for d in &p.globals {
        if let Some(owner) = qualified_scope(&d.names[0]) {
            if let Some(class) = l.classes.get(split(owner).0) {
                if !class.generics.is_empty() && class.generics.iter().any(|g| owner.contains(g)) {
                    l.static_templates.push((
                        class.generics.clone(),
                        d.clone(),
                        p.global_usings
                            .get(&(d.span.line, d.span.column))
                            .cloned()
                            .unwrap_or_default(),
                    ));
                    continue;
                }
            }
        }
        l.span = d.span;
        l.definition_span = Some(d.span);
        l.namespace = qualified_scope(&d.names[0]).unwrap_or("").into();
        l.usings = vec![
            p.global_usings
                .get(&(d.span.line, d.span.column))
                .cloned()
                .unwrap_or_default(),
        ];
        if d.names.len() != 1 {
            return crate::error(d.span, cpp_message!(GlobalStructuredBinding));
        }
        let t = l.declared(&d.ty).map_err(|diagnostic| {
            diagnostic.unwrap_or_else(|| crate::Diagnostic {
                span: d.span,
                message: cpp_message!(UnsupportedGlobalType),
            })
        })?;
        if p.extern_globals.contains(&(d.span.line, d.span.column)) {
            continue;
        }
        let t = if !d.dims.is_empty() {
            let dimensions = l.dimensions(d).map_err(|_| crate::Diagnostic {
                span: d.span,
                message: cpp_message!(ArrayLengthConstant),
            })?;
            Ty::Array(Box::new(t), dimensions)
        } else {
            t
        };
        let slot = l.reserve_static(&t, 0).map_err(|_| crate::Diagnostic {
            span: d.span,
            message: cpp_message!(GlobalMemoryLimit),
        })?;
        if let Some(value) = l.constant_initializer(d, &t) {
            l.constants.insert(d.names[0].clone(), value);
        }
        if l.globals.insert(d.names[0].clone(), (Some(slot), t)).is_some() {
            return crate::error(d.span, cpp_message!(DuplicateGlobal));
        }
    }
    l.initialize_exit_queue().map_err(|_| crate::Diagnostic {
        span: l.span,
        message: cpp_message!(GlobalMemoryLimit),
    })?;
    let mut output = vec![];
    if has_global_definitions {
        l.vars = vec![HashMap::new()];
        l.storage = vec![ScopeStorage::default()];
        l.owner = None;
        l.lifetimes = vec![vec![]];
        let mut body = vec![];
        for d in &p.globals {
            if p.extern_globals.contains(&(d.span.line, d.span.column))
                || !l.globals.contains_key(&d.names[0])
            {
                continue;
            }
            l.namespace = qualified_scope(&d.names[0]).unwrap_or("").into();
            l.usings = vec![
                p.global_usings
                    .get(&(d.span.line, d.span.column))
                    .cloned()
                    .unwrap_or_default(),
            ];
            l.definition_span = Some(d.span);
            let (slot, t) = l.globals[&d.names[0]].clone();
            let StaticSlot { offset, layout } = slot.unwrap();
            if let Ty::Array(inner, dims) = t {
                if matches!(inner.unqualified(), Ty::Object(_)) {
                    let initialized = l
                        .initialize_array(
                            static_address(offset, d.span),
                            &inner,
                            &dims,
                            &d.init,
                            d.span,
                        )
                        .map_err(|_| crate::Diagnostic {
                            span: d.span,
                            message: cpp_message!(ArrayInitializationFailed),
                        })?;
                    body.push(initialized);
                    body.extend(
                        l.register_exit(
                            static_address(offset, d.span),
                            &Ty::Array(inner.clone(), dims.clone()),
                            d.span,
                        )
                        .map_err(|_| crate::Diagnostic {
                            span: d.span,
                            message: cpp_message!(GlobalArrayDestructor),
                        })?,
                    );
                    body.extend(
                        l.temporary_cleanup(0, d.span)
                            .map_err(|_| crate::Diagnostic {
                                span: d.span,
                                message: cpp_message!(GlobalTemporaryDestructor),
                            })?,
                    );
                    continue;
                }
                if d.init.len() > layout.length {
                    return crate::error(d.span, cpp_message!(ArrayInitializerCount));
                }
                for (i, x) in d.init.iter().enumerate() {
                    let value = l
                        .expr(x)
                        .map_err(|_| crate::Diagnostic {
                            span: x.span,
                            message: cpp_message!(IntegerArrayInitializer),
                        })?
                        .0;
                    body.push(stmt(
                        c::StmtKind::Expr(
                            assign(
                                typed_mem(
                                    static_address(offset + i as i32 * inner.size(), x.span),
                                    &inner,
                                    x.span,
                                ),
                                value,
                                x.span,
                            )
                            .unwrap(),
                        ),
                        x.span,
                    ));
                }
                body.extend(
                    l.temporary_cleanup(0, d.span)
                        .map_err(|_| crate::Diagnostic {
                            span: d.span,
                            message: cpp_message!(GlobalTemporaryDestructor),
                        })?,
                );
                continue;
            }
            let value = (|| -> Lower<c::Expr> {
                let args = d
                    .init
                    .iter()
                    .map(|x| l.expr(x))
                    .collect::<Lower<Vec<_>>>()?;
                if let Ty::Object(name) = t.unqualified() {
                    if d.list {
                        l.construct_list(name, args, d.span)
                    } else {
                        l.construct(name, args, d.span)
                    }
                } else if args.len() == 1 {
                    l.coerce(args.into_iter().next().unwrap(), &t, d.span)
                } else if args.is_empty() && !matches!(t, Ty::Ref(..)) {
                    Ok(cast(num(0, d.span), t.scalar(), d.span))
                } else {
                    Err(None)
                }
            })()
            .map_err(|diagnostic| {
                diagnostic.unwrap_or_else(|| crate::Diagnostic {
                    span: l.span,
                    message: cpp_message!(UnsupportedGlobalInitializer),
                })
            })?;
            let value =
                l.persistent_reference(value, &t, d.span)
                    .map_err(|_| crate::Diagnostic {
                        span: d.span,
                        message: cpp_message!(GlobalReferenceInitialization),
                    })?;
            if matches!(t, Ty::Ref(..)) {
                l.extend_reference(&value);
            }
            body.push(stmt(
                c::StmtKind::Expr(
                    assign(
                        typed_mem(static_address(offset, d.span), &t, d.span),
                        value,
                        d.span,
                    )
                    .unwrap(),
                ),
                d.span,
            ));
            body.extend(l.register_exit_slot(offset, &t, d.span).map_err(|_| {
                crate::Diagnostic {
                    span: d.span,
                    message: cpp_message!(GlobalDestructor),
                }
            })?);
            let retained = std::mem::take(&mut l.lifetimes[0]);
            for (object, ty) in retained {
                body.extend(l.register_exit(object, &ty, d.span).map_err(|_| {
                    crate::Diagnostic {
                        span: d.span,
                        message: cpp_message!(GlobalReferenceDestructor),
                    }
                })?);
            }
            body.extend(
                l.temporary_cleanup(0, d.span)
                    .map_err(|_| crate::Diagnostic {
                        span: d.span,
                        message: cpp_message!(GlobalTemporaryDestructor),
                    })?,
            );
        }
        let sp = Span { line: 1, column: 1 };
        for (n, t) in l.temporaries.drain(..) {
            let mut d = decl(n, num(0, sp), sp);
            if let c::StmtKind::Declare(ds) = &mut d.kind {
                ds[0].scalar = t;
            }
            body.insert(0, d);
        }
        body.push(stmt(
            c::StmtKind::Expr(
                assign(mem(static_address(GLOBAL_INIT_OFFSET, sp), sp), num(1, sp), sp).unwrap(),
            ),
            sp,
        ));
        output.push(c::Function {
            variadic: false,
            scalar: c::Scalar::Int,
            name: "__initialize".into(),
            span: sp,
            params: vec![],
            is_void: true,
            body: stmt(
                c::StmtKind::If(
                    bin(
                        "==",
                        mem(static_address(GLOBAL_INIT_OFFSET, sp), sp),
                        num(0, sp),
                        sp,
                    ),
                    Box::new(stmt(c::StmtKind::Block(body), sp)),
                    None,
                ),
                sp,
            ),
        });
    }
    while let Some((f, owner, depth)) = l.pending.pop() {
        l.template_depth = depth;
        let mut lowered = l.function(&f, owner).map_err(|diagnostic| {
            diagnostic.unwrap_or_else(|| crate::Diagnostic {
                span: l.span,
                message: cpp_message!(UnsupportedBackendSyntax),
            })
        })?;
        if f.name == "main" && has_global_definitions {
            if let c::StmtKind::Block(body) = &mut lowered.body.kind {
                body.insert(
                    0,
                    stmt(
                        c::StmtKind::Expr(call("__initialize", vec![], f.span)),
                        f.span,
                    ),
                );
            }
        }
        output.push(lowered);
    }
    output.append(&mut l.native_functions);
    crate::wasm::compile_with_statics(output, l.next_global, &l.exit_run, emit)
}

/// Lower only the trusted scalar runtime, without the C++ library, globals,
/// initialization guards, or exit queue. Register every helper before any body.
pub(crate) fn compile_runtime(source: &str) -> Result<Vec<c::Function>> {
    let program = super::super::parse_runtime(token::preprocess(source)?)?;
    if !program.classes.is_empty() || !program.globals.is_empty() {
        return crate::error(Span { line: 1, column: 1 }, cpp_message!(NativeRuntimeScalar));
    }
    let mut l = Lowerer::new();
    l.scalar_runtime = true;
    for f in program.functions {
        if !f.generics.is_empty() {
            return crate::error(f.span, cpp_message!(InvalidNativeRuntimeFunction));
        }
        if l.functions.contains_key(&f.name) {
            return crate::error(f.span, cpp_message!(DuplicateNativeRuntime));
        }
        l.pending.push((f.clone(), None, 0));
        l.functions.insert(f.name.clone(), f);
    }
    let mut output = vec![];
    while let Some((f, owner, depth)) = l.pending.pop() {
        l.template_depth = depth;
        let lowered = l.function(&f, owner).map_err(|diagnostic| {
            diagnostic.unwrap_or_else(|| crate::Diagnostic {
                span: l.span,
                message: cpp_message!(UnsupportedNativeRuntimeFunction, f.name),
            })
        })?;
        output.push(lowered);
    }
    if l.next_global != GLOBALS_START || !l.native_functions.is_empty() {
        return crate::error(l.span, cpp_message!(NativeRuntimeStaticStorage));
    }
    Ok(output)
}
