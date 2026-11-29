use super::*;
use crate::{
    parser::Scalar,
    stdlib::{Declaration, NativeType},
};

/// Read trusted library interfaces without introducing prototypes into the user AST.
pub(super) fn parse(tokens: Vec<Token>, runtime_prefix: &str) -> Result<Vec<Declaration>> {
    let mut parser = Parser::bare(tokens)?;
    let mut declarations = Vec::new();
    let mut names = HashSet::new();
    while parser.peek().kind != 4 {
        if parser.take("typedef") {
            let ty = parser.ty()?;
            let name = parser.identifier()?.text;
            parser.expect(";")?;
            parser.aliases.insert(name, ty.spelling());
            continue;
        }
        let span = parser.peek().span;
        let result = declaration_type(&mut parser)?;
        let name = parser.identifier()?.text;
        if !names.insert(name.clone()) {
            return error(span, cpp_message!(DuplicateLibraryDeclaration, name));
        }
        parser.expect("(")?;
        let mut parameters = Vec::new();
        let mut variadic = false;
        if parser.is("void")
            && parser
                .tokens
                .get(parser.pos + 1)
                .is_some_and(|token| token.text == ")")
        {
            parser.next();
            parser.expect(")")?;
        } else if !parser.take(")") {
            loop {
                if parser.take("...") {
                    if parameters.is_empty() {
                        return error(
                            span,
                            cpp_message!(VariadicLibraryFixedParam),
                        );
                    }
                    variadic = true;
                    parser.expect(")")?;
                    break;
                }
                let ty = declaration_type(&mut parser)?;
                if ty == NativeType::Void {
                    return error(span, cpp_message!(VoidLibraryParam));
                }
                parameters.push(ty);
                parser.identifier()?;
                if parser.take(")") {
                    break;
                }
                parser.expect(",")?;
            }
        }
        // Bodies, defaults, arrays, references and additional declarators are not interfaces.
        parser.expect(";")?;
        declarations.push(Declaration::new(
            runtime_prefix,
            name,
            result,
            parameters,
            variadic,
        ));
    }
    Ok(declarations)
}

fn declaration_type(parser: &mut Parser) -> Result<NativeType> {
    let start = parser.pos;
    let span = parser.peek().span;
    let ty = parser.ty()?;
    let tokens = &parser.tokens[start..parser.pos];
    if ty.reference.is_some()
        || tokens.iter().any(|token| {
            !matches!(
                token.text.as_str(),
                "const"
                    | "signed"
                    | "unsigned"
                    | "short"
                    | "long"
                    | "int"
                    | "char"
                    | "bool"
                    | "float"
                    | "double"
                    | "va_list"
                    | "void"
                    | "__builtin_va_list"
                    | "*"
            ) && !parser.aliases.contains_key(&token.text)
        })
    {
        return error(span, cpp_message!(UnsupportedLibraryDeclarationType));
    }
    if let Some(pointee) = ty.unqualified_name().strip_suffix('*') {
        let constant = Type::strip_const(pointee).is_some();
        let pointee = Type::strip_const(pointee).unwrap_or(pointee);
        let scalar = if pointee == "void" {
            None
        } else {
            Some(scalar(&Type::new(pointee), span)?)
        };
        return Ok(NativeType::Pointer(scalar, constant));
    }
    Ok(match ty.unqualified_name() {
        "void" => NativeType::Void,
        "__builtin_va_list" => NativeType::VaList,
        _ => NativeType::Scalar(scalar(&ty, span)?),
    })
}

fn scalar(ty: &Type, span: Span) -> Result<Scalar> {
    Scalar::from_name(ty.unqualified_name()).ok_or_else(|| crate::Diagnostic {
        span,
        message: cpp_message!(LibraryDeclarationTypes),
    })
}
