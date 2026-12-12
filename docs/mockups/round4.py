"""Round 4 mockups: a right panel that can be put away.

Follows rounds 2 and 3. The right panel returns, because three things need a
home: a chat with the assistant (which can also write a reading list), the
note for the open file, and the summary of the whole review. Each screen puts
them somewhere different, and both side panels collapse.

    python3 docs/mockups/round4.py docs/mockups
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
EYE = '<svg class="eye" width="15" height="11" viewBox="0 0 14 10"><path d="M1 5c1.6-2.7 3.6-4 6-4s4.4 1.3 6 4c-1.6 2.7-3.6 4-6 4S2.6 7.7 1 5z" fill="none" stroke="currentColor" stroke-width="1.2"/><circle cx="7" cy="5" r="1.8" fill="currentColor"/></svg>'
EYE_OFF = EYE.replace('class="eye"', 'class="eye off"').replace('</svg>', '<path d="M2 9.5L12 .5" stroke="currentColor" stroke-width="1.3"/></svg>')
def reading_list(note_inline=False):
    o = [f'<div class="sec"><span>READING LIST</span><span class="rl">3 of 10 read{EYE}</span></div>']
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
FUNNEL = '<svg width="10" height="10" viewBox="0 0 10 10"><path d="M0 1h10L6.2 5.6V9.4L3.8 8.2V5.6z" fill="currentColor"/></svg>'
# The tree that is left by: include ^src/, exclude test|\.lock$, contains SessionStore, changed only
FTREE = [(0,"app","open","6"),(1,"src","open","6"),(2,"auth","open","4"),(3,"login.rs","file","M"),(3,"middleware.rs","file","M"),
 (3,"session.rs","sel","M"),(3,"store.rs","file","M"),(2,"db","open","2"),(3,"mod.rs","file","M"),(3,"sessions.rs","file","A")]
def filter_panel():
    return ('<div class="fpanel"><label>Include</label><div class="in"><span>^src/</span><small>.*</small></div>'
            '<label>Exclude</label><div class="in"><span>test|\\.lock$</span><small>.*</small></div>'
            '<label>Contains</label><div class="in focus"><span>SessionStore<i class="caret"></i></span></div>'
            '<div class="row"><span class="cb"><i>✓</i>Changed only</span><span class="clr">Clear</span></div></div>'
            '<div class="fcount">6 of 214 files</div>')
def files(status=True, flt=False):
    btn = f'<span class="fbtn on">{FUNNEL}Filter<em>4</em></span>' if flt else f'<span class="fbtn">{FUNNEL}Filter</span>'
    o = [f'<div class="sec"><span>FILES</span>{btn}</div>{filter_panel() if flt else ""}<div class="tree">']
    for d, name, kind, st in (FTREE if flt else TREE):
        if not status: st = ""
        isdir = kind in ("dir", "open")
        arrow = ("▾" if kind == "open" else "▸") if isdir else ""
        cls = "tr" + (" dir" if isdir else "") + (" sel" if kind == "sel" else "") + (f" st-{st}" if st and not isdir else "") + (" touched" if st else "")
        pd = f'<i class="pd {LISTED[name]}"></i>' if status and name in LISTED and not isdir and not (flt and d == 3 and name == "mod.rs") else ""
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
.it{display:flex;align-items:center;gap:8px;padding:3px 14px 3px 24px;font-size:12.5px}.it .f{flex:1}.it .r{color:var(--mut);font-size:11px}.it.read .f{color:var(--mut)}
.it.cur{background:#1d2740;box-shadow:inset 2px 0 var(--accent)}.chk{width:13px;height:13px;border:1px solid #3a4152;border-radius:3px;font-size:9px;font-style:normal;display:grid;place-items:center;color:#7fd88f}
.tc{background:#3a3016;color:#ffcb6b;font-size:10px;padding:0 5px;border-radius:99px}
.it-note{font-size:12px;line-height:1.55;color:#b9c0cf;padding:7px 14px 9px 35px;background:#182036;box-shadow:inset 2px 0 var(--accent);border-bottom:1px solid var(--line)}
.filesbox{border-top:1px solid var(--line);margin-top:8px;flex:1;overflow:hidden}
.rl{display:inline-flex;align-items:center;gap:8px}.eye{color:#a9b1c2}.eye.off{color:var(--accent)}
.fbtn{display:inline-flex;align-items:center;gap:5px;border:1px solid var(--line);border-radius:6px;padding:2px 8px;letter-spacing:0;font-size:11px;color:var(--mut)}.fbtn.on{color:#a9c1ff;border-color:#3a4a78;background:#1a2238}.fbtn em{font-style:normal;font-weight:600;background:var(--accent);color:#0e1014;border-radius:99px;padding:0 5px;font-size:10px;line-height:14px}
.fpanel{padding:2px 14px 8px;display:grid;grid-template-columns:56px 1fr;gap:6px 8px;align-items:center;font-size:12px;color:var(--mut)}.fpanel .in{display:flex;justify-content:space-between;align-items:center;border:1px solid var(--line);border-radius:6px;background:#11141a;padding:3px 8px;color:var(--fg);font:12px "JetBrains Mono",ui-monospace,Menlo,Consolas,monospace;height:25px}.fpanel .in small{color:#5b6475;font-size:11px}.fpanel .in.focus{border-color:var(--accent)}
.fpanel .row{grid-column:1/-1;display:flex;justify-content:space-between;align-items:center;padding-top:2px}.fpanel .cb{display:flex;align-items:center;gap:7px;color:var(--fg)}.fpanel .cb i{width:13px;height:13px;border-radius:3px;background:var(--accent);color:#0e1014;font-style:normal;font-size:9px;font-weight:700;display:flex;align-items:center;justify-content:center;line-height:1;padding-bottom:3px}.fpanel .clr{font-size:11.5px}
.fcount{padding:6px 14px 5px;border-top:1px solid var(--line);font-size:11px;color:var(--mut)}
.seg{display:flex;border:1px solid var(--line);border-radius:6px;overflow:hidden}.seg i{font-style:normal;padding:3px 10px}.seg .on{background:var(--panel2);color:var(--fg)}.seg.sm{letter-spacing:0;font-size:10.5px}.seg.sm i{padding:1px 7px}
.tr{display:flex;align-items:center;gap:5px;height:19px;font-size:12.5px;color:#8f98aa;padding-right:14px}.tr .ar{width:10px;font-size:9px;color:#5b6475}.tr .nm{flex:1}.tr.dir{color:#a9b1c2}
.tr.touched .nm{color:var(--fg)}.tr .st{font:600 10.5px Inter;width:12px;text-align:center}.st-M .st{color:#ffcb6b}.st-A .st{color:#7fd88f}.st-D .st{color:#ff8a80}.st-D .nm{text-decoration:line-through;color:#a9777a!important}
.pd{width:6px;height:6px;border-radius:50%;flex:none}.pd.high{background:#ff8a80}.pd.medium{background:#ffcb6b}.pd.low{background:#82aaff}
.tr .cnt{font-size:10px;color:#ffcb6b;background:#2b2618;border-radius:99px;padding:0 6px}.tr.sel{background:#1d2740;box-shadow:inset 2px 0 var(--accent)}.tr.sel .nm{color:#fff}
main{overflow:hidden;display:flex;flex-direction:column;min-width:0}
.bar{display:flex;align-items:center;gap:12px;padding:0 14px;height:38px;flex:none;border-bottom:1px solid var(--line);font-size:12px;color:var(--mut)}.bar b{color:var(--fg);font-weight:500}.bar .sel{border:1px solid var(--line);padding:2px 8px;border-radius:5px;background:var(--panel)}.bar .seg{margin-left:auto}.cmp{display:inline-flex;align-items:center;gap:6px;border:1px solid var(--line);padding:2px 9px;border-radius:6px;background:var(--panel);font-size:12px}.vs{color:var(--mut);font-size:11.5px;margin:0 -4px}.cmp b{color:var(--fg);font-weight:600}.cmp.off b{color:var(--mut);font-weight:400}.cmp.open{border-color:var(--accent)}.cmp small{color:var(--mut);font-size:10px}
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
CMP = '<span class="cmp"><b>sessions-to-db</b><small>▾</small></span><span class="vs">vs</span><span class="cmp"><b>main</b><small>▾</small></span>'
BAR = f'<div class="bar"><b>src / auth / session.rs</b>{CMP}<div class="seg"><i class="on">Unified</i><i>Split</i><i>Changes only</i></div></div>'
SBTN = '<button class="btn sum">Summary</button>'
BTNS_ONLY = '<button class="btn">Request changes <kbd>r 1</kbd></button><button class="btn go">Approve <kbd>r 2</kbd></button>'
BTNS_S = '<span class="grow"></span>' + SBTN + BTNS_ONLY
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
.btn.sum{background:transparent;color:#b9c0cf;margin-right:6px}.btn.sum.open{border-color:var(--accent);color:#fff;background:#1a2238}
.tourhead{padding:2px 14px 8px}.tourhead b{display:block;font-weight:600}.tourhead small{color:var(--mut);font-size:11px}.it-note b{color:#fff;font-weight:500}.ask{margin:8px 14px 2px;padding:6px 10px;border:1px dashed #39425a;border-radius:7px;color:var(--mut);font-size:12px}
"""
def side(note_inline, flt=False): return f'<aside class="left">{reading_list(note_inline=note_inline)}<div class="filesbox">{files(flt=flt)}</div></aside>'


