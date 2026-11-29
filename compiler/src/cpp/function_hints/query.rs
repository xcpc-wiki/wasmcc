use super::*;
use declarations::{Callable, template_parts};

#[derive(Default)]
pub(super) struct Scope {
    values: HashMap<String, Option<String>>,
    imports: Vec<parser::Using>,
}

pub(super) struct Query<'a> {
    pub source: &'a str,
    pub program: &'a parser::Program,
    pub metadata: &'a parser::SymbolMetadata,
    pub tokens: &'a [token::Token],
    pub selected: usize,
    pub completing: bool,
    pub completion_prefix: &'a str,
    pub answer: Option<Vec<Callable>>,
    pub member: bool,
    pub scopes: Vec<Scope>,
    pub namespace: String,
    pub member_counts: HashMap<(usize, usize, String), usize>,
    prepared: &'a Prepared,
    pub(super) known_types: Option<&'a super::super::type_queries::TypeQueries>,
}

impl<'a> Query<'a> {
    pub fn new(prepared: &'a Prepared, selected: usize, completing: bool) -> Self {
        Self {
            source: &prepared.unit.text,
            program: &prepared.program,
            metadata: &prepared.metadata,
            tokens: &prepared.unit.tokens,
            selected,
            completing,
            completion_prefix: "",
            answer: None,
            member: false,
            scopes: Vec::new(),
            namespace: String::new(),
            member_counts: HashMap::new(),
            prepared,
            known_types: None,
        }
    }

    pub fn types(&self) -> &super::super::type_queries::TypeQueries {
        self.known_types.unwrap_or_else(|| self.prepared.types())
    }

    pub fn rendered(&self, mut callable: Callable) -> Callable {
        if callable.automatic() {
            if let Some(result) = callable
                .span
                .and_then(|span| self.types().function_return(span))
            {
                callable.deduce(result);
            }
        }
        callable
    }

    pub fn function(
        &self,
        function: &parser::Function,
        owner: Option<&str>,
        bindings: &HashMap<String, String>,
    ) -> Callable {
        let mut callable = self.rendered(declarations::source_function(
            function, owner, bindings, self,
        ));
        if callable.automatic() && matches!(function.body.kind, parser::StmtKind::Empty) {
            if let Some(result) = self.definition_return(function, owner) {
                callable.deduce(result);
            }
        }
        callable
    }

    pub fn call_type(&self, expression: &Expr) -> Option<&str> {
        let ExprKind::Call(callee, _) = &expression.kind else {
            return None;
        };
        let span = match &callee.kind {
            ExprKind::Var(_) => callee.span,
            ExprKind::Member(_, name) => {
                let spans = self.metadata.member_spans.get(&(
                    callee.span.line,
                    callee.span.column,
                    template_parts(name).0.into(),
                ))?;
                if spans.len() != 1 {
                    return None;
                }
                spans[0]
            }
            _ => return self.types().call_result(expression.span),
        };
        self.types().call_name_result(span)
    }

    fn global_binding(&self, name: &str) -> Option<&Option<String>> {
        let value = self.scopes.first()?.values.get(name)?;
        if self
            .program
            .globals
            .iter()
            .find(|decl| decl.names.iter().any(|candidate| candidate == name))
            .is_some_and(|decl| {
                (decl.span.line, decl.span.column)
                    > (
                        self.tokens[self.selected].span.line,
                        self.tokens[self.selected].span.column,
                    )
            })
        {
            return None;
        }
        Some(value)
    }

    pub fn binding(&self, name: &str) -> Option<&Option<String>> {
        self.scopes
            .iter()
            .enumerate()
            .rev()
            .find_map(|(index, scope)| {
                if index == 0 {
                    self.global_binding(name)
                } else {
                    scope.values.get(name)
                }
            })
    }

