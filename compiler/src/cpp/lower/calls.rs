use super::*;

pub(super) type TemplatePattern = (Vec<cpp::Type>, Vec<String>);

fn template_accepts(pattern: &TemplatePattern, actual: &TemplatePattern, forwarding: bool) -> bool {
    if pattern.0.len() != actual.0.len() {
        return false;
    }
    let mut bindings = HashMap::new();
    for (pattern_type, actual_type) in pattern.0.iter().zip(&actual.0) {
        let adjusted_forwarding = forwarding
            && pattern_type.reference == Some(cpp::ReferenceKind::Rvalue)
            && actual_type.reference == Some(cpp::ReferenceKind::Lvalue)
            && pattern.1.contains(&pattern_type.name);
        if pattern_type.reference != actual_type.reference && !adjusted_forwarding {
            return false;
        }
        if deduce(pattern_type.parameter_name(), actual_type.parameter_name(), &pattern.1, &mut bindings).is_err() {
            return false;
        }
    }
    pattern
        .1
        .iter()
        .all(|generic| bindings.contains_key(generic))
        && pattern
            .0
            .iter()
            .zip(&actual.0)
            .all(|(pattern_type, actual_type)| {
                super::templates::substitute(pattern_type.parameter_name(), &bindings)
                    == actual_type.parameter_name()
            })
}

pub(super) fn more_specialized(candidate: &TemplatePattern, current: &TemplatePattern) -> bool {
    // When an lvalue selects both T& and a collapsed forwarding T&&, the
    // lvalue-reference pattern is more specialized than the forwarding one.
    !template_accepts(candidate, current, false) && template_accepts(current, candidate, true)
}

fn initializer_list_element(name: &str) -> Option<&str> {
    name.strip_prefix("std::initializer_list<")?.strip_suffix('>')
}

fn deduce_list(
    pattern: &str,
    elements: &[Ty],
    generics: &[String],
    bindings: &mut HashMap<String, String>,
) -> std::result::Result<(), ()> {
    // A braced argument is non-deduced unless the parameter, after removing
    // its reference and top-level const, is an initializer list.
    let pattern = cpp::Type::strip_const(pattern).unwrap_or(pattern);
    if let Some(pattern) = initializer_list_element(pattern) {
        for element in elements {
            if let Ty::Init(nested) = element {
                deduce_list(pattern, nested, generics, bindings)?;
            } else {
                deduce(pattern, &element.referent().unqualified().name(), generics, bindings)?;
            }
        }
    }
    Ok(())
}

