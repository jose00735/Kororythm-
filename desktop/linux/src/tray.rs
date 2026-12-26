//! The icon in the system tray: the music keeps playing with every window hidden.
use crate::core::Sender;
use ksni::blocking::TrayMethods;
use ksni::menu::{RadioGroup, RadioItem, StandardItem, SubMenu};
use ksni::{MenuItem, ToolTip};
use serde_json::{Value, json};

const LAYOUTS: [(&str, &str); 4] = [("classic", "Classic"), ("pod", "Pod"), ("wmp12", "Media Player 12"), ("cover", "Cover Stage")];

struct Tray {
    core: Sender,
    layout: String,
    title: String,
    playing: bool,
    follow: bool,
}

pub struct Handle(ksni::blocking::Handle<Tray>);

impl Handle {
    pub fn update(&self, m: &Value) {
        self.0.update(|t| {
            t.layout = m["layout"].as_str().unwrap_or("").into();
            t.title = m["title"].as_str().unwrap_or("").into();
            t.playing = m["playing"] == true;
            t.follow = m["follow"] == true;
        });
    }
}

pub fn start(core: Sender) -> Option<Handle> {
    let tray = Tray { core, layout: "classic".into(), title: String::new(), playing: false, follow: true };
    tray.spawn().map(Handle).inspect_err(|e| eprintln!("no tray icon: {e}")).ok()
}

impl Tray {
    fn say(&self, what: &str, name: &str) {
        self.core.send(json!({ "do": "tray", "what": what, "name": name }));
    }
}

fn item(label: &str, what: &'static str, name: &'static str) -> MenuItem<Tray> {
    StandardItem { label: label.into(), activate: Box::new(move |t: &mut Tray| t.say(what, name)), ..Default::default() }.into()
}

impl ksni::Tray for Tray {
    fn id(&self) -> String {
        "kororythm".into()
    }
    fn title(&self) -> String {
        "Kororythm".into()
    }
    fn icon_name(&self) -> String {
        "kororythm".into()
    }
    fn tool_tip(&self) -> ToolTip {
        ToolTip { title: "Kororythm".into(), description: self.title.clone(), ..Default::default() }
    }
    fn activate(&mut self, _: i32, _: i32) {
        self.say("show", "");
    }
    fn secondary_activate(&mut self, _: i32, _: i32) {
        self.say("cmd", "toggle");
    }
    fn menu(&self) -> Vec<MenuItem<Self>> {
        vec![
            item("Show Kororythm", "show", ""),
            SubMenu {
                label: "Layout".into(),
                submenu: vec![RadioGroup {
                    selected: LAYOUTS.iter().position(|l| l.0 == self.layout).unwrap_or(0),
                    select: Box::new(|t: &mut Tray, i| t.say("layout", LAYOUTS[i].0)),
                    options: LAYOUTS.iter().map(|l| RadioItem { label: l.1.into(), ..Default::default() }).collect(),
                }.into()],
                ..Default::default()
            }.into(),
            ksni::menu::CheckmarkItem {
                label: "Follow the desktop's look".into(),
                checked: self.follow,
                activate: Box::new(|t: &mut Tray| t.say("follow", "")),
                ..Default::default()
            }.into(),
            item("Downloads", "open", "downloads"),
            item("Sync with phone", "open", "sync"),
            item("Help & what's new", "open", "help"),
            item("DJ", "open", "dj"),
            item("Lyrics", "open", "lyrics"),
            MenuItem::Separator,
            item(if self.playing { "Pause" } else { "Play" }, "cmd", "toggle"),
            item("Next", "cmd", "next"),
            item("Previous", "cmd", "prev"),
            MenuItem::Separator,
            item("Quit", "quit", ""),
        ]
    }
}
