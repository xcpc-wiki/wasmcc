use super::*;

#[derive(Clone)]
pub(super) struct Callable {
    pub name: String,
    pub signature: Signature,
    pub result: String,
    pub variadic: bool,
    pub span: Option<Span>,
    result_range: Option<std::ops::Range<usize>>,
    pointers: usize,
    reference: Option<parser::ReferenceKind>,
}

impl Callable {
    pub fn automatic(&self) -> bool {
        self.result_range.is_some()
    }

    pub fn deduce(&mut self, result: &str) {
        let Some(range) = &mut self.result_range else {
            return;
        };
        let mut replacement = result;
        if let Some(kind) = self.reference {
            let Some(value) = replacement.strip_suffix(kind.suffix()) else {
                return;
            };
            replacement = value;
        }
        for _ in 0..self.pointers {
            let Some(value) = replacement.strip_suffix('*') else {
                return;
            };
            replacement = value;
        }
        let start = range.start;
        self.signature
            .label
            .replace_range(range.clone(), replacement);
        self.signature.parameter_start =
            self.signature.parameter_start - range.len() + replacement.len();
        *range = start..start + replacement.len();
        self.result = result.into();
    }
}

pub(super) fn public(name: &str) -> bool {
    !name.starts_with("__") && !name.starts_with('~') && !name.starts_with("operator")
}

pub(super) fn unqualified(name: &str) -> &str {
    let mut depth = 0usize;
    let mut start = 0;
    let mut previous_colon = false;
    for (index, character) in name.char_indices() {
        match character {
            '<' | '(' | '[' => depth += 1,
            '>' | ')' | ']' => depth = depth.saturating_sub(1),
            ':' if depth == 0 && previous_colon => start = index + 1,
            _ => {}
        }
        previous_colon = character == ':' && depth == 0;
    }
    &name[start..]
}

pub(super) fn template_parts(name: &str) -> (&str, Vec<String>) {
    let Some(open) = name.find('<') else {
        return (name, Vec::new());
    };
    let Some(close) = name.rfind('>') else {
        return (name, Vec::new());
    };
    let mut depth = 0usize;
    let mut start = open + 1;
    let mut args = Vec::new();
    for (index, c) in name
        .char_indices()
        .take_while(|(index, _)| *index < close)
        .skip_while(|(index, _)| *index <= open)
    {
        match c {
            '<' | '(' | '[' => depth += 1,
            '>' | ')' | ']' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                args.push(name[start..index].trim().into());
                start = index + 1;
            }
            _ => {}
        }
    }
    if start < close {
        args.push(name[start..close].trim().into());
    }
    (&name[..open], args)
}

fn type_text(ty: &parser::Type, bindings: &HashMap<String, String>) -> String {
    let mut text = super::super::templates::substitute(&ty.name, bindings);
    if let Some(kind) = ty.reference {
        text.push(' ');
        text.push_str(kind.suffix());
    }
    text
}

pub(super) fn render_expr(expr: &Expr) -> String {
    match &expr.kind {
        ExprKind::Literal(value, ty) if ty == "string" => format!("{value:?}"),
        ExprKind::Literal(value, _) | ExprKind::Var(value) => value.clone(),
        ExprKind::Construct(name, args) => format!(
            "{name}({})",
            args.iter().map(render_expr).collect::<Vec<_>>().join(", ")
        ),
        ExprKind::Call(callee, args) => format!(
            "{}({})",
            render_expr(callee),
            args.iter().map(render_expr).collect::<Vec<_>>().join(", ")
        ),
        ExprKind::Unary(op, value) => format!("{op}{}", render_expr(value)),
        ExprKind::Binary(op, left, right) => {
            format!("{} {op} {}", render_expr(left), render_expr(right))
        }
        ExprKind::Member(value, name) => format!("{}.{name}", render_expr(value)),
        ExprKind::Index(value, index) => format!("{}[{}]", render_expr(value), render_expr(index)),
        ExprKind::Init(args) => format!(
            "{{{}}}",
            args.iter().map(render_expr).collect::<Vec<_>>().join(", ")
        ),
        ExprKind::Cast(kind, ty, value) => match kind {
            parser::CastKind::CStyle => format!("({}){}", ty.spelling(), render_expr(value)),
            parser::CastKind::Static => format!("static_cast<{}>({})", ty.spelling(), render_expr(value)),
        },
        ExprKind::SizeOfType(ty) => format!("sizeof({})", ty.name),
        ExprKind::SizeOf(value) => format!("sizeof({})", render_expr(value)),
        ExprKind::Conditional(a, b, c) => format!(
            "{} ? {} : {}",
            render_expr(a),
            render_expr(b),
            render_expr(c)
        ),
        ExprKind::VaArg(value, ty) => format!("va_arg({}, {})", render_expr(value), ty.name),
        ExprKind::Lambda(..) => "[](...) { ... }".into(),
    }
}

