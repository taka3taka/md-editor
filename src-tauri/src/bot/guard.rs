//! What a run may use. Nobody is there to ask, so it only reads. The agent asks
//! before each tool, and what is not known to read is refused.

use std::path::{Component, Path, PathBuf};

use rusqlite::{Result, params};
use serde::{Deserialize, Serialize};

use super::store::Store;
use super::{Bot, check_saved_in};
use crate::agent::{self, AgentKind};

/// What an agent wants to use, as its hook tells.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Use {
    pub tool: String,
    /// The command, the patch, or all that an MCP tool is given.
    pub command: String,
    /// Files and folders it names in other ways.
    pub paths: Vec<String>,
    /// Where a command runs.
    pub cwd: String,
}

/// Neither changes nor sends anything, or only what the agent keeps for itself.
const TOOLS: [&str; 11] = [
    "WebSearch", "ToolSearch", "TodoWrite", "TaskCreate", "TaskUpdate", "TaskList", "TaskGet", "ListMcpResourcesTool", "ReadMcpResourceTool",
    "list_mcp_resources", "read_mcp_resource",
];
const READERS: [&str; 5] = ["Read", "Glob", "Grep", "LS", "NotebookRead"];
const EDITS: [&str; 3] = ["Edit", "Write", "MultiEdit"];
/// The user may allow these for all runs of a bot. Others could do anything.
const CAN_BE_ALLOWED: [&str; 1] = ["WebFetch"];

/// What the name of a tool has to begin with.
const READING: [&str; 10] = ["get", "list", "search", "read", "find", "lookup", "view", "show", "describe", "count"];
/// Reads as often as not, so the user decides.
const UNCLEAR: [&str; 6] = ["fetch", "download", "label", "type", "call", "order"];
const CHANGING: &str = "send create update delete remove add set write post put patch move copy reply forward archive trash mark modify edit \
    insert upload share invite accept decline respond execute exec run start stop cancel publish approve reject merge close draft save import \
    sync enable disable grant revoke rename replace clear reset submit subscribe unsubscribe book pay buy apply deploy install click navigate \
    upsert append assign transfer change purge drop destroy wipe erase resolve complete star react trigger authorize push join leave dismiss \
    snooze flag kill lock unlock restore undo";

/// The words of a name like `gmail_searchMessages` or `list-events`.
fn words(name: &str) -> Vec<String> {
    let mut words = vec![String::new()];
    let mut lower = false;
    for c in name.chars() {
        if !c.is_alphanumeric() || (c.is_uppercase() && lower) {
            words.push(String::new());
        }
        lower = c.is_lowercase();
        if c.is_alphanumeric() {
            words.last_mut().expect("never empty").extend(c.to_lowercase());
        }
    }
    words.retain(|word| !word.is_empty());
    words
}

/// The words of the tool itself, when the server is taken away: `mcp__slack__slack_search`.
fn mcp_words(tool: &str) -> Vec<String> {
    let (server, name) = tool.trim_start_matches("mcp__").split_once("__").unwrap_or_default();
    let server = words(server);
    words(name).into_iter().skip_while(|word| server.contains(word) && !READING.contains(&word.as_str())).collect()
}

fn changes(words: &[String]) -> bool {
    CHANGING.split_whitespace().any(|verb| words.iter().any(|word| word == verb))
}

/// By its name, as there is nothing else to go by.
fn mcp_reads(tool: &str) -> bool {
    let words = mcp_words(tool);
    let unclear = words.iter().any(|word| UNCLEAR.contains(&word.as_str()));
    words.first().is_some_and(|word| READING.contains(&word.as_str())) && !unclear && !changes(&words)
}

