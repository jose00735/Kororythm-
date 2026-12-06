//! Step 6 (optional): Ghidra notes on each visualization DLL, to understand how the effects
//! behave before writing new ones for Android. Ghidra's headless analyzer decompiles every
//! function into C-like pseudocode and lists strings and imported functions.
//! The notes are for study: write your own code from what you learn, don't copy theirs.

use crate::download;
use crate::project::*;
use anyhow::{Context, Result};
use std::path::{Path, PathBuf};

const SCRIPT: &str = r#"// Exports decompiled functions, strings, calls and tables. Written by Kororythm SkinLab.
// Arguments: <output folder> [class ids, comma separated]
// A big DLL (the player itself) is exported in focus: only the code around the given
// class ids and around anything named like a visualization, not the whole program.
// @category SkinLab
import ghidra.app.script.GhidraScript;
import ghidra.app.decompiler.*;
import ghidra.program.model.address.*;
import ghidra.program.model.listing.*;
import ghidra.program.model.mem.*;
import ghidra.program.model.symbol.*;
import java.io.*;
import java.util.*;
import java.util.regex.*;

public class SkinLabExport extends GhidraScript {
    FunctionManager fm;
    ReferenceManager rm;
    Memory mem;

    static byte[] guid(String g) {
        String h = g.replaceAll("[^0-9A-Fa-f]", "");
        if (h.length() != 32) return null;
        int[] order = {3, 2, 1, 0, 5, 4, 7, 6, 8, 9, 10, 11, 12, 13, 14, 15};
        byte[] b = new byte[16];
        for (int k = 0; k < 16; k++) b[k] = (byte) Integer.parseInt(h.substring(order[k] * 2, order[k] * 2 + 2), 16);
        return b;
    }

    // Functions whose entry points sit in a table around this address (a vtable, or a
    // {class id, create function} table).
    void tableNear(Address at, int before, int after, Collection<Function> out) {
        int ps = currentProgram.getDefaultPointerSize();
        for (int o = -before; o <= after; o += ps) {
            try {
                Address p = at.add(o);
                long v = ps == 8 ? mem.getLong(p) : (mem.getInt(p) & 0xffffffffL);
                Address t = at.getAddressSpace().getAddress(v);
                Function f = fm.getFunctionAt(t);
                if (f != null) out.add(f);
            } catch (Exception e) { }
        }
    }

    Set<Function> focus(String[] ids, PrintWriter log) throws Exception {
        Set<Function> seeds = new LinkedHashSet<>();
        for (String id : ids) {
            byte[] b = guid(id);
            if (b == null) continue;
            Address a = mem.getMinAddress();
            while (a != null && !monitor.isCancelled()) {
                a = mem.findBytes(a, b, null, true, monitor);
                if (a == null) break;
                log.println("class id " + id + " at " + a);
                for (Reference r : rm.getReferencesTo(a)) {
                    Function f = fm.getFunctionContaining(r.getFromAddress());
                    if (f != null) { seeds.add(f); log.println("  used by " + f.getName(true)); }
                    else tableNear(r.getFromAddress(), 16, 32, seeds);
                }
                tableNear(a.add(16), 0, 16, seeds); // {clsid, create} entries
                a = a.add(1);
            }
        }
        // Visualization classes by name (with Microsoft's symbols the classes keep their names):
        // the Battery engine's shifts and effects, the bars, and anything named like a visualization.
        Pattern named = Pattern.compile("(?i)(bars|wave|battery|spectrum|scope|visuali|effect|ocean|firestorm|plenoptic|shift|shiitake|twirl|swirl|starburst|plane|gradiant|gradient|scribble|jdar|edgetrace|edge|surface|renderdata|palette|transform)");
        for (Function f : fm.getFunctions(true)) {
            if (named.matcher(f.getName(true)).find()) seeds.add(f);
        }
        log.println(seeds.size() + " starting functions");
        // Grow: what they call, and the methods of the objects they build (vtables they reference).
        Set<Function> keep = new LinkedHashSet<>(seeds);
        Set<Function> frontier = new LinkedHashSet<>(seeds);
        for (int depth = 0; depth < 4 && keep.size() < 4000; depth++) {
            Set<Function> next = new LinkedHashSet<>();
            for (Function f : frontier) {
                for (Function g : f.getCalledFunctions(monitor)) if (!g.isExternal() && !g.isThunk()) next.add(g);
                for (Address x : f.getBody().getAddresses(true)) {
                    for (Reference r : rm.getReferencesFrom(x)) {
                        if (r.getReferenceType().isData()) tableNear(r.getToAddress(), 0, 64 * currentProgram.getDefaultPointerSize(), next);
                    }
                }
            }
            next.removeAll(keep);
            keep.addAll(next);
            frontier = next;
            log.println("depth " + (depth + 1) + ": " + keep.size() + " functions");
        }
        return keep;
    }

