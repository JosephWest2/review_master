"""Round 3 mockups: one list of everything, and plain comment and question boxes.

Follows round 2 (solid code, marks strip, no right panel, plain header).
New here: `c` opens a comment box and `q` a question box, and neither has
anything to choose. Two ways of moving between reviews are shown:

  b1 to b3  a rail that is one list of everything, newest first, with a filter,
            and resolved items folded at the bottom
  b4, b5    no rail; the top left opens a full-screen launcher with reviews
            and repositories side by side

    python3 docs/mockups/round3.py docs/mockups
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
MARKS = {56: ("an", "i", ""), 60: ("com", "2", ""), 68: ("draft", "…", ""), 73: ("done", "✓", ""), 84: ("an", "i", "")}
MINI = [(14, "q"), (56, "an"), (60, "com"), (68, "draft"), (73, "done"), (84, "an"), (128, "com"), (171, "an"), (190, "com")]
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
<div class="p-head"><span class="kind com">Comment</span><span>lines 60–62</span><span class="p-state">claude-code is working on it</span><span class="x">Esc</span></div>
<div class="cm"><b>You</b><p>This leaves the expired row in the table. Delete it here or the table grows forever.</p></div>
<div class="cm agent"><b>claude-code</b><p>Agreed. Deleting on read, with a test. A revision is coming.</p></div>
<div class="p-reply"><span>Reply…</span><span class="acts"><em>Resolve</em><kbd>Ctrl</kbd><kbd>Enter</kbd></span></div></div>'''

def compose_pop(style):
    return f'''<div class="pop compose" style="{style}"><i class="arrow"></i>
<div class="p-head"><span class="kind com">Comment</span><span>line 68 · to claude-code</span><span class="x" style="margin-left:auto">Esc</span></div>
<div class="bl-text">Should this return NotFound when no row was updated?<i class="caret"></i></div>
<div class="bl-foot"><kbd>Ctrl</kbd><kbd>Enter</kbd> post · <kbd>Ctrl</kbd><kbd>Space</kbd> dictate</div></div>'''

def question_pop(style):
    return f'''<div class="pop ask" style="{style}"><i class="arrow"></i>
<div class="p-head"><span class="kind q">Question</span><span class="mono">Session::from_row</span><span class="x" style="margin-left:auto">Esc</span></div>
<div class="cm"><b>You</b><p>What happens if expires_at is NULL?</p></div>
<div class="cm agent"><b>Assistant</b><p>It is read as an <code>Option</code>, and <code>None</code> is treated as never expiring (<u>row.rs:41</u>). So a row with NULL passes the check on line 60 and the session never ends.</p></div>
<div class="p-reply"><span>Ask a follow-up…</span><span class="acts"><kbd>Enter</kbd></span></div></div>'''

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
.tc{background:#3a3016;color:#ffcb6b;font-size:10px;padding:0 5px;border-radius:99px}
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
.row{display:grid;grid-template-columns:30px 30px 20px 12px 1fr;height:20px;line-height:20px;position:relative}.m.rg{position:absolute;right:84px;top:2.5px}.ln{color:#4b5366;text-align:right;padding-right:5px;font:11px "JetBrains Mono",ui-monospace,monospace;line-height:20px}.sg{color:var(--mut);text-align:center;font-family:ui-monospace,monospace}.mk{display:grid;place-items:center}.c{white-space:nowrap}
.row.add{background:var(--add)}.row.add .ln{background:var(--addg);color:#9bd4a8}.row.del{background:var(--del)}.row.del .ln{background:var(--delg);color:#e8a2a2}
.row.target .c{background:linear-gradient(90deg,rgba(122,162,247,.20),transparent 70%)}.row.target .mk{box-shadow:inset 3px 0 var(--accent)}
.row.rng .mk{box-shadow:inset -2px 0 #ffcb6b}.row.rng.open .c{background:rgba(255,203,107,.09)}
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
.pop.compose{border-color:#8a7334;box-shadow:0 0 0 3px rgba(255,203,107,.10),0 18px 50px rgba(0,0,0,.6)}.pop.compose .arrow{border-color:#8a7334}.pop.ask{border-color:#2c7d72;box-shadow:0 0 0 3px rgba(79,214,190,.10),0 18px 50px rgba(0,0,0,.6)}.pop.ask .arrow{border-color:#2c7d72}.pop.ask .cm.agent b{color:#4fd6be}.pop.ask code{color:#ffcb6b}.pop.ask u{color:#82aaff;text-underline-offset:2px}
.kind{font-weight:700;font-size:11px;letter-spacing:.02em}.kind.com{color:#ffcb6b}.kind.q{color:#4fd6be}
.bl-intents{display:flex;gap:6px;padding:9px 12px 0;font-size:11px;align-items:center;white-space:nowrap}.bl-intents span{padding:1px 8px;border-radius:99px;border:1px solid var(--line);color:var(--mut)}.bl-intents .on{background:#1d2740;color:var(--accent);border-color:#3b4c7a}.bl-intents .where{margin-left:auto;border:0;padding:0}
.bl-text{padding:10px 12px 22px;font-size:13px;line-height:1.5}.bl-foot{padding:6px 12px;border-top:1px solid var(--line);font-size:10.5px;color:var(--mut);white-space:nowrap}
.pop.hover{padding:8px 12px;border-color:#4a3d7a;background:#1d1c33;max-width:430px;line-height:1.5}.pop.hover.rep{border-color:#39425a;background:#1b202b}.pop.hover.rep .an-src{color:#ffcb6b}
.mini{position:absolute;z-index:3;right:0;top:0;bottom:0;width:72px;border-left:1px solid var(--line);background:#0c0e12;overflow:hidden}
.mini i{position:absolute;height:2px;background:#353c4c;border-radius:1px}.mini .ad{background:#3c8a56}.mini .rm{left:0;width:3px;height:4px;background:#f05a5a;border-radius:0}
.mini .vp{left:0;right:0;height:auto;background:rgba(124,133,151,.12);border-top:1px solid #3a4152;border-bottom:1px solid #3a4152;border-radius:0}
.mini b{position:absolute;right:4px;width:9px;height:9px;border-radius:50%;box-shadow:0 0 0 2px #0c0e12}.mini .an{background:#b38cff}.mini .com{background:#ffcb6b}.mini .fix{background:#ff8a80}.mini .q{background:#4fd6be}.mini .done{background:#566077}.mini .draft{border:1.5px dashed #ffcb6b}.nodiff .row{grid-template-columns:34px 20px 12px 1fr}.nodiff .row.rng .mk{box-shadow:inset -2px 0 #5d7cc4}.an-src{font-size:10.5px;color:#c9a9ff}.pop.hover code{color:#ffcb6b}
.cursor{position:absolute;z-index:9;filter:drop-shadow(0 1px 2px rgba(0,0,0,.6))}
footer{display:flex;gap:16px;align-items:center;padding:0 14px;background:var(--panel);border-top:1px solid var(--line);font-size:11px;color:var(--mut)}footer .r{margin-left:auto}
"""
FOOT = '<footer><span><kbd>c</kbd> comment</span><span><kbd>q</kbd> ask</span><span><kbd>g</kbd> definition</span><span><kbd>w</kbd> where used</span><span><kbd>x</kbd> check off and next</span><span><kbd>n</kbd> annotations</span><span><kbd>e</kbd> explorer</span><span><kbd>?</kbd> all keys</span><span class="r">Rust · revision 1 · target: <span class="mono">Session::from_row</span>, line 57</span></footer>'
BAR = '<div class="bar"><b>src / auth / session.rs</b><span>at</span><span class="sel">review head 4b77</span><span>compared with</span><span class="sel">review base 9c1e ▾</span><div class="seg"><i class="on">Unified</i><i>Split</i><i>Changes only</i></div></div>'
BTNS = '<span class="grow"></span><button class="btn">Request changes <kbd>r 1</kbd></button><button class="btn go">Approve <kbd>r 2</kbd></button>'
TITLE = '<h1>Move sessions to the database</h1><span class="badge">BLOCKING</span>'

