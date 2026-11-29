//! LSP diagnostics and source navigation shared by native and Wasm transports.
//! This module never executes compiled programs or owns transport resources.

use crate::{Language, Locale, Span, check_source_localized};
use serde_json::{Value, json};
use std::collections::HashMap;

mod hints;

#[cfg(not(target_arch = "wasm32"))]
pub mod stdio;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exit {
    Success,
    Failure,
}

#[derive(Debug, Default)]
pub struct Reply {
    pub messages: Vec<Value>,
    pub exit: Option<Exit>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    New,
    Initializing,
    Ready,
    Shutdown,
    Exited(Exit),
}

struct Document {
    language_id: String,
    version: i32,
    text: String,
}

pub struct Server {
    state: State,
    documents: HashMap<String, Document>,
    hover_markdown: bool,
    signature_support: hints::SignatureSupport,
    locale: Locale,
}

impl Default for Server {
    fn default() -> Self {
        Self::new()
    }
}

impl Server {
    pub fn new() -> Self {
        Self {
            state: State::New,
            documents: HashMap::new(),
            hover_markdown: false,
            signature_support: hints::SignatureSupport::default(),
            locale: Locale::English,
        }
    }

    /// Process exactly one JSON-RPC message, not a Content-Length frame.
    /// Invalid notifications do not elicit responses. JSON-RPC batches are not
    /// part of LSP and are rejected as invalid requests.
    pub fn receive(&mut self, bytes: &[u8]) -> Reply {
        if let State::Exited(exit) = self.state {
            return Reply {
                messages: vec![],
                exit: Some(exit),
            };
        }
        let value: Value = match serde_json::from_slice(bytes) {
            Ok(value) => value,
            Err(_) => return response_error(Value::Null, -32700, "Parse error"),
        };
        let Some(object) = value.as_object() else {
            return response_error(Value::Null, -32600, "Invalid Request");
        };
        let id = object.get("id");
        if object.get("jsonrpc").and_then(Value::as_str) != Some("2.0")
            || !object.get("method").is_some_and(Value::is_string)
            || id.is_some_and(|id| !(id.is_null() || id.is_string() || id.as_i64().is_some()))
        {
            return response_error(Value::Null, -32600, "Invalid Request");
        }
        let method = object["method"].as_str().unwrap();
        let params = object.get("params").unwrap_or(&Value::Null);
        if method == "exit" && id.is_none() {
            let exit = if self.state == State::Shutdown {
                Exit::Success
            } else {
                Exit::Failure
            };
            self.state = State::Exited(exit);
            self.documents.clear();
            return Reply {
                messages: vec![],
                exit: Some(exit),
            };
        }
        if method == "initialize" {
            let Some(id) = id else {
                return Reply::default();
            };
            if self.state != State::New {
                return response_error(id.clone(), -32600, "Server is already initialized");
            }
            if !params.is_object() {
                return response_error(id.clone(), -32602, "Invalid params");
            }
            self.state = State::Initializing;
            self.locale = params
                .get("locale")
                .and_then(Value::as_str)
                .or_else(|| {
                    params.pointer("/initializationOptions/locale").and_then(Value::as_str)
                })
                .and_then(|locale| locale.split('-').next())
                .filter(|language| language.eq_ignore_ascii_case("zh"))
                .map_or(Locale::English, |_| Locale::Chinese);
            self.hover_markdown = params
                .pointer("/capabilities/textDocument/hover/contentFormat")
                .and_then(Value::as_array)
                .and_then(|formats| {
                    formats.iter().find_map(|format| match format.as_str() {
                        Some("markdown") => Some(true),
                        Some("plaintext") => Some(false),
                        _ => None,
                    })
                })
                .unwrap_or(false);
            self.signature_support = hints::SignatureSupport::from_initialize(params);
            return response_result(
                id.clone(),
                json!({
                    "capabilities": {
                        "positionEncoding": "utf-16",
                        "definitionProvider": true,
                        "hoverProvider": true,
                        "documentHighlightProvider": true,
                        "referencesProvider": true,
                        "completionProvider": { "resolveProvider": false, "triggerCharacters": [".", ">", ":"] },
                        "signatureHelpProvider": { "triggerCharacters": ["(", ","], "retriggerCharacters": [")"] },
                        "semanticTokensProvider": {
                            "legend": {
                                "tokenTypes": crate::symbols::SEMANTIC_TOKEN_TYPES,
                                "tokenModifiers": []
                            },
                            "full": true
                        },
                        "textDocumentSync": { "openClose": true, "change": 1 }
                    },
                    "serverInfo": { "name": "wasm-cc-lsp", "version": env!("CARGO_PKG_VERSION") }
                }),
            );
        }
        if method == "initialized" && id.is_none() && self.state == State::Initializing {
            if params.is_object() || params.is_null() {
                self.state = State::Ready;
            }
            return Reply::default();
        }
        if matches!(self.state, State::New | State::Initializing) {
            return request_error(id, -32002, "Server not initialized");
        }
        if self.state == State::Shutdown {
            return request_error(id, -32600, "Server has shut down");
        }
        match method {
            "shutdown" => {
                let Some(id) = id else {
                    return Reply::default();
                };
                if !params.is_null() {
                    return response_error(id.clone(), -32602, "Invalid params");
                }
                self.state = State::Shutdown;
                self.documents.clear();
                response_result(id.clone(), Value::Null)
            }
            "textDocument/didOpen" if id.is_none() => self.open(params),
            "textDocument/didChange" if id.is_none() => self.change(params),
            "textDocument/didClose" if id.is_none() => self.close(params),
            "textDocument/semanticTokens/full" if id.is_some() => {
                self.semantic_tokens(id.unwrap(), params)
            }
            "textDocument/definition"
            | "textDocument/hover"
            | "textDocument/documentHighlight"
            | "textDocument/references"
            | "textDocument/completion"
            | "textDocument/signatureHelp"
                if id.is_some() =>
            {
                self.symbol(id.unwrap(), params, method)
            }
            _ => request_error(id, -32601, "Method not found"),
        }
    }

