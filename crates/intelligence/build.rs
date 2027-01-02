//! Packs the syntax definitions of `definitions.tsv` for `src/fallback.rs`. The
//! rest of the collection is not shipped: grammars cover it, its file names
//! are ambiguous, or its licence does not allow it.
use std::{collections::HashMap, env, fs, path::Path};
use syntect::{
    dumps::dump_to_uncompressed_file,
    parsing::{SyntaxSetBuilder, syntax_definition::Context},
};

fn main() {
    println!("cargo::rerun-if-changed=definitions.tsv");
    let list = fs::read_to_string("definitions.tsv").unwrap();
    let mut kept: Vec<_> = list
        .lines()
        .map(|line| line.split('\t').next().unwrap())
        .collect();
    let mut set = SyntaxSetBuilder::new();
    for definition in two_face::syntax::extra_newlines().into_builder().syntaxes() {
        let mut definition = definition.clone();
        definition.file_extensions.clear();
        definition.first_line_match = None;
        if let Some(i) = kept.iter().position(|name| *name == definition.name) {
            kept.swap_remove(i);
        } else {
            // Definitions refer to each other's contexts by position. An empty
            // context in each place shows what it would colour as plain text.
            let empty = (0..definition.contexts.len())
                .map(|i| (format!("{i:04}"), Context::new(false)))
                .collect::<HashMap<_, _>>();
            definition.name.clear();
            definition.variables.clear();
            definition.contexts = empty;
        }
        set.add(definition);
    }
    assert!(kept.is_empty(), "Not in the collection: {kept:?}");
    let out = Path::new(&env::var_os("OUT_DIR").unwrap()).join("definitions.bin");
    dump_to_uncompressed_file(&set.build(), out).unwrap();
}
