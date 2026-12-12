-- Reserve each id in its own committed step before preparation.
CREATE TABLE review_ids (last_id INTEGER NOT NULL);
INSERT INTO review_ids VALUES(0);

CREATE TABLE reviews (
    id INTEGER PRIMARY KEY,
    scope TEXT NOT NULL, kind TEXT NOT NULL, agent TEXT NOT NULL, session TEXT NOT NULL,
    follows INTEGER, blocking INTEGER NOT NULL, latest INTEGER NOT NULL,
    generation INTEGER NOT NULL DEFAULT 0,
    ended TEXT CHECK (ended IN ('closed', 'withdrawn')),
    opened INTEGER NOT NULL DEFAULT 0, hold_comments INTEGER NOT NULL,
    new_activity INTEGER NOT NULL DEFAULT 0, updated INTEGER NOT NULL
);
CREATE INDEX review_scope ON reviews(scope);
CREATE INDEX submissions ON reviews(session);

-- The list, options, rules and description are one document per revision.
-- Reading progress changes independently, without rewriting that document.
CREATE TABLE revisions (
    review INTEGER NOT NULL REFERENCES reviews ON DELETE CASCADE,
    number INTEGER NOT NULL, document TEXT NOT NULL, identity TEXT, require_read INTEGER NOT NULL,
    pin_pending INTEGER NOT NULL DEFAULT 1,
    PRIMARY KEY(review, number)
);
CREATE INDEX identities ON revisions(identity);
CREATE TABLE checks (
    review INTEGER NOT NULL, revision INTEGER NOT NULL, item TEXT NOT NULL,
    at INTEGER NOT NULL, carried INTEGER NOT NULL,
    PRIMARY KEY(review,revision,item),
    FOREIGN KEY(review,revision) REFERENCES revisions ON DELETE CASCADE
);
CREATE TABLE responses (
    review INTEGER NOT NULL, revision INTEGER NOT NULL, answer TEXT NOT NULL,
    state TEXT NOT NULL CHECK (state IN ('held','delivered','unsent')), due INTEGER,
    PRIMARY KEY(review,revision),
    FOREIGN KEY(review,revision) REFERENCES revisions ON DELETE CASCADE
);
CREATE UNIQUE INDEX one_hold ON responses(review) WHERE state='held';
CREATE INDEX due_responses ON responses(due) WHERE due IS NOT NULL;

CREATE TABLE threads (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    scope TEXT NOT NULL, kind TEXT NOT NULL, review INTEGER, revision INTEGER,
    intent TEXT NOT NULL, state TEXT NOT NULL, addressed_in INTEGER,
    claimed_by TEXT, expires INTEGER, original TEXT NOT NULL,
    CHECK ((review IS NULL) = (revision IS NULL)),
    FOREIGN KEY(review,revision) REFERENCES revisions ON DELETE CASCADE
);
CREATE INDEX thread_scope ON threads(scope);
CREATE INDEX by_review ON threads(review);
CREATE INDEX claim_deadlines ON threads(expires) WHERE expires IS NOT NULL;
CREATE TABLE anchors (
    thread INTEGER NOT NULL REFERENCES threads ON DELETE CASCADE,
    revision INTEGER NOT NULL, mapped TEXT,
    PRIMARY KEY(thread,revision)
);
CREATE TABLE comments (
    id INTEGER PRIMARY KEY, thread INTEGER NOT NULL REFERENCES threads ON DELETE CASCADE,
    author TEXT NOT NULL, body TEXT NOT NULL, at INTEGER NOT NULL, draft INTEGER NOT NULL
);
CREATE INDEX replies ON comments(thread);

CREATE TABLE events (
    seq INTEGER PRIMARY KEY AUTOINCREMENT, scope TEXT NOT NULL,
    review INTEGER REFERENCES reviews ON DELETE CASCADE, kind TEXT NOT NULL,
    actor TEXT NOT NULL, at INTEGER NOT NULL, name TEXT NOT NULL, data TEXT NOT NULL
);
CREATE INDEX review_log ON events(review,seq);
CREATE INDEX scope_log ON events(scope,seq) WHERE review IS NULL;
CREATE TABLE calls (
    session TEXT NOT NULL, tool TEXT NOT NULL, key TEXT NOT NULL,
    review INTEGER, input TEXT, result TEXT,
    PRIMARY KEY(session,tool,key)
);
CREATE INDEX call_owners ON calls(review);
CREATE TABLE removed (
    id INTEGER PRIMARY KEY, session TEXT NOT NULL,
    cleanup_kind TEXT, cleanup_scope TEXT
);
PRAGMA user_version = 1;
