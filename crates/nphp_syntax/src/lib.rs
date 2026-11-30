//! Syntax layer of nphp: turns PHP source bytes into tokens (and, soon, a
//! syntax tree).

pub mod lexer;
pub mod token;

pub use lexer::{LexError, LexResult, Lexer, lex};
pub use token::{LineIndex, Span, Token, TokenKind};
