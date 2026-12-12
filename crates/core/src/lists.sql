-- One current list per scope. Replacing it also replaces all check-offs.
CREATE TABLE reading_lists (
    scope TEXT PRIMARY KEY, document TEXT NOT NULL, checks TEXT NOT NULL DEFAULT '{}'
);
PRAGMA user_version = 2;
