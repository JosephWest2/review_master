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
    edit: Mutex<Option<PathBuf>>,
    credential: Mutex<Option<(String, String)>>,
    unavailable: AtomicBool,
}
impl Vault for MemoryVault {
    fn replace<'a>(
        &'a self,
        c: Option<(&'a str, &'a str)>,
        _: bool,
    ) -> futures_util::future::BoxFuture<'a, Result<vault::Rollback<'a>>> {
        Box::pin(async move {
            if self.unavailable.load(Ordering::Relaxed) {
                return Err(invalid("Vault unavailable"));
            }
            if let Some(file) = self.edit.lock().unwrap().take() {
                let text = std::fs::read_to_string(&file).unwrap();
                std::fs::write(file, format!("# mine\n{text}")).unwrap();
            }
            let previous = self.credential.lock().unwrap().clone();
            *self.credential.lock().unwrap() = c.map(|(address, key)| (address.into(), key.into()));
            Ok(Box::pin(async move {
                *self.credential.lock().unwrap() = previous;
                Ok(())
            }) as vault::Rollback<'a>)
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
        "assistant.address='https://new.invalid'\nreview.undo_ms = 77\nassistant.model='edited'",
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
    close(manager).await;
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
    close(restarted).await;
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

/// Dropping the manager does not wait for its store to close the file.
async fn close(manager: Arc<Manager>) {
    let store = manager.store.clone();
    drop(manager);
    store.shutdown().await;
}

async fn manager_with_vault(dir: &Path, vault: Arc<dyn Vault>) -> Arc<Manager> {
    manager_with(dir, vault, Arc::new(Vec::new)).await
}

async fn manager_with(dir: &Path, vault: Arc<dyn Vault>, editors: Editors) -> Arc<Manager> {
    let objects = Arc::new(rvw_git::DirectoryStore::new(dir.join("objects")).unwrap());
    Manager::open_with(
        dir.into(),
        dir.join("reviews.sqlite"),
        Arc::new(Code::new(objects)),
        Default::default(),
        vault,
        editors,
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
    // Bulk resets are built from the public rows, including after a save.
    call(
        Action::Change,
        json!({"changes":[
            {"key":"assistant.provider","value":"local"},
            {"key":"assistant.model","value":"small"}
        ]}),
    )
    .await
    .unwrap();
    let find = json!({"modified":true});
    let rows = manager.execute(Action::Find, "browser:1".into(), None, find);
    let rows = rows.await.unwrap();
    let batch = rows["settings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| !s["control"].is_null() && s["separate_reset"].is_null())
        .map(|s| json!({"key":s["key"]}))
        .collect::<Vec<_>>();
    call(Action::Change, json!({"changes":batch}))
        .await
        .unwrap();
    assert_eq!(manager.snapshot().text("assistant.provider"), "local");
    call(Action::Undo, json!({})).await.unwrap();
    assert!(vault.credential.lock().unwrap().is_some());
    call(Action::Unset, json!({"setting":ADDRESS}))
        .await
        .unwrap();
    call(Action::Undo, json!({})).await.unwrap();
    assert!(vault.credential.lock().unwrap().is_none());
    call(Action::Change, key("secret-four")).await.unwrap();
    call(Action::Change, address("https://other.invalid"))
        .await
        .unwrap();
    assert!(vault.credential.lock().unwrap().is_none());
    call(Action::Undo, json!({})).await.unwrap();
    assert!(vault.credential.lock().unwrap().is_none());
}

#[test]
fn diff_colors_and_strengths() {
    for side in ["added", "deleted"] {
        let field = |suffix: &str| &REGISTRY[&format!("viewer.{side}_{suffix}")];
        for suffix in ["color", "highlight_color", "underline"] {
            let d = field(suffix);
            assert_eq!(d.control, Some("color"));
            if suffix == "color" {
                assert!(d.accepted["follows"].is_null());
            } else {
                assert_eq!(d.accepted["follows"], field("color").key);
            }
            for valid in [
                "Red",
                "Green",
                "Amber",
                "Blue",
                "#abc",
                "#123F",
                "#Aa00cc",
                "#98765432",
                "red",
                "coral",
                "rgb(10 80 90)",
                "hsl(120 50% 50%)",
                "hwb(120 20% 30%)",
                "lab(50% 20 30)",
                "lch(50% 30 120)",
                "oklab(50% 0.1 0.1)",
                "oklch(50% 0.1 120 / 50%)",
                "color(display-p3 0.2 0.4 0.6)",
            ] {
                d.check(&json!(valid)).unwrap();
            }
            for invalid in [
                "",
                "#",
                "fff",
                "#12345",
                "#1234567",
                "#GGG",
                "rgb(12)",
                "var(--blue)",
                "color-mix(in srgb, red, blue)",
                "rgb(from red r g b)",
            ] {
                assert!(d.check(&json!(invalid)).is_err());
            }
            assert_eq!(
                d.color_hex(&json!("rgb(100%, 0, 0)")).as_deref(),
                Some("#ff0000ff")
            );
            assert_eq!(d.color_hex(&json!("#abcd")).as_deref(), Some("#aabbccdd"));
            assert_eq!(d.color_hex(&json!("Red")), None);
            assert_eq!(d.check(&json!("Line")).is_ok(), suffix != "color");
            assert_eq!(d.check(&json!("Off")).is_ok(), suffix == "underline");
        }
        for suffix in ["line_tint", "highlight"] {
            let d = field(suffix);
            assert_eq!(d.default, "Normal");
            for choice in ["Off", "Faint", "Normal"] {
                d.check(&json!(choice)).unwrap();
            }
            assert!(d.check(&json!("Blue")).is_err());
        }
        assert_eq!(field("highlight_color").default, "Line");
        assert_eq!(field("underline").default, "Line");
        assert_eq!(field("keep_syntax").default, false);
        field("keep_syntax").check(&json!(true)).unwrap();
        assert!(field("keep_syntax").check(&json!("true")).is_err());
    }
}

// The client paints a colour setting by the property it names, so a missing or
// misspelt one is silent. Compare the settings with the styles both ways.
#[test]
fn each_color_of_the_client_has_one_setting() {
    let client = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../client/src");
    let mut themes = String::new();
    let mut source = String::new();
    let mut folders = vec![client];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_str().unwrap();
            if path.is_dir() {
                folders.push(path);
            } else if name == "themes.css" {
                themes = std::fs::read_to_string(path).unwrap();
            } else if name != "Preview.tsx"
                && [".css", ".ts", ".tsx"]
                    .iter()
                    .any(|end| name.ends_with(end))
            {
                source += &std::fs::read_to_string(path).unwrap();
            }
        }
    }
    let colors: std::collections::BTreeSet<&str> = themes
        .lines()
        .filter_map(|line| line.trim().strip_prefix("--")?.split_once(": "))
        .filter(|(_, value)| {
            [
                "#",
                "var(",
                "color-mix(",
                "light-dark(",
                "currentcolor",
                "transparent",
            ]
            .iter()
            .any(|start| value.starts_with(start))
        })
        .map(|(name, _)| name)
        // What a scheme has for a colour that no setting replaced.
        .filter(|name| !name.starts_with("stock-"))
        .collect();
    let mut settings = std::collections::BTreeSet::new();
    let mut light = std::collections::BTreeSet::new();
    for d in REGISTRY.values().filter(|d| d.control == Some("color")) {
        let property = d.accepted["property"].as_str().unwrap();
        let set = if d.group == "Light colors" {
            &mut light
        } else {
            &mut settings
        };
        assert!(set.insert(property), "{property} has two settings");
        // Neither set takes a colour from the other.
        if let Some(line) = d.accepted["follows"].as_str() {
            assert_eq!(REGISTRY[line].group, d.group, "{}", d.key);
        }
        assert!(colors.contains(property), "{property} has no default");
        assert!(
            source.contains(&format!("var(--{property})"))
                || source.contains(&format!("\"{property}\")")),
            "{property} paints nothing"
        );
        if d.default != "Scheme" {
            continue;
        }
        d.check(&json!("Scheme")).unwrap();
        d.check(&json!("#abc")).unwrap();
        // Names are literal here. One that stood for a scheme colour would let
        // two of these settings follow each other.
        assert_eq!(d.color_hex(&json!("Blue")).as_deref(), Some("#0000ffff"));
        let off = d.accepted["transparent"] == "Off";
        assert_eq!(d.check(&json!("Off")).is_ok(), off, "{}", d.key);
        for refused in ["Amber", "Line", "var(--blue)"] {
            assert!(d.check(&json!(refused)).is_err(), "{} {refused}", d.key);
        }
    }
    let missing: Vec<_> = colors.difference(&settings).collect();
    assert!(missing.is_empty(), "no setting for {missing:?}");
    // One glow is for both sets.
    assert!(settings.remove("glow"));
    assert_eq!(light, settings);
}

#[tokio::test]
async fn a_dragged_size_can_have_decimals_and_a_saved_whole_number_stays() {
    let dir = tempfile::tempdir().unwrap();
    let key = "viewer.list_height";
    let input = json!({"keys": [key]});
    let load = || manager_with_vault(dir.path(), Arc::new(MemoryVault::default()));
    for value in [json!(37), json!(37.42)] {
        let change = json!({"changes": [{"key": key, "value": value}]});
        let set = load().await;
        set.execute(Action::Change, "browser:1".into(), None, change)
            .await
            .unwrap();
        drop(set);
        let found = load()
            .await
            .execute(Action::Find, "browser:1".into(), None, input.clone())
            .await
            .unwrap();
        assert_eq!(found["settings"][0]["value"], value);
    }
    for value in [json!(85.01), json!(-0.5), json!("37")] {
        assert!(REGISTRY[key].check(&value).is_err(), "{value}");
    }
}

#[tokio::test]
async fn reader_appearance_uses_global_defaults_and_undo() {
    let dir = tempfile::tempdir().unwrap();
    let manager = manager_with_vault(dir.path(), Arc::new(MemoryVault::default())).await;
    let call = |action, input| manager.execute(action, "browser:1".into(), None, input);
    let keys =
        json!({"keys": ["viewer.code_font", "viewer.color_scheme", "viewer.code_ligatures"]});
    let original = call(Action::Find, keys.clone()).await.unwrap();
    let startup = call(Action::Find, json!({"query":"appearance"}))
        .await
        .unwrap();
    for key in [
        "viewer.panel_width",
        "viewer.list_height",
        "viewer.split_width",
        "viewer.second_width",
        "viewer.second_height",
        "viewer.note_card_height",
        "viewer.note_card_width",
        "viewer.show.added_sign",
        "viewer.wrap_lines",
        "viewer.tab_width",
        "viewer.code_ligatures",
    ] {
        assert!(
            startup["settings"]
                .as_array()
                .unwrap()
                .iter()
                .any(|row| row["key"] == key)
        );
    }
    for (key, default) in [
        ("viewer.color_scheme", json!("One Dark")),
        ("viewer.light_scheme", json!("None")),
        ("viewer.show.status_bar", json!(true)),
        ("viewer.show.key_hints", json!(true)),
        ("viewer.motion", json!("System")),
        ("viewer.file_icons", json!("Symbols")),
        ("viewer.file_icon_colors", json!("Scheme")),
        ("viewer.code_ligatures", json!(true)),
        ("viewer.added_color", json!("Green")),
        ("viewer.deleted_color", json!("Red")),
        ("viewer.interface_scale", json!(100)),
        ("viewer.code_scale", json!(100)),
        ("viewer.list_spacing", json!(100)),
        ("viewer.prose_scale", json!(100)),
        ("viewer.note_height", json!(40)),
        ("viewer.document_width", json!(90)),
        ("viewer.card_lines", json!(9)),
        ("viewer.show.added_sign", json!(true)),
    ] {
        let d = &REGISTRY[key];
        assert_eq!(d.default, default);
        assert_eq!(d.scope, "global");
        assert!(!d.repository_file && !d.restart);
        assert!(d.check(&json!("unknown")).is_err());
    }
    for (key, low, high) in [
        ("viewer.list_spacing", 75, 200),
        ("viewer.prose_scale", 75, 200),
        ("viewer.note_height", 10, 80),
        ("viewer.document_width", 0, 200),
        ("viewer.card_lines", 1, 40),
    ] {
        let d = &REGISTRY[key];
        assert!(d.check(&json!(low)).is_ok() && d.check(&json!(high)).is_ok());
        for refused in [json!(low - 1), json!(high + 1)] {
            let error = d.check(&refused).unwrap_err().to_string();
            assert!(
                error.contains(&format!("{key} accepts {low}–{high}")),
                "{error}"
            );
        }
    }
    // Any installed font by name, and nothing that a style sheet could misread.
    for font in ["viewer.code_font", "viewer.interface_font"] {
        let d = &REGISTRY[font];
        assert!(d.check(&json!("Iosevka \"Term\"")).is_ok());
        for refused in [json!(" "), json!("a\nb"), json!(4)] {
            assert!(d.check(&refused).is_err(), "{refused}");
        }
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
    let restored = call(Action::Find, keys).await.unwrap();
    for (i, row) in restored["settings"].as_array().unwrap().iter().enumerate() {
        assert_eq!(row["value"], original["settings"][i]["value"]);
        assert_ne!(row["revision"], changed["id"]);
    }
    let stale = json!({"changes":[
        {"key":"viewer.code_font","value":"Fira Code"},
        {"key":"viewer.color_scheme","value":"Nord","if_revision":changed["id"]}
    ]});
    assert!(matches!(
        call(Action::Change, stale).await,
        Err(Error::SettingsConflict(_))
    ));
    assert_eq!(manager.snapshot().text("viewer.code_font"), "Commit Mono");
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
            _: bool,
        ) -> futures_util::future::BoxFuture<'a, Result<vault::Rollback<'a>>> {
            Box::pin(async move {
                self.started.notify_one();
                self.resume.notified().await;
                Ok(Box::pin(async { Ok(()) }) as vault::Rollback<'a>)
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
    close(manager).await;

    let manager = manager_with_vault(dir.path(), vault).await;
    let call = |action, input| manager.execute(action, "command_line".into(), None, input);
    let user = manager.snapshot().0;
    assert_eq!(at(&user, "", "review.undo_ms"), 77);
    assert_eq!(at(&user, "", "notify.non_blocking"), false);
    assert!(!at(&user, "", "options.sets.mine").is_null());
    assert!(at(&user, "", "viewer.fold_unchanged").is_null());

    let listed = call(Action::SettingsList, json!({"modified":true}))
        .await
        .unwrap();
    assert!(listed.get("file_error").is_none(), "{listed}");
    let keys = listed["settings"].as_array().unwrap();
    assert!(keys.iter().any(|s| s["key"] == "options.sets.mine"));
    assert!(!keys.iter().any(|s| s["key"] == "viewer.fold_unchanged"));
    let named = |result: &Value| {
        result["warnings"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|w| w["message"].as_str()?.split(' ').nth(3))
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        named(&listed),
        [
            "viewer.fold_unchanged",
            "viewer.split.sync_scroll",
            "[repo.\"/absent/repo\"]"
        ]
    );

    // Retired entries are still the user’s to remove.
    let changed = call(
        Action::Change,
        json!({"changes":[{"key":"review.undo_ms","value":88}]}),
    )
    .await
    .unwrap();
    assert_eq!(changed["changes"].as_array().unwrap().len(), 1);
    assert_eq!(named(&changed).len(), 3);
    assert_eq!(manager.snapshot().number("review.undo_ms"), 88);
    let text = std::fs::read_to_string(&config).unwrap();
    assert!(text.contains("fold_unchanged") && text.contains("sync_scroll"));
    assert!(text.contains("non_blocking = false"));
    let listed = call(Action::SettingsList, json!({})).await.unwrap();
    assert_eq!(named(&listed), named(&changed));

    // Undo of the earlier batch restores the live key and skips the retired ones.
    let undone = call(Action::Undo, json!({"id":mixed})).await.unwrap();
    assert_eq!(undone["changes"].as_array().unwrap().len(), 1);
    assert_eq!(undone["changes"][0]["key"], "notify.non_blocking");
    let user = manager.snapshot().0;
    assert!(at(&user, "", "notify.non_blocking").is_null());
    assert_eq!(at(&user, "", "review.undo_ms"), 88);
    assert!(std::fs::read_to_string(&config).unwrap().contains("viewer"));
}

#[test]
fn settings_staging_rejects_stale_or_redirected_files() {
    use std::fs;
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let file = root.join("config.toml");
    let text = "review.undo_ms=42\n";
    fs::write(&file, text).unwrap();
    let changes = [json!({"scope":"","key":"review.undo_ms","new":73})];
    let stage = |user| {
        edit::Staged::new(
            root,
            Some(text.into()),
            changes.to_vec(),
            &Value::Null,
            user,
        )
    };
    let mut expected = User::read(root).unwrap();
    // A record from before whole-assignment fingerprints still checks its value.
    assert!(matches!(
        edit::Staged::new(
            root,
            Some(text.into()),
            changes.to_vec(),
            &json!({"":{"review.undo_ms":{"written":"41"}}}),
            expected.clone(),
        ),
        Err(Error::SettingsConflict(_))
    ));
    assert!(stage(expected.clone()).is_err());
    put(&mut expected, "", "review.undo_ms", json!(73));
    let staged = stage(expected).unwrap();
    let later = format!("# mine\n{text}");
    fs::write(&file, &later).unwrap();
    assert!(matches!(
        staged.publish(root),
        Err(Error::SettingsConflict(_))
    ));
    assert_eq!(fs::read_to_string(&file).unwrap(), later);
    let original = root.join("before");
    fs::write(&original, text).unwrap();
    let mut expected = User::read(root).unwrap();
    put(&mut expected, "", "review.undo_ms", json!(73));
    let staged = stage(expected).unwrap();
    fs::rename(&original, &file).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o640)).unwrap();
    staged.publish(root).unwrap();
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(
        fs::metadata(&file).unwrap().permissions().mode() & 0o777,
        0o640
    );
    let link = root.join("link");
    symlink(root, &link).unwrap();
    assert!(User::read(&link).is_ok());
    fs::remove_file(&link).unwrap();
    fs::remove_file(&file).unwrap();
    fs::create_dir(&file).unwrap();
    assert!(matches!(User::read(root), Err(Error::File(_))));
    fs::remove_dir(&file).unwrap();
    fs::write(&file, text).unwrap();
    let target = root.join("other");
    fs::rename(&file, &target).unwrap();
    symlink(&target, &file).unwrap();
    assert!(User::read(root).is_ok());
}

// The watcher must see one hand edit, never the empty file between truncate and write.
fn replace_config(file: &Path, text: &str) {
    let temp = file.with_extension("tmp");
    std::fs::write(&temp, text).unwrap();
    std::fs::rename(temp, file).unwrap();
}

#[tokio::test]
async fn settings_round_trip_dotted_inline_and_table_assignments() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("config.toml");
    let manager = manager_with_vault(dir.path(), Arc::new(MemoryVault::default())).await;
    let call = |action, input| manager.execute(action, "command_line".into(), None, input);
    std::fs::write(dir.path().join("team.md"), "old").unwrap();
    for (text, key, value) in [
        ("\u{feff}review.undo_ms = 42\n", "review.undo_ms", json!(12)),
        ("'review.undo_ms' = 0x17", "review.undo_ms", json!(12)),
        ("review={claim_ms=42}\n", "review.undo_ms", json!(23)),
        (
            "review={claim_ms=42, undo_ms=23}",
            "review.undo_ms",
            json!(57),
        ),
        (
            "# top\nreview.undo_ms=1_000\ngit.files=100\nreview.require_read=false",
            "review.undo_ms",
            json!(57),
        ),
        (
            "review = { undo_ms = 23, require_read = false }\n",
            "review.undo_ms",
            json!(57),
        ),
        (
            "[review]\n# preserve\nundo_ms=23",
            "review.undo_ms",
            json!(57),
        ),
        (
            "[review.rubric]\n'café' = 'tests'\n[viewer]\ncode_ligatures=false",
            RUBRIC,
            json!({"a":"b"}),
        ),
        (
            "[guidance]\ninstructions=\"\"\"\nmulti\nline\"\"\"",
            "guidance.instructions",
            json!("other\nlines"),
        ),
        (
            "guidance={tools={}}",
            "guidance.tools.submit_review",
            json!("a\nb"),
        ),
        (
            "guidance.tools={submit_review='old'}",
            "guidance.tools.submit_review",
            json!("a\nb"),
        ),
        (
            "'guidance.tools.submit_review'='old'",
            "guidance.tools.submit_review",
            json!("a\nb"),
        ),
        (
            "[guidance.instructions]\nmarkdown='team.md'\n",
            "guidance.instructions",
            json!("new"),
        ),
    ] {
        replace_config(&file, text);
        let present = !at(&User::read(dir.path()).unwrap(), "", key).is_null();
        for (action, input) in [
            (
                Action::Change,
                json!({"changes":[{"key":key,"value":value}]}),
            ),
            (Action::Unset, json!({"setting":key})),
        ]
        .into_iter()
        .take(if present { 2 } else { 1 })
        {
            let id = call(action, input).await.unwrap()["id"].clone();
            let changed = std::fs::read_to_string(&file).unwrap();
            assert_ne!(changed, text);
            assert_eq!(
                changed.starts_with('\u{feff}'),
                text.starts_with('\u{feff}')
            );
            call(Action::Undo, json!({"id":id})).await.unwrap();
            assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
        }
    }
    let text = "review.undo_ms = 4_000 # A\nviewer.code_ligatures=true # B\n";
    std::fs::write(&file, text).unwrap();
    call(
        Action::Change,
        json!({"changes":[{"key":"review.undo_ms"},{"key":"viewer.code_ligatures"}]}),
    )
    .await
    .unwrap();
    call(Action::Undo, json!({})).await.unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
}

#[tokio::test]
async fn settings_restore_reference_when_file_or_surroundings_changed() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("config.toml");
    let team = dir.path().join("team.md");
    let text = "[guidance]\ninstructions = { markdown = 'team.md' }\n";
    std::fs::write(&team, "old").unwrap();
    std::fs::write(&file, text).unwrap();
    let manager = manager_with_vault(dir.path(), Arc::new(MemoryVault::default())).await;
    let call = |action, input| manager.execute(action, "command_line".into(), None, input);
    call(
        Action::Change,
        json!({"changes":[{"key":"guidance.instructions","value":"new"}]}),
    )
    .await
    .unwrap();
    std::fs::write(&team, "new").unwrap();
    call(Action::Undo, json!({})).await.unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
    call(Action::Unset, json!({"setting":"guidance.instructions"}))
        .await
        .unwrap();
    std::fs::write(&file, "# an unrelated comment\n[guidance]\n").unwrap();
    call(Action::Undo, json!({})).await.unwrap();
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        format!("# an unrelated comment\n{text}")
    );
}

#[tokio::test]
async fn save_conflict_restores_the_previous_credential() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Arc::new(MemoryVault::default());
    let m = manager_with_vault(dir.path(), vault.clone()).await;
    let set = |name: &str| {
        m.execute(
            Action::Change,
            "cli".into(),
            None,
            json!({"changes":[
                {"key": ADDRESS, "value": format!("https://{name}.invalid")},
                {"key": SECRET, "value": name}
            ]}),
        )
    };
    set("old").await.unwrap();
    let file = dir.path().join("config.toml");
    let text = std::fs::read_to_string(&file).unwrap();
    *vault.edit.lock().unwrap() = Some(file.clone());
    assert!(matches!(set("new").await, Err(Error::SettingsConflict(_))));
    assert_eq!(
        *vault.credential.lock().unwrap(),
        Some(("https://old.invalid".into(), "old".into()))
    );
    assert_eq!(
        std::fs::read_to_string(file).unwrap(),
        format!("# mine\n{text}")
    );
    assert_eq!(at(&m.snapshot().0, "", ADDRESS), "https://old.invalid");
    assert_eq!(m.store.settings_changes().await.unwrap().len(), 1);
}

#[tokio::test]
async fn save_follows_only_a_live_config_file_link() {
    use std::{fs, os::unix::fs::symlink};
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("config.toml");
    let managed = tempfile::tempdir().unwrap();
    let target = managed.path().join("dotfile");
    symlink(&target, &config).unwrap();
    let m = manager_with_vault(dir.path(), Arc::new(MemoryVault::default())).await;
    let set = || {
        m.execute(
            Action::Change,
            "cli".into(),
            None,
            json!({"changes":[{"key":"review.undo_ms","value":42}]}),
        )
    };
    for _ in 0..2 {
        assert!(set().await.unwrap_err().to_string().contains("config.toml"));
        if !target.exists() {
            fs::create_dir(&target).unwrap();
        }
    }
    fs::remove_dir(&target).unwrap();
    fs::write(&target, "[guidance]\ninstructions='managed'\n").unwrap();
    m.reload().await.unwrap();
    assert_eq!(m.snapshot().instructions(), "managed");
    set().await.unwrap();
    assert_eq!(fs::read_link(config).unwrap(), target);
    assert!(fs::read_to_string(target).unwrap().contains("42"));
}

/// Some clients read 2,048 characters. The person's own come first, so what
/// is lost beyond that is what Review Master says itself.
#[tokio::test]
async fn the_longest_standing_instructions_leave_room_for_ours() {
    let dir = tempfile::tempdir().unwrap();
    let text = "a".repeat(1000);
    std::fs::write(
        dir.path().join("config.toml"),
        format!("guidance.custom_instructions='{text}'"),
    )
    .unwrap();
    let m = manager_with_vault(dir.path(), Arc::new(MemoryVault::default())).await;
    let all = m.snapshot().instructions();
    assert!(all.contains(&text) && all.contains(crate::operations::INDEXING));
    assert!(all.chars().count() <= 2048, "{}", all.chars().count());
}

#[tokio::test]
async fn save_undo_checks_reference_source_even_across_restart() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("config.toml");
    let m = || manager_with_vault(dir.path(), Arc::new(MemoryVault::default()));
    let manager = m().await;
    std::fs::write(dir.path().join("team.md"), "old").unwrap();
    let original = "[guidance]\ninstructions={markdown='team.md'}";
    std::fs::write(&file, original).unwrap();
    let id = manager
        .execute(
            Action::Change,
            "cli".into(),
            None,
            json!({"changes":[{"key":"guidance.instructions","value":"replace"}]}),
        )
        .await
        .unwrap()["id"]
        .clone();
    close(manager).await;
    let personal = dir.path().join("personal.md");
    std::fs::write(&personal, "replace").unwrap();
    let later = original.replace("team", "personal");
    std::fs::write(&file, &later).unwrap();
    let manager = m().await;
    let undo = |input| manager.execute(Action::Undo, "cli".into(), None, input);
    assert!(matches!(
        undo(json!({"id":id})).await,
        Err(Error::SettingsConflict(_))
    ));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), later);
    std::fs::write(personal, "updated").unwrap();
    assert!(
        undo(json!({}))
            .await
            .unwrap_err()
            .to_string()
            .contains("Markdown")
    );
    assert_eq!(std::fs::read_to_string(&file).unwrap(), later);
}

