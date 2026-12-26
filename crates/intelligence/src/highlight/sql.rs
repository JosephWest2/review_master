//! SQL is coloured by this lexer instead of a tree-sitter grammar: the only
//! grammar covering the dialects adds 13.4 MB to the binary and still drops
//! whole triggers and batches. One pass over the tokens, with no statement
//! structure, so one dialect's syntax can never cost the rest of a file.
use super::{Grammar, Limit, Styles, progress};
use std::{collections::HashMap, sync::OnceLock, time::Instant};

pub(super) const NAMES: &[&str] = &[
    "keyword", "type", "string", "number", "comment", "operator", "function", "constant",
];
pub(super) const KEYWORD: u8 = 1;
const TYPE: u8 = 2;
pub(super) const STRING: u8 = 3;
pub(super) const NUMBER: u8 = 4;
pub(super) const COMMENT: u8 = 5;
pub(super) const OPERATOR: u8 = 6;
pub(super) const FUNCTION: u8 = 7;
pub(super) const CONSTANT: u8 = 8;

/// Keywords of PostgreSQL, MySQL, SQLite and SQL Server that real scripts use.
/// Words that are as often column names (`name`, `status`) are left out.
const KEYWORDS: &str = "abort action add after all alter always analyze and any as asc attach
autoincrement auto_increment before begin between by call cascade case cast catch charset check
close cluster clustered collate column comment commit concurrently conflict constraint continue
copy create cross current_date current_time current_timestamp current_user cursor database
deallocate declare default deferrable deferred definer delete delimiter deny desc detach
deterministic distinct do domain drop each else elseif elsif end engine enum escape except
exception exec execute exists explain extension false fetch filter first following for foreign
from full function generated glob go grant group handler having identity if ignore ilike
immediate immutable in increment index initially inner insert instead intersect into is
isnull join key language last lateral leave left like limit lock loop materialized merge
natural no nocount nonclustered not nothing notnull null nulls of off offset on only open or
order out outer over owner partition perform pivot plpgsql pragma preceding primary print
procedure raise raiserror range reads recursive references regexp reindex release rename repeat
replace restrict return returning returns revoke right role rollback row rows savepoint schema
security select sequence session_user set setof show similar sql stable start strict table temp temporary
then throw to top tran transaction trigger true truncate try union unique unlogged unpivot
unsigned until update use user using vacuum values variadic view virtual volatile when where
while window with without zerofill cache maxvalue minvalue owned zone notice warning";

const TYPES: &str = "array bigint bigserial binary bit blob bool boolean bytea char character
cidr citext clob date datetime datetime2 datetimeoffset dec decimal double float geography
geometry hierarchyid image inet int int2 int4 int8 integer interval json jsonb longblob longtext
macaddr mediumblob mediumint mediumtext money nchar ntext numeric nvarchar oid real regclass
rowversion serial smalldatetime smallint smallmoney smallserial sql_variant text time timestamp
timestamptz timetz tinyblob tinyint tinytext tsquery tsvector uniqueidentifier uuid varbinary
varchar varying xml year";

/// The name after these words is a table or view, coloured as a type.
const OBJECT_BEFORE: &[&str] = &[
    "exists",
    "from",
    "into",
    "join",
    "references",
    "table",
    "update",
    "view",
];

/// The class a word has on its own: keyword, type or constant.
fn class(word: &str) -> u8 {
    static WORDS: OnceLock<HashMap<&str, u8>> = OnceLock::new();
    let words = WORDS.get_or_init(|| {
        let keywords = KEYWORDS.split_ascii_whitespace().map(|w| (w, KEYWORD));
        let constants = ["true", "false", "null"].map(|w| (w, CONSTANT));
        keywords
            .chain(TYPES.split_ascii_whitespace().map(|w| (w, TYPE)))
            .chain(constants)
            .collect()
    });
    let mut lower = [0; 24];
    let Some(lower) = lower.get_mut(..word.len()) else {
        return 0;
    };
    lower.copy_from_slice(word.as_bytes());
    lower.make_ascii_lowercase();
    std::str::from_utf8(lower)
        .ok()
        .and_then(|w| words.get(w))
        .copied()
        .unwrap_or(0)
}

fn word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'#' | b'@') || b >= 0x80
}

