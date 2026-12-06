//! `skinlab host-vis`: loads one visualization DLL like Windows Media Player does and
//! records its presets frame by frame. Runs in its own process (see vis.rs).
//!
//! Plain plug-ins draw with GDI: each frame they get the music levels and a device context
//! (IWMPEffects::Render), which here is an off-screen bitmap. Window-only plug-ins (they
//! draw with DirectX into a window of their own, IWMPEffects2) get a real window on screen,
//! which is captured after each frame.

#[cfg(not(windows))]
pub fn run(_args: &[String]) -> anyhow::Result<()> {
    anyhow::bail!("hosting visualizations needs Windows")
}

#[cfg(windows)]
pub use win::run;

#[cfg(windows)]
mod win {
    use crate::signal::Audio;
    use anyhow::{Context, Result, bail};
    use std::ffi::c_void;
    use std::path::PathBuf;
    use windows::Win32::Foundation::*;
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::Media::MediaPlayer::*;
    use windows::Win32::System::Com::*;
    use windows::Win32::System::LibraryLoader::*;
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::core::{BSTR, GUID, HRESULT, HSTRING, Interface, PCWSTR, s, w};

    struct Args {
        dlls: Vec<PathBuf>,
        clsid: String,
        out: PathBuf,
        seconds: f32,
        w: i32,
        h: i32,
        deps: Option<PathBuf>,
        song: Option<PathBuf>,
        /// "wmp.dll:4d6233": a built-in visualization is made by calling this function of
        /// that DLL (found in its class table), not through DllGetClassObject.
        creator: Option<(String, usize)>,
    }

    fn parse(a: &[String]) -> Result<Args> {
        let get = |k: &str| a.iter().position(|x| x == k).and_then(|i| a.get(i + 1)).cloned();
        let size = get("--size").unwrap_or("1280x720".into());
        let (w, h) = size.split_once('x').context("--size WxH")?;
        Ok(Args {
            dlls: a.windows(2).filter(|w| w[0] == "--dll").map(|w| PathBuf::from(&w[1])).collect(),
            clsid: get("--clsid").context("--clsid")?,
            out: get("--out").context("--out")?.into(),
            seconds: get("--seconds").and_then(|s| s.parse().ok()).unwrap_or(8.0),
            w: w.parse()?,
            h: h.parse()?,
            deps: get("--deps").map(PathBuf::from),
            song: get("--song").map(PathBuf::from),
            creator: get("--creator").and_then(|c| {
                let (f, rva) = c.rsplit_once(':')?;
                Some((f.to_lowercase(), usize::from_str_radix(rva, 16).ok()?))
            }),
        })
    }

    /// Loads a Windows 7 plug-in without mixing in Windows 7's own system files: the
    /// plug-in goes into a private folder with only the Windows 7 DLLs it needs that this
    /// Windows doesn't have (found by walking the import tables); everything else comes
    /// from this Windows. On failure, says which file wouldn't load.
    unsafe fn load_private(dll: &std::path::Path, win7: Option<&std::path::Path>, out: &std::path::Path) -> Result<HMODULE> {
        let stem = dll.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let private = out.join("_dlls").join(&stem);
        let _ = std::fs::remove_dir_all(&private);
        std::fs::create_dir_all(&private)?;
        let main = private.join(dll.file_name().unwrap());
        std::fs::copy(dll, &main)?;
        let mut seen: Vec<String> = vec![];
        let mut copied: Vec<PathBuf> = vec![];
        let mut missing: Vec<String> = vec![];
        let mut queue = vec![main.clone()];
        while let Some(f) = queue.pop() {
            let bytes = std::fs::read(&f).unwrap_or_default();
            for name in crate::vis::imports_of(&bytes) {
                let low = name.to_lowercase();
                if seen.contains(&low) {
                    continue;
                }
                seen.push(low.clone());
                if low.starts_with("api-ms-") || low.starts_with("ext-ms-") {
                    continue;
                }
                // This Windows has it: use that one.
                if LoadLibraryExW(&HSTRING::from(name.as_str()), None, LOAD_LIBRARY_SEARCH_SYSTEM32).is_ok() {
                    continue;
                }
                match win7.and_then(|d| crate::project::find_ci(d, &name)) {
                    Some(src) => {
                        let to = private.join(src.file_name().unwrap());
                        std::fs::copy(&src, &to)?;
                        println!("note uses {} from Windows 7", src.file_name().unwrap().to_string_lossy());
                        copied.push(to.clone());
                        queue.push(to);
                    }
                    None => missing.push(name),
                }
            }
        }
        let flags = LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS;
        match LoadLibraryExW(&HSTRING::from(main.as_os_str()), None, flags) {
            Ok(l) => Ok(l),
            Err(e) => {
                let mut why = e.message().to_string();
                // Which one is it? Try the Windows 7 helpers alone, the deepest first.
                for c in copied.iter().rev() {
                    if let Err(e2) = LoadLibraryExW(&HSTRING::from(c.as_os_str()), None, flags) {
                        why = format!("{} won't load: {}", c.file_name().unwrap().to_string_lossy(), e2.message());
                        break;
                    }
                }
                if !missing.is_empty() {
                    why = format!("{why}; not found anywhere: {}", missing.join(", "));
                }
                bail!("{why}")
            }
        }
    }

