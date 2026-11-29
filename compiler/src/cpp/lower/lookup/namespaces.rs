use super::*;

impl Lowerer {
    pub(in crate::cpp::lower) fn known_class(&self, name: &str) -> bool {
        if let Some(ty) = self.bound_types.get(name) {
            return matches!(ty, Ty::Object(_));
        }
        if !self.name_visible(name) {
            return false;
        }
        if self.classes.contains_key(name) {
            return true;
        }
        let (primary, _) = split(name);
        if !qualified_scope(name).is_some_and(|scope| scope.contains('<')) {
            return self.classes.contains_key(primary);
        }
        self.classes
            .values()
            .filter(|class| split(&class.name).0 == primary)
            .any(|class| {
                let mut bindings = HashMap::new();
                deduce(&class.name, name, &class.generics, &mut bindings).is_ok()
                    && class
                        .generics
                        .iter()
                        .all(|generic| bindings.contains_key(generic))
                    && crate::cpp::templates::substitute(&class.name, &bindings) == name
            })
    }

    pub(in crate::cpp::lower) fn has_name(&self, name: &str) -> bool {
        if self.bound_types.contains_key(name) {
            return true;
        }
        if !self.name_visible(name) {
            return false;
        }
        let base = split(name).0;
        self.globals.contains_key(name)
            || self.functions.contains_key(name)
            || self.overloads.contains_key(name)
            || self.templates.contains_key(base)
            || self.known_class(name)
            || self.layouts.contains_key(name)
    }

    pub(super) fn known_scope(&self, scope: &str) -> bool {
        if !self.name_visible(scope) {
            return false;
        }
        if self.namespace_usings.contains_key(scope)
            || self.known_class(scope)
            || self.layouts.contains_key(scope)
        {
            return true;
        }
        let prefix = format!("{scope}::");
        self.functions
            .keys()
            .chain(self.overloads.keys())
            .chain(self.templates.keys())
            .chain(self.classes.keys())
            .chain(self.globals.keys())
            .any(|name| name.starts_with(&prefix))
    }

    pub(super) fn qualified_candidates(
        &mut self,
        name: &str,
        visited: &mut Vec<String>,
    ) -> Lower<Vec<String>> {
        let name = name.trim_start_matches("::");
        if visited.iter().any(|seen| seen == name) {
            return Ok(vec![]);
        }
        visited.push(name.into());
        let canonical = self.canonical_name(name)?;
        // A class member is a candidate in its real class scope, without
        // claiming that the complete member name denotes another class.
        let direct = self.has_name(&canonical)
            || self.known_scope(&canonical)
            || qualified_scope(name).is_some_and(|scope| self.known_class(scope));
        let mut names = if direct { vec![canonical] } else { vec![] };
        if let Some(scope) = qualified_scope(name) {
            let member = &name[scope.len() + 2..];
            let base = split(member).0;
            let mut candidates = vec![];
            for (span, import) in self.namespace_usings.get(scope).into_iter().flatten() {
                if self.definition_span.is_none_or(|definition| {
                    (span.line, span.column) > (definition.line, definition.column)
                }) {
                    continue;
                }
                match import {
                    cpp::Using::Declaration(target) if target.rsplit("::").next() == Some(base) => {
                        candidates.push(format!("{target}{}", &member[base.len()..]));
                    }
                    cpp::Using::Namespace(namespace) if !direct => {
                        candidates
                            .push(format!("{}::{member}", namespace.trim_start_matches("::")));
                    }
                    _ => {}
                }
            }
            if !self.known_scope(scope) {
                for resolved_scope in self.qualified_candidates(scope, visited)? {
                    if self.known_scope(&resolved_scope) {
                        candidates.push(format!("{resolved_scope}::{member}"));
                    }
                }
            }
            for candidate in candidates {
                for candidate in self.qualified_candidates(&candidate, visited)? {
                    if !names.contains(&candidate) {
                        names.push(candidate);
                    }
                }
            }
        }
        Ok(names)
    }

    pub(super) fn imported_names(
        &mut self,
        name: &str,
        imports: &[cpp::Using],
    ) -> Lower<Vec<String>> {
        let mut names = vec![];
        for import in imports {
            let candidate = match import {
                cpp::Using::Namespace(namespace) => {
                    format!("{}::{name}", namespace.trim_start_matches("::"))
                }
                cpp::Using::Declaration(target) => {
                    let head = qualification_head(name).map_or(name, |index| &name[..index]);
                    let base = split(head).0;
                    if target.rsplit("::").next() != Some(base) {
                        continue;
                    }
                    format!("{target}{}", &name[base.len()..])
                }
            };
            for candidate in self.qualified_candidates(&candidate, &mut vec![])? {
                if !names.contains(&candidate) {
                    names.push(candidate);
                }
            }
        }
        Ok(names)
    }

    pub(super) fn scope_imports(&self, namespace: &str) -> Vec<cpp::Using> {
        self.namespace_usings
            .get(namespace)
            .into_iter()
            .flatten()
            .filter(|(span, _)| {
                self.definition_span.is_some_and(|definition| {
                    (span.line, span.column) <= (definition.line, definition.column)
                })
            })
            .map(|(_, import)| import.clone())
            .collect()
    }

    pub(super) fn inject_namespace(
        &self,
        origin: &str,
        target: &str,
        injections: &mut HashMap<String, Vec<String>>,
        visited: &mut Vec<String>,
    ) {
        let target = target.trim_start_matches("::");
        if visited.iter().any(|seen| seen == target) {
            return;
        }
        visited.push(target.into());
        let mut common = origin;
        while !common.is_empty() && common != target && !target.starts_with(&format!("{common}::"))
        {
            common = qualified_scope(common).unwrap_or("");
        }
        let targets = injections.entry(common.into()).or_default();
        if !targets.iter().any(|existing| existing == target) {
            targets.push(target.into());
        }
        for import in self.scope_imports(target) {
            if let cpp::Using::Namespace(namespace) = import {
                self.inject_namespace(origin, &namespace, injections, visited);
            }
        }
    }
}