    fn blocked(&self, name: &str) -> bool {
        if let Some(global) = name.strip_prefix("::") {
            let root = global.split("::").next().unwrap_or(global);
            return self.global_binding(global).is_some() || self.global_binding(root).is_some();
        }
        let root = name.split("::").next().unwrap_or(name);
        self.binding(name).is_some()
            || self.binding(root).is_some()
            || (!self.namespace.is_empty()
                && self
                    .binding(&format!("{}::{name}", self.namespace))
                    .is_some())
            || self.program.classes.iter().any(|class| class.name == root)
    }

    fn targets(&self, name: &str) -> Vec<String> {
        let explicit = name.starts_with("::") || name.contains("::");
        let name = name.trim_start_matches("::");
        let mut targets = Vec::new();
        let mut direct_import = false;
        if explicit {
            targets.push(name.to_string());
        }
        for scope in self.scopes.iter().rev().filter(|_| !explicit) {
            let direct: Vec<_> = scope
                .imports
                .iter()
                .filter_map(|using| match using {
                    parser::Using::Declaration(target)
                        if target.rsplit("::").next() == Some(name) =>
                    {
                        Some(target.clone())
                    }
                    _ => None,
                })
                .collect();
            if !direct.is_empty() {
                targets.extend(direct);
                direct_import = true;
                break;
            }
            for using in &scope.imports {
                if let parser::Using::Namespace(namespace) = using {
                    targets.push(format!("{namespace}::{name}"));
                }
            }
        }
        if !explicit && !direct_import {
            if !self.namespace.is_empty() {
                targets.push(format!("{}::{name}", self.namespace));
            }
            targets.push(name.into());
        }
        let at = self.tokens[self.selected].span;
        let mut index = 0;
        while index < targets.len() {
            let target = &targets[index];
            let mut imported = Vec::new();
            if let Some((namespace, leaf)) = target.rsplit_once("::") {
                for (_, using) in self
                    .program
                    .namespace_usings
                    .get(namespace)
                    .into_iter()
                    .flatten()
                    .filter(|(span, _)| (span.line, span.column) <= (at.line, at.column))
                {
                    match using {
                        parser::Using::Declaration(path)
                            if path.rsplit("::").next() == Some(leaf) =>
                        {
                            imported.push(path.trim_start_matches("::").to_string())
                        }
                        parser::Using::Namespace(path) => imported.push(format!("{path}::{leaf}")),
                        _ => {}
                    }
                }
            }
            for target in imported {
                if !targets.contains(&target) {
                    targets.push(target);
                }
            }
            index += 1;
        }
        targets
    }

    pub fn named(&self, name: &str) -> Vec<Callable> {
        let member = declarations::unqualified(name);
        if member.len() < name.len() {
            let owner = &name[..name.len() - member.len() - 2];
            if let Some(ty) = self.class_type(owner) {
                return self.members(&ty, Some(member));
            }
        }
        let (base, args) = template_parts(name);
        if self.blocked(base) {
            return Vec::new();
        }
        let targets = self.targets(base);
        let mut result: Vec<_> = self
            .program
            .functions
            .iter()
            .filter(|function| {
                targets
                    .iter()
                    .any(|target| template_parts(&function.name).0 == target)
            })
            .map(|function| {
                let bindings = function
                    .generics
                    .iter()
                    .cloned()
                    .zip(args.iter().cloned())
                    .collect();
                self.function(function, None, &bindings)
            })
            .collect();
        // Every visible callable, including native prototypes, is declared in
        // this translation unit. Runtime metadata never supplies ambient names.
        result.sort_by(|a, b| a.signature.label.cmp(&b.signature.label));
        result.dedup_by(|a, b| a.signature.label == b.signature.label);
        result
    }

    pub fn ordinary(&self, prefix: &str, qualifier: &str) -> Vec<Callable> {
        if !qualifier.is_empty() && self.blocked(qualifier.trim_end_matches("::")) {
            return Vec::new();
        }
        let mut names: Vec<&str> = self
            .program
            .functions
            .iter()
            .map(|function| function.name.rsplit("::").next().unwrap_or(&function.name))
            .collect();
        names.sort_unstable();
        names.dedup();
        let mut result = Vec::new();
        for name in names {
            if declarations::public(name) && name.starts_with(prefix) {
                if qualifier.is_empty() {
                    result.extend(self.named(name));
                } else {
                    result.extend(self.named(&format!("{qualifier}{name}")));
                }
            }
        }
        result
    }

