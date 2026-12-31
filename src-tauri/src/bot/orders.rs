//! The commands a bot can give: `mde-bot item add …` and the like.

use std::collections::HashMap;
use std::path::Path;

use super::items::{self, NewQuestion, Status};
use super::{Bot, Bots, memory, notify, runs};

pub const HELP: &str = "使い方:
  mde-bot item add --title '題名' [--description '説明']
  mde-bot item list
  mde-bot item show <番号>
  mde-bot item comment <番号> --text '書き込み'
  mde-bot item set <番号> --status planned|working|done|canceled [--note '一言']
  mde-bot item set <番号> --status waiting --note '何を待つか'
  mde-bot item set <番号> --status needs-you --ask '質問' [--option '選択肢']… [--recommended 1]
  mde-bot memory forget --fact '消したい行の言葉'
  mde-bot schedule add --title '題名' --prompt '頼む内容' --cron '0 9 * * 1-5'
  mde-bot schedule list
  mde-bot schedule remove <番号>
  mde-bot run show <番号>
予定は止まった状態で入り、持ち主が有効にすると動きます。予定の実行でできるのは、読むことと、持ち主が画面で登録したコマンドを動かすことだけです。";

struct Order<'a> {
    words: Vec<&'a str>,
    flags: HashMap<&'a str, Vec<&'a str>>,
}

impl<'a> Order<'a> {
    fn parse(args: &'a [String], known: &[&str]) -> Result<Self, String> {
        let (mut words, mut flags) = (Vec::new(), HashMap::<&str, Vec<&str>>::new());
        let mut args = args.iter().map(String::as_str);
        while let Some(arg) = args.next() {
            let Some(flag) = arg.strip_prefix("--") else {
                words.push(arg);
                continue;
            };
            if !known.contains(&flag) {
                return Err(format!("--{flag} は使えません。`mde-bot help` で使い方を見られます。"));
            }
            flags.entry(flag).or_default().push(args.next().ok_or(format!("--{flag} の値がありません。"))?);
        }
        Ok(Self { words, flags })
    }

    fn flag(&self, name: &str) -> &'a str {
        self.flags.get(name).and_then(|values| values.last()).copied().unwrap_or_default()
    }

    fn number(&self) -> Result<i64, String> {
        self.words.first().and_then(|word| word.trim_start_matches('#').parse().ok()).ok_or("番号を書いてください。".into())
    }
}

/// Why a schedule was refused, for the bot. The page has words of its own.
fn why(code: String) -> String {
    match code.as_str() {
        "invalidTitle" => "--title は 100 文字までで書いてください。",
        "invalidPrompt" => "--prompt は 8000 文字までで書いてください。",
        "invalidCron" => "--cron は「分 時 日 月 曜日」の形で書いてください。例: 0 9 * * 1-5",
        "tooOften" => "予定の間隔は 10 分以上あけてください。",
        "tooMany" => "予定が多すぎます。",
        "deleted" => "その番号の予定はありません。",
        _ => return code,
    }
    .into()
}

