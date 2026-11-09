//! The C AST (`CAst`) — an owned, tree-sitter-independent representation of C.
//!
//! This module is the tree and the two ways to render it ([`print`], [`dump`]);
//! nothing here rewrites. The stages that do live beside it, one module per
//! stage: [`crate::lower`] builds these types from treecparser's AST,
//! [`crate::normalize`] rewrites them, and [`crate::abt`] lowers them into the
//! e-graph language.
//!
//! Every node is a struct carrying a `kind` and a `Span`, so pattern matching
//! never has to bind or ignore the span. `Identifier` is the exception: it is
//! a name, not a node, and it is used as a hash key — giving it a span would
//! make two occurrences of the same variable compare unequal.

pub mod dump;
pub mod print;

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

#[derive(Debug, Clone)]
pub struct Function {
    pub name: Identifier,
    pub params: Vec<Identifier>,
    pub body: Compound,
    pub span: Span,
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
    /// Stage 1 models rather than desugars, so the operator survives to stage 2
    /// and [`crate::normalize`]'s `desugar_compound_assign` rewrites this into
    /// `a = a + b`. Doing that rewrite here would put it in the stage that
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
    /// The other two loop forms are deliberately not variants here. `for` is
    /// [`crate::normalize::for_to_while`]'s job — stage 2 rewrites it into this
    /// node, so stage 3 sees one loop form. `do { .. } while (c);` evaluates its
    /// body before the first test, which no rewrite into this node preserves
    /// without duplicating the body, so it stays `Unsupported`.
    ///
    /// **`break` and `continue` are still `Unsupported`,** which means a loop
    /// that uses either is a modelled `while` around an unmodelled statement —
    /// reported, and unprintable, rather than mistranslated. That is the honest
    /// state: modelling them needs a representation of non-local exit, and
    /// nothing here has one. Treating a `continue` as if it fell through to the
    /// next statement is exactly the silent mistranslation this stage exists to
    /// avoid.
    While {
        condition: Expression,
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
        // Recursing into the body matters more here than anywhere: a `break` or
        // `continue` is `Unsupported`, so a modelled loop routinely holds one,
        // and stopping at the `While` would hide it.
        StmtKind::While { condition, body } => {
            collect_in_expression(condition, out);
            collect_in_compound(body, out);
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
