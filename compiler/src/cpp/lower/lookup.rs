use super::*;

mod namespaces;

impl Lowerer {
    pub(super) fn name_visible(&self, name: &str) -> bool {
        let Some(context) = self.definition_span else {
            return true;
        };
        self.declaration_spans
            .get(name)
            .or_else(|| self.declaration_spans.get(split(name).0))
            .is_none_or(|declaration| {
                (declaration.line, declaration.column) <= (context.line, context.column)
            })
    }
    pub(super) fn function_visible(&self, function: &cpp::Function) -> bool {
        if self.definition_sources.get(&function.name) == Some(&false) {
            return true;
        }
        let declaration = self
            .function_declarations
            .get(&(function.span.line, function.span.column))
            .copied()
            .unwrap_or(function.span);
        self.definition_span.is_none_or(|context| {
            (declaration.line, declaration.column) <= (context.line, context.column)
        })
    }

    pub(super) fn source_span(
        &self,
        function: &cpp::Function,
        owner: Option<&str>,
    ) -> Option<Span> {
        let name = owner.unwrap_or(&function.name);
        self.definition_sources
            .get(name)
            .or_else(|| self.definition_sources.get(split(name).0))
            .copied()
            .unwrap_or(self.definition_span.is_some())
            .then_some(function.span)
    }

    fn canonical_name(&mut self, name: &str) -> Lower<String> {
        let name = name.strip_prefix("::").unwrap_or(name);
        Ok(name.into())
    }

    /// Resolve the qualifier before its member; never retry a failed qualified
    /// lookup against a global basename or a different enclosing namespace.
    pub(super) fn lexical_names(&mut self, name: &str) -> Lower<Vec<String>> {
        if name.starts_with("::") {
            return self.qualified_candidates(name, &mut vec![]);
        }
        if let Some(index) = qualification_head(name) {
            let head = &name[..index];
            let tail = &name[index + 2..];
            let mut namespace = self.namespace.clone();
            loop {
                let scope = if namespace.is_empty() {
                    head.into()
                } else {
                    format!("{namespace}::{head}")
                };
                let scope = self.canonical_name(&scope)?;
                if self.known_scope(&scope) {
                    let candidate = format!("{scope}::{tail}");
                    let names = self.qualified_candidates(&candidate, &mut vec![])?;
                    return if names.is_empty() {
                        Ok(vec![self.canonical_name(&candidate)?])
                    } else {
                        Ok(names)
                    };
                }
                if namespace.is_empty() {
                    break;
                }
                namespace = qualified_scope(&namespace).unwrap_or("").into();
            }
            for index in (0..self.usings.len()).rev() {
                let imports = self.usings[index].clone();
                let names = self.imported_names(name, &imports)?;
                if !names.is_empty() {
                    return Ok(names);
                }
            }
            return Ok(vec![]);
        }
        let mut namespaces = vec![self.namespace.clone()];
        while !namespaces.last().unwrap().is_empty() {
            namespaces.push(
                qualified_scope(namespaces.last().unwrap())
                    .unwrap_or("")
                    .into(),
            );
        }
        let mut origin = self.namespace.as_str();
        while self.known_class(origin) || self.layouts.contains_key(origin) {
            origin = qualified_scope(origin).unwrap_or("");
        }
        let origin = origin.to_string();
        let mut injections = HashMap::new();
        let mut inherited = vec![];
        for namespace in &namespaces {
            for import in self.scope_imports(namespace) {
                if let cpp::Using::Namespace(target) = &import {
                    self.inject_namespace(namespace, target, &mut injections, &mut vec![]);
                }
                inherited.push(import);
            }
        }
        // Lambda/class definition snapshots may additionally contain imports
        // from a source block, rather than from any enclosing namespace.
        let extra = self
            .usings
            .first()
            .into_iter()
            .flatten()
            .filter(|import| !inherited.iter().any(|known| same_using(import, known)))
            .cloned()
            .collect::<Vec<_>>();
        for import in &extra {
            if let cpp::Using::Namespace(target) = import {
                self.inject_namespace(&origin, target, &mut injections, &mut vec![]);
            }
        }
        for index in (0..self.usings.len()).rev() {
            if self
                .vars
                .get(index)
                .is_some_and(|scope| scope.contains_key(name))
            {
                return Ok(vec![name.into()]);
            }
            if index != 0 {
                let declarations = self.usings[index]
                    .iter()
                    .filter(|import| matches!(import, cpp::Using::Declaration(_)))
                    .cloned()
                    .collect::<Vec<_>>();
                let names = self.imported_names(name, &declarations)?;
                if !names.is_empty() {
                    return Ok(names);
                }
                for import in &self.usings[index] {
                    if let cpp::Using::Namespace(target) = import {
                        self.inject_namespace(&origin, target, &mut injections, &mut vec![]);
                    }
                }
            }
        }
        let declarations = extra
            .into_iter()
            .filter(|import| matches!(import, cpp::Using::Declaration(_)))
            .collect::<Vec<_>>();
        let names = self.imported_names(name, &declarations)?;
        if !names.is_empty() {
            return Ok(names);
        }
        for namespace in namespaces {
            let candidate = if namespace.is_empty() {
                name.into()
            } else {
                format!("{namespace}::{name}")
            };
            let canonical = self.canonical_name(&candidate)?;
            let mut names = if self.has_name(&canonical) {
                vec![canonical]
            } else {
                vec![]
            };
            let declarations = self
                .scope_imports(&namespace)
                .into_iter()
                .filter(|import| matches!(import, cpp::Using::Declaration(_)))
                .collect::<Vec<_>>();
            for imported in self.imported_names(name, &declarations)? {
                if !names.contains(&imported) {
                    names.push(imported);
                }
            }
            for target in injections.get(&namespace).into_iter().flatten() {
                for imported in
                    self.qualified_candidates(&format!("{target}::{name}"), &mut vec![])?
                {
                    if !names.contains(&imported) {
                        names.push(imported);
                    }
                }
            }
            if !names.is_empty() {
                return Ok(names);
            }
        }
        Ok(vec![])
    }