SUMMARY = "Sessions move from an in-memory map to a database table, so they survive a restart. Expiry is checked when a session is read, and the sweeper is removed."
PCSS = """
.panel{background:var(--panel);border-left:1px solid var(--line);display:flex;flex-direction:column;overflow:hidden}
.ph{display:flex;justify-content:space-between;font-size:10.5px;letter-spacing:.09em;color:var(--mut);padding:12px 14px 6px;font-weight:600}.ph span:last-child{letter-spacing:0;font-weight:400}
.pt{font-size:12.5px;line-height:1.6;padding:0 14px 12px;border-bottom:1px solid var(--line);color:#c5cbd8}.pt small{display:block;color:var(--mut);font-size:11px;margin-top:4px}.pt b{color:#fff;font-weight:500}
.chat{flex:1;display:flex;flex-direction:column;min-height:0}.msgs{flex:1;padding:4px 14px;display:flex;flex-direction:column;gap:10px;justify-content:flex-end}
.msg{font-size:12.5px;line-height:1.55}.msg.me{align-self:flex-end;background:#1d2740;border-radius:10px 10px 2px 10px;padding:7px 10px;max-width:88%}
.msg.ai b{display:block;font-size:11px;color:#4fd6be;margin-bottom:2px}.msg u{color:#82aaff;text-underline-offset:2px}
.did{align-self:flex-start;font-size:11px;border:1px solid #2c7d72;color:#4fd6be;border-radius:99px;padding:1px 10px}
.sugg2{display:flex;flex-wrap:wrap;gap:6px}.sugg2 span{font-size:11.5px;border:1px solid var(--line);border-radius:99px;padding:2px 10px;color:#a9b1c2}
.ctl{display:flex;align-items:center;gap:6px;padding:0 12px 11px;font-size:11px;color:#a9b1c2;flex:none}.ctl .pick{border:1px solid var(--line);border-radius:6px;padding:1px 7px;background:#11141a}.ctl .sep{flex:1}.ctl .lab{color:var(--mut);margin-right:3px}
.inp{margin:10px 12px 8px;border:1px solid #39425a;border-radius:10px;background:#11141a;padding:9px 11px;color:#5f687a;font-size:12.5px;display:flex;flex:none}.inp span:last-child{margin-left:auto}
.tg{width:22px;height:16px;border:1.5px solid #5b6475;border-radius:4px;position:relative;flex:none}.tg:after{content:"";position:absolute;right:0;top:0;bottom:0;width:7px;background:#5b6475}.tg.l:after{left:0;right:auto}.tg.on{border-color:var(--accent)}.tg.on:after{background:var(--accent)}
.lbtn{display:flex;align-items:center;gap:8px;padding:5px 10px;border:1px solid #39425a;border-radius:8px;background:var(--panel2)}.lbtn em{font-style:normal;background:#ffb454;color:#2b1c05;border-radius:99px;font-size:10.5px;font-weight:700;padding:0 6px}.lbtn small{color:var(--mut);font-size:10px}
"""
LBTN = '<span class="lbtn"><span class="logo">rvw</span><em>5</em><small>▾</small></span>'
def chat(msgs, hint="Ask about this review…"):
    return f'<div class="chat"><div class="ph"><span>ASSISTANT</span><span><kbd>a</kbd></span></div><div class="msgs">{msgs}</div><div class="inp"><span>{hint}</span><span><kbd>Ctrl</kbd><kbd>Space</kbd></span></div><div class="ctl"><span class="pick">Opus 5.5 ▾</span><span class="pick">High ▾</span><span class="sep"></span><span class="pick"><span class="lab">Explanation</span> Simple ▾</span></div></div>'
