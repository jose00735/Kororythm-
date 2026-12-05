//! Step 6 (optional): Ghidra notes on each visualization DLL, to understand how the effects
//! behave before writing new ones for Android. Ghidra's headless analyzer decompiles every
//! function into C-like pseudocode and lists strings and imported functions.
//! The notes are for study: write your own code from what you learn, don't copy theirs.

use crate::download;
use crate::project::*;
use anyhow::{Context, Result};
use std::path::{Path, PathBuf};

const SCRIPT: &str = r#"// Exports decompiled functions, strings and imports. Written by Kororythm SkinLab.
// @category SkinLab
import ghidra.app.script.GhidraScript;
import ghidra.app.decompiler.*;
import ghidra.program.model.listing.*;
import ghidra.program.model.symbol.*;
import ghidra.program.model.data.StringDataInstance;
import java.io.*;

public class SkinLabExport extends GhidraScript {
    @Override
    public void run() throws Exception {
        String[] args = getScriptArgs();
        File dir = new File(args.length > 0 ? args[0] : ".");
        dir.mkdirs();
        DecompInterface d = new DecompInterface();
        d.openProgram(currentProgram);
        try (PrintWriter c = new PrintWriter(new File(dir, "functions.c"), "UTF-8")) {
            FunctionIterator it = currentProgram.getFunctionManager().getFunctions(true);
            while (it.hasNext() && !monitor.isCancelled()) {
                Function f = it.next();
                DecompileResults r = d.decompileFunction(f, 60, monitor);
                c.println("// " + f.getName() + " @ " + f.getEntryPoint());
                c.println(r.decompileCompleted() ? r.getDecompiledFunction().getC() : "// (not decompiled)");
            }
        }
        try (PrintWriter s = new PrintWriter(new File(dir, "strings.txt"), "UTF-8")) {
            for (Data data : currentProgram.getListing().getDefinedData(true)) {
                if (data.hasStringValue()) s.println(data.getAddress() + "\t" + data.getDefaultValueRepresentation());
            }
        }
        try (PrintWriter i = new PrintWriter(new File(dir, "imports.txt"), "UTF-8")) {
            for (Symbol sym : currentProgram.getSymbolTable().getExternalSymbols()) {
                i.println(sym.getParentNamespace().getName() + "!" + sym.getName());
            }
        }
    }
}
"#;

/// Ghidra's headless analyzer: the folder chosen in the window, GHIDRA_INSTALL_DIR, or a
/// ghidra_* folder in the usual places.
pub fn find_ghidra(chosen: Option<&Path>) -> Option<PathBuf> {
    let script = if cfg!(windows) { "support/analyzeHeadless.bat" } else { "support/analyzeHeadless" };
    let ok = |d: &Path| -> Option<PathBuf> { let p = d.join(script); p.exists().then_some(p) };
    if let Some(d) = chosen {
        if let Some(p) = ok(d) {
            return Some(p);
        }
    }
    if let Some(d) = std::env::var_os("GHIDRA_INSTALL_DIR") {
        if let Some(p) = ok(Path::new(&d)) {
            return Some(p);
        }
    }
    let mut bases = vec![PathBuf::from("C:\\"), PathBuf::from("C:\\Program Files"), PathBuf::from("C:\\Tools")];
    if let Some(h) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
        bases.push(PathBuf::from(&h));
        bases.push(Path::new(&h).join("Downloads"));
        bases.push(Path::new(&h).join("Desktop"));
    }
    for b in bases {
        for e in std::fs::read_dir(&b).into_iter().flatten().flatten() {
            if e.file_name().to_string_lossy().to_lowercase().starts_with("ghidra") {
                if let Some(p) = ok(&e.path()) {
                    return Some(p);
                }
            }
        }
    }
    None
}

pub fn study(p: &Project, m: &mut Manifest, r: &Reporter, ghidra_dir: Option<&Path>) -> Result<()> {
    let Some(headless) = find_ghidra(ghidra_dir) else {
        r.log("Ghidra isn't installed, so this optional step is skipped.");
        r.log("To use it: install Ghidra (ghidra-sre.org, needs Java 21), then pick its folder here and run this step again.");
        m.mark(Step::Study, "skipped (no Ghidra)");
        return Ok(());
    };
    let scripts = p.tools_dir().join("ghidra_scripts");
    std::fs::create_dir_all(&scripts)?;
    std::fs::write(scripts.join("SkinLabExport.java"), SCRIPT)?;
    let dlls: Vec<(String, PathBuf)> = m.visualizations.iter().filter(|v| !v.copied.is_empty()).map(|v| (v.name.clone(), p.abs(&v.copied))).collect();
    if dlls.is_empty() {
        anyhow::bail!("No visualization DLLs yet: run step 5 first");
    }
    let mut done = 0;
    for (i, (name, dll)) in dlls.iter().enumerate() {
        if r.cancelled() {
            anyhow::bail!("stopped");
        }
        r.progress(i, dlls.len(), format!("Ghidra is analysing {name} (several minutes)"));
        let out = p.out.join("study").join(crate::vis::sanitize(name));
        std::fs::create_dir_all(&out)?;
        let proj = p.tools_dir().join("ghidra_project");
        std::fs::create_dir_all(&proj)?;
        r.log(format!("  {name}: {}", dll.display()));
        let status = download::command(&headless)
            .arg(&proj).arg("skinlab")
            .arg("-import").arg(dll)
            .arg("-overwrite")
            .arg("-scriptPath").arg(&scripts)
            .arg("-postScript").arg("SkinLabExport.java").arg(&out)
            .arg("-deleteProject")
            .status()
            .context("couldn't start Ghidra")?;
        if status.success() && out.join("functions.c").exists() {
            done += 1;
            r.log(format!("    notes in {}", out.display()));
        } else {
            r.log(format!("    Ghidra didn't finish on {name}"));
            m.warnings.push(format!("Ghidra didn't finish on {name}"));
        }
    }
    m.mark(Step::Study, format!("notes for {done} visualization(s) in study\\"));
    Ok(())
}
