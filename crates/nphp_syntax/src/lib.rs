//! Syntax layer of nphp: turns PHP source bytes into tokens and then into
//! an abstract syntax tree ([`ast`]).

pub mod ast;
pub mod lexer;
pub mod parser;
pub mod token;
pub mod version;

pub use lexer::{LexError, LexResult, Lexer, lex, lex_with};
pub use parser::{ParseError, ParseResult, parse, parse_with};
pub use token::{LineIndex, Span, Token, TokenKind};
pub use version::PhpVersion;
