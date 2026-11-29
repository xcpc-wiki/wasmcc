use super::{Token, scan};
use crate::{Result, Span, error, source::SourceMap};
use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    mem, slice, vec,
};

#[derive(Clone)]
pub(super) struct Macro {
    pub params: Option<Vec<String>>,
    pub body: Vec<Token>,
    pub source_arguments: bool,
}

#[derive(Clone)]
struct RescanToken<'a> {
    token: Cow<'a, Token>,
    hidden: usize,
    hide_origins: bool,
}

impl RescanToken<'_> {
    fn is(&self, text: &str) -> bool {
        is(&self.token, text)
    }
}

fn is(token: &Token, text: &str) -> bool {
    token.kind == 0 && token.text == text
}

// Sets share tails in this arena. Zero is the empty set, including on source
// tokens. Keeping suppression on tokens lets a replacement meet its caller's
// input without either losing or extending the replacement's suppression.
#[derive(Default)]
struct HideSets<'a> {
    entries: Vec<(&'a str, usize)>,
    // Avoid walking long chains of distinct aliases for names new to this
    // rescan. Once names repeat, check their exact membership.
    names: HashSet<&'a str>,
}

impl<'a> HideSets<'a> {
    fn clear(&mut self) {
        self.entries.clear();
        self.names.clear();
    }

    fn contains(&self, mut set: usize, name: &str) -> bool {
        if set == 0 || !self.names.contains(name) {
            return false;
        }
        while set != 0 {
            let (entry, tail) = self.entries[set - 1];
            if entry == name {
                return true;
            }
            set = tail;
        }
        false
    }

    fn add(&mut self, set: usize, name: &'a str) -> usize {
        self.names.insert(name);
        self.entries.push((name, set));
        self.entries.len()
    }

    fn common_tail(&self, mut left: usize, mut right: usize) -> usize {
        while left != right {
            if left > right {
                left = self.entries[left - 1].1;
            } else {
                right = self.entries[right - 1].1;
            }
        }
        left
    }

    fn union(&mut self, mut left: usize, mut right: usize) -> usize {
        if left == 0 {
            return right;
        }
        if right == 0 {
            return left;
        }
        let common = self.common_tail(left, right);
        while right != common {
            let (name, tail) = self.entries[right - 1];
            if !self.contains(left, name) {
                left = self.add(left, name);
            }
            right = tail;
        }
        left
    }

    fn intersection(&mut self, mut left: usize, right: usize) -> usize {
        if left == 0 || right == 0 {
            return 0;
        }
        let common = self.common_tail(left, right);
        let mut result = common;
        if right != common {
            while left != common {
                let (name, tail) = self.entries[left - 1];
                if self.contains(right, name) {
                    result = self.add(result, name);
                }
                left = tail;
            }
        }
        result
    }
}

#[derive(Default)]
struct Input<'a> {
    source: slice::Iter<'a, Token>,
    replacements: Vec<vec::IntoIter<RescanToken<'a>>>,
}

impl<'a> Input<'a> {
    fn next(&mut self) -> Option<RescanToken<'a>> {
        while let Some(frame) = self.replacements.last_mut() {
            if let Some(token) = frame.next() {
                return Some(token);
            }
            self.replacements.pop();
        }
        self.source.next().map(|token| RescanToken {
            token: Cow::Borrowed(token),
            hidden: 0,
            hide_origins: false,
        })
    }

    fn peek(&self) -> Option<&Token> {
        self.replacements
            .iter()
            .rev()
            .find_map(|frame| frame.as_slice().first().map(|token| token.token.as_ref()))
            .or_else(|| self.source.as_slice().first())
    }

    fn push(&mut self, tokens: Vec<RescanToken<'a>>) {
        if !tokens.is_empty() {
            while self.replacements.last().is_some_and(|frame| frame.len() == 0) {
                self.replacements.pop();
            }
            self.replacements.push(tokens.into_iter());
        }
    }
}

struct Argument<'a> {
    raw: Vec<RescanToken<'a>>,
    expanded: Vec<RescanToken<'a>>,
    needs_raw: bool,
    needs_expansion: bool,
}

struct Invocation<'a> {
    token: RescanToken<'a>,
    mac: &'a Macro,
    args: HashMap<&'a str, Argument<'a>>,
    next_arg: usize,
}

