"""Round 2 mockups: variants of the Workbench direction.

In all of them the code is never pushed apart: threads, drafts and annotations
are markers, and what they hold opens over the code. There is no right panel
and the header carries only the title, the mode and the answers. A zoomed-out
strip at the right edge shows where the marks are in the whole file.

Colours: purple annotation, yellow comment, red must-fix comment, teal question,
grey resolved, dashed outline for a draft.

    python3 docs/mockups/round2.py docs/mockups
"""
import re, html, pathlib, sys
out = pathlib.Path(sys.argv[1])

KW = {"impl","pub","fn","let","mut","if","return","self","Some","None","Ok","use","struct","match","for","in","mod","super"}
def hl(code):
    def tok(m):
        s = m.group(0)
        if m.group("com"): return f'<span class="t-com">{html.escape(s)}</span>'
        if m.group("str"): return f'<span class="t-str">{html.escape(s)}</span>'
        if m.group("num"): return f'<span class="t-num">{s}</span>'
        if m.group("id"):
            rest = code[m.end():]
            if s in KW: return f'<span class="t-kw">{s}</span>'
            if s.isupper() and len(s) > 1: return f'<span class="t-const">{s}</span>'
            if s[0].isupper(): return f'<span class="t-type">{s}</span>'
            if rest.startswith("(") or rest.startswith("!("): return f'<span class="t-fn">{s}</span>'
            return s
        return html.escape(s)
    return re.sub(r'(?P<com>//.*$)|(?P<str>"[^"]*")|(?P<num>\b\d+\b)|(?P<id>[A-Za-z_][A-Za-z0-9_]*)|.', tok, code)

ROWS = [
 (" ",50,50,"    clock: Arc<dyn Clock>,"),
 (" ",51,51,"}"),
 (" ",52,52,""),
 (" ",53,53,"impl SessionStore {"),
 (" ",54,54,"    /// Loads a session by id. Expired sessions are treated as missing."),
 (" ",55,55,"    pub fn load(&self, id: &SessionId) -> Option<Session> {"),
 ("-",56,None,"        self.map.read().get(id).cloned()"),
 ("+",None,56,"        let row = self.db.query_one(SELECT_SESSION, &[id])?;"),
 ("+",None,57,"        let session = Session::from_row(row);"),
 ("+",None,58,""),
 ("+",None,59,"        // Expiry is checked on read now. There is no sweeper."),
 ("+",None,60,"        if session.expires_at < self.clock.now() {"),
 ("+",None,61,"            return None;"),
 ("+",None,62,"        }"),
 ("+",None,63,""),
 ("+",None,64,"        Some(session)"),
 (" ",57,65,"    }"),
 (" ",58,66,""),
 (" ",59,67,"    pub fn touch(&self, id: &SessionId) -> Result<()> {"),
 ("-",60,None,"        let mut map = self.map.write();"),
 ("-",61,None,"        map.entry(id.clone()).and_modify(|s| s.bump());"),
 ("+",None,68,"        self.db.execute(TOUCH_SESSION, &[id, &self.clock.now()])?;"),
 (" ",62,69,"        Ok(())"),
 (" ",63,70,"    }"),
 (" ",64,71,""),
 (" ",65,72,"    pub fn revoke(&self, id: &SessionId) -> Result<()> {"),
 (" ",66,73,"        self.db.execute(DELETE_SESSION, &[id])?;"),
 (" ",67,74,"        Ok(())"),
 (" ",68,75,"    }"),
 (" ",69,76,"}"),
 ("+",None,77,""),
 ("+",None,78,"#[cfg(test)]"),
 ("+",None,79,"mod tests {"),
 ("+",None,80,"    use super::*;"),
 ("+",None,81,""),
 ("+",None,82,"    #[test]"),
 ("+",None,83,"    fn expired_session_is_missing() {"),
 ("+",None,84,"        let store = SessionStore::for_test(Clock::fixed(NOW));"),
 ("+",None,85,"        store.insert(expired(ID));"),
 ("+",None,86,"        assert!(store.load(&ID).is_none());"),
 ("+",None,87,"    }"),
 ("+",None,88,"}"),
]
CLS = {" ":"ctx","+":"add","-":"del"}
IDX = {new: i for i, (_, _, new, _) in enumerate(ROWS) if new}
ROW_H, PAD = 20, 6
def y(line): return PAD + IDX[line] * ROW_H

# markers by new line number: (class, text in the gutter, text of the end-of-line chip)
MARKS = {56: ("an", "i", ""), 60: ("fix", "2", ""), 68: ("draft", "…", ""), 73: ("done", "✓", ""), 84: ("an", "i", "")}
MINI = [(14, "q"), (56, "an"), (60, "fix"), (68, "draft"), (73, "done"), (84, "an"), (128, "com"), (171, "an"), (190, "com")]
ADDED = set(range(56, 65)) | {68} | set(range(77, 89)) | set(range(120, 132)) | set(range(160, 167))

