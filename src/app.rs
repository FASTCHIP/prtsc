//! Frozen desktop and one ordered annotation history for both display and export.
use crate::{
    actions,
    capture::{Capture, Monitor},
    config::{Config, SaveMode},
    desktop::Notice,
    editor::{self, Ann},
    i18n::Locale,
    ui::{self, Bar, Cmd, Tool, ACCENT, BUTTONS, GLYPH, PANEL},
};
use egui::{
    pos2, vec2, Color32, ColorImage, Context, CursorIcon, Event, Key, Pos2, Rect, Stroke,
    StrokeKind, TextureHandle, TextureOptions, ViewportCommand,
};
use std::path::PathBuf;
#[derive(Clone, Copy)]
enum Drag {
    New(Pos2),
    Move(Pos2, Rect),
    Handle(usize, Rect),
    Draw,
}
/// Stable identity of one annotation.
///
/// Journal entries name annotations by id and never by index. A delete in the
/// middle of `anns` shifts the index of everything after it, so an index
/// recorded by an earlier `Move` would slide the wrong shape — and the undo of
/// a delete has to put the annotation back at *its* z-position, not on top.
type AnnId = u64;

/// One style field: which property a command or a step writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Color,
    Width,
    Size,
    Strength,
}

/// A style value together with the field it belongs to. `Step::Style` carries
/// both ends of the edit, so undo and redo hand back exactly what the other
/// direction took.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Style {
    Color([u8; 4]),
    Width(u32),
    Size(u32),
    Strength(usize),
}

impl Style {
    fn field(self) -> Field {
        match self {
            Self::Color(_) => Field::Color,
            Self::Width(_) => Field::Width,
            Self::Size(_) => Field::Size,
            Self::Strength(_) => Field::Strength,
        }
    }
}

/// Value of one style field, or `None` when this kind of annotation has no such
/// field: a mosaic has no colour or thickness, a text has a colour, a size and
/// no stroke, a badge a colour only.
fn style_of(ann: &Ann, field: Field) -> Option<Style> {
    match (ann, field) {
        (Ann::Blur { level, .. } | Ann::Pixelate { level, .. }, Field::Strength) => {
            Some(Style::Strength(*level))
        }
        (
            Ann::Pen { color, .. }
            | Ann::Marker { color, .. }
            | Ann::Line { color, .. }
            | Ann::Arrow { color, .. }
            | Ann::Rect { color, .. }
            | Ann::Circle { color, .. }
            | Ann::Badge { color, .. }
            | Ann::Text { color, .. },
            Field::Color,
        ) => Some(Style::Color(*color)),
        (
            Ann::Pen { width, .. }
            | Ann::Marker { width, .. }
            | Ann::Line { width, .. }
            | Ann::Arrow { width, .. }
            | Ann::Rect { width, .. }
            | Ann::Circle { width, .. },
            Field::Width,
        ) => Some(Style::Width(*width)),
        (Ann::Text { size, .. }, Field::Size) => Some(Style::Size(*size)),
        _ => None,
    }
}

/// Write one style value into `ann`; false when the kinds disagree, in which
/// case nothing was written.
fn set_style(ann: &mut Ann, style: Style) -> bool {
    match (ann, style) {
        (Ann::Blur { level, .. } | Ann::Pixelate { level, .. }, Style::Strength(n)) => {
            *level = n.min(2);
            true
        }
        (
            Ann::Pen { color, .. }
            | Ann::Marker { color, .. }
            | Ann::Line { color, .. }
            | Ann::Arrow { color, .. }
            | Ann::Rect { color, .. }
            | Ann::Circle { color, .. }
            | Ann::Badge { color, .. }
            | Ann::Text { color, .. },
            Style::Color(c),
        ) => {
            *color = c;
            true
        }
        (
            Ann::Pen { width, .. }
            | Ann::Marker { width, .. }
            | Ann::Line { width, .. }
            | Ann::Arrow { width, .. }
            | Ann::Rect { width, .. }
            | Ann::Circle { width, .. },
            Style::Width(w),
        ) => {
            *width = w;
            true
        }
        (Ann::Text { size, .. }, Style::Size(s)) => {
            *size = s;
            true
        }
        _ => false,
    }
}

/// One entry in the edit timeline. Every entry names its annotation by
/// [`AnnId`]; `Add` appends, `Move` shifts, `Style` and `Text` rewrite one
/// field, `Remove` takes the shape out and keeps it for the way back.
///
/// A move is journalled as a delta rather than as a replacement annotation
/// because replacing means popping and pushing, and a re-pushed annotation
/// lands on top of everything else — that would silently rewrite the z-order
/// the rasterizer and `hit_top` both follow.
#[derive(Clone, Debug, PartialEq)]
enum Step {
    Add {
        id: AnnId,
    },
    Move {
        id: AnnId,
        dx: i32,
        dy: i32,
    },
    Style {
        id: AnnId,
        from: Style,
        to: Style,
    },
    Text {
        id: AnnId,
        from: String,
        to: String,
    },
    Remove {
        id: AnnId,
        /// Where the annotation stood, so the way back lands in its own
        /// z-position instead of on top.
        at: usize,
        ann: Ann,
    },
}

/// Index of `id` in the parallel id vector.
fn find_id(ids: &[AnnId], id: AnnId) -> Option<usize> {
    ids.iter().position(|x| *x == id)
}

impl Step {
    /// Replay this step against the live stacks: `forward` redoes it,
    /// `!forward` undoes it. Both journals hold the step itself and this flag
    /// carries the direction, so a redo re-pushes exactly what undo popped.
    /// Returns false when the stacks no longer hold the annotation the step
    /// talks about; the caller drops the step instead of desynchronising.
    ///
    /// `anns` and `ids` are kept the same length at every return.
    fn replay(
        &self,
        forward: bool,
        anns: &mut Vec<Ann>,
        ids: &mut Vec<AnnId>,
        undone: &mut Vec<Ann>,
    ) -> bool {
        if anns.len() != ids.len() {
            return false;
        }
        match self {
            Self::Add { id } => {
                if forward {
                    match undone.pop() {
                        Some(ann) => {
                            anns.push(ann);
                            ids.push(*id);
                            true
                        }
                        None => false,
                    }
                } else if ids.last() == Some(id) && anns.len() == ids.len() {
                    match anns.pop() {
                        Some(ann) => {
                            ids.pop();
                            undone.push(ann);
                            true
                        }
                        None => false,
                    }
                } else {
                    false
                }
            }
            Self::Move { id, dx, dy } => {
                let (dx, dy) = if forward {
                    (*dx, *dy)
                } else {
                    (dx.saturating_neg(), dy.saturating_neg())
                };
                match find_id(ids, *id).and_then(|idx| anns.get_mut(idx)) {
                    Some(ann) => {
                        ann.translate(dx, dy);
                        true
                    }
                    None => false,
                }
            }
            Self::Style { id, from, to } => {
                let style = if forward { *to } else { *from };
                match find_id(ids, *id).and_then(|idx| anns.get_mut(idx)) {
                    Some(ann) => set_style(ann, style),
                    None => false,
                }
            }
            Self::Text { id, from, to } => {
                let text = if forward { to } else { from };
                match find_id(ids, *id).and_then(|idx| anns.get_mut(idx)) {
                    Some(Ann::Text { text: slot, .. }) => {
                        *slot = text.clone();
                        true
                    }
                    _ => false,
                }
            }
            Self::Remove { id, at, ann } => {
                if forward {
                    match find_id(ids, *id) {
                        Some(idx) => {
                            anns.remove(idx);
                            ids.remove(idx);
                            true
                        }
                        None => false,
                    }
                } else if find_id(ids, *id).is_some() {
                    // Already there: replaying twice would duplicate it.
                    false
                } else {
                    let at = (*at).min(anns.len());
                    anns.insert(at, ann.clone());
                    ids.insert(at, *id);
                    true
                }
            }
        }
    }
}
/// A picked annotation being dragged. The pointer position the gesture started
/// at and an untouched copy of the annotation keep every motion measured from
/// one origin, so per-event rounding cannot accumulate and the gesture ends as
/// a single, exact journal delta.
struct Sliding {
    idx: usize,
    from: (i32, i32),
    base: Ann,
    dx: i32,
    dy: i32,
}
struct Tiles(Vec<(TextureHandle, Rect)>);
impl Tiles {
    fn new(ctx: &Context, rgba: &[u8], w: usize, h: usize) -> Self {
        Self::build(ctx, rgba, w, h, None)
    }

    // The unedited capture is already painted underneath. Upload only the
    // parts that can contain ink, but sample from the fully composited RGBA
    // so overlapping effects and annotation order match the exported pixels.
    fn preview(ctx: &Context, rgba: &[u8], w: usize, h: usize, anns: &[Ann]) -> Self {
        // Rect uses f32 coordinates: do not round integer source indices on
        // unusually wide synthetic images.
        if w.max(h) > 1 << 24 {
            return Self::new(ctx, rgba, w, h);
        }
        let mut regions = Vec::with_capacity(anns.len());
        for ann in anns {
            let pad = match ann {
                Ann::Pen { width, .. }
                | Ann::Marker { width, .. }
                | Ann::Line { width, .. }
                | Ann::Rect { width, .. }
                | Ann::Circle { width, .. } => i64::from(*width) / 2 + 2,
                // Include both arrowhead segments as well as the shaft.
                Ann::Arrow { width, .. } => 12 + 4 * i64::from(*width),
                Ann::Blur { .. } | Ann::Pixelate { .. } | Ann::Badge { .. } => 0,
                // Font ink can extend outside the layout/hit-test box.
                Ann::Text { .. } => return Self::new(ctx, rgba, w, h),
            };
            let ((x0, y0), (x1, y1)) = editor::bounds(ann);
            let left = (i64::from(x0) - pad).max(0);
            let top = (i64::from(y0) - pad).max(0);
            let right = (i64::from(x1) + pad + 1).min(w as i64);
            let bottom = (i64::from(y1) + pad + 1).min(h as i64);
            if left < right && top < bottom {
                regions.push(Rect::from_min_max(
                    pos2(left as f32, top as f32),
                    pos2(right as f32, bottom as f32),
                ));
            }
        }
        Self::build(ctx, rgba, w, h, Some(&regions))
    }

    fn build(ctx: &Context, rgba: &[u8], w: usize, h: usize, regions: Option<&[Rect]>) -> Self {
        let mut tiles = Vec::new();
        // Separated small marks should not force a full 1024² upload between
        // them. Retain large tiles for the background and dense edits.
        let small = regions.is_some_and(|rs| {
            rs.len() > 1 && rs.len() <= 64 && rs.iter().all(|r| r.area() <= 256. * 256.)
        });
        let size = ctx
            .input(|i| i.max_texture_side)
            .clamp(1, if small { 256 } else { 1024 });
        for y in (0..h).step_by(size) {
            for x in (0..w).step_by(size) {
                let tw = (w - x).min(size);
                let th = (h - y).min(size);
                let tile =
                    Rect::from_min_size(pos2(x as f32, y as f32), vec2(tw as f32, th as f32));
                let (x, y, tw, th) = if let Some(regions) = regions {
                    let Some(ink) = regions
                        .iter()
                        .map(|r| r.intersect(tile))
                        .filter(|r| r.is_positive())
                        .reduce(Rect::union)
                    else {
                        continue;
                    };
                    (
                        ink.left() as usize,
                        ink.top() as usize,
                        ink.width() as usize,
                        ink.height() as usize,
                    )
                } else {
                    (x, y, tw, th)
                };
                let mut pixels = Vec::with_capacity(tw * th);
                for row in y..y + th {
                    let a = (row * w + x) * 4;
                    pixels.extend(
                        rgba[a..a + tw * 4]
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .map(|p| Color32::from_rgb(p[0], p[1], p[2])),
                    );
                }
                let image = ColorImage {
                    size: [tw, th],
                    pixels,
                };
                tiles.push((
                    ctx.load_texture("capture", image, TextureOptions::NEAREST),
                    Rect::from_min_size(pos2(x as f32, y as f32), vec2(tw as f32, th as f32)),
                ));
            }
        }
        Self(tiles)
    }
    fn paint(&self, p: &egui::Painter, origin: Pos2, scale: f32) {
        for (tex, r) in &self.0 {
            p.image(
                tex.id(),
                Rect::from_min_size(origin + r.min.to_vec2() / scale, r.size() / scale),
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                Color32::WHITE,
            );
        }
    }
}
struct FrameImage {
    pixels: Vec<u8>,
    tiles: Tiles,
    area: Monitor,
}
#[cfg(target_os = "linux")]
struct ClipboardJob {
    result: std::sync::mpsc::Receiver<Result<(), String>>,
    saved: Option<PathBuf>,
    area: Monitor,
}
pub struct App {
    displays: Vec<Monitor>,
    #[cfg(target_os = "linux")]
    clipboard: Option<ClipboardJob>,
    cap: Capture,
    scale: f32,
    background: Vec<(Monitor, Tiles)>,
    sel: Option<Rect>,
    drag: Option<Drag>,
    cfg: Config,
    locale: Locale,
    status: Option<String>,
    save_dialog: Option<crate::save_as::Dialog>,
    last_folder: Option<PathBuf>,
    tool: Tool,
    color: [u8; 4],
    /// Selected thickness level for pen/lines (see `editor::STROKE_WIDTHS`).
    stroke_level: usize,
    /// Selected text-size level (see `editor::TEXT_SIZES`).
    text_level: usize,
    anns: Vec<Ann>,
    /// Stable id of every annotation in `anns`, index for index. The journal
    /// only ever names an annotation through this vector, so a delete cannot
    /// make an older `Move` refer to the wrong shape.
    ids: Vec<AnnId>,
    /// Next free id. Never reused, so a redo of an old `Add` cannot collide
    /// with a shape drawn after the undo.
    next_id: AnnId,
    /// Annotation picked with the Move tool (index into `anns`). Cleared by
    /// every change to the stacks, because indices would dangle.
    pick: Option<usize>,
    /// The picked text annotation whose text is open in the toolbar field, by
    /// id. While it is set, the field edits that annotation instead of
    /// composing a new one.
    editing: Option<AnnId>,
    // Both stacks use selection-local coordinates. Move annotations, not screenshots.
    undone: Vec<Ann>,
    /// Journal of the edits applied to `anns`, oldest first. Every gesture that
    /// changes the picture leaves exactly one entry, so one drag is one undo.
    steps: Vec<Step>,
    /// Edits undo took back, newest last; a redo replays the top one.
    redo: Vec<Step>,
    /// The annotation being dragged with the Move tool. Deliberately not a
    /// `Drag` variant: a pick is not a frame drag, and the frame gesture keeps
    /// its own state untouched while an annotation slides.
    moving: Option<Sliding>,
    drawing: Option<Ann>,
    image: Option<FrameImage>,
    text_buf: String,
    show_color: bool,
    effect_level: usize,
    preferred_side: Option<bool>,
    current_side: bool,
    sized: bool,
    focus_text: bool,
    previous: Option<Rect>,
}
const PRESET_COLORS: [[u8; 4]; 8] = [
    [255, 255, 255, 255],
    [255, 64, 64, 255],
    [255, 160, 32, 255],
    [255, 230, 0, 255],
    [64, 200, 90, 255],
    [64, 140, 255, 255],
    [170, 90, 220, 255],
    [20, 20, 20, 255],
];

