//! What the app remembers about the bots. Only the app writes here.

use std::path::Path;

use rusqlite::{Connection, OptionalExtension, Result, params};

use super::Bot;

pub struct Store(Connection);

/// Each entry brings the database from its number to the next.
const STEPS: [&str; 1] = ["
    CREATE TABLE bots (
        id TEXT PRIMARY KEY,
        record TEXT NOT NULL,
        chat_session_id TEXT NOT NULL DEFAULT '',
        first_run INTEGER NOT NULL DEFAULT 1,
        prompts INTEGER NOT NULL DEFAULT 0,
        created_at INTEGER NOT NULL DEFAULT (unixepoch())
    );
    -- What a conversation was told, to tell it only what changed
    CREATE TABLE given (
        session_id TEXT NOT NULL,
        part TEXT NOT NULL,
        content TEXT NOT NULL,
        PRIMARY KEY (session_id, part)
    );
"];

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        let mut database = Connection::open(path)?;
        database.busy_timeout(std::time::Duration::from_secs(5))?;
        let step: u32 = database.pragma_query_value(None, "user_version", |row| row.get(0))?;
        for (number, sql) in (1u32..).zip(STEPS).skip(step as usize) {
            let change = database.transaction()?;
            change.execute_batch(sql)?;
            change.pragma_update(None, "user_version", number)?;
            change.commit()?;
        }
        Ok(Self(database))
    }

    fn record(bot: &Bot) -> Result<String> {
        serde_json::to_string(bot).map_err(|e| rusqlite::Error::ToSqlConversionFailure(e.into()))
    }

    /// The oldest first.
    pub fn bots(&self) -> Result<Vec<Bot>> {
        let mut query = self.0.prepare("SELECT id, record, chat_session_id, first_run FROM bots ORDER BY created_at, rowid")?;
        // One that cannot be read must not hide the others
        Ok(query.query_map([], Self::read)?.filter_map(Result::ok).collect())
    }

    pub fn bot(&self, id: &str) -> Result<Option<Bot>> {
        self.0.query_row("SELECT id, record, chat_session_id, first_run FROM bots WHERE id = ?1", [id], Self::read).optional()
    }

    fn read(row: &rusqlite::Row) -> Result<Bot> {
        let bot: Bot = serde_json::from_str(&row.get::<_, String>(1)?)
            .map_err(|e| rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, e.into()))?;
        Ok(Bot { id: row.get(0)?, chat_session_id: row.get(2)?, first_run: row.get(3)?, ..bot })
    }

    pub fn add(&self, bot: &Bot) -> Result<()> {
        self.0.execute("INSERT INTO bots (id, record) VALUES (?1, ?2)", params![bot.id, Self::record(bot)?])?;
        Ok(())
    }

    pub fn update(&self, bot: &Bot) -> Result<()> {
        self.0.execute("UPDATE bots SET record = ?2, chat_session_id = ?3 WHERE id = ?1", params![bot.id, Self::record(bot)?, bot.chat_session_id])?;
        Ok(())
    }

    pub fn delete(&self, id: &str) -> Result<()> {
        self.0.execute("DELETE FROM given WHERE session_id = (SELECT chat_session_id FROM bots WHERE id = ?1)", [id])?;
        self.0.execute("DELETE FROM bots WHERE id = ?1", [id])?;
        Ok(())
    }

    /// The conversation the bot is in now. What earlier ones were told is not needed any more.
    pub fn set_chat(&self, id: &str, session: &str) -> Result<()> {
        self.0.execute(
            "DELETE FROM given WHERE session_id = (SELECT chat_session_id FROM bots WHERE id = ?1 AND chat_session_id != ?2)",
            [id, session],
        )?;
        self.0.execute("UPDATE bots SET chat_session_id = ?2 WHERE id = ?1", [id, session])?;
        Ok(())
    }

    pub fn count_prompt(&self, id: &str) -> Result<()> {
        self.0.execute("UPDATE bots SET prompts = prompts + 1 WHERE id = ?1 AND first_run = 1", [id])?;
        Ok(())
    }

    /// An answer was given: the first run ends when that was more than the greeting.
    pub fn end_first_run(&self, id: &str) -> Result<()> {
        self.0.execute("UPDATE bots SET first_run = 0 WHERE id = ?1 AND prompts > 1", [id])?;
        Ok(())
    }

    pub fn given(&self, session: &str, part: &str) -> Result<Option<String>> {
        self.0.query_row("SELECT content FROM given WHERE session_id = ?1 AND part = ?2", [session, part], |row| row.get(0)).optional()
    }

    pub fn give(&self, session: &str, part: &str, content: &str) -> Result<()> {
        self.0.execute("INSERT OR REPLACE INTO given (session_id, part, content) VALUES (?1, ?2, ?3)", [session, part, content])?;
        Ok(())
    }

    /// The conversation was cut short, so it has to be told again.
    pub fn forget_given(&self, session: &str) -> Result<()> {
        self.0.execute("DELETE FROM given WHERE session_id = ?1", [session])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_bots_when_it_is_opened_again() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("bots.sqlite");
        let bot = Bot { id: "a".into(), name: "ミナ".into(), first_run: true, ..Default::default() };
        let store = Store::open(&file).unwrap();
        store.add(&bot).unwrap();
        for _ in 0..2 {
            store.count_prompt("a").unwrap();
        }
        store.end_first_run("a").unwrap();
        store.set_chat("a", "s1").unwrap();
        drop(store);
        let store = Store::open(&file).unwrap();
        assert_eq!(store.bots().unwrap(), [Bot { first_run: false, chat_session_id: "s1".into(), ..bot }]);
    }

    #[test]
    fn a_new_conversation_was_told_nothing() {
        let store = Store::open(Path::new(":memory:")).unwrap();
        store.add(&Bot { id: "a".into(), ..Default::default() }).unwrap();
        store.set_chat("a", "s1").unwrap();
        store.give("s1", "soul", "x").unwrap();
        // The same one again, after a restart
        store.set_chat("a", "s1").unwrap();
        assert_eq!(store.given("s1", "soul").unwrap().as_deref(), Some("x"));
        store.set_chat("a", "s2").unwrap();
        assert_eq!(store.given("s1", "soul").unwrap(), None);
        assert_eq!(store.given("s2", "soul").unwrap(), None);
    }

    #[test]
    fn a_record_that_cannot_be_read_hides_no_other() {
        let store = Store::open(Path::new(":memory:")).unwrap();
        store.0.execute("INSERT INTO bots (id, record) VALUES ('broken', '{')", []).unwrap();
        store.add(&Bot { id: "a".into(), ..Default::default() }).unwrap();
        assert_eq!(store.bots().unwrap().len(), 1);
    }
}