    /// EOF is clean only after the client has requested shutdown.
    pub fn eof_exit(&self) -> Exit {
        match self.state {
            State::Shutdown | State::Exited(Exit::Success) => Exit::Success,
            _ => Exit::Failure,
        }
    }

    fn open(&mut self, params: &Value) -> Reply {
        let Some(document) = params.get("textDocument") else {
            return Reply::default();
        };
        let (Some(uri), Some(language_id), Some(version), Some(text)) = (
            document.get("uri").and_then(Value::as_str),
            document.get("languageId").and_then(Value::as_str),
            document.get("version").and_then(version),
            document.get("text").and_then(Value::as_str),
        ) else {
            return Reply::default();
        };
        if self.documents.contains_key(uri) {
            return Reply::default();
        }
        let document = Document {
            language_id: language_id.to_owned(),
            version,
            text: text.to_owned(),
        };
        let reply = publish(uri, &document, self.locale);
        self.documents.insert(uri.to_owned(), document);
        reply
    }

    fn change(&mut self, params: &Value) -> Reply {
        let Some(uri) = params.pointer("/textDocument/uri").and_then(Value::as_str) else {
            return Reply::default();
        };
        let Some(new_version) = params.pointer("/textDocument/version").and_then(version) else {
            return Reply::default();
        };
        let Some(document) = self.documents.get_mut(uri) else {
            return Reply::default();
        };
        if new_version <= document.version {
            return Reply::default();
        }
        let Some(changes) = params.get("contentChanges").and_then(Value::as_array) else {
            return Reply::default();
        };
        if changes.is_empty()
            || changes.iter().any(|change| {
                !change.is_object()
                    || change.get("range").is_some()
                    || change.get("rangeLength").is_some()
                    || !change.get("text").is_some_and(Value::is_string)
            })
        {
            return Reply::default();
        }
        // Multiple full replacements are sequential; only the last survives.
        document.text.clear();
        document
            .text
            .push_str(changes.last().unwrap()["text"].as_str().unwrap());
        document.version = new_version;
        publish(uri, document, self.locale)
    }

