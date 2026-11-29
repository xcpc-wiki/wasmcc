use super::*;

impl cpp::ConstantContext for Lowerer {
    fn constant_variable(&mut self, name: &str) -> Option<cpp::Constant> {
        if let Some(scope) = self.vars.iter().rposition(|vars| vars.contains_key(name)) {
            return self.storage.get(scope)?.constants.get(name).copied();
        }
        let name = self.resolved_name(name).ok()?;
        if self.name_visible(&name) {
            self.constants.get(&name).copied()
        } else {
            None
        }
    }

    fn constant_cast_type(&mut self, ty: &cpp::Type) -> Option<c::Scalar> {
        let ty = self.declared(ty).ok()?;
        match ty.unqualified() {
            Ty::Int => Some(c::Scalar::Int),
            Ty::Scalar(scalar) => Some(*scalar),
            _ => None,
        }
    }

    fn constant_sizeof(&mut self, expr: &cpp::Expr) -> Option<i32> {
        self.sizeof(expr).ok()
    }

    fn constant_typeof(&mut self, expr: &cpp::Expr) -> Option<c::Scalar> {
        let ty = self.unevaluated_type(expr).ok()?;
        ty.numeric().then(|| ty.scalar())
    }
}

fn literal_constant(expr: &cpp::Expr) -> Option<i128> {
    cpp::evaluate_constant(expr, &mut &HashMap::new())?.integer()
}

impl Lowerer {
    pub(super) fn constant(&mut self, expr: &cpp::Expr) -> Option<cpp::Constant> {
        cpp::evaluate_constant(expr, self)
    }

    pub(super) fn constant_initializer(&mut self, d: &cpp::Decl, ty: &Ty) -> Option<cpp::Constant> {
        let scalar = ty.scalar();
        if !d.dims.is_empty() || !ty.is_const() || !ty.numeric()
            || !d.ty.is_constant_candidate(scalar)
        {
            return None;
        }
        let value = match d.init.as_slice() {
            [init] => self.constant(init)?,
            [] if d.list => cpp::Constant::Integer(0, c::Scalar::Int),
            _ => return None,
        };
        value.convert(scalar)
    }

    pub(super) fn byte_size(&mut self, t: &Ty) -> Lower<i32> {
        let t = t.referent().unqualified();
        Ok(match t {
            Ty::Array(inner, dims) => {
                let bytes = dims
                    .iter()
                    .try_fold(self.byte_size(inner)? as usize, |n, size| {
                        n.checked_mul(*size)
                    })
                    .ok_or(None)?;
                i32::try_from(bytes).map_err(|_| None)?
            }
            Ty::Object(_) => self.storage_shape(t, StoragePlace::Inline)?.0,
            Ty::Void | Ty::FunctionSet(_) => return Err(None),
            _ => t.size(),
        })
    }
    pub(super) fn dimensions(&mut self, d: &cpp::Decl) -> Lower<Vec<usize>> {
        d.dims
            .iter()
            .enumerate()
            .map(|(i, x)| {
                if i == 0 && matches!(&x.kind,cpp::ExprKind::Literal(_,kind) if kind=="unsized") {
                    if d.init.is_empty() {
                        Err(None)
                    } else {
                        Ok(d.init.len())
                    }
                } else {
                    self.dimension(x)
                }
            })
            .collect()
    }
    fn dimension(&mut self, x: &cpp::Expr) -> Lower<usize> {
        let n = self.constant(x).and_then(cpp::Constant::integer).filter(|&n| n > 0).ok_or(None)?;
        usize::try_from(n).map_err(|_| None)
    }
    pub(super) fn identity_ty(&mut self, name: &str) -> Lower<Ty> {
        if let Some(ty) = self.type_identities.get(name) {
            return Ok(ty.clone());
        }
        self.ty(name)
    }

    pub(super) fn explicit_arguments(&mut self, arguments: Vec<String>) -> Lower<Vec<String>> {
        arguments
            .into_iter()
            .map(|argument| {
                if let Some(value) = cpp::expression(&argument)
                    .ok()
                    .and_then(|expression| self.constant(&expression))
                    .and_then(cpp::Constant::integer)
                {
                    Ok(value.to_string())
                } else {
                    Ok(self.ty(&argument)?.name())
                }
            })
            .collect()
    }

