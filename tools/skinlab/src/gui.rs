//! The SkinLab window (CPUI): the steps down the left, the chosen step on the right with
//! what it does, its settings, a RUN button, progress and a log. Results stay in the output
//! folder, so the window can be closed and reopened at any point.

use crate::project::*;
use crate::runner::{self, Options as RunOptions};
use cpui::{App, Bitmap, FileDialog, Tone, Ui};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

pub struct SkinLab {
    source: String,
    out: String,
    step: Step,
    manifest: Arc<Mutex<Manifest>>,
    reporter: Reporter,
    running: Arc<Mutex<Option<Step>>>,
    volumes: Vec<PathBuf>,
    opts: RunOptions,
    seconds: f64,
    song: String,
    ghidra: String,
    ghidra_checked: (String, bool),
    thumbs: Vec<(usize, Bitmap)>,
    thumbs_for: usize,
    group: String,
    last_error: Arc<Mutex<Option<String>>>,
    waker_set: bool,
}

impl SkinLab {
    pub fn new(source: Option<PathBuf>, out: Option<PathBuf>) -> SkinLab {
        let volumes = crate::steps::detect_volumes();
        let source = source.or_else(|| volumes.first().cloned()).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        let out = out.unwrap_or_else(default_out).to_string_lossy().into_owned();
        let manifest = Manifest::load(PathBuf::from(&out).as_path());
        let step = Step::ALL.into_iter().find(|s| manifest.done(*s).is_none()).unwrap_or(Step::Report);
        // Ghidra: the folder picked last time, else wherever it's installed.
        let ghidra = if !manifest.ghidra.is_empty() {
            manifest.ghidra.clone()
        } else {
            crate::study::find_ghidra(None).and_then(|p| p.parent().and_then(|x| x.parent()).map(|x| x.display().to_string())).unwrap_or_default()
        };
        SkinLab {
            source,
            out,
            step,
            manifest: Arc::new(Mutex::new(manifest)),
            reporter: Reporter::default(),
            running: Arc::new(Mutex::new(None)),
            volumes,
            opts: RunOptions::default(),
            seconds: 8.0,
            song: String::new(),
            ghidra,
            ghidra_checked: (String::from("\u{0}"), false),
            thumbs: vec![],
            thumbs_for: usize::MAX,
            group: String::new(),
            last_error: Arc::new(Mutex::new(None)),
            waker_set: false,
        }
    }

    fn project(&self) -> Project {
        Project { source: PathBuf::from(&self.source), out: PathBuf::from(&self.out) }
    }

    fn busy(&self) -> Option<Step> {
        *self.running.lock().unwrap()
    }

    /// Runs `steps` one after another on a worker thread.
    fn start(&mut self, steps: Vec<Step>) {
        if self.busy().is_some() {
            return;
        }
        let p = self.project();
        let mut opts = self.opts.clone();
        opts.seconds = self.seconds as f32;
        opts.song = (!self.song.trim().is_empty()).then(|| PathBuf::from(self.song.trim()));
        opts.ghidra = (!self.ghidra.trim().is_empty()).then(|| PathBuf::from(self.ghidra.trim()));
        self.manifest.lock().unwrap().ghidra = self.ghidra.trim().to_string();
        let m = self.manifest.clone();
        let r = self.reporter.clone();
        r.cancel.store(false, Ordering::Relaxed);
        {
            let mut s = r.inner.lock().unwrap();
            s.progress = 0.0;
            s.status.clear();
        }
        let running = self.running.clone();
        let err = self.last_error.clone();
        *err.lock().unwrap() = None;
        *running.lock().unwrap() = steps.first().copied();
        self.thumbs_for = usize::MAX; // refresh thumbnails afterwards
        std::thread::spawn(move || {
            for s in steps {
                *running.lock().unwrap() = Some(s);
                r.log(format!("── Step {}: {} ──", s.number(), s.title()));
                let mut man = m.lock().unwrap().clone();
                let res = runner::run(s, &p, &mut man, &r, &opts);
                match res {
                    Ok(()) => {
                        let _ = man.save(&p.out);
                        *m.lock().unwrap() = man;
                        r.progress(1, 1, "Done");
                    }
                    Err(e) => {
                        r.log(format!("✗ {e:#}"));
                        *err.lock().unwrap() = Some(format!("Step {} stopped: {e:#}", s.number()));
                        break;
                    }
                }
                if r.cancelled() {
                    break;
                }
            }
            *running.lock().unwrap() = None;
            r.progress(1, 1, "");
        });
    }

