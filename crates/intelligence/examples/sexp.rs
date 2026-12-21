fn main() {
    let path = std::env::args().nth(1).unwrap();
    let (from, to): (usize, usize) = (
        std::env::args().nth(2).unwrap().parse().unwrap(),
        std::env::args().nth(3).unwrap().parse().unwrap(),
    );
    let src = std::fs::read_to_string(&path).unwrap();
    let mut p = tree_sitter::Parser::new();
    if std::env::var("CPP").is_ok() {
        p.set_language(&tree_sitter_cpp::LANGUAGE.into()).unwrap();
    } else {
        p.set_language(&tree_sitter_c::LANGUAGE.into()).unwrap();
    }
    let t = p.parse(&src, None).unwrap();
    let mut c = t.walk();
    fn walk(c: &mut tree_sitter::TreeCursor, depth: usize, from: usize, to: usize) {
        let n = c.node();
        let (a, b) = (n.start_position().row + 1, n.end_position().row + 1);
        if b >= from && a <= to {
            if a >= from || n.child_count() == 0 {
                println!(
                    "{}{} {}{} {}-{}",
                    "  ".repeat(depth),
                    c.field_name().map(|f| format!("{f}: ")).unwrap_or_default(),
                    n.kind(),
                    if n.is_missing() { " MISSING" } else { "" },
                    a,
                    b
                );
            }
            if c.goto_first_child() {
                loop {
                    walk(c, depth + 1, from, to);
                    if !c.goto_next_sibling() {
                        break;
                    }
                }
                c.goto_parent();
            }
        }
    }
    walk(&mut c, 0, from, to);
}
