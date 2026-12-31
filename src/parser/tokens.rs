//! Logos-based tokenizer for the expression grammar.
//!
//! Replaces the LALRPOP built-in matcher (runtime-compiled terminal regexes)
//! with a compile-time DFA. Token literals mirror `grammar.lalrpop` with two
//! deliberate deviations: `**` was added (power synonym of `^`), and the
//! number literal no longer swallows a leading minus (Python-style: `-` is
//! always a separate `Minus` token, so spacing never changes meaning).
//! `Display` prints the canonical token text so that lalrpop's
//! `Unrecognized token \`X\`` error format stays identical.

use logos::Logos;
use std::fmt;

/// Expression tokens. Fixed variants mirror the grammar's inline string
/// terminals; `Ident`/`Number`/`Uuid` mirror its regex terminals, carrying
/// the matched slice so number parsing and error text stay in the grammar.
///
/// Declaration order is significant for equal-length ties (`or`/`and` vs
/// `Ident`): fixed keyword tokens come first, matching the built-in
/// matcher's terminal declaration order.
#[derive(Logos, Debug, Clone, Copy, PartialEq, Eq)]
#[logos(skip r"[ \t\r\n]+")]
pub enum Tok<'input> {
    #[token("or")]
    Or,
    #[token("and")]
    And,
    #[token("not")]
    Not,
    #[token("?")]
    Question,
    #[token(":")]
    Colon,
    #[token("==")]
    Eq,
    #[token("!=")]
    Ne,
    #[token("<")]
    Lt,
    #[token("<=")]
    Le,
    #[token(">")]
    Gt,
    #[token(">=")]
    Ge,
    #[token("+")]
    Plus,
    #[token("-")]
    Minus,
    #[token("*")]
    Star,
    #[token("**")]
    StarStar,
    #[token("/")]
    Slash,
    #[token("//")]
    SlashSlash,
    #[token("%")]
    Percent,
    #[token("^")]
    Caret,
    #[token("(")]
    LParen,
    #[token(")")]
    RParen,
    #[token(",")]
    Comma,
    #[token("{")]
    LBrace,
    #[token("}")]
    RBrace,

    #[regex(r"[a-zA-Z_][a-zA-Z0-9_]*")]
    Ident(&'input str),

    #[regex(r"\d+(\.\d+)?([eE][+-]?\d+)?")]
    Number(&'input str),

    #[regex(r"[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}")]
    Uuid(&'input str),
}

/// Item type LALRPOP's generated parser consumes for an external lexer:
/// `(start, token, end)` pairs with a raw error value. Tokenization failures
/// carry the same text the built-in matcher produced (`Invalid token at N`),
/// which lalrpop surfaces as a `User` error, keeping Python-visible output
/// identical.
pub type LexItem<'input> = Result<(usize, Tok<'input>, usize), String>;

/// Adapts a logos lexer into the (start, tok, end) stream LALRPOP expects.
pub struct TokenStream<'input> {
    inner: logos::Lexer<'input, Tok<'input>>,
}

impl<'input> TokenStream<'input> {
    pub fn new(input: &'input str) -> Self {
        Self {
            inner: Tok::lexer(input),
        }
    }
}

impl<'input> Iterator for TokenStream<'input> {
    type Item = LexItem<'input>;

    fn next(&mut self) -> Option<LexItem<'input>> {
        match self.inner.next() {
            Some(Ok(tok)) => {
                let span = self.inner.span();
                Some(Ok((span.start, tok, span.end)))
            }
            Some(Err(_)) => Some(Err(format!(
                "Invalid token at {}",
                self.inner.span().start
            ))),
            None => None,
        }
    }
}