pub(super) fn deduce_argument(
    parameter: &cpp::Type,
    actual: &Ty,
    lvalue: bool,
    generics: &[String],
    bindings: &mut HashMap<String, String>,
) -> std::result::Result<(), ()> {
    match actual {
        Ty::Init(elements) => deduce_list(&parameter.name, elements, generics, bindings),
        _ => {
            let mut name = argument_name(parameter, actual);
            if lvalue && parameter.reference == Some(cpp::ReferenceKind::Rvalue)
                && generics.contains(&parameter.name)
            {
                name.push('&');
            }
            deduce(&parameter.name, &name, generics, bindings)
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum ConversionKind {
    Exact,
    Promotion,
    DerivedToBase,
    Conversion,
    UserDefined,
    Ellipsis,
}

#[derive(Clone, Copy)]
pub(super) struct ArgumentRank {
    // The second rank breaks ties between initializer lists by their worst
    // element conversion.
    conversion: (ConversionKind, ConversionKind),
    reference: bool,
    qualification: u8,
}

impl ArgumentRank {
    fn compare(self, other: Self) -> std::cmp::Ordering {
        self.conversion.cmp(&other.conversion).then_with(|| {
            if self.reference == other.reference {
                self.qualification.cmp(&other.qualification)
            } else {
                std::cmp::Ordering::Equal
            }
        })
    }
}

pub(super) fn select_overload<T>(
    mut candidates: Vec<(Vec<ArgumentRank>, T)>,
    prefers_equal_ranks: impl Fn(&T, &T) -> bool,
) -> std::result::Result<Option<T>, ()> {
    if candidates.is_empty() {
        return Ok(None);
    }
    let preferred = |left: usize, right: usize| {
        let (left_ranks, left_candidate) = &candidates[left];
        let (right_ranks, right_candidate) = &candidates[right];
        let mut better = false;
        for (left, right) in left_ranks.iter().zip(right_ranks) {
            match left.compare(*right) {
                std::cmp::Ordering::Less => better = true,
                std::cmp::Ordering::Greater => return false,
                std::cmp::Ordering::Equal => {}
            }
        }
        better || prefers_equal_ranks(left_candidate, right_candidate)
    };
    // Find a possible winner, then require it to beat every other candidate.
    // An earlier incomparable pair may still be dominated by a later one.
    let mut best = 0;
    for index in 1..candidates.len() {
        if preferred(index, best) {
            best = index;
        }
    }
    if (0..candidates.len()).any(|index| index != best && !preferred(best, index)) {
        return Err(());
    }
    Ok(Some(candidates.swap_remove(best).1))
}

fn template_pattern(function: &cpp::Function) -> TemplatePattern {
    (
        function.params.iter().map(|p| p.ty.clone()).collect(),
        function.generics.clone(),
    )
}

struct FunctionOverload {
    function: cpp::Function,
    is_template: bool,
    pattern: Option<TemplatePattern>,
}

impl FunctionOverload {
    fn preferred(&self, other: &Self) -> bool {
        if self.function.name == other.function.name {
            // The same function can enter a free overload set through lookup
            // or through more than one instantiation of a template.
            return true;
        }
        if self.function.variadic != other.function.variadic {
            return !self.function.variadic;
        }
        if self.is_template != other.is_template {
            return !self.is_template;
        }
        self.pattern
            .as_ref()
            .zip(other.pattern.as_ref())
            .is_some_and(|(left, right)| more_specialized(left, right))
    }
}

impl Lowerer {
    pub(super) fn free_operator(
        &mut self,
        operator: &str,
        args: Vec<(c::Expr, Ty)>,
        s: Span,
    ) -> Lower<(c::Expr, Ty)> {
        self.free_overload(operator, vec![], args, s, None)
    }

    pub(super) fn free_overload(
        &mut self,
        operator: &str,
        explicit: Vec<String>,
        args: Vec<(c::Expr, Ty)>,
        s: Span,
        source_callee: Option<Span>,
    ) -> Lower<(c::Expr, Ty)> {
        let unqualified = qualified_scope(operator).is_none()
            && !operator.starts_with("::")
            && !operator.starts_with("__using_set");
        let mut names = if unqualified {
            self.lexical_names(operator)?
        } else {
            vec![operator.trim_start_matches("::").into()]
        };
        if unqualified {
            for candidate in self.associated_names(operator, &args) {
                if !names.contains(&candidate) {
                    names.push(candidate);
                }
            }
        }
        let mut choices = Vec::new();
        let mut templates = Vec::new();
        for name in names {
            if explicit.is_empty() {
                choices.extend(
                    self.overloads
                        .get(&name)
                        .into_iter()
                        .flatten()
                        .filter(|function| self.function_visible(function))
                        .cloned()
                        .map(|function| (function, None)),
                );
            }
            templates.extend(
                self.templates
                    .get(&name)
                    .into_iter()
                    .flatten()
                    .filter(|function| self.function_visible(function))
                    .cloned(),
            );
        }
        let explicit = self.explicit_arguments(explicit)?;
        for mut f in templates {
            if explicit.len() > f.generics.len()
                || (!f.variadic && args.len() > f.params.len())
                || f.params.iter().skip(args.len()).any(|p| p.init.len() != 1)
            {
                continue;
            }
            let mut bindings = f
                .generics
                .iter()
                .cloned()
                .zip(explicit.iter().cloned())
                .collect();
            let mut valid = true;
            for ((value, actual), p) in args.iter().zip(&f.params) {
                if deduce_argument(&p.ty, actual, self.argument_is_lvalue(value, actual),
                    &f.generics[explicit.len()..], &mut bindings)
                    .is_err()
                {
                    valid = false;
                    break;
                }
            }
            for (i, generic) in f.generics.iter().enumerate() {
                if !bindings.contains_key(generic) {
                    if let Some(default) = f.defaults.get(i).and_then(Option::as_ref) {
                        bindings.insert(
                            generic.clone(),
                            self.template_default(&f, default, &bindings)?,
                        );
                    } else {
                        valid = false;
                        break;
                    }
                }
            }
            if !valid {
                continue;
            }
            let pattern = template_pattern(&f);
            let types = self.instantiate(&mut f, &bindings)?;
            f.generics.clear();
            f.name = format!("{}<{}>", f.name, types.join(","));
            if let Some(specialization) = self.overloads.get(&f.name) {
                choices.extend(specialization.iter().cloned().map(|function| (function, None)));
            } else {
                f.name = format!("{}@template{}_{}", f.name, f.span.line, f.span.column);
                choices.push((f, Some(pattern)));
            }
        }
        let mut candidates = Vec::new();
        for (mut f, pattern) in choices {
            let Some(abbreviated) = self.specialize_auto_parameters(&mut f, &args) else {
                continue;
            };
            let is_template = pattern.is_some() || abbreviated;
            if (!f.variadic && args.len() > f.params.len())
                || f.params.iter().skip(args.len()).any(|p| p.init.len() != 1)
            {
                continue;
            }
            if let Some(ranks) = self.rank_arguments(&args, &f.params, Self::declared)? {
                candidates.push((ranks, FunctionOverload { function: f, is_template, pattern }));
            }
        }
        let Ok(chosen) = select_overload(candidates, FunctionOverload::preferred) else {
            self.span = s;
            return self.fail(cpp_message!(AmbiguousCall, operator));
        };
        let chosen = chosen.ok_or_else(|| {
            Some(crate::Diagnostic {
                span: s,
                message: cpp_message!(
                    NoMatchingFunction, operator,
                    args.iter()
                        .map(|a| a.1.name())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            })
        })?;
        #[cfg(feature = "lsp")]
        if let (Some(queries), Some(callee)) = (&mut self.type_queries, source_callee) {
            queries.selected_call(callee, chosen.function.span);
        }
        #[cfg(not(feature = "lsp"))]
        let _ = source_callee;
        self.invoke(chosen.function, None, args, s)
    }

    fn specialize_auto_parameters(
        &mut self,
        function: &mut cpp::Function,
        args: &[(c::Expr, Ty)],
    ) -> Option<bool> {
        let mut types = Vec::new();
        for (index, parameter) in function.params.iter_mut().enumerate() {
            if parameter.ty.base_name() != "auto" {
                continue;
            }
            let (value, actual) = args.get(index)?;
            let ty = self.deduce_auto(&parameter.ty, value, actual).ok()?;
            types.push(ty.name());
            parameter.ty = cpp::Type::new(self.bound_type(&ty));
        }
        if types.is_empty() {
            return Some(false);
        }
        function.name = format!("{}<{}>", function.name, types.join(","));
        Some(true)
    }

    pub(super) fn rank_arguments(
        &mut self,
        args: &[(c::Expr, Ty)],
        params: &[cpp::Decl],
        resolve: impl Fn(&mut Self, &cpp::Type) -> Lower<Ty>,
    ) -> Lower<Option<Vec<ArgumentRank>>> {
        let mut ranks = Vec::with_capacity(args.len());
        for ((value, actual), parameter) in args.iter().zip(params) {
            let expected = resolve(self, &parameter.ty)?;
            let Some(rank) = self.argument_rank(value, actual, &expected)? else {
                return Ok(None);
            };
            ranks.push(rank);
        }
        ranks.resize(args.len(), ArgumentRank {
            conversion: (ConversionKind::Ellipsis, ConversionKind::Exact),
            reference: false,
            qualification: 0,
        });
        Ok(Some(ranks))
    }

    fn argument_rank(
        &mut self,
        value: &c::Expr,
        actual: &Ty,
        expected: &Ty,
    ) -> Lower<Option<ArgumentRank>> {
        use conversions::ReferenceBinding;
        if let Ty::Ref(referent, kind) = expected {
            let lvalue = self.argument_is_lvalue(value, actual);
            let Some(binding) = self.reference_binding(actual, referent, *kind, lvalue)? else {
                return Ok(None);
            };
            let conversion = match binding {
                ReferenceBinding::Direct { derived } => {
                    let direct = if derived { ConversionKind::DerivedToBase } else { ConversionKind::Exact };
                    (direct, ConversionKind::Exact)
                }
                ReferenceBinding::Temporary => {
                    let Some(rank) = self.value_rank(value, actual.unqualified(), referent.unqualified())? else {
                        return Ok(None);
                    };
                    rank
                }
            };
            let qualification = u8::from(referent.is_const() && !actual.is_const())
                + 2 * u8::from(*kind == cpp::ReferenceKind::Lvalue && !lvalue);
            return Ok(Some(ArgumentRank { conversion, reference: true, qualification }));
        }
        let (actual, expected) = (actual.unqualified(), expected.unqualified());
        let conversion = self.value_rank(value, actual, expected)?;
        let qualification = match (actual, expected) {
            (Ty::Pointer(actual) | Ty::Array(actual, _), Ty::Pointer(expected))
                if actual != expected && actual.adds_const_to(expected) => 1,
            _ => 0,
        };
        Ok(conversion.map(|conversion| ArgumentRank { conversion, reference: false, qualification }))
    }

    fn value_rank(
        &mut self,
        value: &c::Expr,
        actual: &Ty,
        expected: &Ty,
    ) -> Lower<Option<(ConversionKind, ConversionKind)>> {
        use ConversionKind::*;
        if let (Ty::Init(elements), Ty::Object(name)) = (actual, expected) {
            let Some(element) = initializer_list_element(name) else {
                return Ok(Some((Conversion, Exact)));
            };
            let element = self.identity_ty(element)?;
            let c::ExprKind::Sequence(values) = &value.kind else {
                return Err(None);
            };
            // List initialization beats other class initialization. If both
            // candidates take lists, prefer the better element conversion.
            let mut worst = Exact;
            for (value, actual) in values.iter().zip(elements) {
                let Some(rank) = self.argument_rank(value, actual, &element)? else {
                    return Ok(None);
                };
                worst = worst.max(rank.conversion.0).max(rank.conversion.1);
            }
            return Ok(Some((Exact, worst)));
        }
        if actual == expected {
            return Ok(Some((Exact, Exact)));
        }
        if actual.numeric()
            && expected.numeric()
            && actual.scalar().default_promote() == expected.scalar()
        {
            return Ok(Some((Promotion, Exact)));
        }
        if let (Ty::Object(a), Ty::Object(b)) = (actual, expected) {
            if self.derives(a, b)? {
                return Ok(Some((DerivedToBase, Exact)));
            }
        }
        if let Ty::Pointer(inner) = expected {
            if let Ty::Pointer(source) | Ty::Array(source, _) = actual {
                if source.adds_const_to(inner) {
                    return Ok(Some((Exact, Exact)));
                }
                if self.pointer_conversion(source, inner)? {
                    let rank = if *inner.unqualified() == Ty::Void { Conversion } else { DerivedToBase };
                    return Ok(Some((rank, Exact)));
                }
            }
            if matches!(actual, Ty::Null) || actual.numeric() && library::zero_literal(value) {
                return Ok(Some((Conversion, Exact)));
            }
        }
        if matches!(expected, Ty::Object(name) if initializer_list_element(name).is_some()) {
            return Ok(None);
        }
        if self.closure_compatible(actual, expected)?
            || matches!((actual, expected), (Ty::FunctionSet(_), Ty::Function(_, _)))
            || expected.numeric()
                && (actual.numeric() || actual.wide() || self.numeric_conversion(actual)?)
        {
            Ok(Some((Conversion, Exact)))
        } else if matches!(expected, Ty::Object(_))
            && (actual.numeric()
                || actual.wide() && expected.wide()
                || actual.is_char_pointer())
        {
            Ok(Some((UserDefined, Exact)))
        } else {
            Ok(None)
        }
    }

    pub(super) fn method(
        &mut self,
        obj: c::Expr,
        name: &str,
        member: &str,
        args: Vec<(c::Expr, Ty)>,
        s: Span,
    ) -> Lower<(c::Expr, Ty)> {
        let (member, explicit) = if member.starts_with("operator") {
            (member, vec![])
        } else {
            split(member)
        };
        let mut l = self.layout(name)?;
        if matches!(member, "emplace_back" | "emplace")
            && args.len() > 1
            && matches!(
                split(name).0,
                "std::vector" | "std::deque" | "std::queue" | "std::stack" | "std::priority_queue"
            )
        {
            let element = split(name).1.first().cloned().ok_or(None)?;
            let t = self.identity_ty(&element)?;
            let Ty::Object(child) = &t else {
                return Err(None);
            };
            let value = self.construct(child, args, s)?;
            return self.method(obj, name, member, vec![(value, t)], s);
        }
        let choices = l.methods.remove(member).ok_or(None)?;
        let mut candidates = Vec::new();
        for mut f in choices {
            if l.aggregate.as_deref() == Some(f.name.as_str()) && args.len() <= f.params.len() {
                // Omitted aggregate fields are initialized in the constructor,
                // not evaluated as function default arguments at the call site.
                f.params.truncate(args.len());
                if let cpp::StmtKind::Block(fields) = &mut f.body.kind {
                    fields.truncate(args.len());
                }
                f.name.push_str(&format!("@{}", args.len()));
            }
            if member == "__constructor"
                && (split(name).0 == "std::vector"
                    || l.parent
                        .as_ref()
                        .is_some_and(|p| split(p).0 == "std::vector"))
                && f.generics.first().is_some_and(|g| g == "Iterator")
                && args.first().is_some_and(|a| a.1.numeric())
            {
                continue;
            }
            let pattern = (!f.generics.is_empty()).then(|| template_pattern(&f));
            if !f.generics.is_empty() {
                if explicit.len() > f.generics.len() {
                    continue;
                }
                let explicit = self.explicit_arguments(explicit.clone())?;
                let mut bindings: HashMap<_, _> =
                    f.generics.iter().cloned().zip(explicit.clone()).collect();
                let mut valid = true;
                for ((value, actual), p) in args.iter().zip(&f.params) {
                    if deduce_argument(&p.ty, actual, self.argument_is_lvalue(value, actual),
                        &f.generics[explicit.len()..], &mut bindings)
                        .is_err()
                    {
                        valid = false;
                        break;
                    }
                }
                for (i, generic) in f.generics.iter().enumerate() {
                    if !bindings.contains_key(generic) {
                        if let Some(default) = f.defaults.get(i).and_then(Option::as_ref) {
                            bindings.insert(
                                generic.clone(),
                                self.template_default(&f, default, &bindings)?,
                            );
                        } else {
                            valid = false;
                            break;
                        }
                    }
                }
                if !valid {
                    continue;
                }
                let types = self.instantiate(&mut f, &bindings)?;
                f.generics.clear();
                f.name = format!("{}<{}>", f.name, types.join(","));
            }
            let Some(abbreviated) = self.specialize_auto_parameters(&mut f, &args) else {
                continue;
            };
            let is_template = pattern.is_some() || abbreviated;
            if (!f.variadic && args.len() > f.params.len())
                || f.params.iter().skip(args.len()).any(|p| p.init.len() != 1)
            {
                continue;
            }
            if let Some(ranks) = self.rank_arguments(&args, &f.params, Self::declared)? {
                candidates.push((ranks, FunctionOverload { function: f, is_template, pattern }));
            }
        }
        let Ok(chosen) = select_overload(candidates, FunctionOverload::preferred) else {
            self.span = s;
            let callable = if member == "__constructor" { name } else { member };
            return self.fail(cpp_message!(AmbiguousCall, callable));
        };
        let chosen = if let Some(chosen) = chosen {
            chosen.function
        } else if member.starts_with("operator") {
            let mut operands = vec![(obj, Ty::Object(name.into()))];
            operands.extend(args);
            return self.free_operator(member, operands, s);
        } else {
            self.span = s;
            return self.fail(cpp_message!(
                NoMatchingMember, name, member,
                args.iter()
                    .map(|a| a.1.name())
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        };
        let owner = qualified_scope(&chosen.name).unwrap_or(name).to_string();
        self.invoke(chosen, Some((obj, owner)), args, s)
    }
}
