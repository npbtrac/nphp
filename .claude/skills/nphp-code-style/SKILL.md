---
name: nphp-code-style
description: nphp's naming and member-ordering rules. Use whenever writing, editing or reviewing code in this repository (Rust in crates/, PHP in reference/laravel-app/, Python in tools/, shell in reference/): naming functions, methods, variables, constants, types, fields and parameters, and ordering the members of a class, impl block or trait.
---

# nphp code style: names and member order

These rules apply to every name you add or change, in every language in
this repository. They make names predictable: a reader can tell what a name
is (an action or a thing, one value or many) from its shape alone.

Code written before these rules existed is not renamed in bulk. When you
change a function, rename what you touch to follow the rules; don't rewrite
unrelated code.

## Rule 1: functions and methods start with a verb

A function does something, so its name says what it does.

| Don't | Do |
|---|---|
| `fn token_text(&self)` | `fn get_token_text(&self)` |
| `fn precedence(op)` | `fn find_operator_precedence(op)` |
| `fn is_keyword(word)` is fine | `is_`, `has_`, `can_`, `should_` count as verbs for booleans |
| `public function excerpt()` | `public function makeExcerpt()` |
| `def report(items)` | `def write_report(item_list)` |

Common verbs: `get`, `set`, `find`, `read`, `write`, `parse`, `lex`, `build`,
`make`, `create`, `convert`, `check`, `compare`, `collect`, `emit`, `push`,
`skip`, `expect`, `handle`, `render`, `run`, `load`, `store`.

## Rule 2: every name has at least two words

Variables, parameters, fields, constants, functions, methods, types,
traits, enums, modules and files all use two words or more. One word is
almost never specific enough in a compiler, where "token", "node", "value"
and "type" each mean several things.

| Don't | Do |
|---|---|
| `let pos = ...` | `let byte_offset = ...` |
| `let i = 0` | `let char_index = 0` |
| `for t in tokens` | `for token_item in token_items` |
| `struct Parser` (new types) | `struct StatementParser` |
| `const MAX: usize` | `const MAX_NESTING_DEPTH: usize` |
| `$user` | `$currentUser` |
| `|x| x + 1` | `|line_number| line_number + 1` |

Two words joined by the language's convention count as two words:
`snake_case` in Rust, Python and shell; `camelCase` for PHP variables and
methods; `PascalCase` for types and PHP classes; `SCREAMING_SNAKE_CASE`
for constants.

## Rule 3: no irregular plural nouns

A name may use a **regular plural**: one that is exactly the singular
noun plus `s`, so the singular is found by dropping the `s` (`tokens`,
`shards`, `errors`, `posts`, `list_shards`).

Any other plural is **irregular**, and a name never uses it: plurals in
`-ies` (`categories`), `-es` (`boxes`, `matches`, `statuses`), `-ves`
(`leaves`), changed words (`children`, `people`, `indices`, `criteria`),
and nouns with no plural of their own (`news`, `data`, `series`,
`information`). Use the **singular** noun followed by a collection suffix
instead:

- `_items` (preferred) for any collection: `Vec`, slice, array, list, set,
  iterator;
- `_elements` when the items are elements of a structure (array elements,
  AST child elements);
- `_map` for a map keyed by something (`HashMap`, PHP associative array
  used as a lookup), for example `keyword_kind_map`.

The suffix is always fine for regular plurals too: `token_items` and
`tokens` are both correct.

| Don't | Do |
|---|---|
| `product_categories` | `product_category_items` |
| `news` | `news_items` |
| `children` | `child_node_items` |
| `indices` | `byte_index_items` |
| `matches` | `regex_match_items` |
| `$categories` | `$categoryItems` |
| `count` of things | `token_count` (a count is one number, so no suffix) |

Regular plurals that are fine: `tokens`, `shards`, `error_lines`, `$posts`,
`fn collect_arguments()`, `fn list_shards()`, `class SettingStore` or
`class Settings`.

Type names are singular (`TokenKind`, not `TokenKinds`). A type that
holds many things takes a collection suffix: `TokenItemList`,
`ErrorItemSet`.

## Rule 4: members in order of visibility

Inside a class, `impl` block or trait, declare members from most to least
visible, and constants before methods in each group:

1. public constants, then public methods;
2. protected constants, then protected methods;
3. private constants, then private methods.

PHP:

```php
class PostSummaryRenderer
{
    public const string DEFAULT_SEPARATOR = ' · ';

    public function renderSummary(Post $blogPost): string { ... }

    protected const int EXCERPT_WORD_LIMIT = 30;

    protected function makeExcerpt(string $bodyText): string { ... }

    private function stripBlockMarkup(string $bodyText): string { ... }
}
```

Properties follow the same order: public, protected, private (in PHP,
properties go before methods in each group, after constants).

Rust has no `protected`; its levels map like this:

| PHP | Rust |
|---|---|
| public | `pub` |
| protected | `pub(crate)`, `pub(super)`, `pub(in ...)` |
| private | no modifier |

```rust
impl StatementParser<'src> {
    pub const MAX_NESTING_DEPTH: usize = 10_000;

    pub fn parse_statement_items(&mut self) -> Vec<Stmt> { ... }

    pub(crate) fn expect_semicolon_token(&mut self) -> bool { ... }

    const LOOKAHEAD_LIMIT: usize = 2;

    fn skip_trivia_items(&mut self) { ... }
}
```

Struct fields follow the same order: `pub`, then `pub(crate)`, then
private.

## Exceptions

Only names that something outside our control fixes:

- methods required by a trait or interface you implement (`fmt`, `next`,
  `from`, `eq`, `default`, `drop`; PHP's `__construct`, `__toString`,
  `handle`, `up`, `down`, `boot`);
- Rust's `new` constructor convention;
- names a framework looks up by convention, such as an Eloquent relation
  (`posts()`), a Laravel attribute accessor, a PHPUnit `setUp`, a Blade
  component property or a route parameter;
- names that copy PHP itself: token kinds that mirror `T_*` names, PHP
  function names in an extension (`strlen`), and PHP keywords;
- file and directory names fixed by tools (`Cargo.toml`, `mod.rs`,
  `lib.rs`, `main.rs`, `tests.rs`, `artisan`).

When one of these forces a name, leave it as it is; everything you name
around it still follows the rules.

## Before you finish

Read through your diff once for names only:

- every new function or method starts with a verb;
- every new name has at least two words;
- no new name contains an irregular plural (`categories`, `children`,
  `news`); those collections end in `_items`, `_elements` or `_map`;
- members are ordered public, protected, private, constants first.