def page(name, css, body):
    (out / f"{name}.html").write_text(f'<!doctype html><html lang="en"><head><meta charset="utf-8"><title>Review Master mockup: {name}</title><style>{BASE}{css}</style></head><body>{body}</body></html>')



# ---------- the rail: one list of everything ----------
ITEMS_Q = [  # title, sub, age, blocking, new activity
 ("Move sessions to the database", "app · claude-code", "4m", True, False),
 ("Stream or buffer the export?", "billing · codex", "12m", True, True),
 ("Docs tidy-up", "app · claude-code", "1h", False, False),
 ("app", "exploring · main", "2h", False, False),
 ("Retry webhook delivery", "billing · codex · revision 2", "3h", False, True),
 ("Bump tokio to 1.44", "infra · claude-code", "yesterday", False, False),
]
DONE_Q = [("Rate limit per token", "app · Approved", "yesterday"), ("Fix flaky login test", "app · Seen", "2d"),
          ("Drop legacy cookies", "billing · Withdrawn by agent", "3d"), ("Trim the Docker image", "infra · Resolved by you", "4d")]
def rail(cur=0, repo=None, expanded=False, hover=None):
    items = [(i, it) for i, it in enumerate(ITEMS_Q) if repo is None or it[1].startswith(repo) or it[0] == repo]
    tok = f'<span class="tok">{repo} ×</span>' if repo else ""
    o = [f'<div class="top"><span class="logo">rvw</span><span>⟨</span></div>',
         f'<div class="flt">{tok}<span>{"" if repo else "Filter"}</span></div>',
         f'<div class="fl2"><span class="chip2">Blocking</span><span>{len(items)} of {len(ITEMS_Q)}</span><span class="r">Newest ▾</span></div>' if repo else
         f'<div class="fl2"><span class="chip2">Blocking</span><span class="r">Newest ▾</span></div>']
    for i, (title, sub, age, blk, new) in items:
        cls = "qi" + (" cur" if i == cur else "") + (" new" if new else "") + (" hov" if i == hover else "")
        right = '<span class="rs">✓ Resolve</span>' if i == hover else f'<span class="t">{age}</span>'
        o.append(f'<div class="{cls}"><b>{title}</b>{right}<small>{sub}</small>{"<span class=blk>BLOCKING</span>" if blk else "<span></span>"}</div>')
    done = [d for d in DONE_Q if repo is None or d[1].startswith(repo)]
    if expanded:
        o.append(f'<div class="rsec">▾ Resolved · {len(done) if repo else 14}</div>')
        for title, sub, age in done: o.append(f'<div class="qi old"><b>{title}</b><span class="t">{age}</span><small>{sub}</small><span></span></div>')
    else:
        o.append('<div class="rsec">▸ Resolved · 14</div>')
    return f'<div class="rail">{"".join(o)}</div>'

