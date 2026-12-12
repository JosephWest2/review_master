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

#[tokio::test]
async fn write_only_replacement_undo_and_address_binding() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Arc::new(MemoryVault::default());
    let manager = Arc::new(Manager {
        current: Default::default(),
        writer: Default::default(),
        dir: dir.path().into(),
        store: Store::open(":memory:", vec![], Settings::default())
            .await
            .unwrap(),
        keyring: vault.clone(),
    });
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