/// Canonical token text — what `Unrecognized token \`X\`` must print.
impl fmt::Display for Tok<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Tok::Or => write!(f, "or"),
            Tok::And => write!(f, "and"),
            Tok::Not => write!(f, "not"),
            Tok::Question => write!(f, "?"),
            Tok::Colon => write!(f, ":"),
            Tok::Eq => write!(f, "=="),
            Tok::Ne => write!(f, "!="),
            Tok::Lt => write!(f, "<"),
            Tok::Le => write!(f, "<="),
            Tok::Gt => write!(f, ">"),
            Tok::Ge => write!(f, ">="),
            Tok::Plus => write!(f, "+"),
            Tok::Minus => write!(f, "-"),
            Tok::Star => write!(f, "*"),
            Tok::StarStar => write!(f, "**"),
            Tok::Slash => write!(f, "/"),
            Tok::SlashSlash => write!(f, "//"),
            Tok::Percent => write!(f, "%"),
            Tok::Caret => write!(f, "^"),
            Tok::LParen => write!(f, "("),
            Tok::RParen => write!(f, ")"),
            Tok::Comma => write!(f, ","),
            Tok::LBrace => write!(f, "{{"),
            Tok::RBrace => write!(f, "}}"),
            Tok::Ident(s) | Tok::Number(s) | Tok::Uuid(s) => write!(f, "{s}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Tok;
    use logos::Logos;

    fn toks<'a>(input: &'a str) -> Vec<(Tok<'a>, &'a str)> {
        let mut out = vec![];
        let mut lx = Tok::lexer(input);
        while let Some(r) = lx.next() {
            let s = lx.slice();
            out.push((r.unwrap(), s));
        }
        out
    }

    #[test]
    fn fixed_tokens() {
        let got = toks("or and not ? : == != < <= > >= + - * ** / // % ^ ( ) , { }");
        let want: Vec<(Tok, &str)> = vec![
            (Tok::Or, "or"),
            (Tok::And, "and"),
            (Tok::Not, "not"),
            (Tok::Question, "?"),
            (Tok::Colon, ":"),
            (Tok::Eq, "=="),
            (Tok::Ne, "!="),
            (Tok::Lt, "<"),
            (Tok::Le, "<="),
            (Tok::Gt, ">"),
            (Tok::Ge, ">="),
            (Tok::Plus, "+"),
            (Tok::Minus, "-"),
            (Tok::Star, "*"),
            (Tok::StarStar, "**"),
            (Tok::Slash, "/"),
            (Tok::SlashSlash, "//"),
            (Tok::Percent, "%"),
            (Tok::Caret, "^"),
            (Tok::LParen, "("),
            (Tok::RParen, ")"),
            (Tok::Comma, ","),
            (Tok::LBrace, "{"),
            (Tok::RBrace, "}"),
        ];
        assert_eq!(got, want);
    }

    #[test]
    fn regex_payload_tokens() {
        assert_eq!(toks("a1"), vec![(Tok::Ident("a1"), "a1")]);
        assert_eq!(toks("min"), vec![(Tok::Ident("min"), "min")]);
        assert_eq!(toks("2"), vec![(Tok::Number("2"), "2")]);
        assert_eq!(toks("1.5"), vec![(Tok::Number("1.5"), "1.5")]);
        assert_eq!(toks("1e3"), vec![(Tok::Number("1e3"), "1e3")]);
        assert_eq!(toks("1.5E+2"), vec![(Tok::Number("1.5E+2"), "1.5E+2")]);
        assert_eq!(
            toks("550e8400-e29b-41d4-a716-446655440000"),
            vec![(Tok::Uuid("550e8400-e29b-41d4-a716-446655440000"), "550e8400-e29b-41d4-a716-446655440000")]
        );
    }

    #[test]
    fn whitespace_is_skipped() {
        assert_eq!(toks("1 + 2"), vec![(Tok::Number("1"), "1"), (Tok::Plus, "+"), (Tok::Number("2"), "2")]);
        assert_eq!(toks("1\t+\n2"), vec![(Tok::Number("1"), "1"), (Tok::Plus, "+"), (Tok::Number("2"), "2")]);
        assert_eq!(toks("   "), vec![]);
    }

    #[test]
    fn longest_match_operators() {
        assert_eq!(toks("1//2"), vec![(Tok::Number("1"), "1"), (Tok::SlashSlash, "//"), (Tok::Number("2"), "2")]);
        assert_eq!(toks("1<=2"), vec![(Tok::Number("1"), "1"), (Tok::Le, "<="), (Tok::Number("2"), "2")]);
        assert_eq!(toks("1==2"), vec![(Tok::Number("1"), "1"), (Tok::Eq, "=="), (Tok::Number("2"), "2")]);
        assert_eq!(toks("1**2"), vec![(Tok::Number("1"), "1"), (Tok::StarStar, "**"), (Tok::Number("2"), "2")]);
        assert_eq!(toks("2***3"), vec![(Tok::Number("2"), "2"), (Tok::StarStar, "**"), (Tok::Star, "*"), (Tok::Number("3"), "3")]);
    }

    #[test]
    fn minus_is_always_a_separate_token() {
        // Python-style: `-` lexes as Minus; there are no glued negative literals.
        assert_eq!(toks("2-3"), vec![(Tok::Number("2"), "2"), (Tok::Minus, "-"), (Tok::Number("3"), "3")]);
        assert_eq!(toks("1--1"), vec![(Tok::Number("1"), "1"), (Tok::Minus, "-"), (Tok::Minus, "-"), (Tok::Number("1"), "1")]);
        assert_eq!(toks("-1"), vec![(Tok::Minus, "-"), (Tok::Number("1"), "1")]);
    }

    #[test]
    fn invalid_chars_error() {
        let mut lx = Tok::lexer("$");
        assert!(lx.next().unwrap().is_err());
        let mut lx = Tok::lexer("=");
        assert!(lx.next().unwrap().is_err());
        let mut lx = Tok::lexer("1.2.3");
        assert!(matches!(lx.next(), Some(Ok(Tok::Number("1.2"))))); // "1.2"
        assert!(lx.next().unwrap().is_err()); // "." at offset 3
    }

    #[test]
    fn display_prints_canonical_text() {
        assert_eq!(Tok::Star.to_string(), "*");
        assert_eq!(Tok::Or.to_string(), "or");
        assert_eq!(Tok::SlashSlash.to_string(), "//");
        assert_eq!(Tok::StarStar.to_string(), "**");
        assert_eq!(Tok::Number("3").to_string(), "3");
        assert_eq!(Tok::Ident("min").to_string(), "min");
    }

    #[test]
    fn derive_is_logos() {
        // Compile-time proof the derive exists (used by the grammar adapter).
        fn assert_logos<T: Logos<'static>>() {}
        assert_logos::<Tok<'static>>();
    }
}
