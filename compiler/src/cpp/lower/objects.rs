use super::*;

impl Lowerer {
    pub(super) fn member(&mut self, obj: c::Expr, t: Ty, n: &str, s: Span) -> Lower<(c::Expr, Ty)> {
        let (receiver, xvalue) = match t.unqualified() {
            Ty::Pointer(inner) => (inner.as_ref(), false),
            _ => (t.without_xvalue(), !self.argument_is_lvalue(&obj, &t)),
        };
        let constant = receiver.is_const();
        let Ty::Object(name) = receiver.unqualified() else {
            return Err(None);
        };
        let l = self.layout(name)?;
        let (offset, t) = if let Some(field) = l.fields.get(n) {
            field.clone()
        } else {
            if let Some((offset, Ty::Pointer(owner))) = l.fields.get("__enclosing_this") {
                if let Ty::Object(owner) = &**owner {
                    let pointer = mem(bin("+", obj, num(*offset, s), s), s);
                    return self.member(pointer, Ty::Object(owner.clone()), n, s);
                }
            }
            return Err(None);
        };
        let location = bin("+", obj, num(offset, s), s);
        let value = l.place.value_at(location, &t, s);
        if let Ty::Ref(inner, _) = t {
            return Ok(reference_result(value, *inner, cpp::ReferenceKind::Lvalue, s));
        }
        if let Ty::Capture(inner) | Ty::CopyCapture(inner) = t {
            Ok((StoragePlace::Inline.value_at(value, &inner, s), *inner))
        } else {
            let t = if constant { t.qualified() } else { t };
            Ok((value, if xvalue { t.xvalue() } else { t }))
        }
    }
    pub(super) fn construct_list(
        &mut self,
        name: &str,
        args: Vec<(c::Expr, Ty)>,
        s: Span,
    ) -> Lower<c::Expr> {
        if matches!(args.as_slice(), [(_, ty)] if same_object(ty, name)) {
            return self.construct_value(name, args, s);
        }
        self.allocate_object(name, |this, place| this.construct_braced_into(place, name, args, s), s)
    }

