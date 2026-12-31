use super::*;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    io::Write,
    path::Path,
    time::{Duration, Instant},
};
use windows_sys::Win32::{Foundation::RECT, Graphics::Gdi::*, UI::WindowsAndMessaging::*};
pub struct Prefs {
    pub dirs: [PathBuf; 3],
    pub wheel: u32,
    pub left: f32,
    pub right: f32,
    pub zones: [Rect; 2],
    window: Option<[i32; 5]>,
    restore: bool,
    last: String,
    dirty: Option<Instant>,
}
pub fn value<'a>(text: &'a str, k: &str) -> &'a str {
    text.lines()
        .filter_map(|l| l.split_once('='))
        .find(|(name, _)| *name == k)
        .map_or("", |(_, v)| v)
}
pub fn existing(p: &Path) -> Option<PathBuf> {
    p.ancestors().find(|d| d.is_dir()).map(PathBuf::from)
}
impl Prefs {
    pub fn read(text: &str) -> Self {
        let width = |k, default| {
            value(text, k)
                .parse::<f32>()
                .ok()
                .filter(|n| n.is_finite() && *n > 0.)
                .unwrap_or(default)
        };
        let window = value(text, "window")
            .split(',')
            .map(str::parse::<i32>)
            .collect::<Result<Vec<_>, _>>()
            .ok()
            .and_then(|v| v.try_into().ok());
        Self {
            dirs: ["archives", "folders", "output"].map(|k| PathBuf::from(value(text, k))),
            wheel: value(text, "wheel").parse::<u32>().unwrap_or(2).clamp(1, 5),
            left: width("left", 210.),
            right: width("right", 0.),
            zones: [Rect::NOTHING; 2],
            window,
            restore: true,
            last: text.to_owned(),
            dirty: None,
        }
    }
    pub fn dialog(&self, index: usize, fallback: Option<&Path>) -> rfd::FileDialog {
        let dlg = rfd::FileDialog::new();
        if let Some(d) = existing(&self.dirs[index]).or_else(|| fallback.and_then(existing)) {
            dlg.set_directory(d)
        } else {
            dlg
        }
    }
    pub fn wheel_input(&self, mut pos: Option<Pos2>, events: &mut [Event]) {
        for e in events {
            match e {
                Event::PointerMoved(p) => pos = Some(*p),
                Event::PointerGone => pos = None,
                Event::MouseWheel {
                    unit: MouseWheelUnit::Line,
                    delta,
                    modifiers,
                } if modifiers.is_none()
                    && pos.is_some_and(|p| self.zones.iter().any(|z| z.contains(p))) =>
                {
                    delta.y *= self.wheel as f32
                }
                _ => {}
            }
        }
    }
    pub fn placement(&mut self, frame: &eframe::Frame) {
        let Ok(handle) = frame.window_handle() else {
            return;
        };
        let RawWindowHandle::Win32(win) = handle.as_raw() else {
            return;
        };
        let hwnd = win.hwnd.get() as *mut _;
        let mut wp = WINDOWPLACEMENT {
            length: std::mem::size_of::<WINDOWPLACEMENT>() as _,
            ..Default::default()
        };
        // Use the normal restore rectangle even when the window is maximized.
        unsafe {
            if GetWindowPlacement(hwnd, &mut wp) == 0 {
                return;
            }
            if std::mem::take(&mut self.restore) {
                if let Some([x, y, w, h, max]) = self.window {
                    if (300..=65536).contains(&w) && (240..=65536).contains(&h) {
                        let r = RECT {
                            left: x,
                            top: y,
                            right: x.saturating_add(w),
                            bottom: y.saturating_add(h),
                        };
                        let mut info = MONITORINFO {
                            cbSize: std::mem::size_of::<MONITORINFO>() as _,
                            ..Default::default()
                        };
                        if GetMonitorInfoW(MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST), &mut info)
                            != 0
                        {
                            let m = info.rcWork;
                            let w = w.min(m.right - m.left);
                            let h = h.min(m.bottom - m.top);
                            let x = x.clamp(m.left, m.right - w);
                            let y = y.clamp(m.top, m.bottom - h);
                            wp.rcNormalPosition = RECT {
                                left: x,
                                top: y,
                                right: x + w,
                                bottom: y + h,
                            };
                            wp.showCmd = if max == 1 {
                                SW_SHOWMAXIMIZED
                            } else {
                                SW_SHOWNORMAL
                            } as u32;
                            SetWindowPlacement(hwnd, &wp);
                            return;
                        }
                    }
                }
            }
            if IsIconic(hwnd) == 0 {
                let r = wp.rcNormalPosition;
                self.window = Some([
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    (IsZoomed(hwnd) != 0) as i32,
                ]);
            }
        }
    }
}
impl App {
    pub fn pick(&mut self, folder: bool, ctx: &Context) {
        let idx = folder as usize;
        let dlg = self.settings.dialog(idx, None);
        let paths = if folder {
            dlg.pick_folders()
        } else {
            dlg.add_filter("ZIP / CBZ", &["zip", "cbz"]).pick_files()
        };
        if let Some(batch) = paths {
            if let Some(p) = batch.first() {
                self.settings.dirs[idx] = if folder {
                    p.clone()
                } else {
                    p.parent().unwrap_or(p).to_owned()
                };
                self.prefs();
            }
            self.load(batch, ctx)
        }
    }
    fn config_text(&self) -> String {
        let p = &self.settings;
        let window = p
            .window
            .map(|v| v.map(|n| n.to_string()).join(","))
            .unwrap_or_default();
        format!("land={}\nclean={}\nshow={}\nlog={}\nwheel={}\nleft={}\nright={}\narchives={}\nfolders={}\noutput={}\nwindow={window}\n",self.land,self.clean,self.show,self.log_open,p.wheel,p.left,p.right,p.dirs[0].display(),p.dirs[1].display(),p.dirs[2].display())
    }
    pub fn prefs(&mut self) {
        self.sync_settings(None)
    }
    pub fn sync_settings(&mut self, ctx: Option<&Context>) {
        let text = self.config_text();
        let s = &mut self.settings;
        if text == s.last {
            return;
        }
        if let Some(ctx) = ctx {
            if s.dirty.get_or_insert_with(Instant::now).elapsed() < Duration::from_millis(400) {
                ctx.request_repaint_after(Duration::from_millis(420));
                return;
            }
        }
        s.dirty = None;
        let result = (|| -> anyhow::Result<()> {
            let dir = self.config.parent().unwrap();
            fs::create_dir_all(dir)?;
            let mut f = tempfile::NamedTempFile::new_in(dir)?;
            f.write_all(text.as_bytes())?;
            f.persist(&self.config)?;
            Ok(())
        })();
        s.last = text;
        if let Err(err) = result {
            self.log(Color32::ORANGE, format!("설정 저장 실패 · {err}"))
        }
    }
}