CSSR = """
.app{grid-template:48px 1fr 26px/236px 256px 1fr}header,footer{grid-column:2/4}
.rail{grid-row:1/4;background:#0b0d11;border-right:1px solid var(--line);overflow:hidden;position:relative}
.rail .top{height:48px;display:flex;align-items:center;padding:0 14px;border-bottom:1px solid var(--line)}.rail .top span:last-child{margin-left:auto;color:var(--mut)}
.flt{margin:10px 10px 7px;display:flex;align-items:center;gap:6px;height:28px;padding:0 9px;border:1px solid var(--line);border-radius:7px;background:#11141a;color:#5f687a;font-size:12px}
.flt .tok{background:#1d2740;color:#9db8f5;border-radius:5px;padding:0 6px;font-size:11px;line-height:18px}
.fl2{display:flex;align-items:center;gap:8px;padding:0 12px 9px;font-size:11px;color:var(--mut);border-bottom:1px solid var(--line);margin-bottom:5px}.chip2{border:1px solid var(--line);border-radius:99px;padding:1px 9px}.fl2 .r{margin-left:auto}
.qi{display:grid;grid-template-columns:1fr auto;gap:2px 8px;align-items:baseline;padding:8px 10px 8px 12px;margin:1px 6px;border-radius:8px}
.qi b{font-weight:500;font-size:12.5px;line-height:1.3}.qi small{color:var(--mut);font-size:11px}.qi .t{color:var(--mut);font-size:10.5px}.qi .blk{font-size:9px;font-weight:700;letter-spacing:.06em;color:#ffb454}
.qi.cur{background:#1a2238;box-shadow:inset 2px 0 var(--accent)}.qi.cur b{color:#fff}.qi.hov{background:#14181f}
.qi.new b:before{content:"";display:inline-block;width:6px;height:6px;border-radius:50%;background:var(--accent);margin-right:6px;vertical-align:2px}
.qi .rs{font-size:10.5px;color:var(--fg);border:1px solid #39425a;border-radius:5px;padding:0 6px;background:#1b202b}
.qi.old b{color:#8f98aa;font-weight:400}.rsec{margin:10px 12px 4px;padding-top:10px;border-top:1px solid var(--line);font-size:11px;color:var(--mut);letter-spacing:.03em}
.strip{display:flex;gap:10px;align-items:center;height:30px;flex:none;padding:0 14px;border-bottom:1px solid var(--line);background:#121722;font-size:12px;color:#b9c0cf}.strip .tag{font-size:10px;font-weight:700;letter-spacing:.08em;color:#ff8a80;flex:none}.strip .tx{white-space:nowrap;overflow:hidden;text-overflow:ellipsis}.strip .more{margin-left:auto;flex:none;color:var(--mut);font-size:11px}
.btn.quiet{background:transparent;color:var(--mut)}
.tourhead{padding:2px 14px 8px}.tourhead b{display:block;font-weight:600}.tourhead small{color:var(--mut);font-size:11px}.it-note b{color:#fff;font-weight:500}.ask{margin:8px 14px 2px;padding:6px 10px;border:1px dashed #39425a;border-radius:7px;color:var(--mut);font-size:12px}
"""
def side(note_inline): return f'<aside class="left">{reading_list(note_inline=note_inline)}<div class="filesbox">{files()}</div></aside>'

