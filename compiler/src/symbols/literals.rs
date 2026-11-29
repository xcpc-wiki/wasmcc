use super::SourceRange;
use crate::{Language, Span, cpp::token::Token, lexer};

pub(crate) fn hover(
    source: &str,
    language: Language,
    position: Span,
) -> Option<(String, SourceRange)> {
    // Normal preprocessing retains physical macro-argument origins; symbol
    // preprocessing deliberately erases those potentially duplicated spans.
    // Require an original matching spelling below, so replacement-list tokens
    // can never masquerade as a literal at the macro invocation's location.
    let unit = crate::source::preprocess(source, language, false).ok()?;
    let query = unit.origins.from_main(position)?;
    let line = source.lines().nth(position.line - 1)?;
    for (index, token) in unit.tokens.iter().enumerate() {
        if token.span.line != query.line || token.span.column > query.column {
            continue;
        }
        if !matches!(token.kind, 1..=3)
            && !(matches!(language, Language::Cpp)
                && token.kind == 0
                && matches!(token.text.as_str(), "true" | "false" | "nullptr"))
        {
            continue;
        }
        let Some(spelling) = original_spelling(line, token) else {
            continue;
        };
        let length = spelling.chars().count();
        if query.column >= token.span.column + length {
            continue;
        }
        let span = unit.origins.to_main(token.span)?;
        let range = SourceRange { span, length };
        let declaration = match token.kind {
            1 => match language {
                Language::C => {
                    let ty = match lexer::number(&token.text, token.span).ok()? {
                        lexer::Kind::Integer(_, scalar) => scalar.name(),
                        lexer::Kind::Float32(_) => "float",
                        lexer::Kind::Float(_) => "double",
                        _ => return None,
                    };
                    format!("{ty} = {spelling}")
                }
                Language::Cpp => {
                    let ty = crate::cpp::number_type(&token.text, token.span).ok()?;
                    crate::cpp::number_value(&token.text, ty).ok()?;
                    format!("{ty} = {spelling}")
                }
            },
            2 => {
                let mut start = index;
                while start > 0 && unit.tokens[start - 1].kind == 2 {
                    start -= 1;
                }
                let mut end = index + 1;
                while unit.tokens.get(end).is_some_and(|token| token.kind == 2) {
                    end += 1;
                }
                let literals = &unit.tokens[start..end];
                let bytes: usize = literals.iter().map(|token| token.text.len()).sum();
                let spellings: Vec<_> = literals
                    .iter()
                    .map(|token| {
                        unit.origins
                            .to_main(token.span)
                            .and_then(|span| source.lines().nth(span.line - 1))
                            .and_then(|line| original_spelling(line, token))
                            .map(str::to_owned)
                            .unwrap_or_else(|| format!("{:?}", token.text))
                    })
                    .collect();
                let qualifier = if matches!(language, Language::Cpp) { "const " } else { "" };
                core_message!(StringLiteralHint, qualifier, bytes + 1, spellings.join(" "), bytes)
            }
            3 => {
                let value = token.text.bytes().next()?;
                let ty = if matches!(language, Language::Cpp) { "char" } else { "int" };
                core_message!(CharacterLiteralHint, ty, spelling, value)
            }
            0 if token.text == "nullptr" => "std::nullptr_t = nullptr".into(),
            0 => format!("bool = {spelling}"),
            _ => return None,
        };
        return Some((declaration, range));
    }
    None
}