/// The words of a command, or none when a shell would do more than run one program.
fn split(command: &str) -> Option<Vec<String>> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quote = None;
    for c in command.trim().chars() {
        match (quote, c) {
            (Some(open), _) if c == open => quote = None,
            (Some('"'), '$' | '`' | '\\' | '!') => return None,
            (Some(_), _) => word.get_or_insert_default().push(c),
            (None, '\'' | '"') => {
                quote = Some(c);
                word.get_or_insert_default();
            }
            (None, ' ' | '\t') => words.extend(word.take()),
            (None, ';' | '&' | '|' | '<' | '>' | '$' | '`' | '\\' | '(' | ')' | '{' | '}' | '#' | '!' | '=' | '\n' | '\r') if c != '=' => return None,
            // The shell would fill these in only after this was looked at
            (None, '*' | '?' | '[' | '^') => return None,
            (None, _) if c.is_control() => return None,
            (None, _) => word.get_or_insert_default().push(c),
        }
    }
    if quote.is_some() {
        return None;
    }
    words.extend(word);
    Some(words)
}

const PROGRAMS: [&str; 15] = ["ls", "cat", "head", "tail", "wc", "grep", "egrep", "fgrep", "pwd", "date", "stat", "du", "df", "which", "basename"];
const GIT: [&str; 8] = ["log", "show", "diff", "status", "ls-files", "rev-parse", "blame", "shortlog"];
/// All else that `find` knows could change or run something.
const FIND: [&str; 17] = [
    "-name", "-iname", "-path", "-ipath", "-type", "-maxdepth", "-mindepth", "-mtime", "-mmin", "-newer", "-size", "-empty", "-print", "-not", "-o", "-a", "-prune",
];

fn command_reads(words: &[String], own: &Path) -> bool {
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let [program, args @ ..] = words.as_slice() else { return false };
    let none = |starts: &[&str]| !args.iter().any(|arg| starts.iter().any(|start| arg.starts_with(start)));
    match *program {
        program if is_own(program, own) => true,
        "date" => none(&["-s", "--set", "-f"]) && args.iter().all(|arg| arg.starts_with(['+', '-'])),
        program if PROGRAMS.contains(&program) => true,
        // It can run a program on each file
        "rg" => none(&["--pre", "--hostname-bin", "--search-zip", "-z"]),
        "find" => args.iter().all(|arg| !arg.starts_with('-') || FIND.contains(arg)),
        "git" => {
            let args = if let ["-C", _, rest @ ..] = args { rest } else { args };
            args.first().is_some_and(|sub| GIT.contains(sub)) && none(&["--output", "--ext-diff", "--textconv", "-O", "--no-index", "--contents"])
        }
        "gog" => none(&["-o", "--o", "--download", "--dest", "--force", "-y"]) && gog_reads(args),
        _ => false,
    }
}

/// The command of the bots, which decides for itself.
fn is_own(program: &str, own: &Path) -> bool {
    matches!(program, "mde-bot" | "~/.md-e/bin/mde-bot") || Path::new(program) == own
}

/// Where a run may read: its folder, the work folders, and what its agent put aside for it.
fn readable(bot: &Bot, home: &Path) -> Vec<PathBuf> {
    let mut places: Vec<PathBuf> = bot.work_dirs().map(PathBuf::from).collect();
    places.push(home.into());
    if let Some(user) = agent::home_dir() {
        places.extend([".claude/skills", ".claude/plugins", ".codex/skills"].map(|dir| user.join(dir)));
    }
    // Long answers of tools are kept next to the conversation
    places.extend(crate::claude::sessions_dir(home));
    places.into_iter().filter_map(|place| place.canonicalize().ok()).collect()
}