    @Override
    public void run() throws Exception {
        String[] args = getScriptArgs();
        File dir = new File(args.length > 0 ? args[0] : ".");
        dir.mkdirs();
        fm = currentProgram.getFunctionManager();
        rm = currentProgram.getReferenceManager();
        mem = currentProgram.getMemory();
        Collection<Function> funcs = new ArrayList<>();
        try (PrintWriter log = new PrintWriter(new File(dir, "focus.txt"), "UTF-8")) {
            boolean big = fm.getFunctionCount() > 5000 && args.length > 1;
            if (big) {
                funcs = focus(args[1].split(","), log);
                log.println("big file: exporting " + funcs.size() + " of " + fm.getFunctionCount() + " functions");
            } else {
                funcs = new ArrayList<>();
                for (Function f : fm.getFunctions(true)) funcs.add(f);
                log.println("exporting all " + funcs.size() + " functions");
            }
        }
        DecompInterface d = new DecompInterface();
        d.openProgram(currentProgram);
        try (PrintWriter c = new PrintWriter(new File(dir, "functions.c"), "UTF-8")) {
            for (Function f : funcs) {
                if (monitor.isCancelled()) break;
                DecompileResults r = d.decompileFunction(f, 60, monitor);
                c.println("// " + f.getName(true) + " @ " + f.getEntryPoint());
                c.println(r.decompileCompleted() ? r.getDecompiledFunction().getC() : "// (not decompiled)");
                c.flush();
            }
        }
        d.dispose();
        // Who calls what: finds the drawing code fast (functions calling GDI / Direct3D).
        try (PrintWriter k = new PrintWriter(new File(dir, "calls.txt"), "UTF-8")) {
            for (Function f : funcs) {
                StringBuilder b = new StringBuilder();
                for (Function g : f.getCalledFunctions(monitor)) {
                    if (b.length() > 0) b.append(", ");
                    b.append(g.isExternal() ? g.getParentNamespace().getName() + "!" + g.getName() : g.getName());
                }
                k.println(f.getName(true) + " @ " + f.getEntryPoint() + "\t" + b);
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

/// Runs before Ghidra's analysis: reports the Java memory limit, hands over the debug
/// symbols, and switches off the address-table search that runs out of memory on big DLLs.
const PREPARE: &str = r#"// Prepares the analysis. Written by Kororythm SkinLab.
// Arguments: <pdb file or ->
// @category SkinLab
import ghidra.app.script.GhidraScript;
import ghidra.app.plugin.core.analysis.PdbUniversalAnalyzer;
import java.io.File;

public class SkinLabPrepare extends GhidraScript {
    @Override
    public void run() throws Exception {
        String[] a = getScriptArgs();
        println("SkinLab: Java may use " + (Runtime.getRuntime().maxMemory() >> 20) + " MB");
        if (a.length > 0 && !a[0].equals("-") && new File(a[0]).isFile()) {
            PdbUniversalAnalyzer.setPdbFileOption(currentProgram, new File(a[0]));
            println("SkinLab: using debug symbols " + a[0]);
        } else {
            println("SkinLab: no debug symbols, names will be generic");
        }
        long size = currentProgram.getMemory().getSize();
        if (size > 4L * 1024 * 1024) {
            setAnalysisOption(currentProgram, "Create Address Tables", "false");
            println("SkinLab: big file (" + (size >> 20) + " MB): address-table search switched off");
        }
    }
}
"#;

/// The PDB a DLL was built with, from its CodeView debug record: (file name, id), the id
/// being the GUID then the age in hex, as symbol servers file them.
pub fn pdb_id(b: &[u8]) -> Option<(String, String)> {
    let u16_at = |o: usize| b.get(o..o + 2).map(|x| u16::from_le_bytes([x[0], x[1]]) as usize);
    let u32_at = |o: usize| b.get(o..o + 4).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]) as usize);
    let pe = u32_at(0x3c)?;
    if b.get(pe..pe + 4)? != b"PE\0\0" {
        return None;
    }
    let (nsec, optsize) = (u16_at(pe + 6)?, u16_at(pe + 20)?);
    let opt = pe + 24;
    let dirs = opt + if u16_at(opt)? == 0x20b { 112 } else { 96 };
    let (rva, size) = (u32_at(dirs + 6 * 8)?, u32_at(dirs + 6 * 8 + 4)?);
    let off = |r: usize| {
        (0..nsec).find_map(|i| {
            let h = opt + optsize + i * 40;
            let (vs, va, rs, rp) = (u32_at(h + 8)?, u32_at(h + 12)?, u32_at(h + 16)?, u32_at(h + 20)?);
            (r >= va && r < va + vs.max(rs)).then(|| r - va + rp)
        })
    };
    let dir = off(rva)?;
    for i in 0..size / 28 {
        let e = dir + i * 28;
        if u32_at(e + 12)? != 2 {
            continue; // not CodeView
        }
        let p = u32_at(e + 24)?;
        if b.get(p..p + 4)? != b"RSDS" {
            continue;
        }
        let g = b.get(p + 4..p + 20)?;
        let age = u32_at(p + 20)?;
        let name_end = b[p + 24..].iter().position(|c| *c == 0)? + p + 24;
        let full = String::from_utf8_lossy(&b[p + 24..name_end]).into_owned();
        let name = full.rsplit(['\\', '/']).next().unwrap_or(&full).to_string();
        let id = format!(
            "{:08X}{:04X}{:04X}{}{:X}",
            u32::from_le_bytes([g[0], g[1], g[2], g[3]]),
            u16::from_le_bytes([g[4], g[5]]),
            u16::from_le_bytes([g[6], g[7]]),
            g[8..16].iter().map(|x| format!("{x:02X}")).collect::<String>(),
            age
        );
        return Some((name, id));
    }
    None
}

/// Microsoft's public debug symbols for one of its DLLs (function and class names), from
/// its symbol server, kept in tools\symbols. None when there are none or no internet.
fn symbols(dll: &Path, tools: &Path, r: &Reporter) -> Option<PathBuf> {
    const AGENT: &str = "Microsoft-Symbol-Server/10.0.0.0";
    let b = std::fs::read(dll).ok()?;
    let Some((name, id)) = pdb_id(&b) else {
        r.log("    no debug-symbol record in this DLL");
        return None;
    };
    let dir = tools.join("symbols").join(&name).join(&id);
    let pdb = dir.join(&name);
    let is_pdb = |f: &Path| std::fs::read(f).map(|x| x.starts_with(b"Microsoft C/C++ MSF 7.00")).unwrap_or(false);
    if is_pdb(&pdb) {
        r.log(format!("    debug symbols: {} (already downloaded)", pdb.display()));
        return Some(pdb);
    }
    let base = format!("https://msdl.microsoft.com/download/symbols/{name}/{id}");
    match download::fetch_as(&format!("{base}/{name}"), &pdb, r, &format!("Microsoft's debug symbols for {name}"), AGENT) {
        Ok(()) if is_pdb(&pdb) => return Some(pdb),
        Ok(()) => {}
        Err(e) => r.log(format!("    {e:#}")),
    }
    // The older compressed form: name.pd_ (a cabinet), opened with Windows' expand.exe.
    let packed_name = format!("{}_", &name[..name.len().saturating_sub(1)]);
    let packed = dir.join(&packed_name);
    if download::fetch_as(&format!("{base}/{packed_name}"), &packed, r, &format!("debug symbols {packed_name}"), AGENT).is_ok() {
        let _ = download::command(Path::new("expand.exe")).arg(&packed).arg(&pdb).status();
        if is_pdb(&pdb) {
            return Some(pdb);
        }
    }
    let _ = std::fs::remove_file(&pdb);
    r.log(format!("    Microsoft's server has no debug symbols for {name}: names will be generic"));
    None
}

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

/// Java heap for Ghidra: about 60% of the PC's memory, between 2 and 24 GB.
fn ghidra_heap() -> String {
    let total_gb = physical_memory().map(|b| b as f64 / (1u64 << 30) as f64).unwrap_or(8.0);
    let gb = (total_gb * 0.6).floor().clamp(2.0, 24.0) as u64;
    format!("{gb}G")
}

#[cfg(windows)]
fn physical_memory() -> Option<u64> {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut s = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    unsafe { GlobalMemoryStatusEx(&mut s).ok()? };
    Some(s.ullTotalPhys)
}

#[cfg(not(windows))]
fn physical_memory() -> Option<u64> {
    let info = std::fs::read_to_string("/proc/meminfo").ok()?;
    let kb: u64 = info.lines().find(|l| l.starts_with("MemTotal:"))?.split_whitespace().nth(1)?.parse().ok()?;
    Some(kb * 1024)
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_the_debug_symbol_id() {
        let f = std::path::Path::new("/mnt/user-data/uploads/Kororythm SkinLab/visualizations/bin/mpvis.DLL");
        if let Ok(b) = std::fs::read(f) {
            assert_eq!(super::pdb_id(&b), Some(("mpvis.pdb".into(), "FF680FE34BC34887A879225444E84CE32".into())));
        }
    }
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
    std::fs::write(scripts.join("SkinLabPrepare.java"), PREPARE)?;
    // Each DLL once, even when several visualizations live in it, with their class ids.
    let mut dlls: Vec<(String, PathBuf, Vec<String>)> = vec![];
    for v in m.visualizations.iter().filter(|v| !v.copied.is_empty()) {
        let f = p.abs(&v.copied);
        match dlls.iter_mut().find(|(_, d, _)| *d == f) {
            Some((n, _, ids)) => {
                *n = format!("{n} + {}", v.name);
                ids.push(v.clsid.clone());
            }
            None => dlls.push((v.name.clone(), f, vec![v.clsid.clone()])),
        }
    }
    let heap = ghidra_heap();
    r.log(format!("Ghidra may use up to {heap} of memory"));
    let mut done = 0;
    for (i, (name, dll, ids)) in dlls.iter().enumerate() {
        if r.cancelled() {
            anyhow::bail!("stopped");
        }
        r.progress(i, dlls.len(), format!("Ghidra is analysing {name} (several minutes)"));
        let out = p.out.join("study").join(crate::vis::sanitize(name));
        std::fs::create_dir_all(&out)?;
        let proj = p.tools_dir().join("ghidra_project");
        std::fs::create_dir_all(&proj)?;
        let pdb = symbols(dll, &p.tools_dir(), r);
        let stamp = out.join("done.txt");
        let key = format!("{}\n{}\n{}\n{}", dll.display(), std::fs::metadata(dll).map(|m| m.len()).unwrap_or(0), SCRIPT.len() + PREPARE.len(), pdb.as_ref().map(|p| p.display().to_string()).unwrap_or_default());
        if std::fs::read_to_string(&stamp).ok().as_deref() == Some(key.as_str()) && out.join("functions.c").metadata().map(|m| m.len() > 0).unwrap_or(false) {
            r.log(format!("  {name}: already studied ({})", out.display()));
            done += 1;
            continue;
        }
        let _ = std::fs::remove_file(&stamp);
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
        // Ghidra's launcher reads MAXMEM for the Java heap; the default runs out on wmp.dll.
        cmd.env("MAXMEM", &heap);
        // No keyboard: if Ghidra would ask a question (which Java?) it fails instead of waiting.
        cmd.stdin(std::process::Stdio::null());
        if let Ok(f) = std::fs::File::create(&log_file) {
            if let Ok(f2) = f.try_clone() {
                cmd.stdout(f).stderr(f2);
            }
        }
        r.log(format!("    Ghidra: importing, analysing{}, then exporting the code (a big DLL takes 10+ minutes; you can follow it in {})", if pdb.is_some() { " with Microsoft's names" } else { "" }, log_file.display()));
        let t = std::time::Instant::now();
        let status = cmd
            .arg(&proj).arg("skinlab")
            .arg("-import").arg(dll)
            .arg("-overwrite")
            .arg("-scriptPath").arg(&scripts)
            .arg("-preScript").arg("SkinLabPrepare.java").arg(pdb.as_deref().unwrap_or(Path::new("-")))
            .arg("-postScript").arg("SkinLabExport.java").arg(&out).arg(ids.join(","))
            .arg("-deleteProject")
            .status()
            .context("couldn't start Ghidra")?;
        let log_text = std::fs::read_to_string(&log_file).unwrap_or_default();
        // Our own notes from inside Ghidra (memory limit, symbols, analysis switches).
        for l in log_text.lines().filter(|l| l.contains("SkinLab:")) {
            r.log(format!("    {}", l[l.find("SkinLab:").unwrap() + 9..].trim_end_matches(|c: char| c == ')' || c.is_whitespace()).trim_end_matches("(GhidraScript").trim()));
        }
        r.log(format!("    Ghidra ran for {} min {} s", t.elapsed().as_secs() / 60, t.elapsed().as_secs() % 60));
        if let Ok(f) = std::fs::read_to_string(out.join("focus.txt")) {
            for l in f.lines().filter(|l| l.starts_with("big file") || l.starts_with("exporting all") || l.contains("used by")) {
                r.log(format!("    {}", l.trim()));
            }
        }
        if status.success() && out.join("functions.c").metadata().map(|m| m.len() > 0).unwrap_or(false) {
            done += 1;
            let kb = |f: &str| out.join(f).metadata().map(|m| m.len() / 1024).unwrap_or(0);
            r.log(format!("    wrote functions.c ({} KB of C), calls.txt ({} KB), tables.txt ({} KB), strings.txt ({} KB)", kb("functions.c"), kb("calls.txt"), kb("tables.txt"), kb("strings.txt")));
            let _ = std::fs::write(&stamp, &key);
            r.log(format!("    notes in {}", out.display()));
        } else {
            // The reason, not the Java stack: its ERROR lines, else the last lines.
            let errors: Vec<&str> = log_text.lines().filter(|l| l.starts_with("ERROR")).collect();
            let tail: Vec<&str> = log_text.lines().filter(|l| !l.trim().is_empty()).collect();
            let show = if errors.is_empty() { &tail } else { &errors };
            r.log(format!("    Ghidra didn't finish on {name} (full log: {}):", log_file.display()));
            for l in show.iter().rev().take(4).rev() {
                r.log(format!("      {}", l.chars().take(240).collect::<String>()));
            }
            m.warn(Step::Study, format!("Ghidra didn't finish on {name}"));
        }
    }
    m.mark(Step::Study, format!("notes for {done} visualization(s) in study\\"));
    Ok(())
}