    fn list_elements(&mut self, name: &str, args: &[(c::Expr, Ty)]) -> Lower<bool> {
        if matches!(split(name).0, "std::pair" | "std::tuple") {
            return Ok(false);
        }
        let mut container = name.to_string();
        while !matches!(
            split(&container).0,
            "std::vector"
                | "std::array"
                | "std::deque"
                | "std::set"
                | "std::multiset"
                | "std::map"
                | "std::unordered_set"
                | "std::unordered_map"
                | "std::initializer_list"
        ) {
            if let Some(parent) = self.layout(&container)?.parent {
                container = parent;
            } else {
                return Ok(false);
            }
        }
        let (base, parameters) = split(&container);
        if base == "std::array" {
            let count = parameters.get(1).ok_or(None)?.parse::<usize>().map_err(|_| None)?;
            if args.len() > count {
                return self.fail(cpp_message!(ArrayInitializerCount));
            }
        }
        if args.len() == 2 && matches!(base, "std::vector" | "std::deque") {
            let element = self.identity_ty(parameters.first().ok_or(None)?)?;
            if args.iter().all(|a| {
                matches!(&a.1,Ty::Pointer(t) if **t==element)
                    || matches!(&a.1,Ty::Object(n) if split(n).0=="std::reverse_iterator")
            }) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn construct_elements(
        &mut self,
        place: c::Expr,
        name: &str,
        args: Vec<(c::Expr, Ty)>,
        s: Span,
    ) -> Lower<c::Expr> {
        if args.is_empty() {
            return self.construct_into(place, name, vec![], s);
        }
        let mut seq = vec![];
        let place = self.save_address(place, &mut seq, s)?;
        seq.push(self.construct_into(place.clone(), name, vec![], s)?);
        for arg in args {
            seq.push(self.method(place.clone(), name, "push_back", vec![arg], s)?.0);
        }
        seq.push(place);
        Ok(e(c::ExprKind::Sequence(seq), s))
    }

    fn construct_braced_into(
        &mut self,
        place: c::Expr,
        name: &str,
        args: Vec<(c::Expr, Ty)>,
        s: Span,
    ) -> Lower<c::Expr> {
        if matches!(args.as_slice(), [(_, ty)] if same_object(ty, name)) {
            return self.construct_value_into(place, name, args, s);
        }
        if self.list_elements(name, &args)? {
            return self.construct_elements(place, name, args, s);
        }
        if args.iter().any(|(_, ty)| matches!(ty, Ty::Init(_))) {
            let layout = self.layout(name)?;
            if let Some(aggregate) = layout.aggregate {
                let prototype = layout.methods["__constructor"]
                    .iter()
                    .find(|f| f.name == aggregate)
                    .ok_or(None)?
                    .clone();
                return self.construct_aggregate_list(place, name, prototype, args, s);
            }
        }
        self.construct_value_into(place, name, args, s)
    }

    fn construct_aggregate_list(
        &mut self,
        place: c::Expr,
        name: &str,
        mut f: cpp::Function,
        args: Vec<(c::Expr, Ty)>,
        s: Span,
    ) -> Lower<c::Expr> {
        if args.len() > f.params.len() {
            return Err(None);
        }
        let cpp::StmtKind::Block(fields) = &mut f.body.kind else { return Err(None) };
        fields.truncate(args.len());
        let mut signature = String::new();
        let mut lowered = vec![];
        let parameters = std::mem::take(&mut f.params);
        for ((field, parameter), arg) in fields.iter_mut().zip(parameters).zip(args) {
            let cpp::StmtKind::Initialize(_, initializer) = &mut field.kind else { return Err(None) };
            if matches!(arg.1, Ty::Init(_)) {
                *initializer = vec![self.aggregate_element(
                    arg, &mut f.params, &mut lowered, &mut signature, s,
                )?];
            } else {
                signature.push('.');
                f.params.push(parameter);
                lowered.push(arg);
            }
        }
        f.name.push_str("@list");
        f.name.push_str(&signature);
        Ok(self.invoke(f, Some((place, name.into())), lowered, s)?.0)
    }

    fn aggregate_element(
        &mut self,
        (value, ty): (c::Expr, Ty),
        parameters: &mut Vec<cpp::Decl>,
        lowered: &mut Vec<(c::Expr, Ty)>,
        signature: &mut String,
        s: Span,
    ) -> Lower<cpp::Expr> {
        let kind = if let Ty::Init(types) = ty {
            let c::ExprKind::Sequence(values) = value.kind else { return Err(None) };
            signature.push('{');
            let list = values.into_iter().zip(types).map(|arg| {
                self.aggregate_element(arg, parameters, lowered, signature, s)
            }).collect::<Lower<_>>()?;
            signature.push('}');
            cpp::ExprKind::Init(list)
        } else {
            let name = format!("__aggregate{}", parameters.len());
            let mut parameter = cpp::Type::new(self.bound_type(ty.without_xvalue()));
            if matches!(ty.unqualified(), Ty::Array(_, _) | Ty::Object(_)) {
                if !self.argument_is_lvalue(&value, &ty) {
                    parameter = cpp::Type::new(self.bound_type(&ty.clone().into_without_xvalue().qualified()));
                }
                parameter = parameter.with_reference(cpp::ReferenceKind::Lvalue);
            }
            signature.push_str(&parameter.spelling());
            signature.push(';');
            parameters.push(cpp::Decl {
                names: vec![name.clone()],
                ty: parameter,
                init: vec![],
                dims: vec![],
                list: false,
                span: s,
            });
            lowered.push((value, ty));
            cpp::ExprKind::Var(name)
        };
        Ok(cpp::Expr { kind, span: s })
    }
    pub(super) fn materialize_list(
        &mut self,
        value: (c::Expr, Ty),
        s: Span,
    ) -> Lower<(c::Expr, Ty)> {
        let (x, t) = value;
        let Ty::Init(types) = t else {
            return Ok((x, t));
        };
        let element = types.first().ok_or(None)?.value();
        if types.iter().any(|t| t.value() != element) {
            return Err(None);
        }
        let element_name = self.bound_type(&element);
        let Ty::Object(name) = self.ty(&format!("std::initializer_list<{element_name}>"))?
        else {
            return Err(None);
        };
        let c::ExprKind::Sequence(values) = x.kind else {
            return Err(None);
        };
        let ty = Ty::Object(name.clone());
        let value = self.construct_list(&name, values.into_iter().zip(types).collect(), s)?;
        Ok((self.own(value, &ty, s)?, ty))
    }
    pub(super) fn construct(
        &mut self,
        name: &str,
        args: Vec<(c::Expr, Ty)>,
        s: Span,
    ) -> Lower<c::Expr> {
        let (braced, args) = Self::unwrap_list(args)?;
        if braced {
            return self.construct_list(name, args, s);
        }
        self.construct_value(name, args, s)
    }

    fn construct_value(&mut self, name: &str, args: Vec<(c::Expr, Ty)>, s: Span) -> Lower<c::Expr> {
        if let [value] = args.as_slice() {
            if let Some(value) = self.transfer_prvalue(&value.0, &Ty::Object(name.into()), s)? {
                return Ok(value);
            }
        }
        self.allocate_object(name, |this, place| this.construct_value_into(place, name, args, s), s)
    }

    fn unwrap_list(mut args: Vec<(c::Expr, Ty)>) -> Lower<(bool, Vec<(c::Expr, Ty)>)> {
        if matches!(args.as_slice(), [(_, Ty::Init(_))]) {
            let (value, ty) = args.pop().ok_or(None)?;
            let (c::ExprKind::Sequence(values), Ty::Init(types)) = (value.kind, ty) else {
                return Err(None);
            };
            Ok((true, values.into_iter().zip(types).collect()))
        } else {
            Ok((false, args))
        }
    }

    fn allocate_object(
        &mut self,
        name: &str,
        construct: impl FnOnce(&mut Self, c::Expr) -> Lower<c::Expr>,
        s: Span,
    ) -> Lower<c::Expr> {
        let layout = self.layout(name)?;
        let temp = self.fresh();
        self.temporaries.push((temp.clone(), c::Scalar::Int));
        // Temporaries are declared once per function and assigned at evaluation.
        let init = assign(
            var(&temp, s),
            call("__builtin_allocate", vec![num(layout.size, s)], s),
            s,
        )?;
        let place = var(&temp, s);
        let constructor = construct(self, place.clone())?;
        Ok(e(c::ExprKind::Sequence(vec![init, constructor, place]), s))
    }

    pub(super) fn save_address(
        &mut self,
        address: c::Expr,
        seq: &mut Vec<c::Expr>,
        s: Span,
    ) -> Lower<c::Expr> {
        if matches!(address.kind, c::ExprKind::Var(_) | c::ExprKind::StaticAddress(_)) {
            return Ok(address);
        }
        let saved = self.fresh();
        self.temporaries.push((saved.clone(), c::Scalar::Int));
        seq.push(assign(var(&saved, s), address, s)?);
        Ok(var(&saved, s))
    }

    pub(super) fn construct_into(
        &mut self,
        place: c::Expr,
        name: &str,
        args: Vec<(c::Expr, Ty)>,
        s: Span,
    ) -> Lower<c::Expr> {
        let (braced, args) = Self::unwrap_list(args)?;
        if braced {
            self.construct_braced_into(place, name, args, s)
        } else {
            self.construct_value_into(place, name, args, s)
        }
    }

    fn construct_value_into(
        &mut self,
        place: c::Expr,
        name: &str,
        mut args: Vec<(c::Expr, Ty)>,
        s: Span,
    ) -> Lower<c::Expr> {
        let ty = Ty::Object(name.into());
        if let [(_, source)] = args.as_slice() {
            if source.value() != ty && ty.wide() && source.wide() {
                let (value, source) = args.pop().unwrap();
                let mut seq = vec![];
                let place = self.save_address(place, &mut seq, s)?;
                let value = self.save_address(value, &mut seq, s)?;
                let low = self.member(value.clone(), source.clone(), "low", s)?;
                let high = self.member(value, source, "high", s)?;
                seq.push(self.construct_into(place, name, vec![low, high], s)?);
                return Ok(e(c::ExprKind::Sequence(seq), s));
            }
        }
        if name.starts_with("__lambda") {
            let [(source, actual)] = args.as_slice() else { return Err(None) };
            if actual.value() != ty {
                return Err(None);
            }
            let layout = self.layout(name)?;
            let mut sequence = vec![];
            let place = self.save_address(place, &mut sequence, s)?;
            let source = self.save_address(source.clone(), &mut sequence, s)?;
            for field in &layout.order {
                let (offset, ty) = &layout.fields[field];
                let rhs = typed_mem(bin("+", source.clone(), num(*offset, s), s), ty, s);
                let rhs = if let Ty::Object(child) = ty {
                    self.construct(child, vec![(rhs, ty.clone())], s)?
                } else if let Ty::CopyCapture(inner) = ty {
                    self.copy_array(rhs, inner, s)?
                } else if matches!(ty, Ty::Closure(_, _)) {
                    self.copy_closure(rhs, s)?
                } else {
                    rhs
                };
                sequence.push(assign(
                    typed_mem(bin("+", place.clone(), num(*offset, s), s), ty, s),
                    rhs,
                    s,
                )?);
            }
            sequence.push(place);
            return Ok(e(c::ExprKind::Sequence(sequence), s));
        }
        Ok(self.method(place, name, "__constructor", args, s)?.0)
    }

    pub(super) fn initialize_object_at(
        &mut self,
        place: c::Expr,
        name: &str,
        args: &[cpp::Expr],
        sp: Span,
    ) -> Lower<c::Expr> {
        let (mut args, mut braced) = match args {
            [cpp::Expr { kind: cpp::ExprKind::Init(args), .. }] => (args.as_slice(), true),
            _ => (args, false),
        };
        // A same-type constructor prvalue is constructed in the member's
        // storage, not in a temporary whose address or lifetime would differ.
        while let [expr] = args {
            match &expr.kind {
                cpp::ExprKind::Construct(ty, values)
                    if same_object(&self.ty(ty)?, name) =>
                {
                    args = values;
                    braced = true;
                }
                cpp::ExprKind::Call(callee, values) => {
                    let cpp::ExprKind::Var(callee) = &callee.kind else { break };
                    let resolved = self.resolved_name(callee)?;
                    if self.lookup(callee).is_ok()
                        || !(self.known_class(&resolved) || self.bound_types.contains_key(&resolved))
                        || self.needs_class_deduction(&resolved)
                        || !same_object(&self.ty(&resolved)?, name)
                    {
                        break;
                    }
                    args = values;
                    braced = false;
                }
                _ => break,
            }
        }
        let args = args.iter().map(|x| self.expr(x)).collect::<Lower<Vec<_>>>()?;
        if braced {
            self.construct_braced_into(place, name, args, sp)
        } else {
            self.construct_value_into(place, name, args, sp)
        }
    }
    pub(super) fn initialize_array(
        &mut self,
        base: c::Expr,
        inner: &Ty,
        dims: &[usize],
        args: &[cpp::Expr],
        sp: Span,
    ) -> Lower<c::Stmt> {
        let count: usize = dims.iter().product();
        let width = self.byte_size(inner)?;
        let mut items = vec![];
        array_initializers(args, dims, count, 0, &mut items)?;
        let saved = self.fresh();
        let mut body = vec![decl(saved.clone(), base, sp)];
        if let Ty::Object(name) = inner.unqualified() {
            let mut next = 0;
            for (i, arg) in items {
                if next < i {
                    body.push(self.default_elements(&saved, name, width, next, i, sp)?);
                }
                let place = bin("+", var(&saved, sp), num(i as i32 * width, sp), sp);
                let temporary_start = self.owned_temporaries.len();
                let init = self.initialize_object_at(place, name, std::slice::from_ref(arg), sp)?;
                body.push(stmt(c::StmtKind::Expr(init), sp));
                body.extend(self.temporary_cleanup(temporary_start, sp)?);
                next = i + 1;
            }
            if next < count {
                body.push(self.default_elements(&saved, name, width, next, count, sp)?);
            }
        } else {
            body.push(stmt(c::StmtKind::Expr(call(
                "__builtin_zero",
                vec![var(&saved, sp), num(count as i32 * width, sp)],
                sp,
            )), sp));
            for (i, arg) in items {
                let expr = match &arg.kind {
                    cpp::ExprKind::Init(values) if values.is_empty() => continue,
                    cpp::ExprKind::Init(values) if values.len() == 1 => &values[0],
                    _ => arg,
                };
                let value = self.expr(expr)?;
                let value = self.coerce(value, inner, sp)?;
                let place = bin("+", var(&saved, sp), num(i as i32 * width, sp), sp);
                body.push(stmt(c::StmtKind::Expr(assign(typed_mem(place, inner, sp), value, sp)?), sp));
            }
        }
        Ok(stmt(c::StmtKind::Block(body), sp))
    }

    fn default_elements(
        &mut self,
        base: &str,
        name: &str,
        width: i32,
        start: usize,
        end: usize,
        sp: Span,
    ) -> Lower<c::Stmt> {
        let index = self.fresh();
        let place = element_address(var(base, sp), &index, width, sp);
        let temporary_start = self.owned_temporaries.len();
        let init = self.construct_into(place, name, vec![], sp)?;
        let mut body = vec![stmt(c::StmtKind::Expr(init), sp)];
        body.extend(self.temporary_cleanup(temporary_start, sp)?);
        Ok(element_loop(index, start, end, body, sp))
    }

    pub(super) fn copy_members(
        &mut self,
        layout: &Layout,
        source: &str,
        constructing: bool,
        sp: Span,
    ) -> Lower<Vec<c::Stmt>> {
        let source_ty = self.lookup(source)?;
        let mut body = vec![];
        if let Some(parent) = &layout.parent {
            let temporary_start = self.owned_temporaries.len();
            body.push(stmt(c::StmtKind::Expr(self.method(
                var("this", sp),
                parent,
                if constructing { "__constructor" } else { "operator=" },
                vec![(var(source, sp), copy_source(parent, &source_ty, false))],
                sp,
            )?.0), sp));
            body.extend(self.temporary_cleanup(temporary_start, sp)?);
        }
        for field in layout.own_fields() {
            let (offset, ty) = &layout.fields[field];
            let dst = bin("+", var("this", sp), num(*offset, sp), sp);
            let src = bin("+", var(source, sp), num(*offset, sp), sp);
            let temporary_start = self.owned_temporaries.len();
            if let Ty::Array(inner, dims) = ty.unqualified() {
                let count = dims.iter().product::<usize>();
                let width = self.byte_size(inner)?;
                if !matches!(inner.unqualified(), Ty::Object(_) | Ty::Closure(_, _)) {
                    body.push(stmt(c::StmtKind::Expr(call(
                        "__builtin_copy_bytes",
                        vec![dst, src, num(count as i32 * width, sp)],
                        sp,
                    )), sp));
                    continue;
                }
                let index = self.fresh();
                let dst = element_address(dst, &index, width, sp);
                let src = element_address(src, &index, width, sp);
                let mut items = self.copy_member(dst, src, inner, constructing, &source_ty, sp)?;
                items.extend(self.temporary_cleanup(temporary_start, sp)?);
                body.push(element_loop(index, 0, count, items, sp));
            } else {
                body.extend(self.copy_member(dst, src, ty, constructing, &source_ty, sp)?);
                body.extend(self.temporary_cleanup(temporary_start, sp)?);
            }
        }
        Ok(body)
    }

    fn copy_member(
        &mut self,
        dst: c::Expr,
        src: c::Expr,
        ty: &Ty,
        constructing: bool,
        source_ty: &Ty,
        sp: Span,
    ) -> Lower<Vec<c::Stmt>> {
        let mut body = vec![];
        let value = if let Ty::Object(name) = ty.unqualified() {
            let args = vec![(src, copy_source(name, source_ty, ty.is_const()))];
            if constructing {
                self.construct_into(dst, name, args, sp)?
            } else {
                self.method(dst, name, "operator=", args, sp)?.0
            }
        } else {
            let dst = typed_mem(dst, ty, sp);
            let mut src = typed_mem(src, ty, sp);
            if matches!(ty.unqualified(), Ty::Closure(_, _)) {
                let copied = self.copy_closure(src, sp)?;
                if constructing {
                    src = copied;
                } else {
                    let saved = self.fresh();
                    body.push(decl(saved.clone(), copied, sp));
                    body.extend(self.destroy(dst.clone(), ty, sp)?);
                    src = var(&saved, sp);
                }
            }
            assign(dst, src, sp)?
        };
        body.push(stmt(c::StmtKind::Expr(value), sp));
        Ok(body)
    }
    pub(super) fn binding(
        &mut self,
        d: &cpp::Decl,
        value: c::Expr,
        t: Ty,
        sp: Span,
    ) -> Lower<Vec<c::Decl>> {
        let Ty::Object(name) = t else { return Err(None) };
        let (base, args) = split(&name);
        let array = base == "std::array";
        let fields = self.layout(&name)?.order;
        let count = if array {
            args[1].parse::<usize>().map_err(|_| None)?
        } else {
            fields.len()
        };
        if d.names.len() != count {
            return Err(None);
        }
        let saved = self.fresh();
        let object = if d.ty.reference.is_some() {
            value
        } else {
            let ty = Ty::Object(name.clone());
            self.lifetimes.last_mut().unwrap().push((var(&saved, sp), ty.clone()));
            self.construct(&name, vec![(value, ty)], sp)?
        };
        let mut declarations = vec![c::Decl {
            scalar: c::Scalar::Int,
            name: saved.clone(),
            span: sp,
            length: None,
            init: Some(vec![object]),
        }];
        for (i, n) in d.names.iter().enumerate() {
            let (x, t) = if array {
                self.method(
                    var(&saved, sp),
                    &name,
                    "operator[]",
                    vec![(num(i as i32, sp), Ty::Int)],
                    sp,
                )?
            } else {
                self.member(var(&saved, sp), Ty::Object(name.clone()), &fields[i], sp)?
            };
            let ty = Ty::reference(t.clone(), cpp::ReferenceKind::Lvalue);
            let init = if matches!(t.unqualified(), Ty::Object(_) | Ty::Array(_, _)) {
                x
            } else {
                address(x, sp)?
            };
            self.vars.last_mut().unwrap().insert(n.clone(), ty.clone());
            declarations.push(c::Decl {
                scalar: ty.scalar(),
                name: n.clone(),
                span: sp,
                length: None,
                init: Some(vec![init]),
            });
        }
        Ok(declarations)
    }
}

fn same_object(ty: &Ty, name: &str) -> bool {
    matches!(ty.unqualified(), Ty::Object(actual) if actual == name)
}

fn copy_source(name: &str, source: &Ty, member_const: bool) -> Ty {
    let ty = Ty::Object(name.into());
    let ty = if member_const || source.referent().is_const() {
        ty.qualified()
    } else {
        ty
    };
    if matches!(source, Ty::Ref(_, cpp::ReferenceKind::Rvalue)) {
        ty.xvalue()
    } else {
        ty
    }
}

fn array_initializers<'a>(
    args: &'a [cpp::Expr],
    dims: &[usize],
    count: usize,
    offset: usize,
    items: &mut Vec<(usize, &'a cpp::Expr)>,
) -> Lower<()> {
    let row = count / dims[0];
    let mut i = 0;
    for arg in args {
        if i >= count {
            return Err(None);
        }
        if dims.len() > 1 && i % row == 0
            && let cpp::ExprKind::Init(args) = &arg.kind
        {
            array_initializers(args, &dims[1..], row, offset + i, items)?;
            i += row;
        } else {
            items.push((offset + i, arg));
            i += 1;
        }
    }
    Ok(())
}

fn element_address(base: c::Expr, index: &str, width: i32, sp: Span) -> c::Expr {
    c::indexed_address(Box::new(base), Box::new(var(index, sp)), width, sp)
}

fn element_loop(
    index: String,
    start: usize,
    end: usize,
    body: Vec<c::Stmt>,
    sp: Span,
) -> c::Stmt {
    stmt(c::StmtKind::For(
        Box::new(decl(index.clone(), num(start as i32, sp), sp)),
        Some(bin("<", var(&index, sp), num(end as i32, sp), sp)),
        Some(e(c::ExprKind::TypedUpdate(1, c::Scalar::Int, Box::new(var(&index, sp)), true), sp)),
        Box::new(stmt(c::StmtKind::Block(body), sp)),
    ), sp)
}
