use crate::data::*;
use anyhow::{ensure, Result};
use eframe::egui::{self, ColorImage, TextureHandle};
use std::{
    collections::HashSet,
    ffi::c_void,
    ptr::null,
    sync::{Arc, Condvar, Mutex, Once},
};
type Ptr = *mut c_void;
#[link(name = "libvips-42", kind = "raw-dylib")]
extern "C" {
    fn vips_init(n: *const i8) -> i32;
    fn vips_thumbnail_buffer(b: *const u8, len: usize, out: *mut Ptr, w: i32, ...) -> i32;
    fn vips_image_write_to_memory(im: Ptr, size: *mut usize) -> *mut u8;
    fn vips_image_get_width(im: Ptr) -> i32;
    fn vips_image_get_height(im: Ptr) -> i32;
    fn vips_image_get_format(im: Ptr) -> i32;
    fn vips_image_get_bands(im: Ptr) -> i32;
    fn vips_error_clear();
    fn vips_cache_set_max(n: i32);
    fn vips_concurrency_set(n: i32);
    fn g_object_unref(i: Ptr);
    fn g_free(i: *mut u8);
}
struct Vips(Ptr);
impl Drop for Vips {
    fn drop(&mut self) {
        unsafe { g_object_unref(self.0) }
    }
}
fn fast(bytes: &[u8], edge: i32) -> Result<ColorImage> {
    static INIT: Once = Once::new();
    unsafe {
        INIT.call_once(|| {
            assert_eq!(vips_init(c"ImageZipMerger".as_ptr()), 0);
            vips_cache_set_max(0);
            vips_concurrency_set(2);
        });
        let mut im = std::ptr::null_mut();
        if vips_thumbnail_buffer(
            bytes.as_ptr(),
            bytes.len(),
            &mut im,
            edge,
            c"height".as_ptr(),
            edge,
            c"size".as_ptr(),
            2i32,
            null::<i8>(),
        ) != 0
        {
            vips_error_clear();
            anyhow::bail!("미리보기 디코딩 실패")
        }
        let _guard = Vips(im);
        let w = vips_image_get_width(im) as usize;
        let h = vips_image_get_height(im) as usize;
        let bands = vips_image_get_bands(im) as usize;
        ensure!(
            w > 0
                && h > 0
                && w <= edge as usize
                && h <= edge as usize
                && vips_image_get_format(im) == 0
                && (1..=4).contains(&bands),
            "픽셀 형식 오류"
        );
        let mut len = 0;
        let data = vips_image_write_to_memory(im, &mut len);
        ensure!(!data.is_null(), "디코딩 실패");
        if len != w * h * bands {
            g_free(data);
            anyhow::bail!("픽셀 길이 오류")
        }
        // The encoded buffer stays alive until libvips has materialized the pixels.
        let raw = std::slice::from_raw_parts(data, len);
        let result = match bands {
            1 => ColorImage::from_gray([w, h], raw),
            2 => ColorImage::from_rgba_unmultiplied(
                [w, h],
                &raw.chunks_exact(2)
                    .flat_map(|x| [x[0], x[0], x[0], x[1]])
                    .collect::<Vec<_>>(),
            ),
            3 => ColorImage::from_rgb([w, h], raw),
            _ => ColorImage::from_rgba_unmultiplied([w, h], raw),
        };
        g_free(data);
        Ok(result)
    }
}
pub fn decode(rd: &mut Reader, p: &Page, big: bool) -> Result<ColorImage> {
    let mut buf = Vec::new();
    rd.copy(p, &mut buf, 256 << 20)?;
    let edge = if big { 1600 } else { 256 };
    fast(&buf, edge).or_else(|_| {
        let img = image::load_from_memory(&buf)?;
        let img = if img.width().max(img.height()) > edge as u32 {
            img.thumbnail(edge as u32, edge as u32)
        } else {
            img
        }
        .into_rgba8();
        Ok(ColorImage::from_rgba_unmultiplied(
            [img.width() as usize, img.height() as usize],
            &img,
        ))
    })
}
type Key = (u64, bool);
#[derive(Default)]
struct Queue {
    jobs: Vec<(Key, Page)>,
    pending: HashSet<Key>,
    quit: bool,
}
type Shared = Arc<(Mutex<Queue>, Condvar)>;
pub struct Cache {
    q: Shared,
    rx: crossbeam_channel::Receiver<(Key, Result<ColorImage>)>,
    textures: lru::LruCache<Key, Option<TextureHandle>>,
    bytes: usize,
    pub want: Vec<(Key, Page)>,
}
impl Cache {
    pub fn new(ctx: egui::Context) -> Self {
        let q: Shared = Default::default();
        let (tx, rx) = crossbeam_channel::bounded(6);
        for _ in 0..3 {
            let q = q.clone();
            let tx = tx.clone();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let mut rd = Reader::default();
                loop {
                    let (k, p) = {
                        let mut g = q.0.lock().unwrap();
                        while g.jobs.is_empty() && !g.quit {
                            let (guard, timeout) =
                                q.1.wait_timeout(g, std::time::Duration::from_secs(2))
                                    .unwrap();
                            g = guard;
                            if timeout.timed_out() {
                                rd = Reader::default()
                            }
                        }
                        if g.quit {
                            return;
                        }
                        let job = g.jobs.pop().unwrap();
                        g.pending.insert(job.0);
                        job
                    };
                    let result = decode(&mut rd, &p, k.1);
                    if tx.send((k, result)).is_err() {
                        break;
                    }
                    ctx.request_repaint()
                }
            });
        }
        Self {
            q,
            rx,
            textures: lru::LruCache::unbounded(),
            bytes: 0,
            want: vec![],
        }
    }
    pub fn start(&mut self, ctx: &egui::Context) {
        while let Ok((key, res)) = self.rx.try_recv() {
            self.q.0.lock().unwrap().pending.remove(&key);
            let tex = res.ok().map(|im| {
                self.bytes += im.pixels.len() * 4;
                ctx.load_texture(format!("{key:?}"), im, egui::TextureOptions::LINEAR)
            });
            self.textures.put(key, tex);
            while self.bytes > 192 * 1024 * 1024 || self.textures.len() > 2500 {
                if let Some((_, Some(t))) = self.textures.pop_lru() {
                    self.bytes -= t.size()[0] * t.size()[1] * 4
                }
            }
        }
        self.want.clear()
    }
    pub fn get(&mut self, p: &Page, big: bool) -> Option<Option<TextureHandle>> {
        let k = (p.id, big);
        if let Some(t) = self.textures.get(&k) {
            return Some(t.clone());
        }
        self.want.push((k, p.clone()));
        None
    }
    pub fn end(&mut self) {
        let mut g = self.q.0.lock().unwrap();
        g.jobs.clear();
        for (k, p) in self.want.drain(..).rev() {
            if !g.pending.contains(&k) {
                g.jobs.push((k, p))
            }
        }
        self.q.1.notify_all();
    }
}
impl Drop for Cache {
    fn drop(&mut self) {
        self.q.0.lock().unwrap().quit = true;
        self.q.1.notify_all()
    }
}
