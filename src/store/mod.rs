pub mod models;

use std::collections::HashSet;
use std::path::Path;
use std::time::Duration;

use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row, named_params, params};
use serde::de::DeserializeOwned;

pub use models::*;

const MIGRATIONS: [&str; 1] = [include_str!("../../migrations/001_init.sql")];

const SHOW_COLUMNS: &str = "id, mal_id, anilist_id, title, enabled, archived, search_query, groups, \
    resolution, delay_minutes, episode_offset, require_dual_audio, require_multi_subs, aliases, \
    schedule_refreshed_at, schedule_attempted_at, schedule_failures, save_subdir, manual, \
    track_from, first_episode, query_title";

const EPISODE_COLUMNS: &str = "show_id, number, airing_at, due_at, window_ends_at, state, \
    searches_completed, last_attempt_at, last_error, release_title, info_hash, grabbed_at, \
    pick_url, window_override_until, candidates";

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("database error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("stored JSON is not valid: {0}")]
    Json(#[from] serde_json::Error),
    #[error("not found: {0}")]
    NotFound(String),
    #[error(
        "the database was written by a newer nyaawatch (schema {found}, this program knows {known}); update the program"
    )]
    TooNew { found: u32, known: u32 },
    #[error("cannot prepare the data folder {path}: {source}")]
    Io {
        path: String,
        source: std::io::Error,
    },
}

pub type Result<T> = std::result::Result<T, StoreError>;

pub struct Store {
    conn: Connection,
}

fn conversion_error(
    idx: usize,
    e: impl std::error::Error + Send + Sync + 'static,
) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(idx, Type::Text, Box::new(e))
}

fn json_col<T: DeserializeOwned>(row: &Row, idx: usize) -> rusqlite::Result<T> {
    let text: String = row.get(idx)?;
    serde_json::from_str(&text).map_err(|e| conversion_error(idx, e))
}

fn opt_json_col<T: DeserializeOwned>(row: &Row, idx: usize) -> rusqlite::Result<Option<T>> {
    let text: Option<String> = row.get(idx)?;
    text.map(|t| serde_json::from_str(&t).map_err(|e| conversion_error(idx, e)))
        .transpose()
}

fn text_col<T: std::str::FromStr<Err = String>>(row: &Row, idx: usize) -> rusqlite::Result<T> {
    let text: String = row.get(idx)?;
    text.parse().map_err(|e: String| {
        conversion_error(idx, std::io::Error::new(std::io::ErrorKind::InvalidData, e))
    })
}

fn show_from_row(row: &Row) -> rusqlite::Result<Show> {
    Ok(Show {
        id: row.get(0)?,
        mal_id: row.get(1)?,
        anilist_id: row.get(2)?,
        title: row.get(3)?,
        enabled: row.get(4)?,
        archived: row.get(5)?,
        search_query: row.get(6)?,
        groups: opt_json_col(row, 7)?,
        resolution: row.get(8)?,
        delay_minutes: row.get(9)?,
        episode_offset: row.get(10)?,
        require_dual_audio: row.get(11)?,
        require_multi_subs: row.get(12)?,
        aliases: json_col(row, 13)?,
        schedule_refreshed_at: row.get(14)?,
        schedule_attempted_at: row.get(15)?,
        schedule_failures: row.get(16)?,
        save_subdir: row.get(17)?,
        manual: opt_json_col(row, 18)?,
        track_from: text_col(row, 19)?,
        first_episode: row.get(20)?,
        query_title: row.get(21)?,
    })
}

fn episode_from_row(row: &Row) -> rusqlite::Result<Episode> {
    Ok(Episode {
        show_id: row.get(0)?,
        number: row.get(1)?,
        airing_at: row.get(2)?,
        due_at: row.get(3)?,
        window_ends_at: row.get(4)?,
        state: text_col(row, 5)?,
        searches_completed: row.get(6)?,
        last_attempt_at: row.get(7)?,
        last_error: row.get(8)?,
        release_title: row.get(9)?,
        info_hash: row.get(10)?,
        grabbed_at: row.get(11)?,
        pick_url: row.get(12)?,
        window_override_until: row.get(13)?,
        candidates: json_col(row, 14)?,
    })
}

