# Callee and String Payloads in Patterns Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A pattern can name a callee and hold a string (`printf("Inside\n")`, `g(?x, 1)`), and every pattern survives being printed and parsed again.

**Architecture:** All parser work is in the slotted-egraphs fork (`crates/slotted-egraphs/src/parse.rs`): a quoted token is a payload, a bare identifier that is not a node is a payload, and `Display` quotes a payload only when it must. `csearch-core` and Python need tests only; the outer repo moves the submodule pointer.

**Tech Stack:** Rust (fork + `csearch-core`), PyO3/maturin, pytest.

**Spec:** `docs/superpowers/specs/2026-12-24-payload-patterns-design.md`

## Global Constraints

- Fork work is committed inside the submodule `crates/slotted-egraphs` on branch `payload-patterns` (off its `main`, `3faf46d`); do not push it, Juan does. The outer repo records the new submodule commit.
- Fork baseline: `cargo test -p slotted-egraphs` has 3 known failures (`arith2::redundancy_matching_bug2`, `arith2::redundancy_matching_bug3`, `lambda::redundancy_matching_bug`) that predate this work; no new failure is allowed.
- Escapes are exactly `\n \t \r \" \\ \xNN` (two hex digits; `\x00` is NUL). Any other escape, an unterminated string, or a `"` glued to a bare token is a `ParseError`, never a panic.
- `Display` quotes a payload iff it is empty, contains whitespace, `()[]`, `"`, `\` or a control character, starts with `?`, `$` or `:=`, or equals `...`; otherwise it prints bare.
- A quoted token is always a payload. A bare identifier child is tried as a node first, then read as a payload.
- Code analysis uses `ast-grep`; comments are at most 2 lines; docstrings say what the function does, nothing else; temporary files go in `.tmp/`.
- Branch (outer repo): `callee-payloads`.

## Review Focus

- A string payload that looks like syntax (`"?x"`, `"(call"`, `"..."`, `":= 1"`) stays a string; it must never become a variable, an ellipsis or a node. Pinned in Task 3.
- The empty string `""` and a string holding NUL (`\x00`) round-trip and match. Pinned in Task 3 and Task 4.
- A non-ASCII string (`"é"`) round-trips unchanged. Pinned in Task 3.
- A callee that shares a node's name (`add(1, 2)`, `return_void()`) is still a call to that callee. Pinned in Task 2 and Task 4.
- A bad escape or an unterminated string is a `ParseError`, not a panic, through both `Pattern::parse` and `compile_*_pattern`. Pinned in Task 1 and Task 4.

---

### Task 1: Quoted tokens are payload children (fork)

**Files:**
- Modify: `crates/slotted-egraphs/src/parse.rs`
- Create: `crates/slotted-egraphs/tests/payload/mod.rs`
- Modify: `crates/slotted-egraphs/tests/entry.rs` (add `mod payload;`)

**Interfaces:**
- Produces: `Token::Quoted(String)`; `ParseError::BadString(String)` (message names the problem); in the test module, `PayloadLang` below, used by Tasks 2 and 3.

```rust
define_language! {
    pub enum PayloadLang {
        Num(i64),
        Call(Symbol, Vec<AppliedId>) = "call",
        Str(Symbol) = "str",
        Add(AppliedId, AppliedId) = "add",
        Nop() = "nop",
    }
}
```

- [ ] **Step 1: Create the branch.** In `crates/slotted-egraphs`: `git checkout -b payload-patterns`.
- [ ] **Step 2: Write the failing tests** in `tests/payload/mod.rs` (register the module in `entry.rs`):
  - `a_quoted_child_is_a_string_payload`: `Pattern::<PayloadLang>::parse(r#"(str "a b")"#)` is `Ok` and equals `Pattern::ENode(PayloadLang::Str(Symbol::from("a b")), vec![])`.
  - `escapes_decode`: `(str "x\n\t\r\"\\\x41\x00")` parses to payload `"x\n\t\r\"\\A\0"`.
  - `a_quoted_token_is_never_a_node`: `(add "nop" ?a)` is `Err(ParseError::FromSyntaxFailed(_))`.
  - `bad_strings_are_errors`: each of `(str "abc`, `(str "\q")`, `(str "\x4")`, `(str "\xZZ")`, `(nop)"` and `(str ab"c")` is `Err(ParseError::BadString(_))`.
- [ ] **Step 3: Run** `cargo test -p slotted-egraphs --test entry payload` — expect the four tests to fail (no `Token::Quoted`).
- [ ] **Step 4: Implement** in `parse.rs`: `Token::Quoted(String)` and `ParseError::BadString(String)`; in `tokenize`, a `"` branch that decodes the escapes above up to the closing `"`; reject a `"` that directly follows a bare token's characters; in `parse_nested_syntax_elem`, map `Token::Quoted(s)` to `NestedSyntaxElem::String(s)`. The existing `filter_map`s already drop `String` elements from the children.
- [ ] **Step 5: Run** the same command — expect PASS.
- [ ] **Step 6: Commit** in the submodule: `git add -A && git commit -m "Parse quoted payload tokens"`.

### Task 2: A bare identifier that is not a node is a payload (fork)

**Files:**
- Modify: `crates/slotted-egraphs/src/parse.rs`
- Test: `crates/slotted-egraphs/tests/payload/mod.rs`

**Interfaces:**
- Consumes: `PayloadLang`, `Token::Quoted` from Task 1. Add `Nullary` to `PayloadLang` for the collision case: `Nullary() = "return_void"`.

- [ ] **Step 1: Write the failing tests:**
  - `a_bare_callee_is_a_payload`: `(call printf ?a)` equals `ENode(Call(Symbol::from("printf"), [placeholder]), [PVar("a")])` — compare through `to_string()` of the parse equal to `(call printf ?a)` and check the node with `matches!`.
  - `a_callee_named_like_a_node_is_a_payload`: `(call add ?a)` and `(call "add" ?a)` both parse to a `Call` whose symbol is `add`.
  - `a_callee_named_like_a_nullary_node_is_retried`: `(call return_void)` parses to `Call(Symbol::from("return_void"), [])`; `(call return_void ?a)` too.
  - `an_unknown_bare_child_of_a_fixed_node_still_fails`: `(add ?a oops)` is `Err(ParseError::FromSyntaxFailed(_))`.
  - `a_nested_node_child_is_unchanged`: `(call printf (add 1 2))` still nests `Add`.
- [ ] **Step 2: Run** `cargo test -p slotted-egraphs --test entry payload` — expect the first three to fail.
- [ ] **Step 3: Implement.** In `parse_nested_syntax_elem`, for a `Token::Ident(name)`: parse as today; if that fails with `FromSyntaxFailed` for the bare leaf, return `NestedSyntaxElem::String(name)`. In `parse_pattern_nosubst`, when `from_syntax` on the mock fails and at least one child came from a bare identifier that parsed as a node, retry once with every bare-identifier child as a payload string (track which children those are). Keep the mock-building in one helper used by both attempts.
- [ ] **Step 4: Run** the same command plus the whole fork suite `cargo test -p slotted-egraphs` — expect only the 3 known failures.
- [ ] **Step 5: Commit** in the submodule: `git commit -am "Read a bare non-node child as a payload"`.

### Task 3: Display quotes a payload when it must, and patterns round-trip (fork)

**Files:**
- Modify: `crates/slotted-egraphs/src/parse.rs` (the `Display for Pattern` arm that writes `SyntaxElem::String`)
- Test: `crates/slotted-egraphs/tests/payload/mod.rs`

**Interfaces:**
- Produces: private `fn print_payload(s: &str) -> String`, used by `Display for Pattern`; quoting rule and escapes as in Global Constraints (non-ASCII is written raw, control characters other than `\n \t \r` as `\xNN`).

- [ ] **Step 1: Write the failing tests:**
  - `plain_payloads_print_bare`: `RecExpr::<PayloadLang>::parse("(call printf (str hello))")` prints back `(call printf (str hello))`.
  - `payloads_that_need_it_print_quoted`: `(str "a b")`, `(str "")`, `(str "?x")`, `(str "$x")`, `(str ":= 1")`, `(str "...")`, `(str "(call")`, `(str "a\"b")` each print back identical text.
  - `a_string_that_looks_like_syntax_stays_a_string`: parse `(str "?x")` and check the node is `Str("?x")` with no children and no `PVar`.
  - `payloads_round_trip`: a table of payloads (empty, `"é"`, `"a\0b"`, `"\n"`, `"\\"`, `"\""`, every Review-Focus string, a 200-char run) plus a seeded loop (fixed `u64` LCG, 500 strings over the alphabet ``a ?$:=.()[]"\ \n\t\0é``): for each `s`, build `RecExpr` for `(str s)` by hand, print, `RecExpr::parse`, and assert the payload equals `s` (compare the extracted `Symbol`, not the text).
- [ ] **Step 2: Run** `cargo test -p slotted-egraphs --test entry payload` — expect the quoted-print and round-trip tests to fail.
- [ ] **Step 3: Implement** `print_payload` and call it for every `SyntaxElem::String` the `Display` arm writes.
- [ ] **Step 4: Run** the payload tests, then `cargo test -p slotted-egraphs` — expect only the 3 known failures.
- [ ] **Step 5: Commit** in the submodule: `git commit -am "Quote payloads that need it when printing"`.

### Task 4: Calls and strings match in C patterns (outer repo)

**Files:**
- Modify: the submodule pointer (`git add crates/slotted-egraphs`)
- Test: `crates/csearch-core/src/pattern/tests.rs`, `crates/csearch-core/src/codebase/tests/expr_search.rs`, `crates/csearch-py/tests/test_searcher.py`

**Interfaces:**
- Consumes: `compile_expr_pattern(&str) -> Result<CompiledPattern, PatternError>` (`items: Vec<String>`), `Codebase` expression search (follow the existing tests in `expr_search.rs` for the call), `Searcher.search_stmts`.

- [ ] **Step 1: Write the failing tests:**
  - core `a_call_with_a_string_compiles_to_call_and_str`: `compile_expr_pattern(r#"printf("a b")"#)` has `items == [r#"(call printf (str "a b"))"#]` (confirm the exact text by running it, then keep it).
  - core `a_call_pattern_finds_the_call_and_not_another_callee`: source `int f(int a) { return g(a, 1); }`; `g(__w0, 1)` finds one match, `h(__w0, 1)` none.
  - core `a_callee_named_like_a_node_is_still_a_call`: source `int f(int a) { return add(a, 1); }`; `add(__w0, 1)` finds one match.
  - core `an_unterminated_string_is_a_pattern_error`: `compile_expr_pattern("printf(\"abc)")` is `Err`.
  - python `test_a_call_with_a_string_matches_only_that_call`: source `int main() { printf("Inside\n"); puts("Inside\n"); return 0; }`; `search_stmts('... printf("Inside\\n"); ...')` has 1 match, `search_stmts('... puts("Other\\n"); ...')` has 0.
  - python `test_a_string_with_a_nul_and_a_quote_matches`: source with `printf("a\"b\0c");` and the same text as the pattern: 1 match.
- [ ] **Step 2: Point the outer repo at the fork commit:** `git add crates/slotted-egraphs`. Run `cargo test -p csearch-core pattern::tests codebase::tests::expr_search` — expect the new tests to fail first if the pointer is stale, pass once it is current.
- [ ] **Step 3: Fix what the tests expose.** The design expects no `csearch-core` change; if `render` or the lowering drops or mangles a payload, fix it there and say so in the commit message.
- [ ] **Step 4: Run** `cargo test --workspace` (only the 3 known fork failures) and, in a venv built as in the README (`maturin develop`), `python -m pytest crates/csearch-py/tests -q` — expect all pass.
- [ ] **Step 5: Commit** the pointer and tests: `git add crates/slotted-egraphs crates/csearch-core crates/csearch-py && git commit -m "Match calls and strings in C patterns"`.

### Task 5: Re-run the corpus and record the table

**Files:**
- Modify: `docs/superpowers/specs/2026-12-24-payload-patterns-design.md` (append a `## Results` section)

- [ ] **Step 1: Run all 34 specs in `corpus/`** with `csearch --spec` (see the README section on `--spec`), keeping the per-spec outcome (match, no match, error text) in `.tmp/corpus-after.txt`.
- [ ] **Step 2: Append `## Results`** to the design doc: the before row (`printf`/`increment` errors: 5 specs plus the callee half of eqClass06) and the after counts by first blocker, using the roadmap's table shape. Name every spec that still errors and its first error.
- [ ] **Step 3: Commit** the doc: `git add -- docs/superpowers/specs/2026-12-24-payload-patterns-design.md && git commit -m "Record the corpus after payload patterns" -- docs/superpowers/specs/2026-12-24-payload-patterns-design.md`.