    fn load_thumbs(&mut self) {
        let m = self.manifest.lock().unwrap();
        let key = m.resources.len() * 31 + m.steps.len();
        if self.thumbs_for == key {
            return;
        }
        self.thumbs_for = key;
        self.thumbs.clear();
        let out = PathBuf::from(&self.out);
        for (i, res) in m.resources.iter().enumerate() {
            if res.out.ends_with(".png") && !res.group.is_empty() && self.thumbs.len() < 600 {
                if let Ok(img) = image::open(out.join(&res.out)) {
                    let t = img.thumbnail(96, 72).to_rgba8();
                    if let Some(b) = Bitmap::from_rgba(t.width(), t.height(), t.into_raw()) {
                        self.thumbs.push((i, b));
                    }
                }
            }
        }
    }
}

fn default_out() -> PathBuf {
    let base = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    let docs = base.join("Documents");
    (if docs.is_dir() { docs } else { base }).join("Kororythm SkinLab")
}

fn open_folder(p: &std::path::Path) {
    let _ = std::fs::create_dir_all(p);
    #[cfg(windows)]
    let _ = std::process::Command::new("explorer").arg(p).spawn();
    #[cfg(target_os = "linux")]
    let _ = std::process::Command::new("xdg-open").arg(p).spawn();
}

impl App for SkinLab {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        if !self.waker_set {
            let w = ui.waker();
            self.reporter.wake = Some(Arc::new(move || w.wake()));
            self.waker_set = true;
        }
        let busy = self.busy();
        let done: Vec<(Step, Option<StepDone>)> = {
            let m = self.manifest.lock().unwrap();
            Step::ALL.iter().map(|s| (*s, m.done(*s).cloned())).collect()
        };