# B1: the list; a comment box open; note as a line above the code; icons on the right
page("b1-one-list", CSSR, f"""<div class="app">{rail()}<header>{TITLE}{BTNS}</header>{side(False)}
<main>{BAR}<div class="strip"><span class="tag">HIGH · 1 OF 5</span><span class="tx">{NOTE}</span><span class="more">▾ whole note</span></div>
<div class="codewrap">{code("right", open_line=68)}{compose_pop(f"top:{y(68)+26}px;right:80px;width:348px;--ax:322px")}{minimap()}</div></main>{FOOT}</div>""")

# B2: filtered to one repository, resolved unfolded; a question box open; note under the item; icons on the left
MARKS2 = dict(MARKS); MARKS2[57] = ("q", "?", "")
MINI2 = MINI + [(57, "q")]
page("b2-filter-and-question", CSSR, f"""<div class="app">{rail(repo="app", expanded=True, hover=2)}<header>{TITLE}{BTNS}</header>{side(True)}
<main>{BAR}<div class="codewrap">{code("gutter", open_line=57, marks=MARKS2)}{question_pop(f"top:{y(58)+4}px;left:296px;width:452px;--ax:30px")}{minimap(marks=MINI2)}</div></main>{FOOT}
{CURSOR.format("top:226px;left:196px")}</div>""")

# B3: an exploring item in the same list
TOUR = [("login.rs","20–88",True,False),("password.rs","",True,False),("session.rs","41–76",False,True),("store.rs","",False,False),("middleware.rs","30–71",False,False),("token.rs","",False,False)]
TOUR_NOTE = "Sessions are rows in the database. <b>load</b> checks expiry as it reads, so nothing sweeps old rows. <b>touch</b> extends a session on every request."
def tour():
    o = ['<div class="sec"><span>READING LIST</span><span>2 of 6 read</span></div><div class="tourhead"><b>How login works</b><small>made by claude-code when you asked</small></div>']
    for i, (f, rng, read, cur) in enumerate(TOUR, 1):
        o.append(f'<div class="it{" cur" if cur else ""}{" read" if read else ""}"><i class="chk">{"✓" if read else ""}</i><span class="f">{i}. {f}</span><span class="r">{rng}</span></div>')
        if cur: o.append(f'<div class="it-note">{TOUR_NOTE}</div>')
    o.append('<div class="ask">+ Ask an agent for a reading list</div>')
    return "".join(o)