    fn close(&mut self, params: &Value) -> Reply {
        let Some(uri) = params.pointer("/textDocument/uri").and_then(Value::as_str) else {
            return Reply::default();
        };
        let Some(document) = self.documents.remove(uri) else {
            return Reply::default();
        };
        publication(json!({ "uri": uri, "version": document.version, "diagnostics": [] }))
    }

    fn semantic_tokens(&self, id: &Value, params: &Value) -> Reply {
        let Some(uri) = params.pointer("/textDocument/uri").and_then(Value::as_str) else {
            return response_error(id.clone(), -32602, "Invalid params");
        };
        let result = self.documents.get(uri).and_then(|document| {
            let language = match document.language_id.as_str() {
                "c" => Language::C,
                "cpp" => Language::Cpp,
                _ => return None,
            };
            let tokens = crate::symbols::semantic_tokens(&document.text, language);
            Some(json!({ "data": semantic_data(&document.text, tokens) }))
        });
        response_result(id.clone(), result.unwrap_or(Value::Null))
    }

    fn symbol(&self, id: &Value, params: &Value, method: &str) -> Reply {
        let Some(uri) = params.pointer("/textDocument/uri").and_then(Value::as_str) else {
            return response_error(id.clone(), -32602, "Invalid params");
        };
        let coordinate = |value: Option<&Value>| {
            let value = u32::try_from(value?.as_u64()?).ok()?;
            (value <= i32::MAX as u32).then_some(value as usize)
        };
        let (Some(line), Some(character)) = (
            coordinate(params.pointer("/position/line")),
            coordinate(params.pointer("/position/character")),
        ) else {
            return response_error(id.clone(), -32602, "Invalid params");
        };
        let include_declarations = if method == "textDocument/references" {
            let Some(include) = params
                .pointer("/context/includeDeclaration")
                .and_then(Value::as_bool)
            else {
                return response_error(id.clone(), -32602, "Invalid params");
            };
            include
        } else {
            true
        };
        let result = self.documents.get(uri).and_then(|document| {
            let language = match document.language_id.as_str() {
                "c" => Language::C,
                "cpp" => Language::Cpp,
                _ => return None,
            };
            let position = source_position(&document.text, line, character)?;
            if method == "textDocument/signatureHelp" {
                return hints::signature_help(
                    &document.text,
                    language,
                    position,
                    self.signature_support,
                );
            }
            if method == "textDocument/completion" {
                let completion = hints::completion(&document.text, language, position)?;
                let range = symbol_range(&document.text, &completion.range)?;
                let items: Vec<_> = completion
                    .items
                    .into_iter()
                    .map(|item| {
                        let mut value = json!({
                            "label": item.label,
                            "kind": item.kind,
                            "textEdit": { "range": range, "newText": item.label }
                        });
                        if let Some(detail) = item.detail {
                            value["detail"] = json!(detail);
                        }
                        value
                    })
                    .collect();
                return Some(json!({ "isIncomplete": true, "items": items }));
            }
            if matches!(
                method,
                "textDocument/documentHighlight" | "textDocument/references"
            ) {
                let ranges = crate::symbols::occurrences(
                    &document.text,
                    language,
                    position,
                    include_declarations,
                );
                return Some(Value::Array(
                    ranges
                        .iter()
                        .filter_map(|range| {
                            let range = symbol_range(&document.text, range)?;
                            Some(if method == "textDocument/references" {
                                json!({ "uri": uri, "range": range })
                            } else {
                                json!({ "range": range, "kind": 1 })
                            })
                        })
                        .collect(),
                ));
            }
            if method == "textDocument/hover" {
                return crate::messages::with_locale(self.locale, || {
                    hints::hover(&document.text, language, position, self.hover_markdown)
                });
            }
            let symbol = crate::symbols::find(&document.text, language, position)?;
            Some(json!({
                "uri": uri,
                "range": symbol_range(&document.text, &symbol.definition)?
            }))
        });
        response_result(id.clone(), result.unwrap_or(Value::Null))
    }
}

