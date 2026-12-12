-- One current list per scope. Reader check-offs survive agent replacements.
CREATE TABLE reading_lists (
    scope TEXT PRIMARY KEY, document TEXT NOT NULL, checks TEXT NOT NULL DEFAULT '{}'
);
PRAGMA user_version = 2;
