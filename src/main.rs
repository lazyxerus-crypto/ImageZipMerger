#![cfg_attr(not(test), windows_subsystem = "windows")]
mod data;
mod preview;
use crossbeam_channel::{Receiver, Sender};
use data::*;
use eframe::egui::{self, *};
use preview::Cache;
use std::{
    collections::{HashSet, VecDeque},
    fs,
    path::PathBuf,
};
const MINT: Color32 = Color32::from_rgb(117, 231, 201);
const BASE: Color32 = Color32::from_rgb(16, 20, 29);
const PANEL: Color32 = Color32::from_rgb(27, 34, 46);
const TILE: Color32 = Color32::from_rgb(42, 51, 67);
const DIM: Color32 = Color32::from_rgb(163, 178, 201);
fn main() -> eframe::Result {
    let opt = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_inner_size([1280., 830.])
            .with_min_inner_size([980., 620.])
            .with_drag_and_drop(true)
            .with_icon(eframe::icon_data::from_png_bytes(include_bytes!("../icon.png")).unwrap()),
        ..Default::default()
    };
    eframe::run_native(
        "ImageZipMerger",
        opt,
        Box::new(|cc| Ok(Box::new(App::new(&cc.egui_ctx)))),
    )
}
enum Msg {
    Added(anyhow::Result<Episode>),
    Done,
    Progress(usize, usize),
    Saved(PathBuf, bool, anyhow::Result<(bool, String)>),
}
type Set = HashSet<u64>;
#[derive(Default)]
struct Selection {
    ids: Set,
    focus: u64,
    anchor: u64,
}
impl Selection {
    fn one(&mut self, id: u64) {
        self.focus = id;
        self.anchor = id;
        self.ids = Set::from([id]);
    }
    fn click(&mut self, id: u64, m: Modifiers, list: &[u64]) {
        if m.shift {
            if let (Some(a), Some(b)) = (
                list.iter().position(|i| *i == self.anchor),
                list.iter().position(|i| *i == id),
            ) {
                if !m.ctrl {
                    self.ids.clear()
                }
                self.ids.extend(&list[a.min(b)..=a.max(b)]);
                self.focus = id;
                return;
            }
        }
        if m.ctrl {
            if !self.ids.insert(id) {
                self.ids.remove(&id);
                self.focus = self.ids.iter().next().copied().unwrap_or(0)
            } else {
                self.focus = id
            }
            self.anchor = self.focus
        } else {
            self.one(id)
        }
    }
}
fn reorder<T: Clone>(
    items: &mut [T],
    selected: &Set,
    visible: impl Fn(&T) -> bool,
    key: impl Fn(&T) -> u64,
    target: Option<(u64, bool)>,
    down: bool,
) {
    let mut v: Vec<_> = items.iter().filter(|x| visible(x)).cloned().collect();
    let chosen = |x: &T| selected.contains(&key(x));
    if let Some((id, after)) = target {
        if selected.contains(&id) {
            return;
        }
        let (moved, mut rest): (Vec<_>, Vec<_>) = v.into_iter().partition(chosen);
        let Some(i) = rest.iter().position(|x| key(x) == id) else {
            return;
        };
        rest.splice(i + after as usize..i + after as usize, moved);
        v = rest;
    } else if down {
        for i in (1..v.len()).rev() {
            if chosen(&v[i - 1]) && !chosen(&v[i]) {
                v.swap(i, i - 1)
            }
        }
    } else {
        for i in 1..v.len() {
            if chosen(&v[i]) && !chosen(&v[i - 1]) {
                v.swap(i, i - 1)
            }
        }
    }
    for (dst, src) in items.iter_mut().filter(|x| visible(x)).zip(v) {
        *dst = src
    }
}
struct App {
    eps: Vec<Episode>,
    ep: Selection,
    pg: Selection,
    undo: Vec<(u64, Set)>,
    show: bool,
    land: bool,
    clean: bool,
    cache: Cache,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    busy: bool,
    saving: bool,
    progress: f32,
    logs: VecDeque<(Color32, String)>,
    log_open: bool,
    ep_mode: bool,
    scroll: bool,
    drag: u8,
    cols: usize,
    config: PathBuf,
    first: bool,
    snapshot: (u64, bool, std::sync::Arc<Vec<Page>>),
}
fn panel(c: Color32) -> egui::Frame {
    egui::Frame::new().fill(c).inner_margin(12)
}
fn action(ui: &mut Ui, label: &str) -> bool {
    ui.add(Button::new(label).min_size(vec2(0., 29.))).clicked()
}
impl App {
    fn new(ctx: &Context) -> Self {
        let mut fonts = FontDefinitions::default();
        if let Ok(bytes) = fs::read(r"C:\Windows\Fonts\malgun.ttf") {
            fonts
                .font_data
                .insert("kr".into(), FontData::from_owned(bytes).into());
            for f in fonts.families.values_mut() {
                f.insert(0, "kr".into())
            }
        }
        ctx.set_fonts(fonts);
        ctx.set_theme(Theme::Dark);
        let mut v = Visuals::dark();
        v.panel_fill = PANEL;
        v.window_fill = PANEL;
        v.widgets.inactive.bg_fill = TILE;
        v.widgets.inactive.weak_bg_fill = TILE;
        v.override_text_color = Some(Color32::from_rgb(231, 237, 247));
        v.selection.bg_fill = Color32::from_rgb(39, 93, 89);
        v.selection.stroke = Stroke::new(1_f32, MINT);
        v.widgets.noninteractive.bg_stroke = Stroke::new(1_f32, TILE);
        v.widgets.inactive.fg_stroke.color = Color32::WHITE;
        v.widgets.hovered.weak_bg_fill = Color32::from_rgb(54, 75, 94);
        ctx.set_visuals_of(Theme::Dark, v);
        ctx.all_styles_mut(|s| {
            s.spacing.item_spacing = vec2(7., 7.);
            s.spacing.button_padding = vec2(9., 5.);
            s.text_styles
                .insert(TextStyle::Body, FontId::proportional(15.));
            s.text_styles
                .insert(TextStyle::Button, FontId::proportional(14.));
        });
        let config = PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default())
            .join("ImageZipMerger/rust-settings.txt");
        let cfg = fs::read_to_string(&config).unwrap_or_default();
        let (tx, rx) = crossbeam_channel::unbounded();
        let mut app = Self {
            eps: vec![],
            ep: Default::default(),
            pg: Default::default(),
            undo: vec![],
            show: false,
            land: cfg.contains("land=true"),
            clean: cfg.contains("clean=true"),
            cache: Cache::new(ctx.clone()),
            tx,
            rx,
            busy: false,
            saving: false,
            progress: 0.,
            logs: Default::default(),
            log_open: false,
            ep_mode: false,
            scroll: false,
            drag: 0,
            cols: 1,
            config,
            first: true,
            snapshot: Default::default(),
        };
        app.log(DIM, "ZIP·CBZ 또는 이미지 폴더를 끌어 놓으세요".into());
        app.load(
            std::env::args_os().skip(1).map(PathBuf::from).collect(),
            ctx,
        );
        app
    }
    fn prefs(&self) {
        let _ = fs::create_dir_all(self.config.parent().unwrap());
        let _ = fs::write(
            &self.config,
            format!("land={}\nclean={}", self.land, self.clean),
        );
    }
    fn log(&mut self, c: Color32, s: String) {
        self.logs.push_front((c, s));
        self.logs.truncate(100)
    }
    fn load(&mut self, mut paths: Vec<PathBuf>, ctx: &Context) {
        if paths.is_empty() || self.busy {
            return;
        }
        self.first = true;
        self.ep_mode = false;
        self.busy = true;
        self.log(Color32::LIGHT_BLUE, "목록 불러오는 중…".into());
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            paths.sort_by(|a, b| natural(&name_of(a), &name_of(b)).then(a.cmp(b)));
            for p in paths {
                let res = scan(&p).map_err(|e| anyhow::anyhow!("{} · {e:#}", name_of(&p)));
                let _ = tx.send(Msg::Added(res));
                ctx.request_repaint();
            }
            let _ = tx.send(Msg::Done);
            ctx.request_repaint();
        });
    }
    fn current(&self) -> Option<usize> {
        self.eps.iter().position(|e| e.id == self.ep.focus)
    }
    fn visible(&self) -> Vec<u64> {
        self.current()
            .map(|i| {
                self.eps[i]
                    .pages
                    .iter()
                    .filter(|p| self.show || !p.excluded)
                    .map(|p| p.id)
                    .collect()
            })
            .unwrap_or_default()
    }
    fn reset_page(&mut self) {
        let v = self.visible();
        self.pg = Default::default();
        if let Some(&id) = v.first() {
            self.pg.one(id)
        }
        self.scroll = true
    }
    fn save(&mut self, ctx: &Context) {
        let Some(e) = self.eps.first() else { return };
        let base = if e.path.is_dir() {
            name_of(&e.path)
        } else {
            e.path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        };
        if self.eps.iter().all(|e| e.pages.iter().all(|p| p.excluded)) {
            self.log(Color32::ORANGE, "저장할 이미지가 없습니다.".into());
            return;
        }
        let mut dlg = rfd::FileDialog::new()
            .set_file_name(format!("{base}.zip"))
            .add_filter("ZIP", &["zip"]);
        if let Some(d) = e.path.parent() {
            dlg = dlg.set_directory(d)
        }
        let Some(mut dest) = dlg.save_file() else {
            return;
        };
        if dest
            .extension()
            .is_some_and(|x| !x.eq_ignore_ascii_case("zip") && !x.eq_ignore_ascii_case("cbz"))
        {
            self.log(
                Color32::LIGHT_RED,
                "저장 확장자는 .zip 또는 .cbz만 가능합니다.".into(),
            );
            return;
        }
        if dest.extension().is_none() {
            dest.set_extension("zip");
        }
        let confirm = |msg: &str| {
            rfd::MessageDialog::new()
                .set_title("ZIP 저장 확인")
                .set_description(msg)
                .set_buttons(rfd::MessageButtons::YesNo)
                .show()
                == rfd::MessageDialogResult::Yes
        };
        let prev = if dest.exists() {
            if !confirm(&format!("기존 파일을 덮어쓸까요?\n{}", dest.display())) {
                return;
            }
            match Source::new(&dest) {
                Ok(s) => Some(s),
                Err(e) => {
                    self.log(Color32::LIGHT_RED, e.to_string());
                    return;
                }
            }
        } else {
            None
        };
        if self.clean {
            let count = self
                .eps
                .iter()
                .flat_map(|e| &e.pages)
                .filter(|p| p.excluded)
                .count();
            let prompt=format!("저장이 끝나면 원본 ZIP·CBZ와 폴더에서 불러온 이미지를 휴지통으로 이동합니다.\n저장에서 제외한 이미지 {count}장도 정리 대상입니다. 계속할까요?");
            if !confirm(&prompt) {
                return;
            }
        }
        self.busy = true;
        self.saving = true;
        self.progress = 0.;
        self.log(Color32::LIGHT_BLUE, "ZIP 저장 및 검증 중…".into());
        let eps = self.eps.clone();
        let clean = self.clean;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let res = export(&eps, &dest, prev, clean, |n, total| {
                if n % 10 == 0 || n == total {
                    let _ = tx.send(Msg::Progress(n, total));
                    ctx.request_repaint();
                }
            });
            let _ = tx.send(Msg::Saved(dest, clean, res));
            ctx.request_repaint();
        });
    }
    fn poll(&mut self, ctx: &Context) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Added(Ok(ep)) => {
                    let id = ep.id;
                    self.log(MINT, format!("{} · {}장 추가", ep.name, ep.pages.len()));
                    self.eps.push(ep);
                    if self.first {
                        self.ep.one(id);
                        self.reset_page();
                        self.first = false
                    }
                }
                Msg::Added(Err(e)) => self.log(Color32::LIGHT_RED, e.to_string()),
                Msg::Done => self.busy = false,
                Msg::Progress(n, t) => self.progress = n as f32 / t as f32,
                Msg::Saved(dest, clean, res) => {
                    self.busy = false;
                    self.saving = false;
                    match res {
                        Err(e) => self.log(Color32::LIGHT_RED, format!("저장 실패 · {e:#}")),
                        Ok((orig, msg)) => {
                            if clean || orig {
                                self.eps.clear();
                                self.undo.clear();
                                self.ep = Default::default();
                                self.reset_page();
                                if orig {
                                    self.load(vec![dest], ctx)
                                }
                            }
                            self.log(
                                if msg.contains("실패") {
                                    Color32::ORANGE
                                } else {
                                    MINT
                                },
                                msg,
                            )
                        }
                    }
                }
            }
        }
    }

    fn move_items(&mut self, ep: bool, target: Option<(u64, bool)>, down: bool) {
        if ep {
            reorder(
                &mut self.eps,
                &self.ep.ids,
                |_| true,
                |e| e.id,
                target,
                down,
            )
        } else if let Some(i) = self.current() {
            self.snapshot.0 = 0;
            self.ep_mode = false;
            let show = self.show;
            reorder(
                &mut self.eps[i].pages,
                &self.pg.ids,
                |p| show || !p.excluded,
                |p| p.id,
                target,
                down,
            );
            self.scroll = true
        }
    }
    fn remove(&mut self) {
        self.eps.retain(|e| !self.ep.ids.contains(&e.id));
        self.ep = Default::default();
        if let Some(e) = self.eps.first() {
            self.ep.one(e.id)
        }
        self.reset_page();
        self.undo
            .retain(|(id, _)| self.eps.iter().any(|e| e.id == *id))
    }
    fn exclude(&mut self, off: bool) {
        self.snapshot.0 = 0;
        self.ep_mode = false;
        if let Some(i) = self.current() {
            let idx = self
                .visible()
                .iter()
                .position(|&x| x == self.pg.focus)
                .unwrap_or(0);
            let mut changed = Set::new();
            for p in &mut self.eps[i].pages {
                if self.pg.ids.contains(&p.id) && p.excluded != off {
                    p.excluded = off;
                    changed.insert(p.id);
                }
            }
            if off && !changed.is_empty() {
                self.undo.push((self.ep.focus, changed));
                if !self.show {
                    let ids = self.visible();
                    self.pg = Default::default();
                    if let Some(id) = ids.get(idx).or(ids.last()) {
                        self.pg.one(*id)
                    }
                }
            } else if !off {
                for (_, set) in &mut self.undo {
                    set.retain(|x| !changed.contains(x))
                }
                self.undo.retain(|(_, s)| !s.is_empty())
            }
        }
    }
    fn undo(&mut self) {
        self.snapshot.0 = 0;
        if let Some((id, set)) = self.undo.pop() {
            self.ep.one(id);
            if let Some(i) = self.current() {
                for p in &mut self.eps[i].pages {
                    if set.contains(&p.id) {
                        p.excluded = false
                    }
                }
                self.pg.one(*set.iter().next().unwrap());
                self.pg.ids = set;
                self.scroll = true;
                self.ep_mode = false;
            }
        }
    }
    fn keys(&mut self, ctx: &Context) {
        if ctx.wants_keyboard_input() || self.saving {
            return;
        }
        let m = ctx.input(|i| i.modifiers);
        let key = |k| ctx.input(|i| i.key_pressed(k));
        if !self.busy && m.ctrl && key(Key::S) {
            self.save(ctx);
            return;
        }
        if m.ctrl && key(Key::Z) {
            self.undo();
            return;
        }
        if key(Key::Delete) {
            if self.ep_mode {
                self.remove()
            } else {
                self.exclude(true)
            }
            return;
        }
        if m.alt && (key(Key::ArrowUp) || key(Key::ArrowDown)) {
            self.move_items(self.ep_mode, None, key(Key::ArrowDown));
            return;
        }
        if ![
            Key::ArrowLeft,
            Key::ArrowRight,
            Key::ArrowUp,
            Key::ArrowDown,
            Key::A,
        ]
        .iter()
        .any(|k| key(*k))
        {
            return;
        }
        let ep = self.ep_mode;
        let ids = if ep {
            self.eps.iter().map(|e| e.id).collect()
        } else {
            self.visible()
        };
        if ids.is_empty() {
            return;
        }
        let sel = if ep { &mut self.ep } else { &mut self.pg };
        if m.ctrl && key(Key::A) {
            sel.ids = ids.into_iter().collect();
            return;
        }
        let d = if key(Key::ArrowLeft) {
            -1
        } else if key(Key::ArrowRight) {
            1
        } else if key(Key::ArrowUp) {
            if ep {
                -1
            } else {
                -(self.cols as isize)
            }
        } else if key(Key::ArrowDown) {
            if ep {
                1
            } else {
                self.cols as isize
            }
        } else {
            return;
        };
        let pos = ids.iter().position(|x| *x == sel.focus).unwrap_or(0);
        let to = pos.saturating_add_signed(d).min(ids.len() - 1);
        sel.click(ids[to], m, &ids);
        if ep {
            self.reset_page()
        }
        self.scroll = true
    }
    fn header(&mut self, ui: &mut Ui) {
        ui.horizontal_centered(|ui| {
            ui.label(
                RichText::new("ImageZipMerger")
                    .size(20.)
                    .strong()
                    .color(MINT),
            );
            ui.add_space(12.);
            if action(ui, "＋ ZIP·CBZ 추가") {
                if let Some(p) = rfd::FileDialog::new()
                    .add_filter("ZIP / CBZ", &["zip", "cbz"])
                    .pick_files()
                {
                    self.load(p, ui.ctx())
                }
            }
            if action(ui, "＋ 폴더 추가") {
                if let Some(p) = rfd::FileDialog::new().pick_folders() {
                    self.load(p, ui.ctx())
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add_enabled(
                        !self.eps.is_empty(),
                        Button::new(RichText::new("  ZIP 저장  ").strong().color(BASE))
                            .fill(MINT)
                            .min_size(vec2(110., 34.)),
                    )
                    .clicked()
                {
                    self.save(ui.ctx())
                }
                ui.menu_button(
                    format!("설정 · A4 {}", if self.land { "가로" } else { "세로" }),
                    |ui| {
                        ui.label("표시 방향");
                        for (l, t) in [(false, "A4 세로"), (true, "A4 가로")] {
                            if ui.radio_value(&mut self.land, l, t).changed() {
                                self.prefs();
                                self.scroll = true;
                                ui.close_menu()
                            }
                        }
                        ui.separator();
                        if ui
                            .checkbox(&mut self.clean, "저장 후 원본 휴지통 이동")
                            .changed()
                        {
                            self.prefs()
                        }
                        ui.small("제외한 이미지도 포함됩니다.");
                    },
                );
                if self.clean {
                    ui.colored_label(Color32::ORANGE, "자동 정리 켜짐");
                }
            });
        });
    }
    fn episodes(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("회차").strong().size(18.));
            ui.colored_label(MINT, self.eps.len().to_string());
        });
        ui.add_space(6.);
        let ids: Vec<_> = self.eps.iter().map(|e| e.id).collect();
        let mut target = None;
        ScrollArea::vertical()
            .id_salt("eps")
            .auto_shrink([false, false])
            .max_height((ui.available_height() - 100.).max(80.))
            .show(ui, |ui| {
                for (i, e) in self.eps.iter().enumerate() {
                    let selected = self.ep.ids.contains(&e.id);
                    let r = ui
                        .add_sized(
                            [ui.available_width(), 46.],
                            Button::new(format!(
                                "{:02}   {}   ·  {}",
                                i + 1,
                                e.name,
                                e.pages.iter().filter(|p| !p.excluded).count()
                            ))
                            .truncate()
                            .fill(if selected {
                                Color32::from_rgb(39, 78, 77)
                            } else {
                                TILE
                            })
                            .sense(Sense::click_and_drag()),
                        )
                        .on_hover_text(e.path.display().to_string());
                    if r.clicked() || r.drag_started() {
                        self.ep_mode = true;
                        if r.drag_started() {
                            self.drag = 1;
                            if !selected {
                                self.ep.one(e.id)
                            }
                        } else {
                            self.ep.click(e.id, ui.input(|i| i.modifiers), &ids)
                        }
                        self.pg = Default::default();
                        self.scroll = true;
                    }
                    if self.drag == 1 && r.contains_pointer() {
                        let after = ui.input(|i| {
                            i.pointer
                                .hover_pos()
                                .is_some_and(|p| p.y > r.rect.center().y)
                        });
                        ui.painter().hline(
                            r.rect.x_range(),
                            if after { r.rect.bottom() } else { r.rect.top() },
                            Stroke::new(2_f32, MINT),
                        );
                        if ui.input(|i| i.pointer.any_released()) {
                            target = Some((e.id, after))
                        }
                    }
                }
            });
        if target.is_some() {
            self.move_items(true, target, false)
        }
        if let Some(i) = self.current() {
            if self.pg.focus == 0 && self.scroll {
                self.reset_page()
            }
            ui.add(
                TextEdit::singleline(&mut self.eps[i].name)
                    .hint_text("회차 이름")
                    .desired_width(ui.available_width()),
            );
            ui.horizontal(|ui| {
                if action(ui, "↑") {
                    self.move_items(true, None, false)
                }
                if action(ui, "↓") {
                    self.move_items(true, None, true)
                }
                if action(ui, "회차 빼기") {
                    self.remove()
                }
            });
        }
    }
    fn paint(&mut self, ui: &Ui, r: Rect, p: &Page, big: bool) {
        ui.painter().rect_filled(r, 3., TILE);
        let t = self.cache.get(p, big);
        let failed = matches!(t, Some(None));
        if let Some(tex) = t.flatten().or_else(|| {
            if big {
                self.cache.get(p, false).flatten()
            } else {
                None
            }
        }) {
            let s = tex.size_vec2();
            let area =
                Rect::from_center_size(r.center(), s * (r.width() / s.x).min(r.height() / s.y));
            ui.painter().image(
                tex.id(),
                area,
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                if p.excluded {
                    Color32::from_gray(90)
                } else {
                    Color32::WHITE
                },
            );
        } else {
            ui.painter().text(
                r.center(),
                Align2::CENTER_CENTER,
                if failed { "읽기 실패" } else { "···" },
                FontId::proportional(14.),
                DIM,
            );
        }
        if p.excluded {
            ui.painter().text(
                r.center(),
                Align2::CENTER_CENTER,
                "제외",
                FontId::proportional(16.),
                Color32::LIGHT_RED,
            );
        }
    }
    fn preview(&mut self, ui: &mut Ui, pages: &[Page]) {
        let Some(i) = pages.iter().position(|p| p.id == self.pg.focus) else {
            ui.centered_and_justified(|ui| {
                ui.colored_label(DIM, "페이지를 선택하세요");
            });
            return;
        };
        let p = &pages[i];
        ui.add(Label::new(RichText::new(&p.name).size(16.).strong()).truncate())
            .on_hover_text(&p.name);
        let (area, _) = ui.allocate_exact_size(
            vec2(ui.available_width(), (ui.available_height() - 46.).max(50.)),
            Sense::hover(),
        );
        self.paint(ui, fit(area, self.land), p, true);
        ui.horizontal_centered(|ui| {
            ui.add_space((ui.available_width() / 2. - 83.).max(0.));
            if action(ui, "〈") && i > 0 {
                self.pg.one(pages[i - 1].id);
                self.scroll = true;
                self.ep_mode = false
            }
            ui.label(format!(" {} / {} ", i + 1, pages.len()));
            if action(ui, "〉") && i + 1 < pages.len() {
                self.pg.one(pages[i + 1].id);
                self.scroll = true;
                self.ep_mode = false
            }
        });
    }
    fn grid(&mut self, ui: &mut Ui, pages: &[Page]) {
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(MINT, format!("{} / {}장", self.pg.ids.len(), pages.len()))
                .on_hover_text("선택 / 표시");
            if action(ui, "↑") {
                self.move_items(false, None, false)
            }
            if action(ui, "↓") {
                self.move_items(false, None, true)
            }
            if action(ui, "제외") {
                self.exclude(true)
            }
            if action(ui, "복원") {
                self.exclude(false)
            }
            if action(ui, "삭제 취소") {
                self.undo()
            }
            if ui.checkbox(&mut self.show, "제외 표시").changed() {
                self.reset_page()
            }
        });
        ui.separator();
        if self.snapshot.0 != self.ep.focus || self.snapshot.1 != self.show {
            ui.ctx().request_repaint();
            return;
        }
        if pages.is_empty() {
            ui.centered_and_justified(|ui| {
                ui.colored_label(DIM, "표시할 이미지가 없습니다");
            });
            return;
        }

        let cols = ((ui.available_width() - 12.) / if self.land { 166. } else { 113. })
            .floor()
            .max(1.) as usize;
        self.cols = cols;
        let w = ((ui.available_width() - 12.) / cols as f32 - 12.).max(20.);
        let h = w * if self.land {
            0.70710677
        } else {
            std::f32::consts::SQRT_2
        };
        let mut target = None;
        let mut scroll = ScrollArea::vertical()
            .id_salt(("grid", self.ep.focus))
            .auto_shrink([false, false])
            .drag_to_scroll(false);
        if self.scroll {
            self.scroll = false;
            if let Some(i) = pages.iter().position(|p| p.id == self.pg.focus) {
                let row = (i / cols) as f32;
                let height = h + 36.;
                let id = ui.make_persistent_id(Id::new(("grid", self.ep.focus)));
                let top = egui::scroll_area::State::load(ui.ctx(), id).map_or(0., |s| s.offset.y);
                let bot = top + ui.available_height();
                if row * height < top {
                    scroll = scroll.vertical_scroll_offset(row * height)
                } else if (row + 1.) * height > bot {
                    scroll = scroll.vertical_scroll_offset(
                        ((row + 1.) * height - ui.available_height()).max(0.),
                    )
                }
            }
        }
        scroll.show_rows(ui, h + 29., pages.len().div_ceil(cols), |ui, rows| {
            for row in rows {
                let (area, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), h + 29.), Sense::hover());
                for col in 0..cols {
                    let idx = row * cols + col;
                    let Some(p) = pages.get(idx) else { break };
                    let r = Rect::from_min_size(
                        area.min + vec2(6. + col as f32 * (w + 12.), 4.),
                        vec2(w, h),
                    );
                    let resp = ui
                        .interact(r, ui.id().with(p.id), Sense::click_and_drag())
                        .on_hover_text(&p.name);
                    let selected = self.pg.ids.contains(&p.id);
                    self.paint(ui, r, p, false);
                    if selected || resp.hovered() {
                        ui.painter().rect_stroke(
                            r.expand(2.),
                            3.,
                            Stroke::new(2_f32, if selected { MINT } else { DIM }),
                            StrokeKind::Outside,
                        );
                    }
                    ui.painter().text(
                        r.center_bottom() + vec2(0., 13.),
                        Align2::CENTER_CENTER,
                        format!("{:03}", idx + 1),
                        FontId::proportional(13.),
                        if selected { MINT } else { DIM },
                    );
                    if resp.clicked() || resp.drag_started() {
                        self.ep_mode = false;
                        if resp.drag_started() {
                            self.drag = 2;
                            if !selected {
                                self.pg.one(p.id)
                            }
                        } else {
                            self.pg.click(
                                p.id,
                                ui.input(|i| i.modifiers),
                                &pages.iter().map(|p| p.id).collect::<Vec<_>>(),
                            )
                        }
                        ui.ctx().request_repaint()
                    }
                    if self.drag == 2 && resp.contains_pointer() {
                        let after = ui.input(|i| {
                            i.pointer
                                .hover_pos()
                                .is_some_and(|pos| pos.x > r.center().x)
                        });
                        ui.painter().vline(
                            if after { r.right() + 4. } else { r.left() - 4. },
                            r.y_range(),
                            Stroke::new(3_f32, MINT),
                        );
                        if ui.input(|i| i.pointer.any_released()) {
                            target = Some((p.id, after))
                        }
                    }
                }
            }
        });
        if target.is_some() {
            self.move_items(false, target, false)
        }
    }
}
fn fit(r: Rect, land: bool) -> Rect {
    let ratio = if land {
        std::f32::consts::SQRT_2
    } else {
        0.70710677
    };
    let w = r.width().min(r.height() * ratio);
    Rect::from_center_size(r.center(), vec2(w, w / ratio))
}