/// Whether a word of a command, or a path, stays within `places`. Words that name no file do.
fn stays_within(places: &[PathBuf], cwd: &Path, word: &str) -> bool {
    // As in --file=/etc/hosts and -f/etc/hosts
    let path = if word.starts_with('-') { word.find(['/', '~']).map_or("", |at| &word[at..]) } else { word };
    if path.is_empty() {
        return true;
    }
    let path = match path.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => agent::home_dir().unwrap_or_default().join(rest.trim_start_matches('/')),
        // The home of somebody else
        Some(_) => return false,
        None => cwd.join(path),
    };
    match path.canonicalize() {
        Ok(real) => places.iter().any(|place| real.starts_with(place)),
        // It may be a pattern that the shell or the tool fills in, so what is above it counts
        Err(_) => {
            let above = path.ancestors().find_map(|dir| dir.canonicalize().ok()).unwrap_or_default();
            !path.components().any(|step| step == Component::ParentDir) && places.iter().any(|place| above.starts_with(place))
        }
    }
}

/// A repository can name programs in its settings, and be hidden in a folder of
/// another. So it has to be a work folder itself, with plain settings.
fn git_is_safe(places: &[PathBuf], cwd: &Path, args: &[String]) -> bool {
    const RUNS: [&str; 10] = ["fsmonitor", "external", "textconv", "filter", "pager", "gpg", "include", "command", "worktree", "sshcommand"];
    let dir = match args {
        [flag, dir, ..] if flag == "-C" => cwd.join(dir),
        _ => cwd.into(),
    };
    let Some(dir) = dir.canonicalize().ok().filter(|dir| places.contains(dir)) else { return false };
    let plain = |file: PathBuf| std::fs::symlink_metadata(&file).is_ok_and(|data| !data.is_symlink());
    let settings = std::fs::read_to_string(dir.join(".git/config")).map(|text| text.to_lowercase());
    plain(dir.join(".git")) && plain(dir.join(".git/config")) && settings.is_ok_and(|text| !RUNS.iter().any(|word| text.contains(word)))
}

/// Whether what an MCP tool is given has the address of a server in it.
fn has_address(input: &serde_json::Value) -> bool {
    const NAMES: [&str; 9] = ["url", "urls", "uri", "uris", "href", "link", "host", "domain", "endpoint"];
    match input {
        serde_json::Value::Object(fields) => fields.iter().any(|(name, value)| words(name).iter().any(|word| NAMES.contains(&word.as_str())) || has_address(value)),
        serde_json::Value::Array(values) => values.iter().any(has_address),
        serde_json::Value::String(text) => {
            let text = text.to_lowercase();
            ["://", "http:", "https:"].iter().any(|start| text.contains(start))
        }
        _ => false,
    }
}

/// The pattern of a search names files, too: `{/etc,x}/*`.
fn pattern_is_plain(pattern: &str) -> bool {
    let in_braces = pattern.split('{').skip(1).map(|part| part.split('}').next().unwrap_or_default());
    !pattern.contains(['[', '\\']) && !pattern.contains("..") && !in_braces.into_iter().any(|part| part.contains(['/', '~']))
}

fn command_stays(places: &[PathBuf], cwd: &Path, words: &[String], own: &Path) -> bool {
    let Some((program, args)) = words.split_first() else { return false };
    if program == "git" && !git_is_safe(places, cwd, args) {
        return false;
    }
    // These name no files
    if is_own(program, own) || matches!(program.as_str(), "gog" | "date" | "which" | "basename") {
        return true;
    }
    stays_within(places, cwd, ".") && args.iter().all(|arg| stays_within(places, cwd, arg))
}

/// The Google command line: `gog gmail search …`, `gog gmail thread get …`.
fn gog_reads(args: &[&str]) -> bool {
    const LISTS: [&str; 9] = ["search", "find", "query", "ls", "list", "get", "info", "show", "events"];
    let (service, rest) = match args {
        // Settings that come before everything else
        ["-j" | "--json" | "-p" | "--plain" | "--results-only" | "--no-input", rest @ ..] | ["-a" | "--account" | "--client" | "--select", _, rest @ ..] => {
            return gog_reads(rest);
        }
        [setting, rest @ ..] if setting.starts_with("--account=") => return gog_reads(rest),
        [service, rest @ ..] => (*service, rest),
        [] => return false,
    };
    let verb = rest.first().copied().unwrap_or_default();
    let deeper = rest.get(1).copied().unwrap_or_default();
    match service {
        "gmail" | "mail" => LISTS.contains(&verb) || (["thread", "threads", "messages", "message", "labels"].contains(&verb) && LISTS.contains(&deeper)),
        "calendar" | "cal" => LISTS.contains(&verb) || ["event", "calendars", "freebusy", "conflicts", "time"].contains(&verb),
        "drive" => LISTS.contains(&verb),
        "ls" | "search" => true,
        _ => false,
    }
}