    pub(super) fn template_default(
        &mut self,
        function: &cpp::Function,
        default: &str,
        bindings: &HashMap<String, String>,
    ) -> Lower<String> {
        let bindings = self.bound_bindings(bindings)?;
        let value = super::templates::substitute(default, &bindings);
        let definition = self.source_span(function, None);
        let saved = (
            std::mem::replace(
                &mut self.namespace,
                qualified_scope(&function.name).unwrap_or("").into(),
            ),
            std::mem::replace(&mut self.usings, vec![function.usings.clone()]),
            std::mem::replace(&mut self.definition_span, definition),
            std::mem::replace(&mut self.vars, vec![HashMap::new()]),
        );
        let result = self.explicit_arguments(vec![value]);
        (self.namespace, self.usings, self.definition_span, self.vars) = saved;
        Ok(result?.remove(0))
    }

    // A substituted type is an identity, not a name to look up again in the
    // template's namespace. Keep that provenance in an internal spelling;
    // ordinary source spellings still obey definition-point visibility.
    pub(super) fn bound_type(&mut self, ty: &Ty) -> String {
        let ty = ty.without_xvalue();
        let name = ty.name();
        if Ty::primitive(&name).is_some() {
            return name;
        }
        self.type_identities.insert(name.clone(), ty.clone());
        if let Some(binding) = self.type_bindings.get(&name) {
            return binding.clone();
        }
        let binding = format!("__bound_type{}", self.bound_types.len());
        self.bound_types.insert(binding.clone(), ty.clone());
        self.type_bindings.insert(name, binding.clone());
        binding
    }

    pub(super) fn bound_bindings(
        &mut self,
        bindings: &HashMap<String, String>,
    ) -> Lower<HashMap<String, String>> {
        bindings
            .iter()
            .map(|(generic, value)| {
                if cpp::expression(value)
                    .ok()
                    .and_then(|expression| literal_constant(&expression))
                    .is_some()
                {
                    return Ok((generic.clone(), value.clone()));
                }
                let ty = if let Some(ty) = self.type_identities.get(value) {
                    ty.clone()
                } else {
                    self.ty(value)?
                };
                Ok((generic.clone(), self.bound_type(&ty)))
            })
            .collect()
    }

    pub(super) fn instantiate(
        &mut self,
        function: &mut cpp::Function,
        bindings: &HashMap<String, String>,
    ) -> Lower<Vec<String>> {
        let bindings = self.bound_bindings(bindings)?;
        let arguments = function
            .generics
            .iter()
            .map(|generic| {
                let binding = &bindings[generic];
                self.bound_types
                    .get(binding)
                    .map_or_else(|| binding.clone(), Ty::name)
            })
            .collect();
        super::templates::instantiate(function, &bindings);
        let definition = self.source_span(function, None);
        let saved = (
            std::mem::replace(
                &mut self.namespace,
                qualified_scope(&function.name).unwrap_or("").into(),
            ),
            std::mem::replace(&mut self.usings, vec![function.usings.clone()]),
            std::mem::replace(&mut self.definition_span, definition),
            std::mem::replace(&mut self.vars, vec![HashMap::new()]),
        );
        let result = self.canonical_signature(function);
        (self.namespace, self.usings, self.definition_span, self.vars) = saved;
        result?;
        Ok(arguments)
    }

    pub(super) fn canonical_signature(&mut self, function: &mut cpp::Function) -> Lower<()> {
        for ty in std::iter::once(&mut function.result).chain(
            function
                .params
                .iter_mut()
                .map(|parameter| &mut parameter.ty),
        ) {
            if ty
                .name
                .split(|character: char| !character.is_ascii_alphanumeric() && character != '_')
                .any(|word| function.generics.iter().any(|generic| generic == word))
            {
                continue;
            }
            let identity = self.declared(ty)?;
            match identity {
                Ty::Ref(inner, kind) => {
                    ty.reference = Some(kind);
                    ty.name = self.bound_type(&inner);
                }
                identity => {
                    ty.reference = None;
                    ty.name = self.bound_type(&identity);
                }
            }
        }
        Ok(())
    }

    pub(super) fn ty(&mut self, n: &str) -> Lower<Ty> {
        let ty = self.ty_inner(n)?;
        self.type_identities.insert(ty.name(), ty.clone());
        Ok(ty)
    }

