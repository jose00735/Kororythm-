//! Kororythm's windows on Linux. Servo draws the pages; the player itself is the Go program `kororythm-core`, which
//! this one starts. They talk in JSON lines over its input and output: the core says where windows go, the shell says
//! what happened to them. All places are in the screen's own pixels, so docked windows touch exactly at any scale.
//!
//! The windows are X11 ones (XWayland): Wayland does not let a program place its windows, and Winamp's docking needs that.
mod core;
mod tray;
mod x11;

use euclid::Scale;
use serde_json::{Value, json};
use servo::{
    Code, Cursor, DevicePoint, EventLoopWaker, InputEvent, Key, KeyState, KeyboardEvent, LoadStatus, Location, Modifiers, MouseButton,
    MouseButtonAction, MouseButtonEvent, MouseLeftViewportEvent, MouseMoveEvent, NamedKey, RenderingContext, Servo, ServoBuilder, WebView,
    WebViewBuilder, WebViewDelegate, WheelDelta, WheelEvent, WheelMode, WindowRenderingContext,
};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, MouseButton as WinitButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key as WinitKey, ModifiersState, NamedKey as WinitNamed, PhysicalKey};
use winit::platform::x11::{EventLoopBuilderExtX11, WindowAttributesExtX11};
use winit::raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawWindowHandle};
use winit::window::{CursorIcon, Window, WindowId, WindowLevel};

pub enum Event {
    Wake,
    Core(Value),
    /// The core ended: so does the shell.
    Gone,
}

const TITLES: [(&str, &str); 12] = [
    ("player", "Kororythm"), ("eq", "Kororythm Equalizer"), ("playlist", "Kororythm Playlist"), ("library", "Kororythm Library"),
    ("pod", "Kororythm"), ("wmp12", "Kororythm"), ("cover", "Kororythm"), ("downloads", "Kororythm Downloads"), ("sync", "Kororythm Sync"),
    ("dj", "Kororythm DJ"), ("lyrics", "Kororythm Lyrics"), ("help", "Kororythm Help"),
];
/// Each layout's own window has a button on the taskbar; the others belong to it.
const MAIN: [&str; 4] = ["player", "pod", "cover", "wmp12"];

/// Media Player 12 is an ordinary window with the desktop's own title bar and borders: its snapping, its buttons, and
/// Aero when the desktop wears it. The others are objects of their own shape.
const FRAMED: &str = "wmp12";

/// Places include the frame.
type Rect = (i32, i32, u32, u32);

/// One window with its page.
struct Win {
    name: String,
    window: Window,
    id: u32,
    context: Rc<WindowRenderingContext>,
    view: RefCell<Option<WebView>>,
    mouse: Cell<DevicePoint>,
    /// Asked for by the core, though the page may still be loading.
    wanted: Cell<bool>,
    loaded: Cell<bool>,
    mapped: Cell<bool>,
    place: Cell<Rect>,
    /// When the core last placed it.
    placed: Cell<Instant>,
    /// The size was set again without the frame.
    fitted: Cell<bool>,
    pressed: Cell<bool>,
}

impl Win {
    fn view(&self) -> Option<WebView> {
        self.view.borrow().clone()
    }
    fn paint(&self) {
        if let Some(v) = self.view() {
            let _ = self.context.make_current();
            v.paint();
            self.context.present();
        }
    }
    /// The page's part of a place: without the frame, whose size is only known once the window shows.
    fn inside(&self, x: &x11::X, r: Rect) -> PhysicalSize<u32> {
        let [left, right, top, bottom] = x.frame(self.id);
        PhysicalSize::new((r.2 as i32 - left - right).max(1) as u32, (r.3 as i32 - top - bottom).max(1) as u32)
    }
    /// The first time only once the page is there, so there is never an empty window.
    fn appear(&self, x: &x11::X) {
        if !self.wanted.get() || !self.loaded.get() || self.mapped.replace(true) {
            return;
        }
        self.placed.set(Instant::now());
        let (px, py, ..) = self.place.get();
        self.window.set_visible(true);
        self.window.set_outer_position(PhysicalPosition::new(px, py)); // window managers place new windows themselves
        x.outline(self.id, &self.name, self.place.get(), self.window.scale_factor());
        self.window.request_redraw();
    }
}

