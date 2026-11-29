#[macro_use]
mod messages;
mod cpp;
mod expression_syntax;
mod lexer;
#[cfg(feature = "lsp")]
pub mod lsp;
mod parser;
mod source;
mod stdlib;
#[cfg(feature = "lsp")]
mod symbols;
mod wasm;

use std::cell::RefCell;

#[derive(Clone, Copy, Debug)]
pub struct Span {
    pub line: usize,
    pub column: usize,
}
#[derive(Debug)]
pub struct Diagnostic {
    pub span: Span,
    pub message: String,
}
pub type Result<T> = std::result::Result<T, Diagnostic>;
pub fn error<T>(span: Span, message: impl Into<String>) -> Result<T> {
    Err(Diagnostic {
        span,
        message: message.into(),
    })
}
#[derive(Clone, Copy, Debug)]
pub enum Language {
    C,
    Cpp,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Locale {
    #[default]
    English,
    Chinese,
}

pub fn compile_source(source: &str, language: Language) -> Result<Vec<u8>> {
    compile_source_localized(source, language, Locale::English)
}

pub fn compile_source_localized(
    source: &str,
    language: Language,
    locale: Locale,
) -> Result<Vec<u8>> {
    messages::with_locale(locale, || compile_inner(source, language, true))
}

#[cfg(feature = "lsp")]
fn check_source_localized(source: &str, language: Language, locale: Locale) -> Result<()> {
    messages::with_locale(locale, || compile_inner(source, language, false).map(|_| ()))
}

fn compile_inner(source: &str, language: Language, emit: bool) -> Result<Vec<u8>> {
    match language {
        Language::C => {
            let unit = source::preprocess(source, Language::C, false)?;
            let result = lexer::from_preprocessed(unit.tokens)
                .and_then(parser::parse)
                .and_then(|unit| wasm::compile_c(unit, emit));
            result.map_err(|diagnostic| unit.origins.diagnostic(diagnostic))
        }
        Language::Cpp => cpp::compile(source, emit),
    }
}

thread_local! { static OUTPUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) }; }

#[unsafe(no_mangle)]
pub extern "C" fn allocate(len: usize) -> *mut u8 {
    let mut bytes = vec![0; len];
    let pointer = bytes.as_mut_ptr();
    std::mem::forget(bytes);
    pointer
}
/// # Safety
/// `ptr` must be a live allocation returned by `allocate(len)`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn release(ptr: *mut u8, len: usize) {
    unsafe { drop(Vec::from_raw_parts(ptr, len, len)) }
}
/// # Safety
/// `ptr` must point to `len` readable bytes in compiler memory.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn compile(ptr: *const u8, len: usize, language: u32) -> u32 {
    unsafe { compile_localized(ptr, len, language, 0) }
}

/// # Safety
/// `ptr` must point to `len` readable bytes in compiler memory.
/// Locale 1 selects Simplified Chinese; other values select English.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn compile_localized(
    ptr: *const u8,
    len: usize,
    language: u32,
    locale: u32,
) -> u32 {
    let locale = if locale == 1 { Locale::Chinese } else { Locale::English };
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
    let result = messages::with_locale(locale, || {
        std::str::from_utf8(bytes)
            .map_err(|_| Diagnostic {
                span: Span { line: 1, column: 1 },
                message: core_message!(SourceNotUtf8),
            })
            .and_then(|source| match language {
                0 => compile_inner(source, Language::C, true),
                1 => compile_inner(source, Language::Cpp, true),
                _ => error(Span { line: 1, column: 1 }, core_message!(UnknownLanguage)),
            })
    });
    let (status, data) = match result {
        Ok(wasm) => (0, wasm),
        Err(d) => (
            1,
            format!(
                "{{\"line\":{},\"column\":{},\"message\":{}}}",
                d.span.line,
                d.span.column,
                quote(&d.message)
            )
            .into_bytes(),
        ),
    };
    OUTPUT.with(|o| *o.borrow_mut() = data);
    status
}
#[unsafe(no_mangle)]
pub extern "C" fn output_ptr() -> *const u8 {
    OUTPUT.with(|o| o.borrow().as_ptr())
}
#[unsafe(no_mangle)]
pub extern "C" fn output_len() -> usize {
    OUTPUT.with(|o| o.borrow().len())
}

#[cfg(feature = "lsp")]
thread_local! {
    static LSP_SERVER: RefCell<lsp::Server> = RefCell::new(lsp::Server::new());
}

/// Accept one UTF-8 JSON-RPC message, writing an array of outbound messages to
/// `output_ptr`/`output_len`. The input remains owned by the caller.
/// Returns 0 to continue, 1 for a clean exit, or 2 for an unsuccessful exit.
///
/// # Safety
/// `ptr` must point to `len` readable bytes in compiler memory.
#[cfg(feature = "lsp")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lsp_receive(ptr: *const u8, len: usize) -> u32 {
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
    let reply = LSP_SERVER.with(|server| server.borrow_mut().receive(bytes));
    OUTPUT.with(|output| {
        *output.borrow_mut() =
            serde_json::to_vec(&reply.messages).expect("JSON-RPC output is serializable");
    });
    match reply.exit {
        None => 0,
        Some(lsp::Exit::Success) => 1,
        Some(lsp::Exit::Failure) => 2,
    }
}
fn quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