#[tokio::test]
async fn save_undo_relocates_removed_assignments() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("config.toml");
    let manager = manager_with_vault(dir.path(), Arc::new(MemoryVault::default())).await;
    let call = |action, input| manager.execute(action, "cli".into(), None, input);
    for (key, text) in [
        ("review.undo_ms", "[review]\nundo_ms=23 # keep\n"),
        ("review.undo_ms", "review.undo_ms=23\nreview.claim_ms=42\n"),
        (
            RUBRIC,
            "[review]\nrubric.a='old'\nrubric.b = 'two' # keep\n",
        ),
        (
            "options.sets.mine",
            "[options.sets.mine]\n[[options.sets.mine.options]]\nid='go'\nlabel = 'Go'\n",
        ),
    ] {
        replace_config(&file, text);
        call(Action::Unset, json!({"setting":key})).await.unwrap();
        let rest = std::fs::read_to_string(&file).unwrap();
        let edited = format!("# elsewhere\n{rest}");
        replace_config(&file, &edited);
        call(Action::Undo, json!({})).await.unwrap();
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            format!("# elsewhere\n{text}")
        );
        // Undo the restoration too, checking every restored line in source order.
        call(Action::Undo, json!({})).await.unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), edited);
    }
    replace_config(&file, "[server]\nwaits=23 # old\n");
    call(Action::Unset, json!({"setting":"server.waits"}))
        .await
        .unwrap();
    replace_config(&file, "[server] # moved\n");
    let err = call(Action::Undo, json!({})).await.unwrap_err().to_string();
    assert!(
        err.contains("position") && err.contains("waits=23 # old"),
        "{err}"
    );
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "[server] # moved\n"
    );
}

