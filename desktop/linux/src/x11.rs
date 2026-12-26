//! What winit has no words for: blur, the outline that takes clicks, which window belongs to which, and the pointer.
use x11rb::connection::Connection;
use x11rb::protocol::shape::{ConnectionExt as _, SK, SO};
use x11rb::protocol::xproto::{AtomEnum, ClipOrdering, ConnectionExt as _, KeyButMask, PropMode, Rectangle};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

pub struct X {
    c: RustConnection,
    root: u32,
    blur: u32,
    work: u32,
    state: u32,
    skip: [u32; 2],
    extents: u32,
}

/// How far the outline of a window drawn as an object lies inside it, and how round its corners are:
/// left, top, right, bottom, radius, in the page's pixels. The same numbers as on Windows.
const SHAPES: [(&str, [f64; 5]); 2] = [("pod", [6.0, 6.0, 6.0, 6.0, 34.0]), ("cover", [12.0, 8.0, 12.0, 8.0, 48.0])];

impl X {
    pub fn new() -> Result<X, Box<dyn std::error::Error>> {
        let (c, screen) = x11rb::connect(None)?;
        let root = c.setup().roots[screen].root;
        let atom = |n: &str| -> Result<u32, Box<dyn std::error::Error>> { Ok(c.intern_atom(false, n.as_bytes())?.reply()?.atom) };
        let (blur, work, state) = (atom("_KDE_NET_WM_BLUR_BEHIND_REGION")?, atom("_NET_WORKAREA")?, atom("_NET_WM_STATE")?);
        let skip = [atom("_NET_WM_STATE_SKIP_TASKBAR")?, atom("_NET_WM_STATE_SKIP_PAGER")?];
        let extents = atom("_NET_FRAME_EXTENTS")?;
        Ok(X { root, blur, work, state, skip, extents, c })
    }

    /// Where the pointer is on the whole desktop, and whether the left button is down.
    pub fn pointer(&self) -> Option<(i32, i32, bool)> {
        let p = self.c.query_pointer(self.root).ok()?.reply().ok()?;
        Some((p.root_x.into(), p.root_y.into(), p.mask.contains(KeyButMask::BUTTON1)))
    }

    /// Where the pointer is inside a window.
    pub fn pointer_in(&self, w: u32) -> Option<(i32, i32)> {
        let p = self.c.query_pointer(w).ok()?.reply().ok()?;
        Some((p.win_x.into(), p.win_y.into()))
    }

    /// How wide the window manager's frame around a window is: left, right, top, bottom.
    pub fn frame(&self, w: u32) -> [i32; 4] {
        let read = || {
            let p = self.c.get_property(false, w, self.extents, AtomEnum::CARDINAL, 0, 4).ok()?.reply().ok()?;
            let v: Vec<i32> = p.value32()?.map(|v| v as i32).collect();
            v.try_into().ok()
        };
        read().unwrap_or_default()
    }

    /// Where a window is, with its frame.
    pub fn place(&self, w: u32) -> Option<crate::Rect> {
        let g = self.c.get_geometry(w).ok()?.reply().ok()?;
        let p = self.c.translate_coordinates(w, self.root, 0, 0).ok()?.reply().ok()?;
        let [l, r, t, b] = self.frame(w);
        Some((p.dst_x as i32 - l, p.dst_y as i32 - t, (g.width as i32 + l + r) as u32, (g.height as i32 + t + b) as u32))
    }

    /// The desktop without its panels.
    pub fn work_area(&self) -> Option<(i32, i32, i32, i32)> {
        let p = self.c.get_property(false, self.root, self.work, AtomEnum::CARDINAL, 0, 4).ok()?.reply().ok()?;
        let v: Vec<u32> = p.value32()?.collect();
        (v.len() == 4 && v[2] > 0 && v[3] > 0).then(|| (v[0] as i32, v[1] as i32, v[2] as i32, v[3] as i32))
    }

    /// KWin blurs what is behind the window, as for Plasma's own panels.
    pub fn blur(&self, w: u32, on: bool) {
        // No rectangles: all of it.
        let _ = if on { self.c.change_property32(PropMode::REPLACE, w, self.blur, AtomEnum::CARDINAL, &[]).map(drop) } else { self.c.delete_property(w, self.blur).map(drop) };
        let _ = self.c.flush();
    }

    /// Side windows belong to the layout's own one: above it, minimised with it, and without a taskbar button.
    pub fn belongs(&self, w: u32, to: Option<u32>) {
        if let Some(to) = to {
            let _ = self.c.change_property32(PropMode::REPLACE, w, AtomEnum::WM_TRANSIENT_FOR, AtomEnum::WINDOW, &[to]);
            // Before the window shows, its state is a plain property. Later ones have it already.
            let _ = self.c.change_property32(PropMode::REPLACE, w, self.state, AtomEnum::ATOM, &self.skip);
        }
        let _ = self.c.flush();
    }

    /// Clicks outside the drawn object reach what is behind it.
    pub fn outline(&self, w: u32, name: &str, (_, _, width, height): crate::Rect, scale: f64) {
        let Some((_, s)) = SHAPES.iter().find(|s| s.0 == name) else { return };
        let [l, t, r, b, radius] = s.map(|v| (v * scale).round() as i32);
        let (w0, h0) = (width as i32 - l - r, height as i32 - t - b);
        if w0 <= 2 * radius || h0 <= 2 * radius {
            return;
        }
        let row = |x: i32, y: i32, w: i32, h: i32| Rectangle { x: x as i16, y: y as i16, width: w as u16, height: h as u16 };
        let mut rows = vec![row(l, t + radius, w0, h0 - 2 * radius)];
        for y in 0..radius {
            let up = (radius - y) as f64 - 0.5;
            let inset = radius - ((radius * radius) as f64 - up * up).max(0.0).sqrt().round() as i32;
            rows.push(row(l + inset, t + y, w0 - 2 * inset, 1));
            rows.push(row(l + inset, t + h0 - 1 - y, w0 - 2 * inset, 1));
        }
        let _ = self.c.shape_rectangles(SO::SET, SK::INPUT, ClipOrdering::UNSORTED, w, 0, 0, &rows);
        let _ = self.c.flush();
    }
}
