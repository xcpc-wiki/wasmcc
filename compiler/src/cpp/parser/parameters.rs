use super::*;

impl Parser {
    pub(super) fn template_parameters(&mut self) -> Result<(Vec<String>, Vec<Option<String>>)> {
        let mut names = Vec::new();
        let mut defaults = Vec::new();
        loop {
            if !(self.take("class") || self.take("typename")) {
                self.ty()?;
            }
            let name = if self.is(">") || self.is(",") {
                format!("__template{}", names.len())
            } else {
                self.identifier()?.text
            };
            self.generic.insert(name.clone());
            names.push(name);
            defaults.push(if self.take("=") {
                let mut value = String::new();
                let mut depth = 0;
                while !(depth == 0 && (self.is(",") || self.is(">") || self.is(">>"))) {
                    if self.is(">>") && depth > 0 {
                        self.split_angle();
                        depth -= 1;
                        value.push('>');
                        continue;
                    }
                    let t = self.next();
                    if t.kind == 4 {
                        return error(t.span, cpp_message!(UnterminatedTemplateDefault));
                    }
                    if t.text == "(" || t.text == "<" || t.text == "{" {
                        depth += 1;
                    }
                    if t.text == ")" || t.text == ">" || t.text == "}" {
                        depth -= 1;
                    }
                    if value
                        .chars()
                        .last()
                        .is_some_and(|c| c.is_ascii_alphanumeric())
                        && t.text
                            .chars()
                            .next()
                            .is_some_and(|c| c.is_ascii_alphanumeric())
                    {
                        value.push(' ');
                    }
                    value.push_str(&t.text);
                }
                let end = value.find('<').unwrap_or(value.len());
                let base = &value[..end];
                let candidates = self.type_candidates(base);
                if candidates.len() == 1 {
                    value = format!("{}{}", candidates[0], &value[end..]);
                }
                Some(value)
            } else {
                None
            });
            if self.close_angle() {
                break;
            }
            self.expect(",")?;
        }
        Ok((names, defaults))
    }
    pub(super) fn function_parameters(&mut self) -> Result<Option<(Vec<Decl>, bool)>> {
        if !self.is("(") {
            return Ok(None);
        }
        let start = self.pos;
        self.pos += 1;
        let declaration = self.is(")") || self.is("...") || self.declaration_start();
        self.pos = start;
        if !declaration {
            return Ok(None);
        }
        // Parameter lists and direct-initializers share their opening token.
        // Try the declaration grammar, restoring angle-token splits on failure.
        let mut depth = 0;
        let mut split_angles = Vec::new();
        let mut ellipsis = false;
        for (index, token) in self.tokens.iter().enumerate().skip(start) {
            ellipsis |= token.text == "...";
            if token.text == "(" {
                depth += 1;
            }
            if token.text == ")" {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            if token.text == ">>" {
                split_angles.push(index);
            }
        }
        #[cfg(feature = "lsp")]
        let type_checkpoint = self.symbol_metadata.type_occurrences.len();
        match self.parameters() {
            Ok(parameters) => Ok(Some(parameters)),
            Err(diagnostic) => {
                self.pos = start;
                #[cfg(feature = "lsp")]
                self.symbol_metadata
                    .type_occurrences
                    .truncate(type_checkpoint);
                for index in split_angles {
                    self.tokens[index].text = ">>".into();
                }
                if ellipsis { Err(diagnostic) } else { Ok(None) }
            }
        }
    }
    pub(super) fn parameters(&mut self) -> Result<(Vec<Decl>, bool)> {
        self.expect("(")?;
        let mut ps = vec![];
        if self.take(")") {
            return Ok((ps, false));
        }
        if self.is("void") && self.tokens.get(self.pos + 1).is_some_and(|x| x.text == ")") {
            self.next();
            self.next();
            return Ok((ps, false));
        }
        loop {
            if self.take("...") {
                self.expect(")")?;
                return Ok((ps, true));
            }
            #[cfg(feature = "lsp")]
            let declaration_start = self.pos;
            let mut ty = self.ty()?;
            let pointer = if self.is("(") {
                let (t, n) = self.function_pointer(ty.clone(), true)?;
                ty = t;
                Some(n)
            } else {
                None
            };
            let t = if let Some(n) = pointer {
                n
            } else if self.is(",") || self.is(")") {
                Token {
                    text: format!("_arg{}", ps.len()),
                    kind: 0,
                    span: self.peek().span,
                    #[cfg(feature = "lsp")]
                    source_length: 0,
                }
            } else {
                self.identifier()?
            };
            if self.take("[") {
                if !self.take("]") {
                    self.expr(2)?;
                    self.expect("]")?;
                }
                ty.name.push('*');
            }
            #[cfg(feature = "lsp")]
            if self.symbol_query {
                self.symbol_metadata.declarations.insert(
                    (t.span.line, t.span.column),
                    vec![declaration_start..self.pos],
                );
            }
            let init = if self.take("=") {
                vec![self.expr(2)?]
            } else {
                vec![]
            };
            ps.push(Decl {
                names: vec![t.text],
                span: t.span,
                ty,
                init,
                dims: vec![],
                list: false,
            });
            if self.take(")") {
                break;
            }
            self.expect(",")?;
        }
        Ok((ps, false))
    }
}