CHAT1 = '<div class="msg me">Is anything else still using the old map?</div><div class="msg ai"><b>Assistant</b>Two places: <u>middleware.rs:44</u> and a test helper in <u>tests/common.rs:12</u>. The first is in the reading list. The second is not.</div><div class="sugg2"><span>Add tests/common.rs to the reading list</span></div>'

# C1: everything in the panel (summary, note, chat), with the rail
C1 = CSSR + PCSS + ".app{grid-template:48px 1fr 26px/204px 256px 1fr 300px}header,footer{grid-column:2/5}.bar{white-space:nowrap}"
BARC = f'<div class="bar"><b>src / auth / session.rs</b>{CMP}<div class="seg"><i class="on">Unified</i><i>Split</i></div></div>'
page("c1-panel-with-everything", C1, f"""<div class="app">{rail()}<header><span class="tg l on"></span>{TITLE}{BTNS}<span class="tg on"></span></header>{side(False)}
<main>{BARC}<div class="codewrap">{code("gutter")}{minimap()}</div></main>
<aside class="panel"><div class="ph"><span>ABOUT THIS REVIEW</span><span>from claude-code</span></div><div class="pt">{SUMMARY}<small>21 files · +1,840 −312 · revision 1</small></div>
<div class="ph"><span>NOTE · SESSION.RS</span><span>high · 1 of 5</span></div><div class="pt">{NOTE}</div>{chat(CHAT1)}</aside>{FOOT}</div>""")

