//! The dependency relation: which statements of a body must stay ordered.
//!
//! One forward sweep per body turns each statement's [`Summary`] into edges
//! between statement indices. Plain CAst analysis — no e-graph is involved.

use std::collections::{BTreeSet, HashMap, HashSet};

use super::memory::MemoryFacts;
use super::summary::{of_statement_with, NameSet};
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

/// The place standing for memory the function cannot name.
fn unknown_place() -> Identifier {
    Identifier("*".to_string())
}

/// The names `set` stands for: its own, plus every name in scope and tracked
/// when it is unbounded, plus `Unknown`, every cell and every region when it reaches through a pointer.
fn expand(
    set: &NameSet,
    declared: &HashSet<Identifier>,
    last_def: &PerName<StatementIndex>,
    readers: &PerName<Vec<StatementIndex>>,
    facts: &MemoryFacts,
) -> Vec<Identifier> {
    if set.is_pointee() {
        let mut all: HashSet<Identifier> = set.names().cloned().collect();
        all.insert(unknown_place());
        all.extend(facts.cells.iter().cloned());
        all.extend(facts.bases.iter().map(NameSet::region_of));
        if set.is_unbounded() {
            all.extend(declared.iter().cloned());
            all.extend(last_def.keys().cloned());
            all.extend(readers.keys().cloned());
        }
        all.into_iter().collect()
    } else if set.is_unbounded() {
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
pub(super) fn order_of(statements: &[Statement], declared: &HashSet<Identifier>, facts: &MemoryFacts) -> Order {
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
        let summary = of_statement_with(statement, facts);
        let reads = expand(&summary.reads, &declared, &last_def, &readers, facts);
        let writes = expand(&summary.writes, &declared, &last_def, &readers, facts);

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
    analyze(&function.body.statements, declared, &MemoryFacts::of_function(function))
}

fn analyze(statements: &[Statement], mut declared: HashSet<Identifier>, facts: &MemoryFacts) -> Dependencies {
    let order = order_of(statements, &declared, facts);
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
                .map(|body| analyze(&body.statements, declared.clone(), facts))
                .collect(),
        );

        if let StmtKind::Declaration { name, .. } = &statement.kind {
            declared.insert(name.clone());
        }
    }
    Dependencies { order, children }
}
