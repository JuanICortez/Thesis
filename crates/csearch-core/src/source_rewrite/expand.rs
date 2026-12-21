//! Expansion of a rule's `fix` template from the captures of a match.
use ast_grep_core::meta_var::MetaVarEnv;
use ast_grep_core::tree_sitter::StrDoc;
use ast_grep_language::SupportLang;

use std::ops::Range;

use crate::span::CopySegment;

type Env<'a> = MetaVarEnv<'a, StrDoc<SupportLang>>;

/// A `$NAME` or `$$$NAME` found at the start of a template slice.
struct Placeholder<'t> {
    name: &'t str,
    multi: bool,
    len: usize,
}

/// A captured region of the source and whether a newline must follow it once pasted.
struct Capture {
    range: Range<usize>,
    needs_newline: bool,
}

/// Reads the placeholder at the start of `rest`, or `None` when the `$` is a literal.
fn parse_placeholder(rest: &str) -> Option<Placeholder<'_>> {
    let multi = rest.starts_with("$$$");
    let name_start = if multi { 3 } else { 1 };
    let name_len = rest[name_start..]
        .find(|c: char| !(c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_'))
        .unwrap_or(rest.len() - name_start);
    (name_len > 0).then(|| Placeholder {
        name: &rest[name_start..name_start + name_len],
        multi,
        len: name_start + name_len,
    })
}

/// Finds the source range a placeholder captured, or `None` when it captured nothing.
fn capture_of(env: &Env<'_>, p: &Placeholder<'_>) -> Option<Capture> {
    if !p.multi {
        let range = env.get_match(p.name)?.range();
        return Some(Capture { range, needs_newline: false });
    }
    let nodes = env.get_multiple_matches(p.name);
    let (first, last) = nodes.first().zip(nodes.last())?;
    // A line comment or directive runs to the end of its line, so what follows needs a new one.
    let needs_newline = last.text().starts_with("//") || last.kind().starts_with("preproc");
    Some(Capture { range: first.range().start..last.range().end, needs_newline })
}

/// Expands `$NAME` and `$$$NAME` in `template` from `env`, pasting each capture verbatim from `text`.
/// Returns the new text and a copy segment, relative to it, for every pasted capture.
pub(super) fn expand(template: &str, env: &Env<'_>, text: &str) -> (String, Vec<CopySegment>) {
    let mut out = String::new();
    let mut copies = Vec::new();
    let mut rest = template;
    while let Some(i) = rest.find('$') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let Some(p) = parse_placeholder(rest) else {
            out.push('$');
            rest = &rest[1..];
            continue;
        };
        if let Some(cap) = capture_of(env, &p).filter(|c| !c.range.is_empty()) {
            let new_start = out.len();
            out.push_str(&text[cap.range.clone()]);
            copies.push(CopySegment { new_start, new_end: out.len(), old_start: cap.range.start });
            if cap.needs_newline {
                out.push('\n');
            }
        }
        rest = &rest[p.len..];
    }
    out.push_str(rest);
    (out, copies)
}
