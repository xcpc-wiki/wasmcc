//! Source declaration metadata; excluded from ordinary compiler builds.
use super::*;
use std::ops::Range;

impl Parser {
    pub(super) fn function_signature(&self, parameters: &[Decl], variadic: bool) -> Vec<String> {
        let mut signature = Vec::new();
        for parameter in parameters {
            if let Some(ranges) = self
                .symbol_metadata
                .declarations
                .get(&(parameter.span.line, parameter.span.column))
            {
                for range in ranges {
                    signature.extend(
                        self.tokens[range.clone()]
                            .iter()
                            .filter(|token| {
                                token.span.line != parameter.span.line
                                    || token.span.column != parameter.span.column
                                    || !parameter.names.contains(&token.text)
                            })
                            .map(|token| token.text.clone()),
                    );
                }
            }
            signature.push(",".into());
        }
        if variadic {
            signature.push("...".into());
        }
        signature
    }

    pub(super) fn class_metadata(
        &mut self,
        token: usize,
        name: &str,
        kind: &'static str,
    ) -> Option<ClassDeclaration> {
        if self.symbol_query {
            self.symbol_metadata.type_occurrences.push(TypeOccurrence {
                token,
                name: name.into(),
            });
        }
        self.symbol_query.then(|| ClassDeclaration {
            kind,
            definition: false,
            base_access: None,
            fields: Vec::new(),
            methods: HashMap::new(),
        })
    }

    pub(super) fn finish_class_metadata(
        &mut self,
        name: &str,
        declaration: Option<ClassDeclaration>,
    ) {
        if let Some(declaration) = declaration {
            if declaration.definition {
                self.symbol_metadata
                    .class_declarations
                    .insert(name.into(), declaration);
            } else {
                self.symbol_metadata
                    .class_declarations
                    .entry(name.into())
                    .or_insert(declaration);
            }
        }
    }

    pub(super) fn method_metadata(
        &mut self,
        declaration: &mut Option<ClassDeclaration>,
        public: bool,
        function: &Function,
        header: Range<usize>,
    ) {
        let key = (function.span.line, function.span.column);
        if self.symbol_query && !public {
            self.symbol_metadata.private_methods.insert(key);
        }
        if public {
            if let Some(declaration) = declaration {
                // The parameter grammar determines the header end; braced
                // default arguments are declarations, not method bodies.
                let mut spelling = self.declaration_spelling(header);
                match function.body.kind {
                    StmtKind::Defaulted => spelling.extend(["=".into(), "default".into()]),
                    StmtKind::Deleted => spelling.extend(["=".into(), "delete".into()]),
                    _ => {}
                }
                declaration
                    .methods
                    .insert(key, (function.name.clone(), spelling));
            }
        }
    }

    pub(super) fn field_metadata(
        &self,
        declaration: &mut Option<ClassDeclaration>,
        public: bool,
        fields: &[Decl],
        prefix: Range<usize>,
    ) {
        if public {
            if let Some(declaration) = declaration {
                declaration.record_fields(
                    fields,
                    &self.tokens,
                    &self.symbol_metadata,
                    &self.symbol_angles,
                    self.tokens[prefix].iter().map(|token| token.text.clone()),
                );
            }
        }
    }

    pub(super) fn nested_field_metadata(
        &self,
        declaration: &mut Option<ClassDeclaration>,
        public: bool,
        fields: &[Decl],
        name: &str,
    ) {
        if public {
            if let Some(declaration) = declaration {
                declaration.record_fields(
                    fields,
                    &self.tokens,
                    &self.symbol_metadata,
                    &self.symbol_angles,
                    std::iter::once(name).map(str::to_owned),
                );
            }
        }
    }

    fn declaration_spelling(&self, range: Range<usize>) -> Vec<String> {
        range
            .map(|index| token_spelling(&self.tokens[index], self.symbol_angles.contains(&index)))
            .collect()
    }
}

impl ClassDeclaration {
    pub(super) fn record_base_access(&mut self, token: &str) {
        self.base_access = Some(match token {
            "public" => "public",
            "protected" => "protected",
            "private" => "private",
            _ if self.kind == "struct" => "public",
            _ => "private",
        });
    }

    fn record_fields(
        &mut self,
        fields: &[Decl],
        tokens: &[Token],
        metadata: &SymbolMetadata,
        angles: &HashSet<usize>,
        prefix: impl Iterator<Item = String> + Clone,
    ) {
        for field in fields {
            if field.span.line == 0 || field.names.iter().any(|name| name.starts_with("__")) {
                continue;
            }
            let Some(ranges) = metadata
                .declarations
                .get(&(field.span.line, field.span.column))
            else {
                continue;
            };
            self.fields.push(
                prefix
                    .clone()
                    .chain(
                        ranges
                            .iter()
                            .flat_map(|range| range.clone())
                            .map(|index| token_spelling(&tokens[index], angles.contains(&index))),
                    )
                    .collect(),
            );
        }
    }
}

fn token_spelling(token: &Token, split_angle: bool) -> String {
    match token.kind {
        // Restore the original lexeme even when macro tokens have no source width.
        0 if split_angle => ">>".into(),
        2 => format!("{:?}", token.text),
        3 => format!(
            "'{}'",
            token
                .text
                .chars()
                .flat_map(char::escape_debug)
                .collect::<String>()
        ),
        _ => token.text.clone(),
    }
}
