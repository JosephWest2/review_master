//! A closed vocabulary of inert document events. Never send raw HTML,
//! image sources or attributes for the browser to interpret.
use super::*;
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use rvw_intelligence::Grammar;
use serde_json::json;
use std::{collections::HashMap, time::Instant};

fn name(tag: TagEnd) -> Option<&'static str> {
    use TagEnd::*;
    Some(match tag {
        Paragraph => "paragraph",
        Heading(level) => ["h1", "h2", "h3", "h4", "h5", "h6"][level as usize - 1],
        BlockQuote(_) => "quote",
        CodeBlock => "code_block",
        List(_) => "list",
        Item => "item",
        Table => "table",
        TableHead => "header",
        TableRow => "row",
        TableCell => "cell",
        Emphasis => "emphasis",
        Strong => "strong",
        Strikethrough => "strike",
        Link => "link",
        FootnoteDefinition => "item",
        _ => return None,
    })
}

pub(super) fn render(text: &str) -> Result<Vec<u8>> {
    #[derive(Serialize)]
    struct Document {
        events: Vec<Value>,
        /// Lines with text that a person would read and the page lacks.
        hidden: Vec<[usize; 2]>,
        /// Lines with nothing on the page, and the blank ones around them.
        empty: Vec<[usize; 2]>,
    }
    let (events, [hidden, empty]) = parse(text, HIGHLIGHT)?;
    json(Document {
        events,
        hidden,
        empty,
    })
}

pub(super) fn check_size(bytes: u64) -> Result<()> {
    if bytes > 1 << 20 {
        return Err(invalid("Markdown exceeds 1 MiB"));
    }
    Ok(())
}

const HIGHLIGHT: usize = 64 * 1024;

pub(super) fn events(text: &str) -> Result<Vec<Value>> {
    Ok(parse(text, HIGHLIGHT)?.0)
}

/// Source bytes of notes parsed with their list. The document of a formatted
/// note is about ten times its source.
const NOTES: usize = 32 * 1024;

/// Give reading list notes their documents, so that a window paints them from
/// the list it already holds. Colours for fenced code need a syntax parse on
/// every read of the list, and long notes would swell it. The window asks for
/// those by themselves, and shows a note's source until then.
pub(crate) fn note_events(items: &mut Value) {
    let mut remaining = NOTES;
    for item in items.as_array_mut().into_iter().flatten() {
        let Some(note) = item["note"].as_str().filter(|note| note.len() <= remaining) else {
            continue;
        };
        remaining -= note.len();
        if let Ok((events, _)) = parse(note, 0) {
            item["note_events"] = Value::Array(events);
        }
    }
}

/// The YAML between two `---` at the start of a document. Text between two rules
/// has other lines too, such as a sentence.
fn front_matter(text: &str) -> Option<std::ops::Range<usize>> {
    let body = text.strip_prefix("---\n")?;
    let (key, _) = body.split_once(':')?;
    let named = |c: char| c.is_alphanumeric() || "_-".contains(c);
    if key.is_empty() || !key.chars().all(named) {
        return None;
    }
    let ended = body
        .find("\n---\n")
        .or_else(|| Some(body.strip_suffix("\n---")?.len()))?;
    // Only a line that cannot be YAML makes it text. A comment looks like a heading,
    // and a quoted text can end at the start of a line.
    let yaml = body[..ended].lines().all(|line| {
        line.trim_end().is_empty()
            || line.starts_with([' ', '\t', '#', '-', ']', '}', '\'', '"'])
            || line.contains(':')
    });
    yaml.then_some(4..4 + ended)
}