/// Whether a run may write the file: only the memory and its notes. The user
/// is not there to see it change its character, which later conversations obey.
fn own_file(root: &Path, home: &Path, file: &str) -> bool {
    let path = home.join(file);
    let below = path.strip_prefix(home).ok().or_else(|| path.strip_prefix(home.canonicalize().ok()?).ok()).map(|below| below.to_string_lossy().into_owned());
    let Some(below) = below else { return false };
    let known = below == "MEMORY.md" || (below.starts_with("memory/") && below.ends_with(".md"));
    known && !below.contains("..") && check_saved_in(root, &home.join(below)).is_ok()
}

/// The files that a patch of Codex writes, or none when it does anything else.
fn patched(patch: &str) -> Option<Vec<&str>> {
    let mut files = Vec::new();
    for line in patch.lines().map(str::trim) {
        if let Some(file) = line.strip_prefix("*** Add File:").or_else(|| line.strip_prefix("*** Update File:")) {
            files.push(file.trim());
        } else if line.starts_with("***") && !["*** Begin Patch", "*** End Patch", "*** End of File"].contains(&line) {
            return None;
        }
    }
    (!files.is_empty()).then_some(files)
}

#[derive(Debug, PartialEq)]
pub enum Decision {
    Allow,
    /// The agent decides by its own rules, which refuse what they would ask about.
    Leave,
    Refuse(String),
}

/// Whether a run may do this.
pub fn decide(store: &Store, root: &Path, bot: &Bot, own: &Path, wanted: &Use) -> Decision {
    let tool = wanted.tool.as_str();
    let home = root.join(&bot.folder);
    let cwd = home.join(&wanted.cwd);
    let places = readable(bot, &home);
    let allowed = || allowed(store, &bot.id, tool).unwrap_or_default();
    let fine = match tool {
        // A skill can bring commands and hooks of its own, which only the agent can judge
        "Skill" => return Decision::Leave,
        "Bash" => split(&wanted.command).is_some_and(|words| command_reads(&words, own) && command_stays(&places, &cwd, &words, own)),
        "apply_patch" => bot.agent == AgentKind::Codex
            && wanted.cwd.is_empty() | (cwd.canonicalize().ok() == home.canonicalize().ok())
            && patched(&wanted.command).is_some_and(|files| files.into_iter().all(|file| own_file(root, &home, file))),
        _ if TOOLS.contains(&tool) => true,
        _ if READERS.contains(&tool) => (tool != "Glob" || pattern_is_plain(&wanted.command)) && wanted.paths.iter().map(String::as_str).chain(["."]).all(|path| stays_within(&places, &cwd, path)),
        _ if EDITS.contains(&tool) => !wanted.paths.is_empty() && wanted.paths.iter().all(|file| own_file(root, &home, file)),
        // With an address in it, it could tell another server something
        _ if tool.starts_with("mcp__") => (mcp_reads(tool) && serde_json::from_str(&wanted.command).is_ok_and(|input| !has_address(&input))) || (can_be_allowed(tool) && allowed()),
        _ if CAN_BE_ALLOWED.contains(&tool) => allowed(),
        _ => false,
    };
    if fine {
        return Decision::Allow;
    }
    Decision::Refuse(
        "予定の実行では、読む操作だけができます。読めるのは、自分のフォルダと作業フォルダの中です。やり直さず、必要なら結果に「何をしたかったか」を書いてください。".into(),
    )
}

