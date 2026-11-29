use super::*;

impl Lowerer {
    pub(super) fn storage_shape(&mut self, ty: &Ty, place: StoragePlace) -> Lower<(i32, i32)> {
        if let (StoragePlace::Inline, Ty::Object(name)) = (place, ty.unqualified()) {
            if !self.layouts.contains_key(name) {
                self.layout(name)?;
            }
            let layout = self.layouts.get(name).ok_or(None)?;
            // A field cannot contain its own incomplete type by value.
            if layout.size == 0 {
                return Err(None);
            }
            return Ok((layout.size, layout.alignment));
        }
        Ok((ty.size(), ty.size()))
    }

    pub(super) fn layout(&mut self, n: &str) -> Lower<Layout> {
        if let Some(l) = self.layouts.get(n) {
            return Ok(l.clone());
        }
        self.instantiate_at_depth(n.contains('<'), |lowerer| lowerer.layout_uncached(n))
    }

    fn layout_uncached(&mut self, n: &str) -> Lower<Layout> {
        let (primary, args) = split(n);
        let selection = match self.class_selection(n, primary, &args) {
            Ok(selection) => selection.ok_or(None)?,
            Err(()) => return self.fail(cpp_message!(AmbiguousSpecialization, n)),
        };
        let cl = selection.definition.clone();
        let bindings = self.bound_bindings(&selection.bindings)?;
        let definition = Some(cl.span);
        let saved = (
            std::mem::replace(
                &mut self.namespace,
                qualified_scope(&cl.name).unwrap_or("").into(),
            ),
            std::mem::replace(&mut self.usings, vec![cl.usings.clone()]),
            std::mem::replace(&mut self.definition_span, definition),
            std::mem::replace(&mut self.vars, vec![HashMap::new()]),
        );
        let result = self.layout_definition(n, cl, bindings);
        (self.namespace, self.usings, self.definition_span, self.vars) = saved;
        result
    }