# C2: the panel is only the chat; the summary drops from the title; the note is under the open item. No rail.
C2 = CSSR + PCSS + """.app{grid-template:48px 1fr 26px/280px 1fr 320px}header,footer{grid-column:1/4}
h1.ttl{display:flex;align-items:center;gap:7px;padding:4px 9px;border-radius:7px;background:#1b2030;border:1px solid #39425a}h1.ttl small{font-size:10px;color:var(--mut);font-weight:400}
.sumpop{top:46px;left:150px;width:470px;z-index:8}.sumpop .bd{padding:11px 14px 4px;font-size:13px;line-height:1.6}.sumpop .facts{padding:6px 14px 10px;color:var(--mut);font-size:11.5px}
.sumpop .ans{border-top:1px solid var(--line);padding:9px 14px 11px;font-size:12px;line-height:1.7;color:#c5cbd8}.sumpop .ans b{color:#fff;font-weight:600}"""
page("c2-chat-panel-summary-on-title", C2, f"""<div class="app"><header><span class="tg l on"></span>{LBTN}<h1 class="ttl">Move sessions to the database <small>▾</small></h1><span class="badge">BLOCKING</span>{BTNS}<span class="tg on"></span></header>{side(True)}
<main>{BAR}<div class="codewrap">{code("gutter")}{minimap()}</div></main>
<aside class="panel">{chat(CHAT1)}</aside>{FOOT}
<div class="pop sumpop" style="--ax:40px"><i class="arrow"></i><div class="p-head"><span>Summary · from claude-code</span><span class="x" style="margin-left:auto">Esc</span></div>
<div class="bd">{SUMMARY}</div><div class="facts">app · sessions-to-db into main · 21 files · +1,840 −312 · revision 1</div>
<div class="ans"><b>Approve</b> · I will merge this to main.<br><b>Request changes</b> · I will fix what you comment on and send a new revision.</div></div></div>""")

