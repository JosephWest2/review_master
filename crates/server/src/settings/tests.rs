use super::*;
use std::sync::Mutex;

#[derive(Default)]
struct MemoryVault(Mutex<Option<(String, String)>>);
impl Vault for MemoryVault {
    fn replace<'a>(
        &'a self,
        c: Option<(&'a str, &'a str)>,
    ) -> futures_util::future::BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            *self.0.lock().unwrap() = c.map(|(address, key)| (address.into(), key.into()));
            Ok(())
        })
    }
}

async fn manager_with_vault(dir: &Path, vault: Arc<dyn Vault>) -> Arc<Manager> {
    Arc::new(Manager {
        current: Default::default(),
        writer: Default::default(),
        dir: dir.into(),
        store: Store::open(":memory:", vec![], Settings::default())
            .await
            .unwrap(),
        keyring: vault,
    })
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
            vault.0.lock().unwrap().clone().unwrap(),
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
    assert!(vault.0.lock().unwrap().is_none());
    call(Action::Change, key("secret-three")).await.unwrap();
    call(Action::Change, address("https://other.invalid"))
        .await
        .unwrap();
    assert!(vault.0.lock().unwrap().is_none());
    call(Action::Undo, json!({})).await.unwrap();
    assert!(vault.0.lock().unwrap().is_none());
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
            *vault.0.lock().unwrap(),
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
