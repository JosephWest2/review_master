import re, html, pathlib, sys
out = pathlib.Path(sys.argv[1])

KW = {"impl","pub","fn","let","mut","if","return","self","Some","None","Ok","use","struct","match","for","in"}
def hl(code):
    def tok(m):
        s = m.group(0)
        if m.group("com"): return f'<span class="t-com">{html.escape(s)}</span>'
        if m.group("str"): return f'<span class="t-str">{html.escape(s)}</span>'
        if m.group("num"): return f'<span class="t-num">{s}</span>'
        if m.group("id"):
            rest = code[m.end():]
            if s in KW: return f'<span class="t-kw">{s}</span>'
            if s.isupper() and len(s) > 2: return f'<span class="t-const">{s}</span>'
            if s[0].isupper(): return f'<span class="t-type">{s}</span>'
            if rest.startswith("("): return f'<span class="t-fn">{s}</span>'
            return s
        return html.escape(s)
    return re.sub(r'(?P<com>//.*$)|(?P<str>"[^"]*")|(?P<num>\b\d+\b)|(?P<id>[A-Za-z_][A-Za-z0-9_]*)|.', tok, code)

# (kind, old, new, code)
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
]
CLS = {" ":"ctx","+":"add","-":"del"}

THREAD = '''<div class="thread"><div class="th-head"><span class="pill mustfix">must fix</span><span class="th-where">lines 60–62</span><span class="th-state">claimed by claude-code · working</span></div>
<div class="cm"><b>You</b><p>This leaves the expired row in the table. Delete it here or the table grows forever.</p></div>
<div class="cm agent"><b>claude-code</b><p>Agreed. Deleting on read, with a test. A revision is coming.</p></div></div>'''
BLURB = '''<div class="blurb"><div class="bl-intents"><span>must fix</span><span class="on">suggestion</span><span>question</span><span>note</span></div>
<div class="bl-text">Should this return NotFound when no row was updated?<i class="caret"></i></div>
<div class="bl-foot"><kbd>Ctrl</kbd><kbd>Enter</kbd> post · <kbd>Tab</kbd> intent · <kbd>Ctrl</kbd><kbd>Space</kbd> dictate · <kbd>Esc</kbd> keep draft</div></div>'''
ANNO = '''<div class="anno"><span class="an-src">claude-code · “Session queries”</span><p><code>SELECT_SESSION</code> filters on id only. Expiry is not part of the query, which is why the check below exists.</p></div>'''

def code_cell(kind, new, code):
    h = hl(code)
    if new == 57: h = h.replace('<span class="t-fn">from_row</span>', '<span class="t-fn follow">from_row</span>')
    return h or "&nbsp;"

def unified(anno_inline=False, skip=0):
    o = []
    for kind, old, new, code in ROWS[skip:]:
        cls = CLS[kind] + (" target" if new == 57 else "")
        mark = '<i class="an-mark" title="annotation">!</i>' if new == 56 else ""
        o.append(f'<div class="row {cls}"><span class="ln">{old or ""}</span><span class="ln">{new or ""}</span><span class="sg">{kind.strip()}</span><code>{code_cell(kind,new,code)}</code>{mark}</div>')
        if new == 56 and anno_inline: o.append(ANNO)
        if new == 62: o.append(THREAD)
        if new == 68: o.append(BLURB)
    return "\n".join(o)

def split():
    # pair removed and added runs
    o = []; i = 0
    def cell(side, no, kind, code, new=None):
        if no is None: return f'<div class="half empty"><span class="ln"></span><code>&nbsp;</code></div>'
        cls = CLS[kind] + (" target" if new == 57 else "")
        mark = '<i class="an-mark">!</i>' if new == 56 else ""
        return f'<div class="half {cls}"><span class="ln">{no}</span><code>{code_cell(kind,new,code)}</code>{mark}</div>'
    while i < len(ROWS):
        kind, old, new, code = ROWS[i]
        if kind == " ":
            o.append(f'<div class="srow">{cell("l",old," ",code)}{cell("r",new," ",code,new)}</div>'); i += 1; continue
        dels = []; adds = []
        while i < len(ROWS) and ROWS[i][0] == "-": dels.append(ROWS[i]); i += 1
        while i < len(ROWS) and ROWS[i][0] == "+": adds.append(ROWS[i]); i += 1
        for j in range(max(len(dels), len(adds))):
            d = dels[j] if j < len(dels) else None; a = adds[j] if j < len(adds) else None
            l = cell("l", d[1], "-", d[3]) if d else cell("l", None, "", "")
            r = cell("r", a[2], "+", a[3], a[2]) if a else cell("r", None, "", "")
            o.append(f'<div class="srow">{l}{r}</div>')
            if a and a[2] == 62: o.append(f'<div class="srow wide"><div></div>{THREAD}</div>')
            if a and a[2] == 68: o.append(f'<div class="srow wide"><div></div>{BLURB}</div>')
    return "\n".join(o)