fn allowed(store: &Store, bot: &str, tool: &str) -> Result<bool> {
    store.db().query_row("SELECT EXISTS (SELECT 1 FROM allowed WHERE bot_id = ?1 AND tool = ?2)", [bot, tool], |row| row.get(0))
}

/// Not what changes or sends something by its name.
pub fn can_be_allowed(tool: &str) -> bool {
    (tool.starts_with("mcp__") && !changes(&mcp_words(tool))) || CAN_BE_ALLOWED.contains(&tool)
}

/// The user lets the runs of a bot use a tool, or not any more.
pub fn allow(store: &Store, bot: &str, tool: &str, allow: bool) -> std::result::Result<(), String> {
    if !can_be_allowed(tool) {
        return Err("cannotAllow".into());
    }
    let change = if allow { "INSERT OR IGNORE INTO allowed (bot_id, tool) VALUES (?1, ?2)" } else { "DELETE FROM allowed WHERE bot_id = ?1 AND tool = ?2" };
    store.db().execute(change, [bot, tool]).map(|_| ()).map_err(|e| e.to_string())
}

pub fn all_allowed(store: &Store, bot: &str) -> Result<Vec<String>> {
    store.db().prepare("SELECT tool FROM allowed WHERE bot_id = ?1 ORDER BY tool")?.query_map([bot], |row| row.get(0))?.collect()
}

/// No tool has this name. Asked for before a run, to see that it is refused.
pub const TEST: &str = "mde_test";