def minimap(diff=True, marks=MINI):
    """The whole file zoomed out, 3.5px a line, with the marks as dots."""
    pitch, text = 3.5, {new: t for _, _, new, t in ROWS if new}
    o = [f'<i class="vp" style="top:{49*pitch:.0f}px;height:{39*pitch:.0f}px"></i>']
    for n in range(1, 211):
        t = text.get(n)
        if t is None:
            if n % 7 == 3 or n % 11 == 0: continue
            t = " " * (4 * ((n * 7) % 3)) + "x" * (10 + (n * 37) % 42)
        if not t.strip(): continue
        ind = len(t) - len(t.lstrip())
        cls = ' class="ad"' if diff and n in ADDED else ""
        o.append(f'<i{cls} style="top:{(n-1)*pitch:.1f}px;left:{5+ind*0.62:.1f}px;width:{(len(t)-ind)*0.62:.1f}px"></i>')
    if diff:
        for n in (56, 68, 140): o.append(f'<i class="rm" style="top:{(n-1)*pitch-1:.1f}px"></i>')
    for n, c in marks: o.append(f'<b class="{c}" style="top:{(n-1)*pitch-3.5:.1f}px"></b>')
    return f'<div class="mini">{"".join(o)}</div>'
RANGE = {60, 61, 62}

def code(style="gutter", open_line=None, hover_line=None, diff=True, marks=MARKS):
    o = []
    for kind, old, new, text in ROWS:
        if not diff:
            if new is None: continue
            kind = " "
        cls = CLS[kind]
        if new == 57: cls += " target"
        if new in RANGE: cls += " rng" + (" open" if open_line == 60 else "")
        h = hl(text) or "&nbsp;"
        if new == 57: h = h.replace('<span class="t-fn">from_row</span>', '<span class="t-fn follow">from_row</span>')
        mk = chip = ""
        if new in marks:
            c, g, e = marks[new]
            state = " on" if new == open_line else (" hov" if new == hover_line else "")
            if style == "gutter": mk = f'<i class="m {c}{state}">{g}</i>'
            else: chip = f'<i class="m rg {c}{state}">{g}</i>'
        first = f'<span class="ln">{old or ""}</span>' if diff else ""
        o.append(f'<div class="row {cls}">{first}<span class="ln">{new or ""}</span><span class="mk">{mk}</span><span class="sg">{kind.strip()}</span><span class="c"><code>{h}</code>{chip}</span></div>')
    return "\n".join(o)

NOTE = "Replaces the in-memory session map with a database table. Expiry is now checked on read instead of by a sweeper, so an expired session lives until someone uses it. Check the read path at line 60."

def thread_pop(style):
    return f'''<div class="pop thread" style="{style}"><i class="arrow"></i>
<div class="p-head"><span class="pill mustfix">must fix</span><span>lines 60–62</span><span class="p-state">claude-code is working on it</span><span class="x">Esc</span></div>
<div class="cm"><b>You</b><p>This leaves the expired row in the table. Delete it here or the table grows forever.</p></div>
<div class="cm agent"><b>claude-code</b><p>Agreed. Deleting on read, with a test. A revision is coming.</p></div>
<div class="p-reply"><span>Reply…</span><span class="acts"><em>Resolve</em><kbd>Ctrl</kbd><kbd>Enter</kbd></span></div></div>'''

def compose_pop(style):
    return f'''<div class="pop compose" style="{style}"><i class="arrow"></i>
<div class="bl-intents"><span>must fix</span><span class="on">suggestion</span><span>question</span><span>note</span><span class="where">line 68</span></div>
<div class="bl-text">Should this return NotFound when no row was updated?<i class="caret"></i></div>
<div class="bl-foot"><kbd>Ctrl</kbd><kbd>Enter</kbd> post · <kbd>Tab</kbd> intent · <kbd>Ctrl</kbd><kbd>Space</kbd> dictate</div></div>'''

def hover_pop(style, src="claude-code · “Session queries” · 1 of 4", text="<code>SELECT_SESSION</code> filters on id only. Expiry is not part of the query, which is why the check below exists.", cls=""):
    return f'''<div class="pop hover {cls}" style="{style}"><span class="an-src">{src}</span>
<p>{text}</p></div>'''

CURSOR = '<svg class="cursor" style="{}" width="15" height="22" viewBox="0 0 15 22"><path d="M1 1v16.5l4.2-3.8 3 6.8 2.4-1.1-3-6.6h5.9z" fill="#fff" stroke="#111" stroke-width="1.2"/></svg>'

