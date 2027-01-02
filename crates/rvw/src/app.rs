//! Finds the desktop app and starts it. The command does this and not the daemon, which
//! can be from another session of the person, without a display.
use crate::{control, data};
use anyhow::{Context, Result, bail};
use rvw_server::Shown;
use std::{
    env, fs,
    io::Write,
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::Stdio,
    time::{Duration, SystemTime},
};
use tokio::time::sleep;

/// The package has `rvw` and the app side by side.
fn beside(rvw: &Path) -> Option<PathBuf> {
    let package = fs::canonicalize(rvw).ok()?.parent()?.parent()?.to_owned();
    let app = package.join(if cfg!(target_os = "macos") {
        "MacOS/Electron"
    } else {
        "review-master"
    });
    app.is_file().then_some(app)
}

/// The app of this `rvw`, or else of an installed one.
fn find() -> Option<PathBuf> {
    let path = env::var_os("PATH").unwrap_or_default();
    let home = dirs::home_dir().map(|home| home.join(".local/bin"));
    control::program()
        .into_iter()
        .chain(
            env::split_paths(&path)
                .chain(home)
                // Any other is from the folder of the call, which can be anyone's.
                .filter(|bin| bin.is_absolute())
                .map(|bin| bin.join("rvw")),
        )
        .find_map(|rvw| beside(&rvw))
}

fn display() -> bool {
    let set = |name| env::var_os(name).is_some_and(|value| !value.is_empty());
    cfg!(target_os = "macos") || set("DISPLAY") || set("WAYLAND_DISPLAY")
}

/// Whether this runs in a sandbox made for the command, such as `bwrap --unshare-pid`.
/// Its first process then started just before, and its end ends all others. A sandbox
/// around a whole session is older, and the app can run as long as that.
#[cfg(target_os = "linux")]
fn fleeting() -> bool {
    use rustix::{param::clock_ticks_per_second, time};
    let Ok(stat) = fs::read_to_string("/proc/1/stat") else {
        return false;
    };
    // The name before the other fields can have spaces.
    let fields = stat.rsplit_once(')').map(|(_, rest)| rest);
    let started = fields.and_then(|rest| rest.split_whitespace().nth(19)?.parse::<u64>().ok());
    let now = time::clock_gettime(time::ClockId::Boottime).tv_sec as u64;
    started.is_some_and(|ticks| now.saturating_sub(ticks / clock_ticks_per_second()) < 10)
}
#[cfg(not(target_os = "linux"))]
fn fleeting() -> bool {
    false
}

/// The app takes the running daemon and never replaces it, whichever version it is.
fn start(app: &Path, dir: &Path) -> Result<tokio::process::Child> {
    let mut command = std::process::Command::new(app);
    rvw_server::desktop_environment(&mut command);
    let mut data = std::ffi::OsString::from("--rvw-data=");
    data.push(dir);
    command
        .arg(data)
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // It outlives the shell of an agent.
    // SAFETY: setsid is async-signal-safe and the only call before exec.
    unsafe { command.pre_exec(|| rustix::process::setsid().map(|_| ()).map_err(Into::into)) };
    tokio::process::Command::from(command)
        .spawn()
        .with_context(|| format!("Nothing is on screen: cannot run {}", app.display()))
}

fn answer(reply: &str) -> Result<Option<Shown>> {
    Ok(Some(match reply {
        "window" => Shown::Opened,
        "offered" => Shown::Offered,
        "silent" => bail!(
            "The Review Master window did not answer, so this is probably not on screen. The person can look at the window, and close it if it hangs. Then try again."
        ),
        "none" => return Ok(None),
        _ => bail!("Unexpected answer of the daemon"),
    }))
}

/// Opens a page in the app's window. Starts the app if it does not run.
pub async fn show(dir: &Path, target: &str) -> Result<Shown> {
    let open = async || answer(&control::endpoint(dir, &format!("show {target}")).await?);
    if let Some(shown) = open().await? {
        return Ok(shown);
    }
    let Some(app) = find() else {
        bail!(
            "Nothing is on screen: the Review Master app is not installed with this rvw. Install it with make desktop-install in the source of Review Master, or use a browser with rvw open --browser."
        );
    };
    if !display() {
        bail!(
            "Nothing is on screen: there is no display here to start the Review Master app on. Once the person has opened the app, try again. If an MCP client on the desktop does not pass its display on, run rvw install and restart it."
        );
    }
    if fleeting() {
        bail!(
            "Nothing is on screen: this command runs in a sandbox that ends every process with it, also the Review Master app. Once the person has opened the app, try again."
        );
    }
    // Commands at the same moment start one app. The others then find its window, or
    // why there is none.
    let begun = SystemTime::now();
    let path = dir.to_owned();
    let mut one = tokio::task::spawn_blocking(move || data::lock(&path, "desktop.lock")).await??;
    if let Some(shown) = open().await? {
        return Ok(shown);
    }
    let failure = fs::read_to_string(dir.join("desktop.lock"))?;
    if !failure.is_empty() && one.metadata()?.modified()? >= begun {
        bail!(failure);
    }
    let started = start_with(&app, dir, target).await;
    if let Err(error) = &started {
        // Without it the others start the app themselves.
        let _ = one
            .set_len(0)
            .and_then(|()| one.write_all(format!("{error:#}").as_bytes()));
    }
    started
}

/// Starts the app and waits until its window has the page.
async fn start_with(app: &Path, dir: &Path, target: &str) -> Result<Shown> {
    let command = format!("{}{target}", control::AWAIT);
    let shown = control::endpoint(dir, &command);
    tokio::pin!(shown);
    let mut pause = Duration::from_millis(250);
    loop {
        let mut child = start(app, dir)?;
        let ended = tokio::select! {
            shown = &mut shown => return finish(&shown?),
            ended = child.wait() => ended?,
        };
        if !ended.success() {
            bail!(
                "Nothing is on screen: the Review Master app did not start ({ended}). Once the person has opened the app, try again, or use a browser with rvw open --browser."
            );
        }
        // Another one has the lock of the app. It is starting too, or was just closed.
        tokio::select! {
            shown = &mut shown => return finish(&shown?),
            () = sleep(pause) => pause *= 2,
        }
    }
}

fn finish(reply: &str) -> Result<Shown> {
    answer(reply)?.context(
        "Nothing is on screen: the Review Master app did not open its window in time. Once the person has opened the app, try again.",
    )
}
