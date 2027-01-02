//! Word-level emphasis uses the existing split alignment in both layouts.
use super::{Algorithm, Diff, InternedInput, SplitRow};

struct Words<'a> {
    tokens: Vec<&'a str>,
    // Scalar offsets of token boundaries, including the end of the line.
    columns: Vec<usize>,
}

impl<'a> Words<'a> {
    fn new(line: &'a str) -> Self {
        let mut tokens = Vec::new();
        let mut columns = vec![0];
        let mut chars = line.char_indices().peekable();
        let mut offset = 0;
        while let Some((start, c)) = chars.next() {
            offset += 1;
            let same_run = |next: char| {
                (unicode_ident::is_xid_continue(c) && unicode_ident::is_xid_continue(next))
                    || (c.is_whitespace() && next.is_whitespace())
            };
            while chars.next_if(|&(_, next)| same_run(next)).is_some() {
                offset += 1;
            }
            let end = chars.peek().map_or(line.len(), |&(i, _)| i);
            tokens.push(&line[start..end]);
            columns.push(offset);
        }
        Self { tokens, columns }
    }

    fn span(&self, range: std::ops::Range<u32>) -> Option<[usize; 2]> {
        (!range.is_empty()).then(|| {
            [
                self.columns[range.start as usize] + 1,
                self.columns[range.end as usize],
            ]
        })
    }
}

impl SplitRow<'_> {
    /// Inclusive scalar columns on each side, excluding unpaired lines.
    pub fn changed_words(&self) -> [Vec<[usize; 2]>; 2] {
        let mut spans = [Vec::new(), Vec::new()];
        let (Some(a), Some(b)) = (self.left, self.right) else {
            return spans;
        };
        // Keep minified lines and very dense expressions at line granularity.
        if a.head.is_some() || a.text.len() + b.text.len() > 8192 || a.text == b.text {
            return spans;
        }
        let before = Words::new(&a.text);
        let after = Words::new(&b.text);
        if before.tokens.len() + after.tokens.len() > 512 {
            return spans;
        }
        let mut input = InternedInput::default();
        input.update_before(before.tokens.iter().copied());
        input.update_after(after.tokens.iter().copied());
        for hunk in Diff::compute(Algorithm::Histogram, &input).hunks() {
            spans[0].extend(before.span(hunk.before));
            spans[1].extend(after.span(hunk.after));
        }
        spans
    }
}

#[cfg(test)]
mod tests {
    use super::super::{FileRows, rows};

    fn compare(before: &str, after: &str) -> [Vec<[usize; 2]>; 2] {
        FileRows {
            rows: rows(before.as_bytes(), after.as_bytes(), true),
            ..Default::default()
        }
        .split()[0]
            .changed_words()
    }

    #[test]
    fn unicode_identifiers_punctuation_and_multiple_edits() {
        assert_eq!(
            compare("🍐\tlet cafe\u{301} = old_2;", "🍐\tlet 茶 = fresh;"),
            [vec![[7, 11], [15, 19]], vec![[7, 7], [11, 15]]]
        );
        assert_eq!(compare("if (a < b)", "if (a <= b)"), [vec![], vec![[8, 8]]]);
        assert_eq!(compare("a += 2;", "a = 2;"), [vec![[3, 3]], vec![]]);
    }

    #[test]
    fn unpaired_unchanged_and_very_long_rows_have_no_word_marks() {
        for (a, b) in [
            ("", "new"),
            ("old", ""),
            ("line\r\n", "line\n"),
            ("same", "same"),
            (&"x".repeat(8192), "new"),
            (&"a.".repeat(300), "b."),
        ] {
            assert!(compare(a, b).iter().all(Vec::is_empty));
        }
    }
}
