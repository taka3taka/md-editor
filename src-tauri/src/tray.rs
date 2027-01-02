//! The icon in the menu bar of macOS. The window tells what the agents do, and the words of its
//! language; the rest is known here.

use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::image::Image;
use tauri::menu::{Menu, MenuBuilder, MenuEvent, MenuItem, MenuItemBuilder};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager, Wry};

use crate::{bot, remote, restart};

const ID: &str = "main";
/// For the window, with what it is to do.
const ACTION: &str = "tray-action";
const LOOK_EVERY: Duration = Duration::from_secs(2);
const MAX_AGENTS: usize = 15;
const MAX_MADE: usize = 5;
const MAX_NAME: usize = 40;

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Agent {
    /// Of its terminal.
    id: u32,
    name: String,
    busy: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Words {
    show: String,
    create: String,
    agents: String,
    busy: String,
    waiting: String,
    made: String,
    phone_on: String,
    phone_ready: String,
    phone_off: String,
    restart: String,
    swap: String,
    quit: String,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Told {
    agents: Vec<Agent>,
    /// What bots wait for.
    attention: usize,
    words: Words,
}

#[derive(Debug, Clone, PartialEq)]
struct Line {
    /// Without one it only tells something.
    id: Option<String>,
    text: String,
}

/// Groups of lines, and how many agents wait for the user.
type Content = (Vec<Vec<Line>>, usize);

fn told() -> MutexGuard<'static, Option<Told>> {
    static TOLD: Mutex<Option<Told>> = Mutex::new(None);
    TOLD.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn shorten(name: &str) -> String {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.chars().count() <= MAX_NAME { name } else { name.chars().take(MAX_NAME - 1).chain(['…']).collect() }
}

fn content(told: &Told, waiting: &[u32], made: &[(i64, String)], phone: Option<bool>, newer: Option<bool>) -> Content {
    let words = &told.words;
    let line = |id: &str, text: &str| Line { id: Some(id.into()), text: text.into() };
    let note = |text: &str| Line { id: None, text: text.into() };
    let mut groups = vec![vec![line("show", &words.show), line("create", &words.create)]];
    let waits = |agent: &Agent| waiting.contains(&agent.id);
    if !told.agents.is_empty() {
        let mut agents: Vec<&Agent> = told.agents.iter().collect();
        // Who needs the user comes first, and then who works
        agents.sort_by_key(|agent| (!waits(agent), !agent.busy));
        let mut lines = vec![note(&format!("{} {}", words.agents, agents.len()))];
        lines.extend(agents.iter().take(MAX_AGENTS).map(|agent| {
            let state = if waits(agent) { &words.waiting } else if agent.busy { &words.busy } else { "" };
            line(&format!("terminal {}", agent.id), &[shorten(&agent.name).as_str(), state].into_iter().filter(|text| !text.is_empty()).collect::<Vec<_>>().join(" — "))
        }));
        groups.push(lines);
    }
    if !made.is_empty() {
        groups.push([note(&words.made)].into_iter().chain(made.iter().take(MAX_MADE).map(|(id, title)| line(&format!("made {id}"), &shorten(title)))).collect());
    }
    groups.push(vec![note(match phone {
        None => &words.phone_off,
        Some(false) => &words.phone_ready,
        Some(true) => &words.phone_on,
    })]);
    let again = newer.map(|newer| line("restart", if newer { &words.swap } else { &words.restart }));
    groups.push(again.into_iter().chain([line("quit", &words.quit)]).collect());
    (groups, told.agents.iter().filter(|agent| waits(agent)).count() + told.attention)
}

fn menu(app: &AppHandle, groups: &[Vec<Line>]) -> tauri::Result<Menu<Wry>> {
    let mut menu = MenuBuilder::new(app);
    for (at, group) in groups.iter().enumerate() {
        if at > 0 {
            menu = menu.separator();
        }
        for line in group {
            // A single one would be taken for a shortcut
            let text = line.text.replace('&', "&&");
            let item: MenuItem<Wry> = match &line.id {
                Some(id) => MenuItemBuilder::with_id(format!("tray {id}"), text).build(app)?,
                None => MenuItemBuilder::new(text).enabled(false).build(app)?,
            };
            menu = menu.item(&item);
        }
    }
    menu.build()
}

/// Only on the main thread.
fn draw(app: &AppHandle, (groups, waiting): &Content) -> tauri::Result<()> {
    let menu = menu(app, groups)?;
    let title = (*waiting > 0).then(|| waiting.to_string());
    if let Some(tray) = app.tray_by_id(ID) {
        tray.set_menu(Some(menu))?;
        // Nothing would leave the number of before
        return tray.set_title(Some(title.unwrap_or_default()));
    }
    let mut tray = TrayIconBuilder::with_id(ID).icon(Image::from_bytes(include_bytes!("../icons/tray.png"))?).icon_as_template(false).tooltip("MD-E").menu(&menu).show_menu_on_left_click(true).on_menu_event(chosen);
    if let Some(title) = title {
        tray = tray.title(title);
    }
    tray.build(app).map(drop)
}

fn refresh(app: &AppHandle) {
    static SHOWN: Mutex<Option<Content>> = Mutex::new(None);
    // Until the window has told its words there is nothing to show
    let Some(told) = told().clone() else { return };
    let now = content(&told, &remote::waiting(), &bot::made_lately(), remote::phone(), restart::state());
    let mut shown = SHOWN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    // A menu that is open would close
    if shown.as_ref() == Some(&now) {
        return;
    }
    *shown = Some(now.clone());
    let to = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Err(error) = draw(&to, &now) {
            eprintln!("The icon in the menu bar cannot be shown: {error}");
        }
    });
}

