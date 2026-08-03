//! Minimal inline-markdown escaping (spec §4.3).
//!
//! Map prose is neither plain text nor trusted HTML: a title may carry inline
//! `` `code` `` (the reference renders `<code>rekey</code>` inside a title). So we run a
//! single, trivially-correct transform — **backtick runs become `<code>…</code>`, every
//! other run is HTML-escaped** — and render the result with askama's `|safe`. Scope is
//! backticks only: no `*em*`, no `[links]`. Structured fields (ids, slugs, counts,
//! paths) never pass through here; they render via askama's default auto-escaping.

/// HTML-escape a run of plain text: `&`, `<`, `>`, `"`.
pub fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(c),
        }
    }
    out
}

/// Backtick-only inline markdown → safe HTML. Text between paired backticks becomes a
/// `<code>` element (its contents still escaped); everything else is escaped. An unpaired
/// trailing backtick is treated as literal text, so the output is always well-formed.
pub fn inline_md(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    // Even segments are prose (escape); odd segments are code spans — but only when the
    // span is actually closed. Count backticks to decide the fate of the final segment.
    let ticks = s.bytes().filter(|&b| b == b'`').count();
    let closed = ticks % 2 == 0;
    let last = s.split('`').count().saturating_sub(1);

    for (i, seg) in s.split('`').enumerate() {
        let is_code = i % 2 == 1;
        if is_code && (i != last || closed) {
            out.push_str("<code>");
            out.push_str(&esc(seg));
            out.push_str("</code>");
        } else {
            // Prose run, or the dangling text after an unpaired backtick: re-insert the
            // literal backtick that opened the (never-closed) final span.
            if is_code {
                out.push('`');
            }
            out.push_str(&esc(seg));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backticks_become_code() {
        assert_eq!(inline_md("does `rekey` rotate?"), "does <code>rekey</code> rotate?");
    }

    #[test]
    fn escapes_outside_and_inside_code() {
        assert_eq!(inline_md("a < b & `c > d`"), "a &lt; b &amp; <code>c &gt; d</code>");
    }

    #[test]
    fn no_injection() {
        assert_eq!(
            inline_md("<script>alert(1)</script>"),
            "&lt;script&gt;alert(1)&lt;/script&gt;"
        );
    }

    #[test]
    fn unpaired_backtick_is_literal() {
        assert_eq!(inline_md("90% `paranoid"), "90% `paranoid");
    }

    #[test]
    fn plain_text_untouched() {
        assert_eq!(inline_md("just words"), "just words");
    }
}
