# Your own CSS

Open **Settings → Appearance → Your own CSS** to edit a stylesheet applied to every window (saved as `style.css` beside `config.toml`; changes appear immediately). Repositories cannot set this.

```css
:root { --code-paper: #10141c; --interface-font: "Iosevka Aile"; }
[data-area="side-panel"] { background: #0b0e14; font-size: 0.95em; }
```

Your rules take precedence over built-in styles and settings without `!important`. The variables and selectors below are stable across versions; other class names may change.

| Set on `:root` | Names |
| --- | --- |
| Window colors | `--paper` (page), `--panel`, `--raised`, `--bar`, `--status`, `--edge`, `--line`, `--hover`, `--highlight` |
| Text colors | `--ink`, `--strong`, `--muted` |
| Meaning | `--blue` (accent), `--green`, `--red`, `--amber` |
| Code colors | `--code-paper`, `--selection`, `--current-line`, `--added`, `--deleted`, `--keyword`, `--string`, `--comment`, `--function`, `--type`, `--number` |
| Fonts | `--interface-font`, `--code-font` |
| Background behind the lists and the code | `--ground`, `--glow` (at its top left) |
| Lists and code | `--radius` of their corners, `--gap` between them |
| Sizes (`1` is normal) | `--interface-scale` (0.75 to 1.5), `--code-scale`, `--line-spacing`, `--list-spacing`, `--prose-scale` |

File icons in *Scheme* colors take the nearest of the meaning and code colors, so they follow your own.

| Area | Selector |
| --- | --- |
| Top bar | `[data-area="top-bar"]` |
| Side panel, file explorer, reading list | `[data-area="side-panel"]`, `[data-area="file-explorer"]`, `[data-area="reading-list"]` |
| Code toolbar and Find bar | `[data-area="toolbar"]`, `[data-area="find-bar"]` |
| Code view and rendered Markdown | `[data-area="code-view"]`, `[data-area="document"]` |
| Second pane | `[data-area="second-pane"]` |
| Review summary | `[data-area="summary"]` |
| Reading-list item note | `[data-area="note"]` |
| Comments | `[data-area="comments"]` |
| Status bar | `[data-area="status-bar"]` |
| Notices | `[data-area="notices"]` |
| Dialogs, lists, and cards | `[data-area="pop-up"]` |
| Settings | `[data-area="settings"]` |
| Launcher | `[data-area="launcher"]` |

## Good to know

- Inside the code view, rules that move, scale, or resize individual lines have no effect — adjust sizing with the `:root` variables above.
- Remote URLs and `data:` URLs are blocked; locally installed fonts work.
- Your CSS does not apply inside Mermaid diagrams.
- **Recovery:** if a rule breaks the window, launch with `rvw open --without-stylesheet` (or add `?stylesheet=off` before the `#` in a browser address), or disable it everywhere with `rvw config set viewer.stylesheet_enabled=false`.