BAR4 = '<div class="bar"><b>src / auth / session.rs</b><span>at</span><span class="sel">main 9c1e ▾</span><span>nothing to compare with</span><div class="seg"><i>Compare with… <kbd>Shift</kbd><kbd>d</kbd></i></div></div>'
MARKS4 = {56: ("an", "i", ""), 60: ("com", "1", "")}
MINI4 = [(31, "com"), (56, "an"), (60, "com"), (150, "an")]
page("b3-exploring-in-the-list", CSSR, f"""<div class="app">{rail(cur=3)}<header><h1>app</h1><span class="hsub">exploring · main</span><span class="grow"></span><button class="btn quiet">Resolve</button></header>
<aside class="left">{tour()}<div class="filesbox">{files(status=False)}</div></aside>
<main>{BAR4}<div class="codewrap nodiff">{code("gutter", hover_line=60, diff=False, marks=MARKS4)}{hover_pop(f"top:{y(60)-200+228}px;left:52px", src="Comment · You · lines 60–62 · 2 days ago · not picked up yet", text="Expired rows are never deleted. Worth a cleanup job at some point.", cls="rep")}{CURSOR.format(f"top:{y(60)-200+208}px;left:42px")}{minimap(diff=False, marks=MINI4)}</div></main>{FOOT.replace("Rust · revision 1 · ", "Rust · ")}</div>""")

# ---------- B4: the full-screen launcher ----------
CSSL = """
.launch{height:900px;display:flex;flex-direction:column;background:#0b0d11}
.ltop{height:64px;flex:none;display:flex;align-items:center;padding:0 28px;border-bottom:1px solid var(--line)}.ltop .esc{color:var(--mut);font-size:12px;width:180px;text-align:right;white-space:nowrap}.ltop .logo{width:180px}
.lfind{flex:0 0 640px;margin:0 auto;height:38px;border:1px solid #39425a;border-radius:10px;background:#11141a;display:flex;align-items:center;padding:0 14px;color:#5f687a;font-size:13.5px;box-shadow:0 0 0 3px rgba(122,162,247,.08)}
.lbody{flex:1;display:grid;grid-template-columns:1.7fr 1fr;min-height:0}.lcol{padding:22px 28px;overflow:hidden}.lcol+.lcol{border-left:1px solid var(--line)}
.lh{display:flex;align-items:center;gap:10px;margin:0 12px 10px}.lh h2{font-size:15px;margin:0;font-weight:600}.lh .n{color:var(--mut);font-size:12.5px}.lh .r{margin-left:auto;color:var(--mut);font-size:12px}
.chip2{border:1px solid var(--line);border-radius:99px;padding:1px 10px;font-size:11.5px;color:var(--mut)}
.lr{display:grid;grid-template-columns:14px 1fr 110px 112px 76px;align-items:center;gap:12px;padding:9px 12px;border-radius:9px;font-size:13px}
.lr b{font-weight:500}.lr small{display:block;color:var(--mut);font-size:11.5px;margin-top:1px}.lr .c2{color:var(--mut);font-size:12px}.lr .t{color:var(--mut);font-size:12px;text-align:right}
.lr .blk{font-size:9.5px;font-weight:700;letter-spacing:.06em;color:#ffb454}.lr.cur{background:#1a2238;box-shadow:inset 2px 0 var(--accent)}
.lr i{width:7px;height:7px;border-radius:50%}.lr.new i{background:var(--accent)}.lr.old b{color:#8f98aa;font-weight:400}
.lsub{display:flex;font-size:11px;letter-spacing:.08em;color:var(--mut);margin:16px 12px 6px;padding-top:14px;border-top:1px solid var(--line)}.lsub span:last-child{margin-left:auto;letter-spacing:0}
.repo{display:grid;grid-template-columns:1fr auto;gap:3px 12px;align-items:center;padding:12px 14px;border:1px solid var(--line);border-radius:10px;margin-bottom:10px;background:#101319}
.repo b{font-size:13.5px;font-weight:600}.repo small{color:var(--mut);font-size:11.5px}.repo .go{grid-row:1/3;grid-column:2;font-size:12px;border:1px solid #39425a;border-radius:7px;padding:5px 12px;color:var(--fg)}.repo .y{color:#ffcb6b}
.open{border:1px dashed #39425a;border-radius:10px;padding:11px 14px;color:var(--mut);font-size:12.5px}
"""
def lr(cls, title, sub, mode, state, age):
    return f'<div class="lr {cls}"><i></i><div><b>{title}</b><small>{sub}</small></div><span class="{"blk" if mode else "c2"}">{"BLOCKING" if mode else ""}</span><span class="c2">{state}</span><span class="t">{age}</span></div>'
