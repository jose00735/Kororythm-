//! The player: a Go program of its own, which ends when its input closes.
use crate::Event;
use serde_json::Value;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use winit::event_loop::EventLoopProxy;

#[derive(Clone)]
pub struct Sender(Arc<Mutex<Option<ChildStdin>>>);

impl Sender {
    pub fn send(&self, v: Value) {
        if let Some(i) = &mut *self.0.lock().unwrap() {
            let _ = writeln!(i, "{v}"); // when it is gone, Event::Gone says so
        }
    }
}

pub struct Core {
    child: Child,
    sender: Sender,
}

impl Core {
    /// `kororythm-core` next to this program, or the one in KORORYTHM_CORE.
    pub fn start(proxy: EventLoopProxy<Event>) -> std::io::Result<Core> {
        let path = match std::env::var_os("KORORYTHM_CORE") {
            Some(p) => p.into(),
            None => std::env::current_exe()?.with_file_name("kororythm-core"),
        };
        let mut child = Command::new(&path).args(std::env::args_os().skip(1)).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()
            .map_err(|e| std::io::Error::new(e.kind(), format!("{}: {e}", path.display())))?;
        let sender = Sender(Arc::new(Mutex::new(child.stdin.take())));
        let out = BufReader::new(child.stdout.take().expect("it was asked for"));
        std::thread::spawn(move || {
            for line in out.lines().map_while(Result::ok) {
                match serde_json::from_str(&line) {
                    Ok(v) => drop(proxy.send_event(Event::Core(v))),
                    Err(_) => eprintln!("{line}"),
                }
            }
            let _ = proxy.send_event(Event::Gone);
        });
        Ok(Core { child, sender })
    }
    pub fn sender(&self) -> Sender {
        self.sender.clone()
    }
    pub fn send(&self, v: Value) {
        self.sender.send(v);
    }
    /// Lets it save, but does not wait forever.
    pub fn finish(&mut self) {
        self.sender.0.lock().unwrap().take();
        let end = Instant::now() + Duration::from_secs(5);
        while Instant::now() < end {
            if !matches!(self.child.try_wait(), Ok(None)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = self.child.kill();
    }
}