fn selection_file() -> PathBuf {
    Config::config_dir().join("selection.toml")
}
pub fn previous(cfg: &Config) -> Option<Monitor> {
    if !cfg.general.keep_selection {
        return None;
    }
    let path = selection_file();
    let path = if path.is_file() {
        path
    } else {
        Config::read_dir_path().ok()?.join("selection.toml")
    };
    toml::from_str(&std::fs::read_to_string(path).ok()?).ok()
}
fn local(m: Monitor, b: Monitor, scale: f32) -> Rect {
    Rect::from_min_size(
        pos2((m.left - b.left) as f32, (m.top - b.top) as f32) / scale,
        vec2(m.width as f32, m.height as f32) / scale,
    )
}
/// Toolbar thickness for a stroke of `px` physical pixels.
///
/// The canvas and the exporter work in physical pixels; the toolbar is painted
/// in points, so the swatch has to be divided by the window scale or a 3 px
/// line would be drawn 4.5 points (6.75 px) thick on a 150 % display.
fn swatch_width(px: u32, scale: f32) -> f32 {
    (px as f32 / scale.max(0.5)).max(0.5)
}
fn physical(sel: Rect, virt: Monitor, k: f32) -> Option<Monitor> {
    let r = sel.intersect(local(virt, virt, k));
    if !r.is_positive() {
        return None;
    }
    let min = (r.min.to_vec2() * k).round();
    let max = (r.max.to_vec2() * k).round();
    let area = Monitor {
        left: virt.left + min.x as i32,
        top: virt.top + min.y as i32,
        width: (max.x - min.x) as u32,
        height: (max.y - min.y) as u32,
    };
    area.fits(virt).then_some(area)
}
fn chip(
    p: &egui::Painter,
    bounds: Rect,
    center: Pos2,
    text: String,
    size: f32,
    avoid: Option<Rect>,
) {
    let g = p.layout(
        text,
        egui::FontId::proportional(size),
        GLYPH,
        (bounds.width() - 32.).max(20.),
    );
    let mut r = Rect::from_center_size(center, g.size() + vec2(20., 10.));
    let place = |rect: Rect| {
        let a = bounds.min + vec2(4., 4.);
        let b = (bounds.max - rect.size() - vec2(4., 4.)).max(a);
        Rect::from_min_size(rect.min.clamp(a, b), rect.size())
    };
    r = place(r);
    if let Some(bar) = avoid.filter(|b| b.intersects(r)) {
        r = place(Rect::from_min_size(
            pos2(
                r.min.x,
                if bar.top() > bounds.top() + r.height() + 10. {
                    bar.top() - r.height() - 6.
                } else {
                    bar.bottom() + 6.
                },
            ),
            r.size(),
        ));
    }
    p.rect_filled(r, 7, PANEL);
    p.galley(r.min + vec2(10., 5.), g, GLYPH);
}
impl App {
    pub fn new(
        ctx: &Context,
        cap: Capture,
        cfg: Config,
        locale: Locale,
        demo: Option<Monitor>,
    ) -> Self {
        ui::install(ctx, &cfg);
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        let scale = ctx.pixels_per_point().max(0.5);
        let sel = demo
            .filter(|m| m.fits(cap.virt))
            .map(|d| local(d, cap.virt, scale));
        let background = cap
            .monitors
            .iter()
            .map(|m| {
                (
                    m.monitor,
                    Tiles::new(
                        ctx,
                        &m.rgba,
                        m.monitor.width as usize,
                        m.monitor.height as usize,
                    ),
                )
            })
            .collect();
        Self {
            cap,
            scale,
            background,
            displays: Vec::new(),
            #[cfg(target_os = "linux")]
            clipboard: None,
            sel,
            drag: None,
            cfg,
            locale,
            status: None,
            save_dialog: None,
            last_folder: None,
            tool: Tool::Pen,
            color: PRESET_COLORS[5],
            stroke_level: 1,
            text_level: 1,
            anns: Vec::new(),
            ids: Vec::new(),
            next_id: 0,
            pick: None,
            editing: None,
            undone: Vec::new(),
            steps: Vec::new(),
            redo: Vec::new(),
            moving: None,
            drawing: None,
            image: None,
            text_buf: String::new(),
            show_color: false,
            effect_level: 1,
            preferred_side: None,
            current_side: false,
            sized: false,
            focus_text: false,
            previous: None,
        }
    }
    fn area(&self) -> Option<Monitor> {
        physical(self.sel?, self.cap.virt, self.scale)
    }
    fn bounds(&self) -> Rect {
        local(self.cap.virt, self.cap.virt, self.scale)
    }
    #[cfg(any(test, target_os = "linux"))]
    fn set_displays(&mut self, displays: Vec<Monitor>) {
        self.displays = displays;
    }
    #[cfg(target_os = "linux")]
    pub fn with_displays(mut self, displays: Vec<Monitor>) -> Self {
        self.set_displays(displays);
        self
    }
    fn screens(&self) -> impl Iterator<Item = Rect> + '_ {
        self.displays
            .iter()
            .chain(
                self.background
                    .iter()
                    .filter(|_| self.displays.is_empty())
                    .map(|(m, _)| m),
            )
            .map(|m| local(*m, self.cap.virt, self.scale))
    }
    fn display(&self) -> Rect {
        let sel = self.sel.unwrap_or_else(|| self.bounds());
        self.screens()
            // Diagonally disjoint rectangles have TWO negative extents in
            // egui. Their product is positive, but they share no pixels.
            .filter_map(|screen| {
                let overlap = screen.intersect(sel);
                overlap.is_positive().then(|| (screen, overlap.area()))
            })
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(screen, _)| screen)
            .unwrap_or_else(|| self.bounds())
    }
    fn refresh(&mut self, ctx: &Context) {
        let previous = self.image.take();
        if let Some(m) = self.area().filter(|_| !self.anns.is_empty()) {
            let buf = previous
                .filter(|im| im.area.width == m.width && im.area.height == m.height)
                .map(|im| im.pixels)
                .unwrap_or_default();
            let pixels =
                editor::rasterize_owned(self.cap.crop_into(m, buf), m.width, m.height, &self.anns);
            let (w, h) = (m.width as usize, m.height as usize);
            let origin = self.sel.unwrap().min.to_vec2() * self.scale;
            // Avoid a background sampling seam at fractional pixel offsets.
            let tiles = if (origin - origin.round()).abs().max_elem() < 0.001 {
                Tiles::preview(ctx, &pixels, w, h, &self.anns)
            } else {
                Tiles::new(ctx, &pixels, w, h)
            };
            self.image = Some(FrameImage {
                area: m,
                pixels,
                tiles,
            });
        }
    }
    fn apply(&mut self, cmd: Cmd, ctx: &Context) {
        match cmd {
            Cmd::Use(t) => {
                // An open text field belongs to the tool that was active when
                // it was opened. Closing it here — with the same commit path
                // the field uses — keeps the history free of half-open edits
                // and does not throw typed text away.
                if self.editing.is_some() {
                    self.commit_text(ctx);
                }
                self.tool = t;
                self.focus_text = t == Tool::Text;
                self.show_color = false;
                // The selection frame belongs to a pick made with the previous
                // tool. Keeping it would leave a frame around an annotation the
                // new tool is about to draw over, and Move is no longer active
                // to move it — so the pick goes, exactly as a new annotation
                // or an undo drops it. A slide still in flight is committed
                // first, or the picture would disagree with the journal.
                self.settle_move();
                self.pick = None;
            }
            Cmd::Color => self.show_color = !self.show_color,
            Cmd::Flip => self.preferred_side = Some(!self.current_side),
            Cmd::Rotate => {
                self.preferred_side = None;
                self.cfg.general.vertical_toolbar = !self.cfg.general.vertical_toolbar;
                #[cfg(not(test))]
                if let Err(e) = Config::update(|latest| {
                    latest.general.vertical_toolbar = self.cfg.general.vertical_toolbar;
                    Ok(())
                }) {
                    self.status = Some(format!(
                        "{}: {e}",
                        self.locale.tr(
                            "Не удалось запомнить ориентацию",
                            "Could not save toolbar orientation"
                        )
                    ));
                }
                ctx.request_repaint();
            }
            Cmd::Strength(n) => {
                if self.effect().is_some() {
                    self.effect_level = (n as usize).min(2);
                    self.style_pick(Style::Strength(self.effect_level), ctx);
                }
            }
            Cmd::Stroke(level) => {
                let level = (level as usize).min(editor::STROKE_WIDTHS.len() - 1);
                match self.picked() {
                    // A pick takes the level itself: the marker keeps its own
                    // wider table, and a kind without a thickness (text, mosaic)
                    // leaves the panel exactly where it is.
                    Some((idx, _)) => {
                        let width = match self.anns[idx] {
                            Ann::Marker { .. } => editor::marker_width(level),
                            _ => editor::stroke_width(level),
                        };
                        if style_of(&self.anns[idx], Field::Width).is_some() {
                            self.stroke_level = level;
                            self.style_pick(Style::Width(width), ctx);
                        }
                    }
                    None => self.stroke_level = level,
                }
            }
            Cmd::TextSize(level) => {
                let level = (level as usize).min(editor::TEXT_SIZES.len() - 1);
                match self.picked() {
                    Some((idx, _)) => {
                        if style_of(&self.anns[idx], Field::Size).is_some() {
                            self.text_level = level;
                            self.style_pick(Style::Size(editor::text_size(level)), ctx);
                        }
                    }
                    None => self.text_level = level,
                }
            }
            Cmd::Undo | Cmd::Redo => {
                let undo = cmd == Cmd::Undo;
                let step = if undo {
                    self.steps.pop()
                } else {
                    self.redo.pop()
                };
                if let Some(step) = step {
                    // The step is pushed onto the other journal unchanged: it
                    // already knows both directions, and a redo must hand back
                    // exactly what undo took.
                    if step.replay(!undo, &mut self.anns, &mut self.ids, &mut self.undone) {
                        if undo {
                            self.redo.push(step);
                        } else {
                            self.steps.push(step);
                        }
                    }
                    // Any pick or slide in flight refers to the stacks as they
                    // were a moment ago.
                    self.moving = None;
                    self.pick = None;
                    self.editing = None;
                    self.status = None;
                    self.refresh(ctx);
                }
            }
            Cmd::Close => ctx.send_viewport_cmd(ViewportCommand::Close),
            Cmd::SaveAs => self.ask_where_to_save(),
            // SPEC 4d: in "ask" mode the quick save takes the Save-as path, so
            // `Ctrl+S` and the toolbar button never write without a dialog.
            Cmd::Save if self.cfg.general.save_mode == SaveMode::Ask => self.ask_where_to_save(),
            Cmd::Save | Cmd::Copy => {
                if let Err(e) = self.export(cmd, None, ctx) {
                    self.status = Some(format!(
                        "{}: {}",
                        self.locale.tr("Ошибка", "Error"),
                        self.locale.error_text(&e.to_string())
                    ));
                }
            }
        }
        ctx.request_repaint();
    }
    fn folder(&self) -> PathBuf {
        self.last_folder
            .clone()
            .unwrap_or_else(|| actions::default_save_dir(&self.cfg))
    }
    /// Open "Save as…" without exporting anything yet: `Cmd::SaveAs`, and
    /// `Cmd::Save` while `General::save_mode` is `Ask`.
    fn ask_where_to_save(&mut self) {
        if self.area().is_some() {
            self.status = None;
            self.save_dialog = Some(crate::save_as::Dialog::new(&self.folder(), &self.cfg));
        }
    }
    fn export(
        &mut self,
        cmd: Cmd,
        dest: Option<(&std::path::Path, bool)>,
        ctx: &Context,
    ) -> Result<(), String> {
        let Some(m) = self.area() else {
            return Ok(());
        };
        let raw;
        let pixels = if let Some(im) = self.image.as_ref().filter(|im| im.area == m) {
            &im.pixels
        } else {
            raw = editor::rasterize_owned(self.cap.crop(m), m.width, m.height, &self.anns);
            &raw
        };
        let saved = match cmd {
            Cmd::Save | Cmd::SaveAs => {
                let path = match dest {
                    Some((p, replace)) => {
                        actions::save_named(p, replace, pixels, m.width, m.height, &self.cfg)
                    }
                    None => actions::save_crop(pixels, m.width, m.height, &self.cfg),
                }
                .map_err(|e| e.to_string())?;
                self.last_folder = path.parent().map(|p| p.to_owned());
                Some(path)
            }
            Cmd::Copy => None,
            _ => unreachable!(),
        };
        if saved.is_none() || self.cfg.general.auto_copy {
            #[cfg(target_os = "linux")]
            {
                let (tx, result) = std::sync::mpsc::channel();
                let bytes = pixels.to_vec();
                let wake = ctx.clone();
                let started = std::thread::Builder::new().spawn(move || {
                    let _ = tx.send(actions::copy_to_clipboard(&bytes, m.width, m.height));
                    wake.request_repaint();
                });
                if let Err(e) = started {
                    return self.finish_export(m, saved, Err(e.to_string()), ctx);
                }
                self.clipboard = Some(ClipboardJob {
                    result,
                    saved,
                    area: m,
                });
                return Ok(());
            }
            #[cfg(windows)]
            {
                let result = actions::copy_to_clipboard(pixels, m.width, m.height);
                return self.finish_export(m, saved, result, ctx);
            }
        }
        self.finish_export(m, saved, Ok(()), ctx)
    }
    fn finish_export(
        &mut self,
        m: Monitor,
        saved: Option<PathBuf>,
        result: Result<(), String>,
        ctx: &Context,
    ) -> Result<(), String> {
        let l = &self.locale;
        let mut partial = None;
        let (notice, msg) = if let Some(path) = saved {
            partial = result.err();
            let notice = if partial.is_some() {
                Notice::CopyFailed
            } else {
                Notice::saved(self.cfg.general.auto_copy)
            };
            (notice, format!("{}: {}", notice.text(l), path.display()))
        } else {
            result?;
            (Notice::Copied, Notice::Copied.text(l).to_owned())
        };
        crate::desktop::notify(&self.cfg, l, notice);
        // Once the export succeeded, never offer to repeat it because a secondary action failed.
        if self.cfg.general.keep_selection {
            if let Err(e) = toml::to_string(&m)
                .map_err(std::io::Error::other)
                .and_then(|s| crate::config::atomic_write(&selection_file(), s.as_bytes()))
            {
                partial = Some(format!(
                    "{}: {}",
                    l.tr("Область не запомнена", "Could not remember selection"),
                    l.error_text(&e.to_string())
                ));
            }
        }
        if let Some(e) = partial {
            self.status = Some(format!("{msg} · {e}"));
        } else {
            self.status = self.cfg.general.show_bubbles.then_some(msg);
            if self.cfg.general.auto_close {
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
        Ok(())
    }
    // -----------------------------------------------------------------------
    // Annotation identity, style, text and removal (SPEC 4c).
    // -----------------------------------------------------------------------

    /// Index of the annotation that carries `id`.
    fn index_of(&self, id: AnnId) -> Option<usize> {
        find_id(&self.ids, id)
    }

    /// Id of the annotation at `idx`, when the slot exists.
    fn id_at(&self, idx: usize) -> Option<AnnId> {
        self.ids.get(idx).copied()
    }

    /// The pick as both an index (for the live stacks) and an id (for the
    /// journal), so no caller has to assume that the two still agree.
    fn picked(&self) -> Option<(usize, AnnId)> {
        self.pick.and_then(|i| self.id_at(i).map(|id| (i, id)))
    }

    /// Move the whole picture with the frame: the live annotations, the undone
    /// stack and every journal entry that carries a removed shape, in both
    /// journals. All four stacks have to travel together, otherwise an undo
    /// restores a deleted shape at the offset it had before the frame moved.
    fn rebase(&mut self, dx: i32, dy: i32) {
        for ann in self.anns.iter_mut().chain(&mut self.undone) {
            ann.translate(dx, dy);
        }
        for step in self.steps.iter_mut().chain(self.redo.iter_mut()) {
            if let Step::Remove { ann, .. } = step {
                ann.translate(dx, dy);
            }
        }
    }

    /// Append an annotation and hand it the next free id, keeping `anns` and
    /// `ids` index for index.
    fn push_ann(&mut self, ann: Ann) -> AnnId {
        let id = self.next_id;
        // Ids are never reused, so the redo of an old `Add` cannot collide with
        // a shape drawn after the undo. Saturating keeps the counter itself
        // panic-free.
        self.next_id = self.next_id.saturating_add(1);
        self.anns.push(ann);
        self.ids.push(id);
        id
    }

    /// Bring the toolbar in line with a fresh pick: the style row and the
    /// colour swatch show what the selection would change, not what the
    /// previous tool was about to draw.
    fn adopt_style(&mut self) {
        let Some((idx, _)) = self.picked() else {
            return;
        };
        if let Some(Style::Strength(n)) = style_of(&self.anns[idx], Field::Strength) {
            self.effect_level = n.min(2);
        }
        let (color, width, size) = {
            let ann = &self.anns[idx];
            (
                style_of(ann, Field::Color),
                style_of(ann, Field::Width),
                style_of(ann, Field::Size),
            )
        };
        if let Some(Style::Color(c)) = color {
            self.color = c;
        }
        if let Some(Style::Width(w)) = width {
            let table = if matches!(self.anns[idx], Ann::Marker { .. }) {
                &editor::MARKER_WIDTHS
            } else {
                &editor::STROKE_WIDTHS
            };
            if let Some(level) = table.iter().position(|x| *x == w) {
                self.stroke_level = level;
            }
        }
        if let Some(Style::Size(s)) = size {
            if let Some(level) = editor::TEXT_SIZES.iter().position(|x| *x == s) {
                self.text_level = level;
            }
        }
    }

    /// Write one style value into the picked annotation: exactly one journal
    /// step, and none at all when the value already stands there or the kind of
    /// annotation has no such field.
    fn style_pick(&mut self, style: Style, ctx: &Context) -> bool {
        let Some((idx, id)) = self.picked() else {
            return false;
        };
        let Some(from) = style_of(&self.anns[idx], style.field()) else {
            return false;
        };
        if from == style || !set_style(&mut self.anns[idx], style) {
            return false;
        }
        self.steps.push(Step::Style {
            id,
            from,
            to: style,
        });
        self.redo.clear();
        self.refresh(ctx);
        ctx.request_repaint();
        true
    }

    /// A palette click. The colour becomes the one the next gesture draws and,
    /// while something with a colour field is picked, the colour of that
    /// annotation as well: one user action, one step. A pick whose kind has no
    /// colour (mosaic, blur) leaves the panel and the journal exactly as they
    /// were, so the toolbar never claims a colour no annotation carries.
    fn choose_color(&mut self, color: [u8; 4], ctx: &Context) {
        self.show_color = false;
        match self.picked() {
            None => self.color = color,
            Some((idx, _)) if style_of(&self.anns[idx], Field::Color).is_some() => {
                self.color = color;
                self.style_pick(Style::Color(color), ctx);
            }
            Some(_) => {}
        }
    }

    /// Remove the picked annotation as exactly one step. The step keeps the
    /// shape and the index it stood at, so undo puts it back into its own
    /// z-position and every older journal entry keeps working.
    fn delete_pick(&mut self, ctx: &Context) -> bool {
        let Some((idx, id)) = self.picked() else {
            return false;
        };
        let ann = self.anns.remove(idx);
        self.ids.remove(idx);
        self.steps.push(Step::Remove { id, at: idx, ann });
        self.redo.clear();
        self.pick = None;
        self.editing = None;
        self.status = None;
        self.refresh(ctx);
        ctx.request_repaint();
        true
    }

    /// Open the editor of the picked text, prefilled with its own text. Only a
    /// `Text` has text, so any other pick answers false and the caller keeps
    /// the key for itself.
    fn begin_text_edit(&mut self) -> bool {
        let Some((idx, id)) = self.picked() else {
            return false;
        };
        let text = match &self.anns[idx] {
            Ann::Text { text, .. } => text.clone(),
            _ => return false,
        };
        self.text_buf = text;
        self.editing = Some(id);
        self.focus_text = true;
        self.show_color = false;
        true
    }

    /// Abandon the open edit: the annotation keeps the text it had and no step
    /// is written. The buffer is cleared, so the next text tool does not start
    /// from a cancelled word.
    fn cancel_text_edit(&mut self) {
        if self.editing.take().is_none() {
            return;
        }
        self.text_buf.clear();
        self.focus_text = false;
    }

    /// Commit the open edit as one `Step::Text`. A blank or unchanged text is
    /// not an edit at all; in both cases the buffer is put back to what the
    /// picture shows, so the field cannot claim a change that never happened.
    fn commit_text(&mut self, ctx: &Context) -> bool {
        let Some(id) = self.editing.take() else {
            return false;
        };
        let new = self.text_buf.clone();
        let Some(old) = self.index_of(id).and_then(|idx| match &self.anns[idx] {
            Ann::Text { text, .. } => Some(text.clone()),
            _ => None,
        }) else {
            return false;
        };
        if new.trim().is_empty() || new == old {
            self.text_buf = old;
            return false;
        }
        match self.index_of(id).map(|idx| &mut self.anns[idx]) {
            Some(Ann::Text { text, .. }) => *text = new.clone(),
            _ => return false,
        }
        self.steps.push(Step::Text {
            id,
            from: old,
            to: new,
        });
        self.redo.clear();
        self.refresh(ctx);
        ctx.request_repaint();
        true
    }

    /// Whether the annotation text field owns the keyboard this frame.
    fn typing(ctx: &Context) -> bool {
        ctx.memory(|m| m.has_focus(egui::Id::new(TEXT_FIELD)))
    }

    /// Keys that act on the pick rather than on the toolbar. `typing` is the
    /// text field's focus: while it has the keyboard, Delete and Backspace edit
    /// the text instead of removing the annotation, so a word can never delete
    /// or move the shape under the cursor. Enter is the exception — it closes an
    /// open edit even while the field owns the keyboard. Returns whether the
    /// key was used.
    fn edit_key(&mut self, key: Key, mods: egui::Modifiers, typing: bool, ctx: &Context) -> bool {
        if mods.alt || mods.ctrl || mods.command || mods.mac_cmd {
            return false;
        }
        match key {
            Key::Delete | Key::Backspace => !typing && self.delete_pick(ctx),
            // Enter closes the open edit whether or not the field still owns
            // the keyboard: in the real overlay egui gives up the focus on
            // Enter, and the widget path and this one both end in
            // `commit_text`, which takes `editing` — so one edit is one step.
            Key::Enter if self.editing.is_some() => self.commit_text(ctx),
            Key::Enter => !typing && self.begin_text_edit(),
            _ => false,
        }
    }

    /// Escape from the inside out: the open text field, then the slide in
    /// flight, then the pick, and only then the overlay. Returns false when
    /// there is nothing left to cancel, which is the caller's cue to close.
    ///
    /// The stages are separate on purpose: a slide is a gesture and a pick is a
    /// selection, so the press that abandons a drag leaves the shape selected
    /// (the frame it had) instead of doing both at once.
    fn escape(&mut self, ctx: &Context) -> bool {
        if self.editing.is_some() {
            self.cancel_text_edit();
            ctx.request_repaint();
            return true;
        }
        if self.moving.is_some() {
            self.cancel_move();
            self.refresh(ctx);
            ctx.request_repaint();
            return true;
        }
        if self.pick.take().is_some() {
            self.refresh(ctx);
            ctx.request_repaint();
            return true;
        }
        false
    }

    fn press(&mut self, p: Pos2) {
        let p = self.bounds().clamp(p);
        self.status = None;
        // A press always begins a new gesture: whatever slide was left in
        // flight (a pointer-up that never arrived) becomes its own step here
        // instead of swallowing this one.
        self.settle_move();
        if let Some(r) = self.sel {
            if let Some(i) = handle_at(r, p) {
                self.drag = Some(Drag::Handle(i, r));
                return;
            }
            if r.contains(p) {
                if self.tool == Tool::Move {
                    // V still drags the frame, but a click that lands on an
                    // annotation picks it first: the drag would otherwise move
                    // the whole screenshot under the user's intention.
                    let at = self.point(p, r);
                    self.pick = editor::hit_top(&self.anns, at, PICK_SLACK);
                    // The toolbar now speaks for the selection, not for the
                    // tool that drew it.
                    self.adopt_style();
                    if let Some(idx) = self.pick {
                        // Picking also grabs: the same gesture that names the
                        // annotation slides it, and a press that never moves
                        // leaves the history alone.
                        self.moving = Some(Sliding {
                            idx,
                            from: at,
                            base: self.anns[idx].clone(),
                            dx: 0,
                            dy: 0,
                        });
                        return;
                    }
                    self.drag = Some(Drag::Move(p, r));
                    return;
                }
                let a = self.point(p, r);
                let color = self.color;
                let width = editor::stroke_width(self.stroke_level);
                let marker = editor::marker_width(self.stroke_level);
                let text_size = editor::text_size(self.text_level);
                // Badges number themselves: the next free number after the ones
                // already in the history, so undo/redo keeps the sequence.
                let badge = 1 + self
                    .anns
                    .iter()
                    .filter(|x| matches!(x, Ann::Badge { .. }))
                    .count() as u32;
                self.drawing = Some(match self.tool {
                    Tool::Pen => Ann::Pen {
                        pts: vec![a],
                        color,
                        width,
                    },
                    Tool::Marker => Ann::Marker {
                        pts: vec![a],
                        color,
                        width: marker,
                    },
                    Tool::Rect => Ann::Rect {
                        a,
                        b: a,
                        color,
                        width,
                    },
                    Tool::Line => Ann::Line {
                        a,
                        b: a,
                        color,
                        width,
                    },
                    Tool::Arrow => Ann::Arrow {
                        a,
                        b: a,
                        color,
                        width,
                    },
                    Tool::Circle => Ann::Circle {
                        a,
                        b: a,
                        color,
                        width,
                    },
                    Tool::Blur => Ann::Blur {
                        a,
                        b: a,
                        level: self.effect_level,
                    },
                    Tool::Pixelate => Ann::Pixelate {
                        a,
                        b: a,
                        level: self.effect_level,
                    },
                    Tool::Badge => Ann::Badge {
                        pos: a,
                        number: badge,
                        color,
                    },
                    Tool::Text => {
                        if self.text_buf.trim().is_empty() {
                            self.focus_text = true;
                            return;
                        }
                        if editor::font_path().is_none() {
                            self.status =
                                Some(self.locale.tr("Не найден шрифт", "Missing font").into());
                            return;
                        }
                        Ann::Text {
                            pos: a,
                            text: self.text_buf.clone(),
                            size: text_size,
                            color,
                        }
                    }
                    Tool::Move => unreachable!(),
                });
                self.drag = Some(Drag::Draw);
                return;
            }
        }
        self.previous = self.sel;
        self.sel = Some(Rect::from_two_pos(p, p));
        self.drag = Some(Drag::New(p));
    }
    fn point(&self, p: Pos2, r: Rect) -> (i32, i32) {
        let v = (r.clamp(p) - r.min) * self.scale;
        (v.x.round() as i32, v.y.round() as i32)
    }
    /// Follow the pointer with the annotation being dragged, clamped so the
    /// whole extent stays inside the selection. Returns whether anything moved,
    /// which also de-duplicates the rasterise behind it.
    fn slide(&mut self, to: (i32, i32)) -> bool {
        let Some(m) = self.area() else {
            return false;
        };
        let Some(s) = self.moving.as_mut() else {
            return false;
        };
        let (lo, hi) = editor::bounds(&s.base);
        let dx = fit(lo.0, hi.0, m.width as i32, to.0.saturating_sub(s.from.0));
        let dy = fit(lo.1, hi.1, m.height as i32, to.1.saturating_sub(s.from.1));
        let mut ann = s.base.clone();
        ann.translate(dx, dy);
        // `bounds` of an annotation stamped against the i32 wall is itself
        // saturated, so the first fit can stop a few pixels short. Measuring
        // the shifted copy and correcting once lands it exactly; a box that
        // already fits gets a zero correction, and one that is wider than the
        // area stays pinned to the far edge.
        let (lo, hi) = editor::bounds(&ann);
        let cx = fit(lo.0, hi.0, m.width as i32, 0);
        let cy = fit(lo.1, hi.1, m.height as i32, 0);
        let (dx, dy) = (dx.saturating_add(cx), dy.saturating_add(cy));
        if (dx, dy) == (s.dx, s.dy) {
            return false;
        }
        ann.translate(cx, cy);
        if let Some(slot) = self.anns.get_mut(s.idx) {
            *slot = ann;
        }
        s.dx = dx;
        s.dy = dy;
        true
    }
    /// Close the slide in flight, if any: a gesture that really shifted the
    /// annotation becomes one journal entry, a press that only picked it does
    /// not touch the history at all.
    fn settle_move(&mut self) {
        let Some(s) = self.moving.take() else {
            return;
        };
        if s.dx == 0 && s.dy == 0 {
            return;
        }
        // The slide is journalled against the id of the shape it moved, and a
        // gesture that began before an index shift still names the right one.
        let Some(id) = self.id_at(s.idx) else {
            return;
        };
        self.steps.push(Step::Move {
            id,
            dx: s.dx,
            dy: s.dy,
        });
        self.redo.clear();
    }
    /// Drop the slide in flight and put the annotation back where the press
    /// found it. Escape means "cancel this gesture", so it must not leave the
    /// half-finished shift in the picture for the next press to commit.
    fn cancel_move(&mut self) {
        let Some(s) = self.moving.take() else {
            return;
        };
        if let Some(slot) = self.anns.get_mut(s.idx) {
            *slot = s.base;
        }
    }
    fn motion(&mut self, p: Pos2, ctx: &Context) {
        let bounds = self.bounds();
        let p = bounds.clamp(p);
        if self.moving.is_some() {
            // The picked annotation follows the pointer; the frame it lives in
            // stays where it is, so the mapping from screen to area pixels does
            // not change under the gesture.
            if let Some(sel) = self.sel {
                let to = self.point(p, sel);
                if self.slide(to) {
                    self.refresh(ctx);
                    ctx.request_repaint();
                }
            }
            return;
        }
        match self.drag {
            Some(Drag::New(a)) => self.sel = Some(Rect::from_two_pos(a, p)),
            Some(Drag::Move(a, r)) => {
                let min =
                    (r.min + (p - a)).clamp(bounds.min, (bounds.max - r.size()).max(bounds.min));
                self.sel = Some(Rect::from_min_size(min, r.size()));
            }
            Some(Drag::Handle(i, r)) => {
                let mut result = r;
                move_handle(r, i, p, &mut result);
                self.sel = Some(Rect::from_two_pos(result.min, result.max));
            }
            Some(Drag::Draw) => {
                let pos = self.point(p, self.sel.unwrap());
                match &mut self.drawing {
                    Some(Ann::Pen { pts, .. } | Ann::Marker { pts, .. }) => {
                        if pts.last() != Some(&pos) {
                            pts.push(pos);
                        }
                    }
                    Some(
                        Ann::Rect { b, .. }
                        | Ann::Line { b, .. }
                        | Ann::Arrow { b, .. }
                        | Ann::Circle { b, .. }
                        | Ann::Pixelate { b, .. }
                        | Ann::Blur { b, .. },
                    ) => *b = pos,
                    _ => {}
                }
            }
            None => {}
        }
    }
    fn release(&mut self, p: Pos2, ctx: &Context) {
        self.motion(p, ctx);
        if self.moving.is_some() {
            // One gesture, one step: the whole slide enters the journal here
            // and nowhere else, so undo puts the annotation back where the
            // press found it.
            // motion() already refreshed the final position, even on a release
            // without a preceding PointerMoved. Settling only changes history.
            self.settle_move();
            ctx.request_repaint();
            return;
        }
        let Some(drag) = self.drag.take() else {
            return;
        };
        let valid = self.area().filter(|m| m.width >= 4 && m.height >= 4);
        match drag {
            Drag::Draw => {
                if let Some(a) = self.drawing.take() {
                    if !matches!(&a,Ann::Blur{a,b,..}|Ann::Pixelate{a,b,..}|Ann::Circle{a,b,..} if a.0==b.0||a.1==b.1)
                    {
                        self.undone.clear();
                        self.redo.clear();
                        self.pick = None;
                        self.editing = None;
                        let id = self.push_ann(a);
                        self.steps.push(Step::Add { id });
                    }
                }
            }
            Drag::New(_) => {
                if valid.is_none() {
                    self.sel = self.previous.take();
                    return;
                }
                self.previous = None;
                self.anns.clear();
                self.ids.clear();
                self.undone.clear();
                self.steps.clear();
                self.redo.clear();
                self.pick = None;
                self.editing = None;
                self.show_color = false;
                self.preferred_side = None;
            }
            Drag::Handle(_, orig) => {
                let Some(m) = valid else {
                    self.sel = Some(orig);
                    return;
                };
                if let Some(old) = physical(orig, self.cap.virt, self.scale) {
                    let (dx, dy) = (old.left - m.left, old.top - m.top);
                    // The frame moved the whole picture, so everything that
                    // describes a position travels with it: the live shapes, the
                    // undone stack and the removed shapes waiting in either
                    // journal.
                    self.rebase(dx, dy);
                }
            }
            Drag::Move(_, _) => {}
        }
        self.sel = self.area().map(|m| local(m, self.cap.virt, self.scale));
        self.refresh(ctx);
        ctx.request_repaint();
    }
    fn effect(&self) -> Option<bool> {
        if let Some((i, _)) = self.picked() {
            match self.anns[i] {
                Ann::Blur { .. } => Some(false),
                Ann::Pixelate { .. } => Some(true),
                _ => None,
            }
        } else {
            match self.tool {
                Tool::Blur => Some(false),
                Tool::Pixelate => Some(true),
                _ => None,
            }
        }
    }
    fn has_style(&self) -> bool {
        self.effect().is_some()
            || self.style_is_text()
            || self.picked().map_or_else(
                || self.tool.uses_stroke(),
                |(i, _)| style_of(&self.anns[i], Field::Width).is_some(),
            )
    }
    fn bar(&mut self, ui: &mut egui::Ui, b: &Bar) -> Option<Cmd> {
        let mut clicked = None;
        let theme = ui::Chrome::new(ui.visuals().dark_mode);
        self.current_side = b.above;
        for r in [Some(b.main), b.props, b.extra].into_iter().flatten() {
            let p = ui.painter();
            p.rect_filled(
                r.translate(vec2(0., 2.)).expand(1.),
                13,
                Color32::from_black_alpha(44),
            );
            p.rect_filled(r, 12, theme.bg);
            p.rect_stroke(r, 12, Stroke::new(1_f32, theme.border), StrokeKind::Inside);
        }
        if let Some(r) = b.flip {
            let resp = ui.interact(r, ui.id().with("flip"), egui::Sense::click());
            let vertical = self.cfg.general.vertical_toolbar;
            let hint = if vertical && b.above {
                self.locale
                    .tr("Панель вправо · F6", "Move toolbar right · F6")
            } else if vertical {
                self.locale
                    .tr("Панель влево · F6", "Move toolbar left · F6")
            } else if b.above {
                self.locale.tr("Панель вниз · F6", "Move toolbar down · F6")
            } else {
                self.locale.tr("Панель вверх · F6", "Move toolbar up · F6")
            };
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, hint));
            if resp.hovered() {
                ui.painter().rect_filled(r, 6, theme.hover);
            }
            if resp.has_focus() {
                ui.painter().rect_stroke(
                    r,
                    6,
                    Stroke::new(2_f32, theme.accent),
                    StrokeKind::Inside,
                );
            }
            let dy = if b.above { 3. } else { -3. };
            let center = r.center();
            for dx in [-6., 6.] {
                ui.painter().line_segment(
                    if vertical {
                        [center + vec2(-dy, dx), center + vec2(dy, 0.)]
                    } else {
                        [center + vec2(dx, -dy), center + vec2(0., dy)]
                    },
                    Stroke::new(2_f32, theme.fg),
                );
            }
            ui::toolbar_hint(&resp, hint);
            if resp.clicked() {
                clicked = Some(Cmd::Flip);
            }
        }
        if b.buttons[BUTTONS.len() - 1].left() == b.buttons[0].left() {
            for i in ui::SEPARATORS {
                let z = b.buttons[i].center_top() - vec2(0., 3.5);
                ui.painter().line_segment(
                    [z - vec2(10., 0.), z + vec2(10., 0.)],
                    Stroke::new(1_f32, theme.border),
                );
            }
        }
        if b.buttons[BUTTONS.len() - 1].top() == b.buttons[0].top() {
            for i in ui::SEPARATORS {
                let z = b.buttons[i].left_center() - vec2(3.5, 0.);
                ui.painter().line_segment(
                    [z - vec2(0., 10.), z + vec2(0., 10.)],
                    Stroke::new(1_f32, theme.border),
                );
            }
        }
        for (r, (cmd, key, short)) in b.buttons.iter().zip(BUTTONS) {
            let mut label = if cmd == Cmd::Rotate {
                if self.cfg.general.vertical_toolbar {
                    self.locale
                        .tr("Горизонтальная панель", "Horizontal toolbar")
                } else {
                    self.locale.tr("Вертикальная панель", "Vertical toolbar")
                }
                .to_owned()
            } else if cmd == Cmd::Color {
                self.locale.tr("Другие цвета", "More colors").to_owned()
            } else if cmd == Cmd::Redo {
                self.locale.tr("Повторить", "Redo").to_owned()
            } else if cmd == Cmd::SaveAs {
                self.locale.tr("Сохранить как…", "Save as…").to_owned()
            } else if cmd == Cmd::Use(Tool::Pixelate) {
                self.locale.tr("Пикселизация", "Pixelate").to_owned()
            } else if cmd == Cmd::Use(Tool::Badge) {
                self.locale
                    .tr("Нумерованная метка", "Numbered marker")
                    .to_owned()
            } else if key.is_empty() {
                self.locale
                    .tr(
                        "Перемещение: стрелки · размер: Shift + стрелки",
                        "Move: arrows · resize: Shift + arrows",
                    )
                    .to_owned()
            } else {
                self.locale.t(&format!("screenshot_plugin.{key}"))
            };
            if !short.is_empty() {
                label.push_str(&format!("  ·  {short}"));
            }
            let active = cmd == Cmd::Use(self.tool)
                || (cmd == Cmd::Color && self.show_color && self.effect().is_none());
            if ui::button(
                ui,
                *r,
                cmd,
                &label,
                active,
                Color32::from_rgb(self.color[0], self.color[1], self.color[2]),
                match cmd {
                    Cmd::Color => self.effect().is_none(),
                    Cmd::Undo => !self.steps.is_empty(),
                    Cmd::Redo => !self.redo.is_empty(),
                    _ => true,
                },
            ) {
                clicked = Some(cmd);
            }
        }
        if let Some(cmd) = self.style_row(ui, b) {
            clicked = Some(cmd);
        }
        if let Some(row) = b.palette {
            if let Some(pixel) = self.effect() {
                let label = if pixel {
                    self.locale.tr("Размер блока", "Block size")
                } else {
                    self.locale.tr("Радиус размытия", "Blur radius")
                };
                ui.painter().with_clip_rect(row).text(
                    row.center(),
                    egui::Align2::CENTER_CENTER,
                    label,
                    egui::FontId::proportional(14.),
                    theme.fg,
                );
            } else {
                let extra_colors = [
                    [255, 184, 199, 255],
                    [202, 32, 70, 255],
                    [167, 83, 27, 255],
                    [165, 205, 20, 255],
                    [14, 155, 148, 255],
                    [0, 71, 160, 255],
                    [105, 65, 191, 255],
                    [104, 119, 140, 255],
                ];
                let colors = if self.show_color == PRESET_COLORS.contains(&self.color) {
                    &extra_colors
                } else {
                    &PRESET_COLORS
                };
                let size = (row.width() / 8.).min(34.);
                let rad = (size / 2. - 4.).clamp(2., 10.);
                for (i, c) in colors.iter().enumerate() {
                    let pos = row.center() + vec2((i as f32 - 3.5) * size, 0.);
                    let r = Rect::from_center_size(pos, vec2(size, row.height()));
                    let resp = ui.interact(r, ui.id().with(("palette", i)), egui::Sense::click());
                    let label = format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2]);
                    resp.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &label)
                    });
                    let p = ui.painter();
                    if resp.hovered() {
                        p.rect_filled(r, 6, theme.hover);
                    }
                    if resp.has_focus() {
                        p.rect_stroke(r, 6, Stroke::new(2_f32, theme.accent), StrokeKind::Inside);
                    }
                    p.circle_filled(pos, rad, Color32::from_rgb(c[0], c[1], c[2]));
                    p.circle_stroke(pos, rad, Stroke::new(1_f32, theme.border));
                    if self.color == *c {
                        p.circle_stroke(pos, rad + 2.5, Stroke::new(1.5_f32, theme.accent));
                        let contrast = if 3 * c[0] as u32 + 6 * c[1] as u32 + c[2] as u32 > 1450 {
                            Color32::BLACK
                        } else {
                            Color32::WHITE
                        };
                        for (x, y) in [(-0.54, -0.05), (0.54, -0.38)] {
                            p.line_segment(
                                [pos + vec2(x, y) * rad, pos + vec2(-0.13, 0.35) * rad],
                                Stroke::new(2_f32, contrast),
                            );
                        }
                    }
                    ui::toolbar_hint(&resp, &label);
                    if resp.clicked() {
                        self.choose_color(*c, ui.ctx());
                    }
                }
            }
        }
        if self.tool == Tool::Text || self.editing.is_some() {
            if let Some(extra) = b.extra {
                let hint = self.locale.tr(
                    "Введите текст и щёлкните на снимке",
                    "Type text, then click the image",
                );
                let edit = ui.put(
                    extra,
                    egui::TextEdit::singleline(&mut self.text_buf)
                        .id(egui::Id::new(TEXT_FIELD))
                        .char_limit(1024)
                        .hint_text(hint),
                );
                if self.focus_text {
                    edit.request_focus();
                    self.focus_text = false;
                }
                // A single-line field gives up the focus on Enter, and a click
                // anywhere else takes it away: both end the edit. The journal
                // gets one step when the text really changed, and nothing at
                // all when it did not.
                if edit.lost_focus() && self.editing.is_some() {
                    self.commit_text(ui.ctx());
                }
            }
        }
        clicked
    }

    /// Width or text size this level will really change for the selection, or
    /// for the active tool when nothing is picked. The marker has its own,
    /// wider table: showing the pen number there would promise a 3 px stroke
    /// and then paint 13.
    fn style_px(&self, level: usize) -> u32 {
        if self.style_is_text() {
            editor::text_size(level)
        } else if self.style_is_marker() {
            editor::marker_width(level)
        } else {
            editor::stroke_width(level)
        }
    }

    /// Whether the style row edits text sizes: a picked text says so even while
    /// the Move tool is the active one.
    fn style_is_text(&self) -> bool {
        match self.picked() {
            Some((idx, _)) => matches!(self.anns[idx], Ann::Text { .. }),
            None => self.tool == Tool::Text,
        }
    }

    /// Whether the style row edits marker widths, which are wider than pen ones.
    fn style_is_marker(&self) -> bool {
        match self.picked() {
            Some((idx, _)) => matches!(self.anns[idx], Ann::Marker { .. }),
            None => self.tool == Tool::Marker,
        }
    }

    /// Three-cell selector for the selection or the active tool: stroke
    /// thickness for the drawing tools, text size for text. Returns the picked
    /// level.
    fn style_row(&self, ui: &mut egui::Ui, b: &Bar) -> Option<Cmd> {
        let row = b.style?;
        let theme = ui::Chrome::new(ui.visuals().dark_mode);
        ui.painter().rect_filled(row, 6, theme.well);
        let effect = self.effect();
        let text = self.style_is_text();
        let mut clicked = None;
        for (i, cell) in b.style_cells().into_iter().enumerate() {
            let Some(r) = cell else { continue };
            let (active, what) = if effect.is_some() {
                (
                    self.effect_level == i,
                    self.locale.tr("Сила эффекта", "Effect strength"),
                )
            } else if text {
                (
                    self.text_level == i,
                    self.locale.tr("Размер текста", "Text size"),
                )
            } else if self.style_is_marker() {
                (
                    self.stroke_level == i,
                    self.locale.tr("Толщина маркера", "Marker thickness"),
                )
            } else {
                (
                    self.stroke_level == i,
                    self.locale.tr("Толщина", "Thickness"),
                )
            };
            let px = effect.map_or_else(|| self.style_px(i), |pixel| editor::effect_size(pixel, i));
            let label = format!("{what}: {px} px");
            let resp = ui.interact(r, ui.id().with(("style", text, i)), egui::Sense::click());
            resp.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label.clone())
            });
            let p = ui.painter();
            if active {
                p.rect_filled(r, 5, theme.selected);
            } else if resp.hovered() {
                p.rect_filled(r, 5, theme.hover);
            }
            let ink = if active { theme.accent } else { theme.fg };
            if resp.has_focus() {
                p.rect_stroke(r, 5, Stroke::new(2_f32, theme.fg), StrokeKind::Inside);
            }
            if text || effect.is_some() {
                p.text(
                    r.center(),
                    egui::Align2::CENTER_CENTER,
                    px.to_string(),
                    egui::FontId::proportional(13.),
                    ink,
                );
            } else {
                // The swatch is the line the tool will draw, at its real width:
                // the canvas divides by the window scale so that a 3 px stroke
                // stays 3 physical pixels on a 150 % display, and the toolbar
                // must divide the same way or it promises a thicker line.
                let y = r.center().y;
                p.line_segment(
                    [egui::pos2(r.left() + 6., y), egui::pos2(r.right() - 6., y)],
                    Stroke::new(swatch_width(px, self.scale), ink),
                );
            }
            ui::toolbar_hint(&resp, &label);
            if resp.clicked() {
                clicked = Some(if effect.is_some() {
                    Cmd::Strength(i as u32)
                } else if text {
                    Cmd::TextSize(i as u32)
                } else {
                    Cmd::Stroke(i as u32)
                });
            }
        }
        clicked
    }
    // Arrows: move by a physical pixel. Shift adjusts the far edge. Ctrl accelerates.
    fn nudge(&mut self, ctx: &Context, key: Key, mods: egui::Modifiers) -> bool {
        let Some(mut m) = self.area() else {
            return false;
        };
        let (x, y) = match key {
            Key::ArrowLeft => (-1, 0),
            Key::ArrowRight => (1, 0),
            Key::ArrowUp => (0, -1),
            Key::ArrowDown => (0, 1),
            _ => return false,
        };
        if mods.alt || mods.mac_cmd {
            return false;
        }
        let v = self.cap.virt;
        let step = if mods.ctrl { 10 } else { 1 };
        let right = v.left + v.width as i32;
        let bottom = v.top + v.height as i32;
        if mods.shift {
            m.width = (m.width as i32 + x * step).clamp(1, right - m.left) as u32;
            m.height = (m.height as i32 + y * step).clamp(1, bottom - m.top) as u32;
        } else {
            m.left = (m.left + x * step).clamp(v.left, right - m.width as i32);
            m.top = (m.top + y * step).clamp(v.top, bottom - m.height as i32);
        }
        self.sel = Some(local(m, v, self.scale));
        self.status = None;
        self.refresh(ctx);
        ctx.request_repaint();
        true
    }
    fn key(&self, key: Key, mods: egui::Modifiers) -> Option<Cmd> {
        if key == Key::F7 && mods.is_none() {
            return Some(Cmd::Rotate);
        }
        if key == Key::F6 && mods.is_none() {
            return Some(Cmd::Flip);
        }
        if mods.alt || mods.mac_cmd {
            return None;
        }
        if mods.shift {
            return match key {
                Key::S if mods.ctrl || mods.command => Some(Cmd::SaveAs),
                Key::Z if mods.ctrl || mods.command => Some(Cmd::Redo),
                _ => None,
            };
        }
        if mods.ctrl || mods.command {
            return match key {
                Key::S => Some(Cmd::Save),
                Key::C => Some(Cmd::Copy),
                Key::Z => Some(Cmd::Undo),
                Key::Y => Some(Cmd::Redo),
                _ => None,
            };
        }
        BUTTONS
            .into_iter()
            .find(|(_, _, s)| *s == key.name())
            .map(|(c, _, _)| c)
    }
    fn frame(&mut self, ctx: &Context, frame: Option<&eframe::Frame>) {
        if self.save_dialog.is_none() && ctx.input(|i| i.key_pressed(Key::Escape)) {
            // From the inside out: the text field, the slide, the pick, and
            // only then the overlay itself.
            if !self.escape(ctx) {
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            return;
        }
        #[cfg(target_os = "linux")]
        if let Some(job) = self.clipboard.take() {
            use std::sync::mpsc::TryRecvError;
            let outcome = match job.result.try_recv() {
                Err(TryRecvError::Empty) => {
                    self.clipboard = Some(ClipboardJob {
                        result: job.result,
                        saved: job.saved.clone(),
                        area: job.area,
                    });
                    ctx.request_repaint_after(std::time::Duration::from_millis(100));
                    None
                }
                Err(TryRecvError::Disconnected) => Some(Err("Clipboard unavailable".to_owned())),
                Ok(result) => Some(result),
            };
            if let Some(result) = outcome {
                if let Err(e) = self.finish_export(job.area, job.saved, result, ctx) {
                    self.status = Some(self.locale.error_text(&e).to_string());
                }
                ctx.request_repaint();
            }
        }
        #[cfg(target_os = "linux")]
        let busy = self.clipboard.is_some();
        #[cfg(windows)]
        let busy = false;
        let k = ctx.pixels_per_point().max(0.5);
        if !self.sized || (k - self.scale).abs() > 0.001 {
            let area = self.area();
            self.scale = k;
            self.sized = true;
            let v = self.cap.virt;
            self.sel = area.map(|m| local(m, v, k));
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(pos2(
                v.left as f32 / k,
                v.top as f32 / k,
            )));
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(self.bounds().size()));
        }
        let editing = self.sel.is_some() && matches!(self.drag, None | Some(Drag::Draw));
        let screen = if self.sel.is_none() {
            ctx.pointer_hover_pos()
                .and_then(|p| self.screens().find(|r| r.contains(p)))
                .unwrap_or_else(|| self.display())
        } else {
            self.display()
        };
        let bar = self.sel.filter(|_| editing).map(|s| {
            let place = if self.cfg.general.vertical_toolbar {
                Bar::vertical
            } else {
                Bar::place
            };
            place(
                screen,
                s,
                self.has_style(),
                self.tool == Tool::Text || self.editing.is_some(),
                self.preferred_side,
            )
        });
        let mut action = None;
        let mut typing = Self::typing(ctx);
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(Color32::BLACK))
            .show(ctx, |ui| {
                let p = ui.painter().clone();
                let full = self.bounds();
                for (m, t) in &self.background {
                    t.paint(&p, local(*m, self.cap.virt, k).min, k);
                }
                let dim = Color32::from_black_alpha(142);
                if let Some(s) = self.sel {
                    for r in [
                        Rect::from_min_max(full.min, pos2(full.right(), s.top())),
                        Rect::from_min_max(pos2(0., s.bottom()), full.max),
                        Rect::from_min_max(pos2(0., s.top()), s.left_bottom()),
                        Rect::from_min_max(s.right_top(), pos2(full.right(), s.bottom())),
                    ] {
                        if r.is_positive() {
                            p.rect_filled(r, 0, dim);
                        }
                    }
                    if editing {
                        let clip = p.with_clip_rect(s.intersect(p.clip_rect()));
                        if let Some(image) = &self.image {
                            image.tiles.paint(&clip, s.min, k);
                        }
                        self.paint_anns(&clip, s);
                    }
                    p.rect_stroke(
                        s.expand(1.),
                        0,
                        Stroke::new(3_f32, Color32::from_black_alpha(210)),
                        StrokeKind::Outside,
                    );
                    p.rect_stroke(s, 0, Stroke::new(2_f32, ACCENT), StrokeKind::Outside);
                    for point in handle_points(s) {
                        p.circle_filled(point, 5., Color32::WHITE);
                        p.circle_stroke(point, 5., Stroke::new(1.5_f32, PANEL));
                    }
                    if let Some(m) = self.area().filter(|_| self.status.is_none()) {
                        let y = if s.top() - screen.top() > 42. {
                            s.top() - 24.
                        } else if bar.is_none() && screen.bottom() - s.bottom() > 96. {
                            s.bottom() + 24.
                        } else {
                            s.top() + 24.
                        };
                        chip(
                            &p,
                            screen,
                            pos2(s.left() + 52., y),
                            format!("{} × {}", m.width, m.height),
                            14.,
                            bar.as_ref().map(|b| b.panel),
                        );
                    }
                } else {
                    p.rect_filled(full, 0, Color32::from_black_alpha(54));
                    chip(
                        &p,
                        screen,
                        screen.center(),
                        format!(
                            "{}    ·    Ctrl+A — {}    ·    Esc — {}",
                            self.locale.t("screenshot_plugin.tooltip"),
                            self.locale.tr("весь экран", "full screen"),
                            self.locale.tr("отмена", "cancel")
                        ),
                        17.,
                        None,
                    );
                }
                if let Some(b) = &bar {
                    ui.add_enabled_ui(!busy && self.save_dialog.is_none(), |u| {
                        action = self.bar(u, b);
                    });
                }
                if let Some(msg) = &self.status {
                    chip(
                        &p,
                        screen,
                        screen.center_top() + vec2(0., 32.),
                        msg.clone(),
                        14.,
                        bar.as_ref().map(|b| b.panel),
                    );
                }
            });
        if let Some(mut dialog) = self.save_dialog.take() {
            use crate::save_as::Response;
            match dialog.show(ctx, frame, screen, &self.locale) {
                Response::Pending => self.save_dialog = Some(dialog),
                Response::Cancel => ctx.request_repaint(),
                Response::Write(path, replace) => {
                    if let Err(e) = self.export(Cmd::SaveAs, Some((&path, replace)), ctx) {
                        dialog.failed(format!(
                            "{}: {e}",
                            self.locale.tr("Не удалось сохранить", "Could not save")
                        ));
                        self.save_dialog = Some(dialog);
                    }
                    ctx.request_repaint();
                }
            }
            return;
        }
        if busy {
            return;
        }
        typing |= Self::typing(ctx);
        let on_bar = |p| bar.as_ref().is_some_and(|b| b.contains(p));
        if let Some(p) = ctx.pointer_hover_pos().filter(|p| !on_bar(*p)) {
            let cursor = match self.sel.and_then(|s| handle_at(s, p)) {
                Some(0 | 7) => CursorIcon::ResizeNwSe,
                Some(2 | 5) => CursorIcon::ResizeNeSw,
                Some(1 | 6) => CursorIcon::ResizeVertical,
                Some(_) => CursorIcon::ResizeHorizontal,
                None if self.tool == Tool::Move && self.sel.is_some_and(|s| s.contains(p)) => {
                    CursorIcon::Move
                }
                _ => CursorIcon::Crosshair,
            };
            ctx.set_cursor_icon(cursor);
        }
        // Slides are absolute offsets from the original press. Only the last
        // position matters, unlike freehand strokes which need every sample.
        let mut pending_slide = None;
        for e in ctx.input(|i| i.events.clone()) {
            match e {
                Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    ..
                } => {
                    // Release carries the authoritative final position.
                    if let Some(last) = pending_slide.take().filter(|_| pressed) {
                        self.motion(last, ctx);
                    }
                    if pressed {
                        if !on_bar(pos) {
                            self.press(pos);
                        }
                    } else if self.drag.is_some() || self.moving.is_some() {
                        self.release(pos, ctx);
                    }
                }
                Event::PointerMoved(pos) if self.moving.is_some() => pending_slide = Some(pos),
                Event::PointerMoved(pos) if self.drag.is_some() => self.motion(pos, ctx),
                Event::Key {
                    key,
                    modifiers,
                    pressed: true,
                    ..
                } if matches!(key, Key::Delete | Key::Backspace | Key::Enter)
                    && self.drag.is_none()
                    && self.moving.is_none() =>
                {
                    // These three act on the pick, and the text field's focus
                    // decides inside: a backspace in a word is a backspace, not
                    // a deletion. Anything they decline falls through to the
                    // toolbar shortcuts below.
                    if self.edit_key(key, modifiers, typing, ctx) {
                        continue;
                    }
                }
                Event::Key {
                    key,
                    modifiers,
                    pressed: true,
                    repeat,
                    ..
                } if !typing && self.drag.is_none() && self.moving.is_none() => {
                    if self.sel.is_some() && self.nudge(ctx, key, modifiers) {
                        continue;
                    }
                    if repeat {
                        continue;
                    }
                    if key == Key::A && modifiers.ctrl && !modifiers.alt && !modifiers.shift {
                        if let Some(m) = self.area() {
                            // The whole picture, journals included: an undo of a
                            // delete after a Ctrl+A has to land on the new
                            // offset, not on the old one.
                            self.rebase(m.left - self.cap.virt.left, m.top - self.cap.virt.top);
                        }
                        self.sel = Some(self.bounds());
                        self.refresh(ctx);
                    } else if self.sel.is_some() {
                        action = action.or_else(|| self.key(key, modifiers));
                    }
                }
                Event::Copy if !typing && editing && self.drag.is_none() => {
                    action = Some(Cmd::Copy)
                }
                _ => {}
            }
        }
        if let Some(last) = pending_slide {
            self.motion(last, ctx);
        }
        if let Some(cmd) = action {
            self.apply(cmd, ctx);
        }
    }
}
impl eframe::App for App {
    fn update(&mut self, ctx: &Context, frame: &mut eframe::Frame) {
        self.frame(ctx, Some(frame));
    }
}
/// Picking tolerance in physical pixels: a click this close to a 1 px stroke
/// still selects it.
const PICK_SLACK: u32 = 2;