ITEMS = [
 ("high","session.rs","41–97",False,True,1),
 ("high","0042_sessions.sql","",True,False,0),
 ("high","store.rs","12–58",True,False,0),
 ("high","middleware.rs","30–71",False,False,0),
 ("high","expiry.rs","",False,False,0),
 ("medium","mod.rs","",True,False,0),
 ("medium","login.rs","88–120",False,False,0),
 ("medium","logout.rs","",False,False,0),
]
def reading_list(note_inline=False):
    o = ['<div class="sec"><span>READING LIST</span><span>3 of 10 read</span></div>']
    last = None
    for pr, f, rng, read, cur, th in ITEMS:
        if pr != last: o.append(f'<div class="grp {pr}">{pr.upper()}</div>'); last = pr
        o.append(f'<div class="it{" cur" if cur else ""}{" read" if read else ""}"><i class="chk">{"✓" if read else ""}</i><span class="f">{f}</span><span class="r">{rng}</span>{f"<span class=tc>{th}</span>" if th else ""}</div>')
        if cur and note_inline: o.append(f'<div class="it-note">{NOTE}</div>')
    o.append('<div class="grp low fold">▸ LOW · 2</div>')
    return "".join(o)

LISTED = {"expiry.rs":"high","middleware.rs":"high","session.rs":"high","store.rs":"high","mod.rs":"medium","login.rs":"medium","logout.rs":"medium","Cargo.lock":"low","README.md":"low"}
TREE = [(0,"app","open","21"),(1,".github","dir",""),(1,"docs","dir",""),(1,"migrations","dir","1"),(1,"src","open","18"),
 (2,"auth","open","7"),(3,"expiry.rs","file","D"),(3,"login.rs","file","M"),(3,"logout.rs","file","M"),(3,"middleware.rs","file","M"),
 (3,"mod.rs","file","M"),(3,"password.rs","file",""),(3,"session.rs","sel","M"),(3,"store.rs","file","M"),(3,"token.rs","file",""),
 (2,"db","dir","7"),(2,"http","dir",""),(2,"util","dir","4"),(2,"main.rs","file",""),
 (1,"Cargo.lock","file","M"),(1,"Cargo.toml","file",""),(1,"README.md","file","M")]
def files(status=True):
    seg = '<span class="seg sm"><i class="on">All</i><i>Changed 21</i></span>' if status else '<span>every file at main</span>'
    o = [f'<div class="sec"><span>FILES</span>{seg}</div><div class="tree">']
    for d, name, kind, st in TREE:
        if not status: st = ""
        isdir = kind in ("dir", "open")
        arrow = ("▾" if kind == "open" else "▸") if isdir else ""
        cls = "tr" + (" dir" if isdir else "") + (" sel" if kind == "sel" else "") + (f" st-{st}" if st and not isdir else "") + (" touched" if st else "")
        pd = f'<i class="pd {LISTED[name]}"></i>' if status and name in LISTED and not isdir else ""
        badge = f'<span class="cnt">{st}</span>' if isdir and st else (f'{pd}<span class="st">{st}</span>' if st else "")
        o.append(f'<div class="{cls}" style="padding-left:{14 + d*14}px"><span class="ar">{arrow}</span><span class="nm">{name}</span>{badge}</div>')
    o.append("</div>")
    return "".join(o)

def review_list(cur="review"):
    a, b = ("cur", "") if cur == "review" else ("", "cur")
    def rv(cls, st, title, sub, right=""):
        return f'<div class="rv {cls}"><i class="dot {st}"></i><div class="tx"><b>{title}</b><small>{sub}</small></div><span class="pg">{right}</span></div>'
    return "".join([
     '<div class="sec"><span>WAITING ON YOU</span><span>3</span></div>',
     rv(a,"blk","Move sessions to the database","app · claude-code · blocking","3/10"),
     rv("","blk","Stream or buffer the export?","billing · codex · question","4m"),
     rv("","fyi","Docs tidy-up","app · claude-code · no reply needed","1h"),
     '<div class="sec"><span>REPOSITORIES</span><span>+</span></div>',
     rv(b,"repo","app","main · open to explore"),
     rv("","repo","billing","main · 2 comments left for agents"),
     rv("","repo","infra","main"),
     '<div class="sec"><span>HISTORY</span><span>search</span></div>',
     rv("old","ok","Rate limit per token","app · Approved · yesterday"),
     rv("old","ok","Fix flaky login test","app · Seen · 2 days ago"),
     rv("old","no","Drop legacy cookies","billing · Withdrawn by agent · 3 days ago"),
     rv("old","ok","Retry webhook delivery","billing · Request changes · last week"),
    ])