fn write_show(conn: &Connection, sql: &str, show: &Show) -> Result<usize> {
    let groups = show
        .groups
        .as_ref()
        .map(serde_json::to_string)
        .transpose()?;
    let aliases = serde_json::to_string(&show.aliases)?;
    let manual = show
        .manual
        .as_ref()
        .map(serde_json::to_string)
        .transpose()?;
    let id = (show.id != 0).then_some(show.id);
    Ok(conn.execute(
        sql,
        named_params! {
            ":id": id,
            ":mal_id": show.mal_id,
            ":anilist_id": show.anilist_id,
            ":title": show.title,
            ":enabled": show.enabled,
            ":archived": show.archived,
            ":search_query": show.search_query,
            ":groups": groups,
            ":resolution": show.resolution,
            ":delay_minutes": show.delay_minutes,
            ":episode_offset": show.episode_offset,
            ":require_dual_audio": show.require_dual_audio,
            ":require_multi_subs": show.require_multi_subs,
            ":aliases": aliases,
            ":schedule_refreshed_at": show.schedule_refreshed_at,
            ":schedule_attempted_at": show.schedule_attempted_at,
            ":schedule_failures": show.schedule_failures,
            ":save_subdir": show.save_subdir,
            ":manual": manual,
            ":track_from": show.track_from.to_string(),
            ":first_episode": show.first_episode,
            ":query_title": show.query_title,
        },
    )?)
}

const INSERT_SHOW: &str = "INSERT INTO shows (id, mal_id, anilist_id, title, enabled, archived, \
    search_query, groups, resolution, delay_minutes, episode_offset, require_dual_audio, \
    require_multi_subs, aliases, schedule_refreshed_at, schedule_attempted_at, schedule_failures, \
    save_subdir, manual, track_from, first_episode, query_title) VALUES (:id, :mal_id, :anilist_id, \
    :title, :enabled, :archived, :search_query, :groups, :resolution, :delay_minutes, \
    :episode_offset, :require_dual_audio, :require_multi_subs, :aliases, :schedule_refreshed_at, \
    :schedule_attempted_at, :schedule_failures, :save_subdir, :manual, :track_from, \
    :first_episode, :query_title)";

const UPDATE_SHOW: &str = "UPDATE shows SET mal_id = :mal_id, anilist_id = :anilist_id, \
    title = :title, enabled = :enabled, archived = :archived, search_query = :search_query, \
    groups = :groups, resolution = :resolution, delay_minutes = :delay_minutes, \
    episode_offset = :episode_offset, require_dual_audio = :require_dual_audio, \
    require_multi_subs = :require_multi_subs, aliases = :aliases, \
    schedule_refreshed_at = :schedule_refreshed_at, schedule_attempted_at = :schedule_attempted_at, \
    schedule_failures = :schedule_failures, save_subdir = :save_subdir, manual = :manual, \
    track_from = :track_from, first_episode = :first_episode, query_title = :query_title \
    WHERE id = :id";

