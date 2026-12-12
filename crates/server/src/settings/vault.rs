//! A keychain unlock prompt may never return. Isolate the synchronous
//! backend so a deadline can actually stop it, including during shutdown.
use super::*;
use futures_util::future::BoxFuture;
use std::process::Stdio;
use tokio::io::AsyncWriteExt;

pub(super) trait Vault: Send + Sync {
    fn replace<'a>(&'a self, credential: Option<(&'a str, &'a str)>) -> BoxFuture<'a, Result<()>>;
}

pub(super) struct Keyring(pub String);
impl Vault for Keyring {
    fn replace<'a>(&'a self, credential: Option<(&'a str, &'a str)>) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let unavailable =
                || invalid("Cannot update the system keyring. Check that it is unlocked.");
            let mut child = tokio::process::Command::new(std::env::current_exe()?)
                .arg("--keyring-helper")
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .kill_on_drop(true)
                .spawn()
                .map_err(|_| unavailable())?;
            let input = serde_json::to_vec(&(&self.0, credential))?;
            let exchange = async {
                let mut pipe = child.stdin.take().unwrap();
                pipe.write_all(&input).await?;
                drop(pipe);
                child.wait().await
            };
            match tokio::time::timeout(Duration::from_secs(5), exchange).await {
                Ok(Ok(status)) if status.success() => Ok(()),
                Ok(_) => Err(unavailable()),
                Err(_) => {
                    let _ = child.kill().await;
                    Err(invalid(
                        "System keyring timed out. Settings were not committed. Unlock the keyring and retry to confirm the credential.",
                    ))
                }
            }
        })
    }
}

// Credentials travel only over stdin. Never print backend errors or input.
pub fn keyring_helper() -> bool {
    type Request = (String, Option<(String, String)>);
    let Ok((account, credential)) = serde_json::from_reader::<_, Request>(std::io::stdin().lock())
    else {
        return false;
    };
    let Ok(entry) = keyring::Entry::new("review-master", &account) else {
        return false;
    };
    match credential {
        Some((address, key)) => entry
            .set_password(&json!({"address":address,"key":key}).to_string())
            .is_ok(),
        None => matches!(
            entry.delete_credential(),
            Ok(()) | Err(keyring::Error::NoEntry)
        ),
    }
}
