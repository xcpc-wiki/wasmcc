use super::*;
pub(crate) fn parse_runtime(tokens: Vec<Token>) -> Result<Program> {
    Parser::bare(tokens)?.program(false)
}

#[derive(Clone)]
pub(super) struct Scope {
    aliases: HashMap<String, String>,
    template_aliases: HashMap<String, (Vec<String>, Vec<Option<String>>, String)>,
    classes: HashSet<String>,
    usings: Vec<Using>,
    values: HashSet<String>,
    local_types: HashSet<String>,
    locals: HashSet<String>,
    local_imports: HashMap<String, String>,
    function_depth: usize,
    constants: HashMap<String, Constant>,
    generic: HashSet<String>,
}

impl Parser {
    pub(super) fn scope(&self) -> Box<Scope> {
        // Keep scope snapshots off the recursive parser stack.
        Box::new(Scope {
            aliases: self.aliases.clone(),
            template_aliases: self.template_aliases.clone(),
            classes: self.classes.clone(),
            usings: self.usings.clone(),
            values: self.values.clone(),
            local_types: self.local_types.clone(),
            locals: self.locals.clone(),
            local_imports: self.local_imports.clone(),
            function_depth: self.function_depth,
            constants: self.constants.clone(),
            generic: self.generic.clone(),
        })
    }
    pub(super) fn restore_scope(&mut self, scope: Box<Scope>) {
        self.aliases = scope.aliases;
        self.template_aliases = scope.template_aliases;
        self.classes = scope.classes;
        self.usings = scope.usings;
        self.values = scope.values;
        self.local_types = scope.local_types;
        self.locals = scope.locals;
        self.local_imports = scope.local_imports;
        self.function_depth = scope.function_depth;
        self.constants = scope.constants;
        self.generic = scope.generic;
    }
    fn type_key(&self, name: &str) -> Option<String> {
        let mut name = name.strip_prefix("::").unwrap_or(name);
        // A longer walk must revisit a using declaration.
        for _ in 0..=self.using_aliases.len() {
            if self.classes.contains(name)
                || self.aliases.contains_key(name)
                || self.template_aliases.contains_key(name)
                || self.generic.contains(name)
            {
                return Some(name.into());
            }
            name = self.using_aliases.get(name)?.trim_start_matches("::");
        }
        None
    }
    fn qualified_types(&self, name: &str) -> Vec<String> {
        self.qualified_types_inner(name, &mut HashSet::new())
    }
    fn qualified_types_inner(&self, name: &str, visited: &mut HashSet<String>) -> Vec<String> {
        let name = name.trim_start_matches("::");
        if let Some(key) = self.type_key(name) {
            return vec![key];
        }
        if !visited.insert(name.into()) {
            return Vec::new();
        }
        if let Some(target) = self.using_aliases.get(name) {
            return self.qualified_types_inner(target, visited);
        }
        let Some((namespace, member)) = name.rsplit_once("::") else {
            return Vec::new();
        };
        let mut candidates = Vec::new();
        if let Some(usings) = self.namespace_usings.get(namespace) {
            for using in usings {
                let target = match using {
                    Using::Namespace(target) => {
                        format!("{}::{member}", target.trim_start_matches("::"))
                    }
                    Using::Declaration(target) if target.rsplit("::").next() == Some(member) => {
                        target.clone()
                    }
                    _ => continue,
                };
                for candidate in self.qualified_types_inner(&target, visited) {
                    if !candidates.contains(&candidate) {
                        candidates.push(candidate);
                    }
                }
            }
        }
        candidates
    }
    fn qualifier_bound(&self, scope: &str, name: &str) -> bool {
        let Some((first, _)) = name.split_once("::") else {
            return false;
        };
        let root = if scope.is_empty() {
            first.into()
        } else {
            format!("{scope}::{first}")
        };
        self.namespaces.contains(&root)
            || self.type_key(&root).is_some()
            || self.values.contains(&root)
    }
    pub(super) fn type_candidates(&self, name: &str) -> Vec<String> {
        if let Some(name) = name.strip_prefix("::") {
            return self.qualified_types(name);
        }
        if let Some((first, suffix)) = name.split_once("::") {
            if self.locals.contains(first) {
                return Vec::new();
            }
            if self.local_types.contains(first) {
                return self.aliases.get(first).map_or_else(Vec::new, |target| {
                    self.qualified_types(&format!("{target}::{suffix}"))
                });
            }
        }
        if self.local_types.contains(name) {
            return self.type_key(name).into_iter().collect();
        }
        if self.locals.contains(name) {
            return Vec::new();
        }
        if let Some(target) = self.local_imports.get(name) {
            return self.qualified_types(target);
        }
        let mut scope = self.namespace.as_str();
        loop {
            let key = if scope.is_empty() {
                name.into()
            } else {
                format!("{scope}::{name}")
            };
            if self.values.contains(&key) {
                return Vec::new();
            }
            let candidates = self.qualified_types(&key);
            if !candidates.is_empty() {
                return candidates;
            }
            if self.qualifier_bound(scope, name) {
                return Vec::new();
            }
            if scope.is_empty() {
                break;
            }
            scope = scope.rsplit_once("::").map_or("", |(parent, _)| parent);
        }
        if name.contains("::") {
            return Vec::new();
        }
        let mut candidates = Vec::new();
        for using in &self.usings {
            let key = match using {
                Using::Namespace(namespace) => {
                    format!("{}::{name}", namespace.trim_start_matches("::"))
                }
                Using::Declaration(target) if target.rsplit("::").next() == Some(name) => {
                    target.clone()
                }
                _ => continue,
            };
            for key in self.qualified_types(&key) {
                if !candidates.contains(&key) {
                    candidates.push(key);
                }
            }
        }
        candidates
    }
    pub(super) fn canonical_type(&self, name: &str) -> Result<String> {
        let candidates = self.type_candidates(name);
        if candidates.len() > 1 {
            return error(self.peek().span, cpp_message!(AmbiguousType, name));
        }
        if candidates.is_empty() {
            let spelling = name.trim_start_matches("::");
            if let Some((first, _)) = spelling.split_once("::") {
                if !name.starts_with("::")
                    && (self.locals.contains(first) || self.local_types.contains(first))
                {
                    return error(
                        self.peek().span,
                        cpp_message!(UnresolvedQualifiedType, name),
                    );
                }
                let mut scope = if name.starts_with("::") {
                    ""
                } else {
                    self.namespace.as_str()
                };
                loop {
                    let root = if scope.is_empty() {
                        first.into()
                    } else {
                        format!("{scope}::{first}")
                    };
                    if self.namespaces.contains(&root) {
                        return error(
                            self.peek().span,
                            cpp_message!(UnresolvedQualifiedType, name),
                        );
                    }
                    if self.type_key(&root).is_some() || scope.is_empty() {
                        break;
                    }
                    scope = scope.rsplit_once("::").map_or("", |(parent, _)| parent);
                }
            }
        }
        Ok(candidates
            .into_iter()
            .next()
            .unwrap_or_else(|| name.trim_start_matches("::").into()))
    }
    fn known_declaration(&self, name: &str) -> bool {
        self.known_declaration_inner(name, &mut HashSet::new())
    }
    fn known_declaration_inner(&self, name: &str, visited: &mut HashSet<String>) -> bool {
        let name = name.trim_start_matches("::");
        if self.type_key(name).is_some()
            || self.declarations.contains(name)
            || self.using_aliases.contains_key(name)
        {
            return true;
        }
        if !visited.insert(name.into()) {
            return false;
        }
        let Some((namespace, member)) = name.rsplit_once("::") else {
            return false;
        };
        self.namespace_usings.get(namespace).is_some_and(|usings| {
            usings.iter().any(|using| match using {
                Using::Namespace(target) => self.known_declaration_inner(
                    &format!("{}::{member}", target.trim_start_matches("::")),
                    visited,
                ),
                Using::Declaration(target) if target.rsplit("::").next() == Some(member) => {
                    self.known_declaration_inner(target, visited)
                }
                _ => false,
            })
        })
    }
    pub(super) fn canonical_using(&self, name: &str, namespace: bool) -> Result<String> {
        let global = name.strip_prefix("::");
        let exists = |candidate: &str| {
            if namespace {
                let prefix = format!("{candidate}::");
                self.classes
                    .iter()
                    .chain(self.aliases.keys())
                    .chain(self.declarations.iter())
                    .any(|name| name.starts_with(&prefix))
                    || self.namespaces.contains(candidate)
            } else {
                self.known_declaration(candidate)
            }
        };
        let checked = |candidate: &str, spelling: &str| {
            if !namespace && self.qualified_types(candidate).len() > 1 {
                error(self.peek().span, cpp_message!(AmbiguousUsingTarget, name))
            } else {
                Ok(spelling.to_string())
            }
        };
        if let Some(global) = global {
            return if exists(global) {
                checked(global, name)
            } else {
                error(
                    self.peek().span,
                    cpp_message!(UnresolvedUsingTarget, name),
                )
            };
        }
        let mut scope = self.namespace.as_str();
        loop {
            let candidate = if scope.is_empty() {
                name.into()
            } else {
                format!("{scope}::{name}")
            };
            if exists(&candidate) {
                return checked(&candidate, &candidate);
            }
            if self.qualifier_bound(scope, name) {
                break;
            }
            if scope.is_empty() {
                break;
            }
            scope = scope.rsplit_once("::").map_or("", |(parent, _)| parent);
        }
        error(
            self.peek().span,
            cpp_message!(UnresolvedUsingTarget, name),
        )
    }
    pub(super) fn add_using(&mut self, using: Using, namespace_scope: bool) -> Result<()> {
        if let Using::Declaration(target) = &using {
            if let (Some(name), Some(imported)) = (
                target.rsplit("::").next(),
                self.qualified_types(target).into_iter().next(),
            ) {
                let existing = if namespace_scope {
                    self.qualified_types(&self.qualify(name)).into_iter().next()
                } else if self.local_types.contains(name) {
                    self.type_key(name)
                } else {
                    self.local_imports
                        .get(name)
                        .and_then(|target| self.qualified_types(target).into_iter().next())
                };
                if existing.is_some_and(|existing| existing != imported) {
                    return error(
                        self.peek().span,
                        cpp_message!(AmbiguousUsingDeclaration, name),
                    );
                }
            }
        }
        if !namespace_scope {
            if let Using::Declaration(target) = &using {
                if let Some(name) = target.rsplit("::").next() {
                    self.local_imports.insert(name.into(), target.clone());
                }
            }
        }
        if namespace_scope {
            if let Using::Declaration(target) = &using {
                if let Some(name) = target.rsplit("::").next() {
                    self.using_aliases
                        .insert(self.qualify(name), target.clone());
                }
            }
            self.namespace_usings
                .entry(self.namespace.clone())
                .or_default()
                .push(using.clone());
            let span = self.peek().span;
            self.namespace_using_spans
                .entry(self.namespace.clone())
                .or_default()
                .push((span, using.clone()));
        }
        self.usings.push(using);
        Ok(())
    }
    pub(super) fn function_body(&mut self, params: &[Decl]) -> Result<Stmt> {
        let outer = self.scope();
        self.function_depth += 1;
        for param in params {
            for name in &param.names {
                self.constants.remove(name);
                self.locals.insert(name.clone());
            }
        }
        let body = self.statement();
        self.restore_scope(outer);
        body
    }
}