    fn ty_inner(&mut self, n: &str) -> Lower<Ty> {
        let spelling = n;
        let n = n.strip_prefix("::").unwrap_or(n);
        if let Some(ty) = self.bound_types.get(n) {
            return Ok(ty.clone());
        }
        if let Some(ty) = Ty::primitive(n) {
            return Ok(ty);
        }
        if let Some((name, kind)) = cpp::ReferenceKind::split(n) {
            return Ok(Ty::reference(self.ty(name.trim_end())?, kind));
        }
        if let Some(name) = cpp::Type::strip_const(n) {
            return Ok(self.ty(name)?.qualified());
        }
        if split(n).0 == "__wide_integer" {
            self.implementation("__wasmcc/wide_integer")?;
        }
        if let Some(n) = spelling.strip_suffix('*') {
            return Ok(Ty::Pointer(Box::new(self.ty(n)?)));
        }
        let resolved = if n.starts_with("__fn<") || n.starts_with("__array_alias<") {
            std::borrow::Cow::Borrowed(n)
        } else {
            std::borrow::Cow::Owned(self.resolved_name(spelling)?)
        };
        let n = resolved.as_ref();
        if let Some(ty) = Ty::primitive(n) {
            return Ok(ty);
        }
        if let Some(signature) = n
            .strip_prefix("std::function<")
            .and_then(|n| n.strip_suffix('>'))
        {
            if !self.known_class("std::function") {
                return self.fail(cpp_message!(UndefinedStdFunction));
            }
            let (result, parameters) = signature.split_once('(').ok_or(None)?;
            let parameters = parameters.strip_suffix(')').ok_or(None)?;
            let spelling = format!("__signature<{parameters}>");
            let parameters = split(&spelling)
                .1
                .iter()
                .map(|n| self.ty(n).map(Ty::into_unqualified))
                .collect::<Lower<Vec<_>>>()?;
            return Ok(Ty::Closure(parameters, Box::new(self.ty(result)?)));
        }
        if split(n).0 == "__fn" {
            let types = split(n).1;
            let result = self.ty(types.first().ok_or(None)?)?;
            let params = types
                .iter()
                .skip(1)
                .map(|n| self.ty(n).map(Ty::into_unqualified))
                .collect::<Lower<Vec<_>>>()?;
            return Ok(Ty::Function(params, Box::new(result)));
        }
        if split(n).0 == "__array_alias" {
            let args = split(n).1;
            let inner = self.ty(args.first().ok_or(None)?)?;
            let dims = args
                .iter()
                .skip(1)
                .map(|x| x.parse::<usize>().map_err(|_| None))
                .collect::<Lower<Vec<_>>>()?;
            return Ok(Ty::Array(Box::new(inner), dims));
        }
        match n {
            "__int128" | "__int128_t" => self.ty("__wide_integer<1>"),
            "unsigned __int128" | "__uint128_t" => self.ty("__wide_integer<0>"),
            _ => {
                if n.starts_with("__lambda") && self.layouts.contains_key(n) {
                    return Ok(Ty::Object(n.into()));
                }
                if self.known_class(n)
                    && qualified_scope(n).is_some_and(|scope| scope.contains('<'))
                {
                    if !self.layouts.contains_key(n) {
                        self.layout(n)?;
                    }
                    return Ok(Ty::Object(n.into()));
                }
                if let Some(owner) = qualified_scope(n) {
                    let mut qualifier = Some(owner);
                    while let Some(candidate) = qualifier {
                        if self.known_class(candidate) {
                            let Ty::Object(owner_type) = self.ty(owner)?.into_unqualified() else {
                                return self.fail(cpp_message!(NotClassType, owner));
                            };
                            return self.member_type(owner_type, &n[owner.len() + 2..]);
                        }
                        qualifier = qualified_scope(candidate);
                    }
                }
                if !self.known_class(n) {
                    return self.fail(cpp_message!(UnsupportedBackendType, n));
                }
                let (base, mut args) = split(n);
                let cl = self.classes.get(base).cloned().ok_or(None)?;
                for argument in &mut args {
                    if let Some(value) = cpp::expression(argument).ok()
                        .and_then(|expression| self.constant(&expression))
                        .and_then(cpp::Constant::integer)
                    {
                        *argument = value.to_string();
                    } else {
                        *argument = self.ty(argument)?.name();
                    }
                }
                while args.len() < cl.generics.len() {
                    let bindings = cl.generics.iter().cloned().zip(args.clone()).collect();
                    let bindings = self.bound_bindings(&bindings)?;
                    let default = cl
                        .defaults
                        .get(args.len())
                        .and_then(|v| v.as_ref())
                        .ok_or(None)?;
                    let value = super::templates::substitute(default, &bindings);
                    let constant = cpp::expression(&value)
                        .ok()
                        .and_then(|x| literal_constant(&x));
                    let value = if let Some(constant) = constant {
                        constant.to_string()
                    } else {
                        let saved = (
                            std::mem::replace(
                                &mut self.namespace,
                                qualified_scope(&cl.name).unwrap_or("").into(),
                            ),
                            std::mem::replace(&mut self.usings, vec![cl.usings.clone()]),
                            std::mem::replace(&mut self.definition_span, Some(cl.span)),
                        );
                        let variables = std::mem::replace(&mut self.vars, vec![HashMap::new()]);
                        let ty = self.ty(&value);
                        (self.namespace, self.usings, self.definition_span) = saved;
                        self.vars = variables;
                        ty?.name()
                    };
                    args.push(value);
                }
                let name = if args.is_empty() {
                    base.into()
                } else {
                    format!("{base}<{}>", args.join(","))
                };
                if !self.layouts.contains_key(&name) {
                    self.layout(&name)?;
                }
                Ok(Ty::Object(name))
            }
        }
    }
    pub(super) fn declared(&mut self, t: &cpp::Type) -> Lower<Ty> {
        let ty = self.ty(&t.name)?;
        Ok(match t.reference {
            Some(kind) => Ty::reference(ty, kind),
            None => ty,
        })
    }
}

