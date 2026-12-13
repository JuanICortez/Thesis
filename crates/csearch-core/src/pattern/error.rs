use std::fmt;

/// Why a fragment could not be compiled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PatternError {
    /// The fragment is not valid C; holds the parser's message and its offset in the fragment.
    Syntax(String),
    /// The wrapped source was not exactly one function.
    NotOneFunction,
    /// The wrapped function could not be lowered; holds the reason.
    Unlowerable(String),
    /// The lowered function did not have the shape the wrapper promises.
    WrongShape(String),
    /// A statement fragment contained a compound statement; holds its node name.
    Compound(String),
}

impl fmt::Display for PatternError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PatternError::Syntax(reason) => write!(f, "the fragment is not valid C: {reason}"),
            PatternError::NotOneFunction => write!(f, "the fragment is not a single expression or statement list"),
            PatternError::Unlowerable(reason) => write!(f, "the fragment cannot be lowered: {reason}"),
            PatternError::WrongShape(reason) => write!(f, "the fragment has an unexpected shape: {reason}"),
            PatternError::Compound(kind) => write!(f, "compound statements are not supported yet: {kind}"),
        }
    }
}
