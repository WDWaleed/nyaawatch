CREATE TABLE shows (
    id                    INTEGER PRIMARY KEY AUTOINCREMENT,
    mal_id                INTEGER,
    anilist_id            INTEGER,
    title                 TEXT    NOT NULL,
    enabled               INTEGER NOT NULL DEFAULT 1,
    archived              INTEGER NOT NULL DEFAULT 0,
    search_query          TEXT,
    groups                TEXT,
    resolution            TEXT,
    delay_minutes         INTEGER,
    episode_offset        INTEGER NOT NULL DEFAULT 0,
    require_dual_audio    INTEGER,
    require_multi_subs    INTEGER,
    aliases               TEXT    NOT NULL DEFAULT '[]',
    schedule_refreshed_at INTEGER,
    schedule_attempted_at INTEGER,
    schedule_failures     INTEGER NOT NULL DEFAULT 0,
    save_subdir           TEXT    NOT NULL DEFAULT '',
    manual                TEXT,
    track_from            TEXT    NOT NULL DEFAULT 'next_airing',
    first_episode         INTEGER NOT NULL DEFAULT 1,
    query_title           TEXT
);

CREATE UNIQUE INDEX shows_mal_id ON shows (mal_id) WHERE mal_id IS NOT NULL;
CREATE UNIQUE INDEX shows_anilist_id ON shows (anilist_id) WHERE anilist_id IS NOT NULL;

CREATE TABLE episodes (
    show_id               INTEGER NOT NULL REFERENCES shows (id) ON DELETE CASCADE,
    number                INTEGER NOT NULL,
    airing_at             INTEGER NOT NULL,
    due_at                INTEGER NOT NULL,
    window_ends_at        INTEGER NOT NULL,
    state                 TEXT    NOT NULL DEFAULT 'Pending'
        CHECK (state IN ('Pending', 'Grabbed', 'HandedOff', 'Completed', 'Missed', 'Skipped')),
    searches_completed    INTEGER NOT NULL DEFAULT 0,
    last_attempt_at       INTEGER,
    last_error            TEXT,
    release_title         TEXT,
    info_hash             TEXT,
    grabbed_at            INTEGER,
    pick_url              TEXT,
    window_override_until INTEGER,
    candidates            TEXT    NOT NULL DEFAULT '[]',
    PRIMARY KEY (show_id, number)
);

CREATE INDEX episodes_state_due ON episodes (state, due_at);

CREATE TABLE meta (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
