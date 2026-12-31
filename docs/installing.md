# Installing Review Master

Review Master is currently installed from source on Linux and macOS. Local builds have no distribution signing or automatic updates.

## Build and install the desktop app

You need:

- Git 2.36 or newer and Git LFS
- GNU Make and a C/C++ build toolchain
- `rustup` (the repository pins Rust 1.95.0 in `rust-toolchain.toml`)
- Node 22.12 or newer with `npm`

From the root of a checkout:

```sh
git lfs install --local
git lfs pull
make desktop-install
```

`make desktop-install` installs the desktop app and a `rvw` command link (with `review-master` as an alias) under `PREFIX`:

| Platform | Default `PREFIX` | Command directory | App location |
| --- | --- | --- | --- |
| Linux | `$HOME/.local` | `$PREFIX/bin` | `$PREFIX/lib/review-master/review-master` |
| macOS | `$HOME/Applications` | `$PREFIX/bin` | `$PREFIX/Review Master.app` |

You can override `PREFIX` when running Make (`make desktop-install PREFIX=/your/path`). The `bin/rvw` symlink points to the app bundle's own copy of `rvw`, so keep the app and that link together.

Add the command directory to `PATH`:

- **Bash / Zsh (Linux):** `export PATH="$HOME/.local/bin:$PATH"`
- **Bash / Zsh (macOS):** `export PATH="$HOME/Applications/bin:$PATH"`
- **fish:** `fish_add_path "$HOME/.local/bin"` (Linux) or `fish_add_path "$HOME/Applications/bin"` (macOS)

Verify with `rvw --version`. Launching the app pairs its window automatically; a second launch brings the window to the front.

## Browser-only build and browser mode

If you only want the browser viewer without Electron:

```sh
make build
```

This produces `target/release/rvw` with the web client embedded. Open it with `--browser`, or turn on **Use a browser instead of the app** (`browser.open`) in Settings.

`rvw open --browser` and `rvw . --browser` pair a browser and open the page there. If your browser does not open automatically, open the printed pairing file by hand within 60 seconds (a Snap or Flatpak browser may not be able to read that file). Use `rvw sessions` to list paired browsers and `rvw sessions revoke <id|all>` to revoke them.

## Connecting and disconnecting agents

Run `rvw install` once to register Review Master's local MCP server with the supported clients it finds: **Codex**, **Claude Code**, **Antigravity**, and **Gemini CLI**. Restart those clients afterwards.

- `rvw install --dry-run` shows every file it would change before editing anything.
- `rvw uninstall` removes the entries Review Master added.
- If you manage agent configuration files with a dotfile manager, keep the entries in its source as well.

## Stopping, data, and backups

Closing the desktop window leaves the background daemon running. Stop it with `rvw stop`.

- **Data:** stored in a private `review-master` directory under `$XDG_DATA_HOME` (default `~/.local/share/review-master`) on Linux, or `~/Library/Application Support/review-master` on macOS. To back up or move your reviews, run `rvw stop` first, then copy the whole directory including any `reviews.sqlite-wal` and `reviews.sqlite-shm` files beside `reviews.sqlite`.
- **Settings and CSS:** stored in `config.toml` and `style.css` inside the `review-master` config directory (`$XDG_CONFIG_HOME/review-master`, default `~/.config/review-master`, on Linux; `~/Library/Application Support/review-master` on macOS).

## Troubleshooting

- **Git not found when launching from the desktop:** Git 2.36+ must be on the `PATH` of whichever process starts the daemon. If only your shell has Git on `PATH`, run `rvw` once in your shell before opening the desktop app (this starts the daemon and prints help).
- **Linux desktop prerequisites:** the desktop app needs Electron's system libraries and permission to create user namespaces for the Chromium sandbox. Browser mode on Linux needs `xdg-open`.
- **Port 4810 already in use:** run `rvw config set server.port=0` and restart the daemon (`rvw stop`) to pick a free port at each start. Note that changing ports invalidates older links and browser pairings.
- **Custom CSS hides the window:** run `rvw open --without-stylesheet` (or append `?stylesheet=off` in a browser), or turn it off everywhere with `rvw config set viewer.stylesheet_enabled=false`.
