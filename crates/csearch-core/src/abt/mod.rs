// CAst → (RecExpr<CSubset>, SpanTree) lowering (slot binding, hoisting locals, loop normalization)

pub mod deps;
pub mod lower;
pub mod summary;
pub mod unit;

pub use lower::{lower_function, UnsupportedError};
pub use unit::{lower_translation_unit, LoweredUnit, Skipped};
