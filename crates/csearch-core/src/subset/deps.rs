//! The dependency relation: which statements of a body must stay ordered.
//!
//! One forward sweep per body turns each statement's [`Summary`] into edges
//! between statement indices. Plain CAst analysis — no e-graph is involved.

use std::collections::{BTreeSet, HashMap, HashSet};

use super::summary::{of_statement, NameSet};
use crate::cast::{Compound, Function, Identifier, Statement, StmtKind};

type StatementIndex = usize;
type PerName<T> = HashMap<Identifier, T>;

/// The direct dependency edges between the statements of one body.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Order {
    pub len: usize,
    /// `(i, j)` means statement `j` depends on statement `i`, and `i < j`.
    pub edges: BTreeSet<(usize, usize)>,
}

/// The names `set` stands for: its own, plus every name in scope and tracked
/// when it is unbounded.
fn expand(
    set: &NameSet,
    declared: &HashSet<Identifier>,
    last_def: &PerName<StatementIndex>,
    readers: &PerName<Vec<StatementIndex>>,
) -> Vec<Identifier> {
    if set.is_unbounded() {
        let mut all: HashSet<Identifier> = declared.clone();
        all.extend(last_def.keys().cloned());
        all.extend(readers.keys().cloned());
        all.extend(set.names().cloned());
        all.into_iter().collect()
    } else {
        set.names().cloned().collect()
    }
}

fn record_reads(
    order: &mut Order,
    line: StatementIndex,
    reads: Vec<Identifier>,
    last_defs: &PerName<StatementIndex>,
    readers: &mut PerName<Vec<StatementIndex>>,
) {
    for name in reads.iter() {
        if let Some(&def) = last_defs.get(name) {
            // Read after Write
            order.edges.insert((def, line));
        }
        readers.entry(name.clone()).or_default().push(line);
    }
}

fn record_writes(
    order: &mut Order,
    line: StatementIndex,
    writes: Vec<Identifier>,
    last_defs: &mut PerName<StatementIndex>,
    readers: &mut PerName<Vec<StatementIndex>>,
) {
    for name in writes.iter() {
        if let Some(ident_readers) = readers.get(name) {
            // Write after Read
            for &reader in ident_readers.iter().filter(|&reader| *reader != line) {
                order.edges.insert((reader, line));
            }
        } else if let Some(&def) = last_defs.get(name) {
            // Write after Write
            order.edges.insert((def, line));
        }

        last_defs.insert(name.clone(), line);
        readers.remove(name);
    }
}

fn record_effect(
    order: &mut Order,
    line: StatementIndex,
    is_effect: bool,
    last_effect: &mut Option<StatementIndex>,
) {
    if is_effect {
        if let Some(effect_stmt) = last_effect {
            order.edges.insert((*effect_stmt, line));
        }
        *last_effect = Some(line);
    }
}

/// The dependency edges between `statements`, given the names already in scope.
pub(super) fn order_of(statements: &[Statement], declared: &HashSet<Identifier>) -> Order {
    let mut order = Order {
        len: statements.len(),
        edges: BTreeSet::new(),
    };
    let mut declared = declared.clone();
    let mut last_def: PerName<StatementIndex> = HashMap::new();
    let mut readers: PerName<Vec<StatementIndex>> = HashMap::new();
    let mut last_effect: Option<StatementIndex> = None;

    for (j, statement) in statements.iter().enumerate() {
        if let StmtKind::Declaration { name, .. } = &statement.kind {
            declared.insert(name.clone());
        }
        let summary = of_statement(statement);
        let reads = expand(&summary.reads, &declared, &last_def, &readers);
        let writes = expand(&summary.writes, &declared, &last_def, &readers);

        record_reads(&mut order, j, reads, &last_def, &mut readers);

        record_writes(&mut order, j, writes, &mut last_def, &mut readers);

        record_effect(&mut order, j, summary.effect, &mut last_effect);
    }

    order
}

/// The orders of a body and, recursively, of the bodies nested in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dependencies {
    pub order: Order,
    /// `children[i]` holds the analyses of statement `i`'s bodies: an `If`'s
    /// branches, or a loop's body; empty for any other statement.
    pub children: Vec<Vec<Dependencies>>,
}

/// The dependency orders of `function`'s body and every body nested in it.
pub fn dependencies_of(function: &Function) -> Dependencies {
    let declared = function.params.iter().cloned().collect();
    analyze(&function.body.statements, declared)
}

fn analyze(statements: &[Statement], mut declared: HashSet<Identifier>) -> Dependencies {
    let order = order_of(statements, &declared);
    let mut children = Vec::with_capacity(statements.len());

    for statement in statements {
        let bodies: Vec<&Compound> = match &statement.kind {
            StmtKind::If {
                then_branch,
                else_branch,
                ..
            } => std::iter::once(then_branch)
                .chain(else_branch.as_ref())
                .collect(),
            StmtKind::While { body, .. }
            | StmtKind::DoWhile { body, .. }
            | StmtKind::For { body, .. } => vec![body],
            _ => Vec::new(),
        };
        children.push(
            bodies
                .into_iter()
                .map(|body| analyze(&body.statements, declared.clone()))
                .collect(),
        );

        if let StmtKind::Declaration { name, .. } = &statement.kind {
            declared.insert(name.clone());
        }
    }
    Dependencies { order, children }
}