fn symbol_range(source: &str, range: &crate::symbols::SourceRange) -> Option<Value> {
    let line = range.span.line.checked_sub(1)?;
    let mut chars = source_line(source, line)?.chars();
    let column = range.span.column.checked_sub(1)?;
    let start = (0..column).try_fold(0, |offset, _| {
        chars.next().map(|scalar| offset + scalar.len_utf16())
    })?;
    let end = (0..range.length).try_fold(start, |offset, _| {
        chars.next().map(|scalar| offset + scalar.len_utf16())
    })?;
    Some(json!({
        "start": { "line": line, "character": start },
        "end": { "line": line, "character": end }
    }))
}

/// Convert sorted scalar ranges in one forward pass through the source.
fn semantic_data(source: &str, tokens: Vec<crate::symbols::SemanticToken>) -> Vec<u32> {
    let mut data = Vec::with_capacity(tokens.len() * 5);
    let mut chars = source.chars();
    let (mut line, mut column, mut utf16) = (1usize, 1usize, 0usize);
    let (mut previous_line, mut previous_start) = (0usize, 0usize);
    for token in tokens {
        let target = (token.range.span.line, token.range.span.column);
        if target < (line, column) {
            continue;
        }
        while (line, column) < target {
            let Some(character) = chars.next() else {
                return data;
            };
            if character == '\n' {
                line += 1;
                column = 1;
                utf16 = 0;
            } else {
                column += 1;
                utf16 += character.len_utf16();
            }
        }
        if (line, column) != target {
            continue;
        }
        let start = utf16;
        for _ in 0..token.range.length {
            let Some(character) = chars.next() else {
                return data;
            };
            if character == '\n' || character == '\r' {
                return data;
            }
            utf16 += character.len_utf16();
            column += 1;
        }
        let current_line = line - 1;
        let delta_line = current_line - previous_line;
        data.extend([
            delta_line as u32,
            if delta_line == 0 {
                (start - previous_start) as u32
            } else {
                start as u32
            },
            (utf16 - start) as u32,
            token.kind,
            0,
        ]);
        previous_line = current_line;
        previous_start = start;
    }
    data
}

fn source_line(source: &str, line: usize) -> Option<&str> {
    let raw = source.split('\n').nth(line)?;
    Some(raw.strip_suffix('\r').unwrap_or(raw))
}

/// Clamp past-the-end columns to the end of an existing line, but reject
/// nonexistent lines and positions inside a UTF-16 surrogate pair.
fn source_position(source: &str, line: usize, character: usize) -> Option<Span> {
    let text = source_line(source, line)?;
    let mut utf16 = 0;
    let mut column = 1;
    for scalar in text.chars() {
        if utf16 == character {
            return Some(Span {
                line: line + 1,
                column,
            });
        }
        utf16 += scalar.len_utf16();
        if utf16 > character {
            return None;
        }
        column += 1;
    }
    Some(Span {
        line: line + 1,
        column,
    })
}

fn version(value: &Value) -> Option<i32> {
    i32::try_from(value.as_i64()?).ok()
}

fn response_error(id: Value, code: i32, message: &str) -> Reply {
    Reply {
        messages: vec![json!({
            "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message }
        })],
        exit: None,
    }
}

fn request_error(id: Option<&Value>, code: i32, message: &str) -> Reply {
    id.map_or_else(Reply::default, |id| {
        response_error(id.clone(), code, message)
    })
}

fn response_result(id: Value, result: Value) -> Reply {
    Reply {
        messages: vec![json!({ "jsonrpc": "2.0", "id": id, "result": result })],
        exit: None,
    }
}

fn publication(params: Value) -> Reply {
    Reply {
        messages: vec![json!({
            "jsonrpc": "2.0", "method": "textDocument/publishDiagnostics", "params": params
        })],
        exit: None,
    }
}