fn parse(text: &str, mut highlight_bytes: usize) -> Result<(Vec<Value>, [Vec<[usize; 2]>; 2])> {
    check_size(text.len() as u64)?;
    // Give the parser and the line map the same CommonMark line endings.
    // Only the rendered document uses this copy.
    let normalized;
    let text = if text.contains('\r') {
        normalized = text.replace("\r\n", "\n").replace('\r', "\n");
        normalized.as_str()
    } else {
        text
    };
    let breaks = text.match_indices('\n').map(|(i, _)| i).collect::<Vec<_>>();
    let line = |i| 1 + breaks.partition_point(|&b| b < i);
    let opts = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_GFM;
    let mut events = Vec::<Value>::new();
    // The parser would also take a rule in the middle of the text for one.
    let start = front_matter(text).map_or(0, |body| {
        let lines = [1, line(body.end) + 1];
        events.extend([
            json!({"kind":"start","tag":"front_matter","lines":lines}),
            json!({"kind":"text","text":&text[body.clone()],"lines":lines}),
            json!({"kind":"end","tag":"front_matter","lines":lines}),
        ]);
        (body.end + 5).min(text.len())
    });
    let mut footnotes = false;
    let mut fence = None;
    let mut code = String::new();
    let deadline = Instant::now() + HIGHLIGHT_TIME;
    let mut remaining = 2 << 20;
    let lines_of = |span: &std::ops::Range<usize>| {
        [
            line(start + span.start),
            line(start + span.end.saturating_sub(1).max(span.start)),
        ]
    };
    let parser = Parser::new_ext(&text[start..], opts);
    // What the page leaves out, and the lines that have something on it all the same.
    let mut dropped = parser
        .reference_definitions()
        .iter()
        .map(|(_, definition)| lines_of(&definition.span))
        .collect::<Vec<_>>();
    let mut shown = vec![false; breaks.len() + 2];
    let mut hidden = Vec::new();
    let mut markup = Markup::Text;
    for (event, span) in parser.into_offset_iter() {
        let at = lines_of(&span);
        match &event {
            Event::Start(Tag::HtmlBlock) => markup = Markup::Text,
            Event::Html(html) if markup.has_text(html) => {
                dropped.push(at);
                hidden.push(at);
            }
            Event::InlineHtml(html) if is_break(html) => {}
            Event::Html(_) | Event::InlineHtml(_) | Event::Start(Tag::Image { .. }) => {
                dropped.push(at);
            }
            Event::Text(t) if t.trim().is_empty() => {}
            Event::Text(_)
            | Event::Code(_)
            | Event::FootnoteReference(_)
            | Event::TaskListMarker(_) => shown[at[0]..=at[1]].fill(true),
            _ => {}
        }
        let lines = json!(at);
        // GitHub's notes, such as `> [!NOTE]`, begin with their name.
        let mut heading = None;
        let mut data = match event {
            Event::Start(tag) => {
                let Some(name) = name(tag.to_end()) else {
                    continue;
                };
                let mut data = json!({"kind":"start","tag":name});
                match tag {
                    Tag::FootnoteDefinition(label) => {
                        footnotes = true;
                        data["note"] = json!(label.to_lowercase());
                    }
                    Tag::CodeBlock(CodeBlockKind::Fenced(info)) => {
                        let language = info.split_whitespace().next().unwrap_or_default();
                        if language.eq_ignore_ascii_case("mermaid") {
                            // The client draws the diagram. Keep the ordinary text events
                            // even on success so the source is always available.
                            data["language"] = json!("mermaid");
                        } else if let Some(g) = Grammar::named(language) {
                            data["language"] = json!(g);
                            fence = Some((events.len(), g));
                        }
                    }
                    Tag::BlockQuote(kind) => heading = kind.map(|kind| format!("{kind:?}")),
                    Tag::List(Some(n)) => data["start"] = json!(n),
                    Tag::Link { dest_url, .. } => {
                        // Reference links can repeat a long destination many times.
                        if dest_url.len() > remaining {
                            return Err(invalid("Markdown links are too large"));
                        }
                        remaining -= dest_url.len();
                        if dest_url.starts_with("https://")
                            || dest_url.starts_with("http://")
                            || is_relative(&dest_url)
                        {
                            data["destination"] = json!(dest_url.as_ref());
                        }
                    }
                    _ => {}
                }
                data
            }
            Event::End(tag) => {
                if tag == TagEnd::CodeBlock
                    && let Some((i, g)) = fence.take()
                {
                    // A fence can span multiple text events in lists and quotes.
                    if code.len() <= highlight_bytes && Instant::now() < deadline {
                        highlight_bytes -= code.len();
                        if let Ok(styles) = g.highlight(&code, deadline) {
                            events[i]["tokens"] = json!(
                                code.lines()
                                    .enumerate()
                                    .map(|(i, s)| styles.tokens(i + 1, s))
                                    .collect::<Vec<_>>()
                            );
                        }
                    }
                    code.clear();
                }
                let Some(name) = name(tag) else { continue };
                let mut data = json!({"kind":"end","tag":name});
                if tag == TagEnd::FootnoteDefinition {
                    data["note"] = json!(true);
                }
                data
            }
            Event::Text(t) => {
                if fence.is_some() {
                    code.push_str(&t);
                }
                json!({"kind":"text","text":t.as_ref()})
            }
            Event::Code(t) => json!({"kind":"code","text":t.as_ref()}),
            Event::SoftBreak => json!({"kind":"soft_break"}),
            Event::HardBreak => json!({"kind":"break"}),
            Event::InlineHtml(html) if is_break(&html) => json!({"kind":"break"}),
            Event::FootnoteReference(label) => {
                json!({"kind":"footnote","text":label.to_lowercase()})
            }
            Event::Rule => json!({"kind":"rule"}),
            Event::TaskListMarker(checked) => json!({"kind":"task","checked":checked}),
            _ => continue,
        };
        if events.len() >= 32768 {
            return Err(invalid("Too many Markdown elements"));
        }
        data["lines"] = lines.clone();
        events.push(data);
        if let Some(text) = heading {
            events.extend([
                json!({"kind":"start","tag":"strong","lines":lines}),
                json!({"kind":"text","text":text,"lines":lines}),
                json!({"kind":"end","tag":"strong","lines":lines}),
            ]);
        }
    }
    if footnotes {
        events = number_notes(events, breaks.len() + 1);
    }
    let blank = text
        .split('\n')
        .enumerate()
        .filter(|(_, text)| text.trim().is_empty())
        .map(|(i, _)| [i + 1, i + 1]);
    let mut lacks = vec![false; shown.len()];
    for &[first, last] in &dropped {
        for line in first..=last {
            lacks[line] = !shown[line];
        }
    }
    let mut empty = runs(dropped.into_iter().chain(blank), &shown);
    // Blank lines alone are not lines that the page lacks.
    empty.retain(|&[first, last]| lacks[first..=last].contains(&true));
    Ok((events, [runs(hidden, &shown), empty]))
}