    pub fn members(&self, ty: &str, name: Option<&str>) -> Vec<Callable> {
        declarations::members(ty, name, self.completion_prefix, self)
    }

    fn class_type(&self, name: &str) -> Option<String> {
        let (base, _) = template_parts(name);
        let root = base
            .trim_start_matches("::")
            .split("::")
            .next()
            .unwrap_or(base);
        let shadowed = if name.starts_with("::") {
            self.global_binding(root)
        } else {
            self.binding(root)
        };
        if shadowed.is_some() {
            return None;
        }
        self.targets(base)
            .into_iter()
            .find(|target| {
                self.program
                    .classes
                    .iter()
                    .any(|class| class.name == *target)
            })
            .map(|base| format!("{base}{}", &name[template_parts(name).0.len()..]))
    }

    fn class(&self, name: &str) -> Option<&parser::Class> {
        self.program.classes.iter().find(|class| class.name == name)
    }

    pub fn infer(&self, mut expr: &Expr) -> Option<String> {
        enum Step<'a> {
            AddressOf,
            Dereference,
            Index,
            Field(&'a str),
            MethodCall(&'a str),
            ConditionalElse(&'a Expr),
            ConditionalCheck(String),
        }

        // Follow only the operands the fallback rules need. Each step resumes
        // inference after its operand has a type, without recursing through the AST.
        let mut pending = Vec::new();
        'infer: loop {
            let mut ty = match &expr.kind {
                ExprKind::Literal(_, ty) if ty == "string" => "const char*".into(),
                ExprKind::Literal(_, ty) => ty.clone(),
                ExprKind::Var(name) => self.variable_type(name)?,
                ExprKind::Construct(ty, _) => self.class_type(ty).unwrap_or_else(|| ty.clone()),
                ExprKind::Cast(_, ty, _) => ty.name.clone(),
                ExprKind::Unary(op, value) => {
                    match op.as_str() {
                        "&" => pending.push(Step::AddressOf),
                        "*" => pending.push(Step::Dereference),
                        _ => {}
                    }
                    expr = value;
                    continue;
                }
                ExprKind::Index(value, operand) => {
                    if let Some(result) = self.types().index_result(expr.span, operand.span) {
                        result?.trim_end_matches('&').into()
                    } else {
                        pending.push(Step::Index);
                        expr = value;
                        continue;
                    }
                }
                ExprKind::Member(receiver, name) => {
                    pending.push(Step::Field(name));
                    expr = receiver;
                    continue;
                }
                ExprKind::Call(callee, _) => {
                    if let Some(ty) = self.call_type(expr) {
                        ty.trim_end_matches('&').into()
                    } else {
                        match &callee.kind {
                            ExprKind::Var(name) => self
                                .class_type(name)
                                .or_else(|| Self::common_result(self.named(name)))?,
                            ExprKind::Member(receiver, name) => {
                                pending.push(Step::MethodCall(name));
                                expr = receiver;
                                continue;
                            }
                            _ => return None,
                        }
                    }
                }
                ExprKind::Conditional(_, yes, no) => {
                    pending.push(Step::ConditionalElse(no));
                    expr = yes;
                    continue;
                }
                _ => return None,
            };

            while let Some(step) = pending.pop() {
                match step {
                    Step::AddressOf => ty.push('*'),
                    Step::Dereference => {
                        ty = ty.trim_end().strip_suffix('*')?.trim().into();
                    }
                    Step::Index => ty = self.element_type(&ty)?,
                    Step::Field(name) => {
                        let (base, args) = template_parts(&ty);
                        let class = self.class(base)?;
                        let field = class
                            .fields
                            .iter()
                            .find(|field| field.names.iter().any(|candidate| candidate == name))?;
                        let bindings = class.generics.iter().cloned().zip(args).collect();
                        ty = super::super::templates::substitute(&field.ty.name, &bindings);
                    }
                    Step::MethodCall(name) => {
                        ty = Self::common_result(self.members(&ty, Some(name)))?;
                    }
                    Step::ConditionalElse(no) => {
                        pending.push(Step::ConditionalCheck(ty));
                        expr = no;
                        continue 'infer;
                    }
                    Step::ConditionalCheck(yes) => {
                        if ty != yes {
                            return None;
                        }
                    }
                }
            }
            return Some(ty);
        }
    }

    fn variable_type(&self, name: &str) -> Option<String> {
        if let Some(global) = name.strip_prefix("::") {
            return self.global_binding(global).cloned().flatten();
        }
        if let Some(binding) = self.binding(name) {
            return binding.clone();
        }
        if !self.namespace.is_empty() {
            if let Some(binding) = self.binding(&format!("{}::{name}", self.namespace)) {
                return binding.clone();
            }
        }
        if self.blocked(name) {
            return None;
        }
        self.targets(name)
            .iter()
            .find_map(|target| self.binding(target).cloned().flatten())
    }

    fn common_result(functions: Vec<Callable>) -> Option<String> {
        let mut functions = functions.into_iter();
        let result = functions.next()?.result;
        (result != "auto" && functions.all(|function| function.result == result)).then_some(result)
    }

    pub fn element_type(&self, ty: &str) -> Option<String> {
        if let Some(element) = ty.trim_end().strip_suffix('*') {
            return Some(element.trim().into());
        }
        let ty = ty.trim_start_matches("const ").trim_start_matches("::");
        let (base, args) = template_parts(ty);
        let class = self.class(base)?;
        // Without a concrete layout, a specialization may supply a different
        // overload set. Do not use the primary template in its place.
        if !class.generics.is_empty()
            && self.program.classes.iter().any(|class| {
                class
                    .name
                    .split_once('<')
                    .is_some_and(|(name, _)| name == base)
            })
        {
            return None;
        }
        let mut bindings = HashMap::new();
        let mut args = args.into_iter();
        for (index, generic) in class.generics.iter().enumerate() {
            let value = if let Some(value) = args.next() {
                value
            } else {
                super::super::templates::substitute(class.defaults.get(index)?.as_ref()?, &bindings)
            };
            bindings.insert(generic.clone(), value);
        }
        let mut result = None;
        for function in class.methods.iter().filter(|function| {
            function.name.rsplit("::").next() == Some("operator[]")
                && (!function.params.is_empty() || function.variadic)
                && function.params.iter().skip(1).all(|param| param.init.len() == 1)
        }) {
            if !function.generics.is_empty()
                || matches!(function.body.kind, parser::StmtKind::Deleted)
            {
                return None;
            }
            let mut candidate = super::super::templates::substitute(&function.result.name, &bindings);
            candidate.truncate(candidate.trim_end_matches('&').len());
            if candidate.trim_end_matches('*') == "auto" {
                return None;
            }
            match &result {
                None => result = Some(candidate),
                Some(result) if *result == candidate => {}
                Some(_) => return None,
            }
        }
        result
    }

    pub fn push(&mut self) {
        self.scopes.push(Scope::default());
    }
    pub fn pop(&mut self) {
        self.scopes.pop();
    }
    pub fn using(&mut self, using: &parser::Using) {
        self.scopes.last_mut().unwrap().imports.push(using.clone());
    }
    pub fn set_imports(&mut self, imports: &[parser::Using]) {
        self.scopes.last_mut().unwrap().imports = imports.to_vec();
    }
    pub fn bind(&mut self, name: &str, ty: Option<String>) {
        self.scopes
            .last_mut()
            .unwrap()
            .values
            .insert(name.into(), ty);
    }
}
