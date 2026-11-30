//! Syntax layer of nphp: turns PHP source bytes into tokens (and, soon, a
//! syntax tree).

pub mod lexer;
pub mod token;
pub mod version;

pub use lexer::{LexError, LexResult, Lexer, lex, lex_with};
pub use token::{LineIndex, Span, Token, TokenKind};
pub use version::PhpVersion;
