//! Operator hovers use parser token provenance and the compiler's selected calls.
use super::{function_hints, symbols::Prepared, type_queries::{OperatorFact, TypeQueries}};
use crate::{Span, symbols::SourceRange};

pub(crate) fn hover(source: &str, position: Span) -> Option<(String, SourceRange)> {
    let prepared = Prepared::new(source)?;
    let position = prepared.unit.origins.from_main(position)?;
    let token = prepared.unit.tokens.iter().find(|token| {
        token.source_length > 0 && token.span.line == position.line
            && position.column >= token.span.column
            && position.column < token.span.column + token.source_length
            && prepared.metadata.operator_spans.values().any(|span| {
                span.line == token.span.line && span.column == token.span.column
            })
    })?;
    let types = TypeQueries::for_operators(&prepared.program, &prepared.metadata);
    let text = match types.operator(token.span)? {
        OperatorFact::Builtin(text) => text.clone(),
        OperatorFact::Overload(line, column) => {
            let function = prepared.program.functions.iter()
                .chain(prepared.program.classes.iter().flat_map(|class| class.methods.iter()))
                .chain(prepared.metadata.callable_declarations.iter().map(|(function, _)| function))
                .find(|function| function.span.line == *line && function.span.column == *column)?;
            function_hints::function_declaration(&prepared, function, Some(&types))
        }
    };
    let range = prepared.main_range(SourceRange { span: token.span, length: token.source_length })?;
    Some((text, range))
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
        hover(&source.replacen('$', "", 1), position)
    }

    #[test]
    fn streams_resolve_each_link_and_parameter() {
        for (source, expected) in [
            ("std::cin $>> n >> d >> letter", "std::istream &operator>>(int &value)"),
            ("std::cin >> n $>> d >> letter", "std::istream &operator>>(double &value)"),
            ("std::cin >> n >> d $>> letter", "std::istream &operator>>(char &value)"),
        ] {
            let source = format!("#include <iostream>\nvoid f(){{int n; double d; char letter; {source};}}");
            let (text, range) = hint(&source).unwrap_or_else(|| panic!("{source}"));
            assert_eq!(text, expected);
            assert_eq!(range.length, 2);
        }
        for (chain, signatures) in [
            ("std::cout << 2.5 << 1", vec![
                "std::ostream &operator<<(double value)",
                "std::ostream &operator<<(int value)",
            ]),
            ("std::cerr << std::fixed << std::setprecision(2) << 1.0 << std::endl", vec![
                "std::ostream &operator<<(ios_base &(*manipulator)(ios_base &))",
                "inline ostream &std::operator<<(ostream &stream, const __precision &precision)",
                "std::ostream &operator<<(double value)",
                "std::ostream &operator<<(ostream &(*manipulator)(ostream &))",
            ]),
        ] {
            let source = format!("#include <iostream>\n#include <iomanip>\nvoid f(){{{chain};}}");
            let insertions: Vec<_> = source.match_indices("<<").map(|(offset, _)| offset).collect();
            assert_eq!(insertions.len(), signatures.len());
            for (offset, expected) in insertions.into_iter().zip(signatures) {
                let mut marked = source.clone();
                marked.insert(offset + 1, '$');
                let (text, range) = hint(&marked).unwrap_or_else(|| panic!("{marked}"));
                assert_eq!(text, expected, "{marked}");
                assert_eq!(range.length, 2);
            }
        }
        let unqualified = hint("#include <iostream>\nusing namespace std; void f(){int n; cin $>> n;}").unwrap().0;
        assert!(unqualified.contains("istream") && unqualified.contains("operator>>"), "{unqualified}");
    }

    #[test]
    fn builtins_and_postfix_have_real_types_and_ranges() {
        let (shift, range) = hint("void f(){unsigned int n=1; n $<< 2;}").unwrap();
        assert_eq!(shift, "unsigned int operator<<(unsigned int, int)");
        assert_eq!(range.length, 2);
        assert_eq!(hint("void f(){int n=1; n$++;}").unwrap().0, "int operator++(int) (postfix)");
        assert_eq!(hint("void f(){int cin=1; cin $>> 2;}").unwrap().0, "int operator>>(int, int)");
        assert!(hint("void f(){int n; $sizeof(n);}").unwrap().0.ends_with(" sizeof(int)"));
        assert!(hint("void f(){$sizeof(double);}").unwrap().0.ends_with(" sizeof(double)"));
    }

    #[test]
    fn selected_member_and_free_declarations() {
        let member = hint("struct X { int operator+(int); double operator+(double); }; void f(){X x; x $+ 1.0;}").unwrap().0;
        assert!(member.contains("double") && member.contains("operator+"), "{member}");
        let free = hint("struct X {}; long long operator+(X, int); void f(){X x; x $+ 1;}").unwrap().0;
        assert!(free.contains("long long") && free.contains("operator+"), "{free}");
        let unary = hint("struct X {}; int operator-(X); void f(){X x; $-x;}").unwrap().0;
        assert!(unary.contains("int") && unary.contains("operator-"), "{unary}");
        let chain = hint("struct X { X &operator<<(int); double operator<<(double); }; void f(){X x; x << 1 $<< 2.0;}").unwrap().0;
        assert!(chain.contains("double") && chain.contains("operator<<"), "{chain}");
        let prefix = hint("struct X { long long operator++(); double operator++(int); }; void f(){X x; $++x;}").unwrap().0;
        let postfix = hint("struct X { long long operator++(); double operator++(int); }; void f(){X x; x$++;}").unwrap().0;
        assert!(prefix.contains("long long") && postfix.contains("double"), "{prefix}; {postfix}");
    }

    #[test]
    fn nonexpressions_and_unresolved_operators_are_not_guessed() {
        for source in [
            "template<class T> struct X {}; void f(){X$<int> x;}",
            "void f(){int $*p;}", "void f(){missing $+ 1;}",
            "void f(){const char *s = \"a $+ b\";}", "void f(){// $+\n}",
            "struct X {}; void f(){X x; x $+ 1;}",
            "struct X {}; int operator+(X, long long); int operator+(X, unsigned long long); void f(){X x; x $+ 1;}",
            "#include $<iostream>\nvoid f(){}",
        ] { assert!(hint(source).is_none(), "{source}"); }
    }

    #[test]
    fn source_mapping_and_alternative_spelling() {
        let (text, range) = hint("#line 200 \"other.cpp\"\nvoid f(){int n=1; $not n;}").unwrap();
        assert_eq!(text, "bool operator!(int)");
        assert_eq!(range.span.line, 2);
        assert_eq!(range.length, 3);
        assert!(hint("#define OP +\nvoid f(){1 $OP 2;}").is_none());
        let (text, range) = hint("void f(){/*非ASCII*/ 1 $and 2;}").unwrap();
        assert_eq!(text, "bool operator&&(int, int)");
        assert_eq!(range.span.column, 23);
        assert_eq!(range.length, 3);
    }

    #[test]
    fn indexing_calls_and_conditionals_resolve_expression_tokens() {
        let (index, range) = hint("void f(){int a[2]={1,2}; a$[1];}").unwrap();
        assert_eq!(index, "int operator[](int[2], int)");
        assert_eq!(range.length, 1);
        let index = hint("struct X { double operator[](int); }; void f(){X x; x$[1];}").unwrap().0;
        assert!(index.contains("double") && index.contains("operator[]"), "{index}");
        let call = hint("struct X { int operator()(int); double operator()(double); }; void f(){X x; x$(1.0);}").unwrap().0;
        assert!(call.contains("double") && call.contains("operator()"), "{call}");
        let nested = hint("struct X { X operator()(); int operator()(int); }; void f(){X x; x()$(1);}").unwrap().0;
        assert!(nested.contains("int") && nested.contains("operator()"), "{nested}");
        for (source, column, expected) in [
            ("void f(){1 $? 2 : 3.0;}", 12, "double operator?:(int, int, double)"),
            ("void f(){1 ? 2 $: 3.0;}", 16, "double operator?:(int, int, double)"),
            ("void f(){int n=1; n $? &n : nullptr;}", 21, "int* operator?:(int, int*, std::nullptr_t)"),
            ("void f(){1 $? f() : f();}", 12, "void operator?:(int, void, void)"),
        ] {
            let (text, range) = hint(source).unwrap();
            assert_eq!(text, expected);
            assert_eq!((range.span.line, range.span.column, range.length), (1, column, 1));
        }
        assert!(hint("int f(int); void g(){f$(1);}").is_none());
        assert!(hint("void f(){int a$[2];}").is_none());
    }
}