#[tokio::test]
async fn save_unsupported_layout_names_the_remedy() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("team.md"), "old").unwrap();
    let file = dir.path().join("config.toml");
    let m = manager_with_vault(dir.path(), Arc::new(MemoryVault::default())).await;
    for (text, key) in [
        (
            "guidance={instructions.markdown='team.md'}",
            "guidance.instructions",
        ),
        (
            "[guidance]\n'tools.submit_review'='old'",
            "guidance.tools.submit_review",
        ),
        ("review={rubric.a='old', require_read=true}", RUBRIC),
    ] {
        std::fs::write(&file, text).unwrap();
        let err = m
            .execute(Action::Unset, "cli".into(), None, json!({"setting":key}))
            .await
            .unwrap_err();
        let message = err.to_string();
        assert!(
            message.contains("edit config.toml")
                && message.contains(key)
                && message.contains("line "),
            "{message}"
        );
        assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
    }
}

#[tokio::test]
async fn save_preserves_owner_group_and_mode() {
    use std::{
        fs,
        os::unix::fs::{MetadataExt, PermissionsExt, chown},
    };
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("config.toml");
    std::fs::write(&file, "review.undo_ms=19").unwrap();
    let gid = fs::metadata(&file).unwrap().gid();
    let groups = std::process::Command::new("id").arg("-G").output().unwrap();
    if let Some(group) = String::from_utf8(groups.stdout)
        .unwrap()
        .split_whitespace()
        .filter_map(|s| s.parse().ok())
        .find(|g: &u32| *g != gid)
    {
        chown(&file, None, Some(group)).unwrap();
    }
    fs::set_permissions(&file, fs::Permissions::from_mode(0o640)).unwrap();
    let metadata = || {
        let m = fs::metadata(&file).unwrap();
        (m.uid(), m.gid(), m.mode())
    };
    let expected = metadata();
    let attr = xattr::set(&file, "user.review-test", b"keep").is_ok();
    let m = manager_with_vault(dir.path(), Arc::new(MemoryVault::default())).await;
    m.execute(
        Action::Change,
        "cli".into(),
        None,
        json!({"changes":[{"key":"review.undo_ms","value":42}]}),
    )
    .await
    .unwrap();
    assert_eq!(metadata(), expected);
    if attr {
        assert_eq!(
            xattr::get(&file, "user.review-test").unwrap().unwrap(),
            b"keep"
        );
    }
}

#[tokio::test]
async fn settings_linked_directories_apply_and_keep_links() {
    use std::{fs, os::unix::fs::symlink};
    let root = tempfile::tempdir().unwrap();
    let paths = root.path();
    let real = paths.join("managed");
    fs::create_dir(&real).unwrap();
    let linked = paths.join("review-master");
    symlink(&real, &linked).unwrap();
    symlink(paths, paths.join("above")).unwrap();
    let file = real.join("config.toml");
    for (path, file_link) in [
        (&linked, false),
        (&paths.join("above/managed"), false),
        (&linked, true),
    ] {
        if file_link {
            fs::rename(&file, real.join("settings")).unwrap();
            symlink("settings", &file).unwrap();
        }
        fs::write(&file, "review.undo_ms=23").unwrap();
        let m = manager_with_vault(path, Arc::new(MemoryVault::default())).await;
        assert_eq!(m.snapshot().number("review.undo_ms"), 23);
        m.execute(
            Action::Change,
            "cli".into(),
            None,
            json!({"changes":[{"key":"review.undo_ms","value":73}]}),
        )
        .await
        .unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "review.undo_ms=73");
        assert!(linked.is_symlink() && paths.join("above").is_symlink());
        assert_eq!(file.is_symlink(), file_link);
        // Every path leads to the same directory, and so to the same store.
        close(m).await;
    }
}

#[tokio::test]
async fn settings_undo_keeps_new_lines_separate() {
    use std::fs;
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("config.toml");
    let m = manager_with_vault(dir.path(), Arc::new(MemoryVault::default())).await;
    let call = |action, input| m.execute(action, "cli".into(), None, input);
    for (newline, added) in [("\n", "fold_unchanged=true"), ("\r\n", "# my new comment")] {
        let text = format!("[viewer]{newline}code_ligatures=true # my font");
        fs::write(&file, &text).unwrap();
        let id = call(Action::Unset, json!({"setting":"viewer.code_ligatures"}))
            .await
            .unwrap()["id"]
            .clone();
        fs::write(&file, format!("[viewer]{newline}{added}")).unwrap();
        call(Action::Undo, json!({"id":id})).await.unwrap();
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            format!("{text}{newline}{added}")
        );
    }
}

#[tokio::test]
async fn settings_undo_requires_unchanged_assignment() {
    use std::fs;
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("config.toml");
    let m = manager_with_vault(dir.path(), Arc::new(MemoryVault::default())).await;
    let call = |action, input| m.execute(action, "cli".into(), None, input);
    for before in ["review.require_read=true", "[review]\nundo_ms   = 2_3"] {
        fs::write(&file, before).unwrap();
        let id = call(
            Action::Change,
            json!({"changes":[{"key":"review.undo_ms","value":73}]}),
        )
        .await
        .unwrap()["id"]
            .clone();
        let later = fs::read_to_string(&file)
            .unwrap()
            .replace("73", "73 # keep my new comment");
        replace_config(&file, &later);
        let err = call(Action::Undo, json!({"id":id}))
            .await
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("review.undo_ms")
                && err.contains(if before.contains("2_3") {
                    "2_3"
                } else {
                    "unset"
                }),
            "{err}"
        );
        assert_eq!(fs::read_to_string(&file).unwrap(), later);
        let later = later.replace("73", "74");
        replace_config(&file, &later);
        let err = call(Action::Undo, json!({"id":id}))
            .await
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("changed again") && err.contains("by hand"),
            "{err}"
        );
        assert_eq!(fs::read_to_string(&file).unwrap(), later);
    }
}

#[tokio::test]
async fn settings_undo_uses_a_unique_position() {
    use std::fs;
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("config.toml");
    let m = manager_with_vault(dir.path(), Arc::new(MemoryVault::default())).await;
    let call = |action, input| m.execute(action, "cli".into(), None, input);
    let line = "undo_ms   = 2_3 # I need this\n";
    let text = format!("[review]\n{line}require_read=true\n");
    fs::write(&file, &text).unwrap();
    let id = call(Action::Unset, json!({"setting":"review.undo_ms"}))
        .await
        .unwrap()["id"]
        .clone();
    replace_config(&file, "[review]\nrequire_read=false\n");
    call(Action::Undo, json!({"id":id})).await.unwrap();
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        text.replace("true", "false")
    );
    fs::write(&file, format!("[review]\n# same\n{line}")).unwrap();
    call(Action::Unset, json!({"setting":"review.undo_ms"}))
        .await
        .unwrap();
    let ambiguous = "[review]\n# same\n# same\n";
    fs::write(&file, ambiguous).unwrap();
    let err = call(Action::Undo, json!({})).await.unwrap_err().to_string();
    assert!(
        err.contains("review.undo_ms") && err.contains(line.trim()),
        "{err}"
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), ambiguous);
    // An unchanged file disambiguates repeated surrounding lines.
    let repeated = format!("{ambiguous}{line}");
    fs::write(&file, &repeated).unwrap();
    call(Action::Unset, json!({"setting":"review.undo_ms"}))
        .await
        .unwrap();
    call(Action::Undo, json!({})).await.unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), repeated);
    // With no surviving context, never join a new comment or guess a table.
    for added in ["# no final newline", "[viewer]\n"] {
        fs::write(&file, "review.undo_ms=23").unwrap();
        call(Action::Unset, json!({"setting":"review.undo_ms"}))
            .await
            .unwrap();
        fs::write(&file, added).unwrap();
        let err = call(Action::Undo, json!({})).await.unwrap_err().to_string();
        assert!(
            err.contains("position") && err.contains("review.undo_ms=23"),
            "{err}"
        );
        assert_eq!(fs::read_to_string(&file).unwrap(), added);
    }
}

