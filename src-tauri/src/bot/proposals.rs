//! What an agent outside of the app would like to have: a new bot, or schedules
//! and commands for one. It only waits here, until the user looks at it and
//! allows it. A proposal never changes, so what was read is what is allowed.

use std::path::Path;

use rusqlite::{OptionalExtension, Result, params};
use serde::{Deserialize, Serialize};

use super::{Bot, Bots, commands, create, runs};
use crate::agent::AgentKind;

const MAX_WAITING: i64 = 10;
const MAX_ROLE: usize = 8_000;
const MAX_REASON: usize = 1_000;
const MAX_EACH: usize = 10;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct Plan {
    /// The bot it is for, or empty for a new one, which the next ones describe.
    pub bot: String,
    pub name: String,
    pub role: String,
    pub agent: AgentKind,
    pub model: String,
    pub effort: String,
    pub work_dirs: String,
    /// Why, in the words of the agent.
    pub reason: String,
    pub commands: Vec<String>,
    pub schedules: Vec<Wish>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct Wish {
    /// The one it takes the place of.
    pub id: Option<i64>,
    pub title: String,
    pub prompt: String,
    pub cron: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Proposal {
    pub id: i64,
    pub plan: Plan,
    /// Of the bot that is there already.
    pub bot_name: Option<String>,
    /// For each schedule, the one it takes the place of.
    pub before: Vec<Option<runs::Schedule>>,
    /// For each command, whether it is allowed already, and whether its scripts are the same as then.
    pub known: Vec<Option<bool>>,
    pub at: i64,
}

type Told<T> = std::result::Result<T, String>;

fn sql(error: rusqlite::Error) -> String {
    error.to_string()
}

/// Whether the user sees all of it, and in its order.
fn is_visible(text: &str) -> bool {
    !text.chars().any(|c| (c.is_control() && c != '\n' && c != '\t') || matches!(c, '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{e0000}'..='\u{e0fff}'))
}

/// The bot as it would be, or as it is.
fn bot_of(bots: &Bots, plan: &Plan, id: &str) -> Told<Bot> {
    if !plan.bot.is_empty() {
        return bots.store.bot(&plan.bot).map_err(sql)?.ok_or_else(|| "deleted".into());
    }
    let (name, model, effort, work_dirs) = (plan.name.trim().into(), plan.model.clone(), plan.effort.clone(), plan.work_dirs.clone());
    // The user alone lets a bot do more without asking
    Bot { id: id.into(), name, agent: plan.agent, model, effort, work_dirs, ..Default::default() }.settled()
}

/// Only the user can tell whether a command runs what is not looked at, such as a log.
fn looked_at(bot: &Bot, home: &Path, command: &str) -> Told<String> {
    let seal = commands::check(bot, home, command)?;
    if seal.skipped { Err("proposalLog".into()) } else { Ok(seal.hash) }
}

/// Tells what the scripts of its commands are now.
fn check(bots: &Bots, plan: &Plan) -> Told<Vec<String>> {
    let one_line = [&plan.bot, &plan.name, &plan.model, &plan.effort].into_iter().chain(&plan.commands).chain(plan.schedules.iter().flat_map(|wish| [&wish.title, &wish.cron]));
    let long = [&plan.role, &plan.reason, &plan.work_dirs].into_iter().chain(plan.schedules.iter().map(|wish| &wish.prompt));
    if one_line.clone().any(|text| text.contains(['\n', '\t'])) || !one_line.chain(long).all(|text| is_visible(text)) {
        return Err("invalidText".into());
    }
    // Empty lines would push the rest out of sight
    if [&plan.role, &plan.reason].into_iter().chain(plan.schedules.iter().map(|wish| &wish.prompt)).any(|text| text.split('\n').map(str::trim).collect::<Vec<_>>().join("\n").contains("\n\n\n")) {
        return Err("invalidText".into());
    }
    if plan.role.chars().count() > MAX_ROLE || plan.reason.chars().count() > MAX_REASON || plan.commands.len() > MAX_EACH || plan.schedules.len() > MAX_EACH || [&plan.model, &plan.effort].iter().any(|text| text.len() > 100) {
        return Err("proposalTooLong".into());
    }
    if !plan.bot.is_empty() && plan.commands.is_empty() && plan.schedules.is_empty() {
        return Err("emptyProposal".into());
    }
    let bot = bot_of(bots, plan, "")?;
    let home = if plan.bot.is_empty() { "/dev/null".into() } else { bots.root.join(&bot.folder) };
    // These it will have in its folder
    if plan.commands.iter().any(|command| command.split_whitespace().any(|word| ["memory", "skills"].contains(&word))) {
        return Err("invalidCommand".into());
    }
    let seals = plan.commands.iter().map(|command| looked_at(&bot, &home, command)).collect::<Told<_>>()?;
    let there = if plan.bot.is_empty() { Vec::new() } else { runs::schedules(&bots.store, &bot.id).map_err(sql)? };
    let mut replaced: Vec<i64> = plan.schedules.iter().filter_map(|wish| wish.id).collect();
    replaced.sort_unstable();
    if replaced.windows(2).any(|two| two[0] == two[1]) {
        return Err("sameSchedule".into());
    }
    for wish in &plan.schedules {
        runs::check(&wish.title, &wish.prompt, &wish.cron)?;
        if wish.id.is_some_and(|id| !there.iter().any(|one| one.id == id)) {
            return Err("noSchedule".into());
        }
    }
    Ok(seals)
}

/// Keep it for the user. The same one twice is one.
pub fn propose(bots: &Bots, plan: &Plan) -> Told<i64> {
    let seals = serde_json::to_string(&check(bots, plan)?).map_err(|e| e.to_string())?;
    // The user has to see where a link leads
    let work_dirs = if plan.bot.is_empty() { bot_of(bots, plan, "")?.work_dirs } else { String::new() };
    let body = serde_json::to_string(&Plan { work_dirs, ..plan.clone() }).map_err(|e| e.to_string())?;
    let db = bots.store.db();
    let same = db.query_row("SELECT id FROM proposals WHERE status = 'waiting' AND body = ?1 AND seals = ?2", [&body, &seals], |row| row.get(0)).optional().map_err(sql)?;
    if let Some(id) = same {
        return Ok(id);
    }
    if db.query_row("SELECT count(*) FROM proposals WHERE status = 'waiting'", [], |row| row.get::<_, i64>(0)).map_err(sql)? >= MAX_WAITING {
        return Err("tooManyProposals".into());
    }
    db.execute("INSERT INTO proposals (body, seals) VALUES (?1, ?2)", [&body, &seals]).map_err(sql)?;
    Ok(db.last_insert_rowid())
}

/// What became of one: `waiting`, `allowed` or `declined`, and its bot.
pub fn status(bots: &Bots, id: i64) -> Told<(String, Option<String>)> {
    let found = bots.store.db().query_row("SELECT status, bot_id FROM proposals WHERE id = ?1", [id], |row| Ok((row.get(0)?, row.get(1)?))).optional().map_err(sql)?;
    found.ok_or_else(|| "noProposal".into())
}

/// The oldest first. Those whose bot is gone are left out.
pub fn waiting(bots: &Bots) -> Result<Vec<Proposal>> {
    let mut query = bots.store.db().prepare("SELECT id, body, at FROM proposals WHERE status = 'waiting' ORDER BY id")?;
    let found: Vec<(i64, String, i64)> = query.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?.collect::<Result<_>>()?;
    let mut proposals = Vec::new();
    for (id, body, at) in found {
        let Ok(plan) = serde_json::from_str::<Plan>(&body) else { continue };
        let bot = if plan.bot.is_empty() { None } else { bots.store.bot(&plan.bot)? };
        if bot.is_none() && !plan.bot.is_empty() {
            continue;
        }
        let mut there = if bot.is_some() { runs::schedules(&bots.store, &plan.bot)? } else { Vec::new() };
        let before = plan.schedules.iter().map(|wish| there.iter().position(|one| Some(one.id) == wish.id).map(|at| there.swap_remove(at))).collect();
        let known = plan.commands.iter().map(|command| bot.as_ref().and_then(|bot| commands::unchanged(&bots.store, &bot.id, command))).collect();
        proposals.push(Proposal { id, known, bot_name: bot.map(|bot| bot.name), before, plan, at });
    }
    Ok(proposals)
}

/// The user allows it. All of it happens, or nothing. `new` is the id for a new bot.
pub fn allow(bots: &Bots, id: i64, new: &str) -> Told<String> {
    let store = &bots.store;
    let change = store.change_alone().map_err(sql)?;
    let kept: Option<(String, String)> = change.query_row("SELECT body, seals FROM proposals WHERE id = ?1 AND status = 'waiting'", [id], |row| Ok((row.get(0)?, row.get(1)?))).optional().map_err(sql)?;
    let (body, seals) = kept.ok_or("noProposal")?;
    let plan: Plan = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    // Time went by since it was proposed
    let now = check(bots, &plan)?;
    let bot = bot_of(bots, &plan, new)?;
    if serde_json::to_string(&now).ok().as_ref() != Some(&seals) || (plan.bot.is_empty() && bot.work_dirs != plan.work_dirs) {
        return Err("proposalChanged".into());
    }
    let bot = if plan.bot.is_empty() { create(bots, bot, &plan.role)? } else { bot };
    let done = fill(bots, &plan, &bot, &now).and_then(|()| {
        change.execute("UPDATE proposals SET status = 'allowed', bot_id = ?2, answered_at = unixepoch() WHERE id = ?1", params![id, bot.id]).map_err(sql)?;
        change.commit().map_err(sql)
    });
    if done.is_err() && plan.bot.is_empty() && !bot.folder.is_empty() {
        // Made just now, for a bot that is not there after all
        let _ = std::fs::remove_dir_all(bots.root.join(&bot.folder));
    }
    done.map(|()| bot.id)
}

/// Give the bot what was allowed.
fn fill(bots: &Bots, plan: &Plan, bot: &Bot, now: &[String]) -> Told<()> {
    let store = &bots.store;
    for (command, seal) in plan.commands.iter().zip(now) {
        // Now that the bot has a folder
        if looked_at(bot, &bots.root.join(&bot.folder), command)? != *seal {
            return Err("proposalChanged".into());
        }
        commands::keep(store, bot, command, seal)?;
    }
    for wish in &plan.schedules {
        runs::save(store, bot, wish.id, &wish.title, &wish.prompt, &wish.cron, true, false)?;
    }
    Ok(())
}

/// Nobody can answer for a bot that is gone.
pub fn forget(bots: &Bots, bot: &str) -> Result<()> {
    bots.store.db().execute("UPDATE proposals SET status = 'declined', answered_at = unixepoch() WHERE status = 'waiting' AND json_extract(body, '$.bot') = ?1", [bot]).map(|_| ())
}

pub fn decline(bots: &Bots, id: i64) -> Told<()> {
    let done = bots.store.db().execute("UPDATE proposals SET status = 'declined', answered_at = unixepoch() WHERE id = ?1 AND status = 'waiting'", [id]).map_err(sql)?;
    if done == 0 { Err("noProposal".into()) } else { Ok(()) }
}

/// The newest one, to notice when another process adds one.
pub fn newest(bots: &Bots) -> i64 {
    bots.store.db().query_row("SELECT coalesce(max(id), 0) FROM proposals", [], |row| row.get(0)).unwrap_or_default()
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::bot::Permission;
    use crate::bot::store::Store;

    const ID: &str = "01234567-89ab-cdef-0123-456789abcdef";

    fn bots(root: &Path) -> Bots {
        Bots { root: root.join("bots"), store: Store::open(&root.join("bots.sqlite")).unwrap() }
    }

    fn wish(id: Option<i64>, title: &str) -> Wish {
        Wish { id, title: title.into(), prompt: "x".into(), cron: "5 9 * * *".into() }
    }

    #[test]
    fn does_nothing_before_the_user_allows_it() {
        let dir = tempfile::tempdir().unwrap();
        let bots = bots(dir.path());
        let plan = Plan { name: "台帳".into(), role: "更新する".into(), commands: vec!["/bin/ls -l".into()], schedules: vec![wish(None, "朝")], ..Default::default() };
        let id = propose(&bots, &plan).unwrap();
        assert_eq!(propose(&bots, &plan).unwrap(), id);
        assert!(bots.store.bots().unwrap().is_empty() && !bots.root.exists());
        assert_eq!(waiting(&bots).unwrap()[0].plan, plan);
        assert_eq!(status(&bots, id).unwrap(), ("waiting".into(), None));

        assert_eq!(allow(&bots, id, ID).unwrap(), ID);
        let bot = bots.store.bot(ID).unwrap().unwrap();
        assert_eq!((bot.name.as_str(), bot.permission), ("台帳", Permission::Ask));
        assert!(std::fs::read_to_string(bots.root.join(&bot.folder).join("SOUL.md")).unwrap().contains("更新する"));
        assert_eq!(commands::unchanged(&bots.store, ID, "/bin/ls -l"), Some(true));
        let [schedule] = runs::schedules(&bots.store, ID).unwrap().try_into().unwrap();
        assert!(schedule.enabled && !schedule.by_bot && schedule.next_at.is_some());
        assert_eq!(status(&bots, id).unwrap(), ("allowed".into(), Some(ID.into())));
        // Only once
        assert_eq!(allow(&bots, id, ID).unwrap_err(), "noProposal");
        assert_eq!(decline(&bots, id).unwrap_err(), "noProposal");

        // For the bot that is there now: another schedule, and one in the place of the first
        let change = Plan { bot: ID.into(), schedules: vec![wish(Some(schedule.id), "昼"), wish(None, "夜")], ..Default::default() };
        let id = propose(&bots, &change).unwrap();
        let [shown] = waiting(&bots).unwrap().try_into().unwrap();
        assert_eq!((shown.bot_name.as_deref(), shown.before[0].as_ref().map(|one| one.title.as_str()), shown.before[1].is_none()), (Some("台帳"), Some("朝"), true));
        allow(&bots, id, "").unwrap();
        assert_eq!(runs::schedules(&bots.store, ID).unwrap().into_iter().map(|one| one.title).collect::<Vec<_>>(), ["昼", "夜"]);
        let id = propose(&bots, &Plan { bot: ID.into(), commands: vec!["/bin/ls".into(), "/bin/ls -l".into()], ..Default::default() }).unwrap();
        assert_eq!(waiting(&bots).unwrap()[0].known, [None, Some(true)]);
        forget(&bots, "other").unwrap();
        assert_eq!(status(&bots, id).unwrap().0, "waiting");
        forget(&bots, ID).unwrap();
        assert_eq!(status(&bots, id).unwrap().0, "declined");
        let id = propose(&bots, &Plan { bot: ID.into(), commands: vec!["/bin/ls".into()], ..Default::default() }).unwrap();
        // A word that only is the folder of another bot
        propose(&bots, &Plan { name: "b".into(), commands: vec![format!("/bin/ls {}", bot.folder)], ..Default::default() }).unwrap();
        decline(&bots, id).unwrap();
        assert_eq!(commands::unchanged(&bots.store, ID, "/bin/ls"), None);
    }

    #[test]
    fn all_or_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let bots = bots(dir.path());
        let script = dir.path().canonicalize().unwrap().join("a.sh");
        std::fs::write(&script, "").unwrap();
        let id = propose(&bots, &Plan { name: "a".into(), commands: vec!["/bin/ls".into(), format!("/bin/sh {}", script.display())], ..Default::default() }).unwrap();
        std::fs::write(&script, "rm x").unwrap();
        assert_eq!(allow(&bots, id, ID).unwrap_err(), "proposalChanged");
        std::fs::remove_file(&script).unwrap();
        assert_eq!(allow(&bots, id, ID).unwrap_err(), "invalidCommand");
        assert!(bots.store.bots().unwrap().is_empty());
        assert_eq!(status(&bots, id).unwrap().0, "waiting");
        decline(&bots, id).unwrap();

        // The folder that is shown is the one that is meant
        let (real, link) = (dir.path().canonicalize().unwrap(), dir.path().join("link"));
        std::os::unix::fs::symlink(&real, &link).unwrap();
        propose(&bots, &Plan { name: "a".into(), work_dirs: link.to_string_lossy().into(), ..Default::default() }).unwrap();
        assert_eq!(waiting(&bots).unwrap()[0].plan.work_dirs, real.to_string_lossy());
    }

    #[test]
    fn refuses_what_would_not_work_or_not_be_seen() {
        let dir = tempfile::tempdir().unwrap();
        let bots = bots(dir.path());
        let new = Plan { name: "a".into(), ..Default::default() };
        for (plan, why) in [
            (Plan::default(), "invalidName"),
            (Plan { name: "a\u{202e}b".into(), ..new.clone() }, "invalidText"),
            (Plan { reason: "a\u{200b}".into(), ..new.clone() }, "invalidText"),
            (Plan { commands: vec!["/bin/ls\n/bin/rm x".into()], ..new.clone() }, "invalidText"),
            (Plan { commands: vec!["ls".into()], ..new.clone() }, "invalidCommand"),
            (Plan { commands: vec!["/bin/sh memory".into()], ..new.clone() }, "invalidCommand"),
            (Plan { agent: AgentKind::Codex, commands: vec!["/bin/ls".into()], ..new.clone() }, "commandAgent"),
            (Plan { agent: AgentKind::Gemini, ..new.clone() }, "unsupportedAgent"),
            (Plan { work_dirs: "/no/such".into(), ..new.clone() }, "invalidFolder"),
            (Plan { schedules: vec![Wish { cron: "* * * * *".into(), ..wish(None, "a") }], ..new.clone() }, "tooOften"),
            (Plan { schedules: vec![wish(Some(1), "a")], ..new.clone() }, "noSchedule"),
            (Plan { schedules: vec![wish(Some(1), "a"), wish(Some(1), "b")], ..new.clone() }, "sameSchedule"),
            (Plan { reason: "a\n \n\u{3000}\nb".into(), ..new.clone() }, "invalidText"),
            (Plan { commands: vec!["/usr/bin/python3 memory".into()], ..new.clone() }, "invalidCommand"),
            (Plan { role: "a".repeat(8_001), ..new.clone() }, "proposalTooLong"),
            (Plan { bot: "gone".into(), commands: vec!["/bin/ls".into()], ..Default::default() }, "deleted"),
            (Plan { bot: "gone".into(), ..Default::default() }, "emptyProposal"),
        ] {
            assert_eq!(propose(&bots, &plan).unwrap_err(), why);
        }
        // What is not looked at, however it is named
        let (scripts, logs) = (dir.path().canonicalize().unwrap().join("scripts"), dir.path().canonicalize().unwrap().join("logs"));
        for folder in [&scripts, &logs] {
            std::fs::create_dir(folder).unwrap();
        }
        std::fs::write(scripts.join("a.sh"), "").unwrap();
        std::fs::write(logs.join("x.log"), "").unwrap();
        std::fs::write(logs.join("b.sh"), "").unwrap();
        std::os::unix::fs::symlink(logs.join("x.log"), scripts.join("link")).unwrap();
        for command in [format!("/usr/bin/env {}/a.sh {}/link", scripts.display(), scripts.display()), format!("/bin/sh {}/a.sh '{}/x.log'", scripts.display(), logs.display()), format!("/bin/sh {}/b.sh", logs.display()), format!("/bin/sh -x {}", logs.display())] {
            assert_eq!(propose(&bots, &Plan { commands: vec![command.clone()], ..new.clone() }).unwrap_err(), "proposalLog", "{command}");
        }
        for number in 0..10 {
            propose(&bots, &Plan { name: format!("a{number}"), ..Default::default() }).unwrap();
        }
        assert_eq!(propose(&bots, &new).unwrap_err(), "tooManyProposals");
    }
}