impl WebViewDelegate for Win {
    fn notify_new_frame_ready(&self, _: WebView) {
        self.window.request_redraw();
    }
    fn notify_load_status_changed(&self, _: WebView, status: LoadStatus) {
        if status == LoadStatus::Complete {
            self.loaded.set(true);
        }
    }
    fn notify_cursor_changed(&self, _: WebView, cursor: Cursor) {
        self.window.set_cursor_visible(cursor != Cursor::None);
        self.window.set_cursor(match cursor {
            Cursor::Pointer => CursorIcon::Pointer,
            Cursor::Text => CursorIcon::Text,
            Cursor::Grab => CursorIcon::Grab,
            Cursor::Grabbing => CursorIcon::Grabbing,
            Cursor::Move => CursorIcon::Move,
            Cursor::NotAllowed => CursorIcon::NotAllowed,
            Cursor::Wait => CursorIcon::Wait,
            Cursor::Progress => CursorIcon::Progress,
            Cursor::Help => CursorIcon::Help,
            Cursor::EResize | Cursor::WResize | Cursor::EwResize => CursorIcon::EwResize,
            Cursor::NResize | Cursor::SResize | Cursor::NsResize => CursorIcon::NsResize,
            Cursor::NwResize | Cursor::SeResize | Cursor::NwseResize => CursorIcon::NwseResize,
            Cursor::NeResize | Cursor::SwResize | Cursor::NeswResize => CursorIcon::NeswResize,
            Cursor::ColResize => CursorIcon::ColResize,
            Cursor::RowResize => CursorIcon::RowResize,
            _ => CursorIcon::Default,
        });
    }
    fn show_console_message(&self, _: WebView, _: servo::ConsoleLogLevel, message: String) {
        eprintln!("{}: {message}", self.name);
    }
    fn notify_crashed(&self, view: WebView, reason: String, _: Option<String>) {
        eprintln!("{} crashed: {reason}", self.name);
        view.reload();
    }
}

/// The mouse moving or resizing a window. The place of the pointer is asked from the X server, because what the page
/// sees moves along with its window.
struct Drag {
    from: (i32, i32),
    last: (i32, i32),
}

struct Shell {
    proxy: EventLoopProxy<Event>,
    core: core::Core,
    x: Option<x11::X>,
    tray: Option<tray::Handle>,
    servo: Option<Servo>,
    wins: HashMap<String, Rc<Win>>,
    places: HashMap<String, Rect>,
    url: String,
    main: String,
    top: bool,
    keys: ModifiersState,
    drag: Option<Drag>,
}

impl Shell {
    fn win(&self, id: WindowId) -> Option<Rc<Win>> {
        self.wins.values().find(|w| w.window.id() == id).cloned()
    }

    fn open(&mut self, events: &ActiveEventLoop, name: &str) -> Result<Rc<Win>, Box<dyn std::error::Error>> {
        let (x, y, w, h) = self.places.get(name).copied().unwrap_or((100, 100, 400, 300));
        let title = TITLES.iter().find(|t| t.0 == name).map_or("Kororythm", |t| t.1);
        let attributes = Window::default_attributes()
            .with_title(title)
            .with_name("kororythm", "kororythm")
            .with_decorations(name == FRAMED)
            .with_transparent(true)
            .with_visible(false)
            .with_resizable(true)
            .with_window_level(if self.top { WindowLevel::AlwaysOnTop } else { WindowLevel::Normal })
            .with_position(PhysicalPosition::new(x, y))
            .with_inner_size(PhysicalSize::new(w, h));
        let window = events.create_window(attributes)?;
        if name == FRAMED {
            window.set_min_inner_size(Some(winit::dpi::LogicalSize::new(720, 440)));
        }
        let id = match window.window_handle()?.as_raw() {
            RawWindowHandle::Xlib(h) => h.window as u32,
            RawWindowHandle::Xcb(h) => h.window.get(),
            _ => return Err("not an X11 window".into()),
        };
        let context = WindowRenderingContext::new(events.display_handle()?, window.window_handle()?, PhysicalSize::new(w, h))
            .map_err(|e| format!("no graphics: {e:?}"))?;
        let scale = window.scale_factor() as f32;
        let win = Rc::new(Win {
            name: name.into(), window, id, context: Rc::new(context), view: RefCell::default(), mouse: Cell::default(),
            wanted: Cell::new(false), loaded: Cell::new(false), mapped: Cell::new(false), place: Cell::new((x, y, w, h)), placed: Cell::new(Instant::now()), fitted: Cell::new(name != FRAMED), pressed: Cell::new(false),
        });
        let view = WebViewBuilder::new(self.servo.as_ref().unwrap(), win.context.clone())
            .url(format!("{}&w={name}", self.url).parse()?)
            .hidpi_scale_factor(Scale::new(scale))
            .delegate(win.clone())
            .build();
        view.show();
        *win.view.borrow_mut() = Some(view);
        self.wins.insert(name.into(), win.clone());
        Ok(win)
    }

