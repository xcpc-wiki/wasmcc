use crate::{Result, Span, parser::Scalar};

/// Classify a literal using the target's integer widths and floating ABI.
pub(crate) fn number_type(spelling: &str, span: Span) -> Result<&'static str> {
    if let Some(scalar) = float_scalar(spelling) {
        return Ok(scalar.name());
    }
    integer_literal(spelling).map(|(_, scalar)| scalar.name()).map_err(|_| crate::Diagnostic {
        span,
        message: cpp_message!(InvalidInteger),
    })
}

pub(crate) fn float_scalar(spelling: &str) -> Option<Scalar> {
    if spelling.starts_with("0x") || spelling.starts_with("0X") || !spelling.contains(['.', 'e', 'E']) {
        return None;
    }
    Some(if spelling.ends_with(['f', 'F']) { Scalar::Float } else { Scalar::Double })
}

pub(crate) fn integer_literal(spelling: &str) -> std::result::Result<(u64, Scalar), ()> {
    use Scalar::*;
    let (value, radix, unsigned, length) = integer(spelling)?;
    let fits_int = value <= i32::MAX as u64;
    let fits_uint = value <= u32::MAX as u64;
    let fits_long_long = value <= i64::MAX as u64;
    let nondecimal = radix != 10;
    let scalar = match (unsigned, length) {
        (true, 0) if fits_uint => UInt,
        (true, 1) if fits_uint => ULong32,
        (true, _) => ULong,
        (false, 0) if fits_int => Int,
        (false, 0) if nondecimal && fits_uint => UInt,
        (false, 1) if fits_int => Long32,
        (false, 1) if nondecimal && fits_uint => ULong32,
        (false, _) if fits_long_long => Long,
        (false, _) if nondecimal => ULong,
        _ => return Err(()),
    };
    Ok((value, scalar))
}

fn without_separators(spelling: &str) -> std::borrow::Cow<'_, str> {
    if spelling.contains('\'') {
        std::borrow::Cow::Owned(spelling.replace('\'', ""))
    } else {
        std::borrow::Cow::Borrowed(spelling)
    }
}

fn integer(spelling: &str) -> std::result::Result<(u64, u32, bool, usize), ()> {
    let body = spelling.trim_end_matches(['u', 'U', 'l', 'L']);
    let suffix = &spelling[body.len()..];
    let unsigned_suffix = suffix
        .strip_prefix(['u', 'U'])
        .or_else(|| suffix.strip_suffix(['u', 'U']));
    let length = unsigned_suffix.unwrap_or(suffix);
    if !matches!(length, "" | "l" | "L" | "ll" | "LL") {
        return Err(());
    }
    let raw = without_separators(body);
    let (digits, radix) = if let Some(digits) = raw.strip_prefix("0x").or_else(|| raw.strip_prefix("0X")) {
        (digits, 16)
    } else if let Some(digits) = raw.strip_prefix("0b").or_else(|| raw.strip_prefix("0B")) {
        (digits, 2)
    } else if raw.starts_with('0') && raw.len() > 1 {
        (&raw[1..], 8)
    } else {
        (raw.as_ref(), 10)
    };
    let value = u64::from_str_radix(digits, radix).map_err(|_| ())?;
    Ok((value, radix, unsigned_suffix.is_some(), length.len()))
}

pub(crate) enum NumberValue {
    Integer(u64),
    Float(f64),
}

/// Decode exactly as literal lowering does, after `number_type` has selected
/// the type. Classification and lowered value decoding keep their existing
/// compiler roles; Hover reuses both.
pub(crate) fn number_value(
    spelling: &str,
    ty: &str,
) -> std::result::Result<NumberValue, ()> {
    if ty == "float" || ty == "double" {
        let body = spelling.strip_suffix(['f', 'F', 'l', 'L']).unwrap_or(spelling);
        let body = without_separators(body);
        let value = if ty == "float" {
            f64::from(body.parse::<f32>().map_err(|_| ())?)
        } else {
            body.parse::<f64>().map_err(|_| ())?
        };
        return value.is_finite().then_some(NumberValue::Float(value)).ok_or(());
    }
    integer(spelling).map(|(value, ..)| NumberValue::Integer(value))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integer_types_consider_base_width_and_suffix() {
        for (spelling, expected) in [
            ("2147483647", "int"),
            ("2147483648", "long long"),
            ("0x80000000", "unsigned int"),
            ("037777777777", "unsigned int"),
            ("0b10000000000000000000000000000000", "unsigned int"),
            ("0x100000000", "long long"),
            ("1'000", "int"),
            ("0xFF'FF", "int"),
            ("1U", "unsigned int"),
            ("1L", "long"),
            ("1LL", "long long"),
            ("1UL", "unsigned long"),
            ("1LU", "unsigned long"),
            ("1ULL", "unsigned long long"),
            ("1LLU", "unsigned long long"),
            ("4294967296U", "unsigned long long"),
            ("2147483648L", "long long"),
            ("0x80000000L", "unsigned long"),
            ("4294967296UL", "unsigned long long"),
            ("0xffffffffffffffffLL", "unsigned long long"),
        ] {
            assert_eq!(number_type(spelling, Span { line: 1, column: 1 }).unwrap(), expected, "{spelling}");
        }
    }

    #[test]
    fn malformed_numeric_literals_are_rejected() {
        for spelling in [
            "0x", "0b2", "09", "1e", "1.2.3", "1f", "1xyzL",
            "18446744073709551616ULL", "1uuu", "1.25ff", "1lL",
            "9223372036854775808", "9223372036854775808LL",
        ] {
            let result = number_type(spelling, Span { line: 1, column: 1 })
                .ok()
                .and_then(|ty| number_value(spelling, ty).ok());
            assert!(result.is_none(), "{spelling}");
        }
    }

    #[test]
    fn decoding_integer_separators_preserves_the_value() {
        assert!(matches!(number_value("0xFF'FFull", "unsigned long long"), Ok(NumberValue::Integer(65535))));
    }
}
