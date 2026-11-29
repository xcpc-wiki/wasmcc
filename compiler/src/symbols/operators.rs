use super::SourceRange;
use crate::{Language, Span, parser::{self, ExprKind}};
use std::collections::HashMap;

type Key = (usize, usize);
pub(crate) type Sites = HashMap<(usize, usize, String, usize, usize), Span>;

#[derive(Default)]
struct Frame {
    operator: Option<(Key, String, bool)>,
    secondary: Option<Key>,
    operands: Vec<Option<String>>,
}

#[derive(Default)]
pub(crate) struct Queries {
    pub(crate) sites: Sites,
    frames: Vec<Frame>,
    facts: HashMap<Key, String>,
}

impl Queries {
    pub(crate) fn new(sites: Sites) -> Self { Self { sites, ..Self::default() } }

    pub(crate) fn begin(&mut self, expression: &parser::Expr, type_operand: Option<String>) {
        let mut secondary = None;
        let operator = match &expression.kind {
            ExprKind::Unary(op, operand) | ExprKind::Binary(op, _, operand)
                | ExprKind::Assign(op, _, operand) | ExprKind::Update(op, operand, _) => {
                let postfix = matches!(&expression.kind, ExprKind::Update(_, _, false));
                let site = self.sites.get(&(
                    expression.span.line, expression.span.column, op.clone(),
                    operand.span.line, operand.span.column,
                ));
                site.map(|span| ((span.line, span.column), op.clone(), postfix))
            }
            ExprKind::Index(_, operand) => self.sites.get(&(
                expression.span.line, expression.span.column, "[]".into(),
                operand.span.line, operand.span.column,
            )).map(|span| ((span.line, span.column), "[]".into(), false)),
            ExprKind::Conditional(_, _, no) => {
                let site = |op: &str| self.sites.get(&(
                    expression.span.line, expression.span.column, op.into(),
                    no.span.line, no.span.column,
                )).map(|span| (span.line, span.column));
                secondary = site(":");
                site("?:").map(|token| (token, "?:".into(), false))
            }
            ExprKind::SizeofType(_) => {
                Some(((expression.span.line, expression.span.column), "sizeof".into(), false))
            }
            ExprKind::Call(name, _) if name == "<sizeof>" => {
                Some(((expression.span.line, expression.span.column), "sizeof".into(), false))
            }
            _ => None,
        };
        let operands = if operator.as_ref().is_some_and(|(_, op, _)| op == "sizeof") {
            type_operand.into_iter().map(Some).collect()
        } else { Vec::new() };
        self.frames.push(Frame { operator, secondary, operands });
    }

    pub(crate) fn end(&mut self, result: Option<String>) {
        let frame = self.frames.pop().unwrap();
        if let Some((token, op, postfix)) = frame.operator {
            if let (Some(result), Some(operands)) = (
                result.as_ref(), frame.operands.into_iter().collect::<Option<Vec<_>>>(),
            ) {
                let text = if op == "sizeof" {
                    format!("{result} sizeof({})", operands.join(", "))
                } else {
                    format!("{result} operator{op}({}){}", operands.join(", "),
                        if postfix { " (postfix)" } else { "" })
                };
                if let Some(secondary) = frame.secondary {
                    self.facts.insert(secondary, text.clone());
                }
                self.facts.insert(token, text);
            }
        }
        if let Some(parent) = self.frames.last_mut() { parent.operands.push(result); }
    }
}

pub(crate) fn hover(source: &str, language: Language, position: Span) -> Option<(String, SourceRange)> {
    if matches!(language, Language::Cpp) { return crate::cpp::operator_hints::hover(source, position); }
    let unit = crate::source::preprocess(source, Language::C, true).ok()?;
    let position = unit.origins.from_main(position)?;
    let tokens = crate::lexer::from_preprocessed(unit.tokens).ok()?;
    let token = tokens.iter().find(|token| token.source_length > 0
        && token.span.line == position.line && position.column >= token.span.column
        && position.column < token.span.column + token.source_length)?;
    let span = token.span;
    let length = token.source_length;
    let queries = parser::operator_queries(tokens)?;
    let text = queries.facts.get(&(span.line, span.column))?.clone();
    Some((text, SourceRange { span: unit.origins.to_main(span)?, length }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hint(source: &str) -> Option<(String, SourceRange)> {
        let offset = source.find('$').unwrap();
        let before = &source[..offset];
        let position = Span {
            line: before.chars().filter(|c| *c == '\n').count() + 1,
            column: before.rsplit('\n').next().unwrap().chars().count() + 1,
        };
        hover(&source.replacen('$', "", 1), Language::C, position)
    }

    #[test]
    fn c_operators_use_compiler_operand_and_result_types() {
        assert_eq!(hint("void f(){int n=1; n $<< 2;}").unwrap().0, "int operator<<(int, int)");
        assert_eq!(hint("void f(){int n=1; $!n;}").unwrap().0, "int operator!(int)");
        assert_eq!(hint("void f(){int n=1; n$++;}").unwrap().0, "int operator++(int) (postfix)");
        assert_eq!(hint("void f(){int n=1; n $+= 2;}").unwrap().0, "int operator+=(int, int)");
        assert_eq!(hint("void f(){int n; int *p; p $= &n;}").unwrap().0, "int* operator=(int*, int*)");
        assert_eq!(hint("void f(){int a[2]={1,2}; a$[0];}").unwrap().0, "int operator[](int[2], int)");
        assert_eq!(hint("void f(){int n; $sizeof n;}").unwrap().0, "unsigned int sizeof(int)");
        assert_eq!(hint("void f(){$sizeof(double);}").unwrap().0, "unsigned int sizeof(double)");
    }

    #[test]
    fn c_nonexpressions_and_unknown_types_do_not_hover() {
        assert!(hint("void f(){int $*p;}").is_none());
        assert!(hint("void f(){missing $+ 1;}").is_none());
        assert!(hint("void f(){int n; // $+\n}").is_none());
    }

    #[test]
    fn c_conditional_hover_covers_both_tokens() {
        for (source, column) in [
            ("void f(){1 $? 2 : 3.5;}", 12),
            ("void f(){1 ? 2 $: 3.5;}", 16),
        ] {
            let (text, range) = hint(source).unwrap();
            assert_eq!(text, "double operator?:(int, int, double)");
            assert_eq!((range.span.line, range.span.column, range.length), (1, column, 1));
        }
        assert!(hint("void f(){int a[2]; double d; 1 ? a $: &d;}").is_none());
    }

    #[test]
    fn c_operator_ranges_keep_physical_source_coordinates() {
        let (_, range) = hint("#line 300 \"different.c\"\nvoid f(){int n=1; n $>>= 1;}").unwrap();
        assert_eq!(range.span.line, 2);
        assert_eq!(range.length, 3);
        assert!(hint("#define OP +\nvoid f(){1 $OP 2;}").is_none());
    }
}
