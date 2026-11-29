use super::{Hover, offset, parser, selected};
use crate::{Span, symbols::SourceRange};
use std::collections::HashMap;

#[cfg(test)]
mod tests;

/// Class hovers use grammar-recorded type occurrences, never a lexical name search.
pub(crate) fn hover(source: &str, position: Span) -> Option<Hover> {
    let prepared = super::super::symbols::Prepared::new(source)?;
    let program = &prepared.program;
    let metadata = &prepared.metadata;
    let tokens = &prepared.unit.tokens;
    let position = prepared.unit.origins.from_main(position)?;
    let index = selected(tokens, position)?;
    let token = &tokens[index];
    let range = SourceRange {
        span: token.span,
        length: token.source_length,
    };
    let end = Span {
        line: range.span.line,
        column: range.span.column + range.length,
    };
    if &prepared.unit.text
        [offset(&prepared.unit.text, range.span)?..offset(&prepared.unit.text, end)?]
        != token.text
    {
        return None;
    }
    let mut occurrences = metadata
        .type_occurrences
        .iter()
        .filter(|item| item.token == index);
    let occurrence = occurrences.next()?;
    if occurrences.any(|item| item.name != occurrence.name) {
        return None;
    }
    let (class, declaration, bindings) = find_class(&occurrence.name, program, metadata)?;
    Some(Hover {
        range: prepared.main_range(range)?,
        declaration: render(&occurrence.name, class, declaration, &bindings),
    })
}

fn find_class<'a>(
    name: &str,
    program: &'a parser::Program,
    metadata: &'a parser::SymbolMetadata,
) -> Option<(
    &'a parser::Class,
    &'a parser::ClassDeclaration,
    HashMap<String, String>,
)> {
    let classes: HashMap<_, _> = program
        .classes
        .iter()
        .map(|class| (class.name.as_str(), (class, metadata)))
        .collect();
    let (base, mut args) = super::super::lower::split(name);
    let primary = classes.get(base).map(|(class, _)| *class)?;
    let normalized;
    let name = if name.contains('<') && args.len() < primary.generics.len() {
        let mut bindings: HashMap<_, _> =
            primary.generics.iter().cloned().zip(args.iter().cloned()).collect();
        for (index, generic) in primary.generics.iter().enumerate().skip(args.len()) {
            let value = substitute(primary.defaults.get(index)?.as_ref()?, &bindings);
            bindings.insert(generic.clone(), value.clone());
            args.push(value);
        }
        normalized = format!("{base}<{}>", args.join(","));
        normalized.as_str()
    } else {
        name
    };
    let selection = super::super::lower::select_class(
        Some(primary),
        classes
            .values()
            .map(|(class, _)| *class)
            .filter(|class| class.name != base && class.name.split('<').next() == Some(base)),
        name,
        &args,
    )
    .ok()??;
    let class = selection.definition;
    let metadata = classes.get(class.name.as_str())?.1;
    Some((
        class,
        metadata.class_declarations.get(&class.name)?,
        selection.bindings,
    ))
}

fn render(
    name: &str,
    class: &parser::Class,
    declaration: &parser::ClassDeclaration,
    bindings: &HashMap<String, String>,
) -> String {
    let display_name = if !name.contains('<') && !class.generics.is_empty() {
        format!("{}<{}>", class.name, class.generics.join(", "))
    } else {
        name.to_string()
    };
    let mut result = format!("{} {display_name}", declaration.kind);
    if let (Some(base), Some(access)) = (&class.base, declaration.base_access) {
        result.push_str(&format!(" : {access} {}", substitute(&base.name, bindings)));
    }
    if !declaration.definition {
        result.push(';');
        return result;
    }
    result.push_str(" {\n");
    if declaration.kind == "class"
        && (!declaration.fields.is_empty() || !declaration.methods.is_empty())
    {
        result.push_str("public:\n");
    }
    for spelling in &declaration.fields {
        result.push_str("  ");
        result.push_str(&tokens_text(spelling, bindings));
        result.push_str(";\n");
    }
    let mut methods: Vec<_> = declaration.methods.iter().collect();
    methods.sort_by_key(|(span, _)| **span);
    for (_, (name, spelling)) in methods {
        if name
            .rsplit("::")
            .next()
            .is_some_and(|name| name.starts_with("__"))
        {
            continue;
        }
        result.push_str("  ");
        result.push_str(&tokens_text(spelling, bindings));
        result.push_str(";\n");
    }
    result.push_str("};");
    result
}

fn substitute(text: &str, bindings: &HashMap<String, String>) -> String {
    super::super::templates::substitute(text, bindings)
}

fn tokens_text(tokens: &[String], bindings: &HashMap<String, String>) -> String {
    let mut result = String::new();
    let mut previous = "";
    for token in tokens {
        let tight_before = matches!(
            token.as_str(),
            "::" | ">" | ">>" | "," | ";" | ")" | "]" | "(" | "[" | "<"
        );
        let tight_after = matches!(previous, "::" | "<" | "(" | "[" | "~");
        if !result.is_empty() && !tight_before && !tight_after {
            result.push(' ');
        }
        if token.starts_with('"') || token.starts_with('\'') {
            result.push_str(token);
        } else {
            result.push_str(&substitute(token, bindings));
        }
        previous = token;
    }
    result
}