    fn layout_definition(
        &mut self,
        n: &str,
        cl: cpp::Class,
        bindings: HashMap<String, String>,
    ) -> Lower<Layout> {
        let primary = split(n).0;
        let base = qualified_scope(&cl.name)
            .filter(|scope| scope.contains('<'))
            .map_or(cl.name.as_str(), |scope| &cl.name[scope.len() + 2..]);
        if bindings.len() != cl.generics.len() {
            return Err(None);
        }
        // Register first so fields and methods may refer to their own class.
        let mut layout = Layout {
            place: StoragePlace::Inline,
            fields: HashMap::new(),
            order: vec![],
            inherited_count: 0,
            defaults: HashMap::new(),
            parent: None,
            methods: HashMap::new(),
            aggregate: None,
            size: 0,
            alignment: 1,
        };
        self.layouts.insert(n.into(), layout.clone());
        if let Some(parent) = &cl.base {
            let parent_name = super::templates::substitute(&parent.name, &bindings);
            let parent_ty = self.ty(&parent_name)?;
            let Ty::Object(parent_name) = parent_ty else {
                return Err(None);
            };
            let inherited = self.layout(&parent_name)?;
            if inherited.size == 0 {
                return Err(None);
            }
            layout.fields = inherited.fields;
            layout.order = inherited.order;
            layout.inherited_count = layout.order.len();
            layout.size = inherited.size;
            layout.alignment = inherited.alignment;
            layout.parent = Some(parent_name.clone());
            for (member, functions) in inherited.methods {
                if matches!(member.as_str(), "__constructor" | "operator=")
                    || member.starts_with('~')
                {
                    continue;
                }
                layout.methods.insert(member, functions);
            }
        }
        for mut d in cl.fields.clone() {
            super::templates::instantiate_decl(&mut d, &bindings);
            let t = self.declared(&d.ty)?;
            let t = if d.dims.is_empty() {
                t
            } else {
                Ty::Array(Box::new(t), self.dimensions(&d)?)
            };
            if matches!(t, Ty::Void) {
                return Err(None);
            }
            let init = if d.list {
                vec![cpp::Expr { span: d.span, kind: cpp::ExprKind::Init(d.init) }]
            } else {
                d.init
            };
            let (width, alignment, dims) = match &t {
                Ty::Array(inner, dims) => {
                    let (width, alignment) = self.storage_shape(inner, layout.place)?;
                    (width, alignment, dims.as_slice())
                }
                _ => {
                    let (width, alignment) = self.storage_shape(&t, layout.place)?;
                    (width, alignment, &[][..])
                }
            };
            for name in d.names {
                layout.defaults.insert(name.clone(), init.clone());
                layout.add_field(name, t.clone(), width, alignment, dims)?;
            }
        }
        layout.finish();
        // A method signature may mention a type that embeds this class.
        // Its fields need the complete byte layout, not the provisional entry.
        self.layouts.insert(n.into(), layout.clone());
        let mut methods = cl.methods.clone();
        let mut aggregate = None;
        if cl.inherit_constructors {
            let parent = layout.parent.as_ref().ok_or(None)?;
            let inherited = &self.layouts[parent];
            let aggregate = inherited.aggregate.clone();
            for f in inherited.methods["__constructor"].clone() {
                if aggregate.as_deref() == Some(f.name.as_str()) {
                    continue;
                }
                if f.params.len() == 1
                    && self.declared(&f.params[0].ty)?.value() == Ty::Object(parent.clone())
                {
                    continue;
                }
                if methods.iter().any(|m| {
                    m.name == base
                        && m.params
                            .iter()
                            .map(|p| &p.ty.name)
                            .eq(f.params.iter().map(|p| &p.ty.name))
                }) {
                    continue;
                }
                let args = f
                    .params
                    .iter()
                    .map(|p| cpp::Expr {
                        span: f.span,
                        kind: cpp::ExprKind::Var(p.names[0].clone()),
                    })
                    .collect();
                methods.push(cpp::Function {
                    usings: f.usings,
                    variadic: false,
                    is_static: false,
                    generics: f.generics,
                    defaults: f.defaults,
                    name: base.into(),
                    params: f.params,
                    result: cpp::Type::new("void"),
                    span: f.span,
                    body: cpp::Stmt {
                        span: f.span,
                        kind: cpp::StmtKind::Block(vec![cpp::Stmt {
                            span: f.span,
                            kind: cpp::StmtKind::Initialize(
                                self.bound_type(&Ty::Object(parent.clone())),
                                args,
                            ),
                        }]),
                    },
                });
            }
        }
        let sp = cl.span;
        if !methods.iter().any(|f| f.name == base) {
            aggregate = Some(methods.len());
            let mut params = vec![];
            let mut body = vec![];
            for (i, name) in layout.own_fields().iter().enumerate() {
                let (_, ty) = &layout.fields[name];
                let param = format!("__field{i}");
                let ty = match ty {
                    Ty::Ref(inner, kind) => {
                        cpp::Type::new(self.bound_type(inner)).with_reference(*kind)
                    }
                    ty if matches!(ty.unqualified(), Ty::Object(_)) => {
                        cpp::Type::new(format!("{} const", self.bound_type(ty.unqualified())))
                            .with_reference(cpp::ReferenceKind::Lvalue)
                    }
                    ty => cpp::Type::new(self.bound_type(ty)),
                };
                params.push(cpp::Decl {
                    names: vec![param.clone()],
                    ty,
                    init: vec![],
                    dims: vec![],
                    list: false,
                    span: sp,
                });
                body.push(cpp::Stmt {
                    span: sp,
                    kind: cpp::StmtKind::Initialize(
                        name.clone(),
                        vec![cpp::Expr { span: sp, kind: cpp::ExprKind::Var(param) }],
                    ),
                });
            }
            methods.push(cpp::Function {
                usings: cl.usings.clone(),
                variadic: false,
                is_static: false,
                generics: vec![],
                defaults: vec![],
                name: base.into(),
                params,
                result: cpp::Type::new("void"),
                body: cpp::Stmt {
                    span: sp,
                    kind: cpp::StmtKind::Block(body),
                },
                span: sp,
            });
        }
        let class_type = self.bound_type(&Ty::Object(n.into()));
        let parameter = cpp::Decl {
            names: vec!["__other".into()],
            ty: cpp::Type::new(format!("{class_type} const"))
                .with_reference(cpp::ReferenceKind::Lvalue),
            init: vec![],
            dims: vec![],
            list: false,
            span: sp,
        };
        if !methods.iter().any(|f| {
            f.name == base
                && f.params.len() == 1
                && f.params[0].ty.reference.is_some()
                && [primary, base].contains(&split(f.params[0].ty.unqualified_name()).0)
        }) {
            methods.push(cpp::Function {
                usings: cl.usings.clone(),
                variadic: false,
                is_static: false,
                generics: vec![],
                defaults: vec![],
                name: base.into(),
                params: vec![parameter.clone()],
                result: cpp::Type::new("void"),
                body: cpp::Stmt {
                    span: sp,
                    kind: cpp::StmtKind::Defaulted,
                },
                span: sp,
            });
        }
        if !methods.iter().any(|f| {
            f.name == "operator="
                && f.params.len() == 1
                && [primary, base].contains(&split(f.params[0].ty.unqualified_name()).0)
        }) {
            methods.push(cpp::Function {
                usings: cl.usings.clone(),
                variadic: false,
                is_static: false,
                generics: vec![],
                defaults: vec![],
                name: "operator=".into(),
                params: vec![parameter],
                result: cpp::Type::new(class_type).with_reference(cpp::ReferenceKind::Lvalue),
                body: cpp::Stmt {
                    span: sp,
                    kind: cpp::StmtKind::Defaulted,
                },
                span: sp,
            });
        }
        let unassignable = layout
            .own_fields()
            .iter()
            .any(|name| unassignable_member(&layout.fields[name].1));
        for member in methods
            .iter()
            .map(|f| f.name.as_str())
            .collect::<std::collections::HashSet<_>>()
        {
            layout.methods.remove(member);
        }
        for (i, mut f) in methods.into_iter().enumerate() {
            let constructor = f.name == base;
            if unassignable
                && f.name == "operator="
                && matches!(f.body.kind, cpp::StmtKind::Defaulted)
            {
                f.body.kind = cpp::StmtKind::Deleted;
            }
            super::templates::instantiate(&mut f, &bindings);
            self.canonical_signature(&mut f)?;
            let member = if constructor {
                "__constructor".into()
            } else {
                f.name.clone()
            };
            let index = layout.methods.get(&member).map_or(0, Vec::len);
            f.name = format!("{n}::{member}#{index}");
            if aggregate == Some(i) {
                layout.aggregate = Some(f.name.clone());
            }
            layout.methods.entry(member).or_default().push(f);
        }
        self.layouts.insert(n.into(), layout.clone());
        Ok(layout)
    }
}

fn unassignable_member(ty: &Ty) -> bool {
    ty.is_const()
        || matches!(ty, Ty::Ref(..))
        || matches!(ty, Ty::Array(inner, _) if unassignable_member(inner))
}
