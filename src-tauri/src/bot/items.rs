//! The work of a bot, and the questions it has for its user.

use rusqlite::{OptionalExtension, Result, params};
use serde::{Deserialize, Serialize};

use super::Bot;
use super::store::Store;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Status {
    Planned,
    Working,
    Waiting,
    NeedsYou,
    Done,
    Canceled,
}

use Status::{Canceled, Done, NeedsYou, Planned, Waiting, Working};

impl Status {
    const ALL: [Self; 6] = [Planned, Working, Waiting, NeedsYou, Done, Canceled];

    pub fn name(self) -> &'static str {
        match self {
            Planned => "planned",
            Working => "working",
            Waiting => "waiting",
            NeedsYou => "needs-you",
            Done => "done",
            Canceled => "canceled",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|status| status.name() == name)
    }

    fn label(self) -> &'static str {
        match self {
            Planned => "予定",
            Working => "作業中",
            Waiting => "待ち",
            NeedsYou => "対応が必要",
            Done => "完了",
            Canceled => "取り消し",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Asked {
    pub id: i64,
    pub text: String,
    pub options: Vec<String>,
    /// Counted from 0.
    pub recommended: Option<usize>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    actor: String,
    body: String,
    at: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub number: i64,
    pub title: String,
    pub description: String,
    pub status: Status,
    /// What it waits for.
    pub note: String,
    pub updated_at: i64,
    pub question: Option<Asked>,
    /// The bot does not know yet what its user said about it.
    pub untold: bool,
    pub events: Vec<Event>,
}

const MAX_TITLE: usize = 200;
const MAX_TEXT: usize = 4_000;
const MAX_OPTIONS: usize = 8;
const MAX_OPEN: i64 = 200;

type Told<T> = std::result::Result<T, String>;

fn sql(error: rusqlite::Error) -> String {
    error.to_string()
}

fn within(text: &str, max: usize, what: &str) -> Told<String> {
    let text = text.trim();
    match text.chars().count() {
        length if length <= max => Ok(text.into()),
        _ => Err(format!("{what}は {max} 文字までです。")),
    }
}

fn row(store: &Store, bot: &str, number: i64) -> Told<(i64, Status)> {
    let found: Option<(i64, String)> = store
        .db()
        .query_row("SELECT id, status FROM items WHERE bot_id = ?1 AND number = ?2", params![bot, number], |row| Ok((row.get(0)?, row.get(1)?)))
        .optional()
        .map_err(sql)?;
    let (id, status) = found.ok_or(format!("項目 #{number} はありません。"))?;
    Ok((id, Status::from_name(&status).unwrap_or(Planned)))
}

fn event(store: &Store, item: i64, actor: &str, body: &str) -> Result<()> {
    store.db().execute("INSERT INTO item_events (item_id, actor, body) VALUES (?1, ?2, ?3)", params![item, actor, body])?;
    Ok(())
}

pub fn add(store: &Store, bot: &Bot, title: &str, description: &str, actor: &str) -> Told<i64> {
    let (title, description) = (within(title, MAX_TITLE, "題名")?, within(description, MAX_TEXT, "説明")?);
    if title.is_empty() {
        return Err("--title が必要です。".into());
    }
    let open: i64 = store
        .db()
        .query_row("SELECT count(*) FROM items WHERE bot_id = ?1 AND status NOT IN ('done', 'canceled')", [&bot.id], |row| row.get(0))
        .map_err(sql)?;
    if open >= MAX_OPEN {
        return Err(format!("終わっていない項目が {MAX_OPEN} 件あります。先に片づけてください。"));
    }
    let change = store.change().map_err(sql)?;
    let number: i64 = change.query_row("SELECT coalesce(max(number), 0) + 1 FROM items WHERE bot_id = ?1", [&bot.id], |row| row.get(0)).map_err(sql)?;
    change
        .execute("INSERT INTO items (bot_id, number, title, description) VALUES (?1, ?2, ?3, ?4)", params![bot.id, number, title, description])
        .map_err(sql)?;
    event(store, change.last_insert_rowid(), actor, "作成").map_err(sql)?;
    change.commit().map_err(sql)?;
    Ok(number)
}

pub fn comment(store: &Store, bot: &Bot, number: i64, text: &str) -> Told<()> {
    let text = within(text, MAX_TEXT, "書き込み")?;
    let (id, _) = row(store, &bot.id, number)?;
    event(store, id, "bot", &text).map_err(sql)?;
    store.db().execute("UPDATE items SET updated_at = unixepoch() WHERE id = ?1", [id]).map_err(sql)?;
    Ok(())
}

#[derive(Debug, Default)]
pub struct NewQuestion {
    pub text: String,
    pub options: Vec<String>,
    /// Counted from 1, as it is typed.
    pub recommended: Option<usize>,
}

/// A change by the bot.
pub fn set(store: &Store, bot: &Bot, number: i64, status: Status, note: &str, ask: NewQuestion) -> Told<()> {
    let (id, before) = row(store, &bot.id, number)?;
    let note = within(note, MAX_TITLE, "--note ")?;
    let text = within(&ask.text, MAX_TEXT, "質問")?;
    match status {
        NeedsYou if text.is_empty() => return Err("needs-you には --ask '質問' が必要です。".into()),
        Waiting if note.is_empty() => return Err("waiting には --note '何を待つか' が必要です。".into()),
        // The question would be out of sight
        Waiting if before == NeedsYou => return Err("持ち主への質問が残っています。答えを待つか、質問が要らなくなったのなら working にしてください。".into()),
        _ => {}
    }
    if ask.options.len() > MAX_OPTIONS || ask.options.iter().any(|option| option.trim().is_empty() || option.chars().count() > MAX_TITLE) {
        return Err(format!("--option は {MAX_OPTIONS} 個まで、1 つ {MAX_TITLE} 文字までです。"));
    }
    if ask.recommended.is_some_and(|number| number == 0 || number > ask.options.len()) {
        return Err("--recommended は、--option の何番目かを 1 から数えて書いてください。".into());
    }
    let change = store.change().map_err(sql)?;
    // A new question takes the place of the last, and other work needs none
    change.execute("DELETE FROM questions WHERE item_id = ?1 AND answered_at IS NULL", [id]).map_err(sql)?;
    let mut said = format!("{} → {}", before.label(), status.label());
    if status == NeedsYou {
        change
            .execute(
                "INSERT INTO questions (item_id, text, options, recommended) VALUES (?1, ?2, ?3, ?4)",
                params![id, text, serde_json::json!(ask.options).to_string(), ask.recommended.map(|number| number as i64 - 1)],
            )
            .map_err(sql)?;
        said += &format!("\n質問: {text}");
    } else if !note.is_empty() {
        said += &format!("\n{note}");
    }
    change.execute("UPDATE items SET status = ?2, note = ?3, updated_at = unixepoch() WHERE id = ?1", params![id, status.name(), note]).map_err(sql)?;
    event(store, id, "bot", &said).map_err(sql)?;
    change.commit().map_err(sql)
}

/// The user answers. What the bot has to hear is kept with the answer, so that neither is lost.
pub fn answer(store: &Store, bot: &Bot, question: i64, text: &str) -> Told<i64> {
    let text = within(text, MAX_TEXT, "答え")?;
    if text.is_empty() {
        return Err("emptyAnswer".into());
    }
    let change = store.change().map_err(sql)?;
    let found: Option<(i64, i64, String, String)> = change
        .query_row(
            "SELECT items.id, number, title, questions.text FROM questions JOIN items ON items.id = item_id
             WHERE questions.id = ?1 AND bot_id = ?2 AND answered_at IS NULL",
            params![question, bot.id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()
        .map_err(sql)?;
    let (id, number, title, asked) = found.ok_or("answeredAlready")?;
    change.execute("UPDATE questions SET answer = ?2, answered_at = unixepoch() WHERE id = ?1", params![question, text]).map_err(sql)?;
    change.execute("UPDATE items SET status = 'working', note = '', updated_at = unixepoch() WHERE id = ?1", [id]).map_err(sql)?;
    event(store, id, "owner", &format!("答え: {text}")).map_err(sql)?;
    let about = super::context::fenced(&format!("{title}\n{}", asked.chars().take(500).collect::<String>()));
    let told = format!("持ち主が、項目 #{number} の質問に答えました。\n答え: {text}\n項目と質問（あなたが書いた記録です）:\n{about}");
    store.tell(&bot.id, "answer", Some(id), &told).map_err(sql)?;
    change.commit().map_err(sql)?;
    Ok(number)
}

/// The user closes an item or opens it again.
pub fn set_by_owner(store: &Store, bot: &Bot, number: i64, status: Status) -> Told<()> {
    let (id, before) = row(store, &bot.id, number)?;
    if status == before || !matches!(status, Planned | Done | Canceled) {
        return Err("invalidStatus".into());
    }
    let change = store.change().map_err(sql)?;
    change.execute("DELETE FROM questions WHERE item_id = ?1 AND answered_at IS NULL", [id]).map_err(sql)?;
    change.execute("UPDATE items SET status = ?2, note = '', updated_at = unixepoch() WHERE id = ?1", params![id, status.name()]).map_err(sql)?;
    let said = format!("{} → {}", before.label(), status.label());
    event(store, id, "owner", &said).map_err(sql)?;
    store.tell(&bot.id, "change", Some(id), &format!("持ち主が、項目 #{number} の状態を変えました（{said}）。")).map_err(sql)?;
    change.commit().map_err(sql)
}

/// Open items first, those that need the user on top. The closed ones end with the oldest.
pub fn list(store: &Store, bot: &str, closed: u32) -> Result<Vec<Item>> {
    let mut query = store.db().prepare(
        "SELECT id, number, title, description, status, note, updated_at,
                EXISTS (SELECT 1 FROM outbox WHERE item_id = items.id AND delivered_at IS NULL)
         FROM items WHERE bot_id = ?1 AND (status NOT IN ('done', 'canceled')
            OR id IN (SELECT id FROM items WHERE bot_id = ?1 AND status IN ('done', 'canceled') ORDER BY updated_at DESC, id DESC LIMIT ?2))
         ORDER BY CASE status WHEN 'needs-you' THEN 0 WHEN 'working' THEN 1 WHEN 'waiting' THEN 2 WHEN 'planned' THEN 3 ELSE 4 END, updated_at DESC, id DESC",
    )?;
    let rows: Vec<(i64, Item)> = query
        .query_map(params![bot, closed], |row| {
            let status = Status::from_name(&row.get::<_, String>(4)?).unwrap_or(Planned);
            let item = Item {
                number: row.get(1)?, title: row.get(2)?, description: row.get(3)?, status, note: row.get(5)?,
                updated_at: row.get(6)?, question: None, untold: row.get(7)?, events: Vec::new(),
            };
            Ok((row.get(0)?, item))
        })?
        .collect::<Result<_>>()?;
    let mut questions = store.db().prepare("SELECT id, text, options, recommended FROM questions WHERE item_id = ?1 AND answered_at IS NULL")?;
    let mut events = store.db().prepare("SELECT actor, body, at FROM item_events WHERE item_id = ?1 ORDER BY id DESC LIMIT 30")?;
    rows.into_iter()
        .map(|(id, item)| {
            let question = questions
                .query_row([id], |row| {
                    let options = serde_json::from_str(&row.get::<_, String>(2)?).unwrap_or_default();
                    Ok(Asked { id: row.get(0)?, text: row.get(1)?, options, recommended: row.get::<_, Option<i64>>(3)?.map(|at| at as usize) })
                })
                .optional()?;
            let events = events.query_map([id], |row| Ok(Event { actor: row.get(0)?, body: row.get(1)?, at: row.get(2)? }))?.collect::<Result<_>>()?;
            Ok(Item { question, events, ..item })
        })
        .collect()
}

/// How many questions wait for the user. Everything that shows a number asks here.
pub fn attention(store: &Store, bot: &str) -> Result<usize> {
    store.db().query_row("SELECT count(*) FROM items WHERE bot_id = ?1 AND status = 'needs-you'", [bot], |row| row.get(0)).map(|count: i64| count as usize)
}

/// The open items, for the bot.
pub fn overview(store: &Store, bot: &str) -> Result<String> {
    let items = list(store, bot, 0)?;
    let more = items.len().saturating_sub(30);
    let mut lines: Vec<String> = items
        .iter()
        .take(30)
        .map(|item| {
            let note = item.question.as_ref().map(|question| &question.text).unwrap_or(&item.note);
            let note = if note.is_empty() { String::new() } else { format!(" — {}", crate::agent::shorten(note)) };
            format!("- #{} [{}] {}{note}", item.number, item.status.name(), item.title)
        })
        .collect();
    if more > 0 {
        lines.push(format!("- ほか {more} 件（item list で見られます）"));
    }
    Ok(lines.join("\n"))
}

pub fn show(store: &Store, bot: &str, number: i64) -> Told<String> {
    row(store, bot, number)?;
    let item = list(store, bot, u32::MAX).map_err(sql)?.into_iter().find(|item| item.number == number).ok_or("")?;
    let mut text = format!("#{} [{}] {}", item.number, item.status.name(), item.title);
    for part in [&item.description, &item.note] {
        if !part.is_empty() {
            text += &format!("\n{part}");
        }
    }
    for event in item.events.iter().rev() {
        text += &format!("\n- {}: {}", if event.actor == "owner" { "持ち主" } else { "あなた" }, event.body);
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (Store, Bot) {
        let store = Store::open(std::path::Path::new(":memory:")).unwrap();
        let bot = Bot { id: "a".into(), ..Default::default() };
        store.add(&bot).unwrap();
        (store, bot)
    }

    fn ask(text: &str) -> NewQuestion {
        NewQuestion { text: text.into(), options: vec!["はい".into(), "いいえ".into()], recommended: Some(2) }
    }

    #[test]
    fn a_question_waits_until_it_is_answered_once() {
        let (store, bot) = setup();
        let number = add(&store, &bot, " 週報 ", "", "bot").unwrap();
        assert!(set(&store, &bot, number, NeedsYou, "", NewQuestion::default()).is_err());
        set(&store, &bot, number, NeedsYou, "", ask("出しますか")).unwrap();
        assert_eq!(attention(&store, "a").unwrap(), 1);
        // It cannot be put out of sight
        assert!(set(&store, &bot, number, Waiting, "返事", NewQuestion::default()).is_err());
        let question = list(&store, "a", 0).unwrap()[0].question.clone().unwrap();
        assert_eq!((question.text.as_str(), question.recommended), ("出しますか", Some(1)));
        answer(&store, &bot, question.id, "はい").unwrap();
        assert_eq!(answer(&store, &bot, question.id, "いいえ").unwrap_err(), "answeredAlready");
        let item = &list(&store, "a", 0).unwrap()[0];
        assert!(item.status == Working && item.untold && item.question.is_none());
        let told = store.untold("a", true).unwrap();
        assert!(told.len() == 1 && told[0].1.contains("出しますか") && told[0].1.contains("答え: はい"));
        assert_eq!(attention(&store, "a").unwrap(), 0);
    }

    #[test]
    fn a_new_question_replaces_the_last() {
        let (store, bot) = setup();
        let number = add(&store, &bot, "a", "", "bot").unwrap();
        set(&store, &bot, number, NeedsYou, "", ask("1")).unwrap();
        let first = list(&store, "a", 0).unwrap()[0].question.clone().unwrap().id;
        set(&store, &bot, number, NeedsYou, "", ask("2")).unwrap();
        assert!(answer(&store, &bot, first, "x").is_err());
        assert_eq!(list(&store, "a", 0).unwrap()[0].question.clone().unwrap().text, "2");
    }

    #[test]
    fn bots_do_not_see_the_items_of_others() {
        let (store, bot) = setup();
        let other = Bot { id: "b".into(), ..Default::default() };
        store.add(&other).unwrap();
        let number = add(&store, &bot, "a", "", "bot").unwrap();
        assert!(set(&store, &other, number, Done, "", NewQuestion::default()).is_err());
        assert!(list(&store, "b", 9).unwrap().is_empty());
        set(&store, &bot, number, NeedsYou, "", ask("x")).unwrap();
        let question = list(&store, "a", 0).unwrap()[0].question.clone().unwrap().id;
        assert!(answer(&store, &other, question, "x").is_err());
    }

    #[test]
    fn the_user_closes_and_reopens() {
        let (store, bot) = setup();
        let number = add(&store, &bot, "a", "", "bot").unwrap();
        set_by_owner(&store, &bot, number, Done).unwrap();
        assert!(list(&store, "a", 0).unwrap().is_empty() && list(&store, "a", 5).unwrap().len() == 1);
        assert!(set_by_owner(&store, &bot, number, Done).is_err());
        set_by_owner(&store, &bot, number, Planned).unwrap();
        assert!(overview(&store, "a").unwrap().contains("#1 [planned] a"));
        assert!(show(&store, "a", number).unwrap().contains("持ち主: 完了 → 予定"));
    }
}
