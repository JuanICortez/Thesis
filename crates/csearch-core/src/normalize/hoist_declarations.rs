//! Moves every local declaration to the top of the function body.

use crate::cast::TranslationUnit;

/// Lifts each `StmtKind::Declaration` to the start of the enclosing function,
/// leaving an assignment behind where the declaration used to be.
///
/// The point is to make the set of a function's locals statically known at one
/// place, which is what lets stage 3 bind a slot per variable up front instead
/// of discovering names mid-traversal. It also removes the last reason a block
/// has to exist, so [`flatten_blocks`](super::flatten_blocks) runs after this
/// one and finds nothing left to guard against.
///
/// **Soundness: the initializer does not move.** `int x = f();` becomes
/// `int x;` at the top plus `x = f();` in place. Hoisting the initializer with
/// the declaration would run `f()` earlier — before the statements that used to
/// precede it, possibly before the values it reads exist. Only the *declaration*
/// is a compile-time act; the initialization is a statement like any other and
/// stays where it was written. This is the whole reason the pass is sound at
/// all, and it is why the CAst keeps `Declaration { value: Option<_> }` rather
/// than a separate `DeclareUninit`.
///
/// **Soundness trap 1: collisions.** Two sibling blocks may each declare `x`,
/// and an inner block may shadow an outer `x`. Hoisting both to one scope
/// merges distinct variables. The fix is α-renaming — rename one of them and
/// every reference that resolves to it — which needs a scope-resolved walk, not
/// a name-substitution over the whole body. Renaming to a *fresh* name has a
/// sharp edge of its own: a generated name must not collide with anything, and
/// this pass cannot see everything. Globals and `typedef`s are
/// `ItemKind::Unsupported`, so their names are invisible here, and a name
/// declared inside an `Unsupported` statement is invisible too. A fresh-name
/// supply therefore cannot be "any name not already in the tree"; it has to be
/// a reserved shape no C source in the corpus can produce.
///
/// **Soundness trap 2: uninitialized declarations inside loops.** A
/// declaration with an initializer is fine to hoist even out of a loop body —
/// the assignment left behind re-runs each iteration, which is exactly what C
/// does when it creates a fresh object per iteration. `int x;` with no
/// initializer is not: per-iteration C gives an indeterminate value each time,
/// while the hoisted form lets the previous iteration's value leak into the
/// next. Reading it is undefined behaviour either way, so no *conforming*
/// program can tell the difference — but a search index built on this IR would
/// claim two programs equal that a reader would not. Decline to hoist an
/// uninitialized declaration out of a loop body, or accept the difference
/// deliberately.
///
/// **Not in scope, because the CAst cannot express it:** variable-length
/// arrays (the size expression genuinely cannot be evaluated at block entry),
/// `static` locals (one object for the whole program, not one per activation),
/// and `goto` jumping over a declaration.
///
/// **Idempotence** falls out: a hoisted body has all its declarations already
/// at the top, and what is left at the original sites are `Assign`s, not
/// `Declaration`s, so a second run finds nothing to move. The pass must
/// preserve the relative order of the declarations it hoists, or it will fail
/// the property on any body with two of them.
///
/// TODO: not implemented — see task #9.
pub(super) fn hoist_declarations(unit: TranslationUnit) -> TranslationUnit {
    unit
}
