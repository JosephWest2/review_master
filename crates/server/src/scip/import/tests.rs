use super::*;

#[test]
fn import_limits_account_for_symbol_strings_even_from_the_snapshot() -> Result<()> {
    let mut strings = Strings((384 << 20) - 1);
    strings.charge(1)?;
    assert!(strings.charge(1).is_err());

    let mut import = Import {
        modules: HashMap::new(),
        macros: Default::default(),
        built: false,
        misplaced: Vec::new(),
        unread: Vec::new(),
        withheld: Default::default(),
        reported: Default::default(),
        python: false,
        typescript: false,
        clang: false,
        java: false,
        dotnet: false,
        conditional: Default::default(),
        miscounted: Default::default(),
        differing: Default::default(),
        encoding: 0,
        globals: Default::default(),
        locals: Default::default(),
        symbols: Vec::new(),
        strings: Strings::default(),
        limit: &Limit {
            key: "index.max_symbols",
            value: 10,
            ceiling: 10,
            reached: Default::default(),
        },
    };
    import.intern("abc".into())?;
    assert_eq!(import.strings.0, 3);
    let info = wire::Symbol {
        symbol: "abc".into(),
        display_name: "abc".into(),
        signature: Some(wire::Signature {
            text: "fn abc".into(),
        }),
        documentation: vec!["0123456789".into()],
    };
    import.describe(info, false)?;
    assert_eq!(import.strings.0, 3 + 3 + 6 + 10);
    let conn = Connection::open_in_memory()?;
    conn.execute_batch("CREATE TABLE files(id,path);
        CREATE TABLE excerpts(file,line,preview);
        CREATE TABLE unnamed(name,file);
        CREATE TABLE names(file,line,col,name);
        CREATE TABLE sites(file,line,col,last,sym,def,word,note,PRIMARY KEY(file,line,col,last,sym))")?;
    let d = super::super::tests::doc(
        "a",
        vec![super::super::tests::record("local 0", true, &[0, 0, 3])],
    );
    import.document(&conn, 0, d, "abc = 1")?;
    assert_eq!(
        import.strings.0,
        22 + import.locals.keys().next().unwrap().capacity() + 3 + 7
    );
    Ok(())
}
