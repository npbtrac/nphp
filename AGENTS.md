# Instructions for AI coding agents

Read these before changing anything:

- [CONTRIBUTING.md](CONTRIBUTING.md): the project rules (PHP 8.5 is always
  right, follow the roadmap order, a test with every change, hostile input
  must never crash nphp, nothing beyond the list of what nphp understands,
  two modes with two promises)
  and the commands to run before a pull request.
- [.claude/skills/nphp-code-style/SKILL.md](.claude/skills/nphp-code-style/SKILL.md):
  the naming and member-ordering rules. Apply them to every name you add or
  change, in every language in this repository:
  1. functions and methods start with a verb;
  2. every name has at least two words;
  3. no irregular plural nouns: a plural that is the singular plus `s`
     is fine (`tokens`, `shards`); any other plural (`categories`,
     `children`, `indices`, `boxes`) or a noun with no plural of its own
     (`news`, `data`) becomes the singular noun plus `_items` (preferred),
     `_elements` or `_map`, for example `product_category_items`, not
     `product_categories`, and `news_items`, not `news`;
  4. members are ordered public, then protected (`pub(crate)` in Rust),
     then private, with constants before methods in each group.
- [.claude/skills/nphp-two-modes/SKILL.md](.claude/skills/nphp-two-modes/SKILL.md):
  what the two modes promise. Interpreter mode is the flexible one and
  behaves as `php` does; compiler mode is the optimised one and may fix
  when compiling what describes the site's code and its settings, with
  every such trade-off listed in the overview. What describes the place
  and the moment a compiled program runs (`__FILE__`, `__DIR__`, paths,
  the environment, the machine, the clock, the request) is read when it
  runs, never fixed when compiling. Both must be faster than PHP and hold
  less memory, and memory matters most.
- [.claude/skills/nphp-benchmarks/SKILL.md](.claude/skills/nphp-benchmarks/SKILL.md):
  how nphp is measured against PHP. Each part of what an epic built is
  measured alone, in its own script in `comparison/parts-epic-N/`, on
  inputs from `rand()` (never the same input again, so no cache helps),
  and must take below 50% of PHP's time and 20% of its memory in
  interpreter mode, below 25% and 10% in compiler mode. Each epic has
  `comparison/script-epic-N.php` with all its parts and adds its lines
  to `script-overall.php`; every part's numbers go in
  `dev-docs/08-benchmarks.md`.
- [dev-docs/00-overview.md](dev-docs/00-overview.md): what the new nphp
  runs (epic 12, #79, and the epics since), the complete list of what it
  understands, its two modes, the roadmap and how the code is organized.
- [dev-docs/10-extensions.md](dev-docs/10-extensions.md): how an extension
  of PHP is added, step by step: a crate of its own that names nothing of
  nphp but its interface.

Commits and pull requests (details in CONTRIBUTING.md):

- commit messages: `[#<issue>] <type>(<module or section>): <short description>`,
  where `<type>` is `feature`, `improvement`, `refactor` or `bugfix`, for
  example `[#2] bugfix(lexer): Lex ?-> inside strings like PHP does`;
  the module is never empty: use `project` when there is no specific one;
- pull request titles: the same format, `[#<issue>] <type>(<module or section>): <short description>`;
- pull requests are merged only after the owner approves: squash and
  merge by default, a normal merge commit when the owner chooses; never
  squash, amend or force-push a pull request's branch yourself, add
  commits; GitHub deletes the branch when it is merged.

Before finishing, and before every push, run:

```bash
cargo fmt --all && cargo clippy --workspace --all-targets -- -D warnings && cargo test
```

If you changed `.github/workflows/` or `rust-toolchain.toml`, also run the
steps you touched locally before pushing: CI is not the place to find out
they don't work.