ITEMS = [
 ("high","session.rs","41–97","Replaces the in-memory map with a table. Expiry moves to the read path.",False,True,1),
 ("high","0042_sessions.sql","","New sessions table and its index on expires_at.",True,False,0),
 ("high","store.rs","12–58","The trait both stores implement. Signature of load changed.",True,False,0),
 ("high","middleware.rs","30–71","Every request now reads the session through the store.",False,False,0),
 ("high","expiry.rs","","The sweeper is deleted. Nothing replaces it.",False,False,0),
 ("medium","mod.rs","","Wires the store into the auth module.",True,False,0),
 ("medium","login.rs","88–120","Creates the row on login.",False,False,0),
 ("medium","logout.rs","","Deletes the row on logout.",False,False,0),
 ("low","Cargo.lock","","Adds the database driver.",False,False,0),
 ("low","README.md","","One line on the new table.",False,False,0),
 ("unlisted","session.rs","rest","",False,False,0),
 ("unlisted","util/time.rs","","",False,False,0),
 ("unlisted","auth/mod.rs","rest","",False,False,0),
]
NOTE = "Replaces the in-memory session map with a database table. Expiry is now checked on read instead of by a sweeper, so an expired session lives until someone uses it. Check the read path at line 60."

TOK = """
.t-kw{color:var(--kw)}.t-fn{color:var(--fn)}.t-type{color:var(--ty)}.t-str{color:var(--st)}.t-com{color:var(--co);font-style:italic}.t-num,.t-const{color:var(--nu)}
.follow{text-decoration:underline;text-decoration-thickness:1.5px;text-underline-offset:3px;cursor:pointer}
*{box-sizing:border-box}html,body{margin:0}body{width:1440px;height:900px;overflow:hidden;font:13px/1.45 Inter,"Segoe UI",system-ui,sans-serif;color:var(--fg);background:var(--bg)}
code,kbd,.mono{font-family:"JetBrains Mono","SF Mono",ui-monospace,Menlo,Consolas,monospace}
code{white-space:pre}kbd{font-size:10.5px;padding:1px 5px;border-radius:4px;border:1px solid var(--line);background:var(--kbd);margin:0 1px}
.caret{display:inline-block;width:1.5px;height:15px;background:var(--accent);vertical-align:-3px;margin-left:1px}
p{margin:0}
"""

def page(name, css, body):
    (out / f"{name}.html").write_text(f'<!doctype html><html lang="en"><head><meta charset="utf-8"><title>Review Master mockup: {name}</title><style>{TOK}{css}</style></head><body>{body}</body></html>')

# ---------- A: Workbench ----------
def items_a():
    o = []; last = None
    names = {"high":"HIGH","medium":"MEDIUM","low":"LOW","unlisted":"UNLISTED · 3"}
    for pr, f, rng, note, read, cur, th in ITEMS:
        if pr != last: o.append(f'<div class="grp {pr}">{names[pr]}</div>'); last = pr
        o.append(f'<div class="it{" cur" if cur else ""}{" read" if read else ""}"><i class="chk">{"✓" if read else ""}</i><span class="f">{f}</span><span class="r">{rng}</span>{f"<span class=tc>{th}</span>" if th else ""}</div>')
    return "".join(o)
