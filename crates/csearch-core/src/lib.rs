// The CST → CAst → e-graph pipeline is one module per stage, in this order:
//
//   source_rewrite  C text → C text  (built-in ast-grep rules, with a span map back)
//   translate  stage 1: CST  → CAst   (total; never drops, never rewrites)
//   fold       CAst → CAst   (constant folding)
//   subset     stage 3: CAst → e-graph (the only lossy stage)
//
// `cast` is not a stage: it holds the tree the stages pass between, plus the
// two ways to render it. Nothing in it rewrites.
pub mod cast;
pub mod fold;
pub mod pipeline;
pub mod source_rewrite;
pub mod subset;
pub mod translate;

pub mod analysis;
pub mod codebase;
pub mod context_rewrites;
pub mod lang;
pub mod pattern;
pub mod rewrite;
pub mod span;

#[cfg(test)]
mod testing;