pub(super) fn source_function(
    function: &parser::Function,
    owner: Option<&str>,
    bindings: &HashMap<String, String>,
    query: &query::Query<'_>,
) -> Callable {
    render_function(function, owner, bindings, Some(query))
}

fn render_function(
    function: &parser::Function,
    owner: Option<&str>,
    bindings: &HashMap<String, String>,
    query: Option<&query::Query<'_>>,
) -> Callable {
    let name = unqualified(&function.name).to_string();
    let mut parameters: Vec<String> = function
        .params
        .iter()
        .enumerate()
        .map(|(index, param)| {
            let default = param.init.first().or_else(|| {
                query.and_then(|query| query.parameter_default(function, owner, index))
            });
            if let Some(mut spelling) = query.and_then(|query| query.parameter_spelling(param)) {
                if let Some(default) = default {
                    spelling.push_str(" = ");
                    spelling.push_str(&render_expr(default));
                }
                return super::super::templates::substitute(&spelling, bindings);
            }
            let mut text = type_text(&param.ty, bindings);
            if let Some(name) = param.names.first() {
                if !name.is_empty() {
                    text.push(' ');
                    text.push_str(name);
                }
            }
            for dim in &param.dims {
                text.push_str(&format!("[{}]", render_expr(dim)));
            }
            if let Some(default) = default {
                text.push_str(" = ");
                text.push_str(&super::super::templates::substitute(
                    &render_expr(default),
                    bindings,
                ));
            }
            text
        })
        .collect();
    if function.variadic {
        parameters.push("...".into());
    }
    let mut qualified =
        owner.map_or_else(|| function.name.clone(), |owner| format!("{owner}::{name}"));
    let arguments: Vec<_> = function
        .generics
        .iter()
        .map_while(|generic| bindings.get(generic).map(String::as_str))
        .collect();
    if !arguments.is_empty() {
        qualified.push_str(&format!("<{}>", arguments.join(", ")));
    }
    let generics: Vec<_> = function
        .generics
        .iter()
        .zip(&function.defaults)
        .filter(|(name, _)| !bindings.contains_key(*name))
        .map(|(name, default)| {
            default.as_ref().map_or_else(
                || format!("class {name}"),
                |value| format!("class {name} = {value}"),
            )
        })
        .collect();
    let prefix = if generics.is_empty() {
        String::new()
    } else {
        format!("template <{}> ", generics.join(", "))
    };
    let constructor =
        owner.is_some_and(|owner| unqualified(owner).split('<').next() == Some(name.as_str()));
    let result_text = query
        .and_then(|query| query.return_spelling(function))
        .map(|text| super::super::templates::substitute(&text, bindings))
        .unwrap_or_else(|| {
            if constructor {
                String::new()
            } else {
                type_text(&function.result, bindings)
            }
        });
    let suffix = query
        .and_then(|query| query.function_suffix(function))
        .unwrap_or_default();
    let separator = if result_text.is_empty() {
        ""
    } else {
        query.map_or(" ", |query| query.name_separator(function))
    };
    let parameter_text = parameters.join(", ");
    let parameter_text =
        if parameters.is_empty() && query.is_some_and(|query| query.void_parameters(function)) {
            "void"
        } else {
            &parameter_text
        };
    let parameter_start = prefix.len() + result_text.len() + separator.len() + qualified.len() + 1;
    let label = format!("{prefix}{result_text}{separator}{qualified}({parameter_text}){suffix}");
    Callable {
        name,
        signature: Signature { label, parameter_start, parameters },
        result: super::super::templates::substitute(&function.result.name, bindings),
        variadic: function.variadic,
        span: query.map(|_| function.span),
        result_range: (function.result.name.trim_end_matches('*') == "auto").then(|| {
            let start = result_text.find("auto").unwrap_or(0);
            prefix.len() + start..prefix.len() + start + "auto".len()
        }),
        pointers: function.result.name.len() - function.result.name.trim_end_matches('*').len(),
        reference: function.result.reference,
    }
}