CSS_A = """
:root{--bg:#0e1014;--panel:#14171e;--panel2:#191d26;--line:#252a36;--fg:#d5d9e2;--mut:#7c8597;--accent:#7aa2f7;--kbd:#1c212c;
--kw:#c099ff;--fn:#82aaff;--ty:#65bcff;--st:#c3e88d;--co:#636da6;--nu:#ff966c;--add:rgba(70,190,110,.13);--addg:rgba(70,190,110,.28);--del:rgba(240,90,90,.12);--delg:rgba(240,90,90,.26)}
.app{display:grid;grid-template:52px 1fr 26px/272px 1fr 316px;height:900px}
header{grid-column:1/4;display:flex;align-items:center;gap:14px;padding:0 16px;background:var(--panel);border-bottom:1px solid var(--line)}
.logo{font-weight:700;letter-spacing:.02em;color:var(--accent)}.q{font-size:11.5px;color:var(--mut);border:1px solid var(--line);padding:2px 8px;border-radius:99px}
h1{font-size:14.5px;margin:0;font-weight:600}.badge{font-size:10.5px;font-weight:700;letter-spacing:.06em;padding:2px 7px;border-radius:4px;background:#3b2a12;color:#ffb454}
.live{font-size:11.5px;color:#7fd88f}.live:before{content:"";display:inline-block;width:7px;height:7px;border-radius:50%;background:#7fd88f;margin-right:6px}
.prog{margin-left:auto;display:flex;gap:6px;font-size:11.5px}.prog span{padding:3px 8px;border-radius:5px;background:var(--panel2);border:1px solid var(--line);color:var(--mut)}.prog b{color:var(--fg)}.prog .warn{color:#ffb454;border-color:#4a3a1c}
.btn{font:600 12.5px Inter,system-ui;padding:7px 14px;border-radius:6px;border:1px solid var(--line);background:var(--panel2);color:var(--fg)}.btn.go{background:#2f6f43;border-color:#3d8a55;color:#eafff0}.btn kbd{margin-left:6px;background:transparent}
aside{background:var(--panel);overflow:hidden}.left{border-right:1px solid var(--line);display:flex;flex-direction:column}.right{border-left:1px solid var(--line);padding:14px}
.sec{font-size:10.5px;letter-spacing:.09em;color:var(--mut);padding:10px 14px 6px;display:flex;justify-content:space-between}
.grp{font-size:10px;letter-spacing:.1em;padding:8px 14px 3px;color:var(--mut)}.grp.high{color:#ff8a80}.grp.medium{color:#ffcb6b}.grp.low{color:#82aaff}.grp.unlisted{color:#ffb454}
.it{display:flex;align-items:center;gap:8px;padding:3.5px 14px;font-size:12.5px}.it .f{flex:1}.it .r{color:var(--mut);font-size:11px}.it.read .f{color:var(--mut)}
.it.cur{background:#1d2740;box-shadow:inset 2px 0 var(--accent)}.chk{width:13px;height:13px;border:1px solid #3a4152;border-radius:3px;font-size:9px;font-style:normal;display:grid;place-items:center;color:#7fd88f}
.tc{background:#4a1f24;color:#ff8a80;font-size:10px;padding:0 5px;border-radius:99px}
.files{border-top:1px solid var(--line);margin-top:auto;padding-bottom:10px}.tree{font-size:12.5px;padding:0 14px;color:var(--mut);line-height:1.75}.tree b{color:var(--fg);font-weight:500}.tree .m{float:right;color:#ffcb6b;font-size:10.5px}.tree .a{float:right;color:#7fd88f;font-size:10.5px}.tree .sel{color:var(--accent)}
main{overflow:hidden;display:flex;flex-direction:column}.bar{display:flex;align-items:center;gap:12px;padding:8px 14px;border-bottom:1px solid var(--line);font-size:12px;color:var(--mut)}.bar b{color:var(--fg);font-weight:500}.bar .sel{border:1px solid var(--line);padding:2px 8px;border-radius:5px;background:var(--panel)}.bar .seg{margin-left:auto;display:flex;border:1px solid var(--line);border-radius:6px;overflow:hidden}.seg i{font-style:normal;padding:3px 10px}.seg .on{background:var(--panel2);color:var(--fg)}
.codewrap{flex:1;padding:6px 0;font-size:12.5px}.row{display:grid;grid-template-columns:44px 44px 18px 1fr;position:relative;line-height:20px}.ln{color:#4b5366;text-align:right;padding-right:10px;font:11.5px "JetBrains Mono",ui-monospace,monospace;line-height:20px}.sg{color:var(--mut);text-align:center;font-family:ui-monospace,monospace}
.row.add{background:var(--add)}.row.add .ln{background:var(--addg);color:#9bd4a8}.row.del{background:var(--del)}.row.del .ln{background:var(--delg);color:#e8a2a2}.row.target{box-shadow:inset 3px 0 var(--accent);background:linear-gradient(90deg,rgba(122,162,247,.16),rgba(70,190,110,.13) 40%)}
.an-mark{position:absolute;right:16px;top:2px;width:16px;height:16px;border-radius:50%;background:#3b2f63;color:#c099ff;font:700 10.5px/16px Inter;text-align:center;font-style:normal}
.thread,.blurb{margin:6px 16px 8px 106px;border:1px solid var(--line);border-radius:8px;background:var(--panel);font-size:12.5px;max-width:640px}
.th-head{display:flex;gap:10px;align-items:center;padding:7px 12px;border-bottom:1px solid var(--line);font-size:11.5px;color:var(--mut)}.th-state{margin-left:auto;color:#7fd88f}.pill{font-size:10.5px;font-weight:600;padding:1px 8px;border-radius:99px}.mustfix{background:#4a1f24;color:#ff8a80}
.cm{padding:8px 12px}.cm b{font-size:11.5px;color:var(--mut);font-weight:600}.cm.agent{border-top:1px solid var(--line);background:#161b26}.cm.agent b{color:var(--accent)}
.blurb{border-color:#3b4c7a;box-shadow:0 0 0 3px rgba(122,162,247,.12)}.bl-intents{display:flex;gap:6px;padding:8px 12px 0;font-size:11px}.bl-intents span{padding:1px 8px;border-radius:99px;border:1px solid var(--line);color:var(--mut)}.bl-intents .on{background:#1d2740;color:var(--accent);border-color:#3b4c7a}
.bl-text{padding:8px 12px;font-size:13px}.bl-foot{padding:6px 12px;border-top:1px solid var(--line);font-size:11px;color:var(--mut)}
.right h3{font-size:10.5px;letter-spacing:.09em;color:var(--mut);margin:0 0 8px;font-weight:600}.note{font-size:12.5px;line-height:1.6;padding-bottom:14px;border-bottom:1px solid var(--line);margin-bottom:14px}
.card{border:1px solid var(--line);border-radius:8px;padding:9px 11px;margin-bottom:8px;background:var(--panel2);font-size:12px}.card small{display:block;color:var(--mut);margin-top:4px}.card .pill{margin-right:6px}
.sets{font-size:12px;color:var(--mut)}.sets b{color:#c099ff;font-weight:500}
footer{grid-column:1/4;display:flex;gap:16px;align-items:center;padding:0 14px;background:var(--panel);border-top:1px solid var(--line);font-size:11px;color:var(--mut)}footer .r{margin-left:auto}
"""
BODY_A = f"""<div class="app"><header><span class="logo">rvw</span><span class="q">Queue 3</span><h1>Move sessions to the database</h1><span class="badge">BLOCKING</span><span class="live">claude-code is waiting</span>
<div class="prog"><span>High <b>2/5</b></span><span>Medium <b>1/3</b></span><span>Low <b>0/2</b></span><span class="warn">Unlisted <b>3</b></span><span class="warn">Must fix <b>1</b></span></div>
<button class="btn">Request changes <kbd>r 1</kbd></button><button class="btn go">Approve <kbd>r 2</kbd></button></header>
<aside class="left"><div class="sec"><span>READING LIST</span><span>3 of 13 read</span></div>{items_a()}
<div class="files"><div class="sec"><span>FILES</span><span>21 changed</span></div><div class="tree">▾ src<br>&nbsp;&nbsp;▾ auth<br>&nbsp;&nbsp;&nbsp;&nbsp;<b class="sel">session.rs</b><span class="m">M</span><br>&nbsp;&nbsp;&nbsp;&nbsp;<b>mod.rs</b><span class="m">M</span><br>&nbsp;&nbsp;&nbsp;&nbsp;<b>login.rs</b><span class="m">M</span><br>&nbsp;&nbsp;&nbsp;&nbsp;expiry.rs<span class="m" style="color:#ff8a80">D</span><br>&nbsp;&nbsp;▸ db<span class="a">A</span><br>&nbsp;&nbsp;▸ util<span class="m">M</span></div></div></aside>
<main><div class="bar"><b>src / auth / session.rs</b><span>at</span><span class="sel">review head 4b77</span><span>compared with</span><span class="sel">review base 9c1e ▾</span><div class="seg"><i class="on">Unified</i><i>Split</i><i>Changes only</i></div></div>
<div class="codewrap">{unified()}</div></main>
<aside class="right"><h3>NOTE · HIGH</h3><p class="note">{NOTE}</p><h3>THREADS IN THIS FILE</h3>
<div class="card"><span class="pill mustfix">must fix</span>60–62<small>“This leaves the expired row in the table…” · 1 reply</small></div>
<div class="card" style="opacity:.75"><span class="pill" style="background:#1d2740;color:#7aa2f7">draft</span>68<small>“Should this return NotFound when…”</small></div>
<h3 style="margin-top:16px">ANNOTATIONS</h3><p class="sets"><b>Session queries</b> · 4 notes · from claude-code<br><span style="font-size:11px">press <kbd>n</kbd> to hide</span></p></aside>
<footer><span><kbd>c</kbd> comment</span><span><kbd>q</kbd> ask</span><span><kbd>g</kbd> definition</span><span><kbd>w</kbd> where used</span><span><kbd>x</kbd> check off and next</span><span><kbd>s</kbd> split</span><span><kbd>?</kbd> all keys</span><span class="r">Rust · revision 1 · target: <span class="mono">Session::from_row</span>, line 57</span></footer></div>"""