impl Store {
    /// Opens (creating the folder and the file if needed) and migrates the database (D4).
    pub fn open(path: &Path) -> Result<Store> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|source| StoreError::Io {
                path: dir.display().to_string(),
                source,
            })?;
        }
        let conn = Connection::open(path)?;
        let mut store = Store { conn };
        store.conn.busy_timeout(Duration::from_secs(5))?;
        store
            .conn
            .query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))?;
        store.conn.pragma_update(None, "synchronous", "NORMAL")?;
        store.conn.pragma_update(None, "foreign_keys", true)?;
        store.migrate()?;
        Ok(store)
    }

    pub fn open_in_memory() -> Result<Store> {
        let mut store = Store {
            conn: Connection::open_in_memory()?,
        };
        store.conn.pragma_update(None, "foreign_keys", true)?;
        store.migrate()?;
        Ok(store)
    }

    pub fn schema_version(&self) -> Result<u32> {
        Ok(self
            .conn
            .pragma_query_value(None, "user_version", |r| r.get(0))?)
    }

    fn migrate(&mut self) -> Result<()> {
        let known = MIGRATIONS.len() as u32;
        let found = self.schema_version()?;
        if found > known {
            return Err(StoreError::TooNew { found, known });
        }
        for (index, sql) in MIGRATIONS.iter().enumerate().skip(found as usize) {
            let tx = self.conn.transaction()?;
            tx.execute_batch(sql)?;
            tx.pragma_update(None, "user_version", index as u32 + 1)?;
            tx.commit()?;
        }
        Ok(())
    }

    // ---- shows ----

    pub fn insert_show(&self, show: &Show) -> Result<i64> {
        write_show(&self.conn, INSERT_SHOW, show)?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn update_show(&self, show: &Show) -> Result<()> {
        let changed = write_show(&self.conn, UPDATE_SHOW, show)?;
        if changed == 0 {
            return Err(StoreError::NotFound(format!("show {}", show.id)));
        }
        Ok(())
    }

    pub fn get_show(&self, id: i64) -> Result<Option<Show>> {
        Ok(self
            .conn
            .query_row(
                &format!("SELECT {SHOW_COLUMNS} FROM shows WHERE id = ?1"),
                [id],
                show_from_row,
            )
            .optional()?)
    }

    /// Archived shows are hidden unless asked for.
    pub fn list_shows(&self, include_archived: bool) -> Result<Vec<Show>> {
        let sql = format!("SELECT {SHOW_COLUMNS} FROM shows WHERE archived = 0 OR ?1 ORDER BY id");
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map([include_archived], show_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Includes archived shows, so that adding one again can restore it.
    pub fn find_show_by_mal_id(&self, mal_id: u32) -> Result<Option<Show>> {
        Ok(self
            .conn
            .query_row(
                &format!("SELECT {SHOW_COLUMNS} FROM shows WHERE mal_id = ?1"),
                [mal_id],
                show_from_row,
            )
            .optional()?)
    }

    pub fn find_show_by_anilist_id(&self, anilist_id: u32) -> Result<Option<Show>> {
        Ok(self
            .conn
            .query_row(
                &format!("SELECT {SHOW_COLUMNS} FROM shows WHERE anilist_id = ?1"),
                [anilist_id],
                show_from_row,
            )
            .optional()?)
    }

    pub fn set_enabled(&self, id: i64, enabled: bool) -> Result<()> {
        let changed = self.conn.execute(
            "UPDATE shows SET enabled = ?2 WHERE id = ?1",
            params![id, enabled],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound(format!("show {id}")));
        }
        Ok(())
    }

    /// Adding an archived show again un-archives and re-enables it.
    pub fn restore_show(&self, id: i64) -> Result<()> {
        let changed = self.conn.execute(
            "UPDATE shows SET archived = 0, enabled = 1 WHERE id = ?1",
            [id],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound(format!("show {id}")));
        }
        Ok(())
    }

    /// A show without a `Grabbed` episode is deleted with its episodes; otherwise it is archived,
    /// its `Pending` episodes are deleted and its `Grabbed` records are kept. Never touches qBittorrent.
    pub fn remove_show(&mut self, id: i64) -> Result<Removal> {
        let tx = self.conn.transaction()?;
        let exists: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM shows WHERE id = ?1)",
            [id],
            |r| r.get(0),
        )?;
        if !exists {
            return Err(StoreError::NotFound(format!("show {id}")));
        }
        let grabbed: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM episodes WHERE show_id = ?1 AND state = 'Grabbed')",
            [id],
            |r| r.get(0),
        )?;
        let removal = if grabbed {
            tx.execute(
                "UPDATE shows SET archived = 1, enabled = 0 WHERE id = ?1",
                [id],
            )?;
            tx.execute(
                "DELETE FROM episodes WHERE show_id = ?1 AND state = 'Pending'",
                [id],
            )?;
            Removal::Archived
        } else {
            tx.execute("DELETE FROM shows WHERE id = ?1", [id])?;
            Removal::Deleted
        };
        tx.commit()?;
        Ok(removal)
    }

    /// Appendix A step 5d: delete archived shows that no longer have a `Grabbed` episode.
    pub fn purge_archived(&self) -> Result<usize> {
        Ok(self.conn.execute(
            "DELETE FROM shows WHERE archived = 1 AND NOT EXISTS \
             (SELECT 1 FROM episodes e WHERE e.show_id = shows.id AND e.state = 'Grabbed')",
            [],
        )?)
    }

    // ---- episodes ----

    pub fn get_episode(&self, show_id: i64, number: i32) -> Result<Option<Episode>> {
        Ok(self
            .conn
            .query_row(
                &format!(
                    "SELECT {EPISODE_COLUMNS} FROM episodes WHERE show_id = ?1 AND number = ?2"
                ),
                params![show_id, number],
                episode_from_row,
            )
            .optional()?)
    }

    pub fn episodes_for_show(&self, show_id: i64) -> Result<Vec<Episode>> {
        let sql =
            format!("SELECT {EPISODE_COLUMNS} FROM episodes WHERE show_id = ?1 ORDER BY number");
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map([show_id], episode_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Appendix A step 3: `Pending` episodes of enabled, non-archived shows that are due and whose
    /// retry gap (`retry_interval_secs` minus the 60 s tolerance) has passed, longest-waiting first.
    pub fn pending_due(&self, now: i64, retry_interval_secs: i64) -> Result<Vec<Episode>> {
        let gap = retry_interval_secs - RETRY_TOLERANCE_SECS;
        let columns = EPISODE_COLUMNS
            .split(", ")
            .map(|c| format!("e.{}", c.trim()))
            .collect::<Vec<_>>()
            .join(", ");
        let sql = format!(
            "SELECT {columns} FROM episodes e JOIN shows s ON s.id = e.show_id \
             WHERE e.state = 'Pending' AND s.enabled = 1 AND s.archived = 0 \
               AND e.due_at <= ?1 \
               AND (e.last_attempt_at IS NULL OR e.last_attempt_at + ?2 <= ?1) \
             ORDER BY CASE WHEN e.last_attempt_at IS NULL THEN e.due_at \
                           ELSE MAX(e.due_at, e.last_attempt_at + ?2) END, \
                      e.show_id, e.number"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params![now, gap], episode_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Every `Grabbed` episode, whatever happened to its show (D12).
    pub fn grabbed(&self) -> Result<Vec<Episode>> {
        let sql = format!(
            "SELECT {EPISODE_COLUMNS} FROM episodes WHERE state = 'Grabbed' ORDER BY show_id, number"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map([], episode_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn set_state(&self, show_id: i64, number: i32, state: EpState) -> Result<()> {
        let changed = self.conn.execute(
            "UPDATE episodes SET state = ?3 WHERE show_id = ?1 AND number = ?2",
            params![show_id, number, state.as_str()],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound(format!(
                "episode {number} of show {show_id}"
            )));
        }
        Ok(())
    }

    /// Writes every mutable field of one episode in a single statement (the tick commits per episode).
    pub fn save_episode(&self, ep: &Episode) -> Result<()> {
        let candidates = serde_json::to_string(&ep.candidates)?;
        let changed = self.conn.execute(
            "UPDATE episodes SET airing_at = ?3, due_at = ?4, window_ends_at = ?5, state = ?6, \
             searches_completed = ?7, last_attempt_at = ?8, last_error = ?9, release_title = ?10, \
             info_hash = ?11, grabbed_at = ?12, pick_url = ?13, window_override_until = ?14, \
             candidates = ?15 WHERE show_id = ?1 AND number = ?2",
            params![
                ep.show_id,
                ep.number,
                ep.airing_at,
                ep.due_at,
                ep.window_ends_at,
                ep.state.as_str(),
                ep.searches_completed,
                ep.last_attempt_at,
                ep.last_error,
                ep.release_title,
                ep.info_hash,
                ep.grabbed_at,
                ep.pick_url,
                ep.window_override_until,
                candidates,
            ],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound(format!(
                "episode {} of show {}",
                ep.number, ep.show_id
            )));
        }
        Ok(())
    }

    /// Applies a provider response to the stored episodes in one transaction (M1.2 upsert rule).
    pub fn upsert_scheduled(
        &mut self,
        show_id: i64,
        incoming: &[ScheduledEpisode],
        options: UpsertOptions,
    ) -> Result<UpsertReport> {
        let tx = self.conn.transaction()?;
        let first_episode: i32 = tx
            .query_row(
                "SELECT first_episode FROM shows WHERE id = ?1",
                [show_id],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| StoreError::NotFound(format!("show {show_id}")))?;
        let mut report = UpsertReport::default();

        for inc in incoming {
            let existing = tx
                .query_row(
                    "SELECT state, airing_at, due_at, window_ends_at, info_hash FROM episodes \
                     WHERE show_id = ?1 AND number = ?2",
                    params![show_id, inc.number],
                    |r| {
                        Ok((
                            text_col::<EpState>(r, 0)?,
                            r.get::<_, i64>(1)?,
                            r.get::<_, i64>(2)?,
                            r.get::<_, i64>(3)?,
                            r.get::<_, Option<String>>(4)?,
                        ))
                    },
                )
                .optional()?;
            match existing {
                None => {
                    if inc.number >= first_episode {
                        tx.execute(
                            "INSERT INTO episodes (show_id, number, airing_at, due_at, window_ends_at) \
                             VALUES (?1, ?2, ?3, ?4, ?5)",
                            params![show_id, inc.number, inc.airing_at, inc.due_at, inc.window_ends_at],
                        )?;
                        report.inserted += 1;
                    }
                }
                Some((EpState::Pending, airing_at, due_at, window_ends_at, pick)) => {
                    if pick.is_some() {
                        continue;
                    }
                    if inc.airing_at != airing_at {
                        tx.execute(
                            "UPDATE episodes SET airing_at = ?3, due_at = ?4, window_ends_at = ?5, \
                             searches_completed = 0, last_attempt_at = NULL, last_error = NULL \
                             WHERE show_id = ?1 AND number = ?2",
                            params![
                                show_id,
                                inc.number,
                                inc.airing_at,
                                inc.due_at,
                                inc.window_ends_at
                            ],
                        )?;
                        report.updated += 1;
                    } else if inc.due_at != due_at || inc.window_ends_at != window_ends_at {
                        tx.execute(
                            "UPDATE episodes SET due_at = ?3, window_ends_at = ?4 \
                             WHERE show_id = ?1 AND number = ?2",
                            params![show_id, inc.number, inc.due_at, inc.window_ends_at],
                        )?;
                        report.updated += 1;
                    }
                }
                Some((EpState::Missed, _, _, window_ends_at, _)) => {
                    if inc.airing_at > window_ends_at {
                        tx.execute(
                            "UPDATE episodes SET state = 'Pending', airing_at = ?3, due_at = ?4, \
                             window_ends_at = ?5, searches_completed = 0, last_attempt_at = NULL, \
                             last_error = NULL WHERE show_id = ?1 AND number = ?2",
                            params![
                                show_id,
                                inc.number,
                                inc.airing_at,
                                inc.due_at,
                                inc.window_ends_at
                            ],
                        )?;
                        report.revived += 1;
                    }
                }
                Some(_) => {}
            }
        }

        if options.prune_vanished {
            let keep: HashSet<i32> = incoming.iter().map(|e| e.number).collect();
            let candidates: Vec<i32> = {
                let mut stmt = tx.prepare(
                    "SELECT number FROM episodes WHERE show_id = ?1 AND state = 'Pending' \
                     AND last_attempt_at IS NULL AND info_hash IS NULL",
                )?;
                let rows = stmt.query_map([show_id], |r| r.get(0))?;
                rows.collect::<rusqlite::Result<_>>()?
            };
            for number in candidates.into_iter().filter(|n| !keep.contains(n)) {
                tx.execute(
                    "DELETE FROM episodes WHERE show_id = ?1 AND number = ?2",
                    params![show_id, number],
                )?;
                report.deleted += 1;
            }
        }

        tx.commit()?;
        Ok(report)
    }

    // ---- schedule refresh bookkeeping (D8) ----

    /// Shows whose schedule is due for a refresh: enabled, not archived, stale (never refreshed, or
    /// refreshed `refresh_hours` ago or more) and past their failure backoff (1 h doubling per
    /// consecutive failure, capped at `refresh_hours`; none while there are no failures). Ordered
    /// by the last attempt, oldest first and never-attempted first, then by id, so that every
    /// eligible show gets a turn and a failing show moves to the back.
    pub fn refresh_candidates(
        &self,
        now: i64,
        limit: u32,
        refresh_hours: u32,
    ) -> Result<Vec<Show>> {
        let refresh_secs = i64::from(refresh_hours) * 3600;
        let sql = format!(
            "SELECT {SHOW_COLUMNS} FROM shows \
             WHERE enabled = 1 AND archived = 0 \
               AND (schedule_refreshed_at IS NULL OR schedule_refreshed_at + ?2 <= ?1) \
               AND (schedule_failures = 0 OR schedule_attempted_at IS NULL \
                    OR schedule_attempted_at + MIN(3600 * (1 << MIN(schedule_failures - 1, 20)), ?2) <= ?1) \
             ORDER BY schedule_attempted_at IS NOT NULL, schedule_attempted_at, id \
             LIMIT ?3"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params![now, refresh_secs, limit], show_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn record_refresh_outcome(
        &self,
        show_id: i64,
        now: i64,
        outcome: RefreshOutcome,
    ) -> Result<()> {
        let sql = match outcome {
            RefreshOutcome::Success => {
                "UPDATE shows SET schedule_refreshed_at = ?2, schedule_attempted_at = ?2, \
                 schedule_failures = 0 WHERE id = ?1"
            }
            RefreshOutcome::Failure => {
                "UPDATE shows SET schedule_attempted_at = ?2, \
                 schedule_failures = schedule_failures + 1 WHERE id = ?1"
            }
            RefreshOutcome::Interrupted => {
                "UPDATE shows SET schedule_attempted_at = ?2 WHERE id = ?1"
            }
        };
        let changed = self.conn.execute(sql, params![show_id, now])?;
        if changed == 0 {
            return Err(StoreError::NotFound(format!("show {show_id}")));
        }
        Ok(())
    }
    // ---- meta ----

    pub fn meta_get(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0))
            .optional()?)
    }

    pub fn meta_set(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO meta (key, value) VALUES (?1, ?2) \
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
