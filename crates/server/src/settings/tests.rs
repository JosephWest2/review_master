use super::*;
use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
};

#[test]
fn saved_policy_marks_original_project_text_even_under_a_local_override() {
    let saved = json!({
        "policy":{"require_read":true,"blocking_paths":["local"],
                  "default_options":{"blocking":"reviewed","non_blocking":"repository:seen"},
                  "other":"unrelated"},
        "rubric":{"topic":"Local advice"},"repository_rubric":{"topic":"Project advice"},
        "repository":{"branch":"refs/heads/project","commit":"abc","config":true,"other":"unrelated"},
        "original_repository":{"branch":"refs/heads/main","config":false},
        "differences":{
            "review.rubric":{"source":"user","value":{"topic":"Local advice"},"other":"unrelated",
                             "repository":{"topic":"Project advice"},"change_id":7},
            "options.default.blocking":{"source":"repository_override","value":"reviewed",
                                        "repository":"project_set","default":"approve_or_reject"},
            "options.sets.unused":{"value":"unrelated"},
            "assistant.api_key":{"value":"unrelated"}
        }
    });
    let mut rules = agent_rules(&saved);
    assert!(!rules.to_string().contains("unrelated"));
    let repository = rules["repository"].take();
    assert_eq!(repository["differences"]["review.rubric"]["change_id"], 7);
    assert_eq!(repository["rubric"], saved["repository_rubric"]);
    assert_eq!(
        repository["default_options"]["non_blocking"],
        "repository:seen"
    );
    assert_eq!(rules["rubric"], saved["rubric"]);
    assert_eq!(rules["policy"]["blocking_paths"], json!(["local"]));
    assert_eq!(rules["policy"]["default_options"]["blocking"], "reviewed");
    assert!(rules["policy"]["default_options"]["non_blocking"].is_null());
    assert!(!rules.to_string().contains("Project advice"));
    assert!(!rules.to_string().contains("project_set"));
    assert!(agent_rules(&Value::Null).is_null());
}

#[test]
fn old_snapshots_keep_the_value_when_the_source_is_ambiguous() {
    let mut saved = json!({
        "repository":{"config":true},
        "policy":{"default_options":{"blocking":"repository:approve_or_reject","non_blocking":"seen"},
                  "blocking_paths":[],"require_read":false},
        "rubric":{"guidance":"Same advice"},"repository_rubric":{"guidance":"Same advice"},
        "differences":{}
    });
    let rules = agent_rules(&saved);
    assert_eq!(
        rules["unattributed"]["options.default.non_blocking"],
        "seen"
    );
    assert!(rules["policy"]["default_options"]["non_blocking"].is_null());
    assert!(rules["repository"]["default_options"]["non_blocking"].is_null());
    assert_eq!(
        rules["repository"]["default_options"]["blocking"],
        "repository:approve_or_reject"
    );
    assert_eq!(rules["unattributed"]["review.blocking_paths"], json!([]));
    assert_eq!(rules["policy"]["require_read"], false);
    assert_eq!(rules["repository"]["rubric"], saved["rubric"]);
    assert!(rules["rubric"].is_null());

    saved["repository"]["config"] = json!(false);
    let rules = agent_rules(&saved);
    assert!(rules.get("unattributed").is_none());
    assert_eq!(rules["policy"]["default_options"]["non_blocking"], "seen");
}

#[derive(Default)]
struct MemoryVault {
    credential: Mutex<Option<(String, String)>>,
    unavailable: AtomicBool,
}
impl Vault for MemoryVault {
    fn replace<'a>(
        &'a self,
        c: Option<(&'a str, &'a str)>,
    ) -> futures_util::future::BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            if self.unavailable.load(Ordering::Relaxed) {
                return Err(invalid("Vault unavailable"));
            }
            *self.credential.lock().unwrap() = c.map(|(address, key)| (address.into(), key.into()));
            Ok(())
        })
    }
}