/// Widget id of the annotation text field. The keyboard handler asks whether
/// this field has the focus, so the two must mean the same widget.
const TEXT_FIELD: &str = "annotation-text";

/// Shift that keeps `lo..hi` inside `0..size`, as close to `want` as the area
/// allows.
///
/// The terms are widened to i64 before subtracting: an annotation stamped at
/// the edge of the i32 space makes `-lo` or `size - hi` reach 2^31, one past
/// `i32::MAX`, so the clamp cannot be computed in i32 without wrapping. An
/// extent wider than the area cannot be fitted at all — a frame resized around
/// ink drawn for a bigger one — and then the far edge wins: the annotation is
/// pinned against the wall instead of the drag refusing to move, which reads as
/// a broken tool. `Ann::translate` saturates, so even that shift cannot wrap a
/// coordinate.
fn fit(lo: i32, hi: i32, size: i32, want: i32) -> i32 {
    let (lo, hi, size, want) = (lo as i64, hi as i64, size.max(0) as i64, want as i64);
    let left = -lo;
    let right = size - hi;
    // The feasible shift can reach 2^31 at the i32 wall; `as` truncates, so
    // narrow explicitly or the shift would wrap to the other side.
    want.max(left)
        .min(right)
        .clamp(i32::MIN as i64, i32::MAX as i64) as i32
}

