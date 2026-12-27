//! Reads what was said and done in the saved conversations of the agents.
//!
//! Claude Code and Codex write a line of JSON for everything that happens; Codex
//! compresses the old ones. The Antigravity CLI has a database with a protobuf
//! message for each step, of which the layout is not published: what cannot be
//! read is left out. Nothing here writes to any of them.

use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::Serialize;
use serde_json::Value;

use crate::agent;

const MAX_SAID: usize = 200_000;
const MAX_DONE: usize = 20_000;
/// A page has this many messages, unless so much was done between them.
const PAGE_SAID: usize = 24;
const PAGE_ITEMS: usize = 400;
const CHUNK: u64 = 4 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    User,
    Assistant,
    Thinking,
    /// The agent used a tool.
    Tool,
    Result,
    /// Given to the agent by a program in the name of the user.
    Note,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Item {
    pub kind: Kind,
    /// Of the tool.
    pub name: Option<String>,
    pub text: String,
    /// The text was longer.
    pub cut: bool,
    pub time: Option<String>,
}

impl Item {
    fn new(kind: Kind, name: Option<&str>, text: &str) -> Option<Self> {
        let text = text.trim();
        if text.is_empty() && kind != Kind::Tool {
            return None;
        }
        Some(Self { kind, name: name.map(str::to_string), text: text.to_string(), cut: false, time: None })
    }

    /// Leaves as much of the text as can be shown.
    fn shorten(&mut self) {
        let max = if self.is_said() { MAX_SAID } else { MAX_DONE };
        if let Some((end, _)) = self.text.char_indices().nth(max) {
            self.text.truncate(end);
            self.cut = true;
        }
    }

    pub fn is_said(&self) -> bool {
        matches!(self.kind, Kind::User | Kind::Assistant)
    }
}

fn between<'a>(text: &'a str, tag: &str) -> Option<&'a str> {
    let (_, rest) = text.split_once(&format!("<{tag}>"))?;
    Some(rest.split_once(&format!("</{tag}>"))?.0.trim())
}

/// What stands in the name of the user, but may come from a program.
fn from_user(text: &str) -> Option<Item> {
    let start = text.trim_start();
    // Elsewhere the text only quotes one
    if let Some(command) = between(text, "command-name").filter(|_| start.starts_with("<command-")) {
        return Item::new(Kind::User, None, &format!("{command} {}", between(text, "command-args").unwrap_or_default()));
    }
    let is_tag = start.strip_prefix('<').is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_alphabetic())) && start.contains("</");
    let kind = if is_tag || start.starts_with("# AGENTS.md") { Kind::Note } else { Kind::User };
    Item::new(kind, None, text)
}

fn text_of(content: &Value) -> String {
    match content {
        Value::String(text) => text.clone(),
        Value::Array(parts) => parts.iter().filter_map(|part| part["text"].as_str()).collect::<Vec<_>>().join("\n"),
        _ => String::new(),
    }
}

/// A command as it was, other input as JSON.
fn tool(name: &Value, input: &Value) -> Option<Item> {
    let parsed = input.as_str().and_then(|text| serde_json::from_str::<Value>(text).ok()).filter(Value::is_object);
    let input = parsed.as_ref().unwrap_or(input);
    let command = [&input["command"], &input["cmd"]].into_iter().find_map(|command| match command {
        Value::Array(words) => Some(words.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" ")),
        other => other.as_str().map(str::to_string),
    });
    let text = command
        .or_else(|| input.as_str().map(str::to_string))
        .unwrap_or_else(|| if input.is_null() { String::new() } else { serde_json::to_string_pretty(input).unwrap_or_default() });
    Item::new(Kind::Tool, name.as_str(), &text)
}