#[tokio::test]
async fn hand_edit_detaches_key_even_when_the_vault_is_unavailable() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Arc::new(MemoryVault::default());
    let manager = manager_with_vault(dir.path(), vault.clone()).await;
    let call = |action, input| manager.execute(action, "command_line".into(), None, input);
    call(
        Action::Change,
        json!({"changes":[
            {"key":ADDRESS,"value":"https://old.invalid"},
            {"key":SECRET,"value":"old-key"}
        ]}),
    )
    .await
    .unwrap();
    let earlier = call(
        Action::Change,
        json!({"changes":[{"key":"review.undo_ms","value":77}]}),
    )
    .await
    .unwrap();
    vault.unavailable.store(true, Ordering::Relaxed);
    // Publish one edit. Truncating the live file would expose a valid reset to the watcher.
    let config = dir.path().join("config.toml");
    let tmp = config.with_extension("tmp");
    std::fs::write(
        &tmp,
        "assistant.address='https://new.invalid'\nreview.undo_ms=77\nassistant.model='edited'",
    )
    .unwrap();
    std::fs::rename(tmp, config).unwrap();
    call(Action::Undo, json!({"id":earlier["id"]}))
        .await
        .unwrap();
    // The watcher may already have attempted cleanup by the time undo returns.
    // Wait for its failed attempt instead of racing it for the scheduled state.
    tokio::time::timeout(Duration::from_secs(5), async {
        while !matches!(manager.writer.lock().await.cleanup, Cleanup::Retry) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    call(
        Action::Change,
        json!({"changes":[{"key":"viewer.default_layout","value":"split"}]}),
    )
    .await
    .unwrap();
    let check = |manager: &Manager| {
        let snapshot = manager.snapshot();
        assert_eq!(at(&snapshot.0, "", ADDRESS), "https://new.invalid");
        assert!(at(&snapshot.0, "", SECRET).is_null());
        assert_eq!(User::read(dir.path()).unwrap().0, snapshot.0.0);
        assert_eq!(at(&snapshot.0, "", "assistant.model"), "edited");
        assert!(at(&snapshot.0, "", "review.undo_ms").is_null());
        assert_eq!(
            *vault.credential.lock().unwrap(),
            Some(("https://old.invalid".into(), "old-key".into()))
        );
    };
    check(&manager);
    let log = manager.store.settings_changes().await.unwrap();
    assert_eq!(log[2]["by"], "file");
    assert!(
        log[2]["changes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["key"] == SECRET && c["old"] == true && c["new"].is_null())
    );
    assert!(!json!(log).to_string().contains("old-key"));
    drop(manager);
    let restarted = manager_with_vault(dir.path(), vault.clone()).await;
    check(&restarted);
    restarted
        .execute(Action::Undo, "command_line".into(), None, json!({}))
        .await
        .unwrap();
    check(&restarted);
    vault.unavailable.store(false, Ordering::Relaxed);
    restarted
        .execute(
            Action::Unset,
            "command_line".into(),
            None,
            json!({"setting":SECRET}),
        )
        .await
        .unwrap();
    assert!(vault.credential.lock().unwrap().is_none());
    restarted
        .execute(
            Action::Change,
            "command_line".into(),
            None,
            json!({"changes":[{"key":SECRET,"value":"new-key"}]}),
        )
        .await
        .unwrap();
    assert_eq!(
        *vault.credential.lock().unwrap(),
        Some(("https://new.invalid".into(), "new-key".into()))
    );
    // A normal hand edit while stopped also detaches on startup. This time
    // the watcher can finish the deletion without an explicit retry.
    drop(restarted);
    std::fs::write(
        dir.path().join("config.toml"),
        "assistant.address='https://third.invalid'",
    )
    .unwrap();
    let reopened = manager_with_vault(dir.path(), vault.clone()).await;
    assert!(at(&reopened.snapshot().0, "", SECRET).is_null());
    tokio::time::timeout(Duration::from_secs(3), async {
        while vault.credential.lock().unwrap().is_some() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
}

async fn manager_with_vault(dir: &Path, vault: Arc<dyn Vault>) -> Arc<Manager> {
    let objects = Arc::new(rvw_git::DirectoryStore::new(dir.join("objects")).unwrap());
    Manager::open_with_vault(
        dir.into(),
        dir.join("reviews.sqlite"),
        Arc::new(Code::new(objects)),
        Default::default(),
        vault,
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn write_only_replacement_undo_and_address_binding() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Arc::new(MemoryVault::default());
    let manager = manager_with_vault(dir.path(), vault.clone()).await;
    let call = |action, input| manager.execute(action, "agent:test".into(), None, input);
    let key = |secret: &str| json!({"changes":[{"key":SECRET,"value":secret}]});
    let address = |name: &str| json!({"changes":[{"key":ADDRESS,"value":name}]});
    assert!(call(Action::Change, key("secret-one")).await.is_err());
    call(Action::Change, address("https://example.invalid"))
        .await
        .unwrap();
    for text in ["secret-one", "secret-two"] {
        let response = call(Action::Change, key(text)).await.unwrap();
        assert!(!response.to_string().contains(text));
        assert_eq!(
            vault.credential.lock().unwrap().clone().unwrap(),
            ("https://example.invalid".into(), text.into())
        );
    }
    for action in [
        Action::Guidance,
        Action::Find,
        Action::GetSetting,
        Action::SettingsList,
        Action::Schema,
        Action::Log,
    ] {
        let result = call(action, json!({"setting":SECRET}))
            .await
            .unwrap()
            .to_string();
        assert!(!result.contains("secret-one") && !result.contains("secret-two"));
    }
    assert!(
        !std::fs::read_to_string(dir.path().join("config.toml"))
            .unwrap()
            .contains("api_key")
    );
    call(Action::Undo, json!({})).await.unwrap();
    assert!(vault.credential.lock().unwrap().is_none());
    vault.unavailable.store(true, Ordering::Relaxed);
    assert_eq!(
        call(Action::Unset, json!({"setting":SECRET}))
            .await
            .unwrap()["id"],
        0
    );
    vault.unavailable.store(false, Ordering::Relaxed);
    call(Action::Change, key("secret-three")).await.unwrap();
    call(Action::Change, address("https://other.invalid"))
        .await
        .unwrap();
    assert!(vault.credential.lock().unwrap().is_none());
    call(Action::Undo, json!({})).await.unwrap();
    assert!(vault.credential.lock().unwrap().is_none());
}

#[tokio::test]
async fn reader_appearance_uses_global_defaults_and_undo() {
    let dir = tempfile::tempdir().unwrap();
    let manager = manager_with_vault(dir.path(), Arc::new(MemoryVault::default())).await;
    let call = |action, input| manager.execute(action, "browser:1".into(), None, input);
    let keys =
        json!({"keys": ["viewer.code_font", "viewer.color_scheme", "viewer.code_ligatures"]});
    let original = call(Action::Find, keys.clone()).await.unwrap();
    for (key, default) in [
        ("viewer.code_font", json!("Commit Mono")),
        ("viewer.color_scheme", json!("One Dark")),
        ("viewer.code_ligatures", json!(true)),
        ("viewer.added_color", json!("Green")),
        ("viewer.deleted_color", json!("Red")),
        ("viewer.diff_signs", json!(true)),
    ] {
        let d = &REGISTRY[key];
        assert_eq!(d.default, default);
        assert_eq!(d.scope, "global");
        assert!(!d.repository_file && !d.restart);
        assert!(d.check(&json!("unknown")).is_err());
    }
    let changed = call(
        Action::Change,
        json!({"changes":[
            {"key":"viewer.code_font","value":"Fira Code"},
            {"key":"viewer.color_scheme","value":"Nord"},
            {"key":"viewer.code_ligatures","value":false}
        ]}),
    )
    .await
    .unwrap();
    let current = call(Action::Find, keys.clone()).await.unwrap();
    assert_eq!(
        current["settings"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| &s["value"])
            .collect::<Vec<_>>(),
        vec![&json!("Fira Code"), &json!(false), &json!("Nord")]
    );
    call(Action::Undo, json!({"id":changed["id"]}))
        .await
        .unwrap();
    assert_eq!(call(Action::Find, keys).await.unwrap(), original);
}

#[test]
fn registry_defaults_are_valid_and_scope_is_explicit() {
    for d in REGISTRY.values() {
        assert!(!d.description.is_empty());
        if !d.secret {
            d.check(&d.default).unwrap()
        }
        if d.repository_file {
            assert!(
                d.key.starts_with("viewer.")
                    || d.key.starts_with("options.")
                    || matches!(
                        d.key.as_str(),
                        GUIDELINES
                            | RUBRIC
                            | "review.blocking_paths"
                            | "review.default_mode"
                            | "review.require_blocking"
                            | "review.require_read"
                            | "review.suggested_note_words"
                    )
            );
        }
    }
}

#[tokio::test]
async fn rejected_settings_file_preserves_the_previous_credential() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Arc::new(MemoryVault::default());
    let manager = manager_with_vault(dir.path(), vault.clone()).await;
    let set = |changes| {
        manager.execute(
            Action::Change,
            "command_line".into(),
            None,
            json!({ "changes": changes }),
        )
    };
    // Each request fits by itself. The combined TOML would exceed the file limit.
    set(json!([
        {"key":ADDRESS, "value":"https://one.invalid"},
        {"key":SECRET, "value":"first"},
        {"key":"assistant.model", "value":"a".repeat(1_200_000)}
    ]))
    .await
    .unwrap();
    let file = dir.path().join("config.toml");
    let before = std::fs::read(&file).unwrap();
    for change in [
        json!({"key":SECRET,"value":"replacement"}),
        json!({"key":ADDRESS,"value":"https://two.invalid"}),
    ] {
        let result =
            set(json!([change, {"key":"assistant.fast_model", "value":"b".repeat(1_000_000)}]))
                .await;
        assert!(result.unwrap_err().to_string().contains("exceeds 2 MiB"));
        assert_eq!(std::fs::read(&file).unwrap(), before);
        assert_eq!(
            *vault.credential.lock().unwrap(),
            Some(("https://one.invalid".into(), "first".into()))
        );
        assert_eq!(manager.store.settings_changes().await.unwrap().len(), 1);
    }
}

#[tokio::test]
async fn unrelated_writes_survive_a_pending_mixed_batch() {
    #[derive(Default)]
    struct PausedVault {
        started: tokio::sync::Notify,
        resume: tokio::sync::Notify,
    }
    impl Vault for PausedVault {
        fn replace<'a>(
            &'a self,
            _: Option<(&'a str, &'a str)>,
        ) -> futures_util::future::BoxFuture<'a, Result<()>> {
            Box::pin(async move {
                self.started.notify_one();
                self.resume.notified().await;
                Ok(())
            })
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let vault = Arc::new(PausedVault::default());
    let manager = manager_with_vault(dir.path(), vault.clone()).await;
    let set = |changes| {
        manager.execute(
            Action::Change,
            "command_line".into(),
            None,
            json!({"changes":changes}),
        )
    };
    let mixed = set(json!([
        {"key":ADDRESS, "value":"https://one.invalid"},
        {"key":SECRET, "value":"test-value"},
        {"key":"review.undo_ms", "value":321}
    ]));
    let concurrent = async {
        vault.started.notified().await;
        assert!(matches!(
            set(json!([{"key":"review.undo_ms", "value":10}])).await,
            Err(Error::SettingsConflict(_))
        ));
        set(json!([{"key":"viewer.default_layout", "value":"split"}]))
            .await
            .unwrap();
        let file = User::read(dir.path()).unwrap();
        assert_eq!(at(&file, "", "viewer.default_layout"), "split");
        assert!(at(&file, "", ADDRESS).is_null());
        assert!(at(&file, "", "review.undo_ms").is_null());
        vault.resume.notify_one();
    };
    tokio::time::timeout(Duration::from_secs(3), async {
        let (updated, ()) = tokio::join!(mixed, concurrent);
        updated.unwrap();
    })
    .await
    .unwrap();
    let file = User::read(dir.path()).unwrap();
    assert_eq!(at(&file, "", "viewer.default_layout"), "split");
    assert_eq!(at(&file, "", "review.undo_ms"), 321);
    assert_eq!(at(&file, "", ADDRESS), "https://one.invalid");
    assert!(at(&file, "", SECRET).is_null());
    manager.reload().await.unwrap();
    assert_eq!(manager.store.settings_changes().await.unwrap().len(), 2);
    assert_eq!(at(&manager.snapshot().0, "", SECRET), true);
}

#[tokio::test]
async fn rubric_preserves_existing_texts_and_accepts_free_form_advice() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("config.toml");
    std::fs::write(&file, r#"review.rubric = {high="H",medium="M",low="L"}"#).unwrap();
    let old = Snapshot::read(dir.path()).unwrap();
    assert_eq!(
        old.view().value(RUBRIC),
        json!({"high":"H","medium":"M","low":"L"})
    );
    let manager = manager_with_vault(dir.path(), Arc::new(MemoryVault::default())).await;
    for value in [json!({"Tour":"Describe the journey."}), json!({})] {
        manager
            .execute(
                Action::Change,
                "command_line".into(),
                None,
                json!({"changes":[{"key":RUBRIC,"value":value}]}),
            )
            .await
            .unwrap();
        assert_eq!(
            Snapshot::read(dir.path()).unwrap().view().value(RUBRIC),
            value
        );
    }
}

#[tokio::test]
async fn an_upgrade_keeps_working_with_saved_values_for_retired_keys() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Arc::new(MemoryVault::default());
    let manager = manager_with_vault(dir.path(), vault.clone()).await;
    let call = |action, input| manager.execute(action, "command_line".into(), None, input);
    let set = REGISTRY["options.sets.seen"].default.clone();
    call(
        Action::Change,
        json!({"changes":[{"key":"review.undo_ms","value":77},{"key":"options.sets.mine","value":set}]}),
    )
    .await
    .unwrap();
    // An earlier build that declared the retired keys recorded this batch and
    // wrote every key in it to config.toml, as its `rvw config set` did.
    let change = |key, old, new| json!({"scope":"","key":key,"old":old,"new":new,"restart":false});
    let mixed = manager
        .store
        .apply_settings(
            manager.snapshot().runtime(),
            Some((
                "command_line".into(),
                json!({"changes":[
                    change("notify.non_blocking", Value::Null, json!(false)),
                    change("viewer.fold_unchanged", json!(false), json!(true)),
                    change("viewer.split.sync_scroll", Value::Null, json!(false)),
                ],"restart":false,"undo_of":null}),
            )),
        )
        .await
        .unwrap();
    let config = dir.path().join("config.toml");
    let text = std::fs::read_to_string(&config).unwrap();
    std::fs::write(
        &config,
        format!(
            "{text}\n[notify]\nnon_blocking = false\n\n[viewer]\nfold_unchanged = true\n\n\
             [viewer.split]\nsync_scroll = false\n\n[repo.\"/absent/repo\".viewer]\n\
             fold_unchanged = true\n"
        ),
    )
    .unwrap();
    drop(manager);

    let manager = manager_with_vault(dir.path(), vault).await;
    let call = |action, input| manager.execute(action, "command_line".into(), None, input);
    let user = manager.snapshot().0;
    assert_eq!(at(&user, "", "review.undo_ms"), 77);
    assert_eq!(at(&user, "", "notify.non_blocking"), false);
    assert!(!at(&user, "", "options.sets.mine").is_null());
    assert!(at(&user, "", "viewer.fold_unchanged").is_null());

    let listed = call(Action::SettingsList, json!({})).await.unwrap();
    assert!(listed.get("file_error").is_none(), "{listed}");
    let keys = listed["settings"].as_array().unwrap();
    assert!(keys.iter().any(|s| s["key"] == "options.sets.mine"));
    assert!(!keys.iter().any(|s| s["key"] == "viewer.fold_unchanged"));
    let named = |result: &Value| {
        result["warnings"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|w| w["message"].as_str()?.split(':').next())
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        named(&listed),
        ["viewer.fold_unchanged", "viewer.split.sync_scroll"]
    );

    // The next write of the file leaves the retired lines out.
    let changed = call(
        Action::Change,
        json!({"changes":[{"key":"review.undo_ms","value":88}]}),
    )
    .await
    .unwrap();
    assert_eq!(changed["changes"].as_array().unwrap().len(), 1);
    assert!(named(&changed).is_empty(), "{changed}");
    assert_eq!(manager.snapshot().number("review.undo_ms"), 88);
    let text = std::fs::read_to_string(&config).unwrap();
    assert!(!text.contains("fold_unchanged") && !text.contains("sync_scroll"));
    assert!(text.contains("non_blocking = false"));
    let listed = call(Action::SettingsList, json!({})).await.unwrap();
    assert!(named(&listed).is_empty() && listed.get("file_error").is_none());

    // Undo of the earlier batch restores the live key and skips the retired ones.
    let undone = call(Action::Undo, json!({"id":mixed})).await.unwrap();
    assert_eq!(undone["changes"].as_array().unwrap().len(), 1);
    assert_eq!(undone["changes"][0]["key"], "notify.non_blocking");
    let user = manager.snapshot().0;
    assert!(at(&user, "", "notify.non_blocking").is_null());
    assert_eq!(at(&user, "", "review.undo_ms"), 88);
    assert!(!std::fs::read_to_string(&config).unwrap().contains("viewer"));
}

#[test]
fn a_user_file_skips_retired_keys_and_still_refuses_unknown_ones() {
    let dir = tempfile::tempdir().unwrap();
    let read = |text: &str| {
        std::fs::write(dir.path().join("config.toml"), text).unwrap();
        User::read_noting_retired(dir.path())
    };
    assert!(read("[review]\nundo_ms = 77\n[viewer]\nnot_a_setting = true\n").is_err());
    assert!(read("[review]\nundo_ms = 77\n[viewer]\nfold_unchanged = 1\nsplit = 1\n").is_err());
    let (user, retired) = read(
        "[review]\nundo_ms = 77\n[viewer]\nfold_unchanged = true\n[viewer.split]\nsync_scroll = false\n",
    )
    .unwrap();
    assert_eq!(at(&user, "", "review.undo_ms"), 77);
    assert_eq!(
        retired.into_iter().collect::<Vec<_>>(),
        ["viewer.fold_unchanged", "viewer.split.sync_scroll"]
    );
}