# ---------- B: Paper ----------
def items_b():
    o = []; last = None
    for pr, f, rng, note, read, cur, th in ITEMS[:8]:
        if pr != last: o.append(f'<div class="grp"><i class="dot {pr}"></i>{pr.capitalize()} priority</div>'); last = pr
        o.append(f'<div class="it{" cur" if cur else ""}{" read" if read else ""}"><div class="top"><span class="f">{f}</span><span class="r">{rng}</span><i class="chk">{"✓" if read else ""}</i></div>{f"<p>{note}</p>" if cur or not read and pr=="high" else ""}</div>')
    o.append('<div class="grp"><i class="dot unlisted"></i>Not listed by the agent · 3</div><div class="it"><div class="top"><span class="f">session.rs, util/time.rs, auth/mod.rs</span></div></div>')
    return "".join(o)
CSS_B = """
:root{--bg:#f6f3ee;--panel:#fffdfa;--line:#e4ddd2;--fg:#22201c;--mut:#857c6f;--accent:#a4491f;--kbd:#f3eee6;
--kw:#8b3fb0;--fn:#1f5fa8;--ty:#0f6f78;--st:#3d7a1f;--co:#9a9184;--nu:#b2551a;--add:#e9f5e4;--addg:#d3ecc9;--del:#fbe9e6;--delg:#f6d3cd}
body{font-family:Inter,"Segoe UI",system-ui,sans-serif}
.top0{display:flex;align-items:center;gap:18px;padding:0 28px;height:44px;font-size:12.5px;color:var(--mut);border-bottom:1px solid var(--line)}.top0 b{font:700 15px Georgia,serif;color:var(--fg);letter-spacing:.01em}.top0 .tab{padding:12px 2px;border-bottom:2px solid transparent}.top0 .tab.on{color:var(--fg);border-color:var(--accent)}.top0 .cnt{background:var(--accent);color:#fff;border-radius:99px;font-size:10.5px;padding:0 6px;margin-left:4px}.top0 .r{margin-left:auto}
.hero{display:flex;align-items:flex-end;gap:28px;padding:18px 28px 16px;border-bottom:1px solid var(--line);background:var(--panel)}
.hero h1{font:600 25px/1.2 Georgia,"Iowan Old Style",serif;margin:0 0 5px}.hero .sub{color:var(--mut);font-size:13px}.hero .sub b{color:var(--accent);font-weight:600}
.meter{margin-left:auto;width:270px;padding-bottom:4px}.meter .lab{display:flex;justify-content:space-between;font-size:11.5px;color:var(--mut);margin-bottom:5px}.track{display:flex;gap:3px;height:7px}.track i{flex:1;border-radius:2px;background:#e6dfd4}.track .h{background:#c7482b}.track .m{background:#d99a2b}.track i.un{background:repeating-linear-gradient(45deg,#e6dfd4 0 3px,#d6cdbf 3px 6px)}
.acts{display:flex;gap:10px}.btn{font:600 13.5px Inter,system-ui;padding:10px 18px;border-radius:9px;border:1px solid var(--line);background:#fff;color:var(--fg)}.btn.go{background:var(--fg);color:#fff;border-color:var(--fg)}.btn small{display:block;font-weight:400;font-size:10.5px;opacity:.65;margin-top:1px}
.cols{display:grid;grid-template-columns:272px 1fr 272px;height:757px}
.left{padding:14px 16px;border-right:1px solid var(--line);overflow:hidden}.grp{font-size:11px;color:var(--mut);margin:12px 4px 6px;display:flex;align-items:center;gap:7px;font-weight:600}.dot{width:8px;height:8px;border-radius:50%}.dot.high{background:#c7482b}.dot.medium{background:#d99a2b}.dot.low{background:#5a84b5}.dot.unlisted{background:#fff;border:2px dashed #b9ad9b}
.it{padding:8px 10px;border-radius:9px;margin-bottom:3px}.it .top{display:flex;align-items:center;gap:8px;font-size:13px}.it .f{font-weight:600;flex:1}.it .r{font-size:11px;color:var(--mut)}.it p{font-size:12px;color:var(--mut);margin-top:3px;line-height:1.45}.it.read .f{font-weight:400;color:var(--mut);text-decoration:line-through;text-decoration-color:#cfc6b8}
.it.cur{background:var(--panel);box-shadow:0 1px 0 var(--line),0 0 0 1px var(--line)}.it.cur p{color:var(--fg)}.chk{width:16px;height:16px;border:1.5px solid #cfc6b8;border-radius:50%;display:grid;place-items:center;font-size:10px;font-style:normal;color:#fff}.read .chk{background:#4f8a3a;border-color:#4f8a3a}
main{background:var(--panel);overflow:hidden}.crumb{display:flex;align-items:center;gap:10px;padding:10px 20px;font-size:12.5px;color:var(--mut);border-bottom:1px solid var(--line)}.crumb b{color:var(--fg)}.crumb .sel{border:1px solid var(--line);border-radius:6px;padding:2px 8px;background:#fff}.seg{margin-left:auto;display:flex;border:1px solid var(--line);border-radius:7px;overflow:hidden;background:#fff}.seg i{font-style:normal;padding:3px 11px}.seg .on{background:var(--fg);color:#fff}
.sides{display:grid;grid-template-columns:1fr 1fr;font-size:10.5px;letter-spacing:.07em;color:var(--mut);padding:7px 0 3px}.sides span{padding-left:52px}
.srow{display:grid;grid-template-columns:1fr 1fr;font-size:11.5px}.half{display:grid;grid-template-columns:42px 1fr;line-height:20px;position:relative;overflow:hidden}.half+.half{border-left:1px solid var(--line)}.ln{text-align:right;padding-right:10px;color:#b5ab9c;font:11px "JetBrains Mono",ui-monospace,monospace;line-height:20px}
.half.add{background:var(--add)}.half.add .ln{background:var(--addg);color:#5a8a48}.half.del{background:var(--del)}.half.del .ln{background:var(--delg);color:#b56a5e}.half.empty{background:repeating-linear-gradient(135deg,#faf7f2 0 6px,#f3eee6 6px 12px)}.half.target{box-shadow:inset 3px 0 var(--accent);background:#fff4e2}
.an-mark{position:absolute;left:3px;top:2px;width:16px;height:16px;border-radius:50%;background:#efe3f6;color:#8b3fb0;font:700 10.5px/16px Inter;text-align:center;font-style:normal}
.srow.wide>.thread,.srow.wide>.blurb{margin:7px 12px 9px 42px}.thread,.blurb{border:1px solid var(--line);border-radius:10px;background:#fff;font-size:12.5px;box-shadow:0 2px 8px rgba(60,40,10,.06)}
.th-head{display:flex;gap:9px;align-items:center;padding:7px 12px;font-size:11.5px;color:var(--mut);border-bottom:1px solid var(--line)}.th-state{margin-left:auto;color:#4f8a3a}.pill{font-size:10.5px;font-weight:600;padding:1px 8px;border-radius:99px}.mustfix{background:#fbe2dc;color:#b3391c}
.cm{padding:8px 12px}.cm b{font-size:11.5px;color:var(--mut)}.cm.agent{border-top:1px solid var(--line);background:#fbf8f3;border-radius:0 0 10px 10px}.cm.agent b{color:var(--accent)}
.blurb{border-color:#e0b89f;box-shadow:0 0 0 3px rgba(164,73,31,.10)}.bl-intents{display:flex;gap:6px;padding:8px 12px 0;font-size:11px}.bl-intents span{padding:1px 8px;border-radius:99px;border:1px solid var(--line);color:var(--mut)}.bl-intents .on{background:var(--fg);color:#fff;border-color:var(--fg)}.bl-text{padding:8px 12px;font-size:13px}.bl-foot{padding:6px 12px;border-top:1px solid var(--line);font-size:10.5px;color:var(--mut)}
.right{padding:18px 20px;border-left:1px solid var(--line);overflow:hidden}.right h3{font:600 15px Georgia,serif;margin:0 0 8px}.right .why{font-size:13px;line-height:1.65;margin-bottom:8px}.right .from{font-size:11.5px;color:var(--mut);padding-bottom:16px;border-bottom:1px solid var(--line);margin-bottom:16px}
.conv{font-size:12.5px;line-height:1.55}.conv .who{font-size:11px;color:var(--mut);margin:10px 0 2px}.conv .me{background:#fff;border:1px solid var(--line);border-radius:10px;padding:8px 10px}.conv .ag{background:#fbf1ea;border-radius:10px;padding:8px 10px}
.hint{margin-top:18px;font-size:11.5px;color:var(--mut);line-height:1.9}
"""
BODY_B = f"""<div class="top0"><b>Review Master</b><span class="tab on">Queue<span class="cnt">3</span></span><span class="tab">History</span><span class="tab">Explore</span><span class="r">app · main ↔ sessions-to-db</span><span><kbd>p</kbd> commands</span></div>
<div class="hero"><div><h1>Move sessions to the database</h1><div class="sub"><b>claude-code is waiting on you</b> · blocking · 21 files, +1,840 −312 · revision 1</div></div>
<div class="meter"><div class="lab"><span>3 of 13 read</span><span>3 not listed · 1 must fix open</span></div><div class="track"><i class="h"></i><i class="h"></i><i></i><i></i><i></i><i class="m"></i><i></i><i></i><i></i><i></i><i class="un"></i><i class="un"></i><i class="un"></i></div></div>
<div class="acts"><button class="btn">Request changes<small>I will fix what you comment on</small></button><button class="btn go">Approve<small>I will merge this to main</small></button></div></div>
<div class="cols"><aside class="left">{items_b()}</aside>
<main><div class="crumb"><span>src / auth /</span><b>session.rs</b><span>at</span><span class="sel">head 4b77</span><span>compared with</span><span class="sel">base 9c1e ▾</span><div class="seg"><i>Unified</i><i class="on">Split</i><i>Changes</i></div></div>
<div class="sides"><span>BEFORE · 9c1e</span><span>AFTER · 4b77</span></div>{split()}</main>
<aside class="right"><h3>Why this is first</h3><p class="why">{NOTE}</p><p class="from">Note from claude-code · high priority · lines 41–97</p>
<h3>Conversation here</h3><div class="conv"><div class="who">You · must fix · lines 60–62</div><div class="me">This leaves the expired row in the table. Delete it here or the table grows forever.</div><div class="who">claude-code · working on it</div><div class="ag">Agreed. Deleting on read, with a test. A revision is coming.</div></div>
<div class="hint"><kbd>c</kbd> comment on what you point at<br><kbd>q</kbd> ask about it<br><kbd>g</kbd> go to definition · <kbd>x</kbd> mark read, next</div></aside></div>"""