BASE = """
:root{--bg:#0e1014;--panel:#14171e;--panel2:#191d26;--line:#252a36;--fg:#d5d9e2;--mut:#7c8597;--accent:#7aa2f7;--kbd:#1c212c;
--kw:#c099ff;--fn:#82aaff;--ty:#65bcff;--st:#c3e88d;--co:#636da6;--nu:#ff966c;--add:rgba(70,190,110,.13);--addg:rgba(70,190,110,.28);--del:rgba(240,90,90,.12);--delg:rgba(240,90,90,.26)}
*{box-sizing:border-box}html,body{margin:0}body{width:1440px;height:900px;overflow:hidden;font:13px/1.45 Inter,"Segoe UI",system-ui,sans-serif;color:var(--fg);background:var(--bg)}
code,kbd,.mono{font-family:"JetBrains Mono","SF Mono",ui-monospace,Menlo,Consolas,monospace}code{white-space:pre}p{margin:0}
kbd{font-size:10.5px;padding:1px 5px;border-radius:4px;border:1px solid var(--line);background:var(--kbd);margin:0 1px}
.t-kw{color:var(--kw)}.t-fn{color:var(--fn)}.t-type{color:var(--ty)}.t-str{color:var(--st)}.t-com{color:var(--co);font-style:italic}.t-num,.t-const{color:var(--nu)}
.follow{text-decoration:underline;text-decoration-thickness:1.5px;text-underline-offset:3px}
.caret{display:inline-block;width:1.5px;height:15px;background:var(--accent);vertical-align:-3px;margin-left:1px}
.app{display:grid;height:900px}
header{display:flex;align-items:center;gap:14px;padding:0 16px;background:var(--panel);border-bottom:1px solid var(--line)}
.logo{font-weight:700;letter-spacing:.02em;color:var(--accent)}h1{font-size:14.5px;margin:0;font-weight:600}
.badge{font-size:10.5px;font-weight:700;letter-spacing:.06em;padding:2px 7px;border-radius:4px;background:#3b2a12;color:#ffb454}
.badge.nb{background:#222838;color:#9aa3b5}.grow{flex:1}.hsub{color:var(--mut);font-size:12px}
.btn{font:600 12.5px Inter,system-ui;padding:7px 14px;border-radius:6px;border:1px solid var(--line);background:var(--panel2);color:var(--fg);white-space:nowrap}.btn.go{background:#2f6f43;border-color:#3d8a55;color:#eafff0}.btn kbd{margin-left:6px;background:transparent}
aside{background:var(--panel);overflow:hidden}.left{border-right:1px solid var(--line);display:flex;flex-direction:column}
.sec{font-size:10.5px;letter-spacing:.09em;color:var(--mut);padding:10px 14px 6px;display:flex;justify-content:space-between;align-items:center}
.grp{font-size:10px;letter-spacing:.1em;padding:7px 14px 2px;color:var(--mut)}.grp.high{color:#ff8a80}.grp.medium{color:#ffcb6b}.grp.low{color:#82aaff}.grp.unlisted{color:#ffb454}.grp.fold{padding:6px 14px}.grp.fold span{letter-spacing:0;color:var(--mut);margin-left:6px;font-size:11px}
.it{display:flex;align-items:center;gap:8px;padding:3px 14px;font-size:12.5px}.it .f{flex:1}.it .r{color:var(--mut);font-size:11px}.it.read .f{color:var(--mut)}
.it.cur{background:#1d2740;box-shadow:inset 2px 0 var(--accent)}.chk{width:13px;height:13px;border:1px solid #3a4152;border-radius:3px;font-size:9px;font-style:normal;display:grid;place-items:center;color:#7fd88f}
.tc{background:#4a1f24;color:#ff8a80;font-size:10px;padding:0 5px;border-radius:99px}
.it-note{font-size:12px;line-height:1.55;color:#b9c0cf;padding:7px 14px 9px 35px;background:#182036;box-shadow:inset 2px 0 var(--accent);border-bottom:1px solid var(--line)}
.filesbox{border-top:1px solid var(--line);margin-top:8px;flex:1;overflow:hidden}
.seg{display:flex;border:1px solid var(--line);border-radius:6px;overflow:hidden}.seg i{font-style:normal;padding:3px 10px}.seg .on{background:var(--panel2);color:var(--fg)}.seg.sm{letter-spacing:0;font-size:10.5px}.seg.sm i{padding:1px 7px}
.tr{display:flex;align-items:center;gap:5px;height:19px;font-size:12.5px;color:#8f98aa;padding-right:14px}.tr .ar{width:10px;font-size:9px;color:#5b6475}.tr .nm{flex:1}.tr.dir{color:#a9b1c2}
.tr.touched .nm{color:var(--fg)}.tr .st{font:600 10.5px Inter;width:12px;text-align:center}.st-M .st{color:#ffcb6b}.st-A .st{color:#7fd88f}.st-D .st{color:#ff8a80}.st-D .nm{text-decoration:line-through;color:#a9777a!important}
.pd{width:6px;height:6px;border-radius:50%;flex:none}.pd.high{background:#ff8a80}.pd.medium{background:#ffcb6b}.pd.low{background:#82aaff}
.tr .cnt{font-size:10px;color:#ffcb6b;background:#2b2618;border-radius:99px;padding:0 6px}.tr.sel{background:#1d2740;box-shadow:inset 2px 0 var(--accent)}.tr.sel .nm{color:#fff}
main{overflow:hidden;display:flex;flex-direction:column;min-width:0}
.bar{display:flex;align-items:center;gap:12px;padding:0 14px;height:38px;flex:none;border-bottom:1px solid var(--line);font-size:12px;color:var(--mut)}.bar b{color:var(--fg);font-weight:500}.bar .sel{border:1px solid var(--line);padding:2px 8px;border-radius:5px;background:var(--panel)}.bar .seg{margin-left:auto}
.codewrap{flex:1;padding:6px 0;font-size:12.5px;position:relative;overflow:hidden}
.row{display:grid;grid-template-columns:44px 44px 24px 16px 1fr;height:20px;line-height:20px;position:relative}.m.rg{position:absolute;right:84px;top:2.5px}.ln{color:#4b5366;text-align:right;padding-right:10px;font:11.5px "JetBrains Mono",ui-monospace,monospace;line-height:20px}.sg{color:var(--mut);text-align:center;font-family:ui-monospace,monospace}.mk{display:grid;place-items:center}.c{white-space:nowrap}
.row.add{background:var(--add)}.row.add .ln{background:var(--addg);color:#9bd4a8}.row.del{background:var(--del)}.row.del .ln{background:var(--delg);color:#e8a2a2}
.row.target .c{background:linear-gradient(90deg,rgba(122,162,247,.20),transparent 70%)}.row.target .mk{box-shadow:inset 3px 0 var(--accent)}
.row.rng .mk{box-shadow:inset -2px 0 #ff8a80}.row.rng.open .c{background:rgba(255,138,128,.10)}
.m{display:grid;place-items:center;width:18px;height:15px;border-radius:5px 5px 5px 1px;font:700 9.5px/1 Inter,system-ui;font-style:normal}
.m.fix{background:#ff8a80;color:#2a0d10}.m.com{background:#ffcb6b;color:#2b1c05}.m.q{background:#4fd6be;color:#06221f}.m.draft{border:1.5px dashed #ffcb6b;color:#ffcb6b}.m.done{background:#333a4a;color:#9aa3b5}.m.an{border-radius:50%;width:15px;background:#3b2f63;color:#c9a9ff;font-family:Georgia,serif;font-size:10.5px}
.m.on,.m.hov{box-shadow:0 0 0 2px var(--bg),0 0 0 3.5px currentColor}.m.fix.on{box-shadow:0 0 0 2px var(--bg),0 0 0 3.5px #ff8a80}
.chip{font:600 10px/16px Inter,system-ui;font-style:normal;padding:0 7px;border-radius:99px;margin-left:16px;display:inline-block;vertical-align:1px}
.chip.fix{background:#4a1f24;color:#ff8a80}.chip.draft{border:1px dashed #4b64a5;color:#7aa2f7;line-height:14px}.chip.done{background:#262c39;color:#8892a5}.chip.an{background:#2c2450;color:#c9a9ff}.chip.on{box-shadow:0 0 0 1.5px #7aa2f7}
.pop{position:absolute;z-index:5;background:#1b202b;border:1px solid #39425a;border-radius:10px;box-shadow:0 18px 50px rgba(0,0,0,.6),0 2px 6px rgba(0,0,0,.4);font-size:12.5px}
.pop .arrow{position:absolute;width:10px;height:10px;background:#1b202b;border-left:1px solid #39425a;border-top:1px solid #39425a;transform:rotate(45deg);top:-6px;left:var(--ax,8px)}
.p-head{display:flex;gap:10px;align-items:center;padding:8px 12px;border-bottom:1px solid var(--line);font-size:11.5px;color:var(--mut)}.p-state{margin-left:auto;color:#7fd88f}.x{font-size:10px;border:1px solid var(--line);border-radius:4px;padding:0 5px}
.pill{font-size:10.5px;font-weight:600;padding:1px 8px;border-radius:99px}.mustfix{background:#4a1f24;color:#ff8a80}.sugg{background:#1d2740;color:#7aa2f7}.res{background:#262c39;color:#8892a5}.anp{background:#2c2450;color:#c9a9ff}.drf{border:1px dashed #4b64a5;color:#7aa2f7}
.cm{padding:8px 12px}.cm b{font-size:11.5px;color:var(--mut);font-weight:600}.cm.agent{border-top:1px solid var(--line);background:#171c27}.cm.agent b{color:var(--accent)}
.p-reply{display:flex;align-items:center;padding:8px 12px;border-top:1px solid var(--line);color:#5f687a}.p-reply .acts{margin-left:auto;display:flex;gap:8px;align-items:center}.p-reply em{font-style:normal;color:var(--fg);border:1px solid var(--line);border-radius:5px;padding:1px 8px;font-size:11.5px}
.pop.compose{border-color:#4b64a5;box-shadow:0 0 0 3px rgba(122,162,247,.14),0 18px 50px rgba(0,0,0,.6)}.pop.compose .arrow{border-color:#4b64a5}
.bl-intents{display:flex;gap:6px;padding:9px 12px 0;font-size:11px;align-items:center;white-space:nowrap}.bl-intents span{padding:1px 8px;border-radius:99px;border:1px solid var(--line);color:var(--mut)}.bl-intents .on{background:#1d2740;color:var(--accent);border-color:#3b4c7a}.bl-intents .where{margin-left:auto;border:0;padding:0}
.bl-text{padding:9px 12px 12px;font-size:13px;line-height:1.5}.bl-foot{padding:6px 12px;border-top:1px solid var(--line);font-size:10.5px;color:var(--mut);white-space:nowrap}
.pop.hover{padding:8px 12px;border-color:#4a3d7a;background:#1d1c33;max-width:430px;line-height:1.5}.pop.hover.rep{border-color:#39425a;background:#1b202b}.pop.hover.rep .an-src{color:#ffcb6b}
.mini{position:absolute;z-index:3;right:0;top:0;bottom:0;width:72px;border-left:1px solid var(--line);background:#0c0e12;overflow:hidden}
.mini i{position:absolute;height:2px;background:#353c4c;border-radius:1px}.mini .ad{background:#3c8a56}.mini .rm{left:0;width:3px;height:4px;background:#f05a5a;border-radius:0}
.mini .vp{left:0;right:0;height:auto;background:rgba(124,133,151,.12);border-top:1px solid #3a4152;border-bottom:1px solid #3a4152;border-radius:0}
.mini b{position:absolute;right:4px;width:9px;height:9px;border-radius:50%;box-shadow:0 0 0 2px #0c0e12}.mini .an{background:#b38cff}.mini .com{background:#ffcb6b}.mini .fix{background:#ff8a80}.mini .q{background:#4fd6be}.mini .done{background:#566077}.mini .draft{border:1.5px dashed #ffcb6b}.nodiff .row{grid-template-columns:52px 24px 16px 1fr}.nodiff .row.rng .mk{box-shadow:inset -2px 0 #5d7cc4}.an-src{font-size:10.5px;color:#c9a9ff}.pop.hover code{color:#ffcb6b}
.cursor{position:absolute;z-index:9;filter:drop-shadow(0 1px 2px rgba(0,0,0,.6))}
footer{display:flex;gap:16px;align-items:center;padding:0 14px;background:var(--panel);border-top:1px solid var(--line);font-size:11px;color:var(--mut)}footer .r{margin-left:auto}
.rv{display:flex;gap:9px;align-items:flex-start;padding:7px 12px 7px 14px;border-radius:0}.rv .tx{flex:1;min-width:0}.rv b{display:block;font-weight:500;font-size:12.5px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}.rv small{display:block;color:var(--mut);font-size:11px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
.rv .pg{font-size:10.5px;color:var(--mut);padding-top:2px}.rv.cur{background:#1d2740;box-shadow:inset 2px 0 var(--accent)}.rv.cur b{color:#fff}.rv.old b{color:#a9b1c2;font-weight:400}
.dot{width:8px;height:8px;border-radius:50%;margin-top:5px;flex:none}.dot.blk{background:#ffb454}.dot.fyi{background:#56607a}.dot.repo{background:transparent;border:1.5px solid #7aa2f7;border-radius:2px}.dot.ok{background:#2f6f43}.dot.no{background:#3a4152}
"""
FOOT = '<footer><span><kbd>c</kbd> comment</span><span><kbd>q</kbd> ask</span><span><kbd>g</kbd> definition</span><span><kbd>w</kbd> where used</span><span><kbd>x</kbd> check off and next</span><span><kbd>n</kbd> annotations</span><span><kbd>e</kbd> explorer</span><span><kbd>?</kbd> all keys</span><span class="r">Rust · revision 1 · target: <span class="mono">Session::from_row</span>, line 57</span></footer>'
BAR = '<div class="bar"><b>src / auth / session.rs</b><span>at</span><span class="sel">review head 4b77</span><span>compared with</span><span class="sel">review base 9c1e ▾</span><div class="seg"><i class="on">Unified</i><i>Split</i><i>Changes only</i></div></div>'
BTNS = '<span class="grow"></span><button class="btn">Request changes <kbd>r 1</kbd></button><button class="btn go">Approve <kbd>r 2</kbd></button>'
TITLE = '<h1>Move sessions to the database</h1><span class="badge">BLOCKING</span>'