pub(super) fn qualified_scope(name: &str) -> Option<&str> {
    let bytes = name.as_bytes();
    let mut depth = 0usize;
    let mut scope = None;
    for (index, byte) in bytes.iter().enumerate() {
        match byte {
            b'<' => depth += 1,
            b'>' => depth = depth.saturating_sub(1),
            b':' if depth == 0 && bytes.get(index + 1) == Some(&b':') => scope = Some(index),
            _ => {}
        }
    }
    scope.map(|index| &name[..index])
}
pub(super) fn argument_name(parameter: &cpp::Type, actual: &Ty) -> String {
    let ty = actual.without_xvalue();
    if let Ty::Array(inner, _) = ty {
        if parameter.reference.is_none() || parameter.unqualified_name().ends_with('*') {
            return format!("{}*", inner.name());
        }
    }
    if parameter.reference.is_none() || cpp::Type::strip_const(&parameter.name).is_some() {
        ty.unqualified().name()
    } else {
        ty.name()
    }
}
pub(super) fn deduce(
    pattern: &str,
    actual: &str,
    generics: &[String],
    bindings: &mut HashMap<String, String>,
) -> std::result::Result<(), ()> {
    if generics.iter().any(|n| n == pattern) {
        if bindings.get(pattern).is_some_and(|n| n != actual) {
            return Err(());
        }
        bindings
            .entry(pattern.into())
            .or_insert_with(|| actual.into());
        return Ok(());
    }
    if let Some((pattern, kind)) = cpp::ReferenceKind::split(pattern) {
        if let Some((actual, _)) = cpp::ReferenceKind::split(actual).filter(|pair| pair.1 == kind) {
            return deduce(pattern, actual, generics, bindings);
        }
        return Ok(());
    }
    if let Some(pattern) = cpp::Type::strip_const(pattern) {
        return deduce(pattern, cpp::Type::strip_const(actual).unwrap_or(actual), generics, bindings);
    }
    if let (Some(p), Some(a)) = (pattern.strip_suffix('*'), actual.strip_suffix('*')) {
        return deduce(p, a, generics, bindings);
    }
    let (p, ps) = split(pattern);
    let (a, as_) = split(actual);
    // The actual type already includes defaults omitted in the pattern.
    // Call viability checks the full type after substituting the bindings.
    if p == a && ps.len() <= as_.len() {
        for (p, a) in ps.iter().zip(&as_) {
            deduce(p, a, generics, bindings)?;
        }
    }
    Ok(())
}

pub(super) fn storage_layout(dims: &[usize], width: i32, capacity: i32) -> Option<c::ArrayLayout> {
    if capacity < width {
        return None;
    }
    let max = (capacity / width) as usize;
    let length = dims.iter().try_fold(1, |length, &dim| {
        (dim == 0 || length <= max / dim).then(|| length * dim)
    })?;
    Some(c::ArrayLayout {
        length,
        bytes: length as i32 * width,
        alignment: width,
    })
}