# ---------- C: Focus ----------
CSS_C = """
:root{--bg:#0b1320;--panel:#101b2d;--panel2:#15233a;--line:#1f3150;--fg:#dbe4f0;--mut:#7f93b0;--accent:#35d0ba;--kbd:#15233a;
--kw:#ff9e64;--fn:#7dcfff;--ty:#35d0ba;--st:#9ece6a;--co:#56688a;--nu:#e0af68;--add:rgba(53,208,186,.10);--addg:rgba(53,208,186,.22);--del:rgba(247,118,142,.10);--delg:rgba(247,118,142,.22)}
.strip{height:40px;display:flex;align-items:center;gap:8px;padding:0 14px 0 76px;border-bottom:1px solid var(--line);font-size:12px}
.chip{padding:5px 12px;border-radius:99px;border:1px solid var(--line);color:var(--mut);display:flex;gap:7px;align-items:center}.chip.on{background:var(--panel2);color:var(--fg);border-color:#2c456f}.chip i{width:7px;height:7px;border-radius:50%;background:#e0af68}.chip i.nb{background:#56688a}.strip .r{margin-left:auto;color:var(--mut)}
.rail{position:absolute;left:0;top:0;bottom:0;width:60px;background:var(--panel);border-right:1px solid var(--line);display:flex;flex-direction:column;align-items:center;padding-top:12px;gap:4px}
.rail .lg{font-weight:800;color:var(--accent);margin-bottom:10px}.rail .ic{width:36px;height:36px;border-radius:9px;display:grid;place-items:center;color:var(--mut);font-size:15px}.rail .ic.on{background:var(--panel2);color:var(--fg)}
.spine{margin-top:14px;display:flex;flex-direction:column;gap:5px;align-items:center}.spine i{width:10px;height:10px;border-radius:50%;border:2px solid}.spine .h{border-color:#f7768e}.spine .m{border-color:#e0af68}.spine .l{border-color:#7dcfff}.spine .u{border-color:#56688a;border-style:dashed}.spine .done{background:currentColor}.spine .h.done{background:#f7768e}.spine .m.done{background:#e0af68}.spine .cur{box-shadow:0 0 0 4px rgba(53,208,186,.35)}.spine .gap{height:6px;border:0}
.stage{position:absolute;left:60px;right:0;top:40px;bottom:0;display:grid;grid-template-columns:250px 1fr 26px}
.list{padding:14px 12px;border-right:1px solid var(--line);font-size:12.5px}.list h4{font-size:10.5px;letter-spacing:.1em;color:var(--mut);margin:0 6px 8px;font-weight:600}.li{display:flex;gap:9px;align-items:center;padding:5px 8px;border-radius:7px}.li .f{flex:1}.li small{color:var(--mut)}.li.cur{background:var(--panel2);color:#fff}.li.read{color:var(--mut)}.li i{width:8px;height:8px;border-radius:50%;flex:none}.li .h{background:#f7768e}.li .m{background:#e0af68}.li .l{background:#7dcfff}.li .u{border:1.5px dashed #56688a}
.list .more{color:var(--mut);padding:6px 8px;font-size:11.5px}
main{overflow:hidden;position:relative}.why{margin:12px 44px 4px 58px;padding:13px 16px;border-radius:12px;background:linear-gradient(135deg,#13304a,#12253c);border:1px solid #234a6b;display:flex;gap:14px;align-items:flex-start}
.why .tag{font-size:10.5px;font-weight:700;letter-spacing:.08em;color:#f7768e;white-space:nowrap;padding-top:2px}.why p{font-size:13.5px;line-height:1.6}.why .path{font-size:11.5px;color:var(--mut);margin-top:5px}
.tools{display:flex;gap:10px;align-items:center;margin:8px 44px 4px 58px;font-size:11.5px;color:var(--mut)}.tools .sel{border:1px solid var(--line);border-radius:6px;padding:2px 8px}.tools .r{margin-left:auto}
.row{display:grid;grid-template-columns:58px 1fr;line-height:20px;font-size:13px;position:relative}.row .ln:first-child{display:none}.ln{text-align:right;padding-right:14px;color:#3f5273;font:11.5px "JetBrains Mono",ui-monospace,monospace;line-height:20px}.sg{display:none}
.row.add{background:var(--add)}.row.add .ln{color:#35d0ba}.row.add:before,.row.del:before{content:"";position:absolute;left:0;top:0;bottom:0;width:3px;background:#35d0ba}.row.del{background:var(--del)}.row.del:before{background:#f7768e}.row.del code{opacity:.75;text-decoration:line-through;text-decoration-color:rgba(247,118,142,.4)}.row.del .ln:first-child{display:block}.row.del .ln+.ln{display:none}
.row.target{background:rgba(53,208,186,.2)}.row.target:after{content:"g  definition    c  comment    q  ask";position:absolute;right:54px;top:1px;font:10.5px Inter;color:#9fe9dd;letter-spacing:.02em;white-space:pre;background:#0f2b3a;border:1px solid #1f5a62;border-radius:6px;padding:0 9px;line-height:18px}
.an-mark{display:none}.anno{margin:5px 54px 7px 58px;padding:8px 13px;border-left:3px solid #bb9af7;background:#1a1f3d;border-radius:0 9px 9px 0;font-size:12.5px;max-width:700px}.an-src{font-size:10.5px;color:#bb9af7;letter-spacing:.03em}.anno code{color:#e0af68}
.thread,.blurb{margin:5px 54px 6px 58px;border-radius:12px;background:var(--panel);border:1px solid var(--line);font-size:12.5px;max-width:700px}.th-head{display:flex;gap:10px;align-items:center;padding:8px 13px;font-size:11.5px;color:var(--mut)}.th-state{margin-left:auto;color:var(--accent)}.pill{font-size:10.5px;font-weight:700;padding:1px 9px;border-radius:99px}.mustfix{background:#4a1f2d;color:#f7768e}
.cm{padding:4px 13px 9px}.cm b{font-size:11px;color:var(--mut)}.cm.agent{background:#0f2231;border-top:1px solid var(--line);padding-top:8px;border-radius:0 0 12px 12px}.cm.agent b{color:var(--accent)}
.blurb{border-color:#1f6f6a;box-shadow:0 0 0 3px rgba(53,208,186,.12)}.bl-intents{display:flex;gap:6px;padding:9px 13px 0;font-size:11px}.bl-intents span{padding:1px 9px;border-radius:99px;border:1px solid var(--line);color:var(--mut)}.bl-intents .on{background:var(--accent);color:#06221f;border-color:var(--accent);font-weight:600}.bl-text{padding:8px 13px;font-size:13.5px}.bl-foot{padding:6px 13px;border-top:1px solid var(--line);font-size:10.5px;color:var(--mut)}
.mini{border-left:1px solid var(--line);position:relative}.mini i{position:absolute;left:7px;width:12px;border-radius:2px}.mini .a{background:#35d0ba;opacity:.7}.mini .d{background:#f7768e;opacity:.7}.mini .t{left:4px;width:18px;height:5px;background:#f7768e;border-radius:3px}.mini .v{left:2px;width:22px;border:1px solid #3f5273;background:rgba(127,147,176,.12)}
.dock{position:absolute;left:50%;transform:translateX(-50%);bottom:10px;display:flex;align-items:center;gap:16px;padding:7px 8px 7px 16px;border-radius:16px;background:rgba(21,35,58,.94);border:1px solid #2c456f;box-shadow:0 14px 40px rgba(0,0,0,.5);font-size:12.5px;white-space:nowrap}
.dock .st b{color:#fff}.dock .st span{color:var(--mut)}.dock .warn{color:#e0af68}.dock .bad{color:#f7768e}.btn{font:600 13px Inter,system-ui;padding:9px 16px;border-radius:10px;border:1px solid #2c456f;background:transparent;color:var(--fg)}.btn.go{background:var(--accent);border-color:var(--accent);color:#06221f}
"""
def list_c():
    o = ['<h4>READING LIST</h4>']
    cl = {"high":"h","medium":"m","low":"l","unlisted":"u"}
    for pr, f, rng, note, read, cur, th in ITEMS[:9]:
        o.append(f'<div class="li{" cur" if cur else ""}{" read" if read else ""}"><i class="{cl[pr]}"></i><span class="f">{f}</span><small>{"✓" if read else rng}</small></div>')
    o.append('<div class="more">+ 1 low · 3 the agent did not list</div><h4 style="margin-top:18px">FILES</h4><div class="more" style="line-height:1.8">▾ src / auth<br>&nbsp;&nbsp;&nbsp;<span style="color:#35d0ba">session.rs</span><br>&nbsp;&nbsp;&nbsp;mod.rs · login.rs · logout.rs<br>▸ src / db<br>▸ src / util</div>')
    return "".join(o)
