// Stage 3: CAst → (RecExpr<CSubset>, SpanTree), with statement order and name summaries.

pub mod deps;
pub mod lower;
pub mod memory;
pub mod summary;

#[cfg(test)]
mod tests;

pub use lower::{lower_function, lower_function_named, lower_translation_unit, LoweredUnit, Skipped, UnsupportedError};
