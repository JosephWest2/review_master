//! Runs the navigation fixtures in `tests/navigation/`. The marker syntax is
//! described in `tests/navigation/README.md`. Each fixture is indexed on its
//! own, the way the daemon indexes a snapshot, and every marked use is looked
//! up with `Index::lookup`.

use rvw_git::{DirectoryStore, Reader};
use rvw_intelligence::{
    Grammar,
    navigation::{Answer, Candidates, Index, Location, UnreadFile},
};
use rvw_server::navigation::Blobs;
use std::{
    collections::{BTreeMap, HashMap},
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
    process::ExitCode,
    sync::{Arc, RwLock},
    time::Instant,
};

const KNOWN: &str = "; known failure: gets ";

/// One acceptable answer. A marker may list several, separated by `or`.
#[derive(Debug, PartialEq)]
enum Want {
    Jump(String),
    List(Vec<String>),
    Outside,
    Nothing,
    /// Not a name: the reader cannot follow it at all.
    PlainText,
}

impl std::fmt::Display for Want {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Want::Jump(label) => write!(f, "jump {label}"),
            Want::List(labels) if labels.is_empty() => write!(f, "list"),
            Want::List(labels) => write!(f, "list {}", labels.join(", ")),
            Want::Outside => write!(f, "outside"),
            Want::Nothing => write!(f, "nothing"),
            Want::PlainText => write!(f, "plain text"),
        }
    }
}

struct Check {
    file: String,
    line: u32,
    column: u32,
    entry: String,
    want: Vec<Want>,
    gets: Option<Vec<Want>>,
    skip: Option<(String, bool)>,
}

#[derive(Default)]
struct Fixture {
    name: String,
    files: Vec<(String, String)>,
    defs: HashMap<String, (String, u32, u32)>,
    checks: Vec<Check>,
    errors: Vec<String>,
}

impl Fixture {
    /// How a failure names a file: the fixture, and the file within it when
    /// the fixture is a directory.
    fn file_name(&self, file: &str) -> String {
        if self.name.ends_with(file) {
            self.name.clone()
        } else {
            format!("{}/{file}", self.name)
        }
    }
}

#[derive(Default)]
struct Report {
    fixtures: usize,
    checks: usize,
    known: Vec<String>,
    failures: Vec<String>,
}

