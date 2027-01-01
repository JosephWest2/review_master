# Your own CSS

*Settings → Appearance → Your own CSS* holds one stylesheet for every window. It is the file `style.css`
beside `config.toml`, and a saved change shows at once. A repository cannot set it.

```css
:root { --code-paper: #10141c; --interface-font: "Iosevka Aile"; }
[data-area="side-panel"] { background: #0b0e14; font-size: 0.95em; }
```

Your rules win over the app's and over the settings, without `!important`. The names below stay the same
from one version to the next. Other class names can change.

| Set on `:root` | Names |
| --- | --- |
| Window colours | `--paper` (page), `--panel`, `--raised`, `--bar`, `--status`, `--edge`, `--line`, `--hover`, `--highlight` |
| Text colours | `--ink`, `--strong`, `--muted` |
| Meaning | `--blue` (accent), `--green`, `--red`, `--amber` |
| Code colours | `--code-paper`, `--selection`, `--current-line`, `--added`, `--deleted`, `--keyword`, `--string`, `--comment`, `--function`, `--type`, `--number` |
| Fonts | `--interface-font`, `--code-font` |
| Background behind the lists and the code | `--ground`, `--glow` (at its top left) |
| Lists and code | `--radius` of their corners, `--gap` between them |
| Sizes, 1 is normal | `--interface-scale` (0.75 to 1.5), `--code-scale`, `--line-spacing`, `--list-spacing`, `--prose-scale` |

| Area | Selector |
| --- | --- |
| Top bar | `[data-area="top-bar"]` |
| Side panel, and its two lists | `[data-area="side-panel"]`, `[data-area="file-explorer"]`, `[data-area="reading-list"]` |
| Buttons above the code, and Find under them | `[data-area="toolbar"]`, `[data-area="find-bar"]` |
| Code view, and a rendered Markdown file | `[data-area="code-view"]`, `[data-area="document"]` |
| Second pane, with a code view of its own | `[data-area="second-pane"]` |
| Summary | `[data-area="summary"]` |
| Note of a reading-list item, in the bar or as a card over the code | `[data-area="note"]` |
| Comments | `[data-area="comments"]` |
| Status bar | `[data-area="status-bar"]` |
| Notices | `[data-area="notices"]` |
| Pop-ups: dialogs, lists and cards | `[data-area="pop-up"]` |
| Settings | `[data-area="settings"]` |
| Launcher | `[data-area="launcher"]` |

- In the code view, rules that move, scale or resize a line have no effect. Change sizes through the
  names above.
- Nothing loads from the network or from `data:` addresses. Installed fonts work.
- Your rules do not reach inside diagrams.
- If a rule hides the window, run `rvw open --without-stylesheet`, or add `?stylesheet=off` to the
  address in a browser. `rvw config set viewer.stylesheet_enabled=false` turns your CSS off everywhere.
