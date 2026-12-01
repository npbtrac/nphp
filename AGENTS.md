# Instructions for AI coding agents

Read these before changing anything:

- [CONTRIBUTING.md](CONTRIBUTING.md): the project rules (PHP 8.5 is always
  right, follow the roadmap order, a test with every change, hostile input
  must never crash nphp) and the commands to run before a pull request.
- [.claude/skills/nphp-code-style/SKILL.md](.claude/skills/nphp-code-style/SKILL.md):
  the naming and member-ordering rules. Apply them to every name you add or
  change, in every language in this repository:
  1. functions and methods start with a verb;
  2. every name has at least two words;
  3. no plural nouns: collections are the singular noun plus `_items`
     (preferred), `_elements` or `_map`, for example
     `product_category_items`, not `product_categories`;
  4. members are ordered public, then protected (`pub(crate)` in Rust),
     then private, with constants before methods in each group.
- [dev-docs/00-overview.md](dev-docs/00-overview.md) and
  [dev-docs/01-how-to-start.md](dev-docs/01-how-to-start.md): the design,
  the roadmap and how the code is organized.

Before finishing, run:

```bash
cargo fmt --all && cargo clippy --workspace --all-targets -- -D warnings && NPHP_REQUIRE_PHP=1 cargo test
```
