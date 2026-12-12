//! A closed vocabulary of inert document events. Never send raw HTML,
//! image sources or attributes for the browser to interpret.
use super::*;
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use rvw_intelligence::Grammar;
use serde_json::json;
use std::time::{Duration, Instant};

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
        _ => return None,
    })
}

pub(super) fn render(text: &str) -> Result<Vec<u8>> {
    if text.len() > 1 << 20 {
        return Err(invalid("Markdown exceeds 1 MiB"));
    }
    let breaks = text.match_indices('\n').map(|(i, _)| i).collect::<Vec<_>>();
    let line = |i| 1 + breaks.partition_point(|&b| b < i);
    let opts = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let mut events = Vec::<Value>::new();
    let mut fence = None;
    let mut code = String::new();
    let mut highlight_bytes = 64 * 1024;
    let deadline = Instant::now() + Duration::from_millis(500);
    let mut remaining = 2 << 20;
    for (event, span) in Parser::new_ext(text, opts).into_offset_iter() {
        let mut data = match event {
            Event::Start(tag) => {
                let Some(name) = name(tag.to_end()) else {
                    continue;
                };
                let mut data = json!({"kind":"start","tag":name});
                match tag {
                    Tag::CodeBlock(CodeBlockKind::Fenced(info)) => {
                        if let Some(g) = info.split_whitespace().next().and_then(Grammar::named) {
                            data["language"] = json!(g);
                            fence = Some((events.len(), g));
                        }
                    }
                    Tag::List(Some(n)) => data["start"] = json!(n),
                    Tag::Link { dest_url, .. } => {
                        // Reference links can repeat a long destination many times.
                        if dest_url.len() > remaining {
                            return Err(invalid("Markdown links are too large"));
                        }
                        remaining -= dest_url.len();
                        if dest_url.starts_with("https://")
                            || dest_url.starts_with("http://")
                            || (!dest_url.contains(':') && !dest_url.starts_with("//"))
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
                json!({"kind":"end","tag":name})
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
            Event::Rule => json!({"kind":"rule"}),
            Event::TaskListMarker(checked) => json!({"kind":"task","checked":checked}),
            _ => continue,
        };
        if events.len() >= 32768 {
            return Err(invalid("Too many Markdown elements"));
        }
        data["lines"] = json!([
            line(span.start),
            line(span.end.saturating_sub(1).max(span.start))
        ]);
        events.push(data);
    }
    #[derive(Serialize)]
    struct Document {
        events: Vec<Value>,
    }
    json(Document { events })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fences_use_source_classes_and_retain_newlines() {
        let doc: Value =
            serde_json::from_slice(&render("```rust\nfn pear() {}\n```").unwrap()).unwrap();
        assert_eq!(doc["events"][0]["tokens"][0][0], json!([1, 2, "keyword"]));
        assert_eq!(doc["events"][1]["text"], "fn pear() {}\n");
    }

    #[test]
    fn renders_structure_without_active_content() {
        let text = "# Title\n\n<script>hide()</script>\n\n- [x] **done**\n\n![pear](https://bad.test/image) <img src=a> [read](https://example.com/) [x](javascript:run)\n\n|key|value|\n|---|---|\n|a|b|\n";
        let result = String::from_utf8(render(text).unwrap()).unwrap();
        for bad in ["<script", "hide()", "bad.test", "<img", "javascript:"] {
            assert!(!result.contains(bad));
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
