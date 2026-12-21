//! The edit log of a rewrite and the mapping of spans in the rewritten text back to the original.
use crate::span::Span;

/// A stretch of inserted text that is a verbatim copy of `old_start..` in the old text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CopySegment {
    pub new_start: usize,
    pub new_end: usize,
    pub old_start: usize,
}

/// One applied edit: the replaced range in the old text, the inserted range in the new text,
/// and which parts of the inserted text were copied from the old text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditRecord {
    pub old_start: usize,
    pub old_end: usize,
    pub new_start: usize,
    pub new_end: usize,
    pub copies: Vec<CopySegment>,
}

/// The edits of every rewrite round, oldest round first; each round's edits are sorted and disjoint.
#[derive(Default, Clone, Debug)]
pub struct SpanMap {
    rounds: Vec<Vec<EditRecord>>,
}

impl SpanMap {
    /// Returns a map that sends every span to itself.
    pub fn identity() -> SpanMap {
        SpanMap::default()
    }

    /// Appends the edits of one more round, applied after every round already held.
    pub fn push_round(&mut self, edits: Vec<EditRecord>) {
        self.rounds.push(edits);
    }

    /// Appends every round of `later`, which was computed on the text this map produced.
    pub fn append(&mut self, later: SpanMap) {
        self.rounds.extend(later.rounds);
    }

    /// Maps a span in the fully rewritten text back to the original source.
    pub fn to_original(&self, span: Span) -> Span {
        self.rounds.iter().rev().fold(span, |span, edits| back(edits, span))
    }
}

/// Maps `span`, in the text produced by one round of `edits`, to the text before that round.
fn back(edits: &[EditRecord], span: Span) -> Span {
    let (start, end) = (back_point(edits, span.start, false), back_point(edits, span.end, true));
    if start <= end {
        return Span::new(start, end);
    }
    // Reordered copies swapped the ends: fall back to the whole edit holding the span's start.
    match edits.iter().find(|e| e.new_start <= span.start && span.start < e.new_end) {
        Some(edit) => Span::new(edit.old_start, edit.old_end),
        None => Span::new(end, start),
    }
}

/// Maps one offset; inside copied text it maps exactly, elsewhere inside an edit it snaps outward
/// (a start to `old_start`, an end to `old_end`).
fn back_point(edits: &[EditRecord], offset: usize, is_end: bool) -> usize {
    // Net length the edits wholly before `offset` removed from the old text.
    let mut shift: isize = 0;
    for edit in edits {
        let inside = if is_end {
            offset > edit.new_start && offset <= edit.new_end
        } else {
            offset >= edit.new_start && offset < edit.new_end
        };
        if inside {
            for seg in &edit.copies {
                let in_copy = if is_end {
                    offset > seg.new_start && offset <= seg.new_end
                } else {
                    offset >= seg.new_start && offset < seg.new_end
                };
                if in_copy {
                    return seg.old_start + (offset - seg.new_start);
                }
            }
            return if is_end { edit.old_end } else { edit.old_start };
        }
        if edit.new_end > offset {
            break;
        }
        shift += (edit.old_end - edit.old_start) as isize - (edit.new_end - edit.new_start) as isize;
    }
    (offset as isize + shift) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edit(old: (usize, usize), new: (usize, usize), copies: &[(usize, usize, usize)]) -> EditRecord {
        EditRecord {
            old_start: old.0,
            old_end: old.1,
            new_start: new.0,
            new_end: new.1,
            copies: copies
                .iter()
                .map(|&(new_start, new_end, old_start)| CopySegment { new_start, new_end, old_start })
                .collect(),
        }
    }

    fn map_of(rounds: Vec<Vec<EditRecord>>) -> SpanMap {
        let mut map = SpanMap::identity();
        for round in rounds {
            map.push_round(round);
        }
        map
    }

    #[test]
    fn identity_maps_every_span_to_itself() {
        assert_eq!(SpanMap::identity().to_original(Span::new(3, 9)), Span::new(3, 9));
    }

    #[test]
    fn text_after_an_edit_shifts_back() {
        let map = map_of(vec![vec![edit((5, 11), (5, 9), &[])]]);
        assert_eq!(map.to_original(Span::new(12, 15)), Span::new(14, 17));
    }

    #[test]
    fn a_span_inside_synthesized_text_snaps_to_the_whole_edit() {
        let map = map_of(vec![vec![edit((5, 11), (5, 9), &[])]]);
        assert_eq!(map.to_original(Span::new(6, 8)), Span::new(5, 11));
    }

    #[test]
    fn a_span_starting_outside_and_ending_in_synthesized_text_covers_the_edit() {
        let map = map_of(vec![vec![edit((5, 11), (5, 9), &[])]]);
        assert_eq!(map.to_original(Span::new(3, 7)), Span::new(3, 11));
    }

    #[test]
    fn a_span_inside_a_copy_maps_exactly() {
        let map = map_of(vec![vec![edit((10, 30), (10, 24), &[(14, 20, 22)])]]);
        assert_eq!(map.to_original(Span::new(15, 18)), Span::new(23, 26));
    }

    #[test]
    fn a_span_equal_to_a_copy_maps_to_the_original_range() {
        let map = map_of(vec![vec![edit((10, 30), (10, 24), &[(14, 20, 22)])]]);
        assert_eq!(map.to_original(Span::new(14, 20)), Span::new(22, 28));
    }

    #[test]
    fn nested_rounds_compose_newest_first() {
        let first = edit((0, 10), (0, 4), &[(2, 4, 6)]);
        let second = edit((0, 4), (0, 9), &[(5, 9, 2)]);
        let map = map_of(vec![vec![first], vec![second]]);
        assert_eq!(map.to_original(Span::new(6, 7)), Span::new(7, 8));
    }

    #[test]
    fn reordered_copies_fall_back_to_the_whole_edit() {
        let swapped = edit((0, 20), (0, 20), &[(0, 5, 15), (10, 15, 0)]);
        let map = map_of(vec![vec![swapped]]);
        assert_eq!(map.to_original(Span::new(2, 12)), Span::new(0, 20));
    }

    #[test]
    fn append_continues_from_the_text_the_first_map_produced() {
        let mut map = map_of(vec![vec![edit((5, 11), (5, 9), &[])]]);
        map.append(map_of(vec![vec![edit((0, 2), (0, 4), &[])]]));
        assert_eq!(map.to_original(Span::new(14, 16)), Span::new(14, 16));
    }
}