pub(super) fn members(
    ty: &str,
    name: Option<&str>,
    prefix: &str,
    query: &query::Query<'_>,
) -> Vec<Callable> {
    let program = query.program;
    let metadata = query.metadata;
    let (name, method_args) = name
        .map(template_parts)
        .map_or((None, Vec::new()), |(base, args)| (Some(base), args));
    let mut ty = std::borrow::Cow::Borrowed(ty);
    let mut visited = std::collections::HashSet::new();
    let mut template_depth = 0;
    let mut result = Vec::new();
    loop {
        let receiver = ty.trim().trim_end_matches('&').trim_end_matches('*').trim();
        let receiver = receiver
            .strip_prefix("const ")
            .unwrap_or(receiver)
            .trim_start_matches("::");
        let (base, args) = template_parts(receiver);
        let Some(class) = program.classes.iter().find(|class| class.name == base) else {
            break;
        };
        if visited.contains(&ty) {
            break;
        }
        if !class.generics.is_empty() {
            if template_depth == super::super::lower::MAX_TEMPLATE_DEPTH {
                break;
            }
            template_depth += 1;
        }
        let mut bindings = HashMap::new();
        for (index, generic) in class.generics.iter().enumerate() {
            if let Some(value) = args
                .get(index)
                .cloned()
                .or_else(|| class.defaults.get(index).and_then(Clone::clone))
            {
                bindings.insert(
                    generic.clone(),
                    super::super::templates::substitute(&value, &bindings),
                );
            }
        }
        let constructor = base.rsplit("::").next().unwrap_or(base);
        result.extend(
            class
                .methods
                .iter()
                .filter(|method| {
                    let member = method.name.rsplit("::").next().unwrap_or(&method.name);
                    public(member)
                        && member != constructor
                        && name.map_or_else(|| member.starts_with(prefix), |name| member == name)
                        && !private_method(metadata, class, method)
                })
                .map(|method| {
                    if method_args.is_empty() {
                        query.function(method, Some(receiver), &bindings)
                    } else {
                        let mut bindings = bindings.clone();
                        bindings.extend(
                            method
                                .generics
                                .iter()
                                .cloned()
                                .zip(method_args.iter().cloned()),
                        );
                        query.function(method, Some(receiver), &bindings)
                    }
                }),
        );
        let Some(base) = &class.base else {
            break;
        };
        let parent = super::super::templates::substitute(&base.name, &bindings);
        visited.insert(ty);
        ty = std::borrow::Cow::Owned(parent);
    }
    result
}

fn private_method(
    metadata: &parser::SymbolMetadata,
    class: &parser::Class,
    method: &parser::Function,
) -> bool {
    let private = |function: &parser::Function| {
        metadata
            .private_methods
            .contains(&(function.span.line, function.span.column))
    };
    private(method)
        || metadata
            .callable_declarations
            .iter()
            .any(|(declaration, owner)| {
                owner.as_deref() == Some(class.name.as_str())
                    && declaration.name == method.name
                    && declaration.generics == method.generics
                    && declaration.variadic == method.variadic
                    && declaration.params.len() == method.params.len()
                    && declaration
                        .params
                        .iter()
                        .zip(&method.params)
                        .all(|(left, right)| {
                            left.ty.parameter_name() == right.ty.parameter_name()
                                && left.ty.reference == right.ty.reference
                        })
                    && private(declaration)
            })
}