#[test]
fn settings_helper_only_rolls_back_its_own_write() {
    use keyring::{Entry, mock::MockCredential};
    struct Reject<F>(F);
    impl<F: FnMut()> std::io::Read for Reject<F> {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            (self.0)();
            buf[0] = 1;
            Ok(1)
        }
    }
    for previous in [None, Some("before")] {
        for delete in [false, true] {
            for newer in [false, true] {
                let entry = Entry::new_with_credential(Box::<MockCredential>::default());
                if let Some(old) = previous {
                    entry.set_password(old).unwrap();
                }
                let pending = (!delete).then(|| {
                    (
                        "https://sample.invalid".to_string(),
                        "placeholder".to_string(),
                    )
                });
                let mut reply = vec![];
                let reject = Reject(|| {
                    assert_eq!(
                        entry.get_password().ok(),
                        (!delete).then(|| {
                            json!({"address":"https://sample.invalid","key":"placeholder"})
                                .to_string()
                        })
                    );
                    if newer {
                        entry.set_password("later").unwrap();
                    }
                });
                assert!(vault::update(&entry, pending, true, reject, &mut reply));
                assert_eq!(
                    entry.get_password().ok().as_deref(),
                    if newer { Some("later") } else { previous }
                );
                assert_eq!(reply.remove(0), 1);
                let result = vault::rollback_result(Some(reply));
                if newer {
                    assert!(
                        result
                            .unwrap_err()
                            .to_string()
                            .contains("newer key was kept")
                    );
                } else {
                    result.unwrap();
                }
            }
        }
    }

    let entry = Entry::new_with_credential(Box::<MockCredential>::default());
    let fail = || {
        entry
            .get_credential()
            .downcast_ref::<MockCredential>()
            .unwrap()
            .set_error(keyring::Error::Invalid("test".into(), "unavailable".into()))
    };
    let pending = || Some(("https://sample.invalid".into(), "placeholder".into()));
    let mut ack = vec![];
    for mixed in [false, true] {
        fail();
        assert!(!vault::update(
            &entry,
            pending(),
            mixed,
            std::io::empty(),
            &mut ack
        ));
        assert!(ack.is_empty());
    }
    assert!(vault::update(
        &entry,
        pending(),
        true,
        std::io::empty(),
        &mut ack
    ));
    assert_eq!(ack, [1]);
    assert!(entry.get_password().is_ok());
    assert!(!vault::update(&entry, None, true, Reject(fail), &mut ack));
    assert!(
        vault::rollback_result(None)
            .unwrap_err()
            .to_string()
            .contains("Set the key again")
    );
}

#[tokio::test]
async fn settings_multiline_inline_comments_are_untouched() {
    refuse_layout("review = {\n  claim_ms=42, # keep punctuation,\n  undo_ms=23\n}\n").await;
}

#[tokio::test]
async fn settings_mixed_quoted_and_inline_assignments_are_untouched() {
    refuse_layout("review={claim_ms=42}\n'review.undo_ms'   = 2_3 # old").await;
    refuse_layout("review={undo_ms=23}\n'review.claim_ms'=42").await;
}

#[tokio::test]
async fn settings_multiline_inline_undo_cannot_overlook_a_changed_comment() {
    for text in [
        "review = {\n  undo_ms   = 2_3 # old\n}\n",
        "review = {\r\n  undo_ms   = 2_3, # old\r\n  claim_ms=42\r\n}\r\n",
    ] {
        refuse_layout(text).await;
    }
}

async fn refuse_layout(text: &str) {
    use std::fs;
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("config.toml");
    let m = manager_with_vault(dir.path(), Arc::new(MemoryVault::default())).await;
    let call = |action, input| m.execute(action, "cli".into(), None, input);
    let change = json!({"changes":[{"key":"review.undo_ms","value":73}]});
    // Start the undo case with a supported spelling, then hand-edit only the layout.
    fs::write(&file, "review={undo_ms   = 2_3}").unwrap();
    let id = call(Action::Change, change.clone()).await.unwrap()["id"].clone();
    let later = text
        .replace("2_3", "73")
        .replace("=23", "=73")
        .replace("# old", "# new")
        .replace("\r\n", "\n");
    for (source, action, input) in [
        (later.as_str(), Action::Undo, json!({"id":id})),
        (text, Action::Unset, json!({"setting":"review.undo_ms"})),
        (text, Action::Change, change),
    ] {
        replace_config(&file, source);
        m.reload().await.unwrap();
        let log = m.store.settings_changes().await.unwrap();
        let err = call(action, input).await.unwrap_err().to_string();
        assert!(
            err.contains("review.undo_ms")
                && err.contains("line 1")
                && err.contains("edit config.toml"),
            "{err}"
        );
        assert_eq!(fs::read_to_string(&file).unwrap(), source);
        assert_eq!(m.store.settings_changes().await.unwrap(), log);
    }
}

#[tokio::test]
async fn settings_undo_that_would_move_another_key_names_its_own() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("config.toml");
    std::fs::write(&file, "[review]\n[review.rubric]\na=\"x\"").unwrap();
    let m = manager_with_vault(dir.path(), Arc::new(MemoryVault::default())).await;
    let call = |action, input| m.execute(action, "cli".into(), None, input);
    let set = |changes| call(Action::Change, json!({"changes":changes}));
    let other = "review.undo_ms";
    let batch = json!([{"key":RUBRIC,"value":{"new":"yes"}}, {"key":other,"value":42}]);
    let first = set(batch).await.unwrap()["id"].clone();
    set(json!([{"key":"review.claim_ms","value":93}]))
        .await
        .unwrap();
    let text = std::fs::read_to_string(&file).unwrap();
    let err = call(Action::Undo, json!({"id":first})).await.unwrap_err();
    let err = err.to_string();
    assert!(err.contains(RUBRIC) && !err.contains(other), "{err}");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
}

#[tokio::test]
async fn settings_undo_requires_the_original_assignment_form() {
    use std::fs;
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("config.toml");
    let m = manager_with_vault(dir.path(), Arc::new(MemoryVault::default())).await;
    let call = |action, input| m.execute(action, "cli".into(), None, input);
    for (before, after, reason) in [
        (
            "review={undo_ms=23,claim_ms=42}",
            "review={claim_ms=43}",
            "position",
        ),
        ("'review.undo_ms'=23", "review={claim_ms=42}", "layout"),
        ("review={undo_ms=23}", "[review]\n", "layout"),
    ] {
        fs::write(&file, before).unwrap();
        let id = call(Action::Unset, json!({"setting":"review.undo_ms"}))
            .await
            .unwrap()["id"]
            .clone();
        fs::write(&file, after).unwrap();
        m.reload().await.unwrap();
        let log = m.store.settings_changes().await.unwrap();
        let err = call(Action::Undo, json!({"id":id}))
            .await
            .unwrap_err()
            .to_string();
        assert!(
            err.contains(reason) && err.contains("undo_ms") && err.contains("23"),
            "{err}"
        );
        assert_eq!(fs::read_to_string(&file).unwrap(), after);
        assert_eq!(m.store.settings_changes().await.unwrap(), log);
    }

    // Only an unchanged header at EOF can lose the separator added by set.
    for (header, tail, expected) in [
        ("[review]\n", "", "[review]"),
        ("[review]\n", "claim_ms=42", "[review]\nclaim_ms=42"),
        ("[review] # new\n", "", "[review] # new\n"),
    ] {
        replace_config(&file, "[review]");
        let id = call(
            Action::Change,
            json!({"changes":[{"key":"review.undo_ms","value":73}]}),
        )
        .await
        .unwrap()["id"]
            .clone();
        let changed = fs::read_to_string(&file).unwrap();
        let assignment = changed.strip_prefix("[review]\n").unwrap();
        replace_config(&file, &format!("{header}{assignment}{tail}"));
        call(Action::Undo, json!({"id":id})).await.unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), expected);
    }
}

#[test]
fn settings_undo_never_infers_a_missing_form_from_a_surviving_inline_table() {
    let dir = tempfile::tempdir().unwrap();
    let rest = "review={claim_ms=42}\n";
    let source = format!("{rest}# new note\n");
    let line = "'review.undo_ms'   = 2_3 # old";
    // A pre-fix unset recorded the range but did not distinguish member from line.
    let saved = json!({"":{"review.undo_ms":{
        "lines":[[rest.len(),line]], "value":"2_3", "exact":[],
        "anchor":[rest.len(),rest.len(),blake3::hash(rest.as_bytes()).to_string()]
    }}});
    let result = edit::Staged::new(
        dir.path(),
        Some(source),
        vec![json!({"scope":"","key":"review.undo_ms","new":23})],
        &saved,
        User::parse(dir.path(), &format!("{rest}{line}"))
            .unwrap()
            .user,
    );
    assert!(
        matches!(result,Err(Error::SettingsConflict(msg)) if msg.contains("layout") && msg.contains(line))
    );
}

#[tokio::test]
async fn settings_inline_values_keep_one_line() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("config.toml");
    let m = manager_with_vault(dir.path(), Arc::new(MemoryVault::default())).await;
    let call = |action, input| m.execute(action, "cli".into(), None, input);
    for (text, key, value) in [
        (
            "guidance={instructions=\"short\"}",
            "guidance.instructions",
            json!("multi\nline"),
        ),
        (
            "review={rubric={a=\"x\"}}",
            RUBRIC,
            json!({"a":"multi\nline"}),
        ),
        (
            "editor={command=['old']}",
            "editor.command",
            json!(["edit", "tab\tquote\"\nline\r\n\u{7f}"]),
        ),
        (
            "assistant={inline_defaults={}}",
            "assistant.inline_defaults",
            json!({"selectors":{"a.b":"two\nlines"}}),
        ),
    ] {
        replace_config(&file, text);
        for (action, input) in [
            (
                Action::Change,
                json!({"changes":[{"key":key,"value":value}]}),
            ),
            (Action::Unset, json!({"setting":key})),
        ] {
            let id = call(action, input).await.unwrap()["id"].clone();
            let changed = std::fs::read_to_string(&file).unwrap();
            assert_ne!(changed, text);
            assert!(!changed.contains(['\n', '\r']), "{changed}");
            call(Action::Undo, json!({"id":id})).await.unwrap();
            assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
        }
    }
}

#[tokio::test]
async fn settings_nested_inline_and_quoted_keys_refuse_before_writing() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("config.toml");
    let m = manager_with_vault(dir.path(), Arc::new(MemoryVault::default())).await;
    let call = |action, input| m.execute(action, "cli".into(), None, input);
    let key = "guidance.tools.submit_review";
    // Creating a dotted member inside an inline table would also make undo refuse.
    replace_config(&file, "guidance={}");
    m.reload().await.unwrap();
    let before = m.store.settings_changes().await.unwrap();
    let err = call(
        Action::Change,
        json!({"changes":[{"key":key,"value":"new"}]}),
    )
    .await
    .unwrap_err()
    .to_string();
    assert!(err.contains(key) && err.contains("line 1"), "{err}");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "guidance={}");
    assert_eq!(m.store.settings_changes().await.unwrap(), before);
    for table in ["{}", "{list_reviews='list'}", "{\n}"] {
        for end in ["", "\n"] {
            let assignment = format!("'{key}' = 'old' # keep{end}");
            replace_config(&file, &assignment);
            let id = call(
                Action::Change,
                json!({"changes":[{"key":key,"value":"next"}]}),
            )
            .await
            .unwrap()["id"]
                .clone();
            let source = format!("guidance.tools={table}\n{assignment}");
            let later = source.replace("'old'", "\"next\"");
            for (text, action, input) in [
                (&later, Action::Undo, json!({"id":id})),
                (&source, Action::Unset, json!({"setting":key})),
                (
                    &source,
                    Action::Change,
                    json!({"changes":[{"key":key,"value":"new"}]}),
                ),
            ] {
                replace_config(&file, text);
                m.reload().await.unwrap();
                let log = m.store.settings_changes().await.unwrap();
                let err = call(action, input).await.unwrap_err().to_string();
                assert!(
                    err.contains(key) && err.contains("line 1") && err.contains("edit config.toml"),
                    "{err}"
                );
                assert_eq!(std::fs::read_to_string(&file).unwrap(), *text);
                assert_eq!(m.store.settings_changes().await.unwrap(), log);
            }
        }
    }
}