pub fn perform(bots: &Bots, bot: &Bot, home: &Path, args: &[String]) -> Result<String, String> {
    let words: Vec<&str> = args.iter().take(2).map(String::as_str).collect();
    let store = &bots.store;
    let rest = args.get(2..).unwrap_or_default();
    let known: &[&str] = match words.as_slice() {
        ["item", "add"] => &["title", "description"],
        ["item", "comment"] => &["text"],
        ["item", "set"] => &["status", "note", "ask", "option", "recommended"],
        ["memory", "forget"] => &["fact"],
        ["schedule", "add"] => &["title", "prompt", "cron"],
        _ => &[],
    };
    let order = Order::parse(rest, known)?;
    match words.as_slice() {
        ["item", "add"] => {
            let number = items::add(store, bot, order.flag("title"), order.flag("description"), "bot")?;
            Ok(format!("項目 #{number} を作りました。"))
        }
        ["item", "list"] => items::overview(store, &bot.id).map(|text| if text.is_empty() { "終わっていない項目はありません。".into() } else { text }).map_err(|e| e.to_string()),
        ["item", "show"] => items::show(store, &bot.id, order.number()?),
        ["item", "comment"] => items::comment(store, bot, order.number()?, order.flag("text")).map(|()| "書き込みました。".into()),
        ["item", "set"] => {
            let number = order.number()?;
            let status = Status::from_name(order.flag("status")).ok_or("--status は planned, working, waiting, needs-you, done, canceled のどれかです。")?;
            let recommended = match order.flag("recommended") {
                "" => None,
                text => Some(text.parse().map_err(|_| "--recommended は番号で書いてください。")?),
            };
            let options = order.flags.get("option").into_iter().flatten().map(|option| option.trim().to_string()).collect();
            let ask = NewQuestion { text: order.flag("ask").into(), options, recommended };
            items::set(store, bot, number, status, order.flag("note"), ask)?;
            if status == Status::NeedsYou {
                notify(&bot.name, &format!("確認したいことがあります: {}", crate::agent::shorten(order.flag("ask"))));
                return Ok(format!("項目 #{number} の質問を持ち主に伝えました。答えは会話に届きます。待たずに返答を終えてください。"));
            }
            Ok(format!("項目 #{number} を {} にしました。", status.name()))
        }
        ["memory", "forget"] => memory::forget(store, bot, home, order.flag("fact")).map(|line| format!("消しました: {line}")),
        ["schedule", "add"] => {
            let id = runs::save(store, bot, None, order.flag("title"), order.flag("prompt"), order.flag("cron"), false, true).map_err(why)?;
            Ok(format!("予定 {id} を、止まった状態で入れました。持ち主がボットの画面で有効にすると動きます。"))
        }
        ["schedule", "list"] => runs::overview(store, &bot.id).map(|text| if text.is_empty() { "予定はありません。".into() } else { text }).map_err(|e| e.to_string()),
        ["schedule", "remove"] => {
            let id = order.number()?;
            // The user decided about the others
            let own = runs::schedules(store, &bot.id).map_err(|e| e.to_string())?.into_iter().any(|one| one.id == id && one.by_bot && !one.enabled);
            if !own {
                return Err("消せるのは、自分が入れて、まだ有効になっていない予定だけです。ほかは持ち主に頼んでください。".into());
            }
            runs::remove(store, &bot.id, id).map(|()| "消しました。".into()).map_err(why)
        }
        ["run", "show"] => runs::show(store, &bot.id, order.number()?),
        [] | ["help" | "--help" | "-h", ..] => Ok(HELP.into()),
        _ => Err(format!("分からない命令です。\n{HELP}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bot::store::Store;

    #[test]
    fn a_bot_keeps_its_work_in_order() {
        let dir = tempfile::tempdir().unwrap();
        let bots = Bots { root: dir.path().into(), store: Store::open(Path::new(":memory:")).unwrap() };
        let bot = Bot { id: "a".into(), ..Default::default() };
        bots.store.add(&bot).unwrap();
        let run = |args: &[&str]| perform(&bots, &bot, dir.path(), &args.iter().map(|arg| arg.to_string()).collect::<Vec<_>>());
        assert!(run(&["item", "add", "--title", "週報"]).unwrap().contains("#1"));
        assert!(run(&["item", "set", "#1", "--status", "needs-you", "--ask", "宛先は", "--option", "部内", "--option", "全社", "--recommended", "1"]).is_ok());
        assert!(run(&["item", "list"]).unwrap().contains("#1 [needs-you] 週報 — 宛先は"));
        assert!(run(&["item", "set", "1", "--status", "nonsense"]).is_err());
        assert!(run(&["item", "set", "1", "--status", "needs-you", "--ask", "x", "--recommended", "1"]).is_err());
        assert!(run(&["item", "add", "--titel", "x"]).unwrap_err().contains("--titel"));
        assert!(run(&["item", "add", "--title"]).is_err());
        assert!(run(&["schedule", "add", "--title", "朝", "--prompt", "x", "--cron", "0 9 * * *"]).unwrap().contains("止まった状態"));
        assert!(!runs::schedules(&bots.store, "a").unwrap()[0].enabled);
        // Once the user wants it, only the user removes it
        runs::enable(&bots.store, &bot, 1, true).unwrap();
        assert!(run(&["schedule", "remove", "1"]).is_err());
        assert!(run(&["rm", "-rf"]).unwrap_err().contains("使い方"));
        assert_eq!(run(&["help"]).unwrap(), HELP);
    }
}