fn publish(uri: &str, document: &Document, locale: Locale) -> Reply {
    let language = match document.language_id.as_str() {
        "c" => Some(Language::C),
        "cpp" => Some(Language::Cpp),
        // Never silently compile another language as C++.
        _ => None,
    };
    let diagnostic = language
        .and_then(|language| check_source_localized(&document.text, language, locale).err());
    let diagnostics: Vec<Value> = diagnostic
        .into_iter()
        .map(|diagnostic| {
            let (range, _) = diagnostic_range(&document.text, diagnostic.span);
            json!({
                "range": range,
                "severity": 1,
                "source": "wasm-cc",
                "message": diagnostic.message
            })
        })
        .collect();
    publication(json!({ "uri": uri, "version": document.version, "diagnostics": diagnostics }))
}

/// Convert scalar-based compiler coordinates without slicing UTF-8 or UTF-16.
/// A CR belonging to CRLF is not source text on that line. Invalid coordinates
/// are clamped and produce an empty range instead of highlighting unrelated text.
fn diagnostic_range(source: &str, span: Span) -> (Value, bool) {
    let target_line = span.line.saturating_sub(1);
    let mut selected = "";
    let mut line_index = 0;
    let mut offset = 0;
    let mut found = false;
    for (index, raw) in source.split('\n').enumerate() {
        selected = if offset + raw.len() < source.len() {
            raw.strip_suffix('\r').unwrap_or(raw)
        } else {
            raw
        };
        line_index = index;
        if index == target_line {
            found = true;
            break;
        }
        offset += raw.len() + 1;
    }
    let target_column = if found {
        span.column.saturating_sub(1)
    } else {
        usize::MAX
    };
    let mut character = 0;
    let mut scalar_count = 0;
    let mut width = 0;
    for scalar in selected.chars() {
        if scalar_count == target_column {
            width = scalar.len_utf16();
            break;
        }
        character += scalar.len_utf16();
        scalar_count += 1;
    }
    let mapped = found && span.line > 0 && span.column > 0 && scalar_count == target_column;
    let end = character + if mapped { width } else { 0 };
    (
        json!({
            "start": { "line": line_index, "character": character },
            "end": { "line": line_index, "character": end }
        }),
        mapped,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scalar_ranges_clamp_eof_invalid_coordinates_and_crlf() {
        let source = "a😀中\r\n尾\r\n";
        let cases = [
            (Span { line: 1, column: 2 }, (0, 1, 3)),
            (Span { line: 1, column: 3 }, (0, 3, 4)),
            (Span { line: 1, column: 4 }, (0, 4, 4)),
            (Span { line: 1, column: 5 }, (0, 4, 4)),
            (Span { line: 2, column: 1 }, (1, 0, 1)),
            (Span { line: 3, column: 1 }, (2, 0, 0)),
            (
                Span {
                    line: usize::MAX,
                    column: usize::MAX,
                },
                (2, 0, 0),
            ),
            (Span { line: 0, column: 0 }, (0, 0, 0)),
        ];
        for (span, (line, start, end)) in cases {
            let (range, _) = diagnostic_range(source, span);
            assert_eq!(
                range,
                json!({"start":{"line":line,"character":start},"end":{"line":line,"character":end}})
            );
        }
        let (empty, _) = diagnostic_range("", Span { line: 1, column: 1 });
        assert_eq!(empty["start"], empty["end"]);
        let (eof, _) = diagnostic_range("😀中", Span { line: 1, column: 3 });
        assert_eq!(eof["start"]["character"], 3);
        assert_eq!(eof["start"], eof["end"]);
        let (clamped, _) = diagnostic_range(
            "😀中",
            Span {
                line: 99,
                column: 1,
            },
        );
        assert_eq!(clamped["start"]["character"], 3);
        assert_eq!(clamped["start"], clamped["end"]);
    }

    #[test]
    fn source_positions_clamp_existing_lines_without_splitting_surrogates() {
        let source = "a😀\r\n";
        let coordinates = |line, character| {
            source_position(source, line, character).map(|span| (span.line, span.column))
        };
        assert_eq!(coordinates(0, 1), Some((1, 2)));
        assert_eq!(coordinates(0, 2), None);
        assert_eq!(coordinates(0, 3), Some((1, 3)));
        assert_eq!(coordinates(0, 1000), Some((1, 3)));
        assert_eq!(coordinates(1, 1000), Some((2, 1)));
        assert_eq!(coordinates(2, 0), None);
    }
}