fn main() -> ExitCode {
    let filters: Vec<String> = std::env::args()
        .skip(1)
        .filter(|a| !a.starts_with('-'))
        .collect();
    let start = Instant::now();
    if let Err(problem) = check_the_harness() {
        eprintln!("navigation fixture harness is broken: {problem}");
        return ExitCode::FAILURE;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/navigation");
    let mut report = Report::default();
    let mut skip_time = std::time::Duration::ZERO;
    if filters.is_empty() {
        let now = Instant::now();
        skip_regressions(&mut report);
        skip_time += now.elapsed();
    }
    for (name, path) in discover(&root) {
        if !filters.is_empty() && !filters.iter().any(|f| name.contains(f.as_str())) {
            continue;
        }
        let fixture = read_fixture(&name, &path);
        // Skipping each file of every fixture takes long and catches little more.
        if name.contains("skipped") || fixture.checks.iter().any(|c| c.skip.is_some()) {
            let now = Instant::now();
            check_skips(&name, fixture.files.clone(), &fixture.checks, &mut report);
            skip_time += now.elapsed();
        }
        run(&mut report, fixture);
    }
    println!("Forced skips: {skip_time:.2?}");
    if report.fixtures == 0 && filters.is_empty() {
        report
            .failures
            .push(format!("no fixtures found in {}", root.display()));
    }
    println!(
        "\nnavigation fixtures: {} fixtures, {} checks, {} known failures, {} failed ({:.2?})",
        report.fixtures,
        report.checks,
        report.known.len(),
        report.failures.len(),
        start.elapsed()
    );
    if !report.known.is_empty() {
        println!("\nKnown failures (the fixture states the right answer):");
        for line in &report.known {
            println!("  {line}");
        }
    }
    if report.failures.is_empty() {
        println!();
        return ExitCode::SUCCESS;
    }
    println!("\nFailures:");
    for failure in &report.failures {
        println!("  {failure}");
    }
    println!();
    ExitCode::FAILURE
}

/// A fixture is a file or a directory inside a language directory.
fn discover(root: &Path) -> Vec<(String, PathBuf)> {
    let mut found = vec![];
    for language in sorted(root) {
        if !language.is_dir() {
            continue;
        }
        for fixture in sorted(&language) {
            let name = fixture.strip_prefix(root).unwrap().display().to_string();
            found.push((name, fixture));
        }
    }
    found
}

fn sorted(dir: &Path) -> Vec<PathBuf> {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", dir.display()))
        .map(|e| e.unwrap().path())
        .collect();
    entries.sort();
    entries
}

fn read_fixture(name: &str, path: &Path) -> Fixture {
    let mut files = vec![];
    if path.is_dir() {
        collect(path, path, &mut files);
    } else {
        let file = path.file_name().unwrap().to_string_lossy().into_owned();
        files.push((file, fs::read_to_string(path).unwrap()));
    }
    parse(name, files)
}

fn collect(base: &Path, dir: &Path, files: &mut Vec<(String, String)>) {
    for path in sorted(dir) {
        if path.is_dir() {
            collect(base, &path, files);
        } else {
            let relative = path.strip_prefix(base).unwrap().display().to_string();
            files.push((relative, fs::read_to_string(&path).unwrap()));
        }
    }
}

/// The text of a comment line, if the line holds nothing but a comment.
fn comment(line: &str) -> Option<&str> {
    let trimmed = line.trim_start();
    let text = ["{/*", "//", "/*", "#", "--", "<!--"]
        .iter()
        .find_map(|opener| trimmed.strip_prefix(opener))?;
    let text = text.trim_end();
    let text = ["*/}", "*/", "-->"]
        .iter()
        .find_map(|closer| text.strip_suffix(closer))
        .unwrap_or(text);
    Some(text.trim())
}

fn parse(name: &str, files: Vec<(String, String)>) -> Fixture {
    let mut fixture = Fixture {
        name: name.to_owned(),
        ..Default::default()
    };
    for (file, text) in &files {
        let mut entry = None;
        let mut target = None;
        let mut checks = vec![];
        for (i, line) in text.lines().enumerate() {
            let number = i as u32 + 1;
            let at = if name.ends_with(file.as_str()) {
                format!("{name}:{number}")
            } else {
                format!("{name}/{file}:{number}")
            };
            let Some(text) = comment(line) else {
                target = Some((number, line));
                continue;
            };
            if let Some(id) = text.strip_prefix("entry:") {
                entry = Some(id.trim().to_owned());
                continue;
            }
            let Some(instruction) = text.strip_prefix('^') else {
                target = Some((number, line));
                continue;
            };
            let caret = line.find('^').unwrap();
            let Some((line_number, code)) = target else {
                fixture
                    .errors
                    .push(format!("{at}: a marker needs a line of code above it"));
                continue;
            };
            if line[..caret].contains('\t') || code[..caret.min(code.len())].contains('\t') {
                fixture.errors.push(format!(
                    "{at}: use spaces, not tabs, before a marker's column"
                ));
                continue;
            }
            // Every marker, `plain text` included, points at a character of
            // a name, so a caret moved onto a space or a symbol is an error.
            if !code
                .get(caret..)
                .and_then(|rest| rest.chars().next())
                .is_some_and(|c| c.is_alphanumeric() || c == '_')
            {
                fixture
                    .errors
                    .push(format!("{at}: the caret is not on a character of a name"));
                continue;
            }
            let column = caret as u32 + 1;
            let instruction = instruction.trim();
            if let Some(label) = instruction.strip_prefix("def ") {
                let label = label.trim().to_owned();
                if !word(&label) {
                    fixture
                        .errors
                        .push(format!("{at}: `{label}` is not a label"));
                } else if fixture
                    .defs
                    .insert(label.clone(), (file.clone(), line_number, column))
                    .is_some()
                {
                    fixture
                        .errors
                        .push(format!("{at}: `{label}` is defined twice"));
                }
                continue;
            }
            let (instruction, skip) =
                if let Some((want, path)) = instruction.split_once("; marked without ") {
                    (want, Some((path, true)))
                } else if let Some((want, path)) = instruction.split_once("; clear without ") {
                    (want, Some((path, false)))
                } else {
                    (instruction, None)
                };
            if let Some((path, _)) = skip
                && (path == file || !files.iter().any(|(p, _)| p == path))
            {
                fixture.errors.push(format!("{at}: cannot skip {path}"));
            }
            let (want, gets) = match instruction.split_once(KNOWN) {
                Some((want, gets)) => (want, Some(gets)),
                None => (instruction, None),
            };
            match (want_of(want), gets.map(want_of).transpose()) {
                // `plain text` stands alone. Beside another answer it would
                // accept a caret on a keyword or a literal that the marker
                // did not mean.
                (Ok(want), Ok(gets))
                    if (want.len() > 1 || gets.is_some()) && want.contains(&Want::PlainText)
                        || gets.as_ref().is_some_and(|g| g.contains(&Want::PlainText)) =>
                {
                    fixture.errors.push(format!(
                        "{at}: `plain text` must be the marker's only answer"
                    ))
                }
                (Ok(want), _) if want.contains(&Want::List(vec![])) => fixture.errors.push(
                    format!("{at}: name the candidates a right answer's list must hold"),
                ),
                (Ok(want), Ok(gets)) => checks.push(Check {
                    file: file.clone(),
                    line: line_number,
                    column,
                    entry: String::new(),
                    want,
                    gets,
                    skip: skip.map(|(path, flag)| (path.to_owned(), flag)),
                }),
                (Err(e), _) | (_, Err(e)) => fixture.errors.push(format!("{at}: {e}")),
            }
        }
        let first_line = text.lines().next().unwrap_or("");
        let marked = !checks.is_empty() || fixture.defs.values().any(|(f, ..)| f == file);
        if marked && Grammar::indexed(file, first_line).is_none() {
            let shown = if name.ends_with(file.as_str()) {
                name.to_owned()
            } else {
                format!("{name}/{file}")
            };
            fixture.errors.push(format!(
                "{shown}: the index does not read this file's language, so its markers \
                 cannot be checked"
            ));
        }
        if !checks.is_empty() && entry.is_none() {
            fixture.errors.push(format!(
                "{name}/{file}: name the entry it tests with `entry: <id>`"
            ));
        }
        for mut check in checks {
            check.entry = entry.clone().unwrap_or_default();
            fixture.checks.push(check);
        }
    }
    if fixture.checks.is_empty() {
        fixture.errors.push(format!("{name}: no marked uses"));
    }
    for check in &fixture.checks {
        for want in check.want.iter().chain(check.gets.iter().flatten()) {
            for label in labels(want) {
                if !fixture.defs.contains_key(label)
                    && !files.iter().any(|(f, _)| f == file_line(label).0)
                {
                    fixture.errors.push(format!(
                        "{name}/{}:{}: no `def {label}` marker and no file {label}",
                        check.file, check.line
                    ));
                }
            }
        }
    }
    fixture.files = files;
    fixture
}

fn word(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || "_-./:".contains(c))
}

