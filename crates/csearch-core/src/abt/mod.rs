// CAst → (RecExpr<CSubset>, SpanTree) lowering (slot binding, hoisting locals, loop normalization)

pub mod deps;
pub mod lower;
pub mod summary;

pub use lower::{lower_function, UnsupportedError};
