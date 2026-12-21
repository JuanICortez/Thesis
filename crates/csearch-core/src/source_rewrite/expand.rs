//! Expansion of a rule's `fix` template from the captures of a match.
use ast_grep_core::meta_var::MetaVarEnv;
use ast_grep_core::tree_sitter::StrDoc;
use ast_grep_language::SupportLang;

use super::CopySegment;

/// Expands `$NAME` and `$$$NAME` in `template` from `env`, pasting each capture verbatim from `text`.
/// Returns the new text and a copy segment, relative to it, for every pasted capture.
pub(super) fn expand(
    template: &str,
    env: &MetaVarEnv<'_, StrDoc<SupportLang>>,
    text: &str,
) -> (String, Vec<CopySegment>) {
    let mut out = String::new();
    let mut copies = Vec::new();
    let mut rest = template;
    while let Some(i) = rest.find('$') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let multi = rest.starts_with("$$$");
        let name_start = if multi { 3 } else { 1 };
        let name_len = rest[name_start..]
            .find(|c: char| !(c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_'))
            .unwrap_or(rest.len() - name_start);
        if name_len == 0 {
            out.push('$');
            rest = &rest[1..];
            continue;
        }
        let name = &rest[name_start..name_start + name_len];
        let mut needs_newline = false;
        let range = if multi {
            let nodes = env.get_multiple_matches(name);
            // A line comment or directive runs to the end of its line, so what follows needs a new one.
            needs_newline = nodes.last().is_some_and(|n| {
                n.text().starts_with("//") || n.kind().starts_with("preproc")
            });
            nodes.first().zip(nodes.last()).map(|(a, b)| a.range().start..b.range().end)
        } else {
            env.get_match(name).map(|n| n.range())
        };
        if let Some(range) = range.filter(|r| !r.is_empty()) {
            let new_start = out.len();
            out.push_str(&text[range.clone()]);
            copies.push(CopySegment { new_start, new_end: out.len(), old_start: range.start });
            if needs_newline {
                out.push('\n');
            }
        }
        rest = &rest[name_start + name_len..];
    }
    out.push_str(rest);
    (out, copies)
}
