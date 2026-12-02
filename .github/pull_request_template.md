<!-- The title and every commit message:

         [#<issue>] <type>(<module or section>): <short description>

     - <issue> is the issue's number: [#12] for issue 12;
     - <type> is feature, improvement, refactor or bugfix;
     - <module or section> is in lower case and never empty: a crate or
       module (lexer, parser, cli) or a section (ci, docs, reference);
       use (project) when there is none;
     - the description is short and in the imperative.

     Example: [#2] feature(ci): Add CI that compares nphp with PHP 8.5
     Pull requests are squash-merged, so the title becomes the commit on
     main. No CI checks this: check it yourself, and the reviewer checks
     it too. See CONTRIBUTING.md, "Commits and pull requests". -->

## What and why

<!-- What does this change, and why? Link the issue: "Closes #123".
     Which roadmap step does it belong to (dev-docs/00-overview.md)? -->

## How PHP behaves

<!-- nphp must match PHP 8.5 exactly. For a behavior change, show the
     smallest PHP program and what `php8.5` prints for it (php8.5 -l,
     php8.5 -r, token_get_all(), ...). Write "n/a" for docs, CI or
     refactoring. -->

```php

```

## Tests

<!-- Which tests prove it? A bug fix starts with a test that fails
     without the fix. -->

## Checklist

- [ ] The title and every commit message look like
      `[#<issue>] <feature|improvement|refactor|bugfix>(<module>): <description>`,
      with `(project)` when there is no specific module.
- [ ] It follows the roadmap order: no work for a later step.
- [ ] Behavior was checked against real PHP 8.5, not written from memory.
- [ ] Every change has a test (unit, fixture, `syntax_vs_php.rs`, or a
      `reference/` check).
- [ ] New or changed `.tokens` snapshots were reviewed line by line.
- [ ] New and changed names follow the [code style](https://github.com/npbtrac/nphp/blob/main/.claude/skills/nphp-code-style/SKILL.md):
      verbs for functions, two words or more, `_items` instead of irregular
      plurals (`category_items`, not `categories`),
      public → protected → private.
- [ ] No input can crash or hang nphp (deep nesting, huge or truncated
      input, invalid UTF-8).
- [ ] `cargo fmt --all`, `cargo clippy --workspace --all-targets` and
      `cargo test` are clean, with PHP 8.5 installed.
- [ ] Docs in `dev-docs/` are updated if behavior, commands or pinned
      versions changed.