#[test]
fn settings_undo_cannot_expand_inline_tables_from_an_older_record() {
    let dir = tempfile::tempdir().unwrap();
    let key = "guidance.instructions";
    let saved = json!({"":{key:{"value":"\"\"\"\nmulti\nline\"\"\""}}});
    let expected = User::parse(dir.path(), "guidance.instructions='''multi\nline'''")
        .unwrap()
        .user;
    let result = edit::Staged::new(
        dir.path(),
        Some("guidance={instructions='short'}".into()),
        vec![json!({"scope":"","key":key,"new":"multi\nline"})],
        &saved,
        expected,
    );
    assert!(
        matches!(result, Err(Error::Invalid(msg)) if msg.contains("layout") && msg.contains(key))
    );
}

#[tokio::test]
async fn settings_section_replacement_tracks_the_parent_header() {
    let dir = tempfile::tempdir().unwrap();
    let m = manager_with_vault(dir.path(), Arc::new(MemoryVault::default())).await;
    for (body, header, tail) in [
        ("[review]\n[review.rubric]\na='x'", "[review]\n", ""),
        ("[review.rubric]\na='x'\n[review]", "[review]\n", ""),
        ("[review.rubric]\na='x'", "", ""),
        (
            "[review.rubric]\na='x'\n[review]\nclaim_ms=23 # example # keep",
            "[review]\n",
            "claim_ms=23 # example # keep",
        ),
    ] {
        for bom in ["", "\u{feff}"] {
            for end in ["", "\n"] {
                let rest = if tail.is_empty() {
                    String::new()
                } else {
                    format!("{tail}{end}")
                };
                check_section_replacement(
                    &m,
                    &format!("{bom}{body}{end}"),
                    &format!("{bom}{header}"),
                    &rest,
                )
                .await;
            }
        }
    }
}

#[tokio::test]
async fn settings_section_replacement_after_bom_keeps_the_context() {
    let dir = tempfile::tempdir().unwrap();
    let m = manager_with_vault(dir.path(), Arc::new(MemoryVault::default())).await;
    for (body, rest) in [
        ("[review.rubric]\n# keep\na='x'\n", "# keep\n"),
        ("# keep\n[review.rubric]\na='one'\n", "# keep\n"),
        (
            "review.rubric.a='x'\nreview.claim_ms=23\nreview.rubric.b='y'\n",
            "review.claim_ms=23\n",
        ),
        (
            "review.claim_ms=23\nreview.rubric.a='one'\n",
            "review.claim_ms=23\n",
        ),
    ] {
        check_section_replacement(&m, &format!("\u{feff}{body}"), "\u{feff}", rest).await;
    }
}

async fn check_section_replacement(m: &Arc<Manager>, source: &str, prefix: &str, suffix: &str) {
    let file = m.dir.join("config.toml");
    replace_config(&file, source);
    let call = |action, input| m.execute(action, "cli".into(), None, input);
    let change = call(
        Action::Change,
        json!({"changes":[{"key":RUBRIC,"value":{"new":"yes"}}]}),
    )
    .await
    .unwrap();
    let changed = std::fs::read_to_string(&file).unwrap();
    let (line, rest) = changed
        .strip_prefix(prefix)
        .unwrap()
        .split_once('\n')
        .unwrap();
    assert!(line.contains("rubric"), "{changed:?}");
    assert_eq!(rest, suffix, "{source:?}");
    let undo = call(Action::Undo, json!({"id":change["id"]}))
        .await
        .unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), source);
    if source.ends_with("[review]") {
        // Restoring the assignment must also restore ownership of its separator.
        let redo = call(Action::Undo, json!({"id":undo["id"]})).await.unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), changed);
        call(Action::Undo, json!({"id":redo["id"]})).await.unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), source);
    }
}

#[tokio::test]
async fn window_edits_and_file_rejections_share_the_registry() {
    let dir = tempfile::tempdir().unwrap();
    let m = manager_with_vault(dir.path(), Arc::new(MemoryVault::default())).await;
    let call = |a, input| m.execute(a, "browser:1".into(), None, input);
    let cases = [
        ("review.require_read", "switch", json!(true), json!(1)),
        ("viewer.usage_rows", "number", json!(12), json!(31)),
        (
            "viewer.default_layout",
            "choice",
            json!("split"),
            json!("other"),
        ),
        (BRANCH, "text", json!("dev"), json!("a..b")),
        (COMPARE, "text", json!("origin/dev"), json!("--all")),
        (
            "viewer.added_highlight_color",
            "color",
            json!("coral"),
            json!("var(--blue)"),
        ),
        (PATHS, "list", json!(["src"]), json!(["../src"])),
        (RUBRIC, "json", json!({"tip":"Hello"}), json!({"tip":1})),
        (
            "future.shortcuts",
            "json",
            json!({"jump":"Ctrl+K"}),
            json!(["Ctrl+K"]),
        ),
    ];
    let schema = call(Action::Schema, json!({})).await.unwrap();
    for key in [
        SECRET,
        "viewer.panel_width",
        "viewer.list_height",
        "viewer.split_width",
        "viewer.second_width",
        "viewer.second_height",
        "viewer.note_card_height",
        "viewer.note_card_width",
    ] {
        assert!(
            schema["settings"]
                .as_array()
                .unwrap()
                .iter()
                .any(|s| s["key"] == key && s["control"].is_null())
        );
    }
    let changes = cases
        .iter()
        .map(|(key, _, value, _)| json!({"key":key,"value":value}))
        .collect::<Vec<_>>();
    call(Action::Change, json!({"changes":changes}))
        .await
        .unwrap();
    let modified = call(Action::Find, json!({"modified":true})).await.unwrap();
    for (key, control, value, invalid) in cases {
        let row = modified["settings"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["key"] == key)
            .unwrap();
        assert_eq!(row["control"], control);
        assert_eq!(row["value"], value);
        assert_eq!(row["modified"], true);
        assert!(
            call(
                Action::Change,
                json!({"changes":[{"key":key,"value":invalid}]})
            )
            .await
            .is_err()
        );
        call(Action::Unset, json!({"setting":key})).await.unwrap();
        let reset = call(Action::Find, json!({"keys":[key]})).await.unwrap();
        assert_eq!(reset["settings"][0]["value"], row["default"]);
        assert_eq!(reset["settings"][0]["modified"], false);
    }
    let file = dir.path().join("config.toml");
    std::fs::write(
        &file,
        r#"
        review.require_read = 1
        options.default.blocking = "does-not-exist"
        [viewer]
        aaa = 1
        usage_rows = 99
        code_font = " "
        [repo."/example".review]
        require_read = 2
    "#,
    )
    .unwrap();
    let rows = call(Action::Find, json!({"keys":["review.require_read"]}))
        .await
        .unwrap();
    let reason = "review.require_read accepts true, false";
    assert_eq!(
        rows["settings"][0]["rejected"],
        json!([{"scope":"","value":1,"reason":reason},
            {"scope":"/example","value":2,"reason":reason}])
    );
    let rows = call(
        Action::Find,
        json!({"query":"appearance TYPEFACE code font"}),
    )
    .await
    .unwrap();
    let font = &rows["settings"][0];
    assert_eq!(font["rejected"][0]["value"], " ");
    assert_eq!(font["value"], font["default"]);
    assert!(
        font["accepted"]["choices"]
            .as_array()
            .unwrap()
            .contains(&font["default"])
    );
    // The words the window shows for these.
    for (query, keys) in [
        (
            "coverage advice",
            &[
                "guidance.warnings.range_outside_change",
                "guidance.warnings.unlisted_changes",
            ][..],
        ),
        ("this view shows", &["git.diff_bytes", "git.diff_lines"]),
        ("repository rubric", &[RUBRIC]),
        ("renamed", &["git.similarity"]),
        ("claimed", &["review.claim_ms"]),
        ("changed file unified", &["viewer.default_layout"]),
    ] {
        let rows = call(Action::Find, json!({"query":query})).await.unwrap();
        let rows = rows["settings"].as_array().unwrap();
        let found: Vec<_> = rows
            .iter()
            .map(|row| row["key"].as_str().unwrap())
            .collect();
        assert_eq!(found, keys, "{query}");
    }
    let rows = call(Action::Find, json!({"keys":["options.default.blocking"]}))
        .await
        .unwrap();
    assert_eq!(
        rows["settings"][0]["rejected"][0]["value"],
        "does-not-exist"
    );
    let rows = call(Action::Find, json!({"keys":["viewer.usage_rows"]}))
        .await
        .unwrap();
    assert_eq!(rows["settings"][0]["rejected"][0]["value"], 99);
    assert_eq!(rows["settings"][0]["accepted"]["maximum"], 30);
    // An invalid user-defined set has no previous row in the registry.
    std::fs::write(&file, "options.sets.trial = { bad = 42 }").unwrap();
    let rows = call(Action::Find, json!({"query":"trial"})).await.unwrap();
    let custom = &rows["settings"][0];
    assert_eq!(custom["rejected"][0]["value"], json!({"bad":42}));
    assert_ne!(custom["label"], REGISTRY["options.sets.seen"].label);
    assert!(rows["file_error"].is_null());
    std::fs::write(&file, "assistant.api_key = 'hidden-value'").unwrap();
    let rows = call(Action::Find, json!({})).await.unwrap();
    assert!(rows["warnings"].to_string().contains("not allowed"));
    assert!(!rows.to_string().contains("hidden-value"));
    assert!(
        rows["settings"]
            .as_array()
            .unwrap()
            .iter()
            .all(|s| s.get("rejected").is_none())
    );
}

// Each of these used to be hidden by the next problem in the file, or told only
// by the general file error.
#[tokio::test]
async fn every_rejected_file_value_names_its_setting_and_reason() {
    let dir = tempfile::tempdir().unwrap();
    let m = manager_with_vault(dir.path(), Arc::new(MemoryVault::default())).await;
    std::fs::write(
        dir.path().join("config.toml"),
        r#"
        options.default.blocking = "missing"
        guidance.guidelines = { markdown = "absent.md" }
        review.undo_ms = 14
        "review.undo_ms" = 15
        repo.invalid = false
        [repo."relative".review]
        require_read = true
        [repo."/example".viewer]
        usage_rows = 12
    "#,
    )
    .unwrap();
    for (key, scope, value, reason) in [
        (
            "options.default.blocking",
            "",
            json!("missing"),
            "available option set",
        ),
        (
            GUIDELINES,
            "",
            json!({"markdown":"absent.md"}),
            "absent.md: it does not exist",
        ),
        ("review.undo_ms", "", json!(15), "set twice"),
        ("viewer.usage_rows", "/example", json!(12), "one repository"),
    ] {
        let rows = m
            .execute(
                Action::Find,
                "browser:1".into(),
                None,
                json!({"keys":[key]}),
            )
            .await
            .unwrap();
        let rejected = &rows["settings"][0]["rejected"];
        assert_eq!(rejected.as_array().unwrap().len(), 1, "{key}");
        assert_eq!(rejected[0]["scope"], scope);
        assert_eq!(rejected[0]["value"], value);
        assert!(rejected[0]["reason"].as_str().unwrap().contains(reason));
    }
    // By itself, and with a good path.
    for text in ["repo = false", "repo.\"/one\" = false"] {
        std::fs::write(dir.path().join("config.toml"), text).unwrap();
        let rows = m.execute(Action::Find, "browser:1".into(), None, json!({}));
        let rows = rows.await.unwrap();
        assert!(rows["warnings"].to_string().contains("needs a table"));
    }
}