BODY_C = f"""<div class="strip"><span class="chip on"><i></i>Move sessions to the database</span><span class="chip"><i></i>Question: stream or buffer the export?</span><span class="chip"><i class="nb"></i>Docs tidy-up · for your information</span><span class="r">History · <kbd>p</kbd> commands · <kbd>?</kbd> keys</span></div>
<div class="rail"><span class="lg">rvw</span><span class="ic on">☰</span><span class="ic">⌕</span><span class="ic">◷</span><span class="ic">⚙</span>
<div class="spine"><i class="h cur"></i><i class="h done"></i><i class="h done"></i><i class="h"></i><i class="h"></i><i class="gap"></i><i class="m done"></i><i class="m"></i><i class="m"></i><i class="gap"></i><i class="l"></i><i class="l"></i><i class="gap"></i><i class="u"></i><i class="u"></i><i class="u"></i></div></div>
<div class="stage"><div class="list">{list_c()}</div>
<main><div class="why"><span class="tag">HIGH · 1 OF 5</span><div><p>{NOTE}</p><div class="path">src / auth / session.rs · lines 41–97 · note from claude-code</div></div></div>
<div class="tools"><span>at</span><span class="sel">head 4b77</span><span>compared with</span><span class="sel">base 9c1e ▾</span><span class="r"><kbd>s</kbd> split · <kbd>z</kbd> changes only · <kbd>d</kbd> hide diff</span></div>
{unified(anno_inline=True, skip=5)}
<div class="dock"><div class="st"><b>3</b> <span>of 13 read</span> · <span class="warn">3 not listed</span> · <span class="bad">1 must fix open</span> · <span>claude-code is waiting</span></div><button class="btn">Request changes</button><button class="btn go">Approve</button></div></main>
<div class="mini"><i class="v" style="top:150px;height:330px"></i><i class="d" style="top:232px;height:6px"></i><i class="a" style="top:238px;height:54px"></i><i class="t" style="top:270px"></i><i class="d" style="top:312px;height:10px"></i><i class="a" style="top:322px;height:6px"></i><i class="a" style="top:520px;height:40px"></i><i class="a" style="top:640px;height:22px"></i><i class="d" style="top:700px;height:14px"></i></div></div>"""

page("a-workbench", CSS_A, BODY_A)
page("b-paper", CSS_B, BODY_B)
page("c-focus", CSS_C, BODY_C)
print("ok")
