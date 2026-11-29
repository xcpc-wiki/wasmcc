use super::*;

impl Lowerer {
    pub(super) fn named_call(
        &mut self,
        n: &str,
        args: Vec<(c::Expr, Ty)>,
        s: Span,
        source_callee: Option<Span>,
    ) -> Lower<(c::Expr, Ty)> {
        let qualified = n.starts_with("::") || qualified_scope(n).is_some();
        if !qualified {
            if let Some(owner) = self.owner.clone() {
                if self.layout(&owner)?.methods.contains_key(split(n).0) {
                    return self.method(var("this", s), &owner, n, args, s);
                }
            }
        }
        let resolved = if qualified {
            self.resolved_name(n)?
        } else {
            self.resolved_call_name(n, &args)?
        };
        let n = resolved.as_str();
        if let Some(ty) = self.bound_types.get(n).cloned() {
            let value = if let Ty::Object(name) = &ty {
                self.construct(name, args, s)?
            } else if args.is_empty() {
                num(0, s)
            } else if args.len() == 1 {
                self.coerce(args.into_iter().next().unwrap(), &ty, s)?
            } else {
                return Err(None);
            };
            return Ok((self.own(value, &ty, s)?, ty));
        }
        if !self.scalar_runtime && crate::stdlib::is_private(n) {
            return self.fail(cpp_message!(UndefinedFunction, n));
        }
        if n.starts_with("std::")
            && !self.has_name(n)
            && !qualified_scope(n).is_some_and(|scope| self.known_class(scope))
        {
            return self.fail(cpp_message!(UndefinedFunction, n));
        }
        if let Some(owner) = qualified_scope(n) {
            let member = &n[owner.len() + 2..];
            if let Some(current) = self.owner.clone() {
                let mut base = self.layout(&current)?.parent;
                while let Some(parent) = base {
                    if split(&parent).0 == owner || parent == owner {
                        return self.method(var("this", s), &parent, member, args, s);
                    }
                    base = self.layout(&parent)?.parent;
                }
            }
            if self.known_class(owner) {
                let Ty::Object(owner) = self.ty(owner)? else {
                    return Err(None);
                };
                let methods = self.layout(&owner)?.methods;
                if methods
                    .get(member)
                    .is_some_and(|m| m.iter().any(|f| f.is_static))
                {
                    return self.method(num(0, s), &owner, member, args, s);
                }
            }
        }
        if matches!(n, "__int128" | "__int128_t" | "__uint128_t") {
            let Ty::Object(name) = self.ty(n)? else {
                unreachable!()
            };
            let ty = Ty::Object(name.clone());
            let value = self.construct(&name, args, s)?;
            return Ok((self.own(value, &ty, s)?, ty));
        }
        let (base, types) = split(n);
        if base == "__fn" || base == "std::function" {
            let t = self.ty(n)?;
            if args.is_empty() {
                return Ok((num(0, s), t));
            }
            if args.len() == 1 {
                let value = self.coerce(args.into_iter().next().unwrap(), &t, s)?;
                let value = if matches!(t, Ty::Closure(_, _)) {
                    self.own(value, &t, s)?
                } else {
                    value
                };
                return Ok((value, t));
            }
            return Err(None);
        }
        if base == "std::get" && types.len() == 1 && args.len() == 1 {
            let index = types[0].parse::<usize>().map_err(|_| None)?;
            let (x, t) = args.into_iter().next().unwrap();
            let Ty::Object(name) = t.unqualified() else { return Err(None) };
            if !matches!(split(name).0, "std::tuple" | "std::pair" | "std::array") {
                return self.fail(cpp_message!(StdGetTarget));
            }
            if split(name).0 == "std::array" {
                let count = split(name)
                    .1
                    .get(1)
                    .ok_or(None)?
                    .parse::<usize>()
                    .map_err(|_| None)?;
                if index >= count {
                    return Err(None);
                }
                let (value, ty) = self.method(
                    x,
                    name,
                    "operator[]",
                    vec![(num(index as i32, s), Ty::Int)],
                    s,
                )?;
                return Ok((value, if t.is_const() { ty.qualified() } else { ty }));
            }
            let layout = self.layout(name)?;
            let field = layout.order.get(index).ok_or(None)?.clone();
            return self.member(x, t, &field, s);
        }
        if base == "__builtin_sizeof" && types.len() == 1 && args.is_empty() {
            let ty = self.ty(&types[0])?;
            return Ok((num(self.byte_size(&ty)?, s), Ty::Int));
        }
        if base == "__builtin_needs_destroy" && types.len() == 1 && args.is_empty() {
            let ty = self.ty(&types[0])?;
            let cleanup = self.destroy_at(num(0, s), &ty, StoragePlace::Inline, s)?;
            return Ok((num(i32::from(!cleanup.is_empty()), s), Ty::Int));
        }
        if base == "__builtin_destroy" && types.len() == 1 && args.len() == 1 {
            let ty = self.ty(&types[0])?;
            let (pointer, _) = args.into_iter().next().unwrap();
            let value = StoragePlace::Inline.value_at(pointer, &ty, s);
            let body = self.destroy_at(value, &ty, StoragePlace::Inline, s)?;
            let mut sequence = body
                .into_iter()
                .map(|statement| {
                    if let c::StmtKind::Expr(expression) = statement.kind {
                        Ok(expression)
                    } else {
                        Err(None)
                    }
                })
                .collect::<Lower<Vec<_>>>()?;
            sequence.push(num(0, s));
            return Ok((e(c::ExprKind::Sequence(sequence), s), Ty::Void));
        }
        if self.known_class(n) {
            let Ty::Object(name) = self.deduced_class(n, &args, s)? else {
                unreachable!()
            };
            let ty = Ty::Object(name.clone());
            let value = self.construct(&name, args, s)?;
            return Ok((self.own(value, &ty, s)?, ty));
        }
        if base.ends_with('*') && args.is_empty() {
            return Ok((num(0, s), self.ty(base)?));
        }
        if c::Scalar::from_name(base).is_some() {
            let ty = self.ty(base)?;
            if args.len() > 1 {
                return Err(None);
            }
            let value = if let Some(a) = args.into_iter().next() {
                self.coerce(a, &ty, s)?
            } else {
                cast(num(0, s), ty.scalar(), s)
            };
            return Ok((value, ty));
        }
        if base == "__builtin_initialize" && types.len() == 1 && args.len() == 2 {
            let mut args = args.into_iter();
            let (ptr, _) = args.next().unwrap();
            let value = args.next().unwrap();
            let ty = self.ty(&types[0])?;
            let result = if let Ty::Object(n) = ty.unqualified() {
                let mut seq = vec![];
                let ptr = self.save_address(ptr, &mut seq, s)?;
                seq.push(self.construct_into(ptr.clone(), n, vec![value], s)?);
                seq.push(ptr);
                e(c::ExprKind::Sequence(seq), s)
            } else {
                let copied = self.coerce(value, &ty, s)?;
                assign(typed_mem(ptr, &ty, s), copied, s)?
            };
            return Ok((result, ty));
        }
        if self.overloads.contains_key(n) {
            return self.free_overload(&format!("::{n}"), vec![], args, s, source_callee);
        }
        if let Some(f) = self.functions.get(n).cloned() {
            #[cfg(feature = "lsp")]
            if let (Some(queries), Some(callee)) = (&mut self.type_queries, source_callee) {
                queries.selected_call(callee, f.span);
            }
            return self.invoke(f, None, args, s);
        }
        let (base, explicit) = split(n);
        if self.templates.contains_key(base) {
            return self.free_overload(&format!("::{base}"), explicit, args, s, source_callee);
        }
        if let Some((input, output)) = match n {
            "__builtin_f32_from_bits" => Some((c::Scalar::UInt, c::Scalar::Float)),
            "__builtin_f64_bits" => Some((c::Scalar::Double, c::Scalar::ULong)),
            "__builtin_f64_from_bits" => Some((c::Scalar::ULong, c::Scalar::Double)),
            _ => None,
        } {
            if args.len() != 1 {
                return Err(None);
            }
            let value = self.coerce(args.into_iter().next().unwrap(), &Ty::Scalar(input), s)?;
            return Ok((call(n, vec![value], s), Ty::Scalar(output)));
        }
        if matches!(n, "__builtin_sqrt" | "__builtin_floor" | "__builtin_ceil") {
            if args.len() != 1 {
                return Err(None);
            }
            let a = self.coerce(
                args.into_iter().next().unwrap(),
                &Ty::Scalar(c::Scalar::Double),
                s,
            )?;
            return Ok((call(n, vec![a], s), Ty::Scalar(c::Scalar::Double)));
        }
        if n.starts_with("__builtin_") {
            let mut values = vec![];
            for (a, t) in args {
                values.push(
                    if matches!(t, Ty::Pointer(_) | Ty::Array(_, _))
                        && !matches!(a.kind, c::ExprKind::Text(_))
                    {
                        e(c::ExprKind::Pointer(Box::new(a)), s)
                    } else {
                        a
                    },
                );
            }
            return Ok((call(n, values, s), Ty::Int));
        }
        self.fail(cpp_message!(MissingFunctionImplementation, n))
    }
}