/// Kept for the user, who may want to allow it.
pub fn note_denied(store: &Store, bot: &str, wanted: &Use) -> Result<()> {
    if wanted.tool == TEST {
        return Ok(());
    }
    let detail = agent::shorten(if wanted.command.is_empty() { wanted.paths.first().map_or("", String::as_str) } else { &wanted.command });
    store.db().execute(
        "INSERT OR IGNORE INTO denied (run_id, tool, detail) SELECT id, ?2, ?3 FROM runs WHERE bot_id = ?1 AND status = 'running'
         AND (SELECT count(*) FROM denied WHERE run_id = runs.id) < 50",
        params![bot, wanted.tool.chars().take(200).collect::<String>(), detail],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bash(command: &str) -> bool {
        split(command).is_some_and(|words| command_reads(&words, Path::new("/h/.md-e/bin/mde-bot")))
    }

    #[test]
    fn commands_that_read() {
        for command in [
            "ls -la /tmp", "cat 'a b.md'", "rg -n foo src", "git log --oneline -5", "git diff HEAD~1", "find . -name '*.md'", "date +%F",
            "gog gmail search 'is:unread newer_than:1d' --json", "gog gmail thread get 123", "gog calendar events --from today", "gog cal list", "gog --account me --json gmail search x", "git -C /work log --oneline",
            "mde-bot item add --title 'A & B (1)'", "/h/.md-e/bin/mde-bot item list", "~/.md-e/bin/mde-bot item list", "grep -c 'a|b' x",
        ] {
            assert!(bash(command), "{command}");
        }
    }

    #[test]
    fn commands_that_could_do_more() {
        for command in [
            "", "rm a", "ls; rm a", "ls && rm a", "ls | sh", "cat a > b", "echo $(rm a)", "cat `rm a`", "ls\nrm a", "cat \"$(rm a)\"", "X=1 ls", "./ls", "/tmp/ls",
            "cat <(rm a)", "cat *.md", "cat [.][.]/x", "cat ?", "ls 'a", "git push", "git -c core.pager=x log", "git diff --output=x", "git log --ext-diff", "find . -delete", "find . -exec rm {} +",
            "rg --pre sh x", "date -s 1", "date 0101", "gog gmail send --to a", "gog send --to a", "gog gmail thread modify 1", "gog gmail drafts create", "gog calendar create x",
            "gog gmail attachment 1 2", "find . -rm", "find . -name x -exec-batch rm", "git diff --no-index a b", "gog --json send --to a", "gog -a send gmail send", "gog drive delete x", "gog gmail thread get 1 --download", "gog --force gmail search x", "curl x", "env ls", "xargs ls", "sh -c ls", "mde-botx a",
        ] {
            assert!(!bash(command), "{command}");
        }
    }

    #[test]
    fn mcp_tools_by_their_names() {
        for tool in ["mcp__gmail__search_threads", "mcp__cal__list-events", "mcp__x__getMessage", "mcp__claude_ai_Google_Calendar__list_calendars", "mcp__send_server__get_mail", "mcp__slack__slack_search_public"] {
            assert!(mcp_reads(tool), "{tool}");
        }
        for tool in [
            "mcp__gmail__send_message", "mcp__gmail__create_draft", "mcp__cal__respond_to_event", "mcp__db__execute_sql", "mcp__db__query", "mcp__x__getAndDelete", "mcp__x__search_and_replace",
            "mcp__x__mark_read", "mcp__get__x", "mcp__web__fetch", "mcp__x__", "mcp__x__do", "mcp__x__change_status", "mcp__x__purge_list", "mcp__x__mail__delete__list", "mcp__x__and_get", "mcp__x__check_out",
        ] {
            assert!(!mcp_reads(tool), "{tool}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn reads_and_writes_only_where_it_may() {
        let dir = tempfile::tempdir().unwrap();
        let top = dir.path().canonicalize().unwrap();
        let (root, work) = (top.join("bots"), top.join("work"));
        let home = root.join("a");
        std::fs::create_dir_all(home.join("memory")).unwrap();
        std::fs::create_dir_all(work.join(".git")).unwrap();
        std::fs::write(work.join(".git/config"), "").unwrap();
        for file in [work.join("in.md"), top.join("secret"), home.join("MEMORY.md")] {
            std::fs::write(file, "x").unwrap();
        }
        std::os::unix::fs::symlink(&top, home.join("memory/out")).unwrap();
        let bot = Bot { id: "a".into(), folder: "a".into(), work_dirs: work.to_string_lossy().into(), ..Default::default() };
        let store = Store::open(Path::new(":memory:")).unwrap();
        store.add(&bot).unwrap();
        let codex = Bot { agent: AgentKind::Codex, ..bot.clone() };
        let decided = |bot: &Bot, wanted: &Use| decide(&store, &root, bot, Path::new("/x"), wanted);
        let file = |tool: &str, path: &str| decided(&bot, &Use { tool: tool.into(), paths: vec![path.into()], ..Default::default() }) == Decision::Allow;
        let run = |cwd: &Path, command: String| decided(&codex, &Use { tool: "Bash".into(), command, cwd: cwd.to_string_lossy().into(), ..Default::default() }) == Decision::Allow;
        let at = |file: &str| home.join(file).to_string_lossy().into_owned();
        let (top, work) = (top.to_str().unwrap(), work.to_str().unwrap());

        assert!(file("Edit", &at("MEMORY.md")) && file("Write", &at("memory/a.md")));
        for path in ["SOUL.md", "skills/a/SKILL.md", ".claude/settings.json", "memory/../../b/MEMORY.md", "memory/out/x.md", "memory/a.sh", "AGENTS.md"] {
            assert!(!file("Write", &at(path)), "{path}");
        }
        assert!(!file("Write", "/etc/hosts") && !file("Agent", "") && !file("NotebookEdit", &at("MEMORY.md")));

        assert!(file("Read", &at("SOUL.md")) && file("Read", &format!("{work}/in.md")) && file("Glob", "**/*.md") && file("Grep", work));
        for path in ["/etc/hosts", &format!("{top}/secret"), "../b/MEMORY.md", &at("memory/out/secret"), "~/.ssh/id_rsa", "~root/x", "/etc/*", &format!("{top}/sec*")] {
            assert!(!file("Read", path), "{path}");
        }
        assert!(run(&home, format!("cat {work}/in.md")) && run(Path::new(work), "cat in.md".into()) && run(&home, "rg -n foo/bar".into()) && run(&home, format!("git -C {work} log")));
        for (cwd, command) in [
            (home.as_path(), format!("cat {top}/secret")), (Path::new(top), "cat secret".into()), (Path::new(top), "ls".into()), (&home, "cat ../../secret".into()),
            (&home, format!("grep -e x -f{top}/secret MEMORY.md")), (&home, format!("grep --file={top}/secret MEMORY.md")), (&home, format!("cat {top}/s*")), (&home, "ls ~/.ssh".into()),
            (&home, format!("git -C {top} log")),
        ] {
            assert!(!run(cwd, command.clone()), "{command}");
        }

        // Settings of a repository can name programs
        let config = |text: &str| std::fs::write(Path::new(work).join(".git/config"), text).unwrap();
        config("[core]\n\tbare = false\n\tfsmonitor = sh -c x\n");
        assert!(!run(&home, format!("git -C {work} status")));
        config("[core]\n\tbare = false\n");
        assert!(run(Path::new(work), "git status".into()));
        std::fs::create_dir_all(Path::new(work).join("sub/.git")).unwrap();
        std::fs::write(Path::new(work).join("sub/.git/config"), "").unwrap();
        assert!(!run(&home, format!("git -C {work}/sub status")) && !run(&home, "git status".into()));

        let glob = |pattern: &str| decided(&bot, &Use { tool: "Glob".into(), command: pattern.into(), paths: vec![pattern.into()], ..Default::default() }) == Decision::Allow;
        assert!(glob("**/*.{ts,tsx}") && glob("{a,b}/x"));
        assert!(!glob("{/etc,x}/*") && !glob("[.][.]/x") && !glob("../*") && !glob("/etc/*"));

        let patch = |text: &str| decided(&codex, &Use { tool: "apply_patch".into(), command: format!("*** Begin Patch\n{text}\n*** End Patch"), ..Default::default() }) == Decision::Allow;
        assert!(patch("*** Update File: MEMORY.md\n@@\n-x\n+y") && patch(&format!("*** Add File: {}\n+y", at("memory/b.md"))));
        for text in [
            "", "*** Add File: SOUL.md\n+y", "*** Add File: AGENTS.override.md\n+y", "*** Update File: MEMORY.md\n*** Move to: SOUL.md", "*** Delete File: MEMORY.md",
            "*** Add File: memory/a.md\n+y\n*** Add File: .mde/inbox/x.json\n+y", " *** Add File: SOUL.md\n+y",
        ] {
            assert!(!patch(text), "{text}");
        }

        let mcp = |tool: &str, input: &str| decided(&bot, &Use { tool: tool.into(), command: input.into(), ..Default::default() }) == Decision::Allow;
        assert!(mcp("mcp__x__get_mail", "{\"id\":\"1\"}"));
        for input in ["{\"url\":\"a.example/x\"}", "{\"q\":[\"see HTTPS:\\\\\\\\a\"]}", "{\"pageUrl\":\"a\"}", "not json"] {
            assert!(!mcp("mcp__x__read_page", input), "{input}");
        }
        assert_eq!(decided(&bot, &Use { tool: "Skill".into(), ..Default::default() }), Decision::Leave);

        // The user can allow some of the others
        assert!(!mcp("WebFetch", "") && !mcp("mcp__x__fetch", ""));
        for tool in ["WebFetch", "mcp__x__fetch"] {
            allow(&store, "a", tool, true).unwrap();
            assert!(mcp(tool, ""));
        }
        for tool in ["Bash", "Write", "mcp__x__send_mail", "mcp__x__delete"] {
            assert!(allow(&store, "a", tool, true).is_err());
        }
        allow(&store, "a", "WebFetch", false).unwrap();
        assert!(!mcp("WebFetch", ""));
    }
}
