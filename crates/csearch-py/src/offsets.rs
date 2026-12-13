use csearch_core::span::Span;

/// Converts byte offsets into a source string to character offsets.
pub struct CharOffsets {
    starts: Vec<usize>,
}

impl CharOffsets {
    /// Records where every character of `src` starts, plus the end of `src`.
    pub fn new(src: &str) -> CharOffsets {
        let mut starts: Vec<usize> = src.char_indices().map(|(byte, _)| byte).collect();
        starts.push(src.len());
        CharOffsets { starts }
    }

    /// Returns the span as a (start, end) pair of character offsets.
    pub fn span(&self, span: Span) -> (usize, usize) {
        let to_char = |byte: usize| self.starts.partition_point(|&start| start < byte);
        (to_char(span.start), to_char(span.end))
    }
}
