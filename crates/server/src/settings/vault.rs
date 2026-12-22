//! A keychain unlock prompt may never return. Isolate the synchronous
//! backend so a deadline can actually stop it, including during shutdown.
use super::*;
use futures_util::future::BoxFuture;
use std::process::Stdio;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

// Await on a rejected save. Dropping the rollback commits the credential.
pub(super) type Rollback<'a> = BoxFuture<'a, Result<()>>;

pub(super) trait Vault: Send + Sync {
    fn replace<'a>(
        &'a self,
        credential: Option<(&'a str, &'a str)>,
        mixed: bool,
    ) -> BoxFuture<'a, Result<Rollback<'a>>>;
}

pub(super) struct Keyring(pub String);
impl Vault for Keyring {
    fn replace<'a>(
        &'a self,
        credential: Option<(&'a str, &'a str)>,
        mixed: bool,
    ) -> BoxFuture<'a, Result<Rollback<'a>>> {
        Box::pin(async move {
            let unavailable =
                || invalid("Cannot update the system keyring. Check that it is unlocked.");
            let mut child = tokio::process::Command::new(std::env::current_exe()?)
                .arg("--keyring-helper")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .kill_on_drop(true)
                .spawn()
                .map_err(|_| unavailable())?;
            let mut input = serde_json::to_vec(&(&self.0, credential, mixed))?;
            input.push(b'\n');
            let mut pipe = child.stdin.take().unwrap();
            let exchange = async {
                pipe.write_all(&input).await?;
                child.stdout.as_mut().unwrap().read_u8().await
            };
            match tokio::time::timeout(Duration::from_secs(5), exchange).await {
                Ok(Ok(1)) => Ok(Box::pin(async move {
                    let revert = async {
                        pipe.write_all(&[1]).await?;
                        child.wait_with_output().await
                    };
                    let output = tokio::time::timeout(Duration::from_secs(5), revert)
                        .await
                        .ok()
                        .and_then(|o| o.ok());
                    rollback_result(output.filter(|o| o.status.success()).map(|o| o.stdout))
                }) as Rollback<'a>),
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

pub(super) fn rollback_result(reply: Option<Vec<u8>>) -> Result<()> {
    match reply.as_deref() {
        Some([]) => Ok(()),
        Some([2]) => Err(Error::SettingsConflict(
            "Saving failed. A newer key was kept.".into(),
        )),
        _ => Err(invalid(
            "Saving failed and the previous key could not be restored. Set the key again.",
        )),
    }
}

// Credentials travel only over stdin. Never print backend errors or input.
pub fn keyring_helper() -> bool {
    use std::io::BufRead;
    type Request = (String, Option<(String, String)>, bool);
    let mut stdin = std::io::stdin().lock();
    let mut line = String::new();
    if stdin.read_line(&mut line).is_err() {
        return false;
    }
    let Ok((account, credential, mixed)) = serde_json::from_str::<Request>(&line) else {
        return false;
    };
    let Ok(entry) = keyring::Entry::new("review-master", &account) else {
        return false;
    };
    update(&entry, credential, mixed, stdin, std::io::stdout().lock())
}

pub(super) fn update(
    entry: &keyring::Entry,
    credential: Option<(String, String)>,
    mixed: bool,
    mut stdin: impl std::io::Read,
    mut ack: impl std::io::Write,
) -> bool {
    // Never pass an existing key back to the caller, even on the private pipe.
    let read = || match entry.get_password() {
        Ok(value) => Ok(Some(value)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(_) => Err(()),
    };
    let previous = if mixed {
        let Ok(value) = read() else { return false };
        value
    } else {
        None
    };
    let store = |value: &Option<String>| match value {
        Some(value) => entry.set_password(value).is_ok(),
        None => matches!(
            entry.delete_credential(),
            Ok(()) | Err(keyring::Error::NoEntry)
        ),
    };
    let written = credential.map(|(address, key)| json!({"address":address,"key":key}).to_string());
    if !store(&written) {
        return false;
    }
    let ready = ack.write_all(&[1]).and_then(|_| ack.flush()).is_ok();
    if mixed && (!ready || stdin.read_exact(&mut [0]).is_ok()) {
        return match read() {
            Ok(current) if current == written => store(&previous),
            Ok(_) => ack.write_all(&[2]).and_then(|_| ack.flush()).is_ok(),
            Err(()) => false,
        };
    }
    ready
}