def page(name, css, body):
    (out / f"{name}.html").write_text(f'<!doctype html><html lang="en"><head><meta charset="utf-8"><title>Review Master mockup: {name}</title><style>{BASE}{css}</style></head><body>{body}</body></html>')


TABCSS = """
.tabs{display:flex;padding:8px 8px 0;gap:4px;border-bottom:1px solid var(--line);flex:none}.tab{flex:1;text-align:center;padding:8px 0 9px;font-weight:600;font-size:12.5px;color:var(--mut);border-radius:8px 8px 0 0;border:1px solid transparent;border-bottom:0;margin-bottom:-1px}
.tab.on{color:var(--fg);background:var(--bg);border-color:var(--line)}.tab em{font-style:normal;background:#ffb454;color:#2b1c05;border-radius:99px;font-size:10.5px;padding:0 6px;margin-left:5px}
"""
# ---------- A1: tabs at the top of the sidebar; the note sits under the open item ----------
CSS1 = TABCSS + ".app{grid-template:48px 1fr 26px/292px 1fr}header,footer{grid-column:1/3}"
def left1(tab, second="This review", inner=None, cur="review"):
    tabs = f'<div class="tabs"><span class="tab{" on" if tab=="reviews" else ""}">Reviews<em>3</em></span><span class="tab{" on" if tab!="reviews" else ""}">{second}</span></div>'
    if tab == "reviews": inner = review_list(cur)
    elif inner is None: inner = reading_list(note_inline=True) + f'<div class="filesbox">{files()}</div>'
    return f'<aside class="left">{tabs}{inner}</aside>'