# C3: both sides put away; the summary is a card over the code that can be hidden; the note is a line above the code
C3 = CSSR + PCSS + """.app{grid-template:48px 1fr 26px/40px 1fr 40px}header,footer{grid-column:1/4}
.thin{background:var(--panel);display:flex;flex-direction:column;align-items:center;gap:6px;padding-top:10px}.thin.l{border-right:1px solid var(--line)}.thin.r{border-left:1px solid var(--line)}
.ic{width:28px;height:28px;border-radius:7px;display:grid;place-items:center;color:var(--mut);font-size:13px;position:relative}.ic em{position:absolute;top:-3px;right:-4px;font-style:normal;background:#ffb454;color:#2b1c05;border-radius:99px;font-size:9px;font-weight:700;padding:0 4px}
.notecard{position:absolute;z-index:4;top:12px;right:88px;width:330px;background:#171c28;border:1px solid #2f3850;border-radius:10px;padding:10px 13px 12px;box-shadow:0 10px 30px rgba(0,0,0,.45);font-size:12.5px;line-height:1.6}
.notecard h3{margin:0 0 5px;font-size:10px;letter-spacing:.09em;color:var(--mut);display:flex;justify-content:space-between}.notecard h3 span:last-child{letter-spacing:0;font-weight:400;font-size:11px}.notecard small{display:block;color:var(--mut);font-size:11px;margin-top:4px}"""
page("c3-both-sides-put-away", C3, f"""<div class="app"><header><span class="tg l"></span>{LBTN}{TITLE}{BTNS_S}<span class="tg"></span></header>
<div class="thin l"><span class="ic">☰</span><span class="ic">✓</span><span class="ic">▤</span></div>
<main>{BAR}<div class="strip"><span class="tx">{NOTE}</span><span class="more">▾ expand</span></div>
<div class="codewrap">{code("gutter")}{minimap()}</div></main>
<div class="thin r"><span class="ic">i</span><span class="ic">✦</span></div>{FOOT}</div>""")

# C4: exploring; the assistant has just written the reading list; the panel holds the file's note and the chat
TOUR = [("login.rs","20–88",True,False),("password.rs","",True,False),("session.rs","41–76",False,True),("store.rs","",False,False),("middleware.rs","30–71",False,False),("token.rs","",False,False)]
def tour():
    o = ['<div class="sec"><span>READING LIST</span><span>2 of 6 read</span></div><div class="tourhead"><b>How login works</b><small>written by the assistant · you can add to it</small></div>']
    for i, (f, rng, read, cur) in enumerate(TOUR, 1):
        o.append(f'<div class="it{" cur" if cur else ""}{" read" if read else ""}"><i class="chk">{"✓" if read else ""}</i><span class="f">{i}. {f}</span><span class="r">{rng}</span></div>')
    o.append('<div class="ask">+ Add the open file</div>')
    return "".join(o)
