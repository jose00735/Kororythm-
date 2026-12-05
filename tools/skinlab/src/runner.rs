//! Runs one step with its options.

use crate::project::*;
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct Options {
    pub seconds: f32,
    pub width: u32,
    pub height: u32,
    pub song: Option<PathBuf>,
    pub ghidra: Option<PathBuf>,
}

impl Default for Options {
    fn default() -> Self {
        Options { seconds: 8.0, width: 1280, height: 720, song: None, ghidra: None }
    }
}

pub fn run(s: Step, p: &Project, m: &mut Manifest, r: &Reporter, o: &Options) -> anyhow::Result<()> {
    std::fs::create_dir_all(&p.out)?;
    // a step that needs an earlier one runs it first
    let needs = match s {
        Step::Inventory => Some(Step::Locate),
        Step::Extract => Some(Step::Inventory),
        Step::Classify => Some(Step::Extract),
        Step::Visualizations => Some(Step::Locate),
        Step::Study => Some(Step::Visualizations),
        Step::Upscale | Step::Pack => Some(Step::Classify),
        _ => None,
    };
    if let Some(n) = needs {
        if m.done(n).is_none() {
            r.log(format!("Step {} comes first — running it now.", n.number()));
            run(n, p, m, r, o)?;
        }
    }
    match s {
        Step::Locate => crate::steps::locate(p, m, r),
        Step::Inventory => crate::steps::inventory(p, m, r),
        Step::Extract => crate::steps::extract(p, m, r),
        Step::Classify => crate::steps::classify(p, m, r),
        Step::Visualizations => crate::vis::visualizations(p, m, r, &crate::vis::RecordOptions { seconds: o.seconds, width: o.width, height: o.height, song: o.song.clone() }),
        Step::Study => crate::study::study(p, m, r, o.ghidra.as_deref()),
        Step::Upscale => crate::upscale::upscale(p, m, r),
        Step::Pack => crate::steps::pack(p, m, r),
        Step::Report => crate::steps::report(p, m, r),
    }?;
    m.save(&p.out)?;
    Ok(())
}
