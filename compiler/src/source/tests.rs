use super::*;

#[test]
fn include_preserves_both_source_locations() {
    let source = "\n#include <math.h>\nint present=__LINE__;\n";
    let unit = preprocess(source, Language::Cpp, true).unwrap();
    let sqrt = unit.tokens.iter().find(|t| t.text == "sqrt").unwrap();
    let location = unit.origins.location(sqrt.span);
    assert_eq!(location.file, "math.h");
    assert!(unit.origins.to_main(sqrt.span).is_none());
    let present = unit
        .tokens
        .iter()
        .position(|t| t.text == "present")
        .unwrap();
    assert_eq!(unit.tokens[present + 2].text, "3");
    let physical = unit.origins.to_main(unit.tokens[present].span).unwrap();
    assert_eq!((physical.line, physical.column), (3, 5));
    assert_eq!(
        unit.origins.from_main(physical).unwrap().line,
        unit.tokens[present].span.line
    );
    let error = unit.origins.diagnostic(Diagnostic {
        span: sqrt.span,
        message: "sample error".into(),
    });
    assert_eq!(error.span.line, 2);
    assert!(error.message.starts_with("math.h:"));
}

#[test]
fn preprocessing_conditions_short_circuit_and_expand_header_macros() {
    let source = "#include <limits.h>\n#if defined(INT_MAX) && INT_MAX > 0 && (1 || 1/0)\nint correct=1;\n#else\n#error wrong branch\n#endif\n#if 0\n#include <does-not-exist>\n#elif 1\nint selected=2;\n#endif\n";
    let unit = preprocess(source, Language::C, false).unwrap();
    assert!(unit.tokens.iter().any(|t| t.text == "correct"));
    assert!(unit.tokens.iter().any(|t| t.text == "selected"));
}

#[test]
fn macro_definitions_do_not_leak_between_translation_units() {
    for language in [Language::C, Language::Cpp] {
        let first = preprocess("#define VALUE 7\nint value=VALUE;", language, false).unwrap();
        assert!(first.tokens.iter().any(|t| t.text == "7"));
        let fresh = preprocess(
            "#ifdef VALUE\n#error leaked macro\n#endif\nint value=1;",
            language,
            false,
        )
        .unwrap();
        assert!(fresh.tokens.iter().any(|t| t.text == "value"));
    }
}