impl eframe::App for App {
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        self.poll(ctx);
        self.cache.start(ctx);
        if self.saving && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose)
        }
        let paths = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        self.load(paths, ctx);
        self.keys(ctx);
        let width = ctx.screen_rect().width();
        TopBottomPanel::top("toolbar")
            .exact_height(64.)
            .frame(panel(PANEL))
            .show(ctx, |ui| {
                ui.add_enabled_ui(!self.busy, |ui| self.header(ui));
            });
        TopBottomPanel::bottom("status")
            .frame(panel(PANEL))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if self.busy {
                        ui.spinner();
                    }
                    if self.saving {
                        ui.add(
                            ProgressBar::new(self.progress)
                                .desired_width(100.)
                                .show_percentage(),
                        );
                    }
                    if ui.small_button("기록").clicked() {
                        self.log_open = !self.log_open
                    }
                    if let Some((color, msg)) = self.logs.front() {
                        ui.add(Label::new(RichText::new(msg).color(*color)).truncate())
                            .on_hover_text(msg);
                    }
                });
                if self.log_open {
                    ScrollArea::vertical().max_height(128.).show(ui, |ui| {
                        for (c, s) in &self.logs {
                            ui.colored_label(*c, s);
                        }
                    });
                }
            });
        SidePanel::left("list")
            .default_width(210.)
            .width_range(186. ..=300.)
            .frame(panel(PANEL))
            .show(ctx, |ui| {
                ui.add_enabled_ui(!self.saving, |ui| self.episodes(ui));
            });
        if self.snapshot.0 != self.ep.focus || self.snapshot.1 != self.show {
            let visible: Vec<_> = self
                .current()
                .map(|i| {
                    self.eps[i]
                        .pages
                        .iter()
                        .filter(|p| self.show || !p.excluded)
                        .cloned()
                        .collect()
                })
                .unwrap_or_default();
            self.snapshot = (self.ep.focus, self.show, std::sync::Arc::new(visible));
        }
        let pages = self.snapshot.2.clone();
        SidePanel::right("view")
            .exact_width(width * if self.land { 0.415 } else { 0.36 })
            .resizable(false)
            .frame(panel(BASE))
            .show(ctx, |ui| {
                ui.add_enabled_ui(!self.saving, |ui| self.preview(ui, &pages));
            });
        CentralPanel::default()
            .frame(panel(Color32::from_rgb(21, 27, 38)))
            .show(ctx, |ui| {
                if self.eps.is_empty() {
                    ui.vertical_centered(|ui| {
                        ui.add_space(ui.available_height() * 0.33);
                        ui.label(RichText::new("이미지 모으기").size(24.).color(MINT));
                        ui.add_space(8.);
                        ui.label("ZIP · CBZ 파일이나 폴더를 끌어 놓으세요");
                        ui.colored_label(DIM, "하위 폴더까지 한 회차로 불러옵니다");
                        ui.add_space(20.);
                        if !self.busy
                            && ui
                                .add(
                                    Button::new(RichText::new("ZIP · CBZ 열기").color(BASE))
                                        .fill(MINT)
                                        .min_size(vec2(185., 38.)),
                                )
                                .clicked()
                        {
                            if let Some(p) = rfd::FileDialog::new()
                                .add_filter("ZIP / CBZ", &["zip", "cbz"])
                                .pick_files()
                            {
                                self.load(p, ctx)
                            }
                        }
                        if !self.busy
                            && ui
                                .add(Button::new("폴더 열기").min_size(vec2(185., 38.)))
                                .clicked()
                        {
                            if let Some(p) = rfd::FileDialog::new().pick_folders() {
                                self.load(p, ctx)
                            }
                        }
                    });
                } else {
                    ui.add_enabled_ui(!self.saving, |ui| self.grid(ui, &pages));
                }
            });
        if ctx.input(|i| i.pointer.any_released()) {
            self.drag = 0
        }
        if let Some(i) = pages.iter().position(|p| p.id == self.pg.focus) {
            for j in [i + 1, i.wrapping_sub(1), i + 2] {
                if let Some(p) = pages.get(j) {
                    self.cache.get(p, true);
                }
            }
        }
        self.cache.end();
    }
}
#[cfg(test)]
mod tests;
