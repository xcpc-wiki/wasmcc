//! Protocol presentation for compiler-backed function queries.
use super::{Language, Span, symbol_range};
use crate::{
    cpp::{function_hints, symbols::CompletionRequest},
    symbols,
};
use serde_json::{Value, json};
use std::collections::HashSet;

pub(super) fn completion(
    source: &str,
    language: Language,
    position: Span,
) -> Option<symbols::Completion> {
    if matches!(language, Language::C) {
        return symbols::complete(source, language, position);
    }
    let request = CompletionRequest::new(symbols::completion_probe(source, position)?);
    let hints = match function_hints::complete_with_context(&request) {
        Some((completion, true)) => return Some(completion),
        Some((completion, false)) => Some(completion),
        None => None,
    };
    let mut lexical = request.lexical();
    if let Some(mut completion) = hints {
        let labels: HashSet<_> = lexical
            .items
            .iter()
            .map(|item| item.label.as_str())
            .collect();
        completion
            .items
            .retain(|item| !labels.contains(item.label.as_str()));
        lexical.items.extend(completion.items);
        lexical.items.sort_unstable_by(|a, b| a.label.cmp(&b.label));
    }
    Some(lexical)
}

pub(super) fn hover(
    source: &str,
    language: Language,
    position: Span,
    markdown: bool,
) -> Option<Value> {
    let (declaration, range) =
        if let Some(hint) = symbols::operator_hover(source, language, position)
            .or_else(|| symbols::literal_hover(source, language, position))
        {
            hint
        } else if let Some((declaration, range)) = symbols::hover(source, language, position) {
            (declaration?, range)
        } else if matches!(language, Language::Cpp) {
            let hint = function_hints::hover(source, position)
                .or_else(|| function_hints::class_hover(source, position))?;
            (hint.declaration, hint.range)
        } else {
            return None;
        };
    let (kind, value) = if markdown {
        let fence = declaration
            .split(|character| character != '`')
            .map(str::len)
            .max()
            .unwrap_or(0)
            .max(2)
            + 1;
        let language = if matches!(language, Language::Cpp) {
            "cpp"
        } else {
            "c"
        };
        let mut value = String::with_capacity(declaration.len() + language.len() + fence * 2 + 2);
        value.extend(std::iter::repeat_n('`', fence));
        value.push_str(language);
        value.push('\n');
        value.push_str(&declaration);
        value.push('\n');
        value.extend(std::iter::repeat_n('`', fence));
        ("markdown", value)
    } else {
        ("plaintext", declaration)
    };
    Some(json!({
        "contents": { "kind": kind, "value": value },
        "range": symbol_range(source, &range)?
    }))
}

#[derive(Clone, Copy, Default)]
pub(super) struct SignatureSupport {
    label_offsets: bool,
    active_parameter: bool,
}

impl SignatureSupport {
    pub(super) fn from_initialize(params: &Value) -> Self {
        let info = params.pointer("/capabilities/textDocument/signatureHelp/signatureInformation");
        Self {
            label_offsets: info
                .and_then(|info| info.pointer("/parameterInformation/labelOffsetSupport"))
                .and_then(Value::as_bool)
                .unwrap_or(false),
            active_parameter: info
                .and_then(|info| info.get("activeParameterSupport"))
                .and_then(Value::as_bool)
                .unwrap_or(false),
        }
    }
}

pub(super) fn signature_help(
    source: &str,
    language: Language,
    position: Span,
    support: SignatureSupport,
) -> Option<Value> {
    if !matches!(language, Language::Cpp) {
        return None;
    }
    let help = function_hints::signature_help(source, position)?;
    let active_parameter = help.active_parameter;
    let signatures: Vec<_> = help
        .signatures
        .into_iter()
        .map(|signature| {
            let parameters: Vec<_> = if support.label_offsets && !signature.parameters.is_empty() {
                let mut start = signature.label[..signature.parameter_start].encode_utf16().count();
                signature
                    .parameters
                    .iter()
                    .map(|parameter| {
                        let end = start + parameter.encode_utf16().count();
                        let value = json!({ "label": [start, end] });
                        start = end + 2; // ", "
                        value
                    })
                    .collect()
            } else {
                signature
                    .parameters
                    .iter()
                    .map(|label| json!({ "label": label }))
                    .collect()
            };
            let mut value = json!({ "label": signature.label, "parameters": parameters });
            if support.active_parameter {
                let active = if signature.parameters.last().is_some_and(|p| p == "...") {
                    active_parameter.min(signature.parameters.len() - 1)
                } else {
                    active_parameter
                };
                value["activeParameter"] = json!(active);
            }
            value
        })
        .collect();
    Some(json!({
        "signatures": signatures,
        "activeSignature": help.active_signature,
        "activeParameter": active_parameter
    }))
}
