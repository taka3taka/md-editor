//! What the app remembers about the bots. Only the app writes here.

use std::path::Path;

use rusqlite::{Connection, OptionalExtension, Result, params};

use super::Bot;

pub struct Store(Connection);

/// Each entry brings the database from its number to the next.
const STEPS: [&str; 4] = ["
    CREATE TABLE bots (
        id TEXT PRIMARY KEY,
        record TEXT NOT NULL,
        chat_session_id TEXT NOT NULL DEFAULT '',
        first_run INTEGER NOT NULL DEFAULT 1,
        prompts INTEGER NOT NULL DEFAULT 0,
        -- The agent it was started with last
        started_with TEXT,
        created_at INTEGER NOT NULL DEFAULT (unixepoch())
    );
    -- What a conversation was told, to tell it only what changed
    CREATE TABLE given (
        bot_id TEXT NOT NULL REFERENCES bots (id) ON DELETE CASCADE,
        part TEXT NOT NULL,
        session_id TEXT NOT NULL,
        content TEXT NOT NULL,
        PRIMARY KEY (bot_id, part)
    );
    -- The memory as it was when an agent began to work
    CREATE TABLE memory_bases (
        bot_id TEXT NOT NULL REFERENCES bots (id) ON DELETE CASCADE,
        work TEXT NOT NULL,
        content TEXT NOT NULL,
        PRIMARY KEY (bot_id, work)
    );
    CREATE TABLE memory_history (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        bot_id TEXT NOT NULL REFERENCES bots (id) ON DELETE CASCADE,
        cause TEXT NOT NULL,
        added TEXT NOT NULL,
        removed TEXT NOT NULL,
        restored TEXT NOT NULL,
        secret INTEGER NOT NULL,
        at INTEGER NOT NULL DEFAULT (unixepoch())
    );
    CREATE INDEX memory_history_of ON memory_history (bot_id, id);
    CREATE TABLE items (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        bot_id TEXT NOT NULL REFERENCES bots (id) ON DELETE CASCADE,
        number INTEGER NOT NULL,
        title TEXT NOT NULL,
        description TEXT NOT NULL DEFAULT '',
        status TEXT NOT NULL DEFAULT 'planned',
        note TEXT NOT NULL DEFAULT '',
        updated_at INTEGER NOT NULL DEFAULT (unixepoch()),
        UNIQUE (bot_id, number)
    );
    CREATE TABLE item_events (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        item_id INTEGER NOT NULL REFERENCES items (id) ON DELETE CASCADE,
        actor TEXT NOT NULL,
        body TEXT NOT NULL,
        at INTEGER NOT NULL DEFAULT (unixepoch())
    );
    CREATE INDEX item_events_of ON item_events (item_id, id);
    CREATE TABLE questions (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        item_id INTEGER NOT NULL REFERENCES items (id) ON DELETE CASCADE,
        text TEXT NOT NULL,
        options TEXT NOT NULL,
        recommended INTEGER,
        answer TEXT,
        answered_at INTEGER
    );
    CREATE INDEX questions_of ON questions (item_id);
    -- What the conversation of a bot has to hear
    CREATE TABLE outbox (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        bot_id TEXT NOT NULL REFERENCES bots (id) ON DELETE CASCADE,
        kind TEXT NOT NULL,
        item_id INTEGER REFERENCES items (id) ON DELETE CASCADE,
        body TEXT NOT NULL,
        delivered_at INTEGER
    );
    CREATE INDEX outbox_of ON outbox (bot_id, delivered_at);
    CREATE TABLE schedules (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        bot_id TEXT NOT NULL REFERENCES bots (id) ON DELETE CASCADE,
        title TEXT NOT NULL,
        prompt TEXT NOT NULL,
        cron TEXT NOT NULL,
        enabled INTEGER NOT NULL,
        by_bot INTEGER NOT NULL,
        next_at INTEGER,
        failures INTEGER NOT NULL DEFAULT 0
    );
    CREATE TABLE runs (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        bot_id TEXT NOT NULL REFERENCES bots (id) ON DELETE CASCADE,
        schedule_id INTEGER REFERENCES schedules (id) ON DELETE SET NULL,
        title TEXT NOT NULL,
        prompt TEXT NOT NULL,
        due_at INTEGER NOT NULL,
        status TEXT NOT NULL,
        result TEXT NOT NULL DEFAULT '',
        started_at INTEGER,
        ended_at INTEGER,
        -- The same time never runs twice
        UNIQUE (schedule_id, due_at)
    );
    CREATE INDEX runs_of ON runs (bot_id, id);
    -- What a run was not allowed to use
    CREATE TABLE denied (
        run_id INTEGER NOT NULL REFERENCES runs (id) ON DELETE CASCADE,
        tool TEXT NOT NULL,
        detail TEXT NOT NULL,
        UNIQUE (run_id, tool, detail)
    );
    -- What the user allowed the runs of a bot nevertheless
    CREATE TABLE allowed (
        bot_id TEXT NOT NULL REFERENCES bots (id) ON DELETE CASCADE,
        tool TEXT NOT NULL,
        PRIMARY KEY (bot_id, tool)
    );
", "
    -- What the user lets the runs of a bot start, word for word
    CREATE TABLE commands (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        bot_id TEXT NOT NULL REFERENCES bots (id) ON DELETE CASCADE,
        command TEXT NOT NULL,
        -- Of its scripts as they were then
        seal TEXT NOT NULL,
        UNIQUE (bot_id, command)
    );
    -- The user wants it to stop, whichever process runs it
    ALTER TABLE runs ADD COLUMN stop INTEGER NOT NULL DEFAULT 0;
", "
    -- What agents outside of the app would like to have, for the user to allow
    CREATE TABLE proposals (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        body TEXT NOT NULL,
        -- Of the scripts of its commands, as they were then
        seals TEXT NOT NULL,
        status TEXT NOT NULL DEFAULT 'waiting',
        -- The bot it made or changed
        bot_id TEXT,
        at INTEGER NOT NULL DEFAULT (unixepoch()),
        answered_at INTEGER
    );
", "
    -- What agents made for the user
    CREATE TABLE made (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        title TEXT NOT NULL,
        url TEXT NOT NULL,
        path TEXT NOT NULL,
        at INTEGER NOT NULL DEFAULT (unixepoch())
    );
"];

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        let mut database = Connection::open(path)?;
        database.busy_timeout(std::time::Duration::from_secs(5))?;
        database.pragma_update(None, "foreign_keys", true)?;
        let step: u32 = database.pragma_query_value(None, "user_version", |row| row.get(0))?;
        for (number, sql) in (1u32..).zip(STEPS).skip(step as usize) {
            let change = database.transaction()?;
            change.execute_batch(sql)?;
            change.pragma_update(None, "user_version", number)?;
            change.commit()?;
        }
        Ok(Self(database))
    }

    pub fn db(&self) -> &Connection {
        &self.0
    }

    /// Several changes that happen together or not at all.
    pub fn change(&self) -> Result<rusqlite::Transaction<'_>> {
        self.0.unchecked_transaction()
    }

    /// The same, when it reads first: another process that writes meanwhile would make it fail.
    pub fn change_alone(&self) -> Result<rusqlite::Transaction<'_>> {
        rusqlite::Transaction::new_unchecked(&self.0, rusqlite::TransactionBehavior::Immediate)
    }

    /// The conversation of the bot has to hear `body`.
    pub fn tell(&self, bot: &str, kind: &str, item: Option<i64>, body: &str) -> Result<()> {
        self.0.execute("INSERT INTO outbox (bot_id, kind, item_id, body) VALUES (?1, ?2, ?3, ?4)", params![bot, kind, item, body])?;
        Ok(())
    }

    /// What it did not hear yet; with `urgent` only answers it waits for.
    pub fn untold(&self, bot: &str, urgent: bool) -> Result<Vec<(i64, String)>> {
        let mut query = self.0.prepare("SELECT id, body FROM outbox WHERE bot_id = ?1 AND delivered_at IS NULL AND (?2 = 0 OR kind = 'answer') ORDER BY id")?;
        query.query_map(params![bot, urgent], |row| Ok((row.get(0)?, row.get(1)?)))?.collect()
    }

    /// Take what is to be told, as much as fits into `max` characters.
    pub fn take_untold(&self, bot: &str, urgent: bool, max: usize) -> Result<Option<String>> {
        let mut parts: Vec<String> = Vec::new();
        let mut left = max;
        for (id, body) in self.untold(bot, urgent)? {
            let length = body.chars().count();
            if length > left && !parts.is_empty() {
                break;
            }
            left = left.saturating_sub(length);
            parts.push(body.chars().take(max).collect());
            self.0.execute("UPDATE outbox SET delivered_at = unixepoch() WHERE id = ?1", [id])?;
        }
        Ok((!parts.is_empty()).then(|| parts.join("\n\n")))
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
        self.0.execute("DELETE FROM bots WHERE id = ?1", [id])?;
        Ok(())
    }

    /// The conversation the bot is in now.
    pub fn set_chat(&self, id: &str, session: &str) -> Result<()> {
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

    /// The agent it was started with last.
    pub fn started_with(&self, id: &str) -> Result<Option<String>> {
        self.0.query_row("SELECT started_with FROM bots WHERE id = ?1", [id], |row| row.get(0))
    }

    pub fn set_started_with(&self, id: &str, agent: &str) -> Result<()> {
        self.0.execute("UPDATE bots SET started_with = ?2 WHERE id = ?1", [id, agent])?;
        Ok(())
    }

    /// What the conversation was told. Each bot has one, so another replaces it.
    pub fn given(&self, bot: &str, session: &str, part: &str) -> Result<Option<String>> {
        self.0
            .query_row("SELECT content FROM given WHERE bot_id = ?1 AND part = ?2 AND session_id = ?3", [bot, part, session], |row| row.get(0))
            .optional()
    }

    pub fn give(&self, bot: &str, session: &str, part: &str, content: &str) -> Result<()> {
        self.0.execute(
            "INSERT OR REPLACE INTO given (bot_id, part, session_id, content) VALUES (?1, ?2, ?3, ?4)",
            [bot, part, session, content],
        )?;
        Ok(())
    }

    /// The conversation was cut short, so it has to be told again.
    pub fn forget_given(&self, bot: &str) -> Result<()> {
        self.0.execute("DELETE FROM given WHERE bot_id = ?1", [bot])?;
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
        for id in ["a", "b"] {
            store.add(&Bot { id: id.into(), ..Default::default() }).unwrap();
        }
        store.give("a", "s1", "soul", "x").unwrap();
        // Another bot that names the conversation changes nothing
        store.give("b", "s1", "soul", "y").unwrap();
        store.forget_given("b").unwrap();
        assert_eq!(store.given("a", "s1", "soul").unwrap().as_deref(), Some("x"));
        assert_eq!(store.given("a", "s2", "soul").unwrap(), None);
        store.delete("a").unwrap();
        assert_eq!(store.given("a", "s1", "soul").unwrap(), None);
    }

    #[test]
    fn remembers_the_agent() {
        let store = Store::open(Path::new(":memory:")).unwrap();
        store.add(&Bot { id: "a".into(), ..Default::default() }).unwrap();
        assert_eq!(store.started_with("a").unwrap(), None);
        store.set_started_with("a", "codex").unwrap();
        assert_eq!(store.started_with("a").unwrap().as_deref(), Some("codex"));
    }

    #[test]
    fn a_record_that_cannot_be_read_hides_no_other() {
        let store = Store::open(Path::new(":memory:")).unwrap();
        store.0.execute("INSERT INTO bots (id, record) VALUES ('broken', '{')", []).unwrap();
        store.add(&Bot { id: "a".into(), ..Default::default() }).unwrap();
        assert_eq!(store.bots().unwrap().len(), 1);
    }
}