impl<'a> Invocation<'a> {
    fn parse(
        mut token: RescanToken<'a>,
        name: &'a str,
        mac: &'a Macro,
        input: &mut Input<'a>,
        hides: &mut HideSets<'a>,
    ) -> Result<Self> {
        let mut args: HashMap<_, _> = HashMap::new();
        if let Some(params) = &mac.params {
            input.next(); // Opening parenthesis, already checked by the caller.
            let mut pieces = vec![vec![]];
            let mut level = 0;
            loop {
                let Some(x) = input.next() else {
                    return error(token.token.span, cpp_message!(MacroInvocationClosingParen));
                };
                if x.is(")") && level == 0 {
                    // Only suppression shared by both ends of a function-like
                    // invocation carries into its replacement.
                    token.hidden = hides.intersection(token.hidden, x.hidden);
                    break;
                }
                if x.is(",") && level == 0 {
                    pieces.push(vec![]);
                } else {
                    if x.token.kind == 0 {
                        match x.token.text.as_str() {
                            "(" | "[" | "{" => level += 1,
                            ")" | "]" | "}" => level -= 1,
                            _ => {}
                        }
                    }
                    pieces.last_mut().unwrap().push(x);
                }
            }
            if params.is_empty() && pieces[0].is_empty() {
                pieces.clear();
            }
            if pieces.len() != params.len() {
                return error(token.token.span, cpp_message!(MacroArgumentCount));
            }
            args.extend(params.iter().zip(pieces).map(|(param, raw)| {
                (
                    param.as_str(),
                    Argument {
                        raw,
                        expanded: vec![],
                        needs_raw: false,
                        needs_expansion: false,
                    },
                )
            }));
            for (i, b) in mac.body.iter().enumerate() {
                if b.kind == 0 && let Some(arg) = args.get_mut(b.text.as_str()) {
                    if Self::raw_operand(&mac.body, i) {
                        arg.needs_raw = true;
                    } else {
                        arg.needs_expansion = true;
                    }
                }
            }
        }
        token.hidden = hides.add(token.hidden, name);
        Ok(Self {
            token,
            mac,
            args,
            next_arg: 0,
        })
    }

    fn raw_operand(body: &[Token], i: usize) -> bool {
        (i > 0 && (is(&body[i - 1], "#") || is(&body[i - 1], "##")))
            || body.get(i + 1).is_some_and(|next| is(next, "##"))
    }

    fn next_argument(&mut self) -> Option<Vec<RescanToken<'a>>> {
        let params = self.mac.params.as_ref()?;
        while let Some(param) = params.get(self.next_arg) {
            self.next_arg += 1;
            let arg = self.args.get_mut(param.as_str()).unwrap();
            if arg.needs_expansion && !arg.raw.is_empty() {
                return Some(if arg.needs_raw {
                    arg.raw.clone()
                } else {
                    mem::take(&mut arg.raw)
                });
            }
        }
        None
    }

    fn finish_argument(&mut self, expanded: Vec<RescanToken<'a>>) {
        let param = &self.mac.params.as_ref().unwrap()[self.next_arg - 1];
        self.args.get_mut(param.as_str()).unwrap().expanded = expanded;
    }

    fn replace<const SYMBOLS: bool>(self, hides: &mut HideSets<'a>) -> Result<Vec<RescanToken<'a>>> {
        let span = self.token.token.span;
        let hidden = self.token.hidden;
        // Synthetic expansions hide final spelling locations, not the spans
        // used while rescanning their replacement tokens.
        let hide_origins = self.token.hide_origins || (SYMBOLS && !self.mac.source_arguments);
        let mut body: Vec<RescanToken<'a>> = vec![];
        let mut tokens = self.mac.body.iter().enumerate();
        let mut left_nonempty = false;
        while let Some((mut i, mut b)) = tokens.next() {
            let paste = is(b, "##");
            if paste {
                if i == 0 {
                    return error(span, cpp_message!(TokenPasteLeft));
                }
                (i, b) = tokens
                    .next()
                    .filter(|(_, token)| !is(token, "##"))
                    .ok_or_else(|| crate::Diagnostic {
                        span,
                        message: cpp_message!(TokenPasteRight),
                    })?;
            }
            let (first, rest) = if is(b, "#") && self.mac.params.is_some() {
                let arg = tokens
                    .next()
                    .filter(|(_, token)| token.kind == 0)
                    .and_then(|(_, token)| self.args.get(token.text.as_str()))
                    .ok_or_else(|| crate::Diagnostic {
                        span,
                        message: cpp_message!(StringifyMacroParam),
                    })?;
                (
                    Some(RescanToken {
                        token: Cow::Owned(Token {
                            text: stringify(&arg.raw),
                            kind: 2,
                            span,
                            #[cfg(feature = "lsp")]
                            source_length: 0,
                        }),
                        hidden,
                        hide_origins,
                    }),
                    &[][..],
                )
            } else if b.kind == 0 && let Some(arg) = self.args.get(b.text.as_str()) {
                let arg = if Self::raw_operand(&self.mac.body, i) {
                    &arg.raw
                } else {
                    &arg.expanded
                };
                match arg.split_first() {
                    Some((first, rest)) => (Some(first.clone()), rest),
                    None => (None, &[][..]),
                }
            } else {
                let mut token = b.clone();
                token.span = span;
                #[cfg(feature = "lsp")]
                {
                    token.source_length = 0;
                    if SYMBOLS && self.mac.source_arguments {
                        token.span = Span { line: 0, column: 0 };
                    }
                }
                (
                    Some(RescanToken {
                        token: Cow::Owned(token),
                        hidden,
                        hide_origins,
                    }),
                    &[][..],
                )
            };
            if let Some(mut first) = first {
                let paste = paste && left_nonempty;
                first.hidden = hides.union(hidden, first.hidden);
                first.hide_origins |= hide_origins;
                if paste {
                    let left = body.last_mut().unwrap();
                    let joined = format!("{}{}", left.token.text, first.token.text);
                    let mut scanned = scan(&joined)?;
                    scanned.pop();
                    if scanned.len() != 1 || scanned[0].text != joined {
                        return error(span, cpp_message!(InvalidTokenPaste));
                    }
                    let mut token = scanned.pop().unwrap();
                    token.span = span;
                    *left = RescanToken {
                        token: Cow::Owned(token),
                        hidden: hides.intersection(left.hidden, first.hidden),
                        hide_origins,
                    };
                } else {
                    body.push(first);
                }
                body.extend(rest.iter().cloned().map(|mut token| {
                    token.hidden = hides.union(hidden, token.hidden);
                    token.hide_origins |= hide_origins;
                    token
                }));
                left_nonempty = true;
            } else if !paste {
                // An empty argument next to ## is a placemarker, not an
                // invitation to paste the preceding replacement-list token.
                left_nonempty = false;
            }
        }
        Ok(body)
    }
}

