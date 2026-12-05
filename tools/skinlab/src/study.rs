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
        // Who calls what: finds the drawing code fast (functions calling GDI / Direct3D).
        try (PrintWriter k = new PrintWriter(new File(dir, "calls.txt"), "UTF-8")) {
            FunctionIterator it = currentProgram.getFunctionManager().getFunctions(true);
            while (it.hasNext() && !monitor.isCancelled()) {
                Function f = it.next();
                StringBuilder b = new StringBuilder();
                for (Function g : f.getCalledFunctions(monitor)) {
                    if (b.length() > 0) b.append(", ");
                    b.append(g.isExternal() ? g.getParentNamespace().getName() + "!" + g.getName() : g.getName());
                }
                k.println(f.getName() + " @ " + f.getEntryPoint() + "\t" + b);
            }
        }
        // Tables (palettes, sine tables, coefficients) the drawing math reads.
        try (PrintWriter t = new PrintWriter(new File(dir, "tables.txt"), "UTF-8")) {
            for (Data data : currentProgram.getListing().getDefinedData(true)) {
                if (!data.isArray() || data.hasStringValue() || data.getLength() > 8192) continue;
                StringBuilder b = new StringBuilder();
                for (byte x : data.getBytes()) b.append(String.format("%02x", x));
                t.println(data.getAddress() + "\t" + data.getDataType().getName() + "\t" + b);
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

/// Finds Ghidra's headless launcher. It may sit right in the folder (C:\ghidra) or one or
/// two folders down (C:\ghidra\ghidra_11.4_PUBLIC), as the zip unpacks that way.
pub fn find_ghidra(chosen: Option<&Path>) -> Option<PathBuf> {
    let script = if cfg!(windows) { "support/analyzeHeadless.bat" } else { "support/analyzeHeadless" };
    let ok = |d: &Path| -> Option<PathBuf> { let p = d.join(script); p.exists().then_some(p) };
    // The folder itself, then its sub-folders, then theirs (newest version first).
    let search = |d: &Path| -> Option<PathBuf> {
        if let Some(p) = ok(d) {
            return Some(p);
        }
        let mut level = vec![d.to_path_buf()];
        for _ in 0..2 {
            let mut next: Vec<PathBuf> = level.iter().flat_map(|x| std::fs::read_dir(x).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir())).collect();
            next.sort();
            next.reverse();
            if let Some(p) = next.iter().find_map(|x| ok(x)) {
                return Some(p);
            }
            level = next;
        }
        None
    };
    if let Some(d) = chosen.filter(|d| !d.as_os_str().is_empty()) {
        if let Some(p) = search(d) {
            return Some(p);
        }
    }
    if let Some(d) = std::env::var_os("GHIDRA_INSTALL_DIR") {
        if let Some(p) = search(Path::new(&d)) {
            return Some(p);
        }
    }
    let mut bases = vec![PathBuf::from("C:\\"), PathBuf::from("D:\\"), PathBuf::from("C:\\Program Files"), PathBuf::from("C:\\Tools")];
    if let Some(h) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
        for sub in ["", "Downloads", "Desktop", "Documents", "tools"] {
            bases.push(Path::new(&h).join(sub));
        }
    }
    for b in bases {
        for e in std::fs::read_dir(&b).into_iter().flatten().flatten() {
            if e.file_name().to_string_lossy().to_lowercase().starts_with("ghidra") && e.path().is_dir() {
                if let Some(p) = search(&e.path()) {
                    return Some(p);
                }
            }
        }
    }
    None
}