HEAD = f'<header><span class="logo">rvw</span>{TITLE}{BTNS}</header>'
page("a1-sidebar-tabs", CSS1, f"""<div class="app">{HEAD}{left1("review")}
<main>{BAR}<div class="codewrap">{code("gutter", open_line=60)}{thread_pop(f"top:{y(63)+4}px;left:88px;width:452px")}{minimap()}</div></main>{FOOT}</div>""")
page("a1-sidebar-tabs-reviews", CSS1, f"""<div class="app">{HEAD}{left1("reviews")}
<main>{BAR}<div class="codewrap">{code("gutter", hover_line=56)}{hover_pop(f"top:{y(56)+22}px;left:112px")}{CURSOR.format(f"top:{y(56)+8}px;left:96px")}{minimap()}</div></main>{FOOT}</div>""")

# ---------- A2: reviews always listed in a rail; note as a strip above the code; marks at the end of the line ----------
CSS2 = """
.app{grid-template:48px 1fr 26px/204px 264px 1fr}.rail{grid-row:1/4;background:#0b0d11;border-right:1px solid var(--line);overflow:hidden}header,footer{grid-column:2/4}
.rail .top{height:48px;display:flex;align-items:center;gap:10px;padding:0 14px;border-bottom:1px solid var(--line)}.rail .top span:last-child{margin-left:auto;color:var(--mut);font-size:11px}
.rail .rv{padding:6px 10px 6px 12px}.rail .rv b{white-space:normal;line-height:1.3;font-size:12px}.rail .rv small{font-size:10.5px}.rail .sec{padding:12px 12px 5px}
.strip{display:flex;gap:10px;align-items:center;height:30px;flex:none;padding:0 14px;border-bottom:1px solid var(--line);background:#121722;font-size:12px;color:#b9c0cf}.strip .tag{font-size:10px;font-weight:700;letter-spacing:.08em;color:#ff8a80;flex:none}.strip .tx{white-space:nowrap;overflow:hidden;text-overflow:ellipsis}.strip .more{margin-left:auto;flex:none;color:var(--mut);font-size:11px}
"""
page("a2-review-rail", CSS2, f"""<div class="app"><div class="rail"><div class="top"><span class="logo">rvw</span><span>⟨ collapse</span></div>{review_list()}</div>
<header>{TITLE}{BTNS}</header><aside class="left">{reading_list()}<div class="filesbox">{files()}</div></aside>
<main>{BAR}<div class="strip"><span class="tag">HIGH · 1 OF 5</span><span class="tx">{NOTE}</span><span class="more">▾ whole note</span></div>
<div class="codewrap">{code("eol", open_line=68)}{compose_pop(f"top:{y(68)+26}px;right:80px;width:348px;--ax:322px")}{minimap()}</div></main>{FOOT}</div>""")