struct Prescan<'a> {
    input: Input<'a>,
    output: Vec<RescanToken<'a>>,
    invocation: Invocation<'a>,
}

fn emit(mut token: Token, hide_origins: bool, out: &mut Vec<Token>) {
    if hide_origins {
        token.span = Span { line: 0, column: 0 };
    }
    out.push(token);
}

fn stringify(tokens: &[RescanToken<'_>]) -> String {
    let mut text = String::new();
    for token in tokens {
        let token = &token.token;
        if !text.is_empty() {
            text.push(' ');
        }
        let quote = match token.kind {
            2 => '"',
            3 => '\'',
            _ => {
                text.push_str(&token.text);
                continue;
            }
        };
        text.push(quote);
        for ch in token.text.chars() {
            match ch {
                '\0' => text.push_str("\\0"),
                '\n' => text.push_str("\\n"),
                '\r' => text.push_str("\\r"),
                '\t' => text.push_str("\\t"),
                ch => {
                    if ch == quote || ch == '\\' {
                        text.push('\\');
                    }
                    text.push(ch);
                }
            }
        }
        text.push(quote);
    }
    text
}

pub(super) fn expand<const SYMBOLS: bool>(
    t: &[Token],
    m: &HashMap<String, Macro>,
    origins: &SourceMap,
) -> Result<Vec<Token>> {
    let mut input = Input {
        source: t.iter(),
        ..Input::default()
    };
    let mut hides = HideSets::default();
    let mut suspended: Vec<Prescan<'_>> = vec![];
    let mut invocation: Option<Invocation<'_>> = None;
    let mut argument = vec![];
    let mut out = vec![];
    loop {
        if let Some(mut pending) = invocation.take() {
            if let Some(raw) = pending.next_argument() {
                // Rescan an argument in isolation before substituting it;
                // its lookahead must not borrow the caller's following tokens.
                suspended.push(Prescan {
                    input: mem::take(&mut input),
                    output: mem::take(&mut argument),
                    invocation: pending,
                });
                input.push(raw);
            } else {
                input.push(pending.replace::<SYMBOLS>(&mut hides)?);
            }
            continue;
        }
        let Some(mut token) = input.next() else {
            let Some(mut frame) = suspended.pop() else {
                break;
            };
            frame.invocation.finish_argument(argument);
            argument = frame.output;
            input = frame.input;
            invocation = Some(frame.invocation);
            continue;
        };
        if !hides.entries.is_empty() && suspended.is_empty() && input.replacements.is_empty() {
            // No live replacement or prescanned argument can refer to these
            // sets once input has returned to the original source stream.
            hides.clear();
        }
        if token.token.kind == 0 {
            let text = token.token.text.as_str();
            if matches!(text, "__FILE__" | "__LINE__") {
                let location = origins.location(token.token.span);
                let (kind, text) = if text == "__FILE__" {
                    (2, location.file.to_owned())
                } else {
                    (1, location.line.to_string())
                };
                token.token = Cow::Owned(Token {
                    kind,
                    text,
                    span: token.token.span,
                    #[cfg(feature = "lsp")]
                    source_length: 0,
                });
            } else if let Some((name, mac)) = m.get_key_value(text)
                && !hides.contains(token.hidden, name)
                && (mac.params.is_none() || input.peek().is_some_and(|next| is(next, "(")))
            {
                invocation = Some(Invocation::parse(token, name, mac, &mut input, &mut hides)?);
                continue;
            }
        }
        if suspended.is_empty() {
            emit(token.token.into_owned(), token.hide_origins, &mut out);
        } else {
            argument.push(token);
        }
    }
    Ok(out)
}