/// `[x]` is a SQL Server or SQLite name, up to the first `]` on its line,
/// quotes included (`[test it doesn't fail]`), but no `[`. Right after a
/// word, `)`, `[` or `]`, or after `ARRAY`, it is a PostgreSQL array or
/// subscript, whose strings and numbers keep their colour.
fn name_bracket(s: &[u8], i: usize) -> bool {
    let before = s[..i].trim_ascii_end();
    let array = before.len() >= 5 && before[before.len() - 5..].eq_ignore_ascii_case(b"array");
    let adjacent = i > 0 && (word_byte(s[i - 1]) || matches!(s[i - 1], b')' | b'[' | b']'));
    let end = s[i + 1..]
        .iter()
        .position(|&c| matches!(c, b']' | b'[' | b'\n'));
    !array && !adjacent && end.is_some_and(|p| s[i + 1 + p] == b']')
}

pub(super) fn highlight(source: &str, deadline: Instant) -> Result<Styles, Limit> {
    Grammar::check_size(source)?;
    let s = source.as_bytes();
    let n = s.len();
    let mut classes = vec![0; n];
    // mysqldump output always quotes names with backticks, and its strings
    // escape with backslashes. Elsewhere `'C:\'` is a whole string.
    let backslash = s.contains(&b'`');
    let line_end = |i: usize| s[i..].iter().position(|&b| b == b'\n').map_or(n, |p| i + p);
    // Find `close` from `from`. With none in the file, the text cannot say
    // where it ends, so it is coloured to the end of its line only.
    let find = |from: usize, close: &[u8]| -> usize {
        s[from..]
            .windows(close.len())
            .position(|w| w == close)
            .map_or_else(|| line_end(from), |p| from + p + close.len())
    };
    let quoted = |from: usize, quote: u8, escapes: bool| -> usize {
        let mut i = from;
        while i < n {
            match s[i] {
                b'\\' if escapes => i += 2,
                b if b == quote && s.get(i + 1) == Some(&quote) => i += 2,
                b if b == quote => return i + 1,
                _ => i += 1,
            }
        }
        line_end(from)
    };
    // A byte-order mark is not part of the first word.
    let (mut i, mut steps) = (if source.starts_with('\u{feff}') { 3 } else { 0 }, 0u32);
    // Whether the next name is an object: 1 after `FROM` and its kin, 2 after
    // `ON`, where only `t(` is (`CREATE INDEX i ON t(c)`).
    let mut object = 0;
    let mut after_dot = false;
    while i < n {
        steps += 1;
        if steps.is_multiple_of(4096) && progress(deadline).is_break() {
            return Err(Limit::Timeout);
        }
        let b = s[i];
        let next = s.get(i + 1).copied().unwrap_or(0);
        // `#` starts a MySQL comment, and a name in SQL Server (`#temp`) and
        // an operator in PostgreSQL (`#>`) otherwise.
        let at_line_start = || {
            s[..i]
                .iter()
                .rev()
                .take_while(|&&c| c != b'\n')
                .all(u8::is_ascii_whitespace)
        };
        let hash = b == b'#'
            && (next.is_ascii_whitespace()
                || next == 0
                || (!word_byte(next) && next != b'>' && at_line_start()));
        let (end, class) = if (b == b'-' && next == b'-') || hash {
            (line_end(i), COMMENT)
        } else if b == b'/' && next == b'*' {
            // PostgreSQL and SQL Server nest block comments.
            let (mut depth, mut j) = (0, i);
            while j + 1 < n {
                match &s[j..j + 2] {
                    b"/*" => (depth, j) = (depth + 1, j + 2),
                    b"*/" => (depth, j) = (depth - 1, j + 2),
                    _ => j += 1,
                }
                if depth == 0 {
                    break;
                }
            }
            (if depth == 0 { j } else { find(i, b"*/") }, COMMENT)
        } else if b == b'\'' {
            (quoted(i + 1, b'\'', backslash), STRING)
        } else if matches!(b | 0x20, b'n' | b'e' | b'x' | b'b')
            && next == b'\''
            && (i == 0 || !word_byte(s[i - 1]))
        {
            (quoted(i + 2, b'\'', backslash || b | 0x20 == b'e'), STRING)
        } else if b == b'"' || b == b'`' {
            // Quoted names are names, and stay plain.
            (quoted(i + 1, b, false), 0)
        } else if b == b'[' && name_bracket(s, i) {
            (find(i, b"]"), 0)
        } else if b == b'$' {
            // Dollar-quote delimiters are marked and the body is read as SQL,
            // since that is where functions and procedures keep their code.
            // `$1` is a parameter.
            let j = s[i + 1..]
                .iter()
                .position(|&c| !(c.is_ascii_alphanumeric() || c == b'_'))
                .map_or(n, |p| i + 1 + p);
            let tag = !next.is_ascii_digit() && s.get(j) == Some(&b'$');
            if tag { (j + 1, STRING) } else { (j, 0) }
        } else if b.is_ascii_digit() || (b == b'.' && next.is_ascii_digit()) {
            let mut j = i + 1;
            while j < n
                && (s[j].is_ascii_alphanumeric()
                    || s[j] == b'.'
                    || (matches!(s[j], b'+' | b'-') && s[j - 1] | 0x20 == b'e'))
            {
                j += 1;
            }
            (j, NUMBER)
        } else if word_byte(b) {
            let mut j = i;
            while j < n && word_byte(s[j]) {
                j += 1;
            }
            let word = &source[i..j];
            let own = if matches!(b, b'@' | b'#') {
                0
            } else {
                class(word)
            };
            let call = s.get(j) == Some(&b'(');
            let class = match own {
                0 if b.is_ascii_alphabetic() && (object == 1 || object == 2 && call) => TYPE,
                0 if b.is_ascii_alphabetic() && call => FUNCTION,
                // `t.name` is a column even where `name` is a keyword.
                _ if after_dot => 0,
                _ => own,
            };
            object = match class {
                KEYWORD if word.eq_ignore_ascii_case("on") => 2,
                KEYWORD if OBJECT_BEFORE.iter().any(|w| w.eq_ignore_ascii_case(word)) => 1,
                TYPE if own == 0 && s.get(j) == Some(&b'.') => object,
                _ => 0,
            };
            (j, class)
        } else if b"+-*/%=<>!~^&|:".contains(&b) {
            let mut j = i + 1;
            while j < n
                && b"+-*/%=<>!~^&|:".contains(&s[j])
                && !s[j..].starts_with(b"--")
                && !s[j..].starts_with(b"/*")
            {
                j += 1;
            }
            (j, OPERATOR)
        } else {
            (i + 1, 0)
        };
        let end = end.min(n).max(i + 1);
        classes[i..end].fill(class);
        if !b.is_ascii_whitespace() {
            after_dot = b == b'.';
            if !word_byte(b) && b != b'.' {
                object = 0;
            }
        }
        i = end;
    }
    Ok(Styles::new(NAMES, classes, source))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// Each word with its class, in order, for one source.
    fn words(source: &str) -> Vec<(String, &'static str)> {
        let styles = highlight(source, Instant::now() + Duration::from_secs(3)).unwrap();
        let mut out = Vec::new();
        for (i, line) in source.split('\n').enumerate() {
            let chars: Vec<char> = line.chars().collect();
            for (start, end, class) in styles.tokens(i + 1, line) {
                out.push((chars[start - 1..end].iter().collect(), class));
            }
        }
        out
    }

    #[track_caller]
    fn check(source: &str, expected: &[(&str, &str)]) {
        let words = words(source);
        for &(word, class) in expected.iter().filter(|(_, c)| !c.is_empty()) {
            let found: Vec<_> = words
                .iter()
                .filter(|(w, _)| w == word)
                .map(|(_, c)| *c)
                .collect();
            assert!(
                found.contains(&class),
                "{word:?} as {class}: {found:?} in {words:?}"
            );
        }
        let plain = expected.iter().filter(|(_, c)| c.is_empty());
        for &(word, _) in plain {
            assert!(
                words.iter().all(|(w, _)| !w.contains(word)),
                "{word:?} is coloured: {words:?}"
            );
        }
    }

    // Trimmed from the Pagila, Sakila, Chinook and GitLab schemas.
    #[test]
    fn dialects() {
        check(
            "CREATE FUNCTION public.in_stock(p_id integer) RETURNS boolean\n    LANGUAGE plpgsql\n    AS $_$\nBEGIN\n    SELECT count(*) INTO v FROM rental WHERE id = $1;\n    NEW.\"id\" := nextval('s'::regclass);\n    RAISE NOTICE E'it\\'s';\nEND\n$_$;",
            &[
                ("$_$", "string"),
                ("SELECT", "keyword"),
                ("count", "function"),
                ("rental", "type"),
                ("in_stock", "function"),
                ("::", "operator"),
                ("regclass", "type"),
                ("E'it\\'s'", "string"),
                ("$1", ""),
                ("id\"", ""),
            ],
        );
        check(
            "# MySQL dump\nCREATE TABLE `film` (`year` YEAR, title VARCHAR(255) DEFAULT 'it\\'s -- x');\nDELIMITER //\nCREATE PROCEDURE p() BEGIN SELECT 1; END//\nDELIMITER ;",
            &[
                ("# MySQL dump", "comment"),
                ("'it\\'s -- x'", "string"),
                ("DELIMITER", "keyword"),
                ("END", "keyword"),
                ("1", "number"),
                ("`year`", ""),
            ],
        );
        check(
            "CREATE TABLE [dbo].[order] ([key] INT IDENTITY NOT NULL)\nGO\nSELECT @n = COUNT(*) FROM #temp WHERE x = N'caf\u{e9}' /* a /* nested */ b */ AND y = 0x1F\nGO",
            &[
                ("GO", "keyword"),
                ("N'caf\u{e9}'", "string"),
                ("/* a /* nested */ b */", "comment"),
                ("0x1F", "number"),
                ("[order]", ""),
                ("@n", ""),
                ("#temp", ""),
            ],
        );
        check(
            "CREATE TRIGGER t AFTER INSERT ON actor\n BEGIN\n  UPDATE actor SET last_update = DATETIME('NOW') WHERE rowid = new.rowid;\n END;",
            &[
                ("TRIGGER", "keyword"),
                ("UPDATE", "keyword"),
                ("'NOW'", "string"),
                ("END", "keyword"),
            ],
        );
    }

    #[test]
    fn brackets_and_byte_order_mark() {
        // PostgreSQL arrays and subscripts are code, SQL Server brackets are names.
        check(
            "\u{feff}SELECT ARRAY['a', 'b]'], x[1:2], '{1}'::int[] FROM [dbo].[Order Details] WHERE [select] = 'c'",
            &[
                ("SELECT", "keyword"),
                ("'a'", "string"),
                ("'b]'", "string"),
                ("1", "number"),
                ("'c'", "string"),
                ("[Order Details]", ""),
                ("[select]", ""),
            ],
        );
        // A name keeps its apostrophe, so the strings after it stay strings:
        // tSQLt names its tests this way, and SQLite reads `[...]` too.
        check(
            "CREATE PROCEDURE T.[test it doesn't fail]\nAS\nEXEC tSQLt.FakeTable 'dbo.T';\nSELECT 1;",
            &[
                ("EXEC", "keyword"),
                ("'dbo.T'", "string"),
                ("SELECT", "keyword"),
                ("[test it doesn't fail]", ""),
            ],
        );
        check(
            "CREATE TABLE [Bob's Orders] ([Id] INTEGER);\nINSERT INTO [Bob's Orders] VALUES (1, 'x');",
            &[
                ("INSERT", "keyword"),
                ("'x'", "string"),
                ("[Bob's Orders]", ""),
            ],
        );
        check(
            "SELECT ARRAY[['a', 'b']], x[1], y [2] FROM t",
            &[
                ("'a'", "string"),
                ("'b'", "string"),
                ("1", "number"),
                ("FROM", "keyword"),
            ],
        );
    }

    #[test]
    fn names_that_are_keywords() {
        // After a dot a keyword is a column, and `t(` after INTO is a table.
        check(
            "INSERT INTO users(name, user) SELECT u.user, u.order FROM u",
            &[
                ("users", "type"),
                ("INTO", "keyword"),
                ("user", "keyword"),
                ("order", ""),
            ],
        );
    }

    #[test]
    fn unterminated_text_stops_at_its_line() {
        for open in ["'abc", "/* abc", "\"abc", "`abc"] {
            check(
                &format!("SELECT {open}\nSELECT 1"),
                &[("SELECT", "keyword"), ("1", "number")],
            );
            let words = words(&format!("SELECT {open}\nSELECT 1"));
            assert_eq!(
                words.iter().filter(|(_, c)| *c == "keyword").count(),
                2,
                "{open}: {words:?}"
            );
        }
    }
}
