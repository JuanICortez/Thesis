use super::pattern::{body_order, parse_pattern, statement_tokens, SearchError};
use super::CodeBase;

use crate::span::Span;

use slotted_egraphs::{ematch_all_with_roots, PoMatch, PoSearcher, Searcher, Subst};

/// An expression match: the variable bindings and every source span where the matched shape occurs.
#[derive(Debug, Clone)]
pub struct Match {
    pub subst: Subst,
    pub spans: Vec<Span>,
}

/// A statement-sequence match: the fork's match and, per pattern element, where its statement is.
#[derive(Clone, Debug)]
pub struct StatementMatch {
    pub matched: PoMatch,
    pub spans: Vec<Vec<Span>>,
}

impl CodeBase {
    /// Fails with `Unusable` once a saturation has been abandoned.
    fn ensure_usable(&self) -> Result<(), SearchError> {
        if self.usable {
            Ok(())
        } else {
            Err(SearchError::Unusable)
        }
    }

    /// Finds every e-class holding a node that matches the S-expression `pattern`.
    pub fn search_expr(&self, pattern: &str) -> Result<Vec<Match>, SearchError> {
        self.ensure_usable()?;
        let pattern = parse_pattern(pattern)?;
        Ok(ematch_all_with_roots(&self.egraph, &pattern)
            .into_iter()
            .map(|(root, subst)| Match {
                subst,
                spans: self.spans_of(&root),
            })
            .collect())
    }

    /// Finds every e-class whose constant value is `value`, whether or not a `Num` node was added for it.
    pub fn search_constant(&self, value: i64) -> Result<Vec<Match>, SearchError> {
        self.ensure_usable()?;
        Ok(self
            .egraph
            .ids()
            .into_iter()
            .filter(|&id| self.egraph.analysis_data(id).0 == Some(value))
            .map(|id| Match {
                subst: Subst::default(),
                spans: self.spans_of(&self.egraph.mk_identity_applied_id(id)),
            })
            .collect())
    }

    /// Finds every `Body` whose whole statement order matches `tokens`.
    pub fn search_statements(&self, tokens: &[&str]) -> Result<Vec<StatementMatch>, SearchError> {
        self.ensure_usable()?;
        let searcher = PoSearcher {
            pattern: statement_tokens(tokens)?,
            get_po: body_order,
        };
        Ok(searcher
            .search(&self.egraph)
            .into_iter()
            .map(|matched| StatementMatch {
                spans: self.statement_spans(&matched),
                matched,
            })
            .collect())
    }
}
