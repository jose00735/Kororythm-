//! Kororythm SkinLab: gathers Windows Media Player 12's look (images, layouts) and its
//! visualizations from a mounted Windows 7 volume, step by step, for Kororythm's Prism layout.
//!
//!   skinlab                                   the window
//!   skinlab run --from E:\ [--out DIR] [--step NAME|all] [--song FILE] [--seconds N]
//!   skinlab host-vis …                        (internal: records one visualization)
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod aero;
mod download;
mod gui;
mod host;
mod images;
mod project;
mod runner;
mod signal;
mod steps;
mod study;
mod upscale;
mod vis;

use project::*;
use std::path::PathBuf;

fn arg(a: &[String], k: &str) -> Option<String> {
    a.iter().position(|x| x == k).and_then(|i| a.get(i + 1)).cloned()
}

fn attach_console() {
    #[cfg(windows)]
    unsafe {
        // the release build is a window app: print to the console it was started from
        unsafe extern "system" {
            fn AttachConsole(pid: u32) -> i32;
        }
        AttachConsole(u32::MAX);
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    match a.get(1).map(String::as_str) {
        Some("host-vis") => {
            if let Err(e) = host::run(&a[2..]) {
                eprintln!("{e:#}");
                std::process::exit(2);
            }
        }
        Some("snapshot") => {
            // skinlab snapshot OUT.png [SOURCE] [OUTDIR]: renders the window without showing it.
            let mut app = gui::SkinLab::new(a.get(3).map(PathBuf::from), a.get(4).map(PathBuf::from));
            let mut target = cpui::Offscreen::new(1100.0, 720.0, 1.0).expect("fonts");
            let mut ctx = cpui::Context::new(cpui::Theme::dark());
            for _ in 0..3 {
                ctx.frame(&mut target, &mut app);
            }
            let s = target.snapshot();
            let mut buf = image::RgbaImage::new(s.width, s.height);
            for (i, p) in s.pixels.iter().enumerate() {
                let [b, g, r, a] = p.to_le_bytes();
                buf.as_mut()[i * 4..i * 4 + 4].copy_from_slice(&[r, g, b, a.max(255)]);
            }
            buf.save(&a[2]).expect("save");
        }
        Some("run") => {
            attach_console();
            let Some(from) = arg(&a, "--from") else {
                eprintln!("usage: skinlab run --from E:\\ [--out DIR] [--step locate|inventory|extract|classify|visualizations|study|upscale|pack|report|all] [--song FILE] [--seconds N] [--ghidra DIR]");
                std::process::exit(1);
            };
            let out = arg(&a, "--out").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("skinlab-out"));
            let p = Project { source: PathBuf::from(from), out };
            let mut m = Manifest::load(&p.out);
            let r = Reporter::default();
            let mut o = runner::Options::default();
            o.song = arg(&a, "--song").map(PathBuf::from);
            o.ghidra = arg(&a, "--ghidra").map(PathBuf::from);
            if let Some(s) = arg(&a, "--seconds").and_then(|s| s.parse().ok()) {
                o.seconds = s;
            }
            let steps: Vec<Step> = match arg(&a, "--step").as_deref() {
                None | Some("all") => Step::ALL.to_vec(),
                Some(s) => match Step::from_id(s) {
                    Some(x) => vec![x],
                    None => {
                        eprintln!("unknown step {s}");
                        std::process::exit(1);
                    }
                },
            };
            for s in steps {
                println!("── Step {}: {} ──", s.number(), s.title());
                if let Err(e) = runner::run(s, &p, &mut m, &r, &o) {
                    eprintln!("✗ {e:#}");
                    std::process::exit(1);
                }
            }
            println!("Done. Results in {}", p.out.display());
        }
        _ => {
            let source = arg(&a, "--from").map(PathBuf::from);
            let out = arg(&a, "--out").map(PathBuf::from);
            let opts = cpui::Options::new("Kororythm SkinLab").size(1060.0, 720.0).min_size(860.0, 560.0).theme(cpui::Theme::dark());
            if let Err(e) = cpui::run(opts, gui::SkinLab::new(source, out)) {
                eprintln!("{e}");
            }
        }
    }
}