/// Recover only the physical spelling at a compiler token's origin. This is
/// range extraction, not another literal decoder: the real scanner verifies
/// that the recovered source and the preprocessed literal have identical text.
fn original_spelling<'a>(line: &'a str, token: &Token) -> Option<&'a str> {
    let column = token.span.column.checked_sub(1)?;
    let start = line.char_indices().nth(column)?.0;
    let tail = &line[start..];
    let end = if matches!(token.kind, 2 | 3) {
        let quote = if token.kind == 2 { '"' } else { '\'' };
        if !tail.starts_with(quote) {
            return None;
        }
        // Prefixed/raw literals and user-defined suffixes are not supported by
        // this scanner. Do not expose their quoted fragment as an ordinary one.
        if line[..start].chars().next_back().is_some_and(|c| c.is_ascii_alphanumeric() || c == '_') {
            return None;
        }
        let mut characters = tail.char_indices().skip(1);
        loop {
            let (offset, character) = characters.next()?;
            if character == '\\' {
                characters.next()?;
            } else if character == quote {
                break offset + character.len_utf8();
            }
        }
    } else {
        if !tail.starts_with(&token.text) {
            return None;
        }
        token.text.len()
    };
    if tail[end..].chars().next().is_some_and(|c| {
        c.is_ascii_alphanumeric() || c == '_' || (token.kind == 1 && matches!(c, '.' | '\''))
    }) {
        return None;
    }
    let spelling = &tail[..end];
    let scanned = crate::cpp::token::scan(spelling).ok()?;
    if scanned.len() != 2 || scanned[0].kind != token.kind || scanned[0].text != token.text {
        return None;
    }
    Some(spelling)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn position(source: &str, spelling: &str) -> Span {
        let start = source.find(spelling).unwrap();
        let prefix = &source[..start];
        Span {
            line: prefix.bytes().filter(|byte| *byte == b'\n').count() + 1,
            column: prefix.rsplit('\n').next().unwrap().chars().count() + 1,
        }
    }

    fn check(source: &str, language: Language, spelling: &str, expected: &str) {
        let start = position(source, spelling);
        let last = spelling.chars().count() - 1;
        for offset in [0, last] {
            let (text, range) = hover(source, language, Span { line: start.line, column: start.column + offset })
                .unwrap_or_else(|| panic!("no hover for {spelling} at offset {offset}"));
            assert_eq!(text, expected);
            assert_eq!((range.span.line, range.span.column, range.length), (start.line, start.column, spelling.chars().count()));
        }
    }

    #[test]
    fn hover_shows_the_type_of_numeric_literals() {
        for (spelling, ty) in [
            ("42", "int"), ("2147483648", "long long"),
            ("0xffffffff", "unsigned int"), ("037777777777", "unsigned int"),
            ("0b1010", "int"), ("1'024", "int"),
            ("42UL", "unsigned long"), ("42LU", "unsigned long"), ("42L", "long"),
            ("42ULL", "unsigned long long"),
            ("1.25f", "float"), ("1.25", "double"),
        ] {
            check(&format!("auto n = {spelling};"), Language::Cpp, spelling, &format!("{ty} = {spelling}"));
        }
        for (spelling, ty) in [
            ("42", "int"), ("077", "int"), ("0x1e", "int"), ("0b1010", "int"),
            ("2147483648", "long long"), ("0xffffffff", "unsigned int"),
            ("037777777777", "unsigned int"), ("0xffffffffffffffff", "unsigned long long"),
            ("42u", "unsigned int"), ("42L", "long"), ("42ll", "long long"),
            ("42uL", "unsigned long"), ("42Lu", "unsigned long"),
            ("42ULL", "unsigned long long"), ("42llU", "unsigned long long"),
            ("18446744073709551615U", "unsigned long long"), ("1e+2", "double"),
            ("1.25F", "float"),
        ] {
            check(&format!("int f() {{ return {spelling}; }}"), Language::C, spelling, &format!("{ty} = {spelling}"));
        }
    }

    #[test]
    fn character_types_and_values_follow_the_language() {
        for (language, ty) in [(Language::C, "int"), (Language::Cpp, "char")] {
            check("int n = 'a';", language, "'a'", &format!("{ty} = 'a'\n// value: 97"));
            check("int n = '\\n';", language, "'\\n'", &format!("{ty} = '\\n'\n// value: 10"));
        }
        check("auto a = true;", Language::Cpp, "true", "bool = true");
        check("auto a = false;", Language::Cpp, "false", "bool = false");
        check("auto p = nullptr;", Language::Cpp, "nullptr", "std::nullptr_t = nullptr");
        assert!(hover("int n = true;", Language::C, position("int n = true;", "true")).is_none());
    }

    #[test]
    fn string_lengths_count_decoded_utf8_bytes_and_one_terminator() {
        for (language, qualifier) in [(Language::C, ""), (Language::Cpp, "const ")] {
            let spelling = "\"é😀\\n\\\"\\0\"";
            let source = format!("char *s = {spelling};");
            check(&source, language, spelling, &format!("{qualifier}char[10] = {spelling}\n// 9 bytes + 1 null terminator"));
            check("char *s = \"\";", language, "\"\"", &format!("{qualifier}char[1] = \"\"\n// 0 bytes + 1 null terminator"));
        }
    }

    #[test]
    fn adjacent_strings_share_the_value_but_keep_each_original_range() {
        let source = "auto s = \"é\" /* gap */\n \"\\n\" \"x\";";
        let expected = "const char[5] = \"é\" \"\\n\" \"x\"\n// 4 bytes + 1 null terminator";
        for spelling in ["\"é\"", "\"\\n\"", "\"x\""] {
            check(source, Language::Cpp, spelling, expected);
        }
        assert!(hover(source, Language::Cpp, position(source, "gap")).is_none());
    }

    #[test]
    fn preprocessing_preserves_main_file_and_macro_argument_origins() {
        let source = "#include <iostream>\n#line 700 \"elsewhere.cpp\"\n#define ID(x) x\n#define VALUE 456\nint n = ID(123);\nconst char *s = ID(\"é\");\nint m = VALUE;";
        check(source, Language::Cpp, "123", "int = 123");
        check(source, Language::Cpp, "\"é\"", "const char[3] = \"é\"\n// 2 bytes + 1 null terminator");
        assert!(hover(source, Language::Cpp, position(source, "456")).is_none());
        let invocation = source.rfind("VALUE").unwrap();
        let prefix = &source[..invocation];
        assert!(hover(source, Language::Cpp, Span { line: prefix.lines().count(), column: prefix.rsplit('\n').next().unwrap().chars().count() + 1 }).is_none());
        assert!(hover(source, Language::Cpp, position(source, "700")).is_none());
    }

    #[test]
    fn comments_directives_inactive_text_and_invalid_literals_do_not_hover() {
        for source in [
            "// 123\nint n;", "/* 123 */ int n;", "#define N 123\nint n;",
            "#if 0\n123\n#endif\nint n;", "int n = 123xyz;", "int n = 123e;",
            "int n = 123.4.5;", "int n = 123_foo;", "int n = 123xyzL;",
            "int n = 123uuu;", "double n = 123.5ff;",
        ] {
            assert!(hover(source, Language::Cpp, position(source, "123")).is_none(), "{source}");
        }
        for spelling in ["42uu", "42lL", "08", "9223372036854775808", "18446744073709551616U"] {
            let source = format!("int n = {spelling};");
            assert!(hover(&source, Language::C, position(&source, spelling)).is_none(), "{source}");
        }
        assert!(hover("char c = '';", Language::Cpp, position("char c = '';", "''")).is_none());
        assert!(hover("char c = 'é';", Language::C, position("char c = 'é';", "'é'")).is_none());
    }
}
