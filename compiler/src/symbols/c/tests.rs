use super::*;

pub(super) fn position(source: &str, needle: &str, occurrence: usize) -> Span {
    let byte = source.match_indices(needle).nth(occurrence).unwrap().0;
    let prefix = &source[..byte];
    Span {
        line: prefix.chars().filter(|&ch| ch == '\n').count() + 1,
        column: prefix.rsplit('\n').next().unwrap().chars().count() + 1,
    }
}

fn completion_items(marked: &str) -> Vec<(String, u8, Option<String>)> {
    let cursor = position(marked, "|", 0);
    let source = marked.replacen('|', "", 1);
    super::super::complete(&source, crate::Language::C, cursor)
        .map(|completion| {
            completion
                .items
                .into_iter()
                .map(|item| (item.label, item.kind, item.detail))
                .collect()
        })
        .unwrap_or_default()
}

pub(super) fn assert_completion(marked: &str, expected: &[(&str, u8, &str)]) {
    let mut expected: Vec<_> = expected
        .iter()
        .map(|&(label, kind, detail)| (label.to_owned(), kind, Some(detail.to_owned())))
        .collect();
    let mut actual = completion_items(marked);
    expected.sort_unstable();
    actual.sort_unstable();
    assert_eq!(actual, expected, "{marked}");
}

pub(super) fn highlight_ranges(source: &str, cursor: Span) -> Vec<(usize, usize, usize)> {
    occurrences(source, cursor, true)
        .into_iter()
        .map(|range| (range.span.line, range.span.column, range.length))
        .collect()
}

pub(super) fn assert_highlights(
    source: &str,
    needle: &str,
    occurrence: usize,
    expected: &[(&str, usize)],
) {
    let mut expected: Vec<_> = expected
        .iter()
        .map(|&(needle, occurrence)| {
            let span = position(source, needle, occurrence);
            let length = needle
                .chars()
                .take_while(|ch| ch.is_ascii_alphanumeric() || *ch == '_')
                .count();
            (span.line, span.column, length)
        })
        .collect();
    let mut actual = highlight_ranges(source, position(source, needle, occurrence));
    expected.sort_unstable();
    actual.sort_unstable();
    assert_eq!(actual, expected, "selection {needle:?} #{occurrence} in {source:?}");
}

pub(super) fn assert_highlight_group(source: &str, occurrences: &[(&str, usize)]) {
    // Check selection from both sides of the declaration/reference group.
    if let Some(&(needle, occurrence)) = occurrences.first() {
        assert_highlights(source, needle, occurrence, occurrences);
    }
    if occurrences.len() > 1 {
        let &(needle, occurrence) = occurrences.last().unwrap();
        assert_highlights(source, needle, occurrence, occurrences);
    }
}

pub(super) fn assert_definition(
    source: &str,
    use_text: &str,
    use_n: usize,
    decl_text: &str,
    decl_n: usize,
) {
    let result = find(source, position(source, use_text, use_n)).unwrap();
    let expected = position(source, decl_text, decl_n);
    assert_eq!(
        (result.definition.span.line, result.definition.span.column),
        (expected.line, expected.column)
    );
    let name: String = source
        .lines()
        .nth(expected.line - 1)
        .unwrap()
        .chars()
        .skip(expected.column - 1)
        .take_while(|ch| ch.is_ascii_alphanumeric() || *ch == '_')
        .collect();
    assert_eq!(result.definition.length, name.len());
    let occurrence = position(source, use_text, use_n);
    assert_eq!(
        (result.occurrence.span.line, result.occurrence.span.column),
        (occurrence.line, occurrence.column)
    );
    assert_eq!(result.occurrence.length, name.len());
}

pub(super) fn assert_hover(source: &str, needle: &str, occurrence: usize, declaration: &str) {
    let expected = position(source, needle, occurrence);
    let mut cursor = expected;
    let length = needle
        .chars()
        .take_while(|ch| ch.is_ascii_alphanumeric() || *ch == '_')
        .count();
    cursor.column += length / 2;
    let (declaration_text, range) = hover(source, cursor).unwrap();
    let actual: Vec<_> = lexer::lex(&declaration_text)
        .unwrap()
        .into_iter()
        .map(|token| token.kind)
        .collect();
    let expected_tokens: Vec<_> = lexer::lex(declaration)
        .unwrap()
        .into_iter()
        .map(|token| token.kind)
        .collect();
    assert_eq!(actual, expected_tokens);
    assert_eq!(
        (range.span.line, range.span.column),
        (expected.line, expected.column)
    );
    assert_eq!(range.length, length);
}