fn claude_items(line: &Value) -> Vec<Item> {
    let attached = &line["attachment"];
    if attached["type"] == "queued_command" {
        // Typed while the agent was at work
        let text = text_of(&attached["prompt"]);
        let item = if attached["commandMode"] == "prompt" { from_user(&text) } else { Item::new(Kind::Note, None, &text) };
        return item.into_iter().collect();
    }
    let (content, is_user) = (&line["message"]["content"], line["type"] == "user");
    if !is_user && line["type"] != "assistant" {
        return Vec::new();
    }
    let said = |text: &str| match is_user {
        true if line["isMeta"] == true || line["isCompactSummary"] == true => Item::new(Kind::Note, None, text),
        true => from_user(text),
        false => Item::new(Kind::Assistant, None, text),
    };
    match content {
        Value::String(text) => said(text).into_iter().collect(),
        Value::Array(parts) => parts
            .iter()
            .filter_map(|part| match part["type"].as_str()? {
                "text" => said(part["text"].as_str()?),
                "thinking" => Item::new(Kind::Thinking, None, part["thinking"].as_str()?),
                "tool_use" => tool(&part["name"], &part["input"]),
                "tool_result" => Item::new(Kind::Result, None, &text_of(&part["content"])),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn codex_items(payload: &Value) -> Vec<Item> {
    let one = match payload["type"].as_str().unwrap_or_default() {
        "message" => match (payload["role"].as_str(), &payload["content"]) {
            (Some("assistant"), content) => Item::new(Kind::Assistant, None, &text_of(content)),
            // Each part has a source of its own
            (Some("user"), Value::Array(parts)) => return parts.iter().filter_map(|part| from_user(part["text"].as_str()?)).collect(),
            _ => None,
        },
        "reasoning" => Item::new(Kind::Thinking, None, &text_of(&payload["summary"])),
        "function_call" => tool(&payload["name"], &payload["arguments"]),
        "custom_tool_call" => tool(&payload["name"], &payload["input"]),
        "local_shell_call" => tool(&Value::from("shell"), &payload["action"]),
        "function_call_output" | "custom_tool_call_output" => Item::new(Kind::Result, None, &text_of(&payload["output"])),
        "agent_message" => Item::new(Kind::Note, payload["author"].as_str(), &text_of(&payload["content"])),
        _ => None,
    };
    one.into_iter().collect()
}

/// What a line of a transcript of Claude Code or Codex tells.
pub fn items(line: &Value) -> Vec<Item> {
    let mut items = if line["type"] == "response_item" { codex_items(&line["payload"]) } else { claude_items(line) };
    for item in &mut items {
        item.time = line["timestamp"].as_str().map(str::to_string);
    }
    items
}

/// Most of a transcript is about other things, and taking a line apart is slow.
fn may_tell(line: &[u8]) -> bool {
    let has = |text: &str| line.windows(text.len()).any(|part| part == text.as_bytes());
    // Where the type stands depends on the program, but it is near one of the ends
    let near = |text: &str| {
        let ends = [&line[..line.len().min(600)], &line[line.len().saturating_sub(1200)..]];
        ends.iter().any(|end| end.windows(text.len()).any(|part| part == text.as_bytes()))
    };
    near("\"response_item\"") || near("\"type\":\"user\"") || near("\"type\":\"assistant\"") || (line.len() < 1 << 20 && has("\"queued_command\""))
}

/// The parts with number `wanted` in a protobuf message, as far as it can be read.
fn parts(mut data: &[u8], wanted: Option<u64>) -> Option<Vec<(u64, &[u8])>> {
    fn varint(data: &mut &[u8]) -> Option<u64> {
        let mut number = 0;
        for shift in (0..64).step_by(7) {
            let (byte, rest) = data.split_first()?;
            *data = rest;
            number |= u64::from(byte & 127) << shift;
            if byte & 128 == 0 {
                return Some(number);
            }
        }
        None
    }
    let mut found = Vec::new();
    while !data.is_empty() {
        let key = varint(&mut data)?;
        let length = match key & 7 {
            0 => {
                varint(&mut data)?;
                continue;
            }
            1 => 8,
            5 => 4,
            2 => usize::try_from(varint(&mut data)?).ok()?,
            _ => return None,
        };
        let part = data.get(..length)?;
        data = &data[length..];
        if key >> 3 == 0 {
            return None;
        }
        if key & 7 == 2 && wanted.is_none_or(|wanted| wanted == key >> 3) {
            found.push((key >> 3, part));
        }
    }
    Some(found)
}

fn part(data: &[u8], number: u64) -> Option<&[u8]> {
    parts(data, Some(number))?.first().map(|(_, part)| *part)
}

fn text_part(data: &[u8], number: u64) -> Option<&str> {
    std::str::from_utf8(part(data, number)?).ok()
}

/// The longest text anywhere in a message.
fn longest(data: &[u8], depth: u8) -> &str {
    match parts(data, None).filter(|parts| depth < 8 && !parts.is_empty()) {
        Some(parts) => parts.into_iter().map(|(_, part)| longest(part, depth + 1)).max_by_key(|text| text.len()).unwrap_or_default(),
        None => std::str::from_utf8(data).unwrap_or_default(),
    }
}

const STEP_USER: i64 = 14;
const STEP_ASSISTANT: i64 = 15;

/// What a step of the Antigravity CLI tells.
fn step_items(kind: i64, payload: &[u8]) -> Vec<Item> {
    let mut items = Vec::new();
    if kind == STEP_USER {
        items.extend(part(payload, 19).and_then(|input| text_part(input, 2)).and_then(from_user));
    } else if kind == STEP_ASSISTANT {
        let Some(answer) = part(payload, 20) else { return items };
        items.extend(text_part(answer, 3).and_then(|text| Item::new(Kind::Thinking, None, text)));
        items.extend(text_part(answer, 1).and_then(|text| Item::new(Kind::Assistant, None, text)));
        for (_, call) in parts(answer, Some(7)).unwrap_or_default() {
            items.extend(tool(&text_part(call, 2).into(), &text_part(call, 3).into()));
        }
    } else if let Some(name) = part(payload, 5).and_then(|step| part(step, 4)).and_then(|call| text_part(call, 2)) {
        let results = parts(payload, None).unwrap_or_default();
        let text = results.into_iter().filter(|(number, _)| *number != 5).map(|(_, part)| longest(part, 0)).max_by_key(|text| text.len());
        items.extend(Item::new(Kind::Result, Some(name), text.unwrap_or_default()));
    }
    items
}

fn is_database(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext == "db")
}

fn steps(path: &Path, condition: &str, at: u64, mut visit: impl FnMut(u64, Vec<Item>) -> bool) -> Option<()> {
    let database = agent::open_database(path)?;
    let mut query = database.prepare(&format!("SELECT idx, step_type, step_payload FROM steps WHERE {condition}")).ok()?;
    let mut rows = query.query([i64::try_from(at).unwrap_or(i64::MAX)]).ok()?;
    while let Some(row) = rows.next().ok()? {
        let (at, kind, payload): (i64, i64, Option<Vec<u8>>) = (row.get(0).ok()?, row.get(1).ok()?, row.get(2).ok()?);
        if !visit(at.max(0) as u64, step_items(kind, &payload.unwrap_or_default())) {
            break;
        }
    }
    Some(())
}

fn compressed(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".zst");
    name.into()
}

fn open(path: &Path) -> Option<Box<dyn Read>> {
    if let Ok(file) = File::open(path) {
        return Some(Box::new(file));
    }
    Some(Box::new(zstd::Decoder::new(File::open(compressed(path)).ok()?).ok()?))
}

/// Goes through a conversation until `visit` returns false. Of a transcript, only
/// the lines that are `wanted`, which is asked with the line as it is in the file.
/// Every line has a place, with which `page` can begin there.
pub fn each(path: &Path, mut wanted: impl FnMut(&[u8]) -> bool, mut visit: impl FnMut(u64, Vec<Item>) -> bool) -> Option<()> {
    if is_database(path) {
        return steps(path, "idx >= ?1 ORDER BY idx", 0, |at, items| wanted(b"") && visit(at, items));
    }
    let mut reader = BufReader::with_capacity(1 << 20, open(path)?);
    let (mut line, mut at) = (Vec::new(), 0);
    loop {
        line.clear();
        let length = reader.read_until(b'\n', &mut line).ok()? as u64;
        if length == 0 {
            return Some(());
        }
        if wanted(&line) {
            let items = serde_json::from_slice(&line).map(|line| items(&line)).unwrap_or_default();
            if !items.is_empty() && !visit(at, items) {
                return Some(());
            }
        }
        at += length;
    }
}

/// What was said first.
pub fn first_said(path: &Path) -> Option<String> {
    let mut first = None;
    each(path, may_tell, |_, items| {
        first = items.into_iter().find(Item::is_said).map(|item| item.text);
        first.is_none()
    });
    first
}

#[derive(Debug, Serialize)]
pub struct Entry {
    /// The place in the conversation. Items of the same line share it.
    pub at: u64,
    #[serde(flatten)]
    pub item: Item,
}

/// A part of a conversation, in the order in which it was held.
#[derive(Debug, Serialize)]
pub struct Page {
    pub entries: Vec<Entry>,
    pub start: u64,
    pub end: u64,
    /// There is more before `start`, or after `end`.
    pub before: bool,
    pub after: bool,
}

/// Collects the lines of a page.
#[derive(Default)]
struct Lines(Vec<(u64, Vec<Item>)>);

impl Lines {
    /// Whether there is room for more.
    fn add(&mut self, at: u64, mut items: Vec<Item>) -> bool {
        items.iter_mut().for_each(Item::shorten);
        if !items.is_empty() {
            self.0.push((at, items));
        }
        let items = || self.0.iter().flat_map(|(_, items)| items);
        items().filter(|item| item.is_said()).count() < PAGE_SAID && items().count() < PAGE_ITEMS
    }

    fn entries(self) -> Vec<Entry> {
        self.0.into_iter().flat_map(|(at, items)| items.into_iter().map(move |item| Entry { at, item })).collect()
    }
}

/// The compressed transcript that was read last, in a file without a name.
static UNPACKED: Mutex<Option<(PathBuf, File)>> = Mutex::new(None);

fn with_file<T>(path: &Path, read: impl FnOnce(&mut File) -> Option<T>) -> Option<T> {
    if let Ok(mut file) = File::open(path) {
        return read(&mut file);
    }
    let mut unpacked = UNPACKED.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if unpacked.as_ref().is_none_or(|(known, _)| known != path) {
        *unpacked = None;
        let mut file = tempfile::tempfile().ok()?;
        zstd::stream::copy_decode(File::open(compressed(path)).ok()?, &mut file).ok()?;
        *unpacked = Some((path.to_path_buf(), file));
    }
    read(&mut unpacked.as_mut()?.1)
}

fn parse(line: &[u8]) -> Vec<Item> {
    if !may_tell(line) {
        return Vec::new();
    }
    serde_json::from_slice(line).map(|line| items(&line)).unwrap_or_default()
}

fn lines_before(file: &mut File, end: u64) -> std::io::Result<(Lines, u64)> {
    let mut lines = Lines::default();
    let (mut high, mut chunk) = (end, CHUNK);
    // The end of a line of which the beginning is further to the front
    let mut rest: Vec<u8> = Vec::new();
    while high > 0 {
        let low = high.saturating_sub(chunk);
        let mut bytes = vec![0; (high - low) as usize];
        file.seek(SeekFrom::Start(low))?;
        file.read_exact(&mut bytes)?;
        bytes.append(&mut rest);
        high = low;
        let first = if low == 0 { 0 } else { bytes.iter().position(|byte| *byte == b'\n').map_or(bytes.len(), |at| at + 1) };
        if first == bytes.len() && low > 0 {
            chunk *= 2;
            rest = bytes;
            continue;
        }
        let mut stop = bytes.len();
        while stop > first {
            let begin = bytes[first..stop - 1].iter().rposition(|byte| *byte == b'\n').map_or(first, |at| first + at + 1);
            let at = low + begin as u64;
            if !lines.add(at, parse(&bytes[begin..stop])) {
                lines.0.reverse();
                return Ok((lines, at));
            }
            stop = begin;
        }
        bytes.truncate(first);
        rest = bytes;
        chunk = CHUNK;
    }
    lines.0.reverse();
    Ok((lines, 0))
}

fn lines_after(file: &mut File, start: u64) -> std::io::Result<(Lines, u64)> {
    let mut lines = Lines::default();
    file.seek(SeekFrom::Start(start))?;
    let mut reader = BufReader::with_capacity(1 << 20, file);
    let (mut line, mut at) = (Vec::new(), start);
    loop {
        line.clear();
        let length = reader.read_until(b'\n', &mut line)? as u64;
        if length == 0 {
            return Ok((lines, at));
        }
        let has_room = lines.add(at, parse(&line));
        at += length;
        if !has_room {
            return Ok((lines, at));
        }
    }
}

/// The part that ends before a place, or begins at one. Without either, the last part.
pub fn page(path: &Path, before: Option<u64>, after: Option<u64>) -> Option<Page> {
    if is_database(path) {
        let mut lines = Lines::default();
        let mut has_more = false;
        let mut add = |at, items| {
            has_more = !lines.add(at, items);
            !has_more
        };
        match after {
            Some(after) => steps(path, "idx >= ?1 ORDER BY idx", after, &mut add)?,
            None => steps(path, "idx < ?1 ORDER BY idx DESC", before.unwrap_or(u64::MAX), &mut add)?,
        }
        if after.is_none() {
            lines.0.reverse();
        }
        let start = after.or(lines.0.first().map(|(at, _)| *at)).unwrap_or(0);
        let end = before.filter(|_| after.is_none()).or(lines.0.last().map(|(at, _)| at + 1)).unwrap_or(start);
        let (more_before, more_after) = if after.is_some() { (start > 0, has_more) } else { (has_more && start > 0, before.is_some()) };
        return Some(Page { entries: lines.entries(), start, end, before: more_before, after: more_after });
    }
    with_file(path, |file| {
        let length = file.metadata().ok()?.len();
        let (lines, start, end) = match after {
            Some(start) => lines_after(file, start.min(length)).ok().map(|(lines, end)| (lines, start, end))?,
            None => {
                let end = before.unwrap_or(length).min(length);
                lines_before(file, end).ok().map(|(lines, start)| (lines, start, end))?
            }
        };
        Some(Page { entries: lines.entries(), start, end, before: start > 0, after: end < length })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn told(line: Value) -> Vec<(Kind, Option<String>, String)> {
        items(&line).into_iter().map(|item| (item.kind, item.name, item.text)).collect()
    }

    fn one(kind: Kind, name: Option<&str>, text: &str) -> Vec<(Kind, Option<String>, String)> {
        vec![(kind, name.map(String::from), text.into())]
    }

    #[test]
    fn reads_the_lines_of_claude_code() {
        let user = |content: Value| json!({ "type": "user", "message": { "role": "user", "content": content } });
        assert_eq!(told(user("# 見出し".into())), one(Kind::User, None, "# 見出し"));
        assert_eq!(told(user("<system-reminder>x</system-reminder>".into())), one(Kind::Note, None, "<system-reminder>x</system-reminder>"));
        assert_eq!(told(user("<command-name>/go</command-name><command-args>now</command-args>".into())), one(Kind::User, None, "/go now"));
        let quoting = "この会話を分析: <command-name>/go</command-name>";
        assert_eq!(told(user(quoting.into())), one(Kind::User, None, quoting));
        assert_eq!(told(user(json!([{ "type": "tool_result", "content": [{ "type": "text", "text": "out" }] }]))), one(Kind::Result, None, "out"));
        let said = json!({ "type": "assistant", "message": { "content": [
            { "type": "thinking", "thinking": "hm" }, { "type": "text", "text": "yes" }, { "type": "tool_use", "name": "Bash", "input": { "command": "ls" } }] } });
        let kinds: Vec<_> = told(said).into_iter().map(|(kind, _, text)| (kind, text)).collect();
        assert_eq!(kinds, [(Kind::Thinking, "hm".into()), (Kind::Assistant, "yes".into()), (Kind::Tool, "ls".into())]);
        assert_eq!(told(json!({ "type": "attachment", "attachment": { "type": "queued_command", "commandMode": "prompt", "prompt": "wait" } })), one(Kind::User, None, "wait"));
        assert!(told(json!({ "type": "api-request", "message": { "role": "user", "content": "copy" } })).is_empty());
    }

    #[test]
    fn reads_the_lines_of_codex() {
        let line = |payload: Value| told(json!({ "type": "response_item", "payload": payload }));
        assert_eq!(line(json!({ "type": "function_call", "name": "exec", "arguments": "{\"cmd\":\"ls -l\"}" })), one(Kind::Tool, Some("exec"), "ls -l"));
        assert_eq!(line(json!({ "type": "custom_tool_call", "name": "patch", "input": "*** Begin" })), one(Kind::Tool, Some("patch"), "*** Begin"));
        assert_eq!(line(json!({ "type": "message", "role": "user", "content": [{ "text": "# AGENTS.md x" }, { "text": "go" }] })).len(), 2);
        assert!(line(json!({ "type": "message", "role": "developer", "content": [{ "text": "x" }] })).is_empty());
    }

    /// A field of a protobuf message, of less than 128 bytes.
    fn field(number: u64, content: &[u8]) -> Vec<u8> {
        let key = number << 3 | 2;
        let mut bytes = if key < 128 { vec![key as u8] } else { vec![(key & 127 | 128) as u8, (key >> 7) as u8] };
        bytes.push(content.len() as u8);
        bytes.extend(content);
        bytes
    }

    #[test]
    fn reads_the_steps_of_antigravity() {
        let texts = |kind, payload: &[u8]| step_items(kind, payload).into_iter().map(|item| (item.kind, item.text)).collect::<Vec<_>>();
        assert_eq!(texts(STEP_USER, &field(19, &field(2, "質問".as_bytes()))), [(Kind::User, "質問".into())]);
        let call = [field(2, b"read_file"), field(3, b"{\"Path\":\"/a\"}")].concat();
        let answer = [field(1, b"done"), field(3, b"thought"), field(7, &call)].concat();
        let kinds: Vec<_> = texts(STEP_ASSISTANT, &field(20, &answer)).into_iter().map(|(kind, _)| kind).collect();
        assert_eq!(kinds, [Kind::Thinking, Kind::Assistant, Kind::Tool]);
        let result = [field(5, &field(4, &call)), field(140, &field(2, &field(1, b"the content of the file")))].concat();
        assert_eq!(texts(132, &result), [(Kind::Result, "the content of the file".into())]);
        // Another layout must not do any harm
        assert!(texts(STEP_ASSISTANT, b"\xff\xff\xff").is_empty());
    }

    /// Pages from both ends have to give the same as reading all of it.
    #[test]
    fn pages_make_up_the_whole() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.jsonl");
        let line = |n: usize| {
            let filler = if n % 40 == 7 { "x".repeat(5 << 20) } else { String::new() };
            json!({ "type": if n % 3 == 0 { "attachment" } else { "user" }, "message": { "content": format!("message {n}") }, "filler": filler }).to_string()
        };
        let text = (0..200).map(line).collect::<Vec<_>>().join("\n") + "\n{\"type\":\"user\",\"mess";
        std::fs::write(&path, &text).unwrap();
        let mut all = Vec::new();
        each(&path, |_| true, |at, items| {
            all.extend(items.into_iter().map(|item| (at, item.text)));
            true
        });
        assert_eq!(all.len(), 133);
        let read = |path: &Path, backwards: bool| {
            let (mut found, mut place) = (Vec::new(), (!backwards).then_some(0));
            loop {
                let page = if backwards { page(path, place, None) } else { page(path, None, place) }.unwrap();
                let entries: Vec<_> = page.entries.into_iter().map(|entry| (entry.at, entry.item.text)).collect();
                if backwards { found.splice(0..0, entries); } else { found.extend(entries); }
                place = Some(if backwards { page.start } else { page.end });
                if !(if backwards { page.before } else { page.after }) {
                    return found;
                }
            }
        };
        assert_eq!(read(&path, true), all);
        assert_eq!(read(&path, false), all);
        // The same once Codex has compressed it
        std::fs::write(compressed(&path), zstd::encode_all(text.as_bytes(), 1).unwrap()).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(read(&path, true), all);
    }
}
