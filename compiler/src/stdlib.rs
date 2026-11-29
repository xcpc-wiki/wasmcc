use crate::{
    Result, Span, error,
    parser::{Function, Scalar},
};
use std::{collections::HashMap, sync::{LazyLock, OnceLock}};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NativeType {
    Scalar(Scalar),
    Pointer(Option<Scalar>, bool),
    VaList,
    Void,
}

impl NativeType {
    pub(crate) fn scalar(self) -> Scalar {
        match self {
            Self::Scalar(scalar) => scalar,
            Self::Pointer(_, _) | Self::VaList | Self::Void => Scalar::Int,
        }
    }
}

pub(crate) struct Declaration {
    pub(crate) name: String,
    pub(crate) result: NativeType,
    pub(crate) parameters: Vec<NativeType>,
    pub(crate) variadic: bool,
    runtime_name: String,
}

impl Declaration {
    pub(crate) fn new(
        runtime_prefix: &str,
        name: String,
        result: NativeType,
        parameters: Vec<NativeType>,
        variadic: bool,
    ) -> Self {
        let runtime_name = format!("{runtime_prefix}{name}");
        Self {
            name,
            result,
            parameters,
            variadic,
            runtime_name,
        }
    }

    pub(crate) fn runtime_name(&self) -> &str {
        &self.runtime_name
    }

    pub(crate) fn check_arity(&self, count: usize, span: Span) -> Result<()> {
        let fixed = self.parameters.len();
        if count < fixed || !self.variadic && count != fixed {
            return error(span, if self.variadic {
                core_message!(LibraryVariadicArity, self.name, fixed, count)
            } else {
                core_message!(LibraryArity, self.name, fixed, count)
            });
        }
        Ok(())
    }
}

struct Library {
    header: &'static str,
    runtime: &'static str,
    prefix: &'static str,
}

const LIBRARIES: &[Library] = &[
    Library {
        header: "#include <stdio.h>\n#include <assert.h>\n",
        runtime: concat!(
            include_str!("runtime/stdio/bigint.c"),
            "\n",
            include_str!("runtime/stdio/format_float.c"),
            "\n",
            include_str!("runtime/stdio/scan_float.c"),
            "\n",
            include_str!("runtime/stdio/io.c"),
            "\n",
            include_str!("runtime/assert/assert.c"),
        ),
        prefix: "__stdio_",
    },
    Library {
        header: include_str!("include/math.h"),
        runtime: include_str!("runtime/math/math.c"),
        prefix: "__math_",
    },
    Library {
        header: include_str!("include/string.h"),
        runtime: include_str!("runtime/string/string.c"),
        prefix: "__string_",
    },
    Library {
        header: include_str!("include/ctype.h"),
        runtime: include_str!("runtime/ctype/ctype.c"),
        prefix: "__ctype_",
    },
    Library {
        header: include_str!("include/stdlib.h"),
        runtime: include_str!("runtime/stdlib/stdlib.c"),
        prefix: "__stdlib_",
    },
];

pub(crate) fn declarations() -> Result<&'static [Declaration]> {
    // Cache declarations, not rendered errors in the first caller's locale.
    static DECLARATIONS: OnceLock<Vec<Declaration>> = OnceLock::new();
    if let Some(declarations) = DECLARATIONS.get() {
        return Ok(declarations);
    }
    let mut declarations = Vec::new();
    for library in LIBRARIES {
        for declaration in crate::cpp::parse_library_declarations(library.header, library.prefix)? {
            if declarations
                .iter()
                .any(|existing: &Declaration| existing.name == declaration.name)
            {
                return error(
                    Span { line: 1, column: 1 },
                    core_message!(DuplicateLibraryDeclaration, declaration.name),
                );
            }
            declarations.push(declaration);
        }
    }
    Ok(DECLARATIONS.get_or_init(|| declarations))
}

pub(crate) fn lookup(name: &str) -> Result<Option<&'static Declaration>> {
    Ok(declarations()?
        .iter()
        .find(|declaration| declaration.name == name))
}

pub(crate) fn is_private(name: &str) -> bool {
    LIBRARIES
        .iter()
        .any(|library| name.starts_with(library.prefix))
}

pub(crate) fn functions() -> &'static [Function] {
    static FUNCTIONS: LazyLock<Vec<Function>> = LazyLock::new(|| {
        compile().unwrap_or_else(|diagnostic| {
            panic!("Invalid built-in runtime at {}:{}: {}", diagnostic.span.line, diagnostic.span.column, diagnostic.message)
        })
    });
    &FUNCTIONS
}

fn compile() -> Result<Vec<Function>> {
    let declarations = declarations()?;
    let mut functions = Vec::new();
    for library in LIBRARIES {
        let mut native = crate::cpp::compile_runtime(library.runtime)?;
        for function in &native {
            if !function.name.starts_with(library.prefix) {
                return error(
                    function.span,
                    core_message!(LibraryPrivatePrefix),
                );
            }
        }
        functions.append(&mut native);
    }
    let mut definitions = HashMap::new();
    for function in &functions {
        if definitions
            .insert(function.name.as_str(), function)
            .is_some()
        {
            return error(function.span, core_message!(DuplicateNativeDefinition));
        }
    }
    for declaration in declarations {
        let Some(function) = definitions.get(declaration.runtime_name()) else {
            return error(
                Span { line: 1, column: 1 },
                core_message!(MissingNativeDefinition, declaration.name),
            );
        };
        let compatible = function.is_void == (declaration.result == NativeType::Void)
            && function.scalar == declaration.result.scalar()
            && function.variadic == declaration.variadic
            && function.params.len() == declaration.parameters.len()
            && function
                .params
                .iter()
                .zip(&declaration.parameters)
                .all(|(actual, expected)| actual.scalar == expected.scalar());
        if !compatible {
            return error(
                function.span,
                core_message!(IncompatibleNativeDefinition, declaration.name),
            );
        }
    }
    Ok(functions)
}