fn handle_at(r: Rect, p: Pos2) -> Option<usize> {
    handle_points(r)
        .iter()
        .enumerate()
        .map(|(i, h)| (i, h.distance(p)))
        .filter(|(_, d)| *d <= (r.width().min(r.height()) * 0.24).clamp(2., 12.))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}
impl App {
    fn paint_anns(&self, painter: &egui::Painter, clip: Rect) {
        let c32 = |c: [u8; 4]| Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3]);
        // Selection is drawn as a frame around the picked annotation's extent.
        // Committed annotations live in the raster, so there is no vector shape
        // to outline; the box is the honest visual.
        if let Some(ann) = self.pick.and_then(|i| self.anns.get(i)) {
            let (lo, hi) = editor::bounds(ann);
            let to_screen = |q: (i32, i32)| {
                clip.min + egui::vec2(q.0 as f32 / self.scale, q.1 as f32 / self.scale)
            };
            let frame = Rect::from_two_pos(to_screen(lo), to_screen(hi)).expand(2_f32 / self.scale);
            painter.rect_stroke(
                frame,
                2,
                Stroke::new(1.5 / self.scale, ACCENT),
                StrokeKind::Outside,
            );
        }
        if let Some(a) = self.drawing.as_ref() {
            match a {
                Ann::Pen { pts, color, width } | Ann::Marker { pts, color, width } => {
                    let ps: Vec<Pos2> = pts
                        .iter()
                        .map(|p| {
                            clip.min + egui::vec2(p.0 as f32 / self.scale, p.1 as f32 / self.scale)
                        })
                        .collect();
                    if ps.len() >= 2 {
                        painter.add(egui::Shape::line(
                            ps,
                            Stroke::new(
                                *width as f32 / self.scale,
                                if matches!(a, Ann::Marker { .. }) {
                                    c32(*color).gamma_multiply(0.43)
                                } else {
                                    c32(*color)
                                },
                            ),
                        ));
                    }
                }
                Ann::Line { a, b, color, width } => {
                    painter.line_segment(
                        [
                            clip.min + egui::vec2(a.0 as f32 / self.scale, a.1 as f32 / self.scale),
                            clip.min + egui::vec2(b.0 as f32 / self.scale, b.1 as f32 / self.scale),
                        ],
                        Stroke::new(*width as f32 / self.scale, c32(*color)),
                    );
                }
                Ann::Arrow { a, b, color, width } => {
                    let p0 =
                        clip.min + egui::vec2(a.0 as f32 / self.scale, a.1 as f32 / self.scale);
                    let p1 =
                        clip.min + egui::vec2(b.0 as f32 / self.scale, b.1 as f32 / self.scale);
                    let st = Stroke::new(*width as f32 / self.scale, c32(*color));
                    painter.line_segment([p0, p1], st);
                    let dir = (p1 - p0).normalized();
                    let hl = (10.0 + 3. * (*width as f32)) / self.scale;
                    for ang in [2.6f32, -2.6f32] {
                        let rot = egui::vec2(
                            dir.x * ang.cos() - dir.y * ang.sin(),
                            dir.x * ang.sin() + dir.y * ang.cos(),
                        );
                        painter.line_segment([p1, p1 + rot * hl], st);
                    }
                }
                Ann::Rect { a, b, color, width } => {
                    let r = Rect::from_two_pos(
                        clip.min + egui::vec2(a.0 as f32 / self.scale, a.1 as f32 / self.scale),
                        clip.min + egui::vec2(b.0 as f32 / self.scale, b.1 as f32 / self.scale),
                    );
                    painter.rect_stroke(
                        r,
                        0.0,
                        Stroke::new(*width as f32 / self.scale, c32(*color)),
                        egui::StrokeKind::Middle,
                    );
                }
                Ann::Circle { a, b, color, width } => {
                    let p0 = egui::pos2(
                        clip.min.x + a.0 as f32 / self.scale,
                        clip.min.y + a.1 as f32 / self.scale,
                    );
                    let p1 = egui::pos2(
                        clip.min.x + b.0 as f32 / self.scale,
                        clip.min.y + b.1 as f32 / self.scale,
                    );
                    let c = egui::pos2((p0.x + p1.x) / 2.0, (p0.y + p1.y) / 2.0);
                    let radius = (p1 - p0).abs() * 0.5;
                    painter.add(egui::epaint::EllipseShape::stroke(
                        c,
                        radius,
                        Stroke::new(*width as f32 / self.scale, c32(*color)),
                    ));
                }
                Ann::Blur { a, b, .. } => {
                    let pos = |a: (i32, i32)| clip.min + vec2(a.0 as f32, a.1 as f32) / self.scale;
                    let rect = Rect::from_two_pos(pos(*a), pos(*b));
                    painter.rect_filled(rect, 1, ACCENT.gamma_multiply(0.25));
                    painter.rect_stroke(rect, 1, Stroke::new(1_f32, ACCENT), StrokeKind::Inside);
                }
                Ann::Pixelate { a, b, level } => {
                    let pos = |a: (i32, i32)| clip.min + vec2(a.0 as f32, a.1 as f32) / self.scale;
                    let rect = Rect::from_two_pos(pos(*a), pos(*b));
                    painter.rect_filled(rect, 1, Color32::from_black_alpha(60));
                    painter.rect_stroke(
                        rect,
                        1,
                        Stroke::new(1_f32, Color32::WHITE),
                        StrokeKind::Inside,
                    );
                    // Hint the mosaic pitch while the rectangle is small enough
                    // for a grid to stay readable and cheap.
                    let step = editor::effect_size(true, *level) as f32 / self.scale;
                    if rect.width() <= 320. && rect.height() <= 320. && step >= 3. {
                        let grid = Stroke::new(1_f32, Color32::from_white_alpha(70));
                        let mut x = rect.left() + step;
                        while x < rect.right() {
                            painter
                                .line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], grid);
                            x += step;
                        }
                        let mut y = rect.top() + step;
                        while y < rect.bottom() {
                            painter
                                .line_segment([pos2(rect.left(), y), pos2(rect.right(), y)], grid);
                            y += step;
                        }
                    }
                }
                Ann::Badge { pos, number, color } => {
                    let center = egui::pos2(
                        clip.min.x + pos.0 as f32 / self.scale,
                        clip.min.y + pos.1 as f32 / self.scale,
                    );
                    let r = editor::badge_radius(*number) as f32 / self.scale;
                    let fill = c32(*color);
                    // Same rule as the export: the ink is picked from the disc
                    // colour, so preview and result match for opaque fills.
                    let ink = match editor::badge_ink(*color, [0, 0, 0, 0]) {
                        [0, 0, 0, _] => Color32::BLACK,
                        _ => Color32::WHITE,
                    };
                    let disc = (r - 2_f32 / self.scale).max(0.);
                    painter.circle_filled(center, disc, fill);
                    painter.circle_stroke(center, disc, Stroke::new(2_f32 / self.scale, ink));
                    painter.text(
                        center,
                        egui::Align2::CENTER_CENTER,
                        number.to_string(),
                        egui::FontId::proportional(20.0 / self.scale),
                        ink,
                    );
                }
                Ann::Text {
                    pos,
                    text,
                    color,
                    size,
                } => {
                    painter.text(
                        egui::pos2(
                            clip.min.x + pos.0 as f32 / self.scale,
                            clip.min.y + pos.1 as f32 / self.scale,
                        ),
                        egui::Align2::LEFT_TOP,
                        text,
                        egui::FontId::proportional(*size as f32 / self.scale),
                        c32(*color),
                    );
                }
            }
        }
    }
}

