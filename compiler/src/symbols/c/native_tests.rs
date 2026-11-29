use super::tests::position;
use super::*;

#[test]
fn native_functions_expose_real_variadic_and_floating_signatures_without_fake_definitions() {
    let source =
        "#include <stdio.h>\n#include <math.h>\n#line 500 \"logical.c\"\nvoid f(){printf(\"%d\",1);double value=sqrt(4);}";
    let printf = position(source, "printf", 0);
    let (declaration, range) = hover(source, printf).unwrap();
    let signature: String = declaration.chars().filter(|c| !c.is_whitespace()).collect();
    assert_eq!(signature, "intprintf(constchar*format,...)");
    assert_eq!(
        (range.span.line, range.span.column, range.length),
        (4, printf.column, 6)
    );
    assert!(find(source, printf).is_none());
    let (declaration, _) = hover(source, position(source, "sqrt", 0)).unwrap();
    assert_eq!(declaration, "double sqrt(double x)");
}

#[test]
fn native_function_hover_respects_inner_shadowing_and_duplicate_binding_barriers() {
    let source =
        "#include <stdio.h>\nvoid f(){printf(\"before\");{int printf=1;printf;}printf(\"after\");}";
    for occurrence in [0, 3] {
        assert!(
            hover(source, position(source, "printf", occurrence))
                .unwrap()
                .0
                .contains("printf(")
        );
    }
    let declaration = hover(source, position(source, "printf", 2)).unwrap().0;
    assert_eq!(declaration.replace(' ', ""), "intprintf");
    let duplicate = "#include <stdio.h>\nvoid f(){int printf=1;int printf=2;printf(\"hidden\");}";
    assert!(hover(duplicate, position(duplicate, "printf", 2)).is_none());
}

#[test]
fn native_hover_never_searches_discarded_statement_text() {
    let source = "#include <stdio.h>\nvoid broken(){int value=;printf(\"discarded\");}void good(){printf(\"kept\");}";
    assert!(hover(source, position(source, "printf", 0)).is_none());
    assert!(
        hover(source, position(source, "printf", 1))
            .unwrap()
            .0
            .contains("printf(")
    );
}

#[test]
fn native_hover_and_references_require_an_earlier_include() {
    let source =
        "void before(){puts(\"missing\");}\n#include <stdio.h>\nvoid after(){puts(\"visible\");}";
    assert!(hover(source, position(source, "puts", 0)).is_none());
    assert!(hover(source, position(source, "puts", 1)).is_some());
    let ranges = occurrences(source, position(source, "puts", 1), true);
    assert_eq!(ranges.len(), 1);
    assert_eq!(ranges[0].span.line, 3);
}

#[test]
fn native_completion_requires_an_earlier_include_even_during_recovery() {
    for (marked, visible) in [
        ("void absent(){pu|;}", false),
        ("void before(){pu|}\n#include <stdio.h>\n", false),
        ("#include <stdio.h>\nvoid after(){pu|;}", true),
        ("#include <stdio.h>\nvoid after(){pu|}", true),
    ] {
        let cursor = position(marked, "|", 0);
        let source = marked.replacen('|', "", 1);
        let items = super::super::complete(&source, crate::Language::C, cursor)
            .unwrap()
            .items;
        assert_eq!(
            items.iter().any(|item| item.label == "puts"),
            visible,
            "{marked}"
        );
        if !visible {
            assert!(items.is_empty(), "{marked}");
        }
    }
}

#[test]
fn macro_return_types_and_line_markers_keep_source_bindings() {
    let source = "#include <math.h>\n#define RESULT int\n#line 500 \"logical.c\"\nRESULT f(int value){return value;}";
    let definition = find(source, position(source, "value;", 0)).unwrap();
    assert_eq!(definition.definition.span.line, 4);
    assert_eq!(definition.occurrence.span.line, 4);
    let tokens = semantic_tokens(source);
    assert!(!tokens.is_empty());
    assert!(tokens.iter().all(|token| token.range.span.line == 4));
}