pub fn show_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

/// The red button only puts the window away: the agents go on, and phones can still be used.
pub fn hide_window(window: &tauri::Window) {
    if !window.is_fullscreen().unwrap_or(false) {
        let _ = window.hide();
        return;
    }
    // Hidden at once, it would leave an empty screen
    let _ = window.set_fullscreen(false);
    let window = window.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(1200));
        let _ = window.hide();
    });
}

fn is_busy() -> bool {
    told().as_ref().is_some_and(|told| told.agents.iter().any(|agent| agent.busy))
}

#[derive(Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum Action<'a> {
    Terminal { id: u32 },
    Create,
    /// Ask the user before what runs is ended.
    Ask { what: &'a str },
}

fn chosen(app: &AppHandle, event: MenuEvent) {
    let Some(id) = event.id().0.strip_prefix("tray ") else { return };
    let ask = |action: Action| {
        show_window(app);
        let _ = app.emit(ACTION, action);
    };
    match id.split_once(' ').unwrap_or((id, "")) {
        ("show", _) => show_window(app),
        ("create", _) => ask(Action::Create),
        ("terminal", id) => ask(Action::Terminal { id: id.parse().unwrap_or_default() }),
        ("made", id) => {
            let (app, id) = (app.clone(), id.parse().unwrap_or_default());
            show_window(&app);
            tauri::async_runtime::spawn(async move { bot::made_open(app, id).await });
        }
        (what @ ("restart" | "quit"), _) if is_busy() => ask(Action::Ask { what }),
        (what @ ("restart" | "quit"), _) => leave(app, what),
        _ => {}
    }
}

fn leave(app: &AppHandle, what: &str) {
    match what {
        "restart" => drop(restart::begin(app)),
        "quit" => app.exit(0),
        _ => {}
    }
}

/// The window tells what there is to show.
#[tauri::command]
pub async fn tray_tell(app: AppHandle, told: Told) {
    static LOOKS: OnceLock<()> = OnceLock::new();
    *self::told() = Some(told);
    refresh(&app);
    LOOKS.get_or_init(|| {
        std::thread::spawn(move || loop {
            std::thread::sleep(LOOK_EVERY);
            refresh(&app);
        });
    });
}

/// The user agreed to `Ask`.
#[tauri::command]
pub async fn tray_leave(app: AppHandle, what: String) {
    leave(&app, &what);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn puts_who_needs_the_user_first() {
        let agent = |id: u32, name: &str, busy: bool| Agent { id, name: name.into(), busy };
        let words = Words { agents: "AI".into(), busy: "busy".into(), waiting: "waits".into(), restart: "restart".into(), swap: "swap".into(), phone_off: "off".into(), phone_on: "on".into(), ..Default::default() };
        let told = Told { agents: vec![agent(1, "a", false), agent(2, "b", true), agent(3, &"長".repeat(50), true)], attention: 1, words };
        let (groups, waiting) = content(&told, &[3, 9], &[(7, "Slides".into())], None, Some(true));
        assert_eq!(waiting, 2);
        let lines: Vec<&str> = groups[1].iter().map(|line| line.text.as_str()).collect();
        assert_eq!(lines[0], "AI 3");
        assert!(lines[1].starts_with('長') && lines[1].ends_with("… — waits"));
        assert_eq!(lines[2..], ["b — busy", "a"]);
        assert_eq!(groups[2][1].id.as_deref(), Some("made 7"));
        assert_eq!((groups[3][0].text.as_str(), groups[4][0].text.as_str()), ("off", "swap"));
        // Without a bundle there is nothing to open again
        let (groups, waiting) = content(&Told::default(), &[], &[], Some(true), None);
        assert_eq!((groups.len(), groups[2].len(), waiting), (3, 1, 0));
    }
}
