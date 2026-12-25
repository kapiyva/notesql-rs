-- todo: a simple todo format with status, due date, and tags.
-- Safe to re-apply to an existing database (Convention 8).

-- Single-value property (Convention 2): each task references one status.
CREATE TABLE IF NOT EXISTS todo_status (
    id    TEXT PRIMARY KEY NOT NULL,
    label TEXT NOT NULL UNIQUE
);

CREATE TABLE IF NOT EXISTS todo_task (
    id           TEXT PRIMARY KEY NOT NULL,
    title        TEXT,
    body         TEXT NOT NULL,
    created_at   TEXT NOT NULL,
    updated_at   TEXT NOT NULL,
    status       TEXT REFERENCES todo_status(id) ON DELETE SET NULL,
    due_at       TEXT,           -- UTC timestamp (Convention 4)
    completed_at TEXT            -- UTC timestamp (Convention 4)
);

-- Multi-value property (Convention 2): tasks and tags, many-to-many.
CREATE TABLE IF NOT EXISTS todo_tag (
    id    TEXT PRIMARY KEY NOT NULL,  -- UUID recommended
    label TEXT NOT NULL UNIQUE
);

CREATE TABLE IF NOT EXISTS todo_task_tag (
    owner TEXT NOT NULL REFERENCES todo_task(id) ON DELETE CASCADE,
    tag   TEXT NOT NULL REFERENCES todo_tag(id)  ON DELETE CASCADE,
    PRIMARY KEY (owner, tag)
);

CREATE TABLE IF NOT EXISTS todo_meta (
    id             INTEGER PRIMARY KEY CHECK (id = 1),
    schema_version INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS todo_task_due_at_idx ON todo_task(due_at);

-- Views hold no state, so they are always rebuilt from the current definition.
DROP VIEW IF EXISTS todo_open_view;
CREATE VIEW todo_open_view AS
SELECT id, title, body, due_at, created_at, updated_at
FROM todo_task
WHERE status IS NULL OR status = 'open'
ORDER BY due_at;

-- Seed the format-defined status vocabulary. Fixed ids let the view filter on
-- them, and DO NOTHING keeps user-edited labels intact on re-application.
INSERT INTO todo_status (id, label) VALUES
    ('open', 'Open'),
    ('done', 'Done'),
    ('archived', 'Archived')
ON CONFLICT (id) DO NOTHING;

-- Stamp the schema version this file defines (Convention 9).
INSERT INTO todo_meta (id, schema_version) VALUES (1, 1)
ON CONFLICT (id) DO UPDATE SET schema_version = excluded.schema_version;