fn want_of(text: &str) -> Result<Vec<Want>, String> {
    text.split(" or ").map(one_want).collect()
}

fn one_want(text: &str) -> Result<Want, String> {
    let text = text.trim();
    let (head, rest) = text.split_once(' ').unwrap_or((text, ""));
    let rest = rest.trim();
    let want = match head {
        "jump" if word(rest) => Want::Jump(rest.to_owned()),
        "list" => Want::List(
            rest.split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect(),
        ),
        "outside" if rest.is_empty() => Want::Outside,
        "nothing" if rest.is_empty() => Want::Nothing,
        "plain" if rest == "text" => Want::PlainText,
        _ => {
            return Err(format!(
                "`{text}` is not one of `def <label>`, `jump <label>`, `list <label>, …`, \
                 `outside`, `nothing` or `plain text`, joined by `or`"
            ));
        }
    };
    if let Want::List(labels) = &want
        && let Some(bad) = labels.iter().find(|l| !word(l))
    {
        return Err(format!("`{bad}` is not a label"));
    }
    Ok(want)
}

fn alternatives(wants: &[Want]) -> String {
    let texts: Vec<_> = wants.iter().map(Want::to_string).collect();
    texts.join(" or ")
}

fn labels(want: &Want) -> Vec<&String> {
    match want {
        Want::Jump(label) => vec![label],
        Want::List(labels) => labels.iter().collect(),
        Want::Outside | Want::Nothing | Want::PlainText => vec![],
    }
}

