# Roadmap: rewrite rules, pattern compilation, analysis flag, Python bindings, Python front end

_2026-12-10. Design for the work that follows the CST → CAst pipeline
(`crates/csearch-core/CST_TO_CAST_PLAN.md`, progress in `CST_TO_CAST_STATUS.md`).
Items are built in the order below, one sub-step at a time with review between
each._

## Intent

The pipeline and the search side exist: C is translated, normalized, lowered to
an e-graph, and searched with S-expression patterns, returning source spans. What
is missing is everything that makes it usable on a real problem:

- the user cannot say that two forms mean the same thing (`x * 2` and `x + x`),
  so the e-graph only knows constant folding;
- patterns are written as e-graph S-expressions, not as C;
- there is no way to turn constant folding off;
- nothing can be called from Python, which is where user input will arrive.

The user supplies the problem-specific knowledge (the rules and the pattern); the
Rust program stays generic and takes both in a standard, fallible, well-defined
form.

## Goals, non-goals, anti-goals

**Goals**

- Rules loaded at runtime from text, applied by saturating the whole indexed
  codebase once at load.
- Patterns written as C with wildcards, compiled by the same pipeline as the code.
- Constant folding switchable; spans always on.
- A thin Python layer that exposes each pipeline stage and returns spans.

**Non-goals (first version)**

- Statement-sequence rules (`PoSearcher`-based rewrites).
- Types in patterns: `int` in `int _(...)` is accepted and ignored, since the
  CAst models no types.
- User-defined analyses, or analyses other than constant folding.
- A C-syntax rule format; rule sides are e-graph S-expressions.
- Fork items: rule scheduler, mid-iteration limits, `<=>` sugar, per-rule
  statistics (see Future work).

**Anti-goals**

- Rust must not guess surface syntax. `_`, `?a`, `...` and the YAML rule DSL live
  in Python; Rust accepts only the lower forms.
- A bad rule or pattern must never panic. It returns an error that names it.
- Patterns must not bypass stages 1–2: a pattern is normalized exactly like the
  code it searches, or `x += 1` stops matching `x = x + 1`.

## Constraints

- `Analysis::make`/`modify` receive the e-graph and `eg.analysis` is public, so
  settings can live on the analysis value; `merge` has no e-graph access.
- `Rewrite::new` and `new_if` `unwrap()` the pattern parse, and the fork's
  `Pattern::parse` panics on truncated input.
- `new_if` takes a Rust closure; a text format cannot carry one.
- `Fn(Symbol, ..)` and `Call(Symbol, ..)` hold a plain `Symbol` inside the node.
  A fork `Pattern` is `ENode(L, children) | PVar | Subst` and `?x` stands for a
  child e-class, so a pattern can fix a name (`(fn main ?b)`) but **cannot leave
  it as a variable**. Wildcard function or callee names therefore need fork work
  (a pattern variable in a `Symbol` position) or a different route; see 3C.
- Fork changes are meant to be **upstreamed** (decided 2026-12-10): they stay
  small and generic, with a clean line between what belongs to the fork and what
  belongs to csearch. Anything specific to C or to csearch's conditions
  (`nonzero`, `const`) stays in csearch; the fork gets only the generic hook.
- The CLI stays on the lower forms and is "used only for what the Rust side can
  handle".
- Stages 1–2 stay in Rust; normalization is not duplicated in Python.

## Approaches considered

- **A. Strict priority order** (rules, patterns, flag, bindings, front end).
  Simple, but `compile_pattern` would be written before the flag and then need a
  conditional for ground evaluation.
- **B. Priority order with the flag pulled forward** (rules, flag, patterns,
  bindings, front end). One step off the ranking; the flag is a few dozen lines
  and removes that conditional before it exists. **Chosen.**
- **C. Thin vertical slice first** (minimal bindings plus Python front end for one
  expression, then widen). Gives an early end-to-end demo but the bindings would
  be written before the rule format and `compile_pattern` settle, so rework is
  likely.

## Order of work

1. Rewrite rules (with fork work)
2. Analysis flag
3. `compile_pattern`
4. Python bindings
5. Python front end

### 1. Rewrite rules

**Format (revised 2026-12-12).** A rule is plain data, not text to parse: a
`RuleSpec { name, lhs, rhs, lhs_tag?, rhs_tag?, when?: { condition, args } }`.
`lhs` and `rhs` are pattern strings over `CSubset` node names with `?x` variables;
the fork parses them, so csearch has no parser of its own. Rust takes a list of
`RuleSpec`; a rule file is the same thing as a JSON array of objects (read with
`serde_json`, unknown fields rejected). Python builds the structs or dumps JSON.
The earlier `(rule name lhs => rhs :when ..)` S-expression text format was dropped
as more machinery than needed.