# ---------- A3: the title is the switcher; the note is a card over the empty side of the code ----------
CSS3 = """
.app{grid-template:48px 1fr 26px/288px 1fr}header,footer{grid-column:1/3}
.sw{display:flex;align-items:center;gap:9px;padding:5px 10px 5px 12px;border:1px solid #39425a;border-radius:8px;background:var(--panel2)}.sw small{color:var(--mut);font-size:11px}.sw .n{background:#ffb454;color:#2b1c05;border-radius:99px;font-size:10.5px;font-weight:700;padding:0 6px}
.switch{position:absolute;z-index:8;top:44px;left:52px;width:430px;background:#1b202b;border:1px solid #39425a;border-radius:12px;box-shadow:0 24px 60px rgba(0,0,0,.65);overflow:hidden;padding-bottom:6px}
.switch .find{display:flex;align-items:center;gap:8px;padding:10px 14px;border-bottom:1px solid var(--line);color:#5f687a}.switch .find span:last-child{margin-left:auto}
.notecard{position:absolute;z-index:4;top:12px;right:88px;width:304px;background:#171c28;border:1px solid #2f3850;border-radius:10px;padding:10px 13px 12px;box-shadow:0 10px 30px rgba(0,0,0,.45);font-size:12.5px;line-height:1.6}
.notecard h3{margin:0 0 5px;font-size:10px;letter-spacing:.09em;color:#ff8a80;display:flex;justify-content:space-between}.notecard h3 span:last-child{color:var(--mut);letter-spacing:0;font-weight:400;font-size:11px}
"""
page("a3-title-switcher", CSS3, f"""<div class="app"><header><span class="logo">rvw</span><span class="sw"><b>Move sessions to the database</b><small>app</small><span class="n">+2 waiting</span><small>▾</small></span><span class="badge">BLOCKING</span>{BTNS}</header>
<aside class="left">{reading_list()}<div class="filesbox">{files()}</div></aside>
<main>{BAR}<div class="codewrap">{code("gutter")}{minimap()}<div class="notecard"><h3><span>NOTE · HIGH · 1 OF 5</span><span>hide ▴</span></h3>{NOTE}</div></div></main>
{FOOT}<div class="switch"><div class="find"><span>Find a review or a repository…</span><span><kbd>p</kbd></span></div>{review_list()}</div></div>""")