def repo(name, a, b, yellow=False):
    return f'<div class="repo"><b>{name}</b><span class="go">Explore</span><small class="{"y" if yellow else ""}">{a}{" · " + b if b else ""}</small></div>'
page("b4-launcher", CSSL, f"""<div class="launch"><div class="ltop"><span class="logo">rvw</span><div class="lfind">Jump to a review or a repository…</div><span class="esc"><kbd>Esc</kbd> back to the code</span></div>
<div class="lbody"><div class="lcol">
<div class="lh"><h2>Reviews</h2><span class="n">5 open</span><span class="chip2">Blocking</span><span class="r">Newest ▾</span></div>
{lr("cur", "Move sessions to the database", "app · claude-code", True, "3 of 10 read", "4m")}
{lr("new", "Stream or buffer the export?", "billing · codex · a question", True, "new", "12m")}
{lr("", "Docs tidy-up", "app · claude-code", False, "not opened", "1h")}
{lr("new", "Retry webhook delivery", "billing · codex · revision 2", False, "new revision", "3h")}
{lr("", "Bump tokio to 1.44", "infra · claude-code", False, "1 of 2 read", "yesterday")}
<div class="lsub"><span>RESOLVED · 14</span><span>show all</span></div>
{lr("old", "Rate limit per token", "app · claude-code", False, "Approved", "yesterday")}
{lr("old", "Fix flaky login test", "app · claude-code", False, "Seen", "2d")}
{lr("old", "Drop legacy cookies", "billing · codex", False, "Withdrawn", "3d")}
{lr("old", "Trim the Docker image", "infra · claude-code", False, "Resolved by you", "4d")}
</div><div class="lcol">
<div class="lh"><h2>Repositories</h2><span class="n">click a name to show only its reviews</span></div>
{repo("app", "main · 2 open reviews", "explored 2h ago")}
{repo("billing", "main · 2 open reviews", "2 comments waiting for an agent", True)}
{repo("infra", "main · 1 open review", "")}
{repo("docs-site", "main · no reviews", "explored last week")}
<div class="open">+ Open a folder</div>
</div></div></div>""")

# ---------- B5: the review screen that goes with the launcher (no rail) ----------
CSS5 = """.app{grid-template:48px 1fr 26px/280px 1fr}header,footer{grid-column:1/3}
.lbtn{display:flex;align-items:center;gap:8px;padding:5px 10px;border:1px solid #39425a;border-radius:8px;background:var(--panel2)}.lbtn em{font-style:normal;background:#ffb454;color:#2b1c05;border-radius:99px;font-size:10.5px;font-weight:700;padding:0 6px}.lbtn small{color:var(--mut);font-size:10px}"""
page("b5-no-rail", CSS5, f"""<div class="app"><header><span class="lbtn"><span class="logo">rvw</span><em>5</em><small>▾</small></span>{TITLE}{BTNS}</header>{side(True)}
<main>{BAR}<div class="codewrap">{code("gutter", open_line=60)}{thread_pop(f"top:{y(63)+4}px;left:58px;width:452px")}{minimap()}</div></main>{FOOT}</div>""")
print("ok")
