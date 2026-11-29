pub(crate) const COMMA: u8 = 1;
pub(crate) const ASSIGNMENT: u8 = 2;
pub(crate) const CONDITIONAL: u8 = 3;
pub(crate) const UNARY: u8 = 14;

pub(crate) fn infix_precedence(op: &str) -> Option<u8> {
    Some(match op {
        "," => COMMA,
        "=" | "+=" | "-=" | "*=" | "/=" | "%=" | "&=" | "|=" | "^=" | "<<=" | ">>=" => ASSIGNMENT,
        "||" => 4,
        "&&" => 5,
        "|" => 6,
        "^" => 7,
        "&" => 8,
        "==" | "!=" => 9,
        "<" | ">" | "<=" | ">=" => 10,
        "<<" | ">>" => 11,
        "+" | "-" => 12,
        "*" | "/" | "%" => 13,
        _ => return None,
    })
}

pub(crate) fn infix_rhs_min(precedence: u8) -> u8 {
    if precedence == ASSIGNMENT { precedence } else { precedence + 1 }
}