    /// The core's requests
    fn core(&mut self, events: &ActiveEventLoop, m: &Value) {
        let name = m["name"].as_str().unwrap_or("").to_string();
        let win = self.wins.get(&name).cloned();
        let n = |k: &str| m[k].as_i64().unwrap_or(0) as i32;
        match m["do"].as_str().unwrap_or("") {
            "ready" => self.url = m["url"].as_str().unwrap_or("").into(),
            "bounds" => {
                let r = (n("x"), n("y"), n("w").max(1) as u32, n("h").max(1) as u32);
                self.places.insert(name, r);
                let Some(w) = win else { return };
                let old = w.place.replace(r);
                if w.window.is_maximized() {
                    return; // the window manager owns its place now
                }
                w.placed.set(Instant::now());
                if let (true, Some(x)) = ((old.2, old.3) != (r.2, r.3), &self.x) {
                    let _ = w.window.request_inner_size(w.inside(x, r));
                    x.outline(w.id, &w.name, r, w.window.scale_factor());
                }
                if (old.0, old.1) != (r.0, r.1) {
                    w.window.set_outer_position(PhysicalPosition::new(r.0, r.1));
                }
            }
            "show" => {
                let w = match win.map_or_else(|| self.open(events, &name), Ok) {
                    Ok(w) => w,
                    Err(e) => return eprintln!("{name}: {e}"),
                };
                if MAIN.contains(&name.as_str()) {
                    self.main = name;
                }
                w.wanted.set(true);
                if let Some(v) = w.view() {
                    v.show();
                }
                let x = self.x.as_ref().unwrap();
                x.belongs(w.id, self.wins.get(&self.main).filter(|m| m.id != w.id).map(|m| m.id));
                w.appear(x);
            }
            "hide" => {
                if let Some(w) = win {
                    w.wanted.set(false);
                    if w.mapped.replace(false) {
                        w.window.set_visible(false);
                    }
                    if let Some(v) = w.view() {
                        v.hide();
                    }
                }
            }
            "focus" => {
                if let Some(w) = self.wins.get(&self.main) {
                    w.window.set_minimized(false);
                    w.window.focus_window();
                }
            }
            // The core works out the new place from how far the mouse went.
            "drag" => {
                if let Some((x, y, true)) = self.x.as_ref().and_then(|x| x.pointer()) {
                    self.drag = Some(Drag { from: (x, y), last: (x, y) });
                }
            }
            // The window manager moves or resizes it: with its snapping and tiling.
            "systemMove" => if let Some(w) = win {
                let _ = w.window.drag_window();
                self.release(&w);
            },
            "maximize" => if let Some(w) = win { w.window.set_maximized(!w.window.is_maximized()) },
            "minimize" => if let Some(w) = self.wins.get(&self.main) { w.window.set_minimized(true) },
            "top" => {
                self.top = m["on"] == true;
                for w in self.wins.values() {
                    w.window.set_window_level(if self.top { WindowLevel::AlwaysOnTop } else { WindowLevel::Normal });
                }
            }
            "glass" => if let (Some(w), Some(x)) = (win, &self.x) { x.blur(w.id, m["on"] == true) },
            "tray" => if let Some(t) = &self.tray { t.update(m) },
            // For tests: runs a script in a page and answers with what it gives.
            "script" => if let Some(v) = win.and_then(|w| w.view()) {
                v.evaluate_javascript(m["js"].as_str().unwrap_or(""), move |r| eprintln!("script {name}: {r:?}"));
            },
            "quit" => events.exit(),
            other => eprintln!("the core asked for {other:?}"),
        }
    }

    /// The window manager keeps the button's release for itself, and the page would wait for it forever.
    fn release(&self, w: &Win) {
        w.pressed.set(false);
        if let Some(v) = w.view() {
            v.notify_input_event(InputEvent::MouseButton(MouseButtonEvent::new(MouseButtonAction::Up, MouseButton::Primary, w.mouse.get().into())));
        }
    }

