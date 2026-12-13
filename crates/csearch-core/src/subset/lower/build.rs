//! Building blocks shared by the expression and statement lowering.

use std::collections::HashMap;

use slotted_egraphs::{AppliedId, Id, RecExpr, Slot, SlotMap};

use crate::cast::Identifier;
use crate::lang::CSubset;
use crate::span::{Span, SpanTree};

/// Binds each name of a function to one slot, flat across nested blocks.
pub(in crate::subset) struct Names {
    slots: HashMap<Identifier, Slot>,
    order: Vec<Slot>,
}

impl Names {
    pub(in crate::subset) fn new() -> Names {
        Names {
            slots: HashMap::new(),
            order: Vec::new(),
        }
    }

    /// The slot of `name`: a fresh one on first use, the same one afterwards.
    pub(in crate::subset) fn slot(&mut self, name: &Identifier) -> Slot {
        if let Some(slot) = self.slots.get(name) {
            return *slot;
        }
        let slot = Slot::fresh();
        self.slots.insert(name.clone(), slot);
        self.order.push(slot);
        slot
    }

    /// Every slot handed out so far, in first-use order.
    pub(in crate::subset) fn slots(&self) -> Vec<Slot> {
        self.order.clone()
    }

    /// Every name seen so far with its slot, in first-use order.
    pub(in crate::subset) fn binders(&self) -> Vec<(Slot, Identifier)> {
        let by_slot: HashMap<Slot, &Identifier> =
            self.slots.iter().map(|(name, slot)| (*slot, name)).collect();
        self.order
            .iter()
            .map(|slot| (*slot, by_slot[slot].clone()))
            .collect()
    }
}

pub(in crate::subset) type Lowered = (RecExpr<CSubset>, SpanTree);

pub(in crate::subset) fn placeholder() -> AppliedId {
    AppliedId::new(Id(0), SlotMap::new())
}

/// Builds `node` over `children`, which replace its placeholder children in order.
pub(in crate::subset) fn assemble(node: CSubset, span: Span, children: Vec<Lowered>) -> Lowered {
    let (exprs, trees): (Vec<_>, Vec<_>) = children.into_iter().unzip();
    let tree = if trees.is_empty() {
        SpanTree::leaf(span)
    } else {
        SpanTree::node(span, trees)
    };
    (
        RecExpr {
            node,
            children: exprs,
        },
        tree,
    )
}
