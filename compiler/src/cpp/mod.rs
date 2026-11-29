#[cfg(feature = "lsp")]
pub(crate) mod function_hints;
#[cfg(feature = "lsp")]
pub(crate) mod operator_hints;
pub(crate) mod headers;
mod literals;
pub(crate) use literals::{NumberValue, float_scalar, integer_literal, number_type, number_value};
mod lower;
mod parser;
#[cfg(feature = "lsp")]
pub(crate) mod symbols;
mod templates;
pub(crate) mod token;
#[cfg(feature = "lsp")]
pub(crate) mod type_queries;
use crate::Result;
pub(crate) use lower::compile_runtime;
pub(crate) use parser::parse_library_declarations;
pub(crate) use parser::parse_runtime;
#[cfg(feature = "lsp")]
pub(crate) use token::scan as scan_source;
pub(crate) fn compile(source: &str, emit: bool) -> Result<Vec<u8>> {
    let unit = crate::source::preprocess(source, crate::Language::Cpp, false)?;
    let result = parser::parse(unit.tokens).and_then(|program| lower::compile(&program, emit));
    result.map_err(|diagnostic| unit.origins.diagnostic(diagnostic))
}
