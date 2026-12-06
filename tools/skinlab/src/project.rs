//! The project: where the Windows 7 volume is, where results go, and what each step found.
//! Everything is kept in `<out>/manifest.json`, so steps can be re-run one at a time and a
//! closed window picks up where it left off.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

/// The steps, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Step {
    Locate,
    Inventory,
    Extract,
    Classify,
    Visualizations,
    Study,
    Upscale,
    Pack,
    Report,
}

impl Step {
    pub const ALL: [Step; 9] = [
        Step::Locate,
        Step::Inventory,
        Step::Extract,
        Step::Classify,
        Step::Visualizations,
        Step::Study,
        Step::Upscale,
        Step::Pack,
        Step::Report,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Step::Locate => "locate",
            Step::Inventory => "inventory",
            Step::Extract => "extract",
            Step::Classify => "classify",
            Step::Visualizations => "visualizations",
            Step::Study => "study",
            Step::Upscale => "upscale",
            Step::Pack => "pack",
            Step::Report => "report",
        }
    }

    pub fn from_id(s: &str) -> Option<Step> {
        Step::ALL.into_iter().find(|x| x.id().eq_ignore_ascii_case(s))
    }

    pub fn number(self) -> usize {
        Step::ALL.iter().position(|x| *x == self).unwrap() + 1
    }

    pub fn title(self) -> &'static str {
        match self {
            Step::Locate => "Find Windows Media Player",
            Step::Inventory => "List what's inside",
            Step::Extract => "Extract images and layouts",
            Step::Classify => "Sort and choose",
            Step::Visualizations => "Record the visualizations",
            Step::Study => "Study the visualizations (optional)",
            Step::Upscale => "Upscale",
            Step::Pack => "Build the skin pack",
            Step::Report => "Report",
        }
    }

    pub fn blurb(self) -> &'static str {
        match self {
            Step::Locate => "Looks on the Windows 7 volume for Windows Media Player 12's files (wmploc.dll, wmp.dll, their language files, the player and its skins) and the offline registry that lists the visualizations.",
            Step::Inventory => "Reads the resource table of every file found: each bitmap, PNG, icon, layout (UIFILE / XML) and string table, with its size.",
            Step::Extract => "Saves every image as a PNG with its transparency, and the layouts and strings as text, into extracted\\.",
            Step::Classify => "Sorts the images into groups (play orb, buttons, seek bar, glass and frames, backgrounds, icons) by size and shape. Untick anything you don't want in the pack.",
            Step::Visualizations => "Reads the offline registry for the installed visualizations (Alchemy, Bars and Waves…), loads each one the way the player does, feeds it music and records every preset as PNG frames and a WebM video. Windows only.",
            Step::Study => "If Ghidra is installed, decompiles the visualization DLLs into notes (functions, strings, imports) to understand how each effect behaves, for writing your own version on Android. The notes are for study only.",
            Step::Upscale => "Upscales the chosen images 2x and 4x with Real-ESRGAN (fetched once from its GitHub release), handling colour and transparency separately so edges stay clean.",
            Step::Pack => "Builds wmp12-skin\\: every chosen part at 1x, 2x and 4x, plus skin.json describing each part, ready for Kororythm's Prism layout.",
            Step::Report => "Writes report.html: what was found, before / after of the upscale, the recorded visualizations and anything that went wrong.",
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SourceFile {
    pub role: String, // "resources", "player", "skin", "registry", "language"
    pub path: String,
    pub size: u64,
    pub version: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Resource {
    pub file: String,  // short file name, e.g. "wmploc.DLL"
    pub kind: String,  // resource type: "BITMAP", "PNG", "ICON", "UIFILE", "STRING", "#2001"…
    pub name: String,  // resource name or #id
    pub lang: u16,
    pub size: usize,
    pub format: String, // png, bmp, dib, ico, gif, jpeg, xml, text, binary
    #[serde(default)]
    pub out: String,   // extracted file, relative to the project folder
    #[serde(default)]
    pub w: u32,
    #[serde(default)]
    pub h: u32,
    #[serde(default)]
    pub group: String,
    #[serde(default)]
    pub keep: bool,
    #[serde(default)]
    pub up2: String,
    #[serde(default)]
    pub up4: String,
}

impl Resource {
    pub fn is_image(&self) -> bool {
        matches!(self.format.as_str(), "png" | "bmp" | "dib" | "ico" | "gif" | "jpeg")
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Visualization {
    pub name: String,
    pub clsid: String,
    pub dll: String, // path on the volume
    /// Built-in visualizations have no DLL of their own in the registry: the player's own
    /// files are tried in turn until one makes the class.
    #[serde(default)]
    pub candidates: Vec<String>,
    /// For a built-in one: "wmp.dll:4d6233", the player's own create function (its offset
    /// in the DLL), found next to the class id in the DLL's class table.
    #[serde(default)]
    pub creator: String,
    #[serde(default)]
    pub copied: String,
    #[serde(default)]
    pub presets: Vec<String>,
    #[serde(default)]
    pub recordings: Vec<String>, // relative paths of the recorded videos (or frame folders)
    #[serde(default)]
    pub error: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct StepDone {
    pub at: u64,
    pub summary: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Manifest {
    pub source: String,
    pub player_version: String,
    pub files: Vec<SourceFile>,
    pub resources: Vec<Resource>,
    pub visualizations: Vec<Visualization>,
    pub steps: BTreeMap<String, StepDone>,
    #[serde(default)]
    pub warnings: Vec<String>,
    /// The Ghidra folder picked last time (for step 6).
    #[serde(default)]
    pub ghidra: String,
}

impl Manifest {
    /// Notes go to the step they belong to, so running the step again clears its old ones.
    pub fn warn(&mut self, step: Step, msg: impl Into<String>) {
        self.warnings.push(format!("Step {}: {}", step.number(), msg.into()));
    }

    pub fn load(out: &Path) -> Manifest {
        std::fs::read(out.join("manifest.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, out: &Path) -> anyhow::Result<()> {
        std::fs::create_dir_all(out)?;
        let tmp = out.join("manifest.json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(tmp, out.join("manifest.json"))?;
        Ok(())
    }

    pub fn done(&self, s: Step) -> Option<&StepDone> {
        self.steps.get(s.id())
    }

    pub fn mark(&mut self, s: Step, summary: impl Into<String>) {
        let at = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        self.steps.insert(s.id().to_string(), StepDone { at, summary: summary.into() });
    }

    /// Forgets the results of `s` and of every later step (they depend on it).
    pub fn reset_from(&mut self, s: Step) {
        for x in Step::ALL {
            if x >= s {
                self.steps.remove(x.id());
            }
        }
    }
}

/// What a running step reports: log lines and progress, and whether it should stop.
#[derive(Clone, Default)]
pub struct Reporter {
    pub inner: Arc<Mutex<ReportState>>,
    pub cancel: Arc<AtomicBool>,
    pub wake: Option<Arc<dyn Fn() + Send + Sync>>,
}

#[derive(Default)]
pub struct ReportState {
    pub log: Vec<String>,
    pub progress: f32,
    pub status: String,
}

impl Reporter {
    pub fn log(&self, line: impl Into<String>) {
        let line = line.into();
        println!("{line}");
        let mut s = self.inner.lock().unwrap();
        s.log.push(line);
        if s.log.len() > 2000 {
            s.log.drain(..500);
        }
        drop(s);
        self.poke();
    }

    pub fn progress(&self, done: usize, total: usize, status: impl Into<String>) {
        let mut s = self.inner.lock().unwrap();
        s.progress = if total == 0 { 0.0 } else { (done as f32 / total as f32).clamp(0.0, 1.0) };
        s.status = status.into();
        drop(s);
        self.poke();
    }

    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    fn poke(&self) {
        if let Some(w) = &self.wake {
            w();
        }
    }
}

/// A project: the source volume (or folder) and the output folder.
#[derive(Clone, Debug)]
pub struct Project {
    pub source: PathBuf,
    pub out: PathBuf,
}

impl Project {
    pub fn tools_dir(&self) -> PathBuf {
        self.out.join("tools")
    }
    pub fn rel(&self, p: &Path) -> String {
        p.strip_prefix(&self.out).unwrap_or(p).to_string_lossy().replace('\\', "/")
    }
    pub fn abs(&self, rel: &str) -> PathBuf {
        self.out.join(rel)
    }
}

/// Finds a child of `dir` by name, ignoring case (Windows names, any host).
pub fn find_ci(dir: &Path, name: &str) -> Option<PathBuf> {
    let direct = dir.join(name);
    if direct.exists() {
        return Some(direct);
    }
    std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).find(|p| {
        p.file_name().map(|n| n.to_string_lossy().eq_ignore_ascii_case(name)).unwrap_or(false)
    })
}

/// Follows a path like "Windows/System32/wmploc.dll" under root, ignoring case.
pub fn find_path_ci(root: &Path, rel: &str) -> Option<PathBuf> {
    let mut cur = root.to_path_buf();
    for part in rel.split(['/', '\\']).filter(|p| !p.is_empty()) {
        cur = find_ci(&cur, part)?;
    }
    Some(cur)
}