/// The lines that are not shown, with those next to each other as one.
fn runs(lines: impl IntoIterator<Item = [usize; 2]>, shown: &[bool]) -> Vec<[usize; 2]> {
    let mut lines = lines.into_iter().collect::<Vec<_>>();
    lines.sort_unstable();
    let mut runs = Vec::<[usize; 2]>::new();
    for line in lines.into_iter().flat_map(|[first, last]| first..=last) {
        match runs.last_mut() {
            _ if shown[line] => {}
            Some([_, last]) if line <= *last => {}
            Some([_, last]) if line == *last + 1 => *last = line,
            _ => runs.push([line, line]),
        }
    }
    runs
}

/// Where a line of HTML starts: a tag, a value in it and a comment can go on over lines.
enum Markup {
    Text,
    Tag(Option<char>),
    Comment,
}

impl Markup {
    /// Whether there is text between the tags and comments.
    fn has_text(&mut self, html: &str) -> bool {
        let mut text = false;
        let mut rest = html;
        while let Some(c) = rest.chars().next() {
            let mut next = c.len_utf8();
            match self {
                Self::Text if rest.starts_with("<!--") => {
                    *self = Self::Comment;
                    next = 4;
                }
                Self::Text
                    if c == '<'
                        && rest[1..].starts_with(|c: char| {
                            c.is_ascii_alphabetic() || "/!?".contains(c)
                        }) =>
                {
                    *self = Self::Tag(None);
                }
                Self::Text if rest.starts_with("&nbsp;") => next = 6,
                Self::Text => text |= !c.is_whitespace(),
                Self::Tag(None) if c == '>' => *self = Self::Text,
                Self::Tag(quote @ None) if c == '"' || c == '\'' => *quote = Some(c),
                Self::Tag(quote) if *quote == Some(c) => *quote = None,
                Self::Tag(_) => {}
                Self::Comment if rest.starts_with("-->") => {
                    *self = Self::Text;
                    next = 3;
                }
                Self::Comment => {}
            }
            rest = &rest[next..];
        }
        text
    }
}

