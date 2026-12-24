//! Measure the first and four subsequent passes over a 5,000-line consumer.
//! Run each shape in its own release process with --ignored --nocapture.
use rvw_intelligence::{
    Grammar,
    navigation::{Answer, Index},
};
use std::time::{Duration, Instant};

fn measure(modules: usize, keys: usize, hops: usize, methods: bool) {
    let mut index = Index::default();
    let mut add = |path: String, source: &str| {
        let symbols = Grammar::Javascript
            .symbols(source, Instant::now() + Duration::from_secs(5))
            .unwrap();
        index.insert(path, symbols.into(), false);
    };
    let mut app = String::new();
    for m in 0..modules {
        let mut leaf = String::new();
        if !methods {
            for k in 0..keys {
                leaf.push_str(&format!("function a{k}() {{}}\n"));
            }
        }
        leaf.push_str("module.exports = {\n");
        for k in 0..keys {
            let body = if methods { "() {}" } else { "" };
            leaf.push_str(&format!("a{k}{body},\n"));
        }
        leaf.push('}');
        add(format!("m{m}-{hops}.js"), &leaf);
        for h in 0..hops {
            add(
                format!("m{m}-{h}.js"),
                &format!("module.exports = require('./m{m}-{}')", h + 1),
            );
        }
        app.push_str(&format!("const m{m} = require('./m{m}-0');\n"));
    }
    for i in 0..5000 - modules {
        app.push_str(&format!("m{}.a{}();\n", i % modules, i / modules % keys));
    }
    add("app.js".into(), &app);
    assert_eq!(index.identifiers("app.js", 0).count(), 10_000);
    for _ in 0..5 {
        let start = Instant::now();
        let jumps = index
            .links("app.js")
            .filter(|l| matches!(l.answer, Answer::Jump { .. }))
            .count();
        println!("{} {jumps}", start.elapsed().as_micros());
    }
}

#[test]
#[ignore = "release timing"]
fn keys_28() {
    measure(1, 2000, 28, false);
}

#[test]
#[ignore = "release timing"]
fn methods_28() {
    measure(1, 5000, 28, true);
}

#[test]
#[ignore = "release timing"]
fn modules_20() {
    measure(20, 500, 20, true);
}
