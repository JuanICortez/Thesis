//! The C AST (`CAst`) — an owned, tree-sitter-independent representation of C.
//!
//! This module is the tree and the two ways to render it ([`print`], [`dump`]);
//! nothing here rewrites. The stages that do live beside it, one module per
//! stage: [`crate::translate`] builds these types from treecparser's AST,
//! [`crate::fold`] folds their constant arithmetic, and [`crate::subset`]
//! lowers them into the e-graph language. [`crate::source_rewrite`] runs
//! before all of them, on the C text.
//!
//! Every node is a struct carrying a `kind` and a `Span`, so pattern matching
//! never has to bind or ignore the span. `Identifier` is the exception: it is
//! a name, not a node, and it is used as a hash key — giving it a span would
//! make two occurrences of the same variable compare unequal.

pub mod dump;
pub mod print;
pub(crate) mod walk;

pub use dump::{dump, dump_with_spans};
pub use print::print;

use crate::span::Span;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Identifier(pub String);

#[derive(Debug, Clone)]
pub struct TranslationUnit {
    pub items: Vec<Item>,
    pub span: Span,
}

/// A top-level construct. Anything that is not a function definition — a
/// global, a `typedef`, a struct definition, a preprocessor directive — is
/// [`ItemKind::Unsupported`] rather than absent, so the no-silent-drops
/// contract holds at the top level too.
#[derive(Debug, Clone)]
pub struct Item {
    pub kind: ItemKind,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum ItemKind {
    Function(Function),

    /// See [`StmtKind::Unsupported`]. Note that a purely type-level construct
    /// belongs here permanently, not as a gap to close: the CAst models no
    /// types, so a `typedef` has nothing to lower *into*.
    Unsupported {
        kind: String,
    },
}

impl Item {
    pub fn new(kind: ItemKind, span: Span) -> Self {
        Item { kind, span }
    }
}

impl TranslationUnit {
    /// The function definitions, in source order, skipping everything stage 1
    /// could not model. Callers that need to know what was skipped should ask
    /// [`collect_unsupported`] rather than walking `items` themselves.
    pub fn functions(&self) -> impl Iterator<Item = &Function> {
        self.items.iter().filter_map(|item| match &item.kind {
            ItemKind::Function(function) => Some(function),
            ItemKind::Unsupported { .. } => None,
        })
    }
}

/// What a declarator says a name holds. A role of the name, not a type of any expression.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Storage {
    Scalar,
    Pointer,
    /// An array with this many dimensions.
    Array(usize),
    /// An array with this many dimensions whose elements are pointers.
    PointerArray(usize),
}

impl Storage {
    /// The number of dimensions when this is an array of either kind.
    pub fn dim(self) -> Option<usize> {
        match self {
            Storage::Array(dimension) | Storage::PointerArray(dimension) => Some(dimension),
            Storage::Scalar | Storage::Pointer => None,
        }
    }
}

/// The storage kind of each named parameter and local of a function.
pub type StorageTable = std::collections::HashMap<Identifier, Storage>;

#[derive(Debug, Clone)]
pub struct Function {
    pub name: Identifier,
    pub params: Vec<Identifier>,
    pub body: Compound,
    pub span: Span,
    /// The storage kind of every parameter and local; a name that is absent has unknown storage.
    pub storage: StorageTable,
}

