//! Syntax layer of nphp: turns PHP source bytes into tokens and then into
//! an abstract syntax tree ([`syntax_tree`]).

pub mod php_lexer;
pub mod php_parser;
pub mod php_token;
pub mod php_token_stream;
pub mod php_version;
pub mod syntax_tree;

pub use php_lexer::{LexError, LexResult, PhpLexer, lex_source, lex_source_with_version};
pub use php_parser::{ParseError, ParseResult, parse_source, parse_source_with_version};
pub use php_token::{LineIndex, PhpToken, SourceSpan, TokenKind};
pub use php_token_stream::{StreamToken, split_into_stream_tokens};
pub use php_version::PhpVersion;