    type GetClassObject = unsafe extern "system" fn(*const GUID, *const GUID, *mut *mut c_void) -> HRESULT;

    const EFFECT_WINDOWEDONLY: u32 = 0x0000_0008;
    const FPS: f32 = 30.0;

    pub fn run(argv: &[String]) -> Result<()> {
        let a = parse(argv)?;
        let audio = match &a.song {
            Some(p) => Audio::from_file(p, 30.0, a.seconds).or_else(|_| Audio::from_file(p, 0.0, a.seconds))?,
            None => Audio::test_beat(a.seconds),
        };
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
            let clsid = GUID::try_from(a.clsid.trim_matches(['{', '}'])).map_err(|_| anyhow::anyhow!("bad CLSID {}", a.clsid))?;
            if a.dlls.is_empty() {
                bail!("--dll is missing");
            }
            let mut fx: Option<IWMPEffects> = None;
            let mut tried = vec![];
            for dll in &a.dlls {
                let short = dll.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
                let me32 = cfg!(target_pointer_width = "32");
                if crate::vis::is_32bit(dll) != me32 {
                    tried.push(format!("{short} is {}-bit (this recorder is {}-bit)", if me32 { 64 } else { 32 }, if me32 { 32 } else { 64 }));
                    continue;
                }
                println!("note loading {short} ({} KB)…", std::fs::metadata(dll).map(|m| m.len() / 1024).unwrap_or(0));
                let lib = match load_private(dll, a.deps.as_deref(), &a.out) {
                    Ok(l) => l,
                    Err(e) => {
                        tried.push(format!("{short} doesn't load on this Windows ({e})"));
                        continue;
                    }
                };
                println!("note {short} loaded at {:#x}", lib.0 as usize);
                // Built into the player: call its own create function directly.
                if let Some((file, rva)) = a.creator.as_ref().filter(|(f, _)| f.eq_ignore_ascii_case(&short)) {
                    let _ = file;
                    type Create = unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT;
                    let create: Create = std::mem::transmute(lib.0 as usize + rva);
                    println!("note calling {short}'s own create function at +{rva:#x}…");
                    let mut p: *mut c_void = std::ptr::null_mut();
                    let hr = create(std::ptr::null_mut(), &IWMPEffects::IID, &mut p);
                    if hr.is_ok() && !p.is_null() {
                        println!("note made by {short}");
                        println!("note the player's built-in visualization started (no Media Player needed)");
                        fx = Some(IWMPEffects::from_raw(p));
                        break;
                    }
                    tried.push(format!("{short}'s create function said {hr:?} ({})", hr.message()));
                    continue;
                }
                let Some(proc) = GetProcAddress(lib, s!("DllGetClassObject")) else {
                    tried.push(format!("{short} isn't a COM DLL"));
                    continue;
                };
                let get: GetClassObject = std::mem::transmute(proc);
                let mut cf: *mut c_void = std::ptr::null_mut();
                if get(&clsid, &IClassFactory::IID, &mut cf).is_ok() && !cf.is_null() {
                    let cf = IClassFactory::from_raw(cf);
                    match cf.CreateInstance::<_, IWMPEffects>(None) {
                        Ok(f) => {
                            println!("note made by {short}");
                            fx = Some(f);
                            break;
                        }
                        Err(e) => tried.push(format!("{short} made the class but it didn't start ({})", e.message())),
                    }
                    continue;
                }
                tried.push(format!("{short} doesn't make this class"));
            }
            let Some(fx) = fx else {
                bail!("{}", tried.join("; "));
            };
            let _ = fx.MediaInfo(2, audio.rate as i32, &BSTR::from("Kororythm SkinLab"));
            let mut caps = 0u32;
            let _ = fx.GetCapabilities(&mut caps);
            let mut count = 0i32;
            fx.GetPresetCount(&mut count)?;
            let windowed = caps & EFFECT_WINDOWEDONLY != 0;
            println!("note {} preset(s), {}", count, if windowed { "draws in its own window (it will show on screen while it records)" } else { "draws off-screen" });
            for p in 0..count.max(1) {
                let mut title = BSTR::new();
                let _ = fx.GetPresetTitle(p, &mut title);
                let title = if title.is_empty() { format!("Preset {}", p + 1) } else { title.to_string() };
                println!("preset {title}");
                println!("note preset {} of {}: {} frames at {}x{}", p + 1, count.max(1), (a.seconds * FPS) as u32, a.w, a.h);
                fx.SetCurrentPreset(p)?;
                let dir = a.out.join(format!("{p:02}"));
                std::fs::create_dir_all(&dir)?;
                if windowed {
                    record_windowed(&fx, &a, &audio, &dir)?;
                } else {
                    record_gdi(&fx, &a, &audio, &dir)?;
                }
            }
        }
        Ok(())
    }

    fn levels(audio: &Audio, t: f32) -> TimedLevel {
        let (wave, freq) = audio.levels(t);
        let mut l = TimedLevel::default();
        l.frequency[..1024].copy_from_slice(&freq[0]);
        l.frequency[1024..].copy_from_slice(&freq[1]);
        l.waveform[..1024].copy_from_slice(&wave[0]);
        l.waveform[1024..].copy_from_slice(&wave[1]);
        l.state = 2; // playing
        l.timeStamp = (t as f64 * 10_000_000.0) as i64;
        l
    }

    fn save_bgra(bits: &[u8], w: i32, h: i32, file: &std::path::Path) -> Result<()> {
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        for (i, px) in bits.chunks_exact(4).take((w * h) as usize).enumerate() {
            rgba[i * 4] = px[2];
            rgba[i * 4 + 1] = px[1];
            rgba[i * 4 + 2] = px[0];
            rgba[i * 4 + 3] = 255;
        }
        image::RgbaImage::from_raw(w as u32, h as u32, rgba).context("frame")?.save(file)?;
        Ok(())
    }

    unsafe fn record_gdi(fx: &IWMPEffects, a: &Args, audio: &Audio, dir: &std::path::Path) -> Result<()> {
        unsafe {
            let dc = CreateCompatibleDC(None);
            let mut bmi = BITMAPINFO::default();
            bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = a.w;
            bmi.bmiHeader.biHeight = -a.h; // top-down
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            let mut bits: *mut c_void = std::ptr::null_mut();
            let bmp = CreateDIBSection(Some(dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0)?;
            let old = SelectObject(dc, bmp.into());
            let len = (a.w * a.h * 4) as usize;
            let frames = (a.seconds * FPS) as usize;
            for f in 0..frames {
                let mut lv = levels(audio, f as f32 / FPS);
                let mut rc = RECT { left: 0, top: 0, right: a.w, bottom: a.h };
                // Some plug-ins paint over the last frame (trails), so the bitmap is kept.
                fx.Render(&mut lv, dc, &mut rc).ok();
                let _ = GdiFlush();
                let slice = std::slice::from_raw_parts(bits as *const u8, len);
                save_bgra(slice, a.w, a.h, &dir.join(format!("frame_{f:05}.png")))?;
            }
            SelectObject(dc, old);
            let _ = DeleteObject(bmp.into());
            let _ = DeleteDC(dc);
        }
        Ok(())
    }

    unsafe extern "system" fn wndproc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        unsafe { DefWindowProcW(h, m, w, l) }
    }

    unsafe fn record_windowed(fx: &IWMPEffects, a: &Args, audio: &Audio, dir: &std::path::Path) -> Result<()> {
        unsafe {
            let fx2: IWMPEffects2 = fx.cast().context("window-only plug-in without IWMPEffects2")?;
            let inst = GetModuleHandleW(None)?;
            let cls = w!("SkinLabVis");
            let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: inst.into(), lpszClassName: cls, ..Default::default() };
            RegisterClassW(&wc);
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST, cls, w!("Kororythm SkinLab — recording"), WS_POPUP | WS_VISIBLE,
                40, 40, a.w, a.h, None, None, Some(inst.into()), None,
            )?;
            fx2.Create(hwnd).context("the plug-in couldn't open its window")?;
            let frames = (a.seconds * FPS) as usize;
            let wdc = GetDC(Some(hwnd));
            let mem = CreateCompatibleDC(Some(wdc));
            let mut bmi = BITMAPINFO::default();
            bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = a.w;
            bmi.bmiHeader.biHeight = -a.h;
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            let mut bits: *mut c_void = std::ptr::null_mut();
            let bmp = CreateDIBSection(Some(mem), &bmi, DIB_RGB_COLORS, &mut bits, None, 0)?;
            let old = SelectObject(mem, bmp.into());
            let len = (a.w * a.h * 4) as usize;
            for f in 0..frames {
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                let mut lv = levels(audio, f as f32 / FPS);
                fx2.RenderWindowed(&mut lv, false).ok();
                std::thread::sleep(std::time::Duration::from_millis(15));
                // read back what's on screen in the window
                let _ = BitBlt(mem, 0, 0, a.w, a.h, Some(wdc), 0, 0, SRCCOPY | CAPTUREBLT);
                let _ = GdiFlush();
                let slice = std::slice::from_raw_parts(bits as *const u8, len);
                save_bgra(slice, a.w, a.h, &dir.join(format!("frame_{f:05}.png")))?;
            }
            let _ = fx2.Destroy();
            SelectObject(mem, old);
            let _ = DeleteObject(bmp.into());
            let _ = DeleteDC(mem);
            ReleaseDC(Some(hwnd), wdc);
            let _ = DestroyWindow(hwnd);
            let _: PCWSTR = cls;
        }
        if !dir.join("frame_00000.png").exists() {
            bail!("nothing was drawn");
        }
        Ok(())
    }
}