    pub(super) fn resolved_name(&mut self, name: &str) -> Lower<String> {
        let names = self.lexical_names(name)?;
        self.merge_names(name, names)
    }

    fn merge_names(&mut self, name: &str, names: Vec<String>) -> Lower<String> {
        match names.as_slice() {
            [] => self.canonical_name(name),
            [name] => Ok(name.clone()),
            _ => {
                // Using declarations/directives import overload sets, not one
                // arbitrarily selected function. Non-functions cannot merge.
                if names.iter().any(|name| {
                    !self.overloads.contains_key(name)
                        && !self.templates.contains_key(split(name).0)
                }) {
                    return self.fail(cpp_message!(AmbiguousName, name));
                }
                let key = format!("__using_set<{}>", names.join("|"));
                if !self.overloads.contains_key(&key) {
                    let overloads = names
                        .iter()
                        .flat_map(|name| self.overloads.get(name).into_iter().flatten().cloned())
                        .collect();
                    let templates = names
                        .iter()
                        .flat_map(|name| {
                            self.templates
                                .get(name)
                                .or_else(|| self.templates.get(split(name).0))
                                .into_iter()
                                .flatten()
                                .cloned()
                        })
                        .collect();
                    self.overloads.insert(key.clone(), overloads);
                    self.templates.insert(key.clone(), templates);
                }
                Ok(key)
            }
        }
    }

    pub(super) fn associated_names(&self, name: &str, args: &[(c::Expr, Ty)]) -> Vec<String> {
        let mut names = vec![];
        let mut visited = vec![];
        for (_, ty) in args {
            self.associated_type(ty, name, &mut names, &mut visited);
        }
        names
    }

    fn associated_type(
        &self,
        ty: &Ty,
        name: &str,
        names: &mut Vec<String>,
        visited: &mut Vec<String>,
    ) {
        match ty {
            Ty::Object(ty) => self.associated_class(ty, name, names, visited),
            Ty::Pointer(inner)
            | Ty::Ref(inner, _)
            | Ty::Const(inner)
            | Ty::Xvalue(inner)
            | Ty::Capture(inner)
            | Ty::CopyCapture(inner)
            | Ty::Array(inner, _) => {
                self.associated_type(inner, name, names, visited);
            }
            Ty::Function(parameters, result) | Ty::Closure(parameters, result) => {
                if matches!(ty, Ty::Closure(_, _)) {
                    let candidate = format!("std::{name}");
                    if !names.contains(&candidate) {
                        names.push(candidate);
                    }
                }
                for parameter in parameters {
                    self.associated_type(parameter, name, names, visited);
                }
                self.associated_type(result, name, names, visited);
            }
            _ => {}
        }
    }

    fn associated_class(
        &self,
        ty: &str,
        name: &str,
        names: &mut Vec<String>,
        visited: &mut Vec<String>,
    ) {
        let ty = ty.trim_end_matches(['&', '*']);
        if visited.iter().any(|seen| seen == ty) {
            return;
        }
        visited.push(ty.into());
        let (primary, arguments) = split(ty);
        if self.known_class(ty) || self.layouts.contains_key(ty) {
            let mut namespace = qualified_scope(primary);
            while namespace
                .is_some_and(|scope| self.known_class(scope) || self.layouts.contains_key(scope))
            {
                namespace = namespace.and_then(qualified_scope);
            }
            let candidate = namespace.map_or_else(
                || name.to_string(),
                |namespace| format!("{namespace}::{name}"),
            );
            if !names.contains(&candidate) {
                names.push(candidate);
            }
            if let Some(parent) = self
                .layouts
                .get(ty)
                .and_then(|layout| layout.parent.as_deref())
            {
                self.associated_class(parent, name, names, visited);
            }
        }
        for argument in arguments {
            self.associated_class(&argument, name, names, visited);
        }
    }

    pub(super) fn resolved_call_name(
        &mut self,
        name: &str,
        args: &[(c::Expr, Ty)],
    ) -> Lower<String> {
        let resolved = self.resolved_name(name)?;
        if self.scalar_runtime || self.known_class(&resolved) {
            return Ok(resolved);
        }
        let mut names = vec![];
        if self.overloads.contains_key(&resolved) || self.templates.contains_key(split(&resolved).0)
        {
            names.push(resolved.clone());
        }
        for candidate in self.associated_names(name, args) {
            let candidate = self.canonical_name(&candidate)?;
            if (self.overloads.contains_key(&candidate)
                || self.templates.contains_key(split(&candidate).0))
                && !names.contains(&candidate)
            {
                names.push(candidate);
            }
        }
        if names.is_empty() {
            Ok(resolved)
        } else {
            self.merge_names(name, names)
        }
    }
}

fn qualification_head(name: &str) -> Option<usize> {
    let mut depth = 0usize;
    let bytes = name.as_bytes();
    for (index, byte) in bytes.iter().enumerate() {
        match byte {
            b'<' => depth += 1,
            b'>' => depth = depth.saturating_sub(1),
            b':' if depth == 0 && bytes.get(index + 1) == Some(&b':') => return Some(index),
            _ => {}
        }
    }
    None
}

fn same_using(left: &cpp::Using, right: &cpp::Using) -> bool {
    match (left, right) {
        (cpp::Using::Namespace(left), cpp::Using::Namespace(right))
        | (cpp::Using::Declaration(left), cpp::Using::Declaration(right)) => left == right,
        _ => false,
    }
}
