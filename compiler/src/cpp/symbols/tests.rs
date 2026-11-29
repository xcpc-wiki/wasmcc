use super::*;

// ^ marks the expected declaration; @ is the cursor. Markers are removed
// while tracking Unicode scalar columns, just like the compiler lexer.
pub(super) fn query(marked: &str) -> Option<Symbol> {
    let mut source = String::new();
    let mut position = Span { line: 1, column: 1 };
    let (mut cursor, mut expected) = (None, None);
    for character in marked.chars() {
        match character {
            '@' => cursor = Some(position),
            '^' => expected = Some(position),
            character => {
                source.push(character);
                if character == '\n' {
                    position.line += 1;
                    position.column = 1;
                } else {
                    position.column += 1;
                }
            }
        }
    }
    let actual = find(&source, cursor.unwrap());
    assert_eq!(
        actual
            .as_ref()
            .map(|symbol| (symbol.definition.span.line, symbol.definition.span.column)),
        expected.map(|span| (span.line, span.column)),
        "{source}",
    );
    if let Some(actual) = &actual {
        let name: String = source
            .lines()
            .nth(actual.definition.span.line - 1)
            .unwrap()
            .chars()
            .skip(actual.definition.span.column - 1)
            .take_while(|character| character.is_ascii_alphanumeric() || *character == '_')
            .collect();
        assert_eq!(actual.definition.length, name.len());
        let occurrence: String = source
            .lines()
            .nth(actual.occurrence.span.line - 1)
            .unwrap()
            .chars()
            .skip(actual.occurrence.span.column - 1)
            .take(actual.occurrence.length)
            .collect();
        assert_eq!(occurrence, name);
        assert_eq!(actual.occurrence.length, name.chars().count());
        let cursor = cursor.unwrap();
        assert_eq!(actual.occurrence.span.line, cursor.line);
        assert!(actual.occurrence.span.column <= cursor.column);
        assert!(cursor.column <= actual.occurrence.span.column + actual.occurrence.length);
    }
    actual
}

pub(super) fn check(marked: &str) {
    let _ = query(marked);
}

pub(super) fn declaration(marked: &str, expected: &str) {
    let symbol = query(marked).unwrap();
    let spelling = |text: &str| {
        token::scan(text)
            .unwrap()
            .into_iter()
            .map(|token| (token.kind, token.text))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        spelling(symbol.declaration.as_deref().unwrap()),
        spelling(expected),
        "{marked}"
    );
}

// ^ marks every expected full identifier range; @ marks the cursor.
pub(super) fn highlight(marked: &str) {
    let mut source = String::new();
    let mut position = Span { line: 1, column: 1 };
    let mut cursor = None;
    let mut expected = Vec::new();
    for character in marked.chars() {
        match character {
            '@' => cursor = Some(position),
            '^' => expected.push(position),
            character => {
                source.push(character);
                if character == '\n' {
                    position.line += 1;
                    position.column = 1;
                } else {
                    position.column += 1;
                }
            }
        }
    }
    let expected: Vec<_> = expected
        .into_iter()
        .map(|span| {
            let length = source
                .lines()
                .nth(span.line - 1)
                .unwrap()
                .chars()
                .skip(span.column - 1)
                .take_while(|character| character.is_ascii_alphanumeric() || *character == '_')
                .count();
            assert!(length > 0, "{marked}");
            (span.line, span.column, length)
        })
        .collect();
    let mut actual: Vec<_> = occurrences(&source, cursor.unwrap(), true)
        .into_iter()
        .map(|range| (range.span.line, range.span.column, range.length))
        .collect();
    actual.sort_unstable();
    assert_eq!(actual, expected, "{source}");
}