# ---------- A4: the same shell with no review open (exploring a repository) ----------
TOUR = [("login.rs","20–88",True,False),("password.rs","",True,False),("session.rs","41–76",False,True),("store.rs","",False,False),("middleware.rs","30–71",False,False),("token.rs","",False,False)]
TOUR_NOTE = "Sessions are rows in the database. <b>load</b> checks expiry as it reads, so nothing sweeps old rows. <b>touch</b> extends a session on every request."
def tour():
    o = ['<div class="sec"><span>READING LIST</span><span>2 of 6 read</span></div><div class="tourhead"><b>How login works</b><small>made by claude-code when you asked</small></div>']
    for i, (f, rng, read, cur) in enumerate(TOUR, 1):
        o.append(f'<div class="it{" cur" if cur else ""}{" read" if read else ""}"><i class="chk">{"✓" if read else ""}</i><span class="f">{i}. {f}</span><span class="r">{rng}</span></div>')
        if cur: o.append(f'<div class="it-note">{TOUR_NOTE}</div>')
    o.append('<div class="ask">+ Ask an agent for a reading list</div>')
    return "".join(o)
CSS4 = CSS1 + ".tourhead{padding:2px 14px 8px}.tourhead b{display:block;font-weight:600}.tourhead small{color:var(--mut);font-size:11px}.it-note b{color:#fff;font-weight:500}.ask{margin:8px 14px 2px;padding:6px 10px;border:1px dashed #39425a;border-radius:7px;color:var(--mut);font-size:12px}"
BAR4 = '<div class="bar"><b>src / auth / session.rs</b><span>at</span><span class="sel">main 9c1e ▾</span><span>nothing to compare with</span><div class="seg"><i>Compare with… <kbd>Shift</kbd><kbd>d</kbd></i></div></div>'
FOOT4 = FOOT.replace('<span><kbd>x</kbd> check off and next</span>', '<span><kbd>x</kbd> check off and next</span>').replace("Rust · revision 1 · ", "Rust · ")
MARKS4 = {56: ("an", "i", ""), 60: ("com", "1", "")}
MINI4 = [(31, "com"), (56, "an"), (60, "com"), (150, "an")]
page("a4-exploring", CSS4, f"""<div class="app"><header><span class="logo">rvw</span><h1>app</h1><span class="hsub">main · no review open</span><span class="grow"></span><span class="hsub">Comments here go to the next agent that works in this repository.</span></header>
{left1("repo", second="app", inner=tour() + f'<div class="filesbox">{files(status=False)}</div>', cur="repo")}
<main>{BAR4}<div class="codewrap nodiff">{code("gutter", hover_line=60, diff=False, marks=MARKS4)}{hover_pop(f"top:{y(60)-PAD-200+22+206}px;left:68px", src="You · note · lines 60–62 · 2 days ago · not picked up yet", text="Expired rows are never deleted. Worth a cleanup job at some point.", cls="rep")}{CURSOR.format(f"top:{y(60)-200+208}px;left:60px")}{minimap(diff=False, marks=MINI4)}</div></main>{FOOT4}</div>""")
print("ok")