/// A Java 21+ JDK for Ghidra: JAVA_HOME, then the usual install folders (Oracle, Adoptium,
/// Microsoft, Zulu, Corretto) and one bundled next to Ghidra. Newest first.
pub fn find_jdk(ghidra_root: &Path) -> Option<PathBuf> {
    let java = |d: &Path| d.join("bin").join(if cfg!(windows) { "java.exe" } else { "java" }).exists();
    let major = |d: &Path| -> u32 {
        let n = d.file_name().map(|f| f.to_string_lossy().to_lowercase()).unwrap_or_default();
        // jdk-21.0.5, jdk-21.0.5.11-hotspot, zulu21.38…, openjdk-21, jdk21…
        let digits: String = n.trim_start_matches(|c: char| !c.is_ascii_digit()).chars().take_while(|c| c.is_ascii_digit()).collect();
        let mut v = digits.parse().unwrap_or(0);
        if let Ok(rel) = std::fs::read_to_string(d.join("release")) {
            if let Some(line) = rel.lines().find(|l| l.starts_with("JAVA_VERSION=")) {
                let t: String = line.trim_start_matches("JAVA_VERSION=\"").chars().take_while(|c| c.is_ascii_digit()).collect();
                v = t.parse().unwrap_or(v);
            }
        }
        v
    };
    let mut found: Vec<PathBuf> = vec![];
    if let Some(h) = std::env::var_os("JAVA_HOME") {
        found.push(PathBuf::from(h));
    }
    let mut parents = vec![ghidra_root.to_path_buf()];
    for pf in ["C:\\Program Files", "C:\\Program Files (x86)"] {
        for vendor in ["Java", "Eclipse Adoptium", "Eclipse Foundation", "Microsoft", "Zulu", "Amazon Corretto", "BellSoft", "OpenJDK", "AdoptOpenJDK", "Semeru"] {
            parents.push(Path::new(pf).join(vendor));
        }
    }
    if let Some(h) = std::env::var_os("USERPROFILE") {
        parents.push(Path::new(&h).join(".jdks"));
    }
    for d in parents {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            found.push(e.path());
        }
    }
    let mut ok: Vec<(u32, PathBuf)> = found.into_iter().filter(|d| java(d)).map(|d| (major(&d), d)).filter(|(v, _)| *v >= 21 || *v == 0).collect();
    ok.sort_by(|a, b| b.0.cmp(&a.0));
    ok.into_iter().map(|(_, d)| d).next()
}

pub fn study(p: &Project, m: &mut Manifest, r: &Reporter, ghidra_dir: Option<&Path>) -> Result<()> {
    let Some(headless) = find_ghidra(ghidra_dir) else {
        match ghidra_dir.filter(|d| !d.as_os_str().is_empty()) {
            Some(d) => r.log(format!("Ghidra wasn't found in {} (looked for support\\analyzeHeadless.bat there and two folders down). Pick the folder that has \"support\" and \"ghidraRun.bat\" in it.", d.display())),
            None => r.log("Ghidra wasn't found. If it's installed, pick its folder in the box above (for example C:\\ghidra) and run this step again. Otherwise get it from ghidra-sre.org (it needs Java 21)."),
        }
        m.mark(Step::Study, "skipped (Ghidra not found)");
        return Ok(());
    };
    let root = headless.parent().and_then(|x| x.parent()).map(Path::to_path_buf).unwrap_or_default();
    r.log(format!("Using Ghidra in {}", root.display()));
    let jdk = find_jdk(&root);
    match &jdk {
        Some(j) => r.log(format!("Using Java in {}", j.display())),
        None => r.log("No Java 21 found in the usual places; trying the one on PATH. If Ghidra stops with a Java error, install Java 21 (adoptium.net) and run this step again."),
    }
    let scripts = p.tools_dir().join("ghidra_scripts");
    std::fs::create_dir_all(&scripts)?;
    std::fs::write(scripts.join("SkinLabExport.java"), SCRIPT)?;
    // Each DLL once, even when several visualizations live in it.
    let mut dlls: Vec<(String, PathBuf)> = vec![];
    for v in m.visualizations.iter().filter(|v| !v.copied.is_empty()) {
        let f = p.abs(&v.copied);
        match dlls.iter_mut().find(|(_, d)| *d == f) {
            Some((n, _)) => *n = format!("{n} + {}", v.name),
            None => dlls.push((v.name.clone(), f)),
        }
    }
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
        let log_file = out.join("ghidra.log");
        let mut cmd = download::command(&headless);
        if let Some(j) = &jdk {
            cmd.env("JAVA_HOME", j);
            let path = std::env::var_os("PATH").unwrap_or_default();
            let mut paths = vec![j.join("bin")];
            paths.extend(std::env::split_paths(&path));
            if let Ok(joined) = std::env::join_paths(paths) {
                cmd.env("PATH", joined);
            }
        }
        // No keyboard: if Ghidra would ask a question (which Java?) it fails instead of waiting.
        cmd.stdin(std::process::Stdio::null());
        if let Ok(f) = std::fs::File::create(&log_file) {
            if let Ok(f2) = f.try_clone() {
                cmd.stdout(f).stderr(f2);
            }
        }
        let status = cmd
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
            let tail: Vec<String> = std::fs::read_to_string(&log_file).unwrap_or_default().lines().filter(|l| !l.trim().is_empty()).map(String::from).collect();
            r.log(format!("    Ghidra didn't finish on {name}. Last lines of {}:", log_file.display()));
            for l in tail.iter().rev().take(6).rev() {
                r.log(format!("      {l}"));
            }
            m.warnings.push(format!("Ghidra didn't finish on {name}"));
        }
    }
    m.mark(Step::Study, format!("notes for {done} visualization(s) in study\\"));
    Ok(())
}
