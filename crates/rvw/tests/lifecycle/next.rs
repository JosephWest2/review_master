use super::*;

impl Home {
    fn unnamed(&self, args: &[&str]) -> Value {
        let out = self
            .agent()
            .env_remove("RVW_SESSION")
            .args(args)
            .output()
            .unwrap();
        parse(&success(out))
    }
    /// Sixty changed lines and three notes of the given length.
    fn long_change(&self, words: usize) -> Value {
        self.change(&"old\n".repeat(30));
        self.change(&"new\n".repeat(30));
        let note = "word ".repeat(words);
        let items: Vec<_> = (0..3)
            .map(|n| json!({"id":n.to_string(),"path":"f","lines":[[n * 10 + 1, n * 10 + 10]],"note":note}))
            .collect();
        json!({"repo":self.root.path().join("repo"),"head":"HEAD","base":"HEAD~1","mode":"blocking","items":items})
    }
}

/// The call that a text gives for this command or tool.
fn given<'a>(reply: &'a Value, start: &str) -> &'a str {
    reply["next"]
        .as_str()
        .unwrap()
        .split('`')
        .find(|call| call.starts_with(start))
        .unwrap_or_else(|| panic!("no {start} in {reply}"))
}

/// Both interfaces say the same, each with its own calls.
pub(super) fn same_but_for_calls(mcp: &mut Value, cli: &mut Value, id: &Value) {
    let text = |reply: &mut Value| reply.as_object_mut().unwrap().remove("next");
    match (text(mcp), text(cli)) {
        (Some(mcp), Some(cli)) => {
            let wait = format!("rvw wait {}", id.as_str().unwrap());
            assert!(mcp.as_str().unwrap().contains("wait_for_feedback"));
            assert!(cli.as_str().unwrap().contains(&wait));
        }
        (mcp, cli) => assert_eq!(mcp, cli),
    }
    assert_eq!(mcp, cli);
}

#[test]
fn an_unnamed_submission_says_how_to_improve_notes_and_wait() {
    let h = Home::repo();
    let file = h.root.path().join("review.json");
    let path = file.to_str().unwrap();
    let mut submission = h.long_change(10);
    submission["key"] = json!("change");
    fs::write(&file, submission.to_string()).unwrap();
    let submit = ["submit", "--input", path];
    let receipt = h.unnamed(&submit);
    assert_eq!(h.unnamed(&submit), receipt);
    let session = receipt["session"].as_str().unwrap();
    let id = receipt["review_id"].as_str().unwrap();

    // Two notes stay short, and the suggestion still appears only once.
    submission["items"][0]["note"] = json!("Longer");
    submission["key"] = json!("notes");
    fs::write(&file, submission.to_string()).unwrap();
    let amend = given(&receipt, "rvw amend").replace("FILE", path);
    let amended = h.unnamed(&amend.split(' ').skip(1).collect::<Vec<_>>());
    assert_eq!(amended["session"], session);
    assert!(!amended["next"].as_str().unwrap().contains("rvw amend"));

    let wait: Vec<_> = given(&amended, "rvw wait").split(' ').skip(1).collect();
    assert_eq!(wait[2], format!("--session={session}"));
    h.owner(
        "comment",
        json!({"review_id":id,"revision":1,"body":"Why?"}),
    );
    // The amendment was the same session's own, so only the question arrives.
    let feedback = h.unnamed(&wait);
    assert_eq!(feedback["events"].as_array().unwrap().len(), 1);
    let status = h.unnamed(&["status", id]);
    let next = status["next"].as_str().unwrap();
    assert!(next.contains("Open discussions: 1."));
    assert_eq!(given(&status, "rvw wait"), given(&amended, "rvw wait"));
    let thread = feedback["events"][0]["thread"]["id"].as_str().unwrap();
    let reply = given(&status, "rvw reply")
        .replace("THREAD_ID", thread)
        .replace("TEXT", "Because");
    h.unnamed(&reply.split(' ').skip(1).collect::<Vec<_>>());

    h.rvw(&["decide", id, "--revision", "1", "--option", "approve"]);
    assert!(h.rvw(&["status", id]).get("next").is_none());
}

#[test]
fn replies_give_the_calls_of_the_interface_and_follow_the_settings() {
    let h = Home::repo();
    let submission = h.long_change(30);
    let repo = submission["repo"].as_str().unwrap();
    let mut mcp = Agent {
        home: &h,
        mcp: Some(Mcp::spawn({
            let mut command = h.agent();
            command.env_remove("RVW_SESSION");
            command
        })),
        pending: None,
    };
    let mut named = submission.clone();
    named["caller"] = json!("lead");
    let receipt = mcp.call("submit_review", named);
    let wait = given(&receipt, "wait_for_feedback ");
    assert_eq!(
        parse(wait.split_once(' ').unwrap().1),
        json!({"reviews":[receipt["review_id"]],"caller":"lead"})
    );
    given(&receipt, "amend_review ");
    given(&receipt, "get_review ");

    // Thirty words are plenty for someone who asks for 100 in this repository.
    h.rvw(&[
        "config",
        "set",
        "--repo",
        repo,
        "review.suggested_note_words=100",
    ]);
    let quiet = mcp.call("submit_review", submission.clone());
    assert!(!quiet["next"].as_str().unwrap().contains("amend_review"));
    let mut free = submission;
    free["mode"] = json!("non_blocking");
    assert!(mcp.call("submit_review", free).get("next").is_none());
}

#[test]
fn json_in_place_of_a_file_name_is_explained() {
    let h = Home::repo();
    let out = h
        .agent()
        .args(["submit", "--input", r#"{"head":"HEAD"}"#])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    let message = String::from_utf8(out.stderr).unwrap();
    assert!(
        message.contains("--input takes a file name, or -"),
        "{message}"
    );
}
