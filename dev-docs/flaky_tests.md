# Flaky tests

Tests whose result has depended on the machine, the timing or luck rather
than on nphp's code. Each one can break the "the pass list only grows"
rule: a lucky run adds it to `tests/phpt_pass_list.txt` with
`--update-pass-list`, and an unlucky CI run then fails. List every such
test here when you find it, with what makes it flaky, so we can come back
to them.

To check a suspect test, run it many times on its own, for example 20
copies in a scratch folder:

```bash
mkdir -p /tmp/flaky && for i in $(seq 1 20); do cp corpus/php-src/Zend/tests/bug79514.phpt /tmp/flaky/run$i.phpt; done
```

```bash
python3 -I tools/compare_phpt.py --run --php php8.5 /tmp/flaky
```

Also run it on a machine with a different stack size or memory, since
both have caused flaky results before.

## Open

- **W10 (WP-Cron) in `reference/ref.sh builtin nphp`** failed once in
  three runs on 2026-12-06, while other builds loaded the machine; the
  next run passed, and `fpm nphp` and `serve` passed. The scheduled post
  was published, but after W10's 15 seconds. The likely cause is
  WordPress's own cron lock, not the engine: two page loads that call
  `spawn_cron()` at the same time each write their key to the
  `doing_cron` transient, and when the second write lands after the
  first spawn's run has finished and removed it, the lock stays for
  `WP_CRON_LOCK_TIMEOUT` (60 seconds), so no page load spawns WP-Cron in
  that time. Slow requests (Site Health's page-cache test makes several at
  once just before W10) widen the window. A server that drops a request
  whose client hangs up at once (as `spawn_cron()`'s 0.01-second request
  does) was ruled out: `nphp -S` runs those as `php -S` does. If it comes
  back, record the `doing_cron` option's value right after the failure.

Recheck the tests under "Fixed, keep an eye on" whenever the code they
mention changes.

## Fixed, keep an eye on

| Test | What made it flaky | Fix | Recheck when |
| --- | --- | --- | --- |
| `Zend/tests/bug79514.phpt` | It compares `memory_get_usage()` before and after an `include`. nphp read the process's resident memory from `/proc`, which jumps by whole pages, so the values sometimes differed. Failed CI on PR #38. | `memory_get_usage()` counts the bytes nphp allocates (`nphp_runtime::allocation_counter`), as PHP's memory manager does. Passed 20 runs out of 20. | `memory_get_usage()`, the global allocator in `crates/nphp_cli/src/main.rs`, or anything that caches on `include` changes. |
| `ext/standard/tests/network/setcookie_option_case_variant_leak.phpt` | Same cause: it compares `memory_get_usage()` around a loop of `setcookie()` calls. Resident memory grew once by about 128 KB. That doesn't grow with the loop count (checked at 500,000 iterations), so it isn't a leak. | Same fix. Passed 20 runs out of 20. | Same as above. |
| `ext/json/tests/gh15168.phpt` | It sets `zend.max_allowed_stack_size=512K` and expects `json_encode()` to stop deep input. nphp ignored the setting and stopped only when the real thread stack was nearly full, so the test passed on an 8 MB stack and failed in CI. | `nphp_ext_api::check_stack_limit()` follows `zend_call_stack.c` and honours both stack settings. | The stack check, the engine's stack base (`remember_stack_base()` in `run_script`), or how json recurses changes. |
| `ext/filter/tests/filter_recursive_stack_limit.phpt` | Same cause with `zend.max_allowed_stack_size=256K` and `filter_var()`. | Same fix. | Same as above, for filter. |
| `ext/standard/tests/file/copy_variation2.phpt`, `ext/standard/tests/file/filesize_variation2.phpt` | Each has a Windows twin (`copy_variation2-win32.phpt`, `filesize_variation2-win32.phpt`) whose `--CLEAN--` deletes the same files. `tools/compare_phpt.py` ran CLEAN even for skipped tests, so the twin, skipped on Linux, sometimes deleted the files while the real test ran in parallel. Failed CI on PRs #64 and #65. | `compare_phpt.py` runs CLEAN only once the test itself has run, as `run-tests.php` does. | How `compare_phpt.py` runs SKIPIF or CLEAN changes. |

## Not flaky, but crashes

- Freeing a very deeply nested array (around 200,000 levels, such as
  `$d = [$d]` in a loop) overflows nphp's stack at the end of the script.
  It isn't a pass-list test, but it breaks the rule that hostile input
  must never crash nphp. The array drop needs to stop recursing.