// The warning names no value, but for a shortcut's key. Only the row of a setting
// that is declared and not secret has the value that was refused.
#[tokio::test]
async fn a_line_without_effect_is_named_and_the_rest_of_the_file_counts() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("config.toml");
    let m = manager_with_vault(dir.path(), Arc::new(MemoryVault::default())).await;
    let ask = |action, input| m.execute(action, "cli".into(), None, input);
    for (n, (text, problems)) in [
        (
            "review.undo_mss = 'hidden'",
            &["line 1: review.undo_mss is not a setting. The line has no effect. Did you mean review.undo_ms?"][..],
        ),
        (
            "review.requird_read = true",
            &["The line has no effect. Did you mean review.require_read?"],
        ),
        (
            "aa = 'hidden'\n[repo.\"/one\"]\nviewer.zz = 'hidden'\nreview.require_read = 'hidden'",
            &[
                "line 1: aa is not a setting. The line has no effect. Look for it",
                "line 3: [repo.\"/one\"] viewer.zz is not a setting",
                "line 4: [repo.\"/one\"] review.require_read accepts true, false. The line has no effect.",
            ],
        ),
        // A repository's section cannot have a global setting, whatever its spelling.
        (
            "[repo.\"/one\"]\nviewer.usage_row = 5",
            &["The line has no effect. Look for it"],
        ),
        ("\"a\\nb\" = 1", &["a\\nb is not a setting"]),
        ("aa = 1979-05-27", &["aa is not a setting"]),
        ("viewer = 'hidden'", &["viewer is not a setting"]),
        ("[review.require_read]\non = 'hidden'", &["line 1: review.require_read accepts"]),
        (
            "review.require_read = true\n'review.require_read' = false",
            &["line 2: review.require_read is set twice"],
        ),
        (
            "assistant.api_key = 'hidden'",
            &["assistant.api_key is not allowed"],
        ),
        ("viewer.diff_signs = true", &["no longer a setting"]),
        (
            "shortcuts.settings = ['g', 'wrong-x']",
            &["shortcuts.settings: \"wrong-x\" is not a key"],
        ),
        (
            "guidance.instructions = { markdown = 'no.md' }",
            &["no.md: it does not exist"],
        ),
        (
            "options.default.blocking = 'hidden'\n[repo.\"/one\"]\noptions.default.non_blocking = 'hidden'",
            &[
                "line 1: options.default.blocking needs an available option set",
                "line 3: [repo.\"/one\"] options.default.non_blocking needs an available option set",
            ],
        ),
        (
            "\n[repo.\"one\"]\nreview.require_read = true",
            &["line 2: [repo.\"one\"] needs the absolute path"],
        ),
    ]
    .into_iter()
    .enumerate()
    {
        // The settings before and after the line have their effect.
        let text = format!("review.undo_ms = {n}\n{text}\n[repo.\"/two\"]\nreview.require_read = true");
        std::fs::write(&file, &text).unwrap();
        let read = ask(Action::Find, json!({"keys":["review.undo_ms"]}));
        let read = read.await.unwrap();
        assert_eq!(read["settings"][0]["value"], n, "{read}");
        assert_eq!(at(&m.snapshot().0, "/two", "review.require_read"), true);
        assert!(read["file_error"].is_null(), "{read}");
        let shown = read["warnings"].as_array().unwrap();
        assert_eq!(shown.len(), problems.len(), "{read}");
        for (warning, part) in shown.iter().zip(problems) {
            // One line comes before the text above.
            let mut part = (*part).to_owned();
            for line in (1..5).rev() {
                part = part.replace(&format!("line {line}:"), &format!("line {}:", line + 1));
            }
            let message = warning["message"].as_str().unwrap();
            assert!(message.contains(&part), "{part}: {message}");
        }
        assert!(!read.to_string().contains("hidden"), "{read}");
        // Another setting can still change, and nothing else in the file does.
        let change = json!({"changes":[{"key":"review.claim_ms","value":99}]});
        let changed = ask(Action::Change, change).await.unwrap();
        assert_eq!(changed["changes"].as_array().unwrap().len(), 1);
        assert_eq!(changed["warnings"].as_array().unwrap().len(), shown.len());
        let now = std::fs::read_to_string(&file).unwrap();
        assert_eq!(now.replacen("review.claim_ms = 99\n", "", 1), text);
        let undone = ask(Action::Undo, json!({})).await.unwrap();
        assert_eq!(undone["warnings"], read["warnings"]);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
    }
    let log = m.store.settings_changes().await.unwrap();
    for change in log.iter().flat_map(|e| e["changes"].as_array().unwrap()) {
        assert!(declaration(change["key"].as_str().unwrap()).is_ok());
    }
    // A file for something else does not fill the answer.
    let many: String = (0..30).map(|i| format!("other.x{i} = 1\n")).collect();
    std::fs::write(&file, many).unwrap();
    let read = ask(Action::Find, json!({})).await.unwrap();
    let shown = read["warnings"].as_array().unwrap();
    assert_eq!(shown.len(), 21);
    assert!(shown[20]["message"].as_str().unwrap().contains("10 more"));
}

#[tokio::test]
async fn a_file_that_is_not_toml_is_refused_with_its_line() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("config.toml");
    std::fs::write(&file, "review.undo_ms = 77").unwrap();
    let m = manager_with_vault(dir.path(), Arc::new(MemoryVault::default())).await;
    let ask = |action, input| m.execute(action, "cli".into(), None, input);
    for (text, problem) in [
        ("\nreview.undo_ms = hidden", "line 2 is not valid TOML"),
        (
            "review.undo_ms = 1\n\nreview.undo_ms = 2",
            "line 3 sets a key",
        ),
        (
            "viewer.wrap_lines = true\n\n[viewer]\n# Mine\nopen_summary = true",
            "line 3 sets a key or table that the file already has. Instead of [viewer], write its lines beside those above, with the whole name: viewer.open_summary = true. Correct",
        ),
        (
            "assistant.model = 'a'\n[assistant]\naddress = 'hidden'",
            "whole name: assistant.address = ….",
        ),
        ("[viewer]\n[viewer]\ntab_width = 2", "already has. Correct"),
        (
            "viewer.tab_width = 4\n[viewer]\nwrap_lines = true\ntab_width = 2",
            "already has. Correct",
        ),
    ] {
        std::fs::write(&file, text).unwrap();
        let read = ask(Action::Find, json!({"keys":["review.undo_ms"]}));
        let read = read.await.unwrap();
        assert_eq!(read["settings"][0]["value"], 77);
        let shown = read["file_error"].as_str().unwrap();
        for part in [file.to_str().unwrap(), "Correct the file", problem] {
            assert!(shown.contains(part), "{part}: {shown}");
        }
        assert!(!shown.contains("hidden"), "{shown}");
        let change = json!({"changes":[{"key":"review.claim_ms","value":99}]});
        let refused = ask(Action::Change, change).await.unwrap_err().to_string();
        assert_eq!(shown, refused);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
    }
}

#[tokio::test]
async fn a_value_without_effect_can_be_corrected_and_undo_puts_its_text_back() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("config.toml");
    let m = manager_with_vault(dir.path(), Arc::new(MemoryVault::default())).await;
    let ask = |action, input| m.execute(action, "cli".into(), None, input);
    let set = |key, value| {
        ask(
            Action::Change,
            json!({"changes":[{"key":key,"value":value}]}),
        )
    };
    for (text, after) in [
        (
            "[review]\nundo_ms = 'soon' # mine\nundo_mss = 1\n",
            "[review]\nundo_ms = 5 # mine\nundo_mss = 1\n",
        ),
        (
            "[review.undo_ms]\nx = 1\n[review]\nzz = 1\n",
            "[review]\nundo_ms = 5\nzz = 1\n",
        ),
    ] {
        replace_config(&file, text);
        assert_eq!(
            set("review.undo_ms", json!(5)).await.unwrap()["changes"][0]["new"],
            5
        );
        assert_eq!(std::fs::read_to_string(&file).unwrap(), after);
        let undone = ask(Action::Undo, json!({})).await.unwrap();
        assert_eq!(undone["warnings"].as_array().unwrap().len(), 2, "{undone}");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
        assert!(at(&m.snapshot().0, "", "review.undo_ms").is_null());
    }
    // A default whose option set is not there has its effect once the set is.
    replace_config(&file, "options.default.blocking = 'mine'\n");
    m.reload().await.unwrap();
    let options = REGISTRY["options.sets.seen"].default.clone();
    let added = set("options.sets.mine", options).await.unwrap();
    assert!(added["warnings"].is_null(), "{added}");
    assert_eq!(m.snapshot().text("options.default.blocking"), "mine");
}

// A newer version's file, read by this one and then by the newer one again.
#[tokio::test]
async fn a_setting_of_a_newer_version_stays_in_the_file_and_the_history() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Arc::new(MemoryVault::default());
    let file = dir.path().join("config.toml");
    let text = "[viewer]\nnewer = 'x' # mine\nusage_rows = 12\n";
    std::fs::write(&file, text).unwrap();
    let m = manager_with_vault(dir.path(), vault.clone()).await;
    let change = |key, new| json!({"scope":"","key":key,"old":null,"new":new,"restart":false});
    let data = json!({"changes":[change("viewer.newer", "x")],"restart":false,"undo_of":null});
    m.store
        .apply_settings(m.snapshot().runtime(), Some(("browser:1".into(), data)))
        .await
        .unwrap();
    close(m).await;
    let m = manager_with_vault(dir.path(), vault).await;
    let input = json!({"setting":"viewer.usage_rows"});
    m.execute(Action::Unset, "cli".into(), None, input)
        .await
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "[viewer]\nnewer = 'x' # mine\n"
    );
    let log = m.store.settings_changes().await.unwrap();
    let newer = |e: &&Value| e["changes"].to_string().contains("viewer.newer");
    assert_eq!(log.iter().filter(newer).count(), 1);
}

const ONE: &str = "https://one.invalid";

// A manager with an address and a key, and what is then in the file.
async fn with_saved_key(dir: &Path, vault: Arc<MemoryVault>) -> (Arc<Manager>, String) {
    let m = manager_with_vault(dir, vault).await;
    let input = json!({"changes":[{"key":ADDRESS,"value":ONE},{"key":SECRET,"value":"k"}]});
    m.execute(Action::Change, "cli".into(), None, input)
        .await
        .unwrap();
    let text = std::fs::read_to_string(dir.join("config.toml")).unwrap();
    assert_eq!(text, format!("assistant.address = \"{ONE}\"\n"));
    (m, text)
}

#[tokio::test]
async fn no_mistake_in_the_file_deletes_the_saved_key() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Arc::new(MemoryVault::default());
    let (mut m, good) = with_saved_key(dir.path(), vault.clone()).await;
    let file = dir.path().join("config.toml");
    let one = |text: &str| text.replace("ONE", &format!("'{ONE}'"));
    let detached = |m: &Manager| {
        assert_eq!(
            at(&m.snapshot().0, "", SECRET).is_null(),
            vault.credential.lock().unwrap().is_none()
        );
        at(&m.snapshot().0, "", SECRET).is_null()
    };
    for bad in [
        format!("[review]\n{good}"),
        format!("[viewer]\n{good}"),
        format!("[repo.\"/x\"]\n{good}"),
        one("assistant = ONE"),
        one("[[assistant]]\naddress = ONE"),
        one("assistant.url = ONE"),
        one("[ai]\naddress = ONE"),
        one("address = ONE"),
        one("assistant.adress = ONE"),
        one("[asistant]\naddress = ONE"),
        one("assistant.address = [ONE]"),
        one("assistant.address.url = ONE"),
        // The line is gone, and another one has a mistake.
        "review.undo_mss = 1\n".into(),
        // Not TOML.
        format!("assistant.address = {ONE}\n"),
        format!("[review\n{good}"),
    ] {
        replace_config(&file, &bad);
        let _ = m.reload().await;
        for _ in 0..2 {
            assert!(!detached(&m), "{bad}");
            assert_eq!(m.snapshot().text(ADDRESS), ONE, "{bad}");
            close(m).await;
            m = manager_with_vault(dir.path(), vault.clone()).await;
        }
        assert_eq!(std::fs::read_to_string(&file).unwrap(), bad);
    }
    // Another setting can still change beside a mistake.
    replace_config(&file, &format!("[review]\n{good}"));
    let input = json!({"changes":[{"key":"review.undo_ms","value":5}]});
    m.execute(Action::Change, "cli".into(), None, input)
        .await
        .unwrap();
    assert!(!detached(&m));
    // A file without a mistake says that the address was removed.
    replace_config(&file, "[review]\nundo_ms = 5\n");
    m.reload().await.unwrap();
    m.cleanup_detached_key(m.writer.lock().await).await.unwrap();
    assert!(detached(&m));
    assert_eq!(m.snapshot().text(ADDRESS), "");
}

#[tokio::test]
async fn a_key_is_not_saved_for_an_address_that_the_file_does_not_say() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Arc::new(MemoryVault::default());
    let (m, good) = with_saved_key(dir.path(), vault.clone()).await;
    let file = dir.path().join("config.toml");
    let set = |changes| {
        let input = json!({ "changes": changes });
        m.execute(Action::Change, "cli".into(), None, input)
    };
    let bad = "\nassistant.adress = 'https://two.invalid'\n";
    replace_config(&file, bad);
    let key = json!({"key":SECRET,"value":"new"});
    let refused = set(json!([key])).await.unwrap_err().to_string();
    assert!(
        refused.contains("Correct line 2 (assistant.adress)"),
        "{refused}"
    );
    let saved = || vault.credential.lock().unwrap().clone().unwrap();
    assert_eq!(saved(), (ONE.into(), "k".into()));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), bad);
    // With the address it says both, also when that is the one in use.
    set(json!([key, {"key":ADDRESS,"value":ONE}]))
        .await
        .unwrap();
    assert_eq!(saved(), (ONE.into(), "new".into()));
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        format!("{good}{bad}")
    );
}