#[derive(Debug, Clone)]
pub struct Compound {
    pub statements: Vec<Statement>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct Statement {
    pub kind: StmtKind,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum StmtKind {
    Declaration {
        name: Identifier,
        value: Option<Expression>,
    },

    Assign {
        lhs: Expression,
        rhs: Expression,
    },

    /// `a += b`, kept as written.
    ///
    /// Stage 1 models rather than desugars. The source rewrite expands `a += b`
    /// into `a = a + b` before translation, so this node reaches stage 3 only
    /// when no rule applied. Doing that rewrite here would put it in the stage that
    /// promises not to rewrite, and it would do it unconditionally: desugaring
    /// duplicates `lhs`, which is only sound when evaluating it twice is the
    /// same as evaluating it once. `arr[i++] += 1` is the case that is not.
    /// That judgement belongs in a pass that can decline.
    CompoundAssign {
        op: AssignOp,
        lhs: Expression,
        rhs: Expression,
    },

    /// `i++;`, `++i;`, `i--;` or `--i;` with the resulting value discarded.
    IncDec {
        op: IncDecOp,
        target: Expression,
    },

    ExprStmt(Expression),

    /// `break;`.
    ///
    /// Carries no target: the nearest enclosing loop is the target, and the
    /// CAst has no labels or `switch`, so there is nothing else it could mean.
    /// That stops being true the day `switch` is modelled, and a `break`
    /// inside one will need to say which construct it leaves.
    ///
    /// Lowering does not check that a loop encloses it. A stray `break` is a C
    /// compile error and is carried as written rather than diagnosed here.
    Break,

    /// `continue;`. Jumps to the next test of the nearest enclosing loop — for a
    /// `for`, via its `step`. See [`StmtKind::Break`] on the missing target.
    Continue,

    Return(Option<Expression>),

    /// `if (c) { .. }`, with an optional `else`.
    ///
    /// Both branches are a [`Compound`] rather than a `Box<Statement>`, so a
    /// braceless branch — `if (c) return 1;` — is modelled as a one-statement
    /// compound. That inserts braces the source did not write, which is a
    /// *formatting* difference rather than a semantic one: nothing is dropped,
    /// nothing is rewritten, and the statement keeps its own span. What it buys
    /// is that every branch is a statement list, which is the shape both the
    /// write-set walk and stage 3's atomic-compound granularity want.
    ///
    /// Modelling the grammar exactly would instead need `Box<Statement>` plus a
    /// block-as-statement variant, since the consequence of `if (c) { .. }`
    /// *is* a compound statement. That variant is still owed for a bare nested
    /// block; it is not needed here.
    If {
        condition: Expression,
        then_branch: Compound,
        else_branch: Option<Compound>,
    },

    /// `while (c) { .. }`.
    ///
    /// The body is a [`Compound`] for the same reason an [`StmtKind::If`]
    /// branch is, and by the same trade: a braceless body gains braces the
    /// source did not write.
    ///
    /// `do { .. } while (c);` is its own variant, [`StmtKind::DoWhile`].
    ///
    /// A [`StmtKind::Break`] or [`StmtKind::Continue`] in the body targets this
    /// loop, or a nearer enclosing one.
    While {
        condition: Expression,
        body: Compound,
    },

    /// `do { .. } while (c);`.
    ///
    /// Not a [`StmtKind::While`] with the fields reordered: the body runs once
    /// before the first test, so lowering it to a `While` would drop that
    /// iteration. Stage 1 keeps it as written; the source rewrite turns it into
    /// a `While`, and how is that stage's decision — the obvious rewrite
    /// `B; while (c) { B }` duplicates the body, and with it any declaration the
    /// body holds. The body is a [`Compound`] for the same reason a `while` body
    /// is.
    ///
    /// A [`StmtKind::Continue`] in the body jumps to the *condition*, not past
    /// it.
    DoWhile {
        body: Compound,
        condition: Expression,
    },

    /// `for (init; condition; step) { .. }`.
    ///
    /// `init` and `step` are statement lists, not single statements: C allows
    /// `for (int i = 0, j = n; ..; i++, j--)`, and a comma-separated clause is a
    /// sequence, so each element keeps its own span and shape. They hold only
    /// simple statements — declarations, assignments, increments, expression
    /// statements — because that is all C allows in a clause. An empty `init` or
    /// `step` is an omitted one.
    ///
    /// **`condition` is `None` for `for (;;)`, and that means *true*,** not
    /// false. The source rewrite's `for` rules turn it into a literal
    /// `1`; a rewrite that simply carried the `None` over would invert the loop.
    ///
    /// A declaration in `init` is scoped to the loop in C, but the CAst has no
    /// scopes and the source rewrite turns this into `init; while ..` in the
    /// enclosing block, so `for (int i..)` followed by a second `int i`
    /// redeclares it. Stage 1 records the declaration; the rewrite owns the problem.
    ///
    /// A [`StmtKind::Continue`] in the body jumps to `step`, not past it, which
    /// is what makes the naive `init; while (c) { body; step }` rewrite wrong
    /// for a loop that holds one.
    For {
        init: Vec<Statement>,
        condition: Option<Expression>,
        step: Vec<Statement>,
        body: Compound,
    },

    /// A statement stage 1 does not model yet. Carries the label of the
    /// treecparser node that produced it. Lowering never drops input silently; stage 3
    /// turns these into hard errors.
    Unsupported {
        kind: String,
    },
}

/// A binary operator stage 1 models.
///
/// Arithmetic and comparison share the enum. C gives a comparison an `int`
/// result, so nothing in the CAst's type-free model tells them apart, and no
/// rewrite rule can conflate them either — each is a distinct constructor, so
/// `add(?a, 0) → ?a` cannot reach an `Lt`.
///
/// **`&&` and `||` are deliberately absent, and should stay absent.** They
/// short-circuit: the right operand is evaluated only conditionally, which is
/// control flow wearing an operator's clothes. Modelling `p && p->x` as an
/// ordinary [`ExprKind::BinaryOp`] would assert to stage 3 — and to every
/// rewrite rule — that both operands are always evaluated. That is false, and
/// it would license reordering them. `Unsupported` is the honest answer until
/// something models the conditionality. `%` and the bitwise operators are
/// missing for the duller reason that nothing needs them yet.
/// The compound-assignment operators stage 1 models, for
/// [`StmtKind::CompoundAssign`].
///
/// A separate enum from [`BinOp`] rather than a reuse of it, because only four
/// of C's ten compound assignments have a `BinOp` to desugar into. Sharing the
/// enum would make `CompoundAssign { op: BinOp::Lt, .. }` representable, and
/// [`print`] would render it as `a <= b;` — valid C with an entirely different
/// meaning. Four variants keep that state out of the type instead of guarding
/// against it at every use.
///
/// `%=`, `&=`, `|=`, `^=`, `<<=` and `>>=` are absent for the duller reason
/// that `%` and the bitwise operators are absent from `BinOp`: nothing needs
/// them. They lower to `Unsupported`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AssignOp {
    Add,
    Sub,
    Mul,
    Div,
}

impl AssignOp {
    /// The binary operator that `a op= b` desugars around.
    ///
    /// Total, and that is the whole point of the enum carrying only these four
    /// variants: the desugaring pass never has to handle a compound assignment
    /// it cannot express.
    pub fn to_binop(self) -> BinOp {
        match self {
            AssignOp::Add => BinOp::Add,
            AssignOp::Sub => BinOp::Sub,
            AssignOp::Mul => BinOp::Mul,
            AssignOp::Div => BinOp::Div,
        }
    }
}

/// Direction of a [`StmtKind::IncDec`].
///
/// Prefix and postfix are not distinguished: they differ only in the value of
/// the expression, and a statement discards it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IncDecOp {
    Inc,
    Dec,
}