    fn follow_drag(&mut self) {
        let (Some(d), Some(x)) = (&mut self.drag, &self.x) else { return };
        let Some((px, py, down)) = x.pointer() else { return };
        if (px, py) != d.last {
            d.last = (px, py);
            self.core.send(json!({ "do": "dragTo", "dx": px - d.from.0, "dy": py - d.from.1 }));
        }
        if !down {
            self.drag = None;
            self.core.send(json!({ "do": "dragEnd" }));
        }
    }

    fn placed(&self, w: &Win) {
        // What the core asked for arrives a little later, by way of older places.
        if !w.mapped.get() || w.placed.get().elapsed() < Duration::from_millis(400) {
            return;
        }
        let Some(r) = self.x.as_ref().and_then(|x| x.place(w.id)) else { return };
        if self.drag.is_none() && w.place.replace(r) != r {
            self.core.send(json!({ "do": "moved", "name": w.name, "x": r.0, "y": r.1, "w": r.2, "h": r.3, "max": w.window.is_maximized() }));
        }
    }

    fn after(&mut self, events: &ActiveEventLoop) {
        if let Some(s) = &self.servo {
            s.spin_event_loop();
        }
        if let Some(x) = &self.x {
            for w in self.wins.values() {
                w.appear(x);
            }
        }
        events.set_control_flow(match self.drag {
            Some(_) => ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(7)),
            None => ControlFlow::Wait,
        });
    }
}

impl ApplicationHandler<Event> for Shell {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.servo.is_some() {
            return;
        }
        let x = match x11::X::new() {
            Ok(x) => x,
            Err(e) => {
                eprintln!("kororythm: no X11 display: {e}");
                return events.exit();
            }
        };
        let monitors: Vec<_> = events.available_monitors().collect();
        let scale = events.primary_monitor().or(monitors.first().cloned()).map_or(1.0, |m| m.scale_factor());
        let area = x.work_area();
        let screens: Vec<Value> = monitors.iter().map(|m| {
            let (p, s) = (m.position(), m.size());
            let (mut l, mut t, mut r, mut b) = (p.x, p.y, p.x + s.width as i32, p.y + s.height as i32);
            if let Some((ax, ay, aw, ah)) = area {
                (l, t, r, b) = (l.max(ax), t.max(ay), r.min(ax + aw), b.min(ay + ah));
            }
            json!({ "x": l, "y": t, "w": r - l, "h": b - t })
        }).collect();
        self.x = Some(x);
        let preferences = servo::Preferences {
            dom_webgl2_enabled: true,
            shell_background_color_rgba: [0.0, 0.0, 0.0, 0.0],
            ..Default::default()
        };
        self.servo = Some(ServoBuilder::default().preferences(preferences).event_loop_waker(Box::new(Waker(self.proxy.clone()))).build());
        self.tray = tray::start(self.core.sender());
        self.core.send(json!({ "do": "hello", "scale": scale, "screens": screens }));
        self.after(events);
    }

    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        self.follow_drag();
        self.after(events);
    }

    fn user_event(&mut self, events: &ActiveEventLoop, event: Event) {
        match event {
            Event::Wake => {}
            Event::Core(m) => self.core(events, &m),
            Event::Gone => events.exit(),
        }
    }

    fn window_event(&mut self, _: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(w) = self.win(id) else { return };
        let Some(view) = w.view() else { return };
        match event {
            WindowEvent::CloseRequested => self.core.send(json!({ "do": "close", "name": w.name })),
            WindowEvent::RedrawRequested => {
                // The frame came with the window: its place is with it, so the page gets smaller. Once.
                if let (false, true, Some(x)) = (w.fitted.get(), w.mapped.get(), &self.x) && x.frame(w.id) != [0; 4] {
                    w.fitted.set(true);
                    w.placed.set(Instant::now());
                    let _ = w.window.request_inner_size(w.inside(x, w.place.get()));
                }
                w.paint();
            }
            WindowEvent::Focused(on) => view.set_focused(on),
            WindowEvent::Moved(_) => self.placed(&w),
            WindowEvent::Resized(size) if size.width > 0 && size.height > 0 => {
                view.resize(size);
                self.placed(&w);
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                view.set_hidpi_scale_factor(Scale::new(scale_factor as f32));
                self.core.send(json!({ "do": "scale", "scale": scale_factor }));
            }
            WindowEvent::ModifiersChanged(m) => self.keys = m.state(),
            WindowEvent::CursorMoved { position, .. } => {
                let (mut x, mut y) = (position.x as f32, position.y as f32);
                if w.pressed.get() {
                    // Outside the page there would be nobody to tell: a slider's end is at the window's edge then.
                    let s = w.window.inner_size();
                    (x, y) = (x.clamp(0.0, s.width as f32 - 1.0), y.clamp(0.0, s.height as f32 - 1.0));
                }
                let p = DevicePoint::new(x, y);
                w.mouse.set(p);
                view.notify_input_event(InputEvent::MouseMove(MouseMoveEvent::new(p.into())));
            }
            WindowEvent::CursorLeft { .. } => drop(view.notify_input_event(InputEvent::MouseLeftViewport(MouseLeftViewportEvent::default()))),
            WindowEvent::MouseInput { state, button, .. } => {
                let button = match button {
                    WinitButton::Left => MouseButton::Primary,
                    WinitButton::Right => MouseButton::Secondary,
                    WinitButton::Middle => MouseButton::Auxiliary,
                    _ => return,
                };
                w.pressed.set(state == ElementState::Pressed);
                if let (ElementState::Pressed, Some((x, y))) = (state, self.x.as_ref().and_then(|x| x.pointer_in(w.id))) {
                    // The window may have moved below a mouse that did not, and Servo then knows of no mouse.
                    w.mouse.set(DevicePoint::new(x as f32, y as f32));
                    view.notify_input_event(InputEvent::MouseMove(MouseMoveEvent::new(w.mouse.get().into())));
                }
                let action = if state == ElementState::Pressed { MouseButtonAction::Down } else { MouseButtonAction::Up };
                view.notify_input_event(InputEvent::MouseButton(MouseButtonEvent::new(action, button, w.mouse.get().into())));
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let (x, y, mode) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => (x as f64 * 76.0, y as f64 * 76.0, WheelMode::DeltaLine),
                    MouseScrollDelta::PixelDelta(d) => (d.x, d.y, WheelMode::DeltaPixel),
                };
                view.notify_input_event(InputEvent::Wheel(WheelEvent::new(WheelDelta { x, y, z: 0.0, mode }, w.mouse.get().into(), modifiers(self.keys))));
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let code = match event.physical_key {
                    PhysicalKey::Code(k) => format!("{k:?}").parse().unwrap_or(Code::Unidentified),
                    _ => Code::Unidentified,
                };
                if let Some(key) = key(&event.logical_key) {
                    let state = if event.state == ElementState::Pressed { KeyState::Down } else { KeyState::Up };
                    view.notify_input_event(InputEvent::Keyboard(KeyboardEvent::new_without_event(
                        state, key, code, Location::Standard, modifiers(self.keys), event.repeat, false,
                    )));
                }
            }
            _ => {}
        }
    }
}