#[tokio::test]
async fn setting_the_kept_address_writes_it_and_keeps_the_key() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Arc::new(MemoryVault::default());
    let (m, good) = with_saved_key(dir.path(), vault.clone()).await;
    let file = dir.path().join("config.toml");
    let ask = |action, input| m.execute(action, "browser:1".into(), None, input);
    let input = json!({"changes":[{"key":ADDRESS,"value":ONE}]});
    let row = || async {
        let found = ask(Action::Find, json!({"keys":[ADDRESS]})).await.unwrap();
        found["settings"][0].clone()
    };
    let captured = format!("[review]\n{good}");
    for (bad, after) in [
        ("assistant.address = 1\n", good.clone()),
        (&captured, format!("{good}{captured}")),
    ] {
        replace_config(&file, bad);
        assert_eq!(row().await["kept"], true);
        let saved = ask(Action::Change, input.clone()).await.unwrap();
        assert_eq!(saved["changes"].as_array().unwrap().len(), 1, "{saved}");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), after);
        assert!(row().await["kept"].is_null());
        // Once it is there, the same address is no change.
        let again = ask(Action::Change, input.clone()).await.unwrap();
        assert_eq!(again["id"], 0);
        // Undo would take the address away, and the key with it.
        assert!(ask(Action::Undo, json!({})).await.is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), after);
        assert_eq!(at(&m.snapshot().0, "", SECRET), true);
        assert!(vault.credential.lock().unwrap().is_some());
    }
}

// The window reads the settings again when it hears of a change.
#[tokio::test]
async fn correcting_one_of_two_unknown_settings_is_announced() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("config.toml");
    let m = manager_with_vault(dir.path(), Arc::new(MemoryVault::default())).await;
    let mut seen = 0;
    for text in ["aa = 1\nbb = 2", "bb = 2"] {
        std::fs::write(&file, text).unwrap();
        m.reload().await.unwrap();
        let events = m.store.settings_events(seen, Duration::ZERO).await.unwrap();
        seen = events.last().expect(text)["id"].as_i64().unwrap();
    }
}

#[tokio::test]
async fn a_settings_file_that_cannot_be_read_or_saved_is_named() {
    use std::{fs, os::unix::fs::PermissionsExt};
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("settings");
    fs::create_dir(&dir).unwrap();
    let file = dir.join("config.toml");
    let vault = Arc::new(MemoryVault::default());
    let objects = Arc::new(rvw_git::DirectoryStore::new(root.path().join("objects")).unwrap());
    let database = root.path().join("reviews.sqlite");
    let code = Arc::new(Code::new(objects));
    let m = Manager::open_with(
        dir.clone(),
        database,
        code,
        Default::default(),
        vault,
        Arc::new(Vec::new),
    );
    let m = m.await.unwrap();
    let set = async || {
        let input = json!({"changes":[{"key":"review.claim_ms","value":99}]});
        let result = m.execute(Action::Change, "cli".into(), None, input).await;
        result.unwrap_err().to_string()
    };
    let named = |text: &str, path: &Path, reason: &str| {
        assert!(
            text.contains(path.to_str().unwrap()) && text.contains(reason),
            "{text}"
        );
    };
    fs::write(&file, b"review.undo_ms = 7 # \xff").unwrap();
    named(&set().await, &file, "not UTF-8");
    fs::remove_file(&file).unwrap();
    fs::create_dir(&file).unwrap();
    named(&set().await, &file, "is a directory");
    fs::remove_dir(&file).unwrap();
    let mode =
        |path: &Path, mode| fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    fs::write(&file, "review.undo_ms = 7").unwrap();
    mode(&file, 0);
    // Root can read it all the same.
    if fs::read(&file).is_err() {
        named(&set().await, &file, "Cannot read");
        mode(&file, 0o600);
        mode(&dir, 0o500);
        named(&set().await, &file, "Cannot save");
        mode(&dir, 0o700);
        // Some file systems, such as older tmpfs, have no user attributes.
        if cfg!(target_os = "linux") && xattr::set(&file, "user.example", b"1").is_ok() {
            mode(&file, 0o400);
            named(
                &set().await,
                &file,
                "extended attributes could not be copied",
            );
        }
    }
    fs::remove_dir_all(&dir).unwrap();
    std::os::unix::fs::symlink(root.path().join("gone"), &dir).unwrap();
    named(&set().await, &dir, "broken link");
}

#[tokio::test]
async fn a_global_row_counts_the_repositories_that_override_it() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("config.toml"),
        "review.require_read = false\n[repo.\"/one\".review]\nrequire_read = true\n",
    )
    .unwrap();
    let m = manager_with_vault(dir.path(), Arc::new(MemoryVault::default())).await;
    let keys = json!({"keys":["review.require_blocking", "review.require_read"]});
    let rows = m
        .execute(Action::Find, "browser:1".into(), None, keys)
        .await
        .unwrap();
    assert_eq!(rows["settings"][0]["overrides"], 0);
    assert_eq!(rows["settings"][1]["overrides"], 1);
    let find = json!({"query":"review.require_"});
    let short = m.execute(Action::Find, "agent:a".into(), None, find);
    let short = short.await.unwrap();
    assert!(short["settings"][0].get("overrides").is_none());
    assert_eq!(short["settings"][1]["overrides"], 1);
}

#[test]
fn a_new_list_does_not_inherit_path_restrictions() {
    let mut list = REGISTRY[PATHS].clone();
    list.key = "shortcuts.search".into();
    list.check(&json!(["/", "Ctrl+K"])).unwrap();
    assert!(list.check(&json!(["/", 1])).is_err());
}

#[tokio::test]
async fn shortcuts_are_written_one_way_and_a_wrong_key_says_why() {
    let dir = tempfile::tempdir().unwrap();
    let m = manager_with_vault(dir.path(), Arc::new(MemoryVault::default())).await;
    let name = "shortcuts.next_item";
    let set = |value: Value| {
        m.execute(
            Action::Change,
            "command_line".into(),
            None,
            json!({"changes":[{"key":name,"value":value}]}),
        )
    };
    for (written, saved) in [
        (json!([]), json!([])),
        (json!(["n", "N", "Shift-n"]), json!(["n", "Shift-n"])),
        (json!(["cmd+shift+ALT+K"]), json!(["Alt-Ctrl-Shift-k"])),
        (
            json!(["Ctrl--", "ctrl++", "-"]),
            json!(["Ctrl--", "Ctrl-+", "-"]),
        ),
        (
            json!(["shift-space", "Esc", "f12"]),
            json!(["Shift-Space", "Escape", "F12"]),
        ),
        (
            json!(["Alt-↑", "pgdn", "é"]),
            json!(["Alt-ArrowUp", "PageDown", "é"]),
        ),
    ] {
        set(written).await.unwrap();
        assert_eq!(m.snapshot().value(name), saved);
    }
    for (value, why) in [
        (json!("n"), "a list of keys"),
        (json!([1]), "a list of keys"),
        (json!([""]), "no key to press"),
        (json!(["Ctrl-"]), "no key to press"),
        (json!(["Ctrl-Shift"]), "no key to press"),
        (json!(["Tab"]), "Tab moves between controls"),
        (json!(["Shift-/"]), "the character that Shift types"),
        (json!(["Ctrl-Foo"]), "\"Ctrl-Foo\" is not a key"),
        (json!(["F25"]), "is not a key"),
        (json!(["j k"]), "is not a key"),
    ] {
        let error = set(value).await.unwrap_err().to_string();
        assert!(error.contains(why) && error.contains(name), "{error}");
    }
    for d in REGISTRY.values().filter(|d| d.control == Some("shortcut")) {
        let mut value = d.default.clone();
        shortcuts::tidy(&d.key, &mut value).unwrap();
        assert_eq!(value, d.default, "{}", d.key);
        assert!(d.scope == "global" && !d.repository_file);
    }
    let file = dir.path().join("config.toml");
    std::fs::write(&file, "shortcuts.next_item = ['ctrl+n']\n").unwrap();
    m.reload().await.unwrap();
    assert_eq!(m.snapshot().value(name), json!(["Ctrl-n"]));
    std::fs::write(&file, "shortcuts.next_item = ['Tab']\n").unwrap();
    m.reload().await.unwrap();
    let rows = m.diagnostics.lock().unwrap().rejected();
    let error = rows[name][0]["reason"].as_str().unwrap();
    assert!(error.contains("Tab moves"), "{error}");
    assert_eq!(m.snapshot().value(name), REGISTRY[name].default);
}

#[tokio::test]
async fn the_stylesheet_is_a_file_of_its_own() {
    use std::{fs, os::unix::fs::symlink};
    let dir = tempfile::tempdir().unwrap();
    let managed = tempfile::tempdir().unwrap();
    let target = managed.path().join("mine.css");
    fs::write(&target, "a{}").unwrap();
    symlink(&target, dir.path().join("style.css")).unwrap();
    let config = dir.path().join("config.toml");
    let m = manager_with_vault(dir.path(), Arc::new(MemoryVault::default())).await;
    let text = || m.snapshot().text(STYLESHEET);
    let call = |action, input| m.execute(action, "browser:1".into(), None, input);
    let set = |value: &str| {
        call(
            Action::Change,
            json!({"changes":[{"key":STYLESHEET,"value":value}]}),
        )
    };
    assert_eq!(text(), "a{}");

    // A change goes to the file the link names, and Undo puts the text back.
    let saved = set("b{}\n").await.unwrap();
    assert_eq!(fs::read_to_string(&target).unwrap(), "b{}\n");
    assert!(!config.exists());
    call(Action::Undo, json!({"id":saved["id"]})).await.unwrap();
    assert_eq!(fs::read_to_string(&target).unwrap(), "a{}");
    fs::write(&target, "c{}").unwrap();
    m.reload().await.unwrap();
    assert_eq!(text(), "c{}");
    // An empty text is no text, so it does not come back as a change to the file.
    let id = set("").await.unwrap()["id"].as_i64().unwrap();
    assert_eq!(fs::read_to_string(&target).unwrap(), "");
    m.reload().await.unwrap();
    assert_eq!(m.snapshot().revision(STYLESHEET), id);

    // Text that cannot be read stays in the file, and the last text in use.
    set("d{}").await.unwrap();
    for (bytes, reason, refusal) in [
        (b"\xff{}".to_vec(), "UTF-8", "Cannot read style.css"),
        (
            vec![b' '; STYLESHEET_BYTES + 1],
            "256 KiB",
            "style.css changed",
        ),
    ] {
        fs::write(&target, &bytes).unwrap();
        m.reload().await.unwrap();
        let rows = call(Action::Find, json!({"keys":[STYLESHEET]}))
            .await
            .unwrap();
        let row = &rows["settings"][0];
        assert_eq!(row["value"], "d{}");
        assert_eq!(row["rejected"][0]["file"], "style.css");
        let shown = row["rejected"][0]["reason"].as_str().unwrap();
        assert!(shown.contains(reason), "{shown}");
        assert!(rows["file_error"].is_null());
        let error = set("e{}").await.unwrap_err().to_string();
        assert!(error.contains(refusal), "{error}");
        assert_eq!(fs::read(&target).unwrap(), bytes);
    }
    fs::write(&target, "d{}").unwrap();
    call(
        Action::Change,
        json!({"changes":[{"key":"viewer.stylesheet_enabled","value":false},
            {"key":STYLESHEET,"value":"f{}"}]}),
    )
    .await
    .unwrap();
    assert_eq!(fs::read_to_string(&target).unwrap(), "f{}");
    assert!(!fs::read_to_string(&config).unwrap().contains("f{}"));

    let parsed = User::parse(dir.path(), "viewer.stylesheet = 'a{}'").unwrap();
    assert!(parsed.user == User::default() && parsed.problems.len() == 1);
    let files = rvw_git::ProjectFiles {
        contents: BTreeMap::from([(
            ".review-master/config.toml",
            "[viewer]\nstylesheet = 'a{}'\nstylesheet_enabled = true\n".to_owned(),
        )]),
        ..Default::default()
    };
    let project = Project::from_files("/r".into(), "", &User::default(), files).unwrap();
    assert!(project.values.is_empty());
    assert_eq!(project.warnings.len(), 2);
}