impl IncDecOp {
    /// The binary operator that `i++` / `i--` desugar around.
    pub fn to_binop(self) -> BinOp {
        match self {
            IncDecOp::Inc => BinOp::Add,
            IncDecOp::Dec => BinOp::Sub,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Shl,
    Shr,
    And,
    Or,

    Lt,
    Gt,
    Le,
    Ge,
    Eq,
    Ne,
}

#[derive(Debug, Clone)]
pub struct Expression {
    pub kind: ExprKind,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum ExprKind {
    Variable(Identifier),
    Int(i64),
    String(String),

    BinaryOp {
        op: BinOp,
        lhs: Box<Expression>,
        rhs: Box<Expression>,
    },

    Call {
        callee: Identifier,
        args: Vec<Expression>,
    },

    /// `&e`, where `e` is a variable or a dereference.
    AddrOf(Box<Expression>),

    /// `*e`, as a value or as an assignment target.
    Deref(Box<Expression>),

    /// `-e`, where `e` is not a literal that the sign touches.
    Neg(Box<Expression>),

    /// `!e`.
    Not(Box<Expression>),

    /// `condition ? if_true : if_false`; only the branch that is chosen is evaluated.
    Ternary {
        condition: Box<Expression>,
        if_true: Box<Expression>,
        if_false: Box<Expression>,
    },

    /// An expression stage 1 does not model yet. See [`StmtKind::Unsupported`].
    Unsupported {
        kind: String,
    },
}

impl Statement {
    pub fn new(kind: StmtKind, span: Span) -> Self {
        Statement { kind, span }
    }
}

/// A construct stage 1 could not model, as reported by [`collect_unsupported`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unsupported {
    /// The treecparser node name, e.g. `"For"`.
    pub kind: String,
    pub span: Span,
}

/// Walks a unit and reports everything lowering could not model.
pub fn collect_unsupported(unit: &TranslationUnit) -> Vec<Unsupported> {
    let mut out = Vec::new();
    for item in &unit.items {
        match &item.kind {
            ItemKind::Unsupported { kind } => out.push(Unsupported {
                kind: kind.clone(),
                span: item.span,
            }),
            ItemKind::Function(function) => collect_in_compound(&function.body, &mut out),
        }
    }
    out
}

fn collect_in_compound(compound: &Compound, out: &mut Vec<Unsupported>) {
    for statement in &compound.statements {
        collect_in_statement(statement, out);
    }
}

fn collect_in_statement(statement: &Statement, out: &mut Vec<Unsupported>) {
    match &statement.kind {
        StmtKind::Unsupported { kind } => out.push(Unsupported {
            kind: kind.clone(),
            span: statement.span,
        }),
        StmtKind::Declaration { value, .. } => {
            if let Some(value) = value {
                collect_in_expression(value, out);
            }
        }
        StmtKind::Assign { lhs, rhs } | StmtKind::CompoundAssign { lhs, rhs, .. } => {
            collect_in_expression(lhs, out);
            collect_in_expression(rhs, out);
        }
        StmtKind::IncDec { target, .. } | StmtKind::ExprStmt(target) => {
            collect_in_expression(target, out)
        }
        StmtKind::Return(value) => {
            if let Some(value) = value {
                collect_in_expression(value, out);
            }
        }
        StmtKind::Break | StmtKind::Continue => {}
        // In source order: an unmodelled condition is reported before whatever
        // the branches hold. Recursing into the branches is what keeps the
        // no-silent-drops contract from stopping at the `if` — an `Unsupported`
        // nested three blocks deep still has to be visible from the top.
        StmtKind::If {
            condition,
            then_branch,
            else_branch,
        } => {
            collect_in_expression(condition, out);
            collect_in_compound(then_branch, out);
            if let Some(else_branch) = else_branch {
                collect_in_compound(else_branch, out);
            }
        }
        StmtKind::For {
            init,
            condition,
            step,
            body,
        } => {
            for statement in init {
                collect_in_statement(statement, out);
            }
            if let Some(condition) = condition {
                collect_in_expression(condition, out);
            }
            for statement in step {
                collect_in_statement(statement, out);
            }
            collect_in_compound(body, out);
        }
        StmtKind::While { condition, body } => {
            collect_in_expression(condition, out);
            collect_in_compound(body, out);
        }
        // Body first: that is source order, and the order it executes in.
        StmtKind::DoWhile { body, condition } => {
            collect_in_compound(body, out);
            collect_in_expression(condition, out);
        }
    }
}

fn collect_in_expression(expression: &Expression, out: &mut Vec<Unsupported>) {
    match &expression.kind {
        ExprKind::Unsupported { kind } => out.push(Unsupported {
            kind: kind.clone(),
            span: expression.span,
        }),
        ExprKind::BinaryOp { lhs, rhs, .. } => {
            collect_in_expression(lhs, out);
            collect_in_expression(rhs, out);
        }
        ExprKind::Call { args, .. } => {
            for arg in args {
                collect_in_expression(arg, out);
            }
        }
        ExprKind::AddrOf(inner)
        | ExprKind::Deref(inner)
        | ExprKind::Neg(inner)
        | ExprKind::Not(inner) => collect_in_expression(inner, out),
        ExprKind::Ternary { condition, if_true, if_false } => {
            collect_in_expression(condition, out);
            collect_in_expression(if_true, out);
            collect_in_expression(if_false, out);
        }
        ExprKind::Variable(_) | ExprKind::Int(_) | ExprKind::String(_) => {}
    }
}

impl Expression {
    pub fn new(kind: ExprKind, span: Span) -> Self {
        Expression { kind, span }
    }

    pub fn boxed(kind: ExprKind, span: Span) -> Box<Self> {
        Box::new(Expression::new(kind, span))
    }
}