        ui.row().w_fill().h_fill().children(|ui| {
            // ---------------- steps
            ui.column().w(270).h_fill().p(14).gap(4).bg_muted().children(|ui| {
                ui.heading("Kororythm SkinLab");
                ui.text("Windows Media Player 12 → Kororythm").text_sm().muted();
                ui.sidebar_label("Steps");
                for (s, d) in &done {
                    let mark = if busy == Some(*s) { "…" } else if d.is_some() { "✓" } else { " " };
                    let item = ui.sidebar_item(&mut self.step, *s, format_args!("{mark}  {}. {}", s.number(), s.title()));
                    let _ = item;
                }
                ui.column().h_fill().children(|_| {});
                if ui.button("Run every step").primary().w_fill().disabled(busy.is_some()).clicked() {
                    self.start(Step::ALL.to_vec());
                }
                if ui.button("Open the output folder").w_fill().clicked() {
                    open_folder(std::path::Path::new(&self.out));
                }
            });

            // ---------------- the chosen step
            ui.column().w_fill().h_fill().p(18).gap(10).children(|ui| {
                let s = self.step;
                ui.heading(format_args!("Step {} · {}", s.number(), s.title()));
                ui.text(s.blurb()).muted();
                if let Some((_, Some(d))) = done.iter().find(|(x, _)| *x == s) {
                    ui.alert(format_args!("Done: {}", d.summary)).tone(Tone::Success);
                }
                if let Some(e) = self.last_error.lock().unwrap().clone() {
                    ui.alert(e).tone(Tone::Danger);
                }

                // settings for this step
                match s {
                    Step::Locate => self.locate_settings(ui),
                    Step::Visualizations => {
                        ui.card().children(|ui| {
                            ui.text("Music to feed the visualizations").font_bold();
                            ui.row().w_fill().gap(8).items_center().children(|ui| {
                                ui.text_input(&mut self.song).placeholder("Built-in test beat (or pick one of your songs)").w_fill();
                                if ui.button("Pick a song…").clicked() {
                                    ui.show_file_dialog("song", FileDialog::open_file().filter("Music", &["flac", "mp3", "wav"]));
                                }
                            });
                            if let Some([p]) = ui.file_dialog_result("song") {
                                self.song = p.to_string_lossy().into_owned();
                            }
                            ui.row().gap(8).items_center().children(|ui| {
                                ui.text("Seconds per preset");
                                ui.slider(&mut self.seconds, 3.0..=30.0).w(220);
                                ui.text(format_args!("{:.0} s", self.seconds));
                            });
                            ui.text("Window-only visualizations show on screen while they record: leave them alone until the step ends.").text_sm().muted();
                        });
                    }
                    Step::Study => {
                        ui.card().children(|ui| self.ghidra_row(ui));
                    }
                    Step::Classify => self.classify_view(ui),
                    _ => {}
                }

                ui.row().gap(8).items_center().children(|ui| {
                    if ui.button(format_args!("Run step {}", s.number())).primary().disabled(busy.is_some()).clicked() {
                        self.start(vec![s]);
                    }
                    let rest: Vec<Step> = Step::ALL.into_iter().filter(|x| *x >= s).collect();
                    if rest.len() > 1 && ui.button("Run from here to the end").disabled(busy.is_some()).clicked() {
                        self.start(rest);
                    }
                    if busy.is_some() && ui.button("Stop").clicked() {
                        self.reporter.cancel.store(true, Ordering::Relaxed);
                    }
                    if s == Step::Report && done.iter().any(|(x, d)| *x == Step::Report && d.is_some()) && ui.button("Open report.html").clicked() {
                        open_folder(&PathBuf::from(&self.out).join("report.html"));
                    }
                });

                let (progress, status, log) = {
                    let st = self.reporter.inner.lock().unwrap();
                    (st.progress, st.status.clone(), st.log.iter().rev().take(300).rev().cloned().collect::<Vec<_>>())
                };
                if busy.is_some() {
                    ui.row().gap(8).items_center().w_fill().children(|ui| {
                        ui.spinner();
                        ui.text(if status.is_empty() { "Working…".to_string() } else { status }).text_sm();
                    });
                    ui.progress(progress as f64).w_fill();
                }
                ui.text("Log").font_bold();
                ui.scroll().w_fill().h_fill().p(8).gap(2).bordered().rounded_md().stick_to_end().children(|ui| {
                    if log.is_empty() {
                        ui.text("Nothing yet. Press Run.").muted().text_sm();
                    }
                    for l in &log {
                        ui.text(l).text_sm().mono();
                    }
                });
            });
        });
    }
}

impl SkinLab {
    fn locate_settings(&mut self, ui: &mut Ui<'_>) {
        ui.card().children(|ui| {
            ui.text("The mounted Windows 7 volume").font_bold();
            if !self.volumes.is_empty() {
                ui.flow().gap(6).children(|ui| {
                    for v in self.volumes.clone() {
                        let label = format!("Use {}", v.display());
                        if ui.button(label).small().clicked() {
                            self.source = v.to_string_lossy().into_owned();
                        }
                    }
                });
            } else {
                ui.text("No mounted Windows volume was found by itself: type its drive letter (for example E:\\) or browse to it.").text_sm().muted();
            }
            ui.row().w_fill().gap(8).children(|ui| {
                ui.text_input(&mut self.source).placeholder("E:\\").w_fill();
                if ui.button("Browse…").clicked() {
                    ui.show_file_dialog("source", FileDialog::open_folder());
                }
            });
            if let Some([p]) = ui.file_dialog_result("source") {
                self.source = p.to_string_lossy().into_owned();
            }
            ui.text("Where the results go").font_bold();
            ui.row().w_fill().gap(8).children(|ui| {
                ui.text_input(&mut self.out).w_fill();
                if ui.button("Browse…").clicked() {
                    ui.show_file_dialog("out", FileDialog::open_folder());
                }
            });
            if let Some([p]) = ui.file_dialog_result("out") {
                self.out = p.to_string_lossy().into_owned();
                *self.manifest.lock().unwrap() = Manifest::load(p);
            }
            self.ghidra_row(ui);
        });
    }

