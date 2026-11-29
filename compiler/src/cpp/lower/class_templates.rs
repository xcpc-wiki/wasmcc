use super::*;

use super::calls::{ArgumentRank, deduce_argument, more_specialized, select_overload};

pub(in crate::cpp) struct ClassSelection<'a> {
    pub definition: &'a cpp::Class,
    pub bindings: HashMap<String, String>,
}

/// Select the same partial/explicit specialization for code generation and hints.
/// Borrow definitions until the winner is known; do not clone losing class ASTs.
pub(in crate::cpp) fn select_class<'a>(
    primary: Option<&'a cpp::Class>,
    candidates: impl IntoIterator<Item = &'a cpp::Class>,
    name: &str,
    arguments: &[String],
) -> std::result::Result<Option<ClassSelection<'a>>, ()> {
    let mut matches = Vec::new();
    for class in candidates {
        let mut bindings = HashMap::new();
        if deduce(&class.name, name, &class.generics, &mut bindings).is_ok()
            && class
                .generics
                .iter()
                .all(|generic| bindings.contains_key(generic))
            && templates::substitute(&class.name, &bindings) == name
        {
            matches.push((class, bindings));
        }
    }
    if matches.is_empty() {
        return Ok(primary
            .filter(|class| arguments.len() <= class.generics.len())
            .map(|definition| ClassSelection {
                definition,
                bindings: definition
                    .generics
                    .iter()
                    .cloned()
                    .zip(arguments.iter().cloned())
                    .collect(),
            }));
    }
    let winner = {
        let mut winners = matches.iter().enumerate().filter(|(_, (candidate, _))| {
            matches.iter().all(|(other, _)| {
                let mut bindings = HashMap::new();
                deduce(&other.name, &candidate.name, &other.generics, &mut bindings).is_ok()
                    && templates::substitute(&other.name, &bindings) == candidate.name
            })
        });
        let winner = winners.next().ok_or(())?.0;
        if winners.next().is_some() {
            return Err(());
        }
        winner
    };
    let (definition, bindings) = matches.swap_remove(winner);
    Ok(Some(ClassSelection {
        definition,
        bindings,
    }))
}

impl Lowerer {
    pub(super) fn instantiate_at_depth<T>(
        &mut self,
        instantiating: bool,
        resolve: impl FnOnce(&mut Self) -> Lower<T>,
    ) -> Lower<T> {
        if !instantiating {
            return resolve(self);
        }
        if self.template_depth == MAX_TEMPLATE_DEPTH {
            return self.fail(cpp_message!(TemplateInstantiationDepth, MAX_TEMPLATE_DEPTH));
        }
        self.template_depth += 1;
        let result = resolve(self);
        self.template_depth -= 1;
        result
    }

