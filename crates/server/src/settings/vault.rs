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
                child.stdout.take().unwrap().read_u8().await
            };
            match tokio::time::timeout(Duration::from_secs(5), exchange).await {
                Ok(Ok(1)) => Ok(Box::pin(async move {
                    let revert = async {
                        pipe.write_all(&[1]).await?;
                        child.wait().await
                    };
                    match tokio::time::timeout(Duration::from_secs(5), revert).await {
                        Ok(Ok(status)) if status.success() => Ok(()),
                        _ => Err(invalid(
                            "Saving failed and the previous key could not be restored. Set the key again.",
                        )),
                    }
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

// Credentials travel only over stdin. Never print backend errors or input.
pub fn keyring_helper() -> bool {
    use std::io::{BufRead, Read, Write};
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
    // Never pass an existing key back to the caller, even on the private pipe.
    let previous = if mixed {
        match entry.get_password() {
            Ok(value) => Some(value),
            Err(keyring::Error::NoEntry) => None,
            Err(_) => return false,
        }
    } else {
        None
    };
    let store = |value: Option<String>| match value {
        Some(value) => entry.set_password(&value).is_ok(),
        None => matches!(
            entry.delete_credential(),
            Ok(()) | Err(keyring::Error::NoEntry)
        ),
    };
    if !store(credential.map(|(address, key)| json!({"address":address,"key":key}).to_string())) {
        return false;
    }
    let mut ack = std::io::stdout().lock();
    let ready = ack.write_all(&[1]).and_then(|_| ack.flush()).is_ok();
    if mixed && (!ready || stdin.read_exact(&mut [0]).is_ok()) {
        return store(previous);
    }
    ready
}