    fn ghidra_row(&mut self, ui: &mut Ui<'_>) {
        ui.text("Ghidra folder (optional, used by step 6)").font_bold();
        if self.ghidra_checked.0 != self.ghidra {
            let found = !self.ghidra.trim().is_empty() && crate::study::find_ghidra(Some(std::path::Path::new(self.ghidra.trim()))).is_some();
            self.ghidra_checked = (self.ghidra.clone(), found);
        }
        let ok = self.ghidra_checked.1;
        ui.text(if ok {
            "Ghidra found here."
        } else if self.ghidra.trim().is_empty() {
            "Ghidra wasn't found by itself. If you have it, pick its folder (for example C:\\ghidra). Without it, step 6 is skipped."
        } else {
            "No Ghidra in that folder: pick the one that has the \"support\" folder and ghidraRun.bat (or the folder above it)."
        })
        .text_sm()
        .muted();
        ui.row().w_fill().gap(8).children(|ui| {
            ui.text_input(&mut self.ghidra).placeholder("C:\\ghidra").w_fill();
            if ui.button("Browse…").clicked() {
                ui.show_file_dialog("ghidra", FileDialog::open_folder());
            }
        });
        if let Some([p]) = ui.file_dialog_result("ghidra") {
            self.ghidra = p.to_string_lossy().into_owned();
        }
    }

    fn classify_view(&mut self, ui: &mut Ui<'_>) {
        if self.manifest.lock().unwrap().done(Step::Classify).is_none() {
            return;
        }
        self.load_thumbs();
        let groups: Vec<(String, usize, usize)> = {
            let m = self.manifest.lock().unwrap();
            let mut g: std::collections::BTreeMap<String, (usize, usize)> = Default::default();
            for r in m.resources.iter().filter(|r| !r.group.is_empty()) {
                let e = g.entry(r.group.clone()).or_default();
                e.0 += 1;
                if r.keep {
                    e.1 += 1;
                }
            }
            g.into_iter().map(|(k, (n, kept))| (k, n, kept)).collect()
        };
        if self.group.is_empty() {
            if let Some((g, _, _)) = groups.first() {
                self.group = g.clone();
            }
        }
        ui.text("Click a picture to leave it out of the pack (or put it back).").text_sm().muted();
        ui.flow().gap(6).children(|ui| {
            for (g, n, kept) in &groups {
                let b = ui.button(format_args!("{g} · {kept}/{n}")).small();
                let b = if *g == self.group { b.primary() } else { b.outline() };
                if b.clicked() {
                    self.group = g.clone();
                }
            }
        });
        let group = self.group.clone();
        ui.scroll().w_fill().h(300).children(|ui| {
            ui.grid(110).gap(8).children(|ui| {
                for (i, bmp) in &self.thumbs {
                    let (keep, label, in_group) = {
                        let m = self.manifest.lock().unwrap();
                        let r = &m.resources[*i];
                        (r.keep, format!("{} {}×{}", r.name, r.w, r.h), r.group == group)
                    };
                    if !in_group {
                        continue;
                    }
                    let clicked = ui.column().p(4).gap(2).rounded_md().bordered().when(!keep, |c| c.opacity(0.35)).children_with_response(|ui| {
                        ui.image(bmp).size(96, 72);
                        ui.text(&label).text_sm().truncate();
                    }).1.clicked();
                    if clicked && self.busy().is_none() {
                        let mut m = self.manifest.lock().unwrap();
                        m.resources[*i].keep = !keep;
                        let _ = m.save(std::path::Path::new(&self.out));
                    }
                }
            });
        });
    }
}