    pub(super) fn class_selection(
        &self,
        name: &str,
        primary: &str,
        args: &[String],
    ) -> std::result::Result<Option<ClassSelection<'_>>, ()> {
        select_class(
            self.classes.get(primary),
            self.classes.values().filter(|class| {
                class.name != primary && class.name.split('<').next() == Some(primary)
            }),
            name,
            args,
        )
    }

    pub(super) fn member_type(&mut self, mut owner: String, member: &str) -> Lower<Ty> {
        for _ in 0..=self.layouts.len() {
            let (primary, args) = split(&owner);
            let selection = match self.class_selection(&owner, primary, &args) {
                Ok(selection) => selection,
                Err(()) => return self.fail(cpp_message!(AmbiguousSpecialization, owner)),
            };
            if let Some(selection) = selection {
                let class = selection.definition;
                if let Some(alias) = class.aliases.get(member) {
                    let mut instantiating = owner.contains('<');
                    for (active_owner, active_member) in &self.resolving_member_types {
                        if active_owner == &owner {
                            if active_member == member {
                                return self.fail(cpp_message!(CyclicMemberType, owner, member));
                            }
                            instantiating = false;
                        }
                    }
                    let mut alias = alias.clone();
                    let namespace = qualified_scope(&class.name).unwrap_or("").into();
                    let imports = class.usings.clone();
                    let span = class.span;
                    let bindings = selection.bindings;
                    return self.instantiate_at_depth(instantiating, |lowerer| {
                        let bindings = lowerer.bound_bindings(&bindings)?;
                        alias.name = templates::substitute(&alias.name, &bindings);
                        lowerer.resolving_member_types.push((owner, member.into()));
                        let saved = (
                            std::mem::replace(&mut lowerer.namespace, namespace),
                            std::mem::replace(&mut lowerer.usings, vec![imports]),
                            std::mem::replace(&mut lowerer.definition_span, Some(span)),
                            std::mem::replace(&mut lowerer.vars, vec![HashMap::new()]),
                        );
                        let result = lowerer.declared(&alias);
                        (lowerer.namespace, lowerer.usings, lowerer.definition_span, lowerer.vars) =
                            saved;
                        lowerer.resolving_member_types.pop();
                        result
                    });
                }
            }
            let Some(parent) = self
                .layouts
                .get(&owner)
                .and_then(|layout| layout.parent.as_ref())
            else {
                return self.fail(cpp_message!(MissingMemberType, owner, member));
            };
            owner.clone_from(parent);
        }
        self.fail(cpp_message!(CyclicMemberType, owner, member))
    }

    pub(super) fn needs_class_deduction(&self, name: &str) -> bool {
        self.name_visible(name)
            && (self.deduction_guides.contains_key(name) || name == "std::pair")
    }

    pub(super) fn deduced_class(
        &mut self,
        name: &str,
        args: &[(c::Expr, Ty)],
        span: Span,
    ) -> Lower<Ty> {
        let Some(guides) = self.deduction_guides.get(name).cloned() else {
            if name == "std::pair" && args.len() == 2 {
                let types = args
                    .iter()
                    .map(|(_, ty)| self.bound_type(ty.unqualified()))
                    .collect::<Vec<_>>();
                return self.ty(&format!("{name}<{}>", types.join(",")));
            }
            return self.ty(name);
        };
        let mut candidates = Vec::new();
        let site = self.definition_span;
        for guide in guides.iter().filter(|guide| {
            site.is_none_or(|site| {
                (guide.span.line, guide.span.column) < (site.line, site.column)
            })
        }) {
            if (!guide.variadic && args.len() > guide.params.len())
                || guide.params.iter().skip(args.len()).any(|p| p.init.is_empty())
            {
                continue;
            }
            let mut bindings = HashMap::new();
            if !args.iter().zip(&guide.params).all(|((value, actual), p)| {
                deduce_argument(&p.ty, actual, self.argument_is_lvalue(value, actual),
                    &guide.generics, &mut bindings).is_ok()
            }) {
                continue;
            }
            let Ok(Some((ranks, bindings))) = self.guide_rank(guide, args, bindings) else {
                continue;
            };
            let pattern = (
                guide.params.iter().map(|p| p.ty.clone()).collect(),
                guide.generics.clone(),
            );
            candidates.push((ranks, (pattern, guide, bindings)));
        }
        self.span = span;
        let Ok(chosen) = select_overload(candidates, |(left, _, _), (right, _, _)| {
            more_specialized(left, right)
        }) else {
            return self.fail(cpp_message!(AmbiguousDeductionGuide, name));
        };
        let Some((_, guide, bindings)) = chosen else {
            return self.fail(cpp_message!(NoDeductionGuide, name));
        };
        let result = templates::substitute(&guide.result.name, &bindings);
        self.in_guide_scope(guide, |this| this.ty(&result))
    }

    fn guide_rank(
        &mut self,
        guide: &cpp::Function,
        args: &[(c::Expr, Ty)],
        mut bindings: HashMap<String, String>,
    ) -> Lower<Option<(Vec<ArgumentRank>, HashMap<String, String>)>> {
        for (i, generic) in guide.generics.iter().enumerate() {
            if !bindings.contains_key(generic) {
                let Some(default) = guide.defaults[i].as_deref() else {
                    return Ok(None);
                };
                bindings.insert(generic.clone(), self.template_default(guide, default, &bindings)?);
            }
        }
        let bindings = self.bound_bindings(&bindings)?;
        self.in_guide_scope(guide, |this| {
            let ranks = this.rank_arguments(args, &guide.params, |this, parameter| {
                let mut parameter = parameter.clone();
                parameter.name = templates::substitute(&parameter.name, &bindings);
                this.declared(&parameter)
            })?;
            Ok(ranks.map(|ranks| (ranks, bindings)))
        })
    }

    fn in_guide_scope<T>(
        &mut self,
        guide: &cpp::Function,
        resolve: impl FnOnce(&mut Self) -> Lower<T>,
    ) -> Lower<T> {
        let saved = (
            std::mem::replace(&mut self.namespace, qualified_scope(&guide.name).unwrap_or("").into()),
            std::mem::replace(&mut self.usings, vec![guide.usings.clone()]),
            self.definition_span.replace(guide.span),
            std::mem::take(&mut self.vars),
        );
        let result = resolve(self);
        (self.namespace, self.usings, self.definition_span, self.vars) = saved;
        result
    }
}