#[tokio::test]
async fn a_batch_with_the_stylesheet_applies_whole_or_not_at_all() {
    use std::fs;
    let dir = tempfile::tempdir().unwrap();
    let vault = Arc::new(MemoryVault::default());
    let m = manager_with_vault(dir.path(), vault.clone()).await;
    let [config, css] = ["config.toml", "style.css"].map(|name| dir.path().join(name));
    let set = |changes| {
        m.execute(
            Action::Change,
            "cli".into(),
            None,
            json!({"changes":changes}),
        )
    };
    let read = || [&config, &css].map(|file| fs::read_to_string(file).ok());

    // Whichever file changed in the meantime, the other keeps what it had.
    let changes = [
        json!({"scope":"","key":"review.undo_ms","old":null,"new":42}),
        json!({"scope":"","key":STYLESHEET,"old":null,"new":"b{}"}),
    ];
    let mut user = User::default();
    put(&mut user, "", "review.undo_ms", json!(42));
    for base in [None, Some("# mine\n".to_owned())] {
        if let Some(text) = &base {
            fs::write(&config, text).unwrap();
        }
        for (changed, text) in [(&css, "c{}"), (&config, "# later\n")] {
            let staged = edit::Staged::new(
                dir.path(),
                base.clone(),
                changes.to_vec(),
                &Value::Null,
                user.clone(),
            )
            .unwrap();
            let before = read();
            fs::write(changed, text).unwrap();
            let after = read();
            assert!(staged.publish(dir.path()).is_err());
            assert_eq!(read(), after);
            match &before[(changed == &css) as usize] {
                Some(text) => fs::write(changed, text).unwrap(),
                None => fs::remove_file(changed).unwrap(),
            }
        }
    }

    // Undoing the first step leaves a file that is no longer the one it wrote.
    let config_file = layers::CONFIG_FILE;
    let undo = || edit::put_back(dir.path(), config_file, None, "ours".into());
    fs::write(&config, "theirs").unwrap();
    assert!(undo().is_err());
    assert_eq!(read()[0].as_deref(), Some("theirs"));
    let elsewhere = dir.path().join("elsewhere.toml");
    fs::rename(&config, &elsewhere).unwrap();
    fs::write(&elsewhere, "ours").unwrap();
    std::os::unix::fs::symlink(&elsewhere, &config).unwrap();
    assert!(undo().is_err());
    assert_eq!(read()[0].as_deref(), Some("ours"));
    fs::remove_file(&config).unwrap();

    // A refused key, and a file that changes while the keyring is asked.
    m.reload().await.unwrap();
    set(json!([{"key":STYLESHEET,"value":"a{}"},
        {"key":"viewer.stylesheet_enabled","value":true}]))
    .await
    .unwrap();
    let log = m.store.settings_changes().await.unwrap().len();
    let with_key = || {
        set(json!([
            {"key":ADDRESS, "value":"https://one.invalid"},
            {"key":SECRET, "value":"test-value"},
            {"key":STYLESHEET, "value":"b{}"}
        ]))
    };
    vault.unavailable.store(true, Ordering::Relaxed);
    let before = read();
    assert!(with_key().await.is_err());
    assert_eq!(read(), before);
    vault.unavailable.store(false, Ordering::Relaxed);
    *vault.edit.lock().unwrap() = Some(config.clone());
    assert!(with_key().await.is_err());
    assert_eq!(read()[1], before[1]);
    assert!(vault.credential.lock().unwrap().is_none());
    assert_eq!(m.store.settings_changes().await.unwrap().len(), log);
    m.reload().await.unwrap();
    with_key().await.unwrap();
    assert_eq!(read()[1].as_deref(), Some("b{}"));
}

#[tokio::test]
async fn a_stylesheet_is_never_the_configuration_file() {
    use std::{fs, os::unix::fs::symlink};
    type Link = fn(&Path, &Path) -> std::io::Result<()>;
    let links: [(Link, bool); 3] = [
        (|a, b| symlink(a, b), false),
        (|a, b| symlink(a, b), true),
        (|a, b| fs::hard_link(a, b), false),
    ];
    for (link, reverse) in links {
        let dir = tempfile::tempdir().unwrap();
        let mut files = ["config.toml", "style.css"].map(|name| dir.path().join(name));
        if reverse {
            files.reverse();
        }
        let text = "review.undo_ms=42\n";
        fs::write(&files[0], text).unwrap();
        link(&files[0], &files[1]).unwrap();
        let m = manager_with_vault(dir.path(), Arc::new(MemoryVault::default())).await;
        assert_eq!(at(&m.snapshot().0, "", "review.undo_ms"), 42);
        assert_eq!(m.snapshot().text(STYLESHEET), "");
        let error = m
            .execute(
                Action::Change,
                "cli".into(),
                None,
                json!({"changes":[{"key":STYLESHEET,"value":"b{}"}]}),
            )
            .await
            .unwrap_err()
            .to_string();
        assert!(error.contains("are the same file"), "{error}");
        assert_eq!(fs::read_to_string(&files[0]).unwrap(), text);
    }
}

#[tokio::test]
async fn an_agent_gets_short_settings_until_it_names_one() {
    let dir = tempfile::tempdir().unwrap();
    let m = manager_with_vault(dir.path(), Arc::new(MemoryVault::default())).await;
    let ask = |by: &str, input| m.execute(Action::Find, by.into(), None, input);
    let long = "é".repeat(81);
    std::fs::write(
        dir.path().join("config.toml"),
        format!("guidance.custom_instructions = '{long}'\nviewer.usage_rows = 99\n"),
    )
    .unwrap();

    let all = ask("agent:a", json!({})).await.unwrap();
    assert!(all["groups"]["Shortcuts"].as_u64().unwrap() > 9);
    assert_eq!(all["rejected"], json!(["viewer.usage_rows"]));
    assert_eq!(all["warnings"].as_array().unwrap().len(), 1);
    assert!(all.to_string().len() < 2000, "{all}");
    // The window draws every field from this answer.
    let window = ask("browser:1", json!({})).await.unwrap();
    let rows = window["settings"].as_array().unwrap();
    assert!(rows.iter().all(|s| s["group"].is_string()));

    std::fs::write(
        dir.path().join("config.toml"),
        format!("guidance.custom_instructions = '{long}'\n"),
    )
    .unwrap();
    let changed = ask("agent:a", json!({"modified":true})).await.unwrap();
    assert_eq!(
        changed["settings"],
        json!([{"key":STANDING,"label":REGISTRY[STANDING].label,
            "value_start":"é".repeat(80),"layer":"user"}])
    );

    // A refused value says when it is only for one repository. It has no effect,
    // so the setting is not a modified one.
    std::fs::write(
        dir.path().join("config.toml"),
        "viewer.usage_rows = 99\n[repo.\"/one\"]\nviewer.tab_width = 99\n",
    )
    .unwrap();
    let changed = ask("agent:a", json!({"modified":true})).await.unwrap();
    assert_eq!(changed["settings"], json!([]));
    assert_eq!(changed["warnings"].as_array().unwrap().len(), 2);
    let refused = ask("agent:a", json!({"query":"viewer."})).await.unwrap();
    let reason = |key: &str| {
        let rows = refused["settings"].as_array().unwrap();
        let row = rows.iter().find(|s| s["key"] == key).unwrap();
        row["rejected"][0].as_str().unwrap()
    };
    let one = reason("viewer.tab_width");
    assert!(one.starts_with("For the repository /one: viewer.tab_width accepts "));
    assert!(reason("viewer.usage_rows").starts_with("viewer.usage_rows accepts "));
    std::fs::write(
        dir.path().join("config.toml"),
        format!("guidance.custom_instructions = '{long}'\n"),
    )
    .unwrap();
    let named = ask("agent:a", json!({"keys":[STANDING]})).await.unwrap();
    assert_eq!(named["settings"][0]["value"], json!(long));
    assert!(named["settings"][0]["accepted"].is_string());
}

#[tokio::test]
async fn a_key_finds_the_command_it_is_bound_to() {
    let dir = tempfile::tempdir().unwrap();
    let m = manager_with_vault(dir.path(), Arc::new(MemoryVault::default())).await;
    std::fs::write(
        dir.path().join("config.toml"),
        "shortcuts.next_item = ['Alt-Ctrl-p', 'é']\nshortcuts.previous_item = ['Ctrl-PageDown']\n",
    )
    .unwrap();
    for (query, found) in [
        ("ctrl+p", "shortcuts.find_file"),
        ("Cmd-P", "shortcuts.find_file"),
        ("ctrl+alt+p", "shortcuts.next_item"),
        ("é", "shortcuts.next_item"),
        ("ctrl+pagedo", "shortcuts.previous_item"),
        ("?", "shortcuts.commands"),
        // Many other rows have a p in their text.
        ("p", "shortcuts.push"),
        ("file finder", "shortcuts.find_file"),
    ] {
        let rows = m
            .execute(Action::Find, "agent:a".into(), None, json!({"query":query}))
            .await
            .unwrap();
        let keys: Vec<_> = rows["settings"].as_array().unwrap().iter().collect();
        assert!(
            keys.len() == 1 && keys[0]["key"] == found,
            "{query}: {rows}"
        );
    }
    let find = async |query: &str| {
        let input = json!({"query":query});
        let rows = m.execute(Action::Find, "agent:a".into(), None, input);
        let rows = rows.await.unwrap()["settings"].take();
        let keys = rows.as_array().unwrap().iter();
        keys.map(|s| s["key"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    // Not every key with a modifier, though each is written with a plus elsewhere.
    let plus = find("+").await;
    assert!(plus.contains(&"shortcuts.zoom_in".into()), "{plus:?}");
    assert!(!plus.contains(&"shortcuts.find_file".into()), "{plus:?}");
    // Nor does a plus that has nothing before or after it to join.
    for query in ["ctrl+", "+p"] {
        let found = find(query).await;
        assert!(!found.contains(&"shortcuts.find_file".into()), "{found:?}");
    }
    let larger = find("larger code text").await;
    assert!(larger.contains(&"viewer.code_scale".into()), "{larger:?}");
    for words in ["dark", "dark mode", "light mode"] {
        let found = find(words).await;
        assert!(found.contains(&"viewer.color_scheme".into()), "{found:?}");
        assert!(found.contains(&"viewer.light_scheme".into()), "{found:?}");
    }
}

#[tokio::test]
async fn a_slow_editor_search_holds_up_nothing_and_mixes_no_files() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("config.toml");
    std::fs::write(&config, "editor.command = ['old']\n").unwrap();
    let (started, mut searching) = tokio::sync::mpsc::unbounded_channel();
    let (finish, wait) = std::sync::mpsc::channel::<()>();
    let wait = std::sync::Mutex::new(wait);
    let search = move || {
        started.send(()).unwrap();
        // This test has one thread, so a search on it is never told to finish.
        let told = wait.lock().unwrap().recv_timeout(Duration::from_secs(5));
        told.expect("the search ran on the daemon's own thread");
        vec![]
    };
    let m = manager_with(
        dir.path(),
        Arc::new(MemoryVault::default()),
        Arc::new(search),
    )
    .await;
    std::fs::write(
        &config,
        "editor.command = ['old']\nviewer.usage_rows = 99\n",
    )
    .unwrap();
    let ask = || {
        let input = json!({"keys":[EDITOR, "viewer.usage_rows"]});
        m.execute(Action::Find, "agent:a".into(), None, input)
    };
    let during = async {
        searching.recv().await.unwrap();
        std::fs::write(
            &config,
            "editor.command = ['new']\nviewer.diff_signs = true\n",
        )
        .unwrap();
        m.reload().await.unwrap();
        finish.send(()).unwrap();
    };
    let (first, ()) = tokio::join!(ask(), during);
    let first = first.unwrap();
    assert_eq!(first["settings"][0]["value"], json!(["old"]));
    let warnings = first["warnings"].to_string();
    assert!(!warnings.contains("diff_signs"), "{warnings}");
    assert!(first["settings"][1]["rejected"].is_array(), "{first}");
    finish.send(()).unwrap();
    let next = ask().await.unwrap();
    assert_eq!(next["settings"][0]["value"], json!(["new"]));
    assert_eq!(next["warnings"].as_array().unwrap().len(), 1);
    assert!(next["settings"][1].get("rejected").is_none(), "{next}");
}
