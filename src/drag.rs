use super::*;
// While dragging, slot order is only a projection of the original data.
pub struct Drag {
    pub ep: bool,
    pub item: u64,
    pub group: Vec<usize>,
    rest: Vec<usize>,
    ids: Vec<u64>,
    offset: Vec2,
    size: Vec2,
    pub order: Vec<usize>,
    at: Option<usize>,
    grab: usize,
    old: Selection,
    valid: bool,
    mode: bool,
}
impl Drag {
    fn new(
        ep: bool,
        item: u64,
        ids: Vec<u64>,
        selected: &Selection,
        rect: Rect,
        pos: Pos2,
        mode: bool,
    ) -> Self {
        let (group, rest): (Vec<_>, Vec<_>) = (0..ids.len()).partition(|&i| {
            if selected.ids.contains(&item) {
                selected.ids.contains(&ids[i])
            } else {
                ids[i] == item
            }
        });
        let grab = group.iter().position(|&i| ids[i] == item).unwrap();
        Self {
            ep,
            item,
            order: (0..ids.len()).collect(),
            group,
            rest,
            ids,
            grab,
            offset: pos - rect.min,
            size: rect.size(),
            at: None,
            old: selected.clone(),
            valid: false,
            mode,
        }
    }
    pub fn aim(&mut self, slot: Option<usize>) {
        self.valid = slot.is_some();
        if let Some(i) = slot {
            let at = i.saturating_sub(self.grab).min(self.rest.len());
            if self.at == Some(at) {
                return;
            }
            self.at = Some(at);
            self.order.clear();
            self.order.extend_from_slice(&self.rest[..at]);
            self.order.extend_from_slice(&self.group);
            self.order.extend_from_slice(&self.rest[at..]);
        }
    }
    pub fn target(&self) -> Option<(u64, bool)> {
        let at = self.at?;
        if !self.valid || self.rest.is_empty() {
            return None;
        }
        Some(if at == self.rest.len() {
            (self.ids[self.rest[at - 1]], true)
        } else {
            (self.ids[self.rest[at]], false)
        })
    }
}
// Seed the release animation at the held tile, not its pre-drag slot.
pub fn follow(ui: &Ui, id: u64, loc: Pos2, r: Rect, d: &Drag, stride: Vec2) {
    let key = Id::new(("shift", id));
    let pos = if let Some(p) = ui.input(|i| i.pointer.interact_pos()) {
        loc + (p - d.offset - r.min) / stride
    } else {
        loc
    };
    ui.ctx().animate_value_with_time(key.with(0), pos.x, 0.);
    ui.ctx().animate_value_with_time(key.with(1), pos.y, 0.);
}
pub fn gap(ui: &Ui, r: Rect) {
    ui.painter()
        .rect_filled(r, 7., Color32::from_rgb(27, 57, 61));
    ui.painter()
        .rect_stroke(r, 7., Stroke::new(1.5_f32, MINT), StrokeKind::Inside);
}
pub fn smooth(ui: &Ui, id: u64, loc: Pos2) -> Pos2 {
    let key = Id::new(("shift", id));
    let ctx = ui.ctx();
    pos2(
        ctx.animate_value_with_time(key.with(0), loc.x, 0.16),
        ctx.animate_value_with_time(key.with(1), loc.y, 0.16),
    )
}
impl App {
    pub fn begin(&mut self, ep: bool, item: u64, ids: Vec<u64>, rect: Rect, ctx: &Context) {
        if self.drag.is_some() || self.saving || self.busy {
            return;
        }
        let pos = ctx
            .input(|i| i.pointer.press_origin())
            .unwrap_or(rect.center());
        let sel = if ep { &mut self.ep } else { &mut self.pg };
        self.drag = Some(Drag::new(ep, item, ids, sel, rect, pos, self.ep_mode));
        if !sel.ids.contains(&item) {
            sel.one(item)
        }
        self.ep_mode = ep;
        ctx.request_repaint()
    }
    pub fn drag_frame(&mut self, ctx: &Context, pages: &[Page]) {
        let Some(d) = self.drag.as_ref() else {
            ctx.animate_bool_with_time(Id::new("lift"), false, 0.09);
            return;
        };
        let (point, cancel, up) = ctx.input(|i| {
            (
                i.pointer.interact_pos(),
                i.key_pressed(Key::Escape) || !i.focused,
                i.pointer.primary_released() || !i.pointer.primary_down(),
            )
        });
        if cancel || up {
            let d = self.drag.take().unwrap();
            if let Some(target) = d.target().filter(|_| !cancel && point.is_some()) {
                self.move_items(d.ep, Some(target), false);
                if d.ep {
                    self.reset_page()
                }
            } else {
                if d.ep {
                    self.ep = d.old
                } else {
                    self.pg = d.old
                }
                self.ep_mode = d.mode;
            }
            ctx.request_repaint();
            return;
        }
        let Some(pos) = point else { return };
        ctx.set_cursor_icon(CursorIcon::Grabbing);
        let screen = ctx.screen_rect().shrink(12.);
        let painter = ctx.layer_painter(LayerId::new(Order::Tooltip, Id::new("moving")));
        let scale = (1.0 + 0.055 * ctx.animate_bool_with_time(Id::new("lift"), true, 0.09))
            .min(screen.height() / d.size.y);
        let size = d.size * scale;
        let top = (pos - d.offset * scale)
            .max(screen.min)
            .min(screen.max - size);
        let r = Rect::from_min_size(top, size);
        let count = d.group.len();
        let ep = d.ep;
        let item = d.item;
        for i in (1..=5).rev() {
            painter.rect_filled(
                r.expand(i as f32 * 2.).translate(vec2(0., 6.)),
                10.,
                Color32::from_black_alpha(32),
            );
        }
        painter.rect_filled(r, 8., Color32::from_rgb(42, 83, 85));
        if ep {
            if let Some(e) = self.eps.iter().find(|e| e.id == item) {
                let g = painter.layout(
                    format!(
                        "{}  ·  {}장",
                        e.name,
                        e.pages.iter().filter(|p| !p.excluded).count()
                    ),
                    FontId::proportional(15.),
                    Color32::WHITE,
                    r.width() - 16.,
                );
                painter
                    .with_clip_rect(r)
                    .galley(r.min + vec2(8., 8.), g, Color32::WHITE);
            }
        } else if let Some(p) = pages.iter().find(|p| p.id == item) {
            if let Some(Some(t)) = self.cache.get(p, false) {
                let sz = t.size_vec2();
                let fit = sz * (r.width() / sz.x).min(r.height() / sz.y);
                painter.image(
                    t.id(),
                    Rect::from_center_size(r.center(), fit),
                    Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                    Color32::WHITE,
                );
            } else {
                painter.text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    "이동 중",
                    FontId::proportional(14.),
                    Color32::WHITE,
                );
            }
        }
        painter.rect_stroke(r, 7., Stroke::new(2_f32, MINT), StrokeKind::Outside);
        if count > 1 {
            let t = format!("{count}{}", if ep { "개" } else { "장" });
            let badge = Rect::from_min_size(r.right_top() + vec2(-56., -9.), vec2(62., 25.));
            painter.rect_filled(badge, 12., MINT);
            painter.text(
                badge.center(),
                Align2::CENTER_CENTER,
                t,
                FontId::proportional(14.),
                BASE,
            );
        }
    }
}