/// A path, a heading or both: a colon before them would name a scheme.
fn is_relative(link: &str) -> bool {
    let scheme = link.split(['/', '?', '#']).next().unwrap_or_default();
    !scheme.contains(':') && !link.starts_with("//")
}

/// `<br>`, which tables need for a second line in a cell.
fn is_break(html: &str) -> bool {
    let name = html.trim_start_matches('<').trim_end_matches('>');
    name.trim_end_matches('/').trim().eq_ignore_ascii_case("br")
}

/// Put the footnotes at the end, numbered in the order of the text. One that the text
/// does not name comes last.
fn number_notes(events: Vec<Value>, last: usize) -> Vec<Value> {
    // The number of each name, and the names in that order.
    let mut numbers = HashMap::<String, usize>::new();
    let mut order = Vec::<String>::new();
    let mut number = |name: &str, order: &mut Vec<String>| {
        *numbers.entry(name.into()).or_insert_with(|| {
            order.push(name.into());
            order.len()
        })
    };
    let name_all = |events: &mut [Value], number: &mut dyn FnMut(&str) -> usize| {
        for event in events.iter_mut().filter(|e| e["kind"] == "footnote") {
            event["text"] = json!(number(event["text"].as_str().unwrap_or_default()).to_string());
        }
    };
    let mut text = Vec::new();
    let mut bodies = HashMap::new();
    let mut names = Vec::new();
    // One can be inside another.
    let mut open = Vec::<(String, Vec<Value>)>::new();
    for mut event in events {
        let note = event.as_object_mut().and_then(|e| e.remove("note"));
        if let Some(Value::String(name)) = &note {
            names.push(name.clone());
            open.push((name.clone(), vec![]));
        }
        open.last_mut()
            .map_or(&mut text, |(_, body)| body)
            .push(event);
        if note == Some(json!(true))
            && let Some((name, body)) = open.pop()
        {
            bodies.entry(name).or_insert(body);
        }
    }
    name_all(&mut text, &mut |name| number(name, &mut order));
    let lines = json!([last, last]);
    text.push(json!({"kind":"start","tag":"footnotes","lines":lines}));
    let mut names = names.iter();
    let mut at = 0;
    loop {
        if at == order.len() {
            let Some(name) = names.next() else { break };
            number(name, &mut order);
            continue;
        }
        at += 1;
        if let Some(mut body) = bodies.remove(&order[at - 1]) {
            name_all(&mut body, &mut |name| number(name, &mut order));
            body[0]["footnote"] = json!(at);
            text.extend(body);
        }
    }
    text.push(json!({"kind":"end","tag":"footnotes","lines":lines}));
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn events(source: &str) -> Vec<Value> {
        let mut doc: Value = serde_json::from_slice(&render(source).unwrap()).unwrap();
        serde_json::from_value(doc["events"].take()).unwrap()
    }

    #[test]
    fn markdown_line_endings_preserve_code_and_source_lines() {
        let lf = "~~~python\ndef x():\n    pass\n~~~\n# One\n## Two\n";
        for source in [
            lf.to_owned(),
            lf.replace('\n', "\r\n"),
            lf.replace('\n', "\r"),
            "~~~python\rdef x():\r\n    pass\n~~~\r# One\r\n## Two".into(),
        ] {
            let doc = events(&source);
            assert_eq!(doc[0]["lines"], json!([1, 4]), "{source:?}");
            assert_eq!(doc[0]["tokens"][0][0], json!([1, 3, "keyword"]));
            assert_eq!(doc[0]["tokens"][1][0], json!([5, 8, "keyword"]));
            let code: String = doc
                .iter()
                .take_while(|e| e["kind"] != "end")
                .filter_map(|e| e["text"].as_str())
                .collect();
            assert_eq!(code, "def x():\n    pass\n");
            let blocks: Vec<_> = doc
                .iter()
                .filter(|e| e["kind"] == "start")
                .map(|e| e["lines"].clone())
                .collect();
            assert_eq!(blocks, [json!([1, 4]), json!([5, 5]), json!([6, 6])]);
        }
    }

    #[test]
    fn lines_without_a_place_on_the_page_are_named() {
        for (source, hidden, empty) in [
            (
                "# One\n\n- two\n\n| a |\n|---|\n| b |\n",
                json!([]),
                json!([]),
            ),
            (
                "One\n\n<!-- two\n\nthree -->\n\nFour\n",
                json!([]),
                json!([[2, 6]]),
            ),
            (
                "<details>\n<summary>One</summary>\n\nTwo\n\n</details>",
                json!([[2, 2]]),
                json!([[1, 3], [5, 6]]),
            ),
            // The page has the link itself.
            (
                "One [two].\n\n[two]: https://example.com",
                json!([]),
                json!([[2, 3]]),
            ),
            // Its text is on the page without the tags.
            (
                "Press <kbd>x</kbd><br>\n<img src=a>\nnow",
                json!([]),
                json!([[2, 2]]),
            ),
            ("![](a.png)\n\n![Pears](b.png)", json!([]), json!([[1, 2]])),
            // A tag and a comment can go on over lines.
            (
                "<p\n  title=\"a > b\"\n>\n<!-- One\ntwo --> three\n&nbsp;\n4 < 5</p>",
                json!([[5, 5], [7, 7]]),
                json!([[1, 7]]),
            ),
            // An example of HTML is text.
            ("```html\n<p>One\n```", json!([]), json!([])),
            ("---\na: b\n---\n<p>One", json!([[4, 4]]), json!([[4, 4]])),
        ] {
            let doc: Value = serde_json::from_slice(&render(source).unwrap()).unwrap();
            assert_eq!(doc["hidden"], hidden, "{source}");
            assert_eq!(doc["empty"], empty, "{source}");
        }
    }

    #[test]
    fn notes_carry_their_structure_within_a_budget() {
        let mut items = json!([
            {"note":"Read **this**.\n\n```rust\nfn pear() {}\n```"},
            {"note":"x".repeat(NOTES)},
            {"note":"Next"},
        ]);
        note_events(&mut items);
        let first = items[0]["note_events"].as_array().unwrap();
        assert!(first.iter().any(|e| e["tag"] == "strong"));
        let fence = first.iter().find(|e| e["language"] == "rust").unwrap();
        assert!(fence.get("tokens").is_none());
        assert!(items[1].get("note_events").is_none());
        assert_eq!(items[2]["note_events"][1]["text"], "Next");
    }

    #[tokio::test]
    async fn text_and_drafts_do_not_wait_for_files() {
        let dir = tempfile::tempdir().unwrap();
        let api = Api::open(dir.path(), 0, "a".repeat(64)).await.unwrap();
        let shot = api.explore(json!({"repo":dir.path()})).await.unwrap();
        let _files = api.viewer.capacity.acquire_many(2).await.unwrap();
        let text = api.viewer_request("markdown", json!({"text":"Hi"}));
        let reply = tokio::time::timeout(Duration::from_secs(5), text).await;
        assert!(reply.expect("text waits for a file").is_ok());
        let ask = json!({"exploration_id":shot["exploration_id"],"drafts":[]});
        let reply = tokio::time::timeout(Duration::from_secs(5), api.place_drafts(ask)).await;
        assert!(reply.expect("drafts wait for a file").is_ok());
    }

    #[test]
    fn mermaid_preserves_fence_source_and_lines_without_highlighting() {
        let doc = events(
            "> ~~~MerMaid title\r\n> graph LR\r\n> A --> B\r\n> ~~~\r\n\r\n```mermaid-example\nhello\n```",
        );
        let blocks: Vec<_> = doc
            .iter()
            .filter(|e| e["kind"] == "start" && e["tag"] == "code_block")
            .collect();
        assert_eq!(blocks[0]["language"], "mermaid");
        assert_eq!(blocks[0]["lines"], json!([1, 4]));
        assert!(blocks[0].get("tokens").is_none());
        assert!(blocks[1].get("language").is_none());
        let source: String = doc
            .iter()
            .take_while(|e| e["kind"] != "end")
            .filter_map(|e| e["text"].as_str())
            .collect();
        assert_eq!(source, "graph LR\nA --> B\n");
    }

    #[test]
    fn fence_names_are_case_insensitive_even_for_c() {
        for name in ["C", "c"] {
            let doc = events(&format!(
                "~~~{name}\nint main(void) {{ int this = 0; return this; }}\n~~~"
            ));
            assert_eq!(doc[0]["language"], "c");
            let tokens = doc[0]["tokens"][0].as_array().unwrap();
            assert!(tokens.contains(&json!([22, 25, "variable"])));
            assert!(tokens.contains(&json!([39, 42, "variable"])));
        }
        assert_eq!(Grammar::detect("source.C", ""), Some(Grammar::Cpp));
        assert_eq!(Grammar::detect("source.c", ""), Some(Grammar::C));
    }

    #[test]
    fn javascript_fences_keep_bindings_inside_the_block() {
        for name in ["js", "jsx", "ts", "tsx"] {
            let doc = events(&format!(
                "~~~{name}\nconst console = {{}}; const require = x => x;\nconsole.log(require('x'));\n~~~\n~~~{name}\nconsole.log(require('x'));\n~~~"
            ));
            let mut fences = doc.iter().filter_map(|e| e.get("tokens"));
            let local = fences.next().unwrap();
            assert_eq!(local[1][0], json!([1, 7, "variable"]));
            assert!(!local.to_string().contains("builtin"));
            let global = fences.next().unwrap();
            assert_eq!(global[0][0], json!([1, 7, "variable.builtin"]));
            assert!(
                global[0]
                    .as_array()
                    .unwrap()
                    .contains(&json!([13, 19, "function.builtin"]))
            );
        }
    }

    #[test]
    fn fences_use_source_classes_and_retain_newlines() {
        let doc: Value =
            serde_json::from_slice(&render("```rust\nfn pear() {}\n```").unwrap()).unwrap();
        assert_eq!(doc["events"][0]["tokens"][0][0], json!([1, 2, "keyword"]));
        assert_eq!(doc["events"][1]["text"], "fn pear() {}\n");
        // SQL is coloured by a lexer, through the same call.
        let doc: Value =
            serde_json::from_slice(&render("```postgresql\nSELECT 1\n```").unwrap()).unwrap();
        assert_eq!(doc["events"][0]["tokens"][0][0], json!([1, 6, "keyword"]));
        for (fence, end) in [
            ("Dockerfile\nFROM alpine", 4),
            ("terraform\nresource {}", 8),
        ] {
            let doc: Value =
                serde_json::from_slice(&render(&format!("```{fence}\n```")).unwrap()).unwrap();
            assert_eq!(doc["events"][0]["tokens"][0][0], json!([1, end, "keyword"]));
        }
    }

    #[test]
    fn front_matter_and_notes_are_blocks_with_source_lines() {
        // Each start with its line, and each text.
        let parts = |text: &str| {
            let parts = events(text).into_iter().filter_map(|e| match &e["kind"] {
                Value::String(kind) if kind == "start" => {
                    Some(format!("{} {}", e["tag"].as_str().unwrap(), e["lines"]))
                }
                _ => e["text"].as_str().map(String::from),
            });
            parts.collect::<Vec<_>>()
        };
        let body = "---\ntitle: A\ntags: [b]\n---\n# One\n\n> [!NOTE]\n> Text\n";
        let expected = [
            "front_matter [1,4]",
            "title: A\ntags: [b]",
            "h1 [5,5]",
            "One",
            "quote [7,8]",
            "strong [7,8]",
            "Note",
            "paragraph [8,8]",
            "Text",
        ];
        assert_eq!(parts(body), expected);
        assert_eq!(parts(&body.replace('\n', "\r\n")), expected);
        assert_eq!(parts("---\na: b\n---"), ["front_matter [1,3]", "a: b"]);
        // With what YAML can have: blank lines, comments, lists and text blocks.
        let full =
            "id: 1\n\n# By hand\ntags:\n- a\n-\n  b\nlist: [\n  c\n]\ntext: |\n  Words here\n";
        let block = parts(&format!("---\n{full}---\nText\n"));
        assert_eq!(block[..2], ["front_matter [1,14]", full.trim_end()]);
        // A comment at the end, and a quoted text that ends at the start of a line.
        for yaml in [
            "color: \"#10B981\"\n# hooks:\n#   - before_write",
            "note: 'Words\n  and more\n\'\n\n# id: 1\n\nlast: 2",
        ] {
            let block = parts(&format!("---\n{yaml}\n---\nText\n"));
            assert_eq!(block[1], yaml);
        }
        // Rules around text, at the start and later, stay rules.
        for text in [
            "---\nWords, then: more\n\n---\n",
            "One\n\n---\na: b\n\n---\n",
            "---\nNote: old.\n\nSome words\n\n---\n",
        ] {
            assert!(!parts(text).concat().contains("front_matter"), "{text}");
        }
    }

    #[test]
    fn footnotes_come_last_in_the_order_of_the_text() {
        let text = "One[^b] and two[^a], again[^b], [^none].\n\n[^a]: Alpha[^c]\n[^b]: Beta\n\n    More\n\n# After\n\n[^c]: Gamma\n[^unused]: Delta\n";
        let doc = events(text);
        let shown: Vec<_> = doc
            .iter()
            .filter_map(|e| match e["kind"].as_str()? {
                "footnote" => Some(format!("<{}>", e["text"].as_str()?)),
                "start" if e["footnote"].is_number() => {
                    Some(format!("{}. at {}", e["footnote"], e["lines"][0]))
                }
                "start" => (e["tag"] == "footnotes").then(|| "notes".into()),
                _ => e["text"].as_str().map(String::from),
            })
            .collect();
        assert_eq!(
            shown.join(" "),
            "One <1>  and two <2> , again <1> ,  [ ^none ] . After notes 1. at 4 Beta More 2. at 3 Alpha <3> 3. at 10 Gamma 4. at 11 Delta"
        );
        // One can be inside another.
        let nested =
            events("A[^a]\n\n[^a]: [^b]: x\n\n    [^b]: y[^b]\n\n    > [^c]: z\n\nEnd[^c]\n");
        assert_eq!(nested.last().unwrap()["tag"], "footnotes");
        let cells = events("|a<br>b|c<BR />d|\n|---|---|\n");
        assert_eq!(cells.iter().filter(|e| e["kind"] == "break").count(), 2);
    }

    #[test]
    fn renders_structure_without_active_content() {
        let text = "# Title\n\n<script>hide()</script>\n\n- [x] **done**\n\n![pear](https://bad.test/image) <img src=a> [read](https://example.com/) [x](javascript:run)\n\n|key|value|\n|---|---|\n|a|b|\n";
        let result = String::from_utf8(render(text).unwrap()).unwrap();
        for bad in ["<script", "hide()", "bad.test", "<img", "javascript:"] {
            assert!(!result.contains(bad));
        }
        for (link, leads) in [
            ("a.md#one:two", true),
            ("mailto:a@b.test", false),
            ("//bad.test/x", false),
            ("JavaScript:run", false),
        ] {
            let doc = events(&format!("[x](<{link}>)"));
            assert_eq!(doc[1].get("destination").is_some(), leads, "{link}");
        }
        for wanted in ["pear", "https://example.com/", "strong", "task", "table"] {
            assert!(result.contains(wanted));
        }
        let doc: Value = serde_json::from_str(&result).unwrap();
        assert_eq!(
            doc["events"][0],
            json!({"kind":"start","tag":"h1","lines":[1,1]})
        );
    }
}