BAR4 = '<div class="bar"><b>src / auth / session.rs</b><span class="cmp"><b>main</b><small>▾</small></span><span class="vs">vs</span><span class="cmp off"><b>None</b><small>▾</small></span></div>'
CHAT4 = '<div class="msg me">Make me a reading list for how login works.</div><div class="msg ai"><b>Assistant</b>Done. Six files, in the order a login runs. Start with <u>login.rs</u>, where the password is checked and the session is created.</div><div class="did">Reading list written · 6 items</div><div class="msg me">Why is there no cleanup of old sessions?</div><div class="msg ai"><b>Assistant</b>There used to be a sweeper in <u>expiry.rs</u>. It was removed last week. Expired rows are now skipped on read at <u>session.rs:60</u> and never deleted.</div>'
C4 = CSSR + PCSS + ".app{grid-template:48px 1fr 26px/280px 1fr 320px}header,footer{grid-column:1/4}"
page("c4-exploring-with-the-assistant", C4, f"""<div class="app"><header><span class="tg l on"></span>{LBTN}<h1>app</h1><span class="hsub">exploring · main</span><span class="grow"></span><button class="btn quiet">Resolve</button><span class="tg on"></span></header>
<aside class="left">{tour()}<div class="filesbox">{files(status=False)}</div></aside>
<main>{BAR4}<div class="codewrap nodiff">{code("gutter", diff=False, marks={56: ("an", "i", ""), 60: ("com", "1", "")})}{minimap(diff=False, marks=[(31, "com"), (56, "an"), (60, "com"), (150, "an")])}</div></main>
<aside class="panel"><div class="ph"><span>NOTE · SESSION.RS</span><span>3 of 6</span></div><div class="pt">Sessions are rows in the database. <b>load</b> checks expiry as it reads, so nothing sweeps old rows. <b>touch</b> extends a session on every request.</div>{chat(CHAT4, "Ask about this repository…")}</aside>{FOOT.replace("Rust · revision 1 · ", "Rust · ")}</div>""")

# C5: the C3 arrangement with both sides open
C5 = CSSR + PCSS + """.app{grid-template:48px 1fr 26px/280px 1fr 320px}header,footer{grid-column:1/4}
.notecard{position:absolute;z-index:4;top:12px;right:88px;width:330px;background:#171c28;border:1px solid #2f3850;border-radius:10px;padding:10px 13px 12px;box-shadow:0 10px 30px rgba(0,0,0,.45);font-size:12.5px;line-height:1.6}
.notecard h3{margin:0 0 5px;font-size:10px;letter-spacing:.09em;color:var(--mut);display:flex;justify-content:space-between}.notecard h3 span:last-child{letter-spacing:0;font-weight:400;font-size:11px}.notecard small{display:block;color:var(--mut);font-size:11px;margin-top:4px}"""
page("c5-c3-with-both-sides-open", C5, f"""<div class="app"><header><span class="tg l on"></span>{LBTN}{TITLE}{BTNS_S}<span class="tg on"></span></header>{side(False)}
<main>{BAR}<div class="strip"><span class="tx">{NOTE}</span><span class="more">▾ expand</span></div>
<div class="codewrap">{code("gutter")}{minimap()}</div></main>
<aside class="panel">{chat(CHAT1)}</aside>{FOOT}</div>""")

