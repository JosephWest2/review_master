PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS reviews (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    scope TEXT NOT NULL, kind TEXT NOT NULL, agent TEXT NOT NULL, session TEXT NOT NULL,
    follows INTEGER, blocking INTEGER NOT NULL, latest INTEGER NOT NULL,
    ended TEXT CHECK (ended IN ('closed', 'withdrawn')),
    opened INTEGER NOT NULL DEFAULT 0, hold_comments INTEGER NOT NULL,
    new_activity INTEGER NOT NULL DEFAULT 0, updated INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS submissions ON reviews(session);

-- The list, options, rules and description are one document per revision.
-- Reading progress changes independently, without rewriting that document.
CREATE TABLE IF NOT EXISTS revisions (
    review INTEGER NOT NULL REFERENCES reviews ON DELETE CASCADE,
    number INTEGER NOT NULL, document TEXT NOT NULL, identity TEXT, require_read INTEGER NOT NULL,
    PRIMARY KEY(review, number)
);
CREATE INDEX IF NOT EXISTS identities ON revisions(identity);
CREATE TABLE IF NOT EXISTS checks (
    review INTEGER NOT NULL, revision INTEGER NOT NULL, item TEXT NOT NULL,
    at INTEGER NOT NULL, carried INTEGER NOT NULL,
    PRIMARY KEY(review,revision,item),
    FOREIGN KEY(review,revision) REFERENCES revisions ON DELETE CASCADE
);
CREATE TABLE IF NOT EXISTS responses (
    review INTEGER NOT NULL, revision INTEGER NOT NULL, answer TEXT NOT NULL,
    state TEXT NOT NULL CHECK (state IN ('held','delivered','unsent')), due INTEGER,
    PRIMARY KEY(review,revision),
    FOREIGN KEY(review,revision) REFERENCES revisions ON DELETE CASCADE
);
CREATE UNIQUE INDEX IF NOT EXISTS one_hold ON responses(review) WHERE state='held';
CREATE INDEX IF NOT EXISTS due_responses ON responses(due) WHERE due IS NOT NULL;

CREATE TABLE IF NOT EXISTS threads (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    scope TEXT NOT NULL, kind TEXT NOT NULL, review INTEGER, revision INTEGER,
    intent TEXT NOT NULL, state TEXT NOT NULL, addressed_in INTEGER,
    claimed_by TEXT, expires INTEGER, original TEXT NOT NULL,
    CHECK ((review IS NULL) = (revision IS NULL)),
    FOREIGN KEY(review,revision) REFERENCES revisions ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS by_review ON threads(review);
CREATE INDEX IF NOT EXISTS claim_deadlines ON threads(expires) WHERE expires IS NOT NULL;
CREATE TABLE IF NOT EXISTS anchors (
    thread INTEGER NOT NULL REFERENCES threads ON DELETE CASCADE,
    revision INTEGER NOT NULL, mapped TEXT,
    PRIMARY KEY(thread,revision)
);
CREATE TABLE IF NOT EXISTS comments (
    id INTEGER PRIMARY KEY, thread INTEGER NOT NULL REFERENCES threads ON DELETE CASCADE,
    author TEXT NOT NULL, body TEXT NOT NULL, at INTEGER NOT NULL, draft INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS replies ON comments(thread);

CREATE TABLE IF NOT EXISTS events (
    seq INTEGER PRIMARY KEY AUTOINCREMENT, scope TEXT NOT NULL,
    review INTEGER REFERENCES reviews ON DELETE CASCADE, kind TEXT NOT NULL,
    actor TEXT NOT NULL, at INTEGER NOT NULL, name TEXT NOT NULL, data TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS review_log ON events(review,seq);
CREATE INDEX IF NOT EXISTS scope_log ON events(scope,seq) WHERE review IS NULL;
CREATE TABLE IF NOT EXISTS calls (
    session TEXT NOT NULL, tool TEXT NOT NULL, key TEXT NOT NULL,
    review INTEGER, input TEXT, result TEXT,
    PRIMARY KEY(session,tool,key)
);
CREATE INDEX IF NOT EXISTS call_owners ON calls(review);
CREATE TABLE IF NOT EXISTS removed (id INTEGER PRIMARY KEY, session TEXT NOT NULL);
