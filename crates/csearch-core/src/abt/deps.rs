//! The dependency relation: which statements of a body must stay ordered.
//!
//! One forward sweep per body turns each statement's [`Summary`] into edges
//! between statement indices. Plain CAst analysis — no e-graph is involved.

use std::collections::{BTreeSet, HashMap, HashSet};

use super::summary::{of_statement, NameSet};
use crate::cast::{Identifier, Statement, StmtKind};

type StatementIndex = usize;
type PerName<T> = HashMap<Identifier, T>;

/// The direct dependency edges between the statements of one body.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Order {
    pub len: usize,
    /// `(i, j)` means statement `j` depends on statement `i`, and `i < j`.
    pub edges: BTreeSet<(usize, usize)>,
}

/// The names `set` stands for: its own, or every name in scope and tracked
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
        all.into_iter().collect()
    } else {
        set.names().cloned().collect()
    }
}

fn record_reads(
    order: &mut Order,
    line: StatementIndex,
    reads: Vec<Identifier>,
    writers: &PerName<StatementIndex>,
    readers: &mut PerName<Vec<StatementIndex>>,
) {
    for name in reads.iter() {
        if let Some(&def) = writers.get(name) {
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
    writers: &mut PerName<StatementIndex>,
    readers: &mut PerName<Vec<StatementIndex>>,
) {
    for name in writes.iter() {
        if let Some(ident_readers) = readers.get(name) {
            // Write after Read
            for &reader in ident_readers.iter().filter(|&reader| *reader != line) {
                order.edges.insert((reader, line));
            }
        } else if let Some(&def) = writers.get(name) {
            // Write after Write
            order.edges.insert((def, line));
        }

        writers.insert(name.clone(), line);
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
fn order_of(statements: &[Statement], declared: &HashSet<Identifier>) -> Order {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lower::build_translation_unit;

    fn edges(src: &str) -> Vec<(usize, usize)> {
        let unit = build_translation_unit(src);
        let function = unit.functions().next().expect("a function");
        let declared = function.params.iter().cloned().collect();
        order_of(&function.body.statements, &declared)
            .edges
            .into_iter()
            .collect()
    }

    #[test]
    fn raw_and_war_without_a_redundant_waw() {
        assert_eq!(
            edges("int f(int x, int y) { x = 1; y = x; x = 2; return y; }"),
            vec![(0, 1), (1, 2), (1, 3)]
        );
    }

    #[test]
    fn waw_when_no_read_sits_between() {
        assert_eq!(
            edges("int f(int x) { x = 1; x = 2; return 0; }"),
            vec![(0, 1)]
        );
    }

    #[test]
    fn a_read_with_no_def_gives_no_edge() {
        assert_eq!(edges("int f(int x) { return x; }"), vec![]);
    }

    #[test]
    fn two_calls_are_ordered() {
        assert_eq!(
            edges("int f(int a) { g(a); h(a); return 0; }"),
            vec![(0, 1), (1, 2)]
        );
    }

    #[test]
    fn an_unrelated_write_is_not_ordered_against_a_call() {
        assert_eq!(
            edges("int f(int a, int b) { g(a); b = 1; return b; }"),
            vec![(0, 2), (1, 2)]
        );
    }

    #[test]
    fn a_compound_depends_on_the_earlier_def_of_what_it_may_write() {
        assert_eq!(
            edges("int f(int c) { int x = 3; if (c) { x = 5; } return x; }"),
            vec![(0, 1), (1, 2)]
        );
    }

    #[test]
    fn unsupported_is_ordered_against_everything_declared() {
        assert_eq!(
            edges("int f(int a) { int x = 1; goto end; x = 2; return 0; }"),
            vec![(0, 1), (1, 2), (1, 3)]
        );
    }

    #[test]
    fn a_return_is_ordered_after_a_call() {
        assert_eq!(edges("int f(int a) { g(a); return a; }"), vec![(0, 1)]);
    }

    #[test]
    fn an_empty_body_has_no_edges() {
        assert_eq!(edges("int f(void) { }"), vec![]);
    }

    #[test]
    fn a_statement_never_depends_on_itself() {
        let found = edges("int f(int x) { x = x + 1; x = x + 1; return 0; }");
        assert!(found.contains(&(0, 1)), "{found:?}");
        assert!(found.iter().all(|(i, j)| i < j), "{found:?}");
    }

    #[test]
    fn two_readers_both_precede_the_next_write() {
        let found = edges("int f(int x, int a, int b) { a = x; b = x; x = 0; return 0; }");
        assert!(
            found.contains(&(0, 2)) && found.contains(&(1, 2)),
            "{found:?}"
        );
    }

    #[test]
    fn a_redeclared_name_is_the_same_name() {
        let found = edges("int f(void) { int x = 1; int x = 2; return 0; }");
        assert!(found.contains(&(0, 1)), "{found:?}");
    }

    #[test]
    fn unsupported_first_with_nothing_declared() {
        assert_eq!(
            edges("int f(void) { goto end; g(); return 0; }"),
            vec![(0, 1), (1, 2)]
        );
    }
}