# C6: the comparison control open
C6 = C5 + """.cmpmenu{top:36px;left:306px;width:260px;z-index:9;padding-bottom:6px}.cmpmenu h4{margin:0;padding:10px 14px 4px;font-size:10.5px;letter-spacing:.09em;color:var(--mut);font-weight:600}
.cmpmenu .o{display:grid;grid-template-columns:16px 1fr auto;gap:8px;align-items:center;padding:6px 14px;font-size:12.5px}.cmpmenu .o small{color:var(--mut);font-size:11.5px}.cmpmenu .o i{width:9px;height:9px;border-radius:50%;border:1.5px solid #5b6475}.cmpmenu .o.on i{background:var(--accent);border-color:var(--accent)}.cmpmenu .o.on{background:#1a2238}.cmpmenu .o.none span{color:var(--mut)}
.cmpmenu .srch{margin:4px 12px 6px;padding:5px 9px;border:1px solid var(--line);border-radius:7px;background:#11141a;color:#5f687a;font-size:12.5px}"""
def opt(on, name, sub, key=""):
    return f'<div class="o{" on" if on else ""}"><i></i><span>{name} <small>{sub}</small></span><span>{key}</span></div>'
page("c6-comparison-control-open", C6, f"""<div class="app"><header><span class="tg l on"></span>{LBTN}{TITLE}{BTNS_S}<span class="tg on"></span></header>{side(False)}
<main style="position:relative">{BAR.replace('<span class="vs">vs</span><span class="cmp">', '<span class="vs">vs</span><span class="cmp open">')}<div class="strip"><span class="tx">{NOTE}</span><span class="more">▾ expand</span></div>
<div class="codewrap">{code("gutter")}{minimap()}</div>
<div class="pop cmpmenu" style="--ax:28px"><i class="arrow"></i>
<h4>COMPARE WITH</h4><div class="srch">Search…</div>{opt(False, "None", "").replace('class="o"', 'class="o none"')}{opt(True, "main", "")}{opt(False, "sessions-to-db", "")}{opt(False, "fix-login-test", "")}{opt(False, "rate-limit-per-token", "")}{opt(False, "release-1.4", "")}</div></main>
<aside class="panel">{chat(CHAT1)}</aside>{FOOT}</div>""")
# C7: the file filters open
page("c7-file-filters-open", C5, f"""<div class="app"><header><span class="tg l on"></span>{LBTN}{TITLE}{BTNS_S}<span class="tg on"></span></header>{side(False, flt=True)}
<main>{BAR}<div class="strip"><span class="tx">{NOTE}</span><span class="more">▾ expand</span></div>
<div class="codewrap">{code("gutter")}{minimap()}</div></main>
<aside class="panel">{chat(CHAT1)}</aside>{FOOT}</div>""")
# C8: the summary open, from its button in the header
SUMBODY = """<h2>Move sessions to the database</h2>
<p>Sessions move from an in-memory map to a database table, so they survive a restart. Expiry is checked when a session is read, and the sweeper is removed.</p>
<h4>What changed</h4><ul>
<li><code>SessionStore</code> reads and writes the <code>sessions</code> table. The migration is <code>0042_sessions.sql</code>, with a rollback.</li>
<li><code>load</code> checks <code>expires_at</code> as it reads. An expired row is treated as missing.</li>
<li>The sweeper task and <code>expiry.rs</code> are deleted.</li>
<li>The middleware and the login and logout handlers go through the store as before.</li></ul>
<h4>Where to look first</h4><ul>
<li><u>src/auth/session.rs</u>, <code>load</code> and <code>touch</code>: the new queries.</li>
<li><u>src/auth/middleware.rs:44</u>: the one caller that still held the old map.</li></ul>
<h4>Not done</h4><ul>
<li>Expired rows are never deleted. A clean-up job is a follow-up.</li></ul>
<h4>Checks</h4><ul>
<li>All tests pass. New: <code>expired_session_is_missing</code>, and the migration up and down.</li></ul>"""
C8 = C5 + """.app{position:relative}.sumbox{position:absolute;z-index:30;top:56px;right:12px;width:600px;max-height:700px;overflow:hidden;background:#171c28;border:1px solid #39425a;border-radius:12px;box-shadow:0 24px 70px rgba(0,0,0,.65),0 2px 8px rgba(0,0,0,.4);display:flex;flex-direction:column}
.sumbox .sh{display:flex;justify-content:space-between;align-items:center;padding:11px 18px 10px;border-bottom:1px solid var(--line);font-size:10.5px;letter-spacing:.09em;color:var(--mut)}.sumbox .sh span:last-child{letter-spacing:0;font-size:11.5px}
.sumbox .sb{padding:14px 20px 6px;font-size:13.5px;line-height:1.62;color:#cfd4de}.sumbox h2{margin:0 0 8px;font-size:17px;color:#fff;font-weight:600}.sumbox h4{margin:14px 0 4px;font-size:13.5px;color:#fff;font-weight:600}.sumbox ul{margin:0;padding-left:20px}.sumbox li{margin:2px 0}.sumbox code{font-size:12.5px;background:#11141a;border:1px solid var(--line);border-radius:4px;padding:0 4px;white-space:normal}.sumbox u{color:#9db8f5;text-underline-offset:3px}
.sumbox .sf{padding:10px 20px 12px;font-size:11.5px;color:var(--mut)}"""
page("c8-summary-open", C8, f"""<div class="app"><header><span class="tg l on"></span>{LBTN}{TITLE}<span class="grow"></span>{SBTN.replace('btn sum', 'btn sum open')}{BTNS_ONLY}<span class="tg on"></span></header>{side(False)}
<main>{BAR}<div class="strip"><span class="tx">{NOTE}</span><span class="more">▾ expand</span></div>
<div class="codewrap">{code("gutter")}{minimap()}</div></main>
<aside class="panel">{chat(CHAT1)}</aside>{FOOT}
<div class="sumbox"><div class="sh"><span>SUMMARY · FROM CLAUDE-CODE</span><span><kbd>Esc</kbd> close</span></div><div class="sb">{SUMBODY}</div><div class="sf">21 files · +1,840 −312 · revision 1</div></div></div>""")
# C9: a reading list with sections the agent named, one level deep
def free_list(hide=False):
    def it(f, rng="", read=False, cur=False, th=0):
        if hide and read: return ""
        return f'<div class="it{" cur" if cur else ""}{" read" if read else ""}"><i class="chk">{"✓" if read else ""}</i><span class="f">{f}</span><span class="r">{rng}</span>{f"<span class=tc>{th}</span>" if th else ""}</div>'
    return "".join([
        f'<div class="sec"><span>READING LIST</span><span class="rl">3 of 11 read{EYE_OFF if hide else EYE}</span></div>',
        '<div class="grp free">START HERE</div>', it("session.rs", "41–97", cur=True, th=1), it("0042_sessions.sql", read=True),
        '<div class="grp free">AUTH</div>', it("store.rs", "12–58", read=True), it("middleware.rs", "30–71"), it("login.rs", "88–120"), it("logout.rs"), it("expiry.rs"),
        '<div class="grp free">WEB FRONT END</div>', it("SessionBanner.tsx", "12–40"), it("api/session.ts", read=True),
        '<div class="grp free fold">▸ SKIM · 2</div>'])
C9 = C5 + """.grp.free{color:#a9b1c2}.pd{background:#7c8597 !important}"""
def c9(name, hide):
    page(name, C9, f"""<div class="app"><header><span class="tg l on"></span>{LBTN}{TITLE}{BTNS_S}<span class="tg on"></span></header><aside class="left">{free_list(hide)}<div class="filesbox">{files()}</div></aside>
<main>{BAR}<div class="strip"><span class="tx">{NOTE}</span><span class="more">▾ expand</span></div>
<div class="codewrap">{code("gutter")}{minimap()}</div></main>
<aside class="panel">{chat(CHAT1)}</aside>{FOOT}</div>""")
c9("c9-free-form-sections", False)
c9("tmp-c9-hidden", True)
print("ok")
