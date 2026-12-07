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

    fn dependencies(src: &str) -> Dependencies {
        let unit = build_translation_unit(src);
        let function = unit.functions().next().expect("a function");
        dependencies_of(function)
    }

    fn edges_of(order: &Order) -> Vec<(usize, usize)> {
        order.edges.iter().copied().collect()
    }

    #[test]
    fn children_mirror_the_nesting() {
        let deps = dependencies(
            "int f(int c) { if (c) { c = 1; } else { c = 2; } while (c) { c = c - 1; } return c; }",
        );
        assert_eq!(deps.children.len(), 3);
        assert_eq!(deps.children[0].len(), 2);
        assert_eq!(deps.children[1].len(), 1);
        assert_eq!(deps.children[2].len(), 0);
    }

    #[test]
    fn a_body_read_with_no_earlier_body_write_has_no_inner_edge() {
        let deps = dependencies("int f(int n, int s) { while (n) { s = s + n; } return s; }");
        assert_eq!(edges_of(&deps.children[0][0].order), vec![]);
        assert_eq!(edges_of(&deps.order), vec![(0, 1)]);
    }

    #[test]
    fn inner_edges_use_the_bodys_own_indices() {
        let deps = dependencies(
            "int f(int x, int y, int c) { if (c) { x = 1; y = x; x = 2; } return y; }",
        );
        assert_eq!(edges_of(&deps.children[0][0].order), vec![(0, 1), (1, 2)]);
    }

    #[test]
    fn declared_names_reach_a_nested_unsupported() {
        let deps =
            dependencies("int f(int c) { int x = 1; if (c) { goto end; x = 2; } return x; }");
        assert_eq!(edges_of(&deps.children[1][0].order), vec![(0, 1)]);
    }

    #[test]
    fn an_empty_function_has_an_empty_tree() {
        let deps = dependencies("int f(void) { }");
        assert_eq!(deps.order.len, 0);
        assert!(deps.children.is_empty());
    }

    /// `y` is never declared (a global), so only the summary's explicit names
    /// can make the `if` read it; they must survive an unbounded set.
    #[test]
    fn explicit_names_survive_an_unbounded_set() {
        assert_eq!(
            edges("int f(int c) { if (c) { goto end; t = y; } y = 1; return 0; }"),
            vec![(0, 1), (0, 2)]
        );
    }
}