fn modifiers(k: ModifiersState) -> Modifiers {
    let mut m = Modifiers::empty();
    m.set(Modifiers::CONTROL, k.control_key());
    m.set(Modifiers::SHIFT, k.shift_key());
    m.set(Modifiers::ALT, k.alt_key());
    m.set(Modifiers::META, k.super_key());
    m
}

fn key(k: &WinitKey) -> Option<Key> {
    Some(match k {
        WinitKey::Character(c) => Key::Character(c.to_string()),
        WinitKey::Named(WinitNamed::Space) => Key::Character(" ".into()),
        // Both follow the names of the web standard.
        WinitKey::Named(n) => Key::Named(format!("{n:?}").parse::<NamedKey>().ok()?),
        _ => return None,
    })
}

#[derive(Clone)]
struct Waker(EventLoopProxy<Event>);
impl EventLoopWaker for Waker {
    fn clone_box(&self) -> Box<dyn EventLoopWaker> {
        Box::new(self.clone())
    }
    fn wake(&self) {
        let _ = self.0.send_event(Event::Wake);
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let events = EventLoop::<Event>::with_user_event().with_x11().build()?;
    let proxy = events.create_proxy();
    let core = core::Core::start(proxy.clone())?;
    let mut shell = Shell {
        proxy, core, x: None, tray: None, servo: None, wins: HashMap::new(), places: HashMap::new(), url: String::new(),
        main: String::new(), top: false, keys: ModifiersState::empty(), drag: None,
    };
    let result = events.run_app(&mut shell);
    // The core saves the library and the settings once its input closes.
    shell.core.finish();
    if let Err(e) = &result {
        eprintln!("{e}");
    }
    // What Servo's script engine does when a program ends normally crashes.
    // SAFETY: ends the process without its exit handlers; nothing is left to save.
    unsafe { libc::_exit(result.is_err() as i32) }
}