fn handle_points(s: Rect) -> [Pos2; 8] {
    let cx = (s.min.x + s.max.x) / 2.0;
    let cy = (s.min.y + s.max.y) / 2.0;
    [
        egui::pos2(s.min.x, s.min.y),
        egui::pos2(cx, s.min.y),
        egui::pos2(s.max.x, s.min.y),
        egui::pos2(s.min.x, cy),
        egui::pos2(s.max.x, cy),
        egui::pos2(s.min.x, s.max.y),
        egui::pos2(cx, s.max.y),
        egui::pos2(s.max.x, s.max.y),
    ]
}

fn move_handle(r: Rect, idx: usize, p: Pos2, out: &mut Rect) {
    let mut min = r.min;
    let mut max = r.max;
    match idx {
        0 => {
            min.x = p.x;
            min.y = p.y;
        }
        1 => {
            min.y = p.y;
        }
        2 => {
            max.x = p.x;
            min.y = p.y;
        }
        3 => {
            min.x = p.x;
        }
        4 => {
            max.x = p.x;
        }
        5 => {
            min.x = p.x;
            max.y = p.y;
        }
        6 => {
            max.y = p.y;
        }
        7 => {
            max.x = p.x;
            max.y = p.y;
        }
        _ => {}
    }
    *out = Rect::from_min_max(min, max);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn two_monitor_edges_roundtrip() {
        let v = Monitor {
            left: -1920,
            top: -880,
            width: 4480,
            height: 2320,
        };
        let a = Monitor {
            left: -416,
            top: 15,
            width: 901,
            height: 612,
        };
        for scale in [1., 1.25, 1.5, 2.] {
            assert_eq!(physical(local(a, v, scale), v, scale), Some(a));
        }
    }
    #[test]
    fn handle_crossover() {
        let r = Rect::from_min_max(pos2(40., 40.), pos2(150., 150.));
        for (idx, p) in handle_points(r).into_iter().enumerate() {
            assert_eq!(handle_at(r, p), Some(idx));
            let mut out = r;
            move_handle(r, idx, pos2(200., 200.), &mut out);
            assert!(Rect::from_two_pos(out.min, out.max).is_positive());
        }
    }
    #[test]
    fn redo_keeps_raster_order_resizes_and_forks() {
        let ctx = Context::default();
        let v = Monitor {
            left: -40,
            top: -20,
            width: 240,
            height: 180,
        };
        let cap = Capture {
            virt: v,
            scale: 1.,
            monitors: vec![crate::capture::CapturedMonitor {
                monitor: v,
                rgba: vec![255; 240 * 180 * 4],
            }],
        };
        let mut app = App::new(
            &ctx,
            cap,
            Config::default(),
            Locale::load("ru").unwrap(),
            None,
        );
        let stroke = |app: &mut App, from, to| {
            app.press(from);
            app.release(to, &ctx);
        };
        let key = |app: &mut App, k: Key, m: egui::Modifiers| {
            let command = app.key(k, m).expect("history shortcut");
            app.apply(command, &ctx);
        };
        let ctrl = egui::Modifiers::CTRL;
        stroke(&mut app, pos2(20., 20.), pos2(200., 160.));
        key(&mut app, Key::Y, ctrl);
        assert!(app.anns.is_empty());
        app.tool = Tool::Line;
        stroke(&mut app, pos2(55., 60.), pos2(110., 85.));
        let line = app.image.as_ref().unwrap().pixels.clone();
        app.tool = Tool::Blur;
        stroke(&mut app, pos2(40., 40.), pos2(140., 115.));
        let both = app.image.as_ref().unwrap().pixels.clone();
        assert_ne!(line, both);
        key(&mut app, Key::Z, ctrl);
        assert_eq!(app.image.as_ref().unwrap().pixels, line);
        key(&mut app, Key::Z, ctrl);
        assert!(app.image.is_none());
        key(&mut app, Key::Y, ctrl);
        assert_eq!(app.image.as_ref().unwrap().pixels, line);
        // A degenerate blur does not count as a new edit.
        stroke(&mut app, pos2(55., 55.), pos2(55., 55.));
        key(&mut app, Key::Z, ctrl | egui::Modifiers::SHIFT);
        assert_eq!(app.image.as_ref().unwrap().pixels, both);
        let mut shifted = app.anns.clone();
        for ann in &mut shifted {
            ann.translate(-10, -5);
        }
        key(&mut app, Key::Z, ctrl);
        stroke(&mut app, pos2(20., 20.), pos2(30., 25.));
        key(&mut app, Key::Y, ctrl);
        assert_eq!(app.anns, shifted);
        key(&mut app, Key::Z, ctrl);
        app.tool = Tool::Rect;
        stroke(&mut app, pos2(60., 50.), pos2(80., 90.));
        let branch = app.anns.clone();
        key(&mut app, Key::Y, ctrl);
        assert_eq!(app.anns, branch);
        key(&mut app, Key::Z, ctrl);
        stroke(&mut app, pos2(5., 5.), pos2(120., 120.));
        key(&mut app, Key::Y, ctrl);
        assert!(app.anns.is_empty() && app.image.is_none());
        assert_eq!(app.key(Key::Y, ctrl | egui::Modifiers::ALT), None);
        assert_eq!(app.key(Key::Z, egui::Modifiers::SHIFT), None);
    }

    #[test]
    fn bottom_selection_keeps_toolbar_visible_and_clickable() {
        let main = Monitor {
            left: 0,
            top: 0,
            width: 2560,
            height: 1440,
        };
        let right = Monitor {
            left: 2560,
            top: 0,
            width: 1920,
            height: 1080,
        };
        let desktop = Monitor {
            width: 4480,
            ..main
        };
        let ctx = Context::default();
        let mut app = App::new(
            &ctx,
            Capture {
                virt: desktop,
                scale: 1.,
                monitors: vec![],
            },
            Config::default(),
            Locale::load("ru").unwrap(),
            None,
        );
        // Only geometry matters here; avoid allocating two desktop-sized textures.
        app.background = vec![(main, Tiles(vec![])), (right, Tiles(vec![]))];
        let frame = |app: &mut App, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(app.bounds()),
                    events,
                    ..Default::default()
                },
                |ctx| app.frame(ctx, None),
            )
        };
        let button = |pos, pressed| Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: Default::default(),
        };
        let a = pos2(150., 1320.);
        let b = pos2(690., 1439.);
        let _ = frame(&mut app, vec![]);
        let _ = frame(&mut app, vec![Event::PointerMoved(a), button(a, true)]);
        let _ = frame(&mut app, vec![Event::PointerMoved(b), button(b, false)]);
        let out = frame(&mut app, vec![]);
        let screen = local(main, desktop, 1.);
        assert_eq!(app.display(), screen);
        let sel = app.sel.unwrap();
        assert!(app.cfg.general.vertical_toolbar);
        let bar = Bar::vertical(screen, sel, true, false, None);
        assert!(screen.contains_rect(bar.panel) && bar.main.left() > sel.right());
        assert!(out.shapes.iter().any(
            |s| matches!(&s.shape,egui::Shape::Rect(r) if r.rect==bar.main && r.fill==ui::Chrome::new(ctx.style().visuals.dark_mode).bg)
        ));
        let idx = BUTTONS
            .iter()
            .position(|b| b.0 == Cmd::Use(Tool::Rect))
            .unwrap();
        let at = bar.buttons[idx].center();
        let _ = frame(&mut app, vec![Event::PointerMoved(at)]);
        let _ = frame(&mut app, vec![button(at, true)]);
        let _ = frame(&mut app, vec![button(at, false)]);
        assert_eq!(app.tool, Tool::Rect);
        assert_eq!(app.sel, Some(sel));

        for vertical in [false, true] {
            let place = if vertical { Bar::place } else { Bar::vertical };
            let at = place(screen, sel, true, false, None).buttons[0].center();
            let _ = frame(&mut app, vec![Event::PointerMoved(at)]);
            let _ = frame(&mut app, vec![button(at, true)]);
            let _ = frame(&mut app, vec![button(at, false)]);
            assert_eq!(app.cfg.general.vertical_toolbar, vertical);
            assert_eq!(app.sel, Some(sel));
            assert_eq!(app.tool, Tool::Rect);
            let _ = frame(&mut app, vec![]);
        }
        // One X11 root texture, two distinct active outputs and a gap below the right one.
        app.background = vec![(desktop, Tiles(vec![]))];
        app.set_displays(vec![main, right]);
        let edge = Rect::from_min_size(pos2(2200., 1320.), vec2(350., 119.));
        app.sel = Some(edge);
        assert_eq!(app.display(), screen);
        for side in [None, Some(true), Some(false)] {
            for layout in [Bar::vertical, Bar::place] {
                let bar = layout(app.display(), edge, true, true, side);
                assert!(screen.contains_rect(bar.panel));
                assert!(bar.buttons.iter().all(|r| screen.contains_rect(*r)));
            }
        }
        // A selection spanning both monitors must still follow the larger
        // visible part, regardless of enumeration order or fractional DPI.
        for scale in [1., 1.25, 1.5] {
            app.scale = scale;
            for _ in 0..2 {
                app.displays.reverse();
                for (left, top, expected) in
                    [(150, 1320, main), (2200, 900, main), (2500, 900, right)]
                {
                    let selection = Monitor {
                        left,
                        top,
                        width: 540,
                        height: 119,
                    };
                    app.sel = Some(local(selection, desktop, scale));
                    assert_eq!(app.display(), local(expected, desktop, scale));
                }
            }
        }
    }

    #[test]
    fn input_events_move_resize_undo() {
        let ctx = Context::default();
        let v = Monitor {
            left: -100,
            top: 0,
            width: 400,
            height: 300,
        };
        let cap = Capture {
            virt: v,
            scale: 1.,
            monitors: vec![crate::capture::CapturedMonitor {
                monitor: v,
                rgba: vec![255; 480000],
            }],
        };
        let mut app = App::new(
            &ctx,
            cap,
            Config::default(),
            Locale::load("ru").unwrap(),
            None,
        );
        app.press(pos2(300., 200.));
        app.release(pos2(20., 20.), &ctx);
        assert_eq!(app.area().unwrap().width, 280);
        app.press(pos2(60., 60.));
        app.release(pos2(90., 90.), &ctx);
        assert_eq!(app.anns.len(), 1);
        app.tool = Tool::Blur;
        app.press(pos2(50., 50.));
        app.release(pos2(110., 110.), &ctx);
        assert_eq!(app.anns.len(), 2);
        app.apply(Cmd::Undo, &ctx);
        assert_eq!(app.anns.len(), 1);
        assert_ne!(app.image.as_ref().unwrap().pixels[(40 * 280 + 40) * 4], 255);
        app.press(pos2(20., 20.));
        app.release(pos2(30., 30.), &ctx);
        assert_eq!(app.area().unwrap().width, 270);
        assert_ne!(app.image.as_ref().unwrap().pixels[(30 * 270 + 30) * 4], 255);
        app.tool = Tool::Move;
        app.press(pos2(65., 70.));
        app.release(pos2(400., 300.), &ctx);
        let b = app.area().unwrap();
        assert_eq!((b.left, b.top), (30, 130));
        assert_eq!(
            app.key(Key::S, egui::Modifiers::CTRL | egui::Modifiers::SHIFT),
            Some(Cmd::SaveAs)
        );
        assert_eq!(app.key(Key::S, egui::Modifiers::CTRL), Some(Cmd::Save));
        assert!(app.key(Key::O, egui::Modifiers::CTRL).is_none());
        assert_eq!(
            app.key(Key::O, egui::Modifiers::NONE),
            Some(Cmd::Use(Tool::Circle))
        );
        assert!(app.key(Key::P, egui::Modifiers::CTRL).is_none());
        assert_eq!(
            app.key(Key::P, egui::Modifiers::NONE),
            Some(Cmd::Use(Tool::Pen))
        );
        assert!(app.key(Key::A, egui::Modifiers::CTRL).is_none());
        assert_eq!(
            app.key(Key::A, egui::Modifiers::NONE),
            Some(Cmd::Use(Tool::Arrow))
        );
    }
    #[test]
    fn pixelate_and_badges_join_the_same_history() {
        let ctx = Context::default();
        let v = Monitor {
            left: 0,
            top: 0,
            width: 240,
            height: 180,
        };
        // A gradient makes the mosaic visible: a flat fill would be a no-op.
        let mut rgba = vec![0u8; 240 * 180 * 4];
        for y in 0..180u32 {
            for x in 0..240u32 {
                let o = ((y * 240 + x) * 4) as usize;
                rgba[o] = (x % 256) as u8;
                rgba[o + 1] = (y % 256) as u8;
                rgba[o + 2] = 128;
                rgba[o + 3] = 255;
            }
        }
        let cap = Capture {
            virt: v,
            scale: 1.,
            monitors: vec![crate::capture::CapturedMonitor { monitor: v, rgba }],
        };
        let mut app = App::new(
            &ctx,
            cap,
            Config::default(),
            Locale::load("ru").unwrap(),
            None,
        );
        let stroke = |app: &mut App, from, to| {
            app.press(from);
            app.release(to, &ctx);
        };
        // Full-screen selection, then one pixelation.
        stroke(&mut app, pos2(0., 0.), pos2(240., 180.));
        app.tool = Tool::Pixelate;
        stroke(&mut app, pos2(30., 30.), pos2(90., 70.));
        assert_eq!(app.anns.len(), 1);
        assert!(matches!(app.anns[0], Ann::Pixelate { .. }));
        let after_pixelate = app.image.as_ref().unwrap().pixels.clone();
        // A click without a drag is not an edit and keeps the redo stack.
        stroke(&mut app, pos2(60., 60.), pos2(60., 60.));
        assert_eq!(app.anns.len(), 1);
        // Undo drops the mosaic, redo brings it back byte for byte.
        app.apply(Cmd::Undo, &ctx);
        assert!(app.anns.is_empty());
        assert!(app.image.is_none());
        app.apply(Cmd::Redo, &ctx);
        assert_eq!(app.image.as_ref().unwrap().pixels, after_pixelate);
        // Badges number themselves in click order.
        let numbers = |app: &App| -> Vec<u32> {
            app.anns
                .iter()
                .filter_map(|a| match a {
                    Ann::Badge { number, .. } => Some(*number),
                    _ => None,
                })
                .collect()
        };
        app.tool = Tool::Badge;
        stroke(&mut app, pos2(120., 100.), pos2(120., 100.));
        stroke(&mut app, pos2(160., 130.), pos2(160., 130.));
        assert_eq!(numbers(&app), vec![1, 2]);
        // Undoing the second badge frees its number again.
        app.apply(Cmd::Undo, &ctx);
        stroke(&mut app, pos2(200., 60.), pos2(200., 60.));
        assert_eq!(numbers(&app), vec![1, 2]);
        // A badge travels with the selection content.
        let before = match app.anns[2] {
            Ann::Badge { pos, .. } => pos,
            _ => unreachable!(),
        };
        for ann in &mut app.anns {
            ann.translate(-20, -20);
        }
        assert_eq!(
            match app.anns[2] {
                Ann::Badge { pos, .. } => pos,
                _ => unreachable!(),
            },
            (before.0 - 20, before.1 - 20)
        );
        // Hotkeys: X selects pixelation, N the numbered badge.
        assert_eq!(
            app.key(Key::X, egui::Modifiers::NONE),
            Some(Cmd::Use(Tool::Pixelate))
        );
        assert_eq!(
            app.key(Key::N, egui::Modifiers::NONE),
            Some(Cmd::Use(Tool::Badge))
        );
    }

    /// The toolbar swatch must promise the thickness the exporter paints, at
    /// every display scale. Before this the swatch used `px` points, so a 3 px
    /// line looked 25-50 % thicker in the toolbar on a 125-150 % display.
    #[test]
    fn swatch_matches_the_exported_thickness_at_every_scale() {
        for scale in [1.0f32, 1.25, 1.5, 1.75, 2.0] {
            for px in [1u32, 3, 7, 9, 13, 21] {
                let painted = swatch_width(px, scale) * scale;
                assert!(
                    (painted - px as f32).abs() < 0.01,
                    "{px} px at scale {scale} painted {painted}"
                );
            }
        }
        // A degenerate scale cannot produce NaN, infinity or a zero-width line.
        for scale in [0.0f32, -1.0, f32::MIN_POSITIVE, 100.0] {
            let w = swatch_width(3, scale);
            assert!(w.is_finite() && w > 0., "scale {scale} gave {w}");
        }
    }

    #[test]
    fn move_tool_picks_the_topmost_annotation_and_keeps_the_frame_drag() {
        let ctx = Context::default();
        let v = Monitor {
            left: 0,
            top: 0,
            width: 240,
            height: 180,
        };
        let cap = Capture {
            virt: v,
            scale: 1.,
            monitors: vec![crate::capture::CapturedMonitor {
                monitor: v,
                rgba: vec![255; 240 * 180 * 4],
            }],
        };
        let mut app = App::new(
            &ctx,
            cap,
            Config::default(),
            Locale::load("ru").unwrap(),
            None,
        );
        let stroke = |app: &mut App, from, to| {
            app.press(from);
            app.release(to, &ctx);
        };
        app.tool = Tool::Pen;
        stroke(&mut app, pos2(10., 10.), pos2(230., 170.));
        app.tool = Tool::Line;
        stroke(&mut app, pos2(30., 30.), pos2(90., 50.));
        app.tool = Tool::Rect;
        stroke(&mut app, pos2(40., 60.), pos2(120., 110.));
        assert_eq!(app.anns.len(), 2);

        // The rectangle was drawn last, so it is on top of the line where they
        // would overlap; picking answers with its index. The click goes on the
        // rectangle's stroke — a click in the hollow middle is not its ink.
        app.tool = Tool::Move;
        app.press(pos2(40., 80.));
        assert_eq!(app.pick, Some(1), "topmost annotation wins");
        assert!(app.drag.is_none(), "picking must not start a frame drag");
        app.release(pos2(40., 80.), &ctx);
        app.press(pos2(60., 80.));
        assert_eq!(app.pick, None, "the hollow middle is not pickable");
        app.release(pos2(60., 80.), &ctx);

        // Empty canvas: no pick, and V still drags the frame.
        app.press(pos2(200., 150.));
        assert_eq!(app.pick, None);
        assert!(matches!(app.drag, Some(Drag::Move(..))), "frame drag kept");
        app.release(pos2(200., 150.), &ctx);

        // A new annotation invalidates the index.
        app.press(pos2(40., 80.));
        assert_eq!(app.pick, Some(1));
        app.tool = Tool::Line;
        stroke(&mut app, pos2(150., 20.), pos2(200., 20.));
        assert_eq!(app.pick, None, "new annotation clears the pick");

        // So does undo, which shifts every later index.
        app.tool = Tool::Move;
        app.press(pos2(40., 80.));
        assert_eq!(app.pick, Some(1));
        app.apply(Cmd::Undo, &ctx);
        assert_eq!(app.pick, None, "undo clears the pick");
        assert_eq!(app.anns.len(), 2);
    }

    #[test]
    fn switching_tools_drops_the_selection_frame() {
        let ctx = Context::default();
        let v = Monitor {
            left: 0,
            top: 0,
            width: 240,
            height: 180,
        };
        let cap = Capture {
            virt: v,
            scale: 1.,
            monitors: vec![crate::capture::CapturedMonitor {
                monitor: v,
                rgba: vec![255; 240 * 180 * 4],
            }],
        };
        let mut app = App::new(
            &ctx,
            cap,
            Config::default(),
            Locale::load("ru").unwrap(),
            None,
        );
        app.tool = Tool::Rect;
        // Start with a full-canvas frame, which is what the real UI has once
        // the user has chosen the capture area; without it a click only starts
        // a new frame and draws nothing.
        app.sel = Some(app.bounds());
        app.press(pos2(40., 60.));
        app.release(pos2(120., 110.), &ctx);
        assert_eq!(app.anns.len(), 1);

        // Move picks the rectangle by its stroke and shows the frame.
        app.tool = Tool::Move;
        app.press(pos2(40., 80.));
        assert_eq!(app.pick, Some(0));
        app.release(pos2(40., 80.), &ctx);

        // Choosing a drawing tool drops the frame: the new tool cannot move
        // the annotation any more, so a leftover frame would be a dead handle.
        app.apply(Cmd::Use(Tool::Pen), &ctx);
        assert_eq!(app.pick, None, "switching tools clears the pick");
        assert_eq!(app.tool, Tool::Pen);
        assert!(!app.show_color, "the colour popup closes as before");

        // The reset is not one-way: Move can pick the same annotation again,
        // which proves the assertion above is about the reset and not about a
        // click that never landed.
        app.apply(Cmd::Use(Tool::Move), &ctx);
        app.press(pos2(40., 80.));
        assert_eq!(app.pick, Some(0));
        app.apply(Cmd::Use(Tool::Badge), &ctx);
        assert_eq!(app.pick, None);
    }

    /// A 240×180 screen with one monitor and no selection: the stage the Move
    /// tool gestures below play on.
    #[test]
    fn slide_batch_preserves_release_cancel_and_export_pixels() {
        let (ctx, mut app) = stage();
        app.sel = Some(app.bounds());
        app.tool = Tool::Rect;
        app.press(pos2(30., 40.));
        app.release(pos2(110., 120.), &ctx);
        let original = app.image.as_ref().unwrap().pixels.clone();
        let buf = app.image.as_ref().unwrap().pixels.as_ptr();
        let drag = |app: &mut App, release: bool| {
            let mut events: Vec<_> = (0..8)
                .map(|j| Event::PointerMoved(pos2(40. + j as f32, 80.)))
                .collect();
            if release {
                events.push(Event::PointerButton {
                    pos: pos2(63., 80.),
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                });
            }
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: app.sel,
                    events,
                    ..Default::default()
                },
                |ctx| app.frame(ctx, None),
            );
            let m = app.area().unwrap();
            let im = app.image.as_ref().unwrap();
            assert_eq!(im.pixels.as_ptr(), buf);
            assert_eq!(
                im.pixels,
                editor::rasterize(&app.cap.crop(m), m.width, m.height, &app.anns)
            );
        };
        app.tool = Tool::Move;
        app.press(pos2(30., 80.));
        drag(&mut app, false);
        assert_eq!(editor::bounds(&app.anns[0]).0 .0, 47);
        assert!(app.escape(&ctx));
        assert_eq!(app.image.as_ref().unwrap().pixels, original);
        app.press(pos2(30., 80.));
        drag(&mut app, true);
        assert_eq!(editor::bounds(&app.anns[0]).0 .0, 63);
        let moved = app.image.as_ref().unwrap().pixels.clone();
        assert_ne!(original, moved);
        app.apply(Cmd::Undo, &ctx);
        assert_eq!(app.image.as_ref().unwrap().pixels, original);
        app.apply(Cmd::Redo, &ctx);
        assert_eq!(app.image.as_ref().unwrap().pixels, moved);
    }

    #[test]
    fn freehand_keeps_every_sample_in_a_frame() {
        for tool in [Tool::Pen, Tool::Marker] {
            let (ctx, mut app) = stage();
            app.sel = Some(app.bounds());
            app.tool = tool;
            app.press(pos2(30., 40.));
            let events = vec![
                Event::PointerMoved(pos2(40., 80.)),
                Event::PointerMoved(pos2(80., 40.)),
            ];
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: app.sel,
                    events,
                    ..Default::default()
                },
                |ctx| app.frame(ctx, None),
            );
            app.release(pos2(110., 120.), &ctx);
            match &app.anns[0] {
                Ann::Pen { pts, .. } | Ann::Marker { pts, .. } => {
                    assert_eq!(pts, &[(30, 40), (40, 80), (80, 40), (110, 120)])
                }
                _ => panic!("expected a freehand stroke"),
            }
        }
    }

    #[test]
    fn sparse_preview_reconstructs_raster_across_tile_seams() {
        let ctx = Context::default();
        let (w, h) = (1080usize, 1090usize);
        let base: Vec<u8> = (0..w * h)
            .flat_map(|i| [i as u8, (i / 37) as u8, (i / 11) as u8, 255])
            .collect();
        let color = [220, 30, 40, 255];
        let a = (1012, 1019);
        let b = (1040, 1036);
        let width = 7;
        let shapes = [
            Ann::Rect { a, b, width, color },
            Ann::Line { a, b, width, color },
            Ann::Arrow {
                a: b,
                b: a,
                width,
                color,
            },
            Ann::Circle { a, b, width, color },
            Ann::Pen {
                pts: vec![a, b],
                width,
                color,
            },
            Ann::Marker {
                pts: vec![a, b, a],
                width,
                color,
            },
            Ann::Badge {
                pos: a,
                number: 105,
                color,
            },
            Ann::Blur { a, b, level: 1 },
            Ann::Pixelate { a, b, level: 2 },
            Ann::Rect {
                a: (-20, -3),
                b: (11, 12),
                color,
                width,
            },
            Ann::Rect {
                a: (i32::MIN, 9),
                b: (-40, 50),
                color,
                width,
            },
        ];
        for anns in shapes
            .iter()
            .map(std::slice::from_ref)
            .chain([shapes.as_slice()])
        {
            let pixels = editor::rasterize(&base, w as u32, h as u32, anns);
            let preview = Tiles::preview(&ctx, &pixels, w, h, anns);
            let delta = ctx.tex_manager().write().take_delta();
            let mut canvas = base.clone();
            let mut bytes = 0;
            for (tex, rect) in &preview.0 {
                let update = &delta.set.iter().find(|(id, _)| *id == tex.id()).unwrap().1;
                let egui::ImageData::Color(img) = &update.image else {
                    panic!("expected colour image")
                };
                let [tw, th] = img.size;
                bytes += tw * th * 4;
                for (i, pixel) in img.pixels.iter().enumerate() {
                    let j =
                        4 * ((rect.top() as usize + i / tw) * w + rect.left() as usize + i % tw);
                    canvas[j..j + 4].copy_from_slice(&pixel.to_array());
                }
            }
            assert!(bytes < base.len() / 10);
            assert!(canvas == pixels, "missing pixels for {anns:?}");
        }
        let text = Ann::Text {
            pos: (50, 60),
            text: "Яg".into(),
            color,
            size: 18,
        };
        let tiles = Tiles::preview(&ctx, &base, w, h, &[text]);
        assert_eq!(
            tiles
                .0
                .iter()
                .map(|(_, r)| r.area() as usize)
                .sum::<usize>(),
            w * h
        );
    }

    fn stage() -> (Context, App) {
        let ctx = Context::default();
        let v = Monitor {
            left: 0,
            top: 0,
            width: 240,
            height: 180,
        };
        let cap = Capture {
            virt: v,
            scale: 1.,
            monitors: vec![crate::capture::CapturedMonitor {
                monitor: v,
                rgba: vec![255; 240 * 180 * 4],
            }],
        };
        let app = App::new(
            &ctx,
            cap,
            Config::default(),
            Locale::load("ru").unwrap(),
            None,
        );
        (ctx, app)
    }

    /// One drag of a picked annotation is one history step: the geometry
    /// follows the pointer while the button is down, the z-order and the pick
    /// survive, and a single undo puts the annotation back.
    #[test]
    fn moving_a_pick_is_one_undo_step_and_redo_restores_it() {
        let (ctx, mut app) = stage();
        app.sel = Some(app.bounds());
        app.tool = Tool::Rect;
        app.press(pos2(30., 40.));
        app.release(pos2(110., 120.), &ctx);
        app.press(pos2(140., 30.));
        app.release(pos2(200., 90.), &ctx);
        assert_eq!(app.anns.len(), 2);
        let base = app.anns.clone();

        // Grab the lower rectangle by its left edge and slide it 25 px right
        // and 10 px down.
        app.tool = Tool::Move;
        app.press(pos2(30., 80.));
        assert_eq!(app.pick, Some(0));
        assert!(
            app.drag.is_none(),
            "a pick slides the annotation, it does not start a frame drag"
        );
        app.motion(pos2(55., 90.), &ctx);
        assert_eq!(
            editor::bounds(&app.anns[0]),
            ((55, 50), (135, 130)),
            "the annotation has to follow the pointer before the button is up"
        );
        let moved = app.anns.clone();
        app.release(pos2(55., 90.), &ctx);
        assert_eq!(app.anns, moved, "release keeps what the drag showed");
        assert_eq!(app.anns.len(), 2, "a move never adds or drops an entry");
        assert_eq!(app.anns[1], base[1], "the other annotation is untouched");
        assert_eq!(app.pick, Some(0), "the moved annotation stays picked");
        assert_eq!(
            app.steps.len(),
            3,
            "two additions and exactly one step for the gesture"
        );

        app.apply(Cmd::Undo, &ctx);
        assert_eq!(app.anns, base, "one undo takes back the whole gesture");
        assert_eq!(app.pick, None, "undo drops the pick as it always did");
        assert_eq!(app.anns.len(), 2, "the annotation is not removed");
        app.apply(Cmd::Redo, &ctx);
        assert_eq!(app.anns, moved, "redo replays the shift");
        assert_eq!(app.steps.len(), 3);
    }

    /// A slide may never push an annotation out of the selection: the drag is
    /// clamped at the area edge and the clamp is part of the journalled delta,
    /// so undo and redo agree on where it landed.
    #[test]
    fn a_slide_stops_at_the_selection_edge() {
        let (ctx, mut app) = stage();
        app.press(pos2(20., 20.));
        app.release(pos2(120., 100.), &ctx);
        assert_eq!(app.area().map(|m| (m.width, m.height)), Some((100, 80)));
        app.tool = Tool::Rect;
        app.press(pos2(40., 40.));
        app.release(pos2(100., 80.), &ctx);
        assert_eq!(editor::bounds(&app.anns[0]), ((20, 20), (80, 60)));
        let base = app.anns.clone();

        app.tool = Tool::Move;
        app.press(pos2(40., 60.));
        assert_eq!(app.pick, Some(0));
        // Way past the bottom-right corner of the frame.
        app.motion(pos2(220., 180.), &ctx);
        assert_eq!(
            editor::bounds(&app.anns[0]),
            ((40, 40), (100, 80)),
            "the box stops with its far edges on the frame edges"
        );
        app.release(pos2(220., 180.), &ctx);
        let (lo, hi) = editor::bounds(&app.anns[0]);
        assert!(
            lo.0 >= 0 && lo.1 >= 0 && hi.0 <= 100 && hi.1 <= 80,
            "clamped to the 100x80 area, got {lo:?}..{hi:?}"
        );

        app.apply(Cmd::Undo, &ctx);
        assert_eq!(app.anns, base);
        app.apply(Cmd::Redo, &ctx);
        assert_eq!(editor::bounds(&app.anns[0]), ((40, 40), (100, 80)));
    }

    /// A move is a normal edit: a new annotation after undo forks the history
    /// and the undone shift must not come back.
    #[test]
    fn a_new_edit_after_undo_drops_the_redo_of_a_move() {
        let (ctx, mut app) = stage();
        app.sel = Some(app.bounds());
        app.tool = Tool::Rect;
        app.press(pos2(40., 40.));
        app.release(pos2(100., 100.), &ctx);
        let base = app.anns.clone();

        app.tool = Tool::Move;
        app.press(pos2(40., 70.));
        assert_eq!(app.pick, Some(0));
        app.motion(pos2(70., 70.), &ctx);
        app.release(pos2(70., 70.), &ctx);
        assert_ne!(app.anns, base, "the gesture has to have moved something");
        assert_eq!(editor::bounds(&app.anns[0]), ((70, 40), (130, 100)));

        app.apply(Cmd::Undo, &ctx);
        assert_eq!(app.anns, base);
        assert_eq!(app.redo.len(), 1);

        app.tool = Tool::Line;
        app.press(pos2(150., 150.));
        app.release(pos2(200., 160.), &ctx);
        assert_eq!(app.anns.len(), 2);
        assert!(
            app.redo.is_empty(),
            "a fresh edit drops the redo stack, moves included"
        );
        app.apply(Cmd::Redo, &ctx);
        assert_eq!(app.anns.len(), 2);
        assert_eq!(app.anns[0], base[0], "the dropped shift cannot come back");
    }

    /// i32 edges: the clamp is computed wide enough not to wrap, and a
    /// saturated translation stays put instead of flying to the far side.
    #[test]
    fn the_slide_clamp_survives_i32_edges() {
        assert_eq!(fit(0, 100, 200, 50), 50);
        assert_eq!(fit(0, 100, 200, 150), 100, "the far edge stops the shift");
        assert_eq!(fit(0, 100, 200, -150), 0, "the near edge stops the shift");
        // One past i32::MAX on either side: the widenings must not wrap.
        assert_eq!(fit(i32::MIN, i32::MIN, 10, i32::MAX), i32::MAX);
        assert_eq!(fit(0, i32::MAX, 100, i32::MAX), 100 - i32::MAX);
        assert_eq!(fit(0, i32::MAX, i32::MAX, i32::MIN), 0);

        let mut ann = Ann::Text {
            pos: (i32::MAX, i32::MAX),
            text: "x".into(),
            color: [255; 4],
            size: 14,
        };
        ann.translate(i32::MAX, i32::MAX);
        assert_eq!(
            editor::bounds(&ann),
            ((i32::MAX, i32::MAX), (i32::MAX, i32::MAX)),
            "a saturated translate stays at the wall"
        );

        // The whole slide, with an annotation stamped at the edge of the i32
        // space: it must land ordered and inside the frame, not wrap around.
        let (_ctx, mut app) = stage();
        app.sel = Some(app.bounds());
        let ann = Ann::Badge {
            pos: (i32::MAX - 4, i32::MAX - 4),
            number: 1,
            color: [255, 255, 255, 255],
        };
        app.anns = vec![ann.clone()];
        app.pick = Some(0);
        app.moving = Some(Sliding {
            idx: 0,
            from: (0, 0),
            base: ann,
            dx: 0,
            dy: 0,
        });
        assert!(app.slide((240, 180)));
        let (lo, hi) = editor::bounds(&app.anns[0]);
        assert!(lo.0 <= hi.0 && lo.1 <= hi.1, "bounds stay ordered");
        assert!(
            hi.0 <= 240 && hi.1 <= 180,
            "an extreme annotation is dragged back inside, got {lo:?}..{hi:?}"
        );
    }

    /// The frame gesture is untouched: a slide never moves the frame, and a
    /// press that hits no annotation still starts `Drag::Move` inside the
    /// selection.
    #[test]
    fn the_frame_drag_is_untouched_by_the_slide() {
        let (ctx, mut app) = stage();
        app.press(pos2(20., 20.));
        app.release(pos2(220., 160.), &ctx);
        let frame = app.area().unwrap();
        assert_eq!((frame.width, frame.height), (200, 140));
        app.tool = Tool::Rect;
        app.press(pos2(40., 40.));
        app.release(pos2(100., 90.), &ctx);
        assert_eq!(editor::bounds(&app.anns[0]), ((20, 20), (80, 70)));

        app.tool = Tool::Move;
        app.press(pos2(40., 60.));
        assert_eq!(app.pick, Some(0));
        app.motion(pos2(60., 70.), &ctx);
        app.release(pos2(60., 70.), &ctx);
        assert_eq!(editor::bounds(&app.anns[0]), ((40, 30), (100, 80)));
        assert_eq!(app.area(), Some(frame), "the frame must not follow a pick");

        // Empty canvas: no pick, and V still drags the frame.
        app.press(pos2(200., 140.));
        assert_eq!(app.pick, None);
        assert!(
            matches!(app.drag, Some(Drag::Move(..))),
            "the frame drag is still there"
        );
        app.motion(pos2(210., 150.), &ctx);
        app.release(pos2(210., 150.), &ctx);
        assert_eq!(
            app.area(),
            Some(Monitor {
                left: 30,
                top: 30,
                width: 200,
                height: 140,
            })
        );
        assert_eq!(
            app.steps.len(),
            2,
            "a frame drag is not an annotation edit and does not enter the journal"
        );
    }

    /// Escape cancels the slide in flight — the picture goes back to the
    /// press-time position and no journal entry is written; switching tools
    /// mid-slide commits it once instead of losing the shift.
    #[test]
    fn escape_cancels_the_slide_and_a_tool_switch_commits_it() {
        let (ctx, mut app) = stage();
        app.sel = Some(app.bounds());
        app.tool = Tool::Rect;
        app.press(pos2(40., 40.));
        app.release(pos2(100., 100.), &ctx);
        let base = app.anns.clone();

        app.tool = Tool::Move;
        app.press(pos2(40., 70.));
        assert_eq!(app.pick, Some(0));
        app.motion(pos2(70., 70.), &ctx);
        assert_ne!(app.anns, base, "the gesture has to have moved something");
        app.cancel_move();
        assert_eq!(app.anns, base, "escape puts the annotation back");
        assert!(app.moving.is_none());
        assert_eq!(app.steps.len(), 1, "a cancelled gesture leaves no step");

        // A second gesture that ends in a tool switch keeps its shift.
        app.press(pos2(40., 70.));
        assert_eq!(app.pick, Some(0));
        app.motion(pos2(70., 70.), &ctx);
        app.apply(Cmd::Use(Tool::Pen), &ctx);
        assert_eq!(app.anns.len(), 1);
        assert_eq!(app.steps.len(), 2, "the abandoned slide is committed once");
        assert_eq!(editor::bounds(&app.anns[0]), ((70, 40), (130, 100)));
    }

    #[test]
    fn classic_plus_effect_history_and_pixels() {
        let mut a = Ann::Pixelate {
            a: (0, 0),
            b: (16, 16),
            level: 1,
        };
        let src: Vec<u8> = (0..256).flat_map(|x| [x as u8, 0, 0, 255]).collect();
        let mut raster = Vec::new();
        for n in 0..3 {
            assert!(set_style(&mut a, Style::Strength(n)));
            assert_eq!(style_of(&a, Field::Strength), Some(Style::Strength(n)));
            raster.push(editor::rasterize(&src, 16, 16, std::slice::from_ref(&a)));
        }
        assert_ne!(raster[0], raster[1]);
        assert_ne!(raster[1], raster[2]);
    }
    #[test]
    fn classic_plus_effect_undo_redo_and_context() {
        let ctx = Context::default();
        let v = Monitor {
            left: 0,
            top: 0,
            width: 240,
            height: 180,
        };
        let cap = Capture {
            virt: v,
            scale: 1.,
            monitors: vec![crate::capture::CapturedMonitor {
                monitor: v,
                rgba: (0..240 * 180).flat_map(|x| [x as u8, 0, 0, 255]).collect(),
            }],
        };
        let mut app = App::new(
            &ctx,
            cap,
            Config::default(),
            Locale::load("ru").unwrap(),
            Some(v),
        );
        for tool in [Tool::Blur, Tool::Pixelate] {
            app.apply(Cmd::Use(tool), &ctx);
            app.apply(Cmd::Strength(1), &ctx);
            app.press(pos2(20., 20.));
            app.release(pos2(90., 90.), &ctx);
            let before = app.image.as_ref().unwrap().pixels.clone();
            app.apply(Cmd::Use(Tool::Move), &ctx);
            app.press(pos2(43., 48.));
            app.release(pos2(43., 48.), &ctx);
            assert!(app.effect().is_some());
            assert!(app.has_style());
            app.apply(Cmd::Strength(2), &ctx);
            let after = app.image.as_ref().unwrap().pixels.clone();
            assert_ne!(before, after);
            app.apply(Cmd::Undo, &ctx);
            assert!(app.image.as_ref().unwrap().pixels == before);
            app.apply(Cmd::Redo, &ctx);
            assert!(app.image.as_ref().unwrap().pixels == after);
        }
        app.apply(Cmd::Use(Tool::Badge), &ctx);
        assert!(!app.has_style());
        app.apply(Cmd::Use(Tool::Text), &ctx);
        assert!(app.has_style());
        assert_eq!(app.key(Key::F6, egui::Modifiers::NONE), Some(Cmd::Flip));
    }
    #[test]
    fn style_levels_reach_new_annotations_and_spare_old_ones() {
        let ctx = Context::default();
        let v = Monitor {
            left: 0,
            top: 0,
            width: 240,
            height: 180,
        };
        let cap = Capture {
            virt: v,
            scale: 1.,
            monitors: vec![crate::capture::CapturedMonitor {
                monitor: v,
                rgba: vec![255; 240 * 180 * 4],
            }],
        };
        let mut app = App::new(
            &ctx,
            cap,
            Config::default(),
            Locale::load("ru").unwrap(),
            None,
        );
        let stroke = |app: &mut App, from, to| {
            app.press(from);
            app.release(to, &ctx);
        };
        // Defaults keep the 0.1.4 look: 3 px pen, 13 px marker, 20 px text.
        assert_eq!(
            (
                editor::stroke_width(app.stroke_level),
                editor::marker_width(app.stroke_level),
                editor::text_size(app.text_level)
            ),
            (3, 13, 20)
        );
        stroke(&mut app, pos2(10., 10.), pos2(230., 170.));
        app.tool = Tool::Line;
        stroke(&mut app, pos2(30., 30.), pos2(90., 50.));
        assert!(matches!(app.anns[0], Ann::Line { width: 3, .. }));
        let once = app.image.as_ref().unwrap().pixels.clone();
        // Choosing a level is not an edit: neither history stack moves.
        app.apply(Cmd::Stroke(2), &ctx);
        assert!(app.undone.is_empty() && app.anns.len() == 1);
        assert_eq!(app.image.as_ref().unwrap().pixels, once);
        // The next stroke uses the new level; the old one keeps its width.
        stroke(&mut app, pos2(120., 30.), pos2(200., 60.));
        assert!(matches!(app.anns[0], Ann::Line { width: 3, .. }));
        assert!(matches!(app.anns[1], Ann::Line { width: 7, .. }));
        // Undo/redo carry the whole annotation, width included.
        app.apply(Cmd::Undo, &ctx);
        app.apply(Cmd::Redo, &ctx);
        assert!(matches!(app.anns[1], Ann::Line { width: 7, .. }));
        // Marker and text follow their own tables.
        app.apply(Cmd::Stroke(0), &ctx);
        app.tool = Tool::Marker;
        stroke(&mut app, pos2(120., 100.), pos2(160., 110.));
        match app.anns[2] {
            Ann::Marker { width, .. } => assert_eq!(width, 9),
            _ => panic!("expected a marker"),
        }
        app.apply(Cmd::TextSize(2), &ctx);
        if editor::font_path().is_some() {
            app.tool = Tool::Text;
            app.text_buf = "Hi".into();
            stroke(&mut app, pos2(30., 120.), pos2(30., 120.));
            match app.anns.last().unwrap() {
                Ann::Text { size, .. } => assert_eq!(*size, 32),
                other => panic!("expected text, got {other:?}"),
            }
        }
        // The selector must show the width the active tool really draws: the marker
        // has a wider table, so a pen number would be a false promise.
        app.tool = Tool::Marker;
        assert_eq!(app.style_px(0), 9);
        assert_eq!(app.style_px(2), 21);
        app.tool = Tool::Line;
        assert_eq!(app.style_px(0), 1);
        assert_eq!(app.style_px(2), 7);
        app.tool = Tool::Text;
        assert_eq!(app.style_px(2), 32);
        app.tool = Tool::Blur;
        assert_eq!(app.style_px(2), 7, "non-stroke tools keep the pen table");
        // Out-of-range levels clamp instead of panicking.
        app.apply(Cmd::Stroke(u32::MAX), &ctx);
        app.apply(Cmd::TextSize(u32::MAX), &ctx);
        assert_eq!(app.stroke_level, 2);
        assert_eq!(app.text_level, 2);
        assert_eq!(editor::stroke_width(app.stroke_level), 7);
        assert_eq!(editor::text_size(app.text_level), 32);
    }

    // ---------------------------------------------------------------------
    // SPEC 4c. The batch below deliberately uses nothing but the API that
    // already existed before this slice, so it compiles against the old code
    // and fails on behaviour alone: the proof that the tests bite.
    // ---------------------------------------------------------------------

    /// S2: a style command with a pick restyles that annotation, not just the
    /// next one, and the panel keeps showing the level that was used.
    #[test]
    fn s2_a_stroke_level_restyles_the_picked_annotation() {
        let (ctx, mut app) = stage();
        app.sel = Some(app.bounds());
        app.tool = Tool::Rect;
        app.press(pos2(40., 40.));
        app.release(pos2(120., 110.), &ctx);
        assert!(matches!(app.anns[0], Ann::Rect { width: 3, .. }));
        let base = app.anns.clone();
        let picture = app.image.as_ref().unwrap().pixels.clone();

        app.tool = Tool::Move;
        app.press(pos2(40., 80.));
        assert_eq!(app.pick, Some(0));
        app.release(pos2(40., 80.), &ctx);
        app.apply(Cmd::Stroke(2), &ctx);
        assert!(
            matches!(app.anns[0], Ann::Rect { width: 7, .. }),
            "the picked frame has to take the new thickness, got {:?}",
            app.anns[0]
        );
        assert_eq!(
            app.stroke_level, 2,
            "the panel keeps showing the level the selection uses"
        );
        assert_eq!(app.steps.len(), 2, "an addition and exactly one restyle");
        assert_ne!(
            app.image.as_ref().unwrap().pixels,
            picture,
            "the preview has to be repainted"
        );

        app.apply(Cmd::Undo, &ctx);
        assert_eq!(app.anns, base, "undo puts the old thickness back");
        assert_eq!(app.image.as_ref().unwrap().pixels, picture);
        app.apply(Cmd::Redo, &ctx);
        assert!(matches!(app.anns[0], Ann::Rect { width: 7, .. }));
        assert_eq!(app.image.as_ref().unwrap().pixels.len(), picture.len());
    }

    /// S3: a mosaic has neither colour nor thickness, so a style command must
    /// leave the annotation, the journal and the panel level alone.
    #[test]
    fn s3_a_mosaic_ignores_style_commands() {
        let (ctx, mut app) = stage();
        app.sel = Some(app.bounds());
        app.tool = Tool::Pixelate;
        app.press(pos2(30., 30.));
        app.release(pos2(90., 70.), &ctx);
        assert_eq!(app.anns.len(), 1);
        app.tool = Tool::Move;
        app.press(pos2(50., 50.));
        assert_eq!(app.pick, Some(0), "the whole mosaic box is pickable");
        app.release(pos2(50., 50.), &ctx);
        let steps = app.steps.len();
        app.apply(Cmd::Stroke(2), &ctx);
        app.apply(Cmd::TextSize(2), &ctx);
        assert_eq!(app.stroke_level, 1, "no width to change, no level to sync");
        assert_eq!(app.text_level, 1, "no size to change, no level to sync");
        assert_eq!(app.steps.len(), steps, "a mosaic writes no history");
    }

    /// S4: a command that asks for the value already standing there writes no
    /// step and must not throw the redo stack away.
    #[test]
    fn s4_an_unchanged_style_writes_no_step() {
        let (ctx, mut app) = stage();
        app.sel = Some(app.bounds());
        app.tool = Tool::Rect;
        app.press(pos2(40., 40.));
        app.release(pos2(120., 110.), &ctx);
        app.tool = Tool::Move;
        app.press(pos2(40., 80.));
        app.release(pos2(40., 80.), &ctx);
        assert_eq!(app.pick, Some(0));
        // The same level the frame already has: not an edit.
        let steps = app.steps.len();
        app.apply(Cmd::Stroke(1), &ctx);
        assert_eq!(app.steps.len(), steps);
        // A real change is one step, and the undo it leaves behind must survive
        // a repeat of the value the frame now has.
        app.apply(Cmd::Stroke(2), &ctx);
        assert_eq!(app.steps.len(), steps + 1, "a changed width is one step");
        app.apply(Cmd::Undo, &ctx);
        assert_eq!(app.redo.len(), 1);
        app.press(pos2(40., 80.));
        app.release(pos2(40., 80.), &ctx);
        assert_eq!(app.pick, Some(0));
        app.apply(Cmd::Stroke(1), &ctx);
        assert_eq!(
            app.steps.len(),
            steps,
            "the same width again is not an edit"
        );
        assert_eq!(app.redo.len(), 1, "and it must not fork the history");
    }

    // ---------------------------------------------------------------------
    // SPEC 4c, part two: from here on the tests name the id-based journal, the
    // delete, the text editor and the escape chain. They cannot compile against
    // the old code at all — that is the point of S1.
    // ---------------------------------------------------------------------

    /// Three stacked frames in a row, the way the pick and the journal see them.
    fn three_frames(ctx: &Context, app: &mut App) {
        app.sel = Some(app.bounds());
        app.tool = Tool::Rect;
        for (a, b) in [
            ((20., 20.), (70., 60.)),
            ((90., 20.), (140., 60.)),
            ((160., 20.), (210., 60.)),
        ] {
            app.press(pos2(a.0, a.1));
            app.release(pos2(b.0, b.1), ctx);
        }
    }

    /// A text annotation at a known place, picked with the Move tool.
    fn picked_text(ctx: &Context, app: &mut App, text: &str) {
        app.sel = Some(app.bounds());
        app.tool = Tool::Text;
        app.text_buf = text.to_owned();
        app.press(pos2(40., 40.));
        app.release(pos2(40., 40.), ctx);
        app.tool = Tool::Move;
        app.press(pos2(45., 45.));
        app.release(pos2(45., 45.), ctx);
    }

    /// S1: the journal names annotations by id, so an earlier `Move` still finds
    /// its own shape after a delete in the middle of the stack shifted every
    /// later index.
    #[test]
    fn s1_a_move_step_still_finds_its_annotation_after_a_middle_delete() {
        let (ctx, mut app) = stage();
        three_frames(&ctx, &mut app);
        assert_eq!(app.anns.len(), 3);
        let base = app.anns.clone();
        let ids = app.ids.clone();
        assert_eq!(ids.len(), 3, "one id per annotation");
        assert!(
            ids[0] != ids[1] && ids[1] != ids[2] && ids[0] != ids[2],
            "ids are unique: {ids:?}"
        );

        // Move the third frame: the step records its id, not index 2.
        app.tool = Tool::Move;
        app.press(pos2(160., 40.));
        assert_eq!(app.pick, Some(2));
        app.motion(pos2(170., 50.), &ctx);
        app.release(pos2(170., 50.), &ctx);
        let moved = app.anns.clone();
        assert_ne!(moved, base);

        // Deleting the middle frame shifts every later index by one.
        app.press(pos2(90., 40.));
        assert_eq!(app.pick, Some(1));
        assert!(app.edit_key(Key::Delete, egui::Modifiers::NONE, false, &ctx));
        assert_eq!(app.anns.len(), 2);
        assert_eq!(app.ids, vec![ids[0], ids[2]], "the ids keep their order");
        assert_eq!(app.pick, None, "delete drops the pick");

        // Undo puts the deleted shape back where it stood, under its own id.
        app.apply(Cmd::Undo, &ctx);
        assert_eq!(app.anns.len(), 3);
        assert_eq!(app.ids, ids, "the id returns to its own slot");
        assert_eq!(app.anns[1], base[1], "restored at its old z-position");
        assert_eq!(app.anns[2], moved[2], "the moved shape did not move again");

        // And the move step still resolves to the third shape, by id.
        app.apply(Cmd::Undo, &ctx);
        assert_eq!(app.anns, base, "one undo takes the shift back");
        app.apply(Cmd::Redo, &ctx);
        assert_eq!(app.anns, moved, "redo replays it on the same shape");
        assert_eq!(app.ids, ids);
    }

    /// S7: a style step keeps the annotation where it is in the painting order;
    /// undo and redo must not swap it to the top of the stack.
    #[test]
    fn s7_a_style_step_keeps_the_z_order_both_ways() {
        let (ctx, mut app) = stage();
        three_frames(&ctx, &mut app);
        let base = app.anns.clone();
        let ids = app.ids.clone();
        app.tool = Tool::Move;
        app.press(pos2(90., 40.));
        assert_eq!(app.pick, Some(1), "the middle frame");
        app.release(pos2(90., 40.), &ctx);
        app.apply(Cmd::Stroke(2), &ctx);
        assert!(matches!(app.anns[1], Ann::Rect { width: 7, .. }));
        app.apply(Cmd::Undo, &ctx);
        assert_eq!(app.anns, base, "undo restores the shape in place");
        assert_eq!(app.ids, ids);
        app.apply(Cmd::Redo, &ctx);
        assert_eq!(app.ids, ids, "redo keeps the order too");
        assert!(matches!(app.anns[1], Ann::Rect { width: 7, .. }));
        assert!(matches!(app.anns[0], Ann::Rect { width: 3, .. }));
    }

    /// S2/S10: a palette colour repaints the picked annotation, and undo gives
    /// the old pixels back byte for byte.
    #[test]
    fn s2_a_palette_colour_repaints_the_picked_annotation() {
        let (ctx, mut app) = stage();
        app.sel = Some(app.bounds());
        app.tool = Tool::Rect;
        app.press(pos2(40., 40.));
        app.release(pos2(120., 110.), &ctx);
        let base = app.anns.clone();
        let blue = app.image.as_ref().unwrap().pixels.clone();
        app.tool = Tool::Move;
        app.press(pos2(40., 80.));
        assert_eq!(app.pick, Some(0));
        app.release(pos2(40., 80.), &ctx);

        app.choose_color([20, 20, 20, 255], &ctx);
        assert_eq!(app.color, [20, 20, 20, 255], "the swatch follows the pick");
        assert!(matches!(
            app.anns[0],
            Ann::Rect {
                color: [20, 20, 20, 255],
                ..
            }
        ));
        assert_eq!(app.steps.len(), 2, "one addition, one restyle");
        assert_ne!(app.image.as_ref().unwrap().pixels, blue, "the export moved");

        app.apply(Cmd::Undo, &ctx);
        assert_eq!(app.anns, base, "the old colour comes back");
        assert_eq!(app.image.as_ref().unwrap().pixels, blue);
        assert_eq!(app.redo.len(), 1);
        // A real change after an undo forks the history.
        app.press(pos2(40., 80.));
        assert_eq!(app.pick, Some(0));
        app.apply(Cmd::Stroke(0), &ctx);
        assert_eq!(app.steps.len(), 2);
        assert!(app.redo.is_empty(), "a restyle drops the redo stack");
    }

    /// S2: the text size level resizes the picked text and widens its pick box.
    #[test]
    fn s2_the_text_size_level_resizes_the_picked_text() {
        if editor::font_path().is_none() {
            return;
        }
        let (ctx, mut app) = stage();
        picked_text(&ctx, &mut app, "Hi");
        assert_eq!(app.pick, Some(0));
        assert!(matches!(app.anns[0], Ann::Text { size: 20, .. }));
        let base = app.anns.clone();
        app.apply(Cmd::TextSize(2), &ctx);
        match app.anns[0] {
            Ann::Text { size, .. } => assert_eq!(size, 32),
            ref other => panic!("expected text, got {other:?}"),
        }
        let (_, before) = editor::bounds(&base[0]);
        let (_, after) = editor::bounds(&app.anns[0]);
        assert!(after.0 > before.0, "the pick box follows the bigger text");
        assert_eq!(app.text_level, 2, "the panel shows the size in use");
        assert_eq!(app.steps.len(), 2);
        app.apply(Cmd::Undo, &ctx);
        assert_eq!(app.anns, base);
    }

    /// S3: a text has no thickness and a badge has no size — the command writes
    /// nothing, including the global level the panel shows.
    #[test]
    fn s3_a_text_has_no_thickness_and_a_badge_no_size() {
        if editor::font_path().is_none() {
            return;
        }
        let (ctx, mut app) = stage();
        picked_text(&ctx, &mut app, "Hi");
        app.apply(Cmd::Use(Tool::Badge), &ctx);
        app.press(pos2(150., 120.));
        app.release(pos2(150., 120.), &ctx);
        assert_eq!(app.anns.len(), 2);
        let base = app.anns.clone();
        let steps = app.steps.len();

        app.tool = Tool::Move;
        app.press(pos2(150., 120.));
        assert_eq!(app.pick, Some(1), "the badge");
        app.release(pos2(150., 120.), &ctx);
        app.apply(Cmd::Stroke(2), &ctx);
        app.apply(Cmd::TextSize(2), &ctx);
        assert_eq!(app.anns, base, "a badge has neither thickness nor size");
        assert_eq!(app.steps.len(), steps);
        assert_eq!(
            (app.stroke_level, app.text_level),
            (1, 1),
            "an annotation without the field leaves the panel alone"
        );

        app.press(pos2(45., 45.));
        assert_eq!(app.pick, Some(0), "the text");
        app.release(pos2(45., 45.), &ctx);
        app.apply(Cmd::Stroke(0), &ctx);
        assert_eq!(app.anns, base, "a text has no thickness");
        assert_eq!(app.stroke_level, 1);
        assert_eq!(app.steps.len(), steps);
    }

    /// S5: Enter on a picked text opens the editor on its own text, keys inside
    /// the field belong to the text, and a changed commit is one step.
    #[test]
    fn s5_enter_edits_the_picked_text_and_a_commit_is_one_step() {
        if editor::font_path().is_none() {
            return;
        }
        let (ctx, mut app) = stage();
        picked_text(&ctx, &mut app, "Hi");
        assert_eq!(app.pick, Some(0));
        let id = app.ids[0];
        let base = app.anns.clone();

        assert!(app.edit_key(Key::Enter, egui::Modifiers::NONE, false, &ctx));
        assert_eq!(app.editing, Some(id), "the editor is bound to that shape");
        assert_eq!(app.text_buf, "Hi", "prefilled with its own text");
        assert!(app.focus_text, "and it asks for the keyboard");

        // Inside the field the keys belong to the widget, not to the tool.
        assert!(!app.edit_key(Key::Delete, egui::Modifiers::NONE, true, &ctx));
        assert!(!app.edit_key(Key::Backspace, egui::Modifiers::NONE, true, &ctx));
        assert!(!app.edit_key(Key::Delete, egui::Modifiers::CTRL, false, &ctx));
        assert_eq!(app.anns, base, "typing must not touch the picture");
        assert_eq!(app.pick, Some(0), "nor lose the selection");

        app.text_buf = "Hello".into();
        assert!(app.commit_text(&ctx));
        match &app.anns[0] {
            Ann::Text { text, .. } => assert_eq!(text, "Hello"),
            other => panic!("expected text, got {other:?}"),
        }
        assert_eq!(app.steps.len(), 2, "an addition and one text edit");
        assert_eq!(app.editing, None, "the editor is closed");
        let (_, before) = editor::bounds(&base[0]);
        let (_, after) = editor::bounds(&app.anns[0]);
        assert!(after.0 > before.0, "the pick box follows the longer text");

        app.apply(Cmd::Undo, &ctx);
        assert_eq!(app.anns, base, "undo brings the old text back");
        app.apply(Cmd::Redo, &ctx);
        match &app.anns[0] {
            Ann::Text { text, .. } => assert_eq!(text, "Hello"),
            other => panic!("expected text, got {other:?}"),
        }
    }

    /// S5/S4: a commit that changes nothing, or that is blank, writes no step.
    #[test]
    fn s5_an_unchanged_or_blank_text_writes_no_step() {
        if editor::font_path().is_none() {
            return;
        }
        let (ctx, mut app) = stage();
        picked_text(&ctx, &mut app, "Hi");
        let steps = app.steps.len();
        assert!(app.edit_key(Key::Enter, egui::Modifiers::NONE, false, &ctx));
        assert!(!app.commit_text(&ctx), "the text did not change");
        assert_eq!(app.steps.len(), steps);
        assert_eq!(app.editing, None);

        assert!(app.edit_key(Key::Enter, egui::Modifiers::NONE, false, &ctx));
        app.text_buf = "   ".into();
        assert!(!app.commit_text(&ctx), "blank text keeps the old one");
        assert_eq!(app.steps.len(), steps);
        match &app.anns[0] {
            Ann::Text { text, .. } => assert_eq!(text, "Hi"),
            other => panic!("expected text, got {other:?}"),
        }
        assert_eq!(app.text_buf, "Hi", "the field shows what the picture shows");
    }

    /// S6: Delete and Backspace drop the pick in one step and clear the frame;
    /// a modifier keeps them out of the gesture.
    #[test]
    fn s6_delete_removes_the_pick_in_one_step() {
        let (ctx, mut app) = stage();
        three_frames(&ctx, &mut app);
        let base = app.anns.clone();
        app.tool = Tool::Move;
        app.press(pos2(90., 40.));
        assert_eq!(app.pick, Some(1));
        app.release(pos2(90., 40.), &ctx);

        assert!(!app.edit_key(Key::Delete, egui::Modifiers::CTRL, false, &ctx));
        assert!(!app.edit_key(Key::Delete, egui::Modifiers::ALT, false, &ctx));
        assert_eq!(app.anns.len(), 3, "a chord is not the delete gesture");

        assert!(app.edit_key(Key::Delete, egui::Modifiers::NONE, false, &ctx));
        assert_eq!(app.anns.len(), 2);
        assert_eq!(app.pick, None, "the frame disappears with it");
        assert_eq!(app.steps.len(), 4, "three additions and one removal");
        assert_eq!(app.anns, vec![base[0].clone(), base[2].clone()]);
        assert_eq!(app.image.as_ref().unwrap().pixels.len(), 240 * 180 * 4);

        // Backspace is the same gesture, and it forks the history.
        app.apply(Cmd::Undo, &ctx);
        assert_eq!(app.anns, base);
        assert_eq!(app.redo.len(), 1);
        app.press(pos2(90., 40.));
        assert_eq!(app.pick, Some(1));
        assert!(app.edit_key(Key::Backspace, egui::Modifiers::NONE, false, &ctx));
        assert_eq!(app.anns.len(), 2);
        assert!(app.redo.is_empty(), "a new removal drops the redo stack");
    }

    /// S8: a tool switch closes the text editor with one clean step, keeps the
    /// steps already taken, and writes nothing when the text did not change.
    #[test]
    fn s8_a_tool_switch_commits_the_open_text_edit_once() {
        if editor::font_path().is_none() {
            return;
        }
        let (ctx, mut app) = stage();
        picked_text(&ctx, &mut app, "Hi");
        assert!(app.edit_key(Key::Enter, egui::Modifiers::NONE, false, &ctx));
        app.text_buf = "Hello".into();
        app.apply(Cmd::Use(Tool::Pen), &ctx);
        assert_eq!(app.editing, None, "no half-open editor survives");
        assert_eq!(app.pick, None, "and the pick goes as it always did");
        assert_eq!(app.steps.len(), 2, "the typed text became one step");
        match &app.anns[0] {
            Ann::Text { text, .. } => assert_eq!(text, "Hello"),
            other => panic!("expected text, got {other:?}"),
        }

        // The same switch with nothing typed writes nothing and loses nothing.
        app.apply(Cmd::Use(Tool::Move), &ctx);
        app.press(pos2(45., 45.));
        assert_eq!(app.pick, Some(0));
        assert!(app.edit_key(Key::Enter, egui::Modifiers::NONE, false, &ctx));
        app.apply(Cmd::Use(Tool::Line), &ctx);
        assert_eq!(app.steps.len(), 2, "an unchanged text writes nothing");
        assert_eq!(app.editing, None);
    }

    /// S9: Escape works from the inside out — the text editor, then the slide,
    /// then the pick, then the overlay itself.
    #[test]
    fn s9_escape_closes_the_editor_then_the_slide_then_the_pick() {
        if editor::font_path().is_none() {
            return;
        }
        let (ctx, mut app) = stage();
        picked_text(&ctx, &mut app, "Hi");
        let base = app.anns.clone();
        assert!(app.edit_key(Key::Enter, egui::Modifiers::NONE, false, &ctx));
        app.text_buf = "Hello".into();
        assert!(app.escape(&ctx), "the editor closes, the window stays");
        assert_eq!(app.editing, None);
        assert_eq!(app.anns, base, "a cancelled edit writes nothing");
        assert_eq!(app.steps.len(), 1);
        assert_eq!(app.pick, Some(0), "the pick survives the cancelled edit");

        app.press(pos2(45., 45.));
        app.motion(pos2(60., 60.), &ctx);
        assert_ne!(app.anns, base, "the slide has moved something");
        assert!(app.escape(&ctx));
        assert_eq!(app.anns, base, "escape puts the annotation back");
        assert_eq!(app.pick, Some(0), "and keeps the selection");
        assert!(app.escape(&ctx));
        assert_eq!(app.pick, None, "the next escape drops the pick");
        assert!(!app.escape(&ctx), "the last one closes the overlay");
    }

    /// S10: the preview buffer is the thing the export uses, so after every
    /// edit it must equal a fresh rasterize of the live annotations.
    #[test]
    fn s10_the_preview_matches_a_fresh_rasterize_after_every_edit() {
        if editor::font_path().is_none() {
            return;
        }
        let (ctx, mut app) = stage();
        let fresh = |app: &App| {
            let m = app.area().expect("a selection");
            editor::rasterize(&app.cap.crop(m), m.width, m.height, &app.anns)
        };
        app.sel = Some(app.bounds());
        app.tool = Tool::Rect;
        app.press(pos2(30., 30.));
        app.release(pos2(100., 90.), &ctx);
        app.tool = Tool::Text;
        app.text_buf = "Hi".into();
        app.press(pos2(40., 100.));
        app.release(pos2(40., 100.), &ctx);
        assert_eq!(app.anns.len(), 2);
        let plain = fresh(&app);
        assert_eq!(app.image.as_ref().unwrap().pixels, plain);

        app.tool = Tool::Move;
        app.press(pos2(30., 60.));
        assert_eq!(app.pick, Some(0));
        app.release(pos2(30., 60.), &ctx);
        app.apply(Cmd::Stroke(2), &ctx);
        assert_ne!(fresh(&app), plain, "a thicker frame paints other pixels");
        assert_eq!(app.image.as_ref().unwrap().pixels, fresh(&app));
        let thick = fresh(&app);
        app.apply(Cmd::Undo, &ctx);
        assert_eq!(fresh(&app), plain);
        assert_eq!(app.image.as_ref().unwrap().pixels, plain);
        app.apply(Cmd::Redo, &ctx);
        assert_eq!(fresh(&app), thick);

        app.press(pos2(40., 100.));
        assert_eq!(app.pick, Some(1), "the text");
        app.apply(Cmd::TextSize(2), &ctx);
        assert_eq!(app.image.as_ref().unwrap().pixels, fresh(&app));
        let resized = fresh(&app);
        assert_ne!(resized, thick, "a bigger text paints other pixels");
        app.apply(Cmd::Undo, &ctx);

        app.press(pos2(30., 60.));
        assert_eq!(app.pick, Some(0));
        assert!(app.edit_key(Key::Delete, egui::Modifiers::NONE, false, &ctx));
        assert_eq!(app.image.as_ref().unwrap().pixels, fresh(&app));
        assert_ne!(fresh(&app), plain, "the frame is gone from the export");
    }

    /// S12: the awkward corners — an empty stack, deleting everything, and
    /// undo/redo past either end — must stay calm in both profiles.
    #[test]
    fn s12_empty_stacks_and_repeated_undo_redo_stay_calm() {
        let (ctx, mut app) = stage();
        assert!(!app.edit_key(Key::Delete, egui::Modifiers::NONE, false, &ctx));
        assert!(!app.edit_key(Key::Backspace, egui::Modifiers::NONE, false, &ctx));
        assert!(!app.edit_key(Key::Enter, egui::Modifiers::NONE, false, &ctx));
        assert!(!app.commit_text(&ctx));
        assert!(!app.escape(&ctx), "nothing is left to cancel");
        for _ in 0..3 {
            app.apply(Cmd::Undo, &ctx);
            app.apply(Cmd::Redo, &ctx);
        }
        assert!(app.anns.is_empty() && app.steps.is_empty() && app.redo.is_empty());

        // Three frames on top of each other, then delete all three by clicking
        // the same spot: the topmost one goes every time.
        app.sel = Some(app.bounds());
        app.tool = Tool::Rect;
        for _ in 0..3 {
            app.press(pos2(30., 30.));
            app.release(pos2(150., 120.), &ctx);
        }
        assert_eq!(app.anns.len(), 3);
        app.tool = Tool::Move;
        for left in (0..3).rev() {
            app.press(pos2(30., 60.));
            assert_eq!(app.pick, Some(left), "{left} frames to go");
            assert!(app.edit_key(Key::Delete, egui::Modifiers::NONE, false, &ctx));
        }
        assert!(app.anns.is_empty() && app.ids.is_empty());
        assert!(app.image.is_none(), "nothing left to preview");

        // Six steps: three additions and three removals. The first three undos
        // bring every removal back, the next three empty the picture again.
        for _ in 0..3 {
            app.apply(Cmd::Undo, &ctx);
        }
        assert_eq!(app.anns.len(), 3, "every removal comes back");
        assert_eq!(app.ids.len(), 3);
        for _ in 0..4 {
            app.apply(Cmd::Undo, &ctx);
        }
        assert!(app.anns.is_empty(), "past the beginning nothing happens");
        assert!(app.steps.is_empty());
        for _ in 0..6 {
            app.apply(Cmd::Redo, &ctx);
        }
        assert!(app.anns.is_empty(), "and redo really removed them again");
        app.apply(Cmd::Redo, &ctx);
        assert!(app.anns.is_empty(), "past the end nothing happens either");
        assert_eq!(app.ids.len(), app.anns.len());
    }

    /// S12: an annotation stamped against the i32 wall survives the new
    /// commands without a panic or a wrapped coordinate.
    #[test]
    fn s12_extreme_geometry_survives_style_text_and_delete() {
        let (ctx, mut app) = stage();
        app.sel = Some(app.bounds());
        app.push_ann(Ann::Badge {
            pos: (i32::MAX - 2, i32::MIN + 2),
            number: 1,
            color: [255, 255, 255, 255],
        });
        app.push_ann(Ann::Text {
            pos: (i32::MAX, i32::MAX),
            text: "x".into(),
            color: [0, 0, 0, 255],
            size: 14,
        });
        app.pick = Some(0);
        app.apply(Cmd::Stroke(2), &ctx);
        app.apply(Cmd::TextSize(2), &ctx);
        app.choose_color([1, 2, 3, 255], &ctx);
        assert!(app.edit_key(Key::Delete, egui::Modifiers::NONE, false, &ctx));
        assert_eq!(app.anns.len(), 1);

        app.pick = Some(0);
        assert!(app.edit_key(Key::Enter, egui::Modifiers::NONE, false, &ctx));
        app.text_buf = "yy".into();
        assert!(app.commit_text(&ctx));
        assert!(app.edit_key(Key::Delete, egui::Modifiers::NONE, false, &ctx));
        assert!(app.anns.is_empty() && app.ids.is_empty());

        for _ in 0..5 {
            app.apply(Cmd::Undo, &ctx);
        }
        assert_eq!(app.anns.len(), 2, "both shapes come back");
        let (lo, hi) = editor::bounds(&app.anns[0]);
        assert!(lo.0 <= hi.0 && lo.1 <= hi.1, "bounds stay ordered");
        for _ in 0..5 {
            app.apply(Cmd::Redo, &ctx);
        }
        assert!(app.anns.is_empty());
    }
}

/// Independent counterexample suite for slice 4c. Test-only: it exercises the
/// private journal of `app` and is not part of the binary.
#[cfg(test)]
#[path = "edit04c_tests.rs"]
mod edit04c_tests;

#[cfg(test)]
#[path = "lane_a_d4_tests.rs"]
mod lane_a_d4_tests;

/// Slice 4d invariants: behaviour that must survive the change. Test-only.
#[cfg(test)]
#[path = "laneb_d4_invariants.rs"]
mod laneb_d4_invariants;

/// Slice 4d counterexamples: the new functionality. Test-only.
#[cfg(test)]
#[path = "laneb_d4_tests.rs"]
mod laneb_d4_tests;