fn build(files: &[(String, String)]) -> Result<Index, String> {
    let root = tempfile::tempdir().unwrap();
    let objects = tempfile::tempdir().unwrap();
    for (path, text) in files {
        let path = root.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    let reader = Reader::new(
        root.path(),
        Arc::new(DirectoryStore::new(objects.path()).unwrap()),
    )
    .map_err(|e| e.to_string())?;
    let shot = reader.snapshot("WORKTREE").map_err(|e| e.to_string())?;
    let index = RwLock::new(Index::default());
    // No parse time limit: a busy machine must not change the answers.
    let stats = Blobs::without_time_limit()
        .build(&reader, &shot, &Default::default(), &index, || false)
        .map_err(|e| e.to_string())?;
    // A file that says `skip: <limit>` must be skipped for that limit, and
    // no other file may be.
    let declared = |path: &str, limit: &str| {
        files
            .iter()
            .any(|(p, text)| p == path && text.contains(&format!("skip: {limit}")))
    };
    let expected = files
        .iter()
        .filter(|(_, text)| text.contains("skip: "))
        .count();
    if stats.limited
        || stats.skipped != expected
        || !(stats.skipped_paths.iter()).all(|(path, limit)| declared(path, limit))
    {
        let skipped = stats
            .skipped_paths
            .iter()
            .map(|(path, limit)| format!("{path} ({limit})"))
            .collect::<Vec<_>>();
        return Err(format!(
            "the index skipped files: [{}], limited {}",
            skipped.join(", "),
            stats.limited
        ));
    }
    Ok(index.into_inner().unwrap())
}

fn run(report: &mut Report, fixture: Fixture) {
    report.fixtures += 1;
    if !fixture.errors.is_empty() {
        report.failures.extend(fixture.errors);
        return;
    }
    let index = match build(&fixture.files) {
        Ok(index) => index,
        Err(e) => {
            report.failures.push(format!("{}: {e}", fixture.name));
            return;
        }
    };
    for (label, (file, line, column)) in &fixture.defs {
        if index.name_span(file, *line, *column).is_none() {
            report.failures.push(format!(
                "{}:{line}:{column}: the `def {label}` marker is not under a name",
                fixture.file_name(file)
            ));
        }
    }
    check_response(report, &fixture, &index);
    for check in &fixture.checks {
        report.checks += 1;
        let place = format!(
            "{}:{}:{} ({})",
            fixture.file_name(&check.file),
            check.line,
            check.column,
            check.entry
        );
        // Every caret is on a character of a name (checked when parsing).
        // Only a marker that expects plain text may find no name there.
        let span = index.name_span(&check.file, check.line, check.column);
        let plain = check
            .want
            .iter()
            .chain(check.gets.iter().flatten())
            .any(|w| *w == Want::PlainText);
        if span.is_none() && !plain {
            report
                .failures
                .push(format!("{place}: the marker is not under a name"));
            continue;
        }
        let source = &fixture
            .files
            .iter()
            .find(|(f, _)| *f == check.file)
            .unwrap()
            .1;
        let name = span
            .and_then(|span| {
                source
                    .lines()
                    .nth(check.line as usize - 1)?
                    .get(span.columns[0] as usize - 1..span.columns[1] as usize)
            })
            .unwrap_or("-");
        let place = format!("{place} `{name}`");
        let answer = span.map(|_| index.lookup(&check.file, check.line, check.column));
        let answer = answer.as_ref();
        let got = describe(&fixture, answer);
        let right = satisfies(&fixture, &check.want, answer);
        match &check.gets {
            None if right => {}
            None => report.failures.push(format!(
                "{place}: expected {}, got {got}",
                alternatives(&check.want)
            )),
            Some(_) if right => report.failures.push(format!(
                "{place}: now gives the right answer ({got}); remove the known-failure mark"
            )),
            Some(gets) if satisfies(&fixture, gets, answer) => report.known.push(format!(
                "{place}: should {}, gets {got}",
                alternatives(&check.want)
            )),
            Some(gets) => report.failures.push(format!(
                "{place}: expected {} (known failure recorded as {}), got {got}",
                alternatives(&check.want),
                alternatives(gets)
            )),
        }
    }
}

/// The links of a response share lookups between names. Each has to be what a
/// lookup of its own gives, in any order and next to the other files.
fn check_response(report: &mut Report, fixture: &Fixture, index: &Index) {
    let mut names = (fixture.files.iter())
        .flat_map(|(path, _)| index.identifiers(path, 0).map(move |id| (path, id)))
        .collect::<Vec<_>>();
    for _ in 0..2 {
        let mut page = Candidates::default();
        let places = |targets: &[Location]| {
            let mut places = (targets.iter())
                .map(|t| format!("{}:{:?}", t.path, t.span))
                .collect::<Vec<_>>();
            places.sort();
            places
        };
        for (path, id) in &names {
            let (line, column) = (id.span().line, id.span().columns[0]);
            let link = id.preload(&mut page);
            let alone = index.lookup(path, line, column);
            let same = match (&link.answer, &alone) {
                // Names can share a ranked list whose order fits another. A
                // Rust associated type's own declaration can get the list of
                // another one.
                (Answer::Candidates { .. }, Answer::Matches { .. }) if path.ends_with(".rs") => {
                    true
                }
                (Answer::Candidates { id }, Answer::Matches { targets, .. }) => {
                    matches!(&page.answers()[*id], Answer::Matches { targets: shared, .. }
                        if places(shared) == places(targets))
                }
                (answer, alone) => format!("{answer:?}") == format!("{alone:?}"),
            };
            if !same || link.incomplete != index.unsure_at(path, line, column) {
                report.failures.push(format!(
                    "{}:{line}:{column}: a response gives {:?}, a lookup {alone:?}",
                    fixture.file_name(path),
                    link.answer
                ));
            }
        }
        names.reverse();
    }
}

/// Whether a location is the definition marked with this label, or, for a
/// label that names a file, or a line of one as `main.go:4`, an empty span at
/// its start, which no declaration inside the file can have.
fn at(fixture: &Fixture, location: &Location, label: &str) -> bool {
    if fixture.defs.contains_key(label) {
        return at_def(fixture, location, label);
    }
    (location.path, location.span.line) == file_line(label) && location.span.columns == [1, 0]
}

fn file_line(label: &str) -> (&str, u32) {
    let line = label.rsplit_once(':');
    line.and_then(|(file, line)| Some((file, line.parse().ok()?)))
        .unwrap_or((label, 1))
}

fn at_def(fixture: &Fixture, location: &Location, label: &str) -> bool {
    let (file, line, column) = &fixture.defs[label];
    location.path == file
        && location.span.line == *line
        && (location.span.columns[0]..=location.span.columns[1]).contains(column)
}

fn satisfies(fixture: &Fixture, wants: &[Want], answer: Option<&Answer>) -> bool {
    wants.iter().any(|want| matches(fixture, want, answer))
}

fn matches(fixture: &Fixture, want: &Want, answer: Option<&Answer>) -> bool {
    let Some(answer) = answer else {
        return *want == Want::PlainText;
    };
    match (want, answer) {
        (Want::Jump(label), Answer::Jump { target, .. }) => at(fixture, target, label),
        (Want::List(labels), Answer::Matches { targets, .. }) => labels
            .iter()
            .all(|label| targets.iter().any(|t| at(fixture, t, label))),
        (Want::Outside, Answer::Outside { .. }) => true,
        (Want::Nothing, Answer::None) => true,
        _ => false,
    }
}

fn name(fixture: &Fixture, location: &Location) -> String {
    let labels: BTreeMap<_, _> = fixture.defs.iter().collect();
    labels
        .into_iter()
        .find(|(label, _)| at_def(fixture, location, label))
        .map_or_else(
            || {
                format!(
                    "{}:{}:{}",
                    location.path, location.span.line, location.span.columns[0]
                )
            },
            |(label, _)| label.clone(),
        )
}

fn describe(fixture: &Fixture, answer: Option<&Answer>) -> String {
    let Some(answer) = answer else {
        return "plain text".to_owned();
    };
    match answer {
        Answer::Jump { badge, target } => format!("jump {} ({badge:?})", name(fixture, target)),
        Answer::Matches { badge, targets, .. } => {
            let mut text = String::from("list ");
            for (i, t) in targets.iter().enumerate() {
                if i > 0 {
                    text.push_str(", ");
                }
                text.push_str(&name(fixture, t));
            }
            let _ = write!(text, " ({badge:?})");
            text
        }
        Answer::Outside { statement, .. } => format!("outside ({statement})"),
        // Only an attached index or a paged candidate list gives these.
        Answer::External { origin, .. } => format!("external ({origin})"),
        Answer::Candidates { id } => format!("candidates {id}"),
        Answer::NameOnly => "name only".to_owned(),
        Answer::None => "nothing".to_owned(),
    }
}

/// Runs the harness on small fixtures whose outcome is known, so that a
/// change to the harness cannot quietly turn every check into a pass.
fn check_the_harness() -> Result<(), String> {
    let fixture = |marks: &str| {
        let source = format!(
            "// entry: test.harness\nfn first() {{}}\n// ^ def first\nfn second() {{}}\n// ^ def second\nfn main() {{ first(); }}\n{marks}\n"
        );
        let mut report = Report::default();
        run(
            &mut report,
            parse("rust/main.rs", vec![("main.rs".to_owned(), source)]),
        );
        report
    };
    let only = |report: &Report, known: usize, failed: &[&str]| {
        let ok = report.known.len() == known
            && report.failures.len() == failed.len()
            && failed
                .iter()
                .zip(&report.failures)
                .all(|(want, got)| got.contains(want));
        ok.then_some(()).ok_or_else(|| {
            format!(
                "expected {known} known and failures {failed:?}, got {:?} and {:?}",
                report.known, report.failures
            )
        })
    };
    only(&fixture("//           ^ jump first"), 0, &[])?;
    only(
        &fixture("//           ^ jump second"),
        0,
        &[
            "rust/main.rs:6:14 (test.harness) `first`: expected jump second, got jump first (Scoped)",
        ],
    )?;
    only(
        &fixture("//           ^ jump second; known failure: gets jump first"),
        1,
        &[],
    )?;
    only(
        &fixture("//           ^ jump first; known failure: gets jump second"),
        0,
        &["now gives the right answer (jump first (Scoped)); remove the known-failure mark"],
    )?;
    only(
        &fixture("//           ^ nothing; known failure: gets list"),
        0,
        &["expected nothing (known failure recorded as list), got jump first"],
    )?;
    only(
        &fixture("fn idle() { loop {} }\n//           ^ jump first"),
        0,
        &["the marker is not under a name"],
    )?;
    only(
        &fixture("fn idle() { loop {} }\n//           ^ plain text"),
        0,
        &[],
    )?;
    for marker in [
        "^ plain text",
        "^ jump first; known failure: gets plain text",
    ] {
        only(
            &fixture(&format!("//         {marker}")),
            0,
            &[
                "the caret is not on a character of a name",
                "no marked uses",
            ],
        )?;
    }
    only(
        &fixture("//           ^ jump second or list"),
        0,
        &[
            "name the candidates a right answer's list must hold",
            "no marked uses",
        ],
    )?;
    let mut report = Report::default();
    run(
        &mut report,
        parse(
            "text/notes.txt",
            vec![(
                "notes.txt".to_owned(),
                "# entry: test.harness\nsome words\n# ^ plain text\n".to_owned(),
            )],
        ),
    );
    only(
        &report,
        0,
        &["the index does not read this file's language"],
    )?;
    only(
        &fixture("//           ^ plain text"),
        0,
        &["expected plain text, got jump first"],
    )?;
    // A file label means the file itself, never a declaration in it.
    only(
        &fixture("//           ^ jump main.rs"),
        0,
        &["expected jump main.rs, got jump first"],
    )?;
    only(
        &fixture("//           ^ jump second or list main.rs"),
        0,
        &["expected jump second or list main.rs, got jump first"],
    )?;
    for marker in [
        "^ jump second or plain text",
        "^ plain text; known failure: gets jump first",
        "^ jump second; known failure: gets plain text",
    ] {
        only(
            &fixture(&format!("fn idle() {{ loop {{}} }}\n//           {marker}")),
            0,
            &[
                "`plain text` must be the marker's only answer",
                "no marked uses",
            ],
        )?;
    }
    // A code line that starts like a comment in another language is still
    // the line a marker points into.
    only(
        &fixture("#[inline] fn third() { second(); }\n//                     ^ jump first"),
        0,
        &["rust/main.rs:7:24 (test.harness) `second`: expected jump first, got jump second"],
    )?;
    only(
        &fixture("//           ^ jump third"),
        0,
        &["no `def third` marker"],
    )?;
    only(&fixture(""), 0, &["no marked uses"])?;
    Ok(())
}

// An unmarked answer must survive rebuilding with any one file skipped.
// Compare every identifier, including names without a fixture marker.
fn check_skips(
    name: &str,
    mut files: Vec<(String, String)>,
    checks: &[Check],
    report: &mut Report,
) {
    if files.len() < 2 {
        return;
    }
    // Restore files deliberately padded past the line limit by a fixture.
    for (_, text) in &mut files {
        if text.contains("skip: ") {
            *text = text
                .split_inclusive('\n')
                .filter(|line| !line.contains("skip: ") && line.len() < 16384)
                .collect();
        }
    }
    // Reuse each parse. Rust module ownership and manifests need the
    // server's finalisation pass, so use real snapshots for those fixtures.
    let sources = files
        .iter()
        .enumerate()
        .filter_map(|(k, (path, text))| {
            let grammar = Grammar::indexed(path, text.lines().next().unwrap_or(""))?;
            let deadline = Instant::now() + std::time::Duration::from_secs(60);
            let symbols = if path.ends_with(".h") {
                Grammar::header_symbols(text, deadline)
            } else {
                grammar.symbols(text, deadline)
            }
            .unwrap();
            Some((k, Arc::new(symbols)))
        })
        .collect::<Vec<_>>();
    let snapshot =
        sources.len() != files.len() || sources.iter().any(|(_, s)| s.grammar() == Grammar::Rust);
    let index = |skip: Option<usize>| {
        if snapshot {
            let mut copy = files.clone();
            if let Some(k) = skip
                && sources.iter().any(|&(j, _)| j == k)
            {
                copy[k].1.push_str("\n// skip: file or line too long\n// ");
                copy[k].1.push_str(&"x".repeat(16500));
            } else if let Some(k) = skip {
                // Metadata (including Kotlin packages) has a byte limit,
                // not the source parser's line limit.
                copy[k].1.push_str(&" ".repeat((1 << 20) + 1));
            }
            return build(&copy).unwrap();
        }
        let mut index = Index::default();
        for (k, symbols) in &sources {
            if Some(*k) != skip {
                index.insert(files[*k].0.clone(), symbols.clone(), false);
            }
        }
        if let Some(k) = skip {
            let (path, text) = &files[k];
            let grammar = sources[k].1.grammar();
            // A link page may have kept lookups before the skipped file
            // arrived, or while the whole side was pending.
            let warm = |index: &Index| {
                for (file, _) in &files {
                    index.links(file).for_each(drop);
                }
            };
            warm(&index);
            index.add_unread(UnreadFile::skipped(
                path,
                grammar,
                Some(text.as_bytes()),
                || false,
            ));
            // Only C# must not keep what it looked up while pending. The
            // others start empty here, so that their first lookup is checked.
            if grammar == Grammar::CSharp {
                index.incomplete = true;
                warm(&index);
                index.incomplete = false;
            }
        }
        index
    };
    let full = index(None);
    // What each file's identifiers get with nothing skipped.
    let answers = (files.iter())
        .map(|(path, _)| {
            let points = full.links(path).map(|link| {
                let (l, c) = (link.span.line, link.span.columns[0]);
                let lookup = format!("{:?}", full.lookup(path, l, c));
                (l, c, format!("{:?}", link.answer), lookup)
            });
            points.collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    let skipping = |k: usize| {
        let mut failures = Vec::new();
        let partial = index(Some(k));
        for check in checks {
            if let Some((skip, expected)) = &check.skip
                && skip == &files[k].0
            {
                let (path, l, c) = (&check.file, check.line, check.column);
                let marked = partial.unsure_at(path, l, c);
                let link = partial.links(path).find(|link| {
                    link.span.line == l
                        && (link.span.columns[0]..=link.span.columns[1]).contains(&c)
                });
                if marked != *expected || link.is_none_or(|link| link.incomplete != *expected) {
                    failures.push(format!(
                        "{name} skipping {skip} at {path}:{l}:{c}: expected incomplete = {expected}"
                    ));
                }
            }
        }
        for ((path, _), answers) in files.iter().zip(&answers) {
            if path == &files[k].0 {
                continue;
            }
            for ((l, c, link, lookup), skipped) in answers.iter().zip(partial.links(path)) {
                let point = || format!("{name} skipping {} at {path}:{l}:{c}", files[k].0);
                let after = partial.lookup(path, *l, *c);
                let marked = partial.unsure_at(path, *l, *c);
                // Doubt can take the label of a Go package name away, but
                // never add it.
                let unlabelled = |s: &str| s.replace("badge: External", "badge: Resolved");
                let wrong = |before: &str, after: &Answer, marked: bool| {
                    marked && matches!(after, Answer::Outside { .. })
                        || (!marked || matches!(after, Answer::Jump { .. }))
                            && ![before.to_owned(), unlabelled(before)]
                                .contains(&format!("{after:?}"))
                };
                if wrong(lookup, &after, marked) || wrong(link, &skipped.answer, skipped.incomplete)
                {
                    failures.push(format!("{}: {lookup} became {after:?}", point()));
                }
                let after = partial.references(path, *l, *c, 0);
                if !partial.unsure_references(path)
                    && format!("{:?}", full.references(path, *l, *c, 0)) != format!("{after:?}")
                {
                    failures.push(format!("{}: uses changed", point()));
                }
            }
        }
        failures
    };
    let workers = std::thread::available_parallelism().map_or(1, |n| n.get().min(4));
    std::thread::scope(|scope| {
        let threads = (0..workers)
            .map(|w| {
                let skipping = &skipping;
                let skips = (w..files.len()).step_by(workers);
                scope.spawn(move || skips.flat_map(skipping).collect::<Vec<_>>())
            })
            .collect::<Vec<_>>();
        for thread in threads {
            report.failures.extend(thread.join().unwrap());
        }
    });
}

fn skip_regressions(report: &mut Report) {
    let mut check = |files: &[(&str, &str)]| {
        check_skips(
            "regression",
            files.iter().map(|&(p, t)| (p.into(), t.into())).collect(),
            &[],
            report,
        )
    };
    check(&[
        ("a.ts", "const Y=1;"),
        ("b.ts", "const Z=1; export default function Other(){}"),
        ("skip.ts", "// unrelated"),
    ]);
    for (path, module) in [("a-b.ts", "a-b"), ("a-b/index.tsx", "a-b"), (".a.ts", ".a")] {
        check(&[
            (path, "export default function Shown(){}"),
            ("u.ts", &format!("import X from './{module}'; X();")),
        ]);
    }
    check(&[
        ("a.ts", "export function Shown(){} export default Shown;"),
        ("barrel.ts", "export {Shown} from './a';"),
        ("u.ts", "import X from './a'; X();"),
        ("s.ts", "import {Shown} from './barrel'; Shown();"),
    ]);
    for (import, body) in [
        ("ext.lib.Remote", "Remote field;"),
        ("static ext.lib.Remote.go", "void run(){ go(); }"),
        ("ext.lib.Outer.Inner", "Inner field;"),
    ] {
        check(&[
            (
                "Use.java",
                &format!("package app; import {import}; class Use {{ {body} }}"),
            ),
            ("Dummy.java", "package ext; class Dummy {}"),
        ]);
    }
    for path in ["decl.hpp", "alt/decl.hpp"] {
        check(&[
            ("dir/decl.hpp", "namespace lib { int compute(); }"),
            (path, "// unrelated"),
            ("use.cpp", "#include \"decl.hpp\"\nint x=lib::compute();"),
        ]);
    }
}