**Tags.** A rule is always a Searcher (lhs) and an Applier (rhs). A side may carry
a tag naming which one to build (`"pat"`; no tag means `pat`). A table in csearch
maps tags to fork types, so a new Searcher or Applier is one entry. Only `pat`
exists in the first version (`multi` and `seq` were considered and deferred); an
unknown tag is an error listing the known ones.

Examples, as JSON:

```json
[
  {"name": "mul-two",  "lhs": "(mul ?a 2)",  "rhs": "(add ?a ?a)"},
  {"name": "gt-lt",    "lhs": "(gt ?a ?b)",  "rhs": "(lt ?b ?a)"},
  {"name": "div-self", "lhs": "(div ?a ?a)", "rhs": "1",
   "when": {"condition": "nonzero", "args": ["a"]}}
]
```

**Loading and saturation.** `CodeBase` gains rule loading and a `saturate` that
runs the fork's `Runner` over the whole e-graph once, after load. Node, iteration
and time limits are parameters; the CLI exposes them as flags. The result reports
the stop reason and size.

**Validation** (at load, before any saturation). Each failure names the rule:

- the text does not parse (no panic);
- a node name is not a `CSubset` constructor;
- a variable in `rhs` is not bound by `lhs`;
- a `:when` names an unknown condition or the wrong arity.

**Conditions.** A fixed vocabulary mapped to closures in csearch: `nonzero`,
`const` at minimum; `slot-free` if a rule needs it. The vocabulary is extended in
Rust as needed.

**Fork work, required.** `Rewrite::try_new` (and a conditional variant) returning
`Result`; `ParseError` exported; `Pattern::parse` made non-panicking on truncated
input; a way to build a conditional rewrite from a named condition.

**Tests.** Each validation failure; each shipped rule fires on a small C source;
saturation stops at a limit on a rule that grows without bound; a rule file and a
string list give the same graph.

**Done when:** `csearch-cli file.c '(add ?a ?b)' --rules rules.txt` matches code
written in the other form of an equivalence, and a malformed rule file exits with
an error naming the rule.

### 2. Analysis flag (DONE 2026-12-12)

Decided in `docs/adr/0001-constants-are-known-not-materialized.md`:
`CAnalysis { materialize_constants: bool }`, default `false`. Constant values are
always known (rule conditions need them); the flag only controls whether `modify`
adds `Num(n)` and unions it with the class. `CodeBase::load_with` takes the
analysis, the CLI opts in with `--materialize-constants`. Spans are always computed.

**Constraint on item 3:** a ground pattern (no variables, such as `2` or
`(add 1 1)`) is evaluated and matched by constant value through `CAnalysis`'s
`Option<i64>`; structural patterns match by node structure. First version: whole
ground patterns only, not ground sub-terms.

**Tests.** `1 + 1` and `2` share a class only with the flag on, and the constant is
known either way; `(add ?a ?b)` returns the sum's span alone by default.

### 3. `compile_pattern`

```rust
compile_pattern(c_source: &str, wildcards: &[&str], named: &[&str]) -> Result<Pattern, PatternError>
```

Parses the C (wrapped in a dummy function when it is an expression or statement
list), translates and normalizes it like real code, then lowers in a pattern
mode: each name in `wildcards` becomes a fresh variable (so `_ + _` does not force
equal sides), each name in `named` becomes a shared variable (`?a + ?a` does).

Built in three steps, each usable alone:

- **A. One expression:** `_ + 2`, `?a + ?b`.
- **B. Statement sequences:** `...` between statements, via a marker statement
  (the reserved callee name is Rust's to choose); builds the `search_statements`
  token list.
- **C. Whole function:** `int _(...) { ... _ = _ + _ ... }`. Types are ignored.
  The `(...)` parameter list is accepted and ignored: parameters are bound flat
  with locals, so the e-graph cannot tell them apart. A literal function name
  compiles to `(fn name ?body)`. A wildcard function or callee name needs fork
  support for a pattern variable in a `Symbol` position. First version: build 3C
  with literal names and, for a wildcard name, match the body and report the
  enclosing function; wildcard callees (`_(x)`) wait on the fork change, which is
  the first thing to do in this step.

**Settled by ADR 0001:** whole ground patterns are evaluated and matched by constant
value. **Still open:** ground sub-terms inside a larger pattern need the fork's
`Pattern` to express a constant-value match.

**Done when:** each of A, B, C has tests on C-source patterns, including that a
pattern is normalized (`x += 1` matches `x = x + 1`) and that distinct wildcards
do not unify.

### 4. Python bindings

Thin PyO3 layer (update the deprecated `&PyModule` signature; maturin build).
One function per stage taking plain data, and a handle type for each artifact:

```python
cast  = csearch.translate(c_source)             # stage 1; printable as C or a dump
cast  = csearch.normalize(cast)                 # stage 2
unit  = csearch.lower(cast)                     # stage 3; carries the skipped report
code  = csearch.load(unit, const_folding=True)
code.add_rules(rules)                           # list[str] or a path
code.saturate(node_limit=.., iter_limit=.., time_limit=..)
pat   = csearch.compile_pattern(c_source, wildcards, named)
spans = code.search(pat)                        # list of Span
```

Errors surface as Python exceptions carrying the Rust error text. No Python
callbacks into Rust analyses.

**Done when:** the sequence above runs from a Python test and returns the same
spans the Rust CLI prints for the same input.

### 5. Python front end

Python owns user-facing syntax and transcribes to the Rust forms:

- wildcard `_` → `__w0`, `__w1`, … plus the wildcard list;
- `?a` → a named variable;
- `...` → the marker statement;
- a YAML file with a rule DSL → the `(rule ..)` strings of item 1;
- a convenience `csearch.search(source, pattern, rules=None)`.

The YAML DSL shape is **not designed yet**; it is a separate design step, done
after items 1–4 so it targets a stable rule format.

**Done when:** `_ + 2`, a `...` statement pattern, and a whole-function pattern
each run from Python on a sample file and return spans, with a rule file loaded.

## Future work (recorded, not scheduled)

- Fork: rule scheduler (backoff), limits checked inside an iteration, `<=>`
  sugar, per-rule statistics, `explanations` for "which rule connected this span".
- Statement-sequence rules over `PoSearcher`.
- Further analyses and per-user analyses.
- C-syntax rule sides compiled through `compile_pattern`.
- Types in patterns.

## Not on this roadmap

The corpus evaluation (what share of functions lower without `Unsupported`) and
the stage-1 widenings are tracked in `CST_TO_CAST_STATUS.md`; they are not
sequenced here.

## Behaviour pinned after the builder check

Mine unless noted; correct any of them.

- **Flow.** `add_rules` may be called more than once; `saturate` runs over the
  rules added so far and may run again. `search` before `saturate` works, on the
  unsaturated graph. A limit stop leaves a usable graph; the report carries the
  stop reason, the CLI prints a warning to stderr and exits 0.
- **Spans and rules.** A node a rule creates has no source span of its own. A
  match returns the spans of the written code in the matched class, which is the
  2026-12-09 decision (match is semantic, span is the written text).
- **`...`** means any number of statements, zero included, inside one body. Order
  follows the dependency partial order, not text order, as `search_statements`
  does today. It never crosses into a nested body.
- **Whole-function patterns** match `Fn` nodes by literal name (or any name, see
  3C); they do not constrain parameters or types.
- **Conditions and the flag.** `nonzero` and `const` read `CAnalysis`'s constant.
  Loading a rule file that uses either while folding is off is an error naming
  the rule, instead of a rule that silently never fires. `const` means the class
  has a known constant value.
- **`compile_pattern` and the flag.** It takes the setting as input (an options
  struct), so ground evaluation is off when folding is off.
- **Rule file.** A JSON array of rule objects (no comments); rule names are
  non-empty and unique, and a duplicate is an error; integer literals are plain
  numbers; `?x` is scoped to its rule.
- **Python packaging.** `csearch-py` is the existing workspace crate and keeps
  building while it is updated; tests use `pytest`. No `.pyi` stub in the first
  version.

## Left to the builder

Module layout for rule loading and the pattern compiler; the exact condition
vocabulary beyond `nonzero` and `const`; names of CLI flags; the marker for `...`;
Python function and class names; error type shapes.

## Calls made without you (check these)

- Rule syntax: `(rule name lhs => rhs [:when (cond ..)])`, and that a file is one
  rule per top-level form.
- Conditions start as `nonzero` and `const`.
- `compile_pattern` takes `wildcards` and `named` as explicit lists.
- Python exposes one function per stage plus an all-in-one `search`.
- The YAML DSL is deferred until after the bindings.
