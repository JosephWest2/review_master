use super::*;

/// An update replaces the program under an agent that runs `rvw mcp`.
#[test]
fn mcp_starts_the_daemon_from_a_replaced_program() {
    let h = Home::repo();
    let program = h.bin.path().join("rvw");
    let mut mcp = Mcp::new(&h);
    // An answer shows that the process runs before its file goes.
    mcp.send("tools/call", json!({"name":"unknown"}));
    mcp.output.read_line(&mut String::new()).unwrap();
    fs::remove_file(&program).unwrap();
    let list = json!({"name":"list_reviews","arguments":{"all_repositories":true}});
    for (method, params) in [("tools/list", json!({})), ("tools/call", list.clone())] {
        mcp.send(method, params);
        let mut line = String::new();
        mcp.output.read_line(&mut line).unwrap();
        let path = program.strip_prefix(program.ancestors().nth(2).unwrap());
        let path = path.unwrap().display().to_string();
        assert!(line.contains("no longer at") && line.contains(&path), "{line}");
    }
    fs::copy(env!("CARGO_BIN_EXE_rvw"), &program).unwrap();
    mcp.send("tools/call", list);
    let result = mcp.receive();
    assert_eq!(result["isError"], false, "{result}");
}
