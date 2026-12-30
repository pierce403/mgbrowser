//! Bounded DOM block, inline and separated-table layout.
//!
//! This is intentionally not a general CSS formatting implementation. It uses
//! real computed styles, shares table columns across rows, and records geometry
//! before viewport clipping so scrolling and links use the painted positions.

use crate::{
    document::{Document, Item},
    paint::{Canvas, Fonts},
    render::{Action, Controls, Frame, Hit, LayoutBox, Viewport},
    style::{
        BoxSizing, Color, ComputedStyle, Display, FlexDirection, FlexWrap, IntrinsicSize, Length,
        TextAlign, VerticalAlign, WhiteSpace,
    },
};
use std::collections::HashMap;
use std::sync::Arc;

mod anonymous_table;
mod formatting;
mod formatting_style;
mod positioned;
mod stacking;

const MAX_OPS: usize = 200_000;
const MAX_COLUMNS: usize = 256;
const MAX_DEPTH: usize = 256;
const MAX_EXTENT: f32 = 1_000_000.0;
const MAX_TEXT_RUN: usize = 16_384;
const MAX_MEASURE_CACHE: usize = 8192;
const MAX_INLINE_SVG_BYTES: usize = 2 * 1024 * 1024;

#[derive(Debug)]
pub(crate) struct LayoutFailure {
    pub node: Option<usize>,
    pub reason: &'static str,
}

// Unlike percentage margins and padding, vertical sizes use the containing
// block's definite content height. An auto-height ancestor breaks this chain.
fn height_length(length: Length, containing_height: Option<f32>) -> Option<f32> {
    height_length_signed(length, containing_height).map(|h| h.max(0.))
}

fn height_length_signed(length: Length, containing_height: Option<f32>) -> Option<f32> {
    match length {
        Length::Auto => None,
        Length::Px(value) => Some(value),
        Length::Percent(_) | Length::Calc { .. } => {
            containing_height.and_then(|height| length.resolve(height))
        }
    }
    .map(|value| value.clamp(-MAX_EXTENT, MAX_EXTENT))
}

fn constrain_height(style: &ComputedStyle, height: f32, containing_height: Option<f32>) -> f32 {
    let maximum = height_length(style.max_height, containing_height).unwrap_or(MAX_EXTENT);
    let minimum = height_length(style.min_height, containing_height).unwrap_or(0.0);
    // CSS min-height wins if the minimum exceeds the maximum.
    height.min(maximum).max(minimum).clamp(0.0, MAX_EXTENT)
}

#[derive(Clone, Copy, Default, Debug)]
struct Rect {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

// A group of adjoining vertical margins contributes its largest
// positive and most negative value. Block layout already counted each
// margin, so return only the correction to its signed advance.
#[derive(Clone, Copy, Default)]
struct AdjoiningMargins {
    positive: f32,
    negative: f32,
}

impl AdjoiningMargins {
    fn value(self) -> f32 {
        self.positive + self.negative
    }

    fn join(&mut self, other: Self) -> f32 {
        self.add(other.positive) + self.add(other.negative)
    }

    fn add(&mut self, value: f32) -> f32 {
        let old = self.value();
        self.positive = self.positive.max(value);
        self.negative = self.negative.min(value);
        self.value() - old - value
    }
}

fn wraps_columns(s: &ComputedStyle) -> bool {
    matches!(s.display, Display::Flex | Display::InlineFlex)
        && matches!(
            s.layout.flex_direction,
            FlexDirection::Column | FlexDirection::ColumnReverse
        )
        && s.layout.flex_wrap != FlexWrap::NoWrap
}

// A maximum can limit wrapping, but cannot resolve percentages inside
// an auto-height flexbox. Keep it separate from the definite content size.
#[derive(Clone, Copy, Default)]
struct ContentHeight {
    definite: Option<f32>,
    maximum: Option<f32>,
}

// A flex container uses height limits for final placement
// (Flexbox §9.4 and §9.7), never to measure a flex base or an intrinsic minimum.
#[derive(Default)]
struct FormatHeight {
    content: ContentHeight,
    minimum: Option<f32>,
    maximum: Option<f32>,
}

impl<T: Into<ContentHeight>> From<T> for FormatHeight {
    fn from(value: T) -> Self {
        Self {
            content: value.into(),
            ..Self::default()
        }
    }
}

impl ContentHeight {
    fn flex_bounds(
        self,
        s: &ComputedStyle,
        resolve: impl Fn(Length) -> Option<f32>,
    ) -> FormatHeight {
        if self.definite.is_none() && matches!(s.display, Display::Flex | Display::InlineFlex) {
            FormatHeight {
                content: self,
                minimum: resolve(s.min_height),
                maximum: resolve(s.max_height),
            }
        } else {
            self.into()
        }
    }

    // A parent already resolved an item's limits, including percentages of
    // its grid area. That allocation need not be a definite percentage basis.
    fn allocated(self, s: &ComputedStyle, height: f32) -> FormatHeight {
        self.flex_bounds(s, |v| (v != Length::Auto).then_some(height))
    }

    fn resolve(
        s: &ComputedStyle,
        padding: [f32; 4],
        parent: Option<f32>,
        preferred: Length,
    ) -> Self {
        let content = |length| {
            let height = constrain_height(s, height_length(length, parent)?, parent);
            Some(if s.layout.box_sizing == BoxSizing::BorderBox {
                (height - padding[0] - padding[2]).max(0.)
            } else {
                height
            })
        };
        let definite = content(preferred);
        let maximum = if definite.is_none() && wraps_columns(s) {
            content(s.max_height)
        } else {
            None
        };
        Self { definite, maximum }
    }

    fn key(self) -> [Option<u32>; 2] {
        [
            self.definite.map(f32::to_bits),
            self.maximum.map(f32::to_bits),
        ]
    }
}

impl From<Option<f32>> for ContentHeight {
    fn from(definite: Option<f32>) -> Self {
        Self {
            definite,
            maximum: None,
        }
    }
}

fn background_box(
    r: Rect,
    border: [f32; 4],
    padding: [f32; 4],
    kind: crate::style::BackgroundBox,
) -> Option<Rect> {
    use crate::style::BackgroundBox;
    let edges = match kind {
        BackgroundBox::Border => [0.0; 4],
        BackgroundBox::Padding => border,
        BackgroundBox::Content => padding,
        BackgroundBox::Unsupported => return None,
    };
    Some(Rect {
        x: r.x + edges[3],
        y: r.y + edges[0],
        w: (r.w - edges[1] - edges[3]).max(0.0),
        h: (r.h - edges[0] - edges[2]).max(0.0),
    })
}

#[derive(Clone)]
enum ControlVisual {
    Text { text: String, multiline: bool },
    Button { label: String },
    Checkbox { checked: bool },
    Radio { checked: bool },
    Select { label: String },
}

#[derive(Clone)]
enum Paint {
    BoxShadow {
        bounds: Rect,
        border_rect: Rect,
        node: usize,
        padding: [f32; 4],
        shadow_idx: usize,
    },
    Background(Rect, usize, [f32; 4]),
    RoundedDecoration(Rect, usize, [f32; 4]),
    Rect(Rect, Color),
    Text(Rect, usize, String),
    Image(Rect, ImageSource, Option<(usize, String)>),
    Control(Rect, usize, ControlVisual),
}

#[derive(Clone, Hash, PartialEq, Eq)]
enum ImageSource {
    Resource(String),
    InlineSvg(usize),
}

impl Paint {
    fn rect_mut(&mut self) -> &mut Rect {
        match self {
            Self::BoxShadow { bounds: r, .. }
            | Self::Background(r, ..)
            | Self::RoundedDecoration(r, ..)
            | Self::Rect(r, _)
            | Self::Text(r, ..)
            | Self::Image(r, ..)
            | Self::Control(r, ..) => r,
        }
    }
    fn shift_by(&mut self, dx: f32, dy: f32) {
        match self {
            Self::BoxShadow {
                bounds,
                border_rect,
                ..
            } => {
                bounds.x += dx;
                bounds.y += dy;
                border_rect.x += dx;
                border_rect.y += dy;
            }
            _ => {
                let r = self.rect_mut();
                r.x += dx;
                r.y += dy;
            }
        }
    }
}

fn box_shadow_bounds(r: Rect, sh: &crate::style::BoxShadow) -> Rect {
    if sh.inset {
        return r;
    }
    let expand = sh.spread_radius.max(0.0) + sh.blur_radius.max(0.0) * 1.6 + 2.0;
    let sx = r.x + sh.offset_x - expand;
    let sy = r.y + sh.offset_y - expand;
    let sw = (r.w + 2.0 * expand).max(0.0);
    let sh_h = (r.h + 2.0 * expand).max(0.0);
    let x0 = r.x.min(sx);
    let y0 = r.y.min(sy);
    let x1 = (r.x + r.w).max(sx + sw);
    let y1 = (r.y + r.h).max(sy + sh_h);
    Rect {
        x: x0,
        y: y0,
        w: (x1 - x0).max(0.0),
        h: (y1 - y0).max(0.0),
    }
}

fn has_nonzero_border_radius(s: &ComputedStyle) -> bool {
    s.border_radii.iter().any(|&(rx, ry)| {
        !matches!(rx, Length::Px(0.0) | Length::Percent(0.0))
            || !matches!(ry, Length::Px(0.0) | Length::Percent(0.0))
    })
}

fn resolve_rounded_rect(s: &ComputedStyle, r: Rect) -> crate::paint::RoundedRect {
    resolve_rounded_rect_scaled(s, r, (1.0, 1.0))
}

fn resolve_scaled_length(len: Length, basis: f32, factor: f32) -> f32 {
    match len {
        Length::Auto => 0.0,
        Length::Px(px) => px * factor,
        Length::Percent(p) => p * basis,
        Length::Calc {
            px,
            percent,
            bound_px,
            op,
            non_negative,
        } => Length::Calc {
            px: px * factor,
            percent,
            bound_px: bound_px * factor,
            op,
            non_negative,
        }
        .resolve(basis)
        .unwrap_or(0.0),
    }
}

fn resolve_rounded_rect_scaled(
    s: &ComputedStyle,
    r: Rect,
    (sx, sy): (f32, f32),
) -> crate::paint::RoundedRect {
    let raw = s.border_radii.map(|(rx, ry)| {
        (
            resolve_scaled_length(rx, r.w, sx),
            resolve_scaled_length(ry, r.h, sy),
        )
    });
    crate::paint::RoundedRect::from_raw(r.x, r.y, r.w, r.h, raw)
}

fn rounded_background_box(
    outer: crate::paint::RoundedRect,
    border: [f32; 4],
    padding: [f32; 4],
    kind: crate::style::BackgroundBox,
) -> Option<crate::paint::RoundedRect> {
    use crate::style::BackgroundBox;
    match kind {
        BackgroundBox::Border => Some(outer),
        BackgroundBox::Padding => Some(outer.inset(border)),
        BackgroundBox::Content => Some(outer.inset(padding)),
        BackgroundBox::Unsupported => None,
    }
}

impl Rect {
    fn insets_to(self, content: Rect) -> [f32; 4] {
        [
            content.y - self.y,
            (self.x + self.w - content.x - content.w).max(0.0),
            (self.y + self.h - content.y - content.h).max(0.0),
            content.x - self.x,
        ]
    }

    fn border_edges(self, b: [f32; 4]) -> [Self; 4] {
        [
            Rect { h: b[0], ..self },
            Rect {
                x: self.x + self.w - b[1],
                w: b[1],
                ..self
            },
            Rect {
                y: self.y + self.h - b[2],
                h: b[2],
                ..self
            },
            Rect { w: b[3], ..self },
        ]
    }

    // Round the two absolute edges independently, as in Taffy. Keep
    // fractional dimensions for measuring and laying out descendants.
    fn pixel_aligned(self) -> Self {
        let (x, y) = (self.x.round(), self.y.round());
        Self {
            x,
            y,
            w: (self.x + self.w).round() - x,
            h: (self.y + self.h).round() - y,
        }
    }
    /// Match software paint's logical-edge contract for explicit clip paths.
    fn paint_edges(self) -> Self {
        Self {
            x: self.x.round(),
            y: self.y.round(),
            w: self.w.ceil().max(0.0),
            h: self.h.ceil().max(0.0),
        }
    }
    fn intersect(self, other: Self) -> Self {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        Self {
            x,
            y,
            w: ((self.x + self.w).min(other.x + other.w) - x).max(0.0),
            h: ((self.y + self.h).min(other.y + other.h) - y).max(0.0),
        }
    }
}

#[derive(Default)]
struct Scene {
    paints: Vec<Paint>,
    /// Exact DOM owner for every paint, including rect/background operations.
    /// Parallel to paints/clips so numeric stacking can move them atomically.
    paint_nodes: Vec<usize>,
    /// Parallel, bounded clip rectangles in document coordinates. None retains
    /// the historical full-viewport paint path without rounding changes.
    clips: Vec<Option<Rect>>,
    /// Parallel rounded clip shapes in document coordinates (empty when rectangular).
    rounded_clips: Vec<Vec<crate::paint::RoundedRect>>,
    boxes: Vec<LayoutBox>,
    /// Fixed-position subtrees keep Inspector geometry without increasing the
    /// page's scroll range. Parallel to boxes, changed only for emitted ranges.
    box_scroll: Vec<bool>,
    hits: Vec<(Rect, Action)>,
    /// Emitting box/text owner, distinct from an inherited anchor action node.
    hit_nodes: Vec<usize>,
    /// Unclipped, fractional structural border boxes for containing blocks.
    /// Kept separate from clipped Inspector coverage and shifted with children.
    borders: Vec<(usize, Rect)>,
    /// Hypothetical normal-flow static positions for out-of-flow boxes `(x, y, is_rtl)`.
    static_positions: HashMap<usize, (f32, f32, bool)>,
    /// Hypothetical static alignment rectangles for abspos children of flex/grid containers.
    abspos_alignments: HashMap<usize, formatting::AbsposStaticAlignment>,
    /// Emitted ranges for sticky-positioned boxes `(id, start, end, border_rect)`.
    sticky_ranges: Vec<(
        usize,
        (usize, usize, usize, usize),
        (usize, usize, usize, usize),
        Rect,
    )>,
    /// Accumulated 2D transform visual scale `(sx, sy)` per DOM node when transforms exist.
    node_scales: Vec<(f32, f32)>,
}

impl Scene {
    fn for_styles(styles: &[ComputedStyle]) -> Self {
        let mut scene = Self::default();
        if styles.iter().any(|s| s.transform.is_some()) {
            scene.node_scales = vec![(1.0, 1.0); styles.len()];
        }
        scene
    }

    // Explicit block heights can be smaller than their visible contents. Keep
    // that laid-out overflow reachable even when html/body has height:100%.
    fn scroll_height(&self, height: f32) -> f32 {
        self.boxes
            .iter()
            .zip(&self.box_scroll)
            .fold(height, |height, (rect, contributes)| {
                if *contributes && rect.width != 0 && rect.height != 0 {
                    height.max(rect.y as f32 + rect.height as f32)
                } else {
                    height
                }
            })
            .clamp(0.0, MAX_EXTENT)
    }

    fn mark(&self) -> (usize, usize, usize, usize) {
        (
            self.paints.len(),
            self.boxes.len(),
            self.hits.len(),
            self.borders.len(),
        )
    }
    fn shift(&mut self, start: (usize, usize, usize, usize), dx: f32, dy: f32) {
        self.shift_range(start, self.mark(), dx, dy);
    }
    fn shift_range(
        &mut self,
        start: (usize, usize, usize, usize),
        end: (usize, usize, usize, usize),
        dx: f32,
        dy: f32,
    ) {
        for op in &mut self.paints[start.0..end.0] {
            op.shift_by(dx, dy);
        }
        for clip in self.clips[start.0..end.0].iter_mut().flatten() {
            clip.x += dx;
            clip.y += dy;
        }
        for rrs in &mut self.rounded_clips[start.0..end.0] {
            for rr in rrs {
                rr.x += dx;
                rr.y += dy;
            }
        }
        for b in &mut self.boxes[start.1..end.1] {
            b.x += dx.round() as i32;
            b.y += dy.round() as i32;
        }
        for (r, _) in &mut self.hits[start.2..end.2] {
            r.x += dx;
            r.y += dy;
        }
        for (_, r) in &mut self.borders[start.3..end.3] {
            r.x += dx;
            r.y += dy;
        }
    }
    fn box_for(&mut self, node: usize, r: Rect) {
        if self.boxes.len() < MAX_OPS {
            self.boxes.push(LayoutBox {
                node,
                x: r.x.round() as i32,
                y: r.y.round() as i32,
                width: r.w.ceil().max(0.0) as u32,
                height: r.h.ceil().max(0.0) as u32,
            });
            self.box_scroll.push(true);
        }
    }
    fn paint(&mut self, node: usize, op: Paint) {
        if self.paints.len() < MAX_OPS {
            self.paints.push(op);
            self.clips.push(None);
            self.rounded_clips.push(Vec::new());
            self.paint_nodes.push(node);
        }
    }
    fn hit(&mut self, node: usize, rect: Rect, action: Action) {
        if self.hits.len() < MAX_OPS {
            self.hits.push((rect, action));
            self.hit_nodes.push(node);
        }
    }
    fn clip(&mut self, start: (usize, usize, usize, usize), clip: Rect) {
        self.clip_range(start, self.mark(), clip, None);
    }
    fn clip_rounded(&mut self, start: (usize, usize, usize, usize), rr: crate::paint::RoundedRect) {
        let end = self.mark();
        for rrs in &mut self.rounded_clips[start.0..end.0] {
            rrs.push(rr);
        }
    }
    fn clip_range(
        &mut self,
        start: (usize, usize, usize, usize),
        end: (usize, usize, usize, usize),
        clip: Rect,
        exclude: Option<usize>,
    ) {
        let clip = clip.paint_edges();
        for p in start.0..end.0 {
            if Some(self.paint_nodes[p]) == exclude {
                continue;
            }
            let current = &mut self.clips[p];
            *current = Some(current.map_or(clip, |r| r.intersect(clip)));
        }
        for b in &mut self.boxes[start.1..end.1] {
            if Some(b.node) == exclude {
                continue;
            }
            let r = Rect {
                x: b.x as f32,
                y: b.y as f32,
                w: b.width as f32,
                h: b.height as f32,
            }
            .intersect(clip);
            b.x = r.x.round() as i32;
            b.y = r.y.round() as i32;
            b.width = r.w.ceil().max(0.0) as u32;
            b.height = r.h.ceil().max(0.0) as u32;
        }
        for i in start.2..end.2 {
            if Some(self.hit_nodes[i]) == exclude {
                continue;
            }
            let r = &mut self.hits[i].0;
            if r.x < clip.x
                || r.y < clip.y
                || r.x + r.w > clip.x + clip.w
                || r.y + r.h > clip.y + clip.h
            {
                *r = r.paint_edges().intersect(clip);
            }
        }
    }
    fn border_for(&mut self, id: usize, r: Rect) {
        if self.borders.len() < MAX_OPS {
            self.borders.push((id, r));
        }
    }
}

struct LineMetrics {
    height: f32,
    ascent: f32,
    baseline: f32,
    leading: f32,
    edge_shift: f32,
    physical: bool,
    shared: bool,
    has_text: bool,
}

fn line_leading(ascent: f32, height: f32) -> f32 {
    (height - ascent).max(0.) * 0.1
}

// In a reversed row the first item in flex order may be on the
// opposite end of the physical line. Preserve the existing fallback.
fn flex_item_metrics(s: &ComputedStyle) -> bool {
    s.display == Display::InlineFlex
        && s.vertical_align == VerticalAlign::Baseline
        && s.layout.overflow == [crate::style::Overflow::Visible; 2]
        && match s.layout.flex_direction {
            FlexDirection::Row => s.layout.flex_wrap != FlexWrap::NoWrap,
            FlexDirection::RowReverse => false,
            FlexDirection::Column | FlexDirection::ColumnReverse => true,
        }
}

fn on_line_edge(s: &ComputedStyle) -> bool {
    matches!(s.vertical_align, VerticalAlign::Top | VerticalAlign::Bottom)
}

fn text_advance(fonts: &mut Fonts, s: &ComputedStyle, text: &str) -> f32 {
    fonts
        .select_family(&s.font_families)
        .width_weight(text, s.font_size, s.font_weight >= 600)
}

struct BlockSizing {
    width: f32,
    margin: [f32; 4],
    padding: [f32; 4],
    constraints: ContentHeight,
}

#[derive(Clone, Copy, Default, Debug)]
struct Intrinsic {
    min: f32,
    max: f32,
    // A space at either edge of a text run may become an interior
    // separator, even across inline descendants. Do not size it yet.
    start_space: f32,
    end_space: f32,
    // Empty padded inlines pass spaces through, even with nonzero advance.
    // Atomic boxes separate runs of spaces, even with zero advance.
    has_content: bool,
}

impl Intrinsic {
    fn add_inline(&mut self, current: &mut f32, pending: &mut f32, child: Self) {
        self.min = self.min.max(child.min);
        if *pending == 0. {
            *pending = child.start_space;
        }
        if !self.has_content && self.max == 0. && self.start_space == 0. {
            self.start_space = *pending;
        }
        if child.has_content {
            if self.has_content {
                *current += *pending;
            }
            self.has_content = true;
            *pending = child.end_space;
        }
        *current += child.max;
    }

    fn width(self, keyword: IntrinsicSize, stretch: f32) -> f32 {
        match keyword {
            IntrinsicSize::MinContent => self.min,
            IntrinsicSize::MaxContent => self.max,
            IntrinsicSize::FitContent => self.max.min(self.min.max(stretch)),
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct PlacedFloat {
    side: crate::style::FloatSide,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

// A closing inline edge stays on the same line as its last fragment.
// Empty inline boxes start a fragment. Collapsed spaces alone do not.
enum InlineEnd {
    Transparent,
    Fragment,
    ForcedBreak,
}

#[derive(Clone)]
enum Token {
    Word {
        node: usize,
        text: String,
        width: f32,
    },
    Space {
        node: usize,
        width: f32,
    },
    Gap(f32),
    Box(usize),
    Block(usize),
    Float(usize),
    StaticPos(usize),
    Break(usize),
    Strut(usize),
}

#[derive(Clone)]
struct Cell {
    node: usize,
    column: usize,
    span: usize,
}
struct Table {
    captions: Vec<usize>,
    rows: Vec<(Option<usize>, bool, Vec<Cell>)>,
    collapsed_cols: Vec<bool>,
    columns: usize,
}

fn materialize_pseudo_elements(
    document: &Document,
    styles: &[ComputedStyle],
) -> Result<Option<(Document, Arc<[ComputedStyle]>)>, LayoutFailure> {
    let orig_len = document.nodes.len();
    let has_any = (0..orig_len).any(|id| {
        styles[id].display != Display::None
            && !matches!(
                document.nodes[id].tag.as_str(),
                "#text" | "img" | "svg" | "input" | "textarea" | "br"
            )
            && (styles[id].before.is_some() || styles[id].after.is_some())
    });
    if !has_any {
        return Ok(None);
    }
    let mut doc = document.clone();
    let mut all_styles: Vec<ComputedStyle> = styles.to_vec();
    for id in 0..orig_len {
        if all_styles[id].display == Display::None
            || matches!(
                doc.nodes[id].tag.as_str(),
                "#text" | "img" | "svg" | "input" | "textarea" | "br"
            )
        {
            continue;
        }
        let before = all_styles[id].before.take();
        let after = all_styles[id].after.take();
        for (is_before, maybe_ps) in [(true, before), (false, after)] {
            let Some(ps) = maybe_ps else {
                continue;
            };
            if doc.nodes.len() + 2 > MAX_OPS {
                return Err(LayoutFailure {
                    node: Some(id),
                    reason: "pseudo-element node admission limit",
                });
            }
            if !ps.text.is_empty() && ps.text.chars().take(MAX_TEXT_RUN + 1).count() > MAX_TEXT_RUN
            {
                return Err(LayoutFailure {
                    node: Some(id),
                    reason: "document/style or text-run admission limit",
                });
            }
            let pseudo_id = doc.nodes.len();
            let mut pseudo_children = Vec::new();
            doc.nodes.push(crate::document::Node {
                tag: "span".to_owned(),
                attributes: Vec::new(),
                text: String::new(),
                parent: id,
                children: Vec::new(),
            });
            let text_style = (!ps.text.is_empty()).then(|| ps.style.inherit_for_text());
            all_styles.push(ps.style);
            if let Some(ts) = text_style {
                let text_id = doc.nodes.len();
                doc.nodes.push(crate::document::Node {
                    tag: "#text".to_owned(),
                    attributes: Vec::new(),
                    text: ps.text,
                    parent: pseudo_id,
                    children: Vec::new(),
                });
                all_styles.push(ts);
                pseudo_children.push(text_id);
            }
            doc.nodes[pseudo_id].children = pseudo_children;
            if is_before {
                doc.nodes[id].children.insert(0, pseudo_id);
            } else {
                doc.nodes[id].children.push(pseudo_id);
            }
        }
    }
    Ok(Some((doc, all_styles.into())))
}

#[cfg(test)]
fn render(
    document: &Document,
    fonts: &mut Fonts,
    viewport: Viewport,
    controls: &Controls<'_>,
    styles: Vec<ComputedStyle>,
) -> Option<Frame> {
    render_scaled(document, fonts, viewport, controls, styles, 1.0).ok()
}

#[cfg(test)]
pub(crate) fn render_scaled(
    document: &Document,
    fonts: &mut Fonts,
    viewport: Viewport,
    controls: &Controls<'_>,
    styles: Vec<ComputedStyle>,
    scale: f32,
) -> Result<Frame, LayoutFailure> {
    render_scaled_profiled(document, fonts, viewport, controls, styles.into(), scale)
        .map(|(frame, ..)| frame)
}

/// Pixel-free layout pass for worker-side DOM geometry (`getBoundingClientRect`, `offsetWidth`, etc.).
pub(crate) fn compute_boxes(
    document: &Document,
    fonts: &mut Fonts,
    viewport: Viewport,
    styles: Arc<[ComputedStyle]>,
) -> Option<(Vec<LayoutBox>, Vec<(usize, (f32, f32, f32, f32))>, f32)> {
    if styles.len() != document.nodes.len() {
        return None;
    }
    let orig_nodes_len = document.nodes.len();
    let materialized = materialize_pseudo_elements(document, &styles)
        .ok()
        .flatten();
    let (document, styles): (&Document, Arc<[ComputedStyle]>) = match &materialized {
        Some((doc, st)) => (doc, Arc::clone(st)),
        None => (document, styles),
    };
    let controls = Controls::default();
    let mut layout = Layout::new(
        document,
        fonts,
        &controls,
        Scene::for_styles(&styles),
        styles,
        viewport,
    );
    let height = layout
        .block(
            0,
            0.0,
            0.0,
            viewport.width as f32,
            Some(viewport.height as f32),
            None,
            0,
        )
        .1;
    positioned::run(&mut layout);
    layout.apply_transforms();
    stacking::run(&mut layout);
    if layout.exhausted {
        return None;
    }
    let scroll_height = layout
        .scene
        .boxes
        .iter()
        .zip(&layout.scene.box_scroll)
        .fold(height, |h, (rect, contributes)| {
            if *contributes && rect.width != 0 && rect.height != 0 {
                h.max(rect.y as f32 + rect.height as f32)
            } else {
                h
            }
        });
    let mut boxes = layout.scene.boxes;
    boxes.retain(|b| b.node < orig_nodes_len);
    let borders = layout
        .scene
        .borders
        .into_iter()
        .filter(|(n, _)| *n < orig_nodes_len)
        .map(|(n, r)| (n, (r.x, r.y, r.w, r.h)))
        .collect();
    Some((boxes, borders, scroll_height))
}

pub(crate) fn render_scaled_profiled(
    document: &Document,
    fonts: &mut Fonts,
    viewport: Viewport,
    controls: &Controls<'_>,
    styles: Arc<[ComputedStyle]>,
    scale: f32,
) -> Result<(Frame, f64, f64, usize), LayoutFailure> {
    let layout_started = std::time::Instant::now();
    // Reject this path as a whole rather than silently dropping long text.
    if styles.len() != document.nodes.len()
        || document.nodes.iter().enumerate().any(|(id, node)| {
            if node.tag != "#text"
                || node.text.chars().take(MAX_TEXT_RUN + 1).count() <= MAX_TEXT_RUN
            {
                return false;
            }
            let mut ancestor = id;
            for _ in 0..=MAX_DEPTH {
                if styles[ancestor].display == Display::None {
                    return false;
                }
                if ancestor == 0 {
                    return true;
                }
                ancestor = document.nodes[ancestor].parent;
            }
            true
        })
    {
        return Err(LayoutFailure {
            node: None,
            reason: "document/style or text-run admission limit",
        });
    }
    let orig_nodes_len = document.nodes.len();
    let materialized = materialize_pseudo_elements(document, &styles)?;
    let (document, styles): (&Document, Arc<[ComputedStyle]>) = match &materialized {
        Some((doc, st)) => (doc, Arc::clone(st)),
        None => (document, styles),
    };
    fonts.clear_families();
    for sheet in &document.stylesheets {
        for (family, reference) in
            crate::document::font_face_base_rules_for_document(&sheet.css, document)
        {
            if let Ok(mut url) =
                url::Url::parse(&sheet.base_url).and_then(|base| base.join(reference.trim()))
            {
                url.set_fragment(None);
                if let Some(resource) = document.resources.get(url.as_str()) {
                    fonts.register_family(&family, resource.bytes.clone());
                }
            }
        }
    }
    let mut layout = Layout::new(
        document,
        fonts,
        controls,
        Scene::for_styles(&styles),
        styles,
        viewport,
    );
    let background = document
        .nodes
        .iter()
        .enumerate()
        .find(|(_, n)| n.tag == "body")
        .map(|(id, _)| layout.styles[id].background_color)
        .filter(|color| color.alpha > 0.0)
        .unwrap_or(Color {
            rgb: 0xffffff,
            alpha: 1.0,
        });
    let height = layout
        .block(
            0,
            0.0,
            0.0,
            viewport.width as f32,
            Some(viewport.height as f32),
            None,
            0,
        )
        .1;
    let pre_sticky_scroll_height = layout.scene.scroll_height(height);
    layout.apply_sticky_offsets(pre_sticky_scroll_height);
    positioned::run(&mut layout);
    layout.apply_transforms();
    stacking::run(&mut layout);
    if layout.exhausted
        || layout.scene.paints.len() >= MAX_OPS
        || layout.scene.boxes.len() >= MAX_OPS
        || layout.scene.borders.len() >= MAX_OPS
    {
        let (node, reason) = layout
            .failure
            .unwrap_or((0, "layout work/depth or scene admission limit"));
        return Err(LayoutFailure {
            node: Some(node),
            reason,
        });
    }
    let height = layout.scene.scroll_height(height);
    let layout_ms = layout_started.elapsed().as_secs_f64() * 1000.0;
    let paint_ops = layout.scene.paints.len();
    let paint_started = std::time::Instant::now();
    let mut canvas = Canvas::new_scaled(viewport.width, viewport.height, background.rgb, scale);
    let mut text_runs = Vec::new();
    let mut decoded = HashMap::new();
    let mut decoded_bytes = 0usize;
    let full_clip = canvas.intersect_clip(0, 0, viewport.width, viewport.height);
    for (index, op) in layout.scene.paints.iter().enumerate() {
        let opacity = layout.styles[layout.scene.paint_nodes[index]].opacity;
        if opacity <= 0.0 && !matches!(op, Paint::Image(..)) {
            continue;
        }
        canvas.restore_clip(full_clip.clone());
        if let Some(clip) = layout.scene.clips[index] {
            canvas.intersect_clip(
                clip.x.round() as i32,
                clip.y.round() as i32 - viewport.scroll,
                clip.w.ceil().max(0.0) as u32,
                clip.h.ceil().max(0.0) as u32,
            );
        }
        for rr in &layout.scene.rounded_clips[index] {
            canvas.intersect_rounded_clip(rr.to_physical(&canvas, viewport.scroll));
        }
        match op {
            Paint::BoxShadow {
                bounds,
                border_rect,
                node,
                padding: _,
                shadow_idx,
            } => {
                if !visible(*bounds, viewport) {
                    continue;
                }
                let style = &layout.styles[*node];
                let Some(sh) = style.box_shadows.get(*shadow_idx) else {
                    continue;
                };
                let (sx, sy) = layout
                    .scene
                    .node_scales
                    .get(*node)
                    .copied()
                    .unwrap_or((1.0, 1.0));
                let bw = [
                    style.border_width[0] * sy,
                    style.border_width[1] * sx,
                    style.border_width[2] * sy,
                    style.border_width[3] * sx,
                ];
                let outer_logical = resolve_rounded_rect_scaled(style, *border_rect, (sx, sy));
                let inner_logical = outer_logical.inset(bw);
                let avg_s = 0.5 * (sx + sy);
                canvas.paint_box_shadow(
                    outer_logical,
                    inner_logical,
                    sh.offset_x * sx,
                    sh.offset_y * sy,
                    sh.blur_radius * avg_s,
                    sh.spread_radius * avg_s,
                    sh.color.rgb,
                    sh.color.alpha * opacity,
                    sh.inset,
                    viewport.scroll,
                );
            }
            Paint::Background(rect, node, padding) => {
                if !visible(*rect, viewport) {
                    continue;
                }
                let style = &layout.styles[*node];
                let (sx, sy) = layout
                    .scene
                    .node_scales
                    .get(*node)
                    .copied()
                    .unwrap_or((1.0, 1.0));
                let bw = [
                    style.border_width[0] * sy,
                    style.border_width[1] * sx,
                    style.border_width[2] * sy,
                    style.border_width[3] * sx,
                ];
                let area = |kind| background_box(*rect, bw, *padding, kind);
                if let Some(mask) = style.mask_image.as_deref() {
                    if let Some(color_box) = area(style.background_clip) {
                        paint_masked_box(
                            &mut canvas,
                            document,
                            *rect,
                            color_box,
                            None,
                            mask,
                            style.background_color,
                            opacity,
                            viewport.scroll,
                        );
                    }
                } else {
                    if let Some(color_box) = area(style.background_clip) {
                        paint_rect(
                            &mut canvas,
                            color_box,
                            Color {
                                rgb: style.background_color.rgb,
                                alpha: style.background_color.alpha * opacity,
                            },
                            viewport.scroll,
                        );
                    }
                    if let Some(gradient) = style.background_gradient.as_deref()
                        && let (Some(origin), Some(clip)) =
                            (area(gradient.origin), area(gradient.clip))
                    {
                        crate::gradient::paint_with_opacity(
                            &mut canvas,
                            [origin.x, origin.y, origin.w, origin.h],
                            [clip.x, clip.y, clip.w, clip.h],
                            gradient,
                            opacity,
                            viewport.scroll,
                        );
                    }
                }
            }
            Paint::RoundedDecoration(rect, node, padding) => {
                if !visible(*rect, viewport) {
                    continue;
                }
                let style = &layout.styles[*node];
                let (sx, sy) = layout
                    .scene
                    .node_scales
                    .get(*node)
                    .copied()
                    .unwrap_or((1.0, 1.0));
                let bw = [
                    style.border_width[0] * sy,
                    style.border_width[1] * sx,
                    style.border_width[2] * sy,
                    style.border_width[3] * sx,
                ];
                let outer_logical = resolve_rounded_rect_scaled(style, *rect, (sx, sy));
                let inner_logical = outer_logical.inset(bw);
                let bg_logical =
                    rounded_background_box(outer_logical, bw, *padding, style.background_clip);
                let outer_phys = outer_logical.to_physical(&canvas, viewport.scroll);
                let inner_phys = inner_logical.to_physical(&canvas, viewport.scroll);
                let bg_phys = if style.mask_image.is_some() {
                    None
                } else {
                    bg_logical.map(|b| {
                        (
                            b.to_physical(&canvas, viewport.scroll),
                            style.background_color.rgb,
                            style.background_color.alpha * opacity,
                        )
                    })
                };
                let borders = style.border_color.map(|c| (c.rgb, c.alpha * opacity));
                canvas.paint_rounded_decoration(outer_phys, inner_phys, bg_phys, borders);
                let area = |kind| background_box(*rect, bw, *padding, kind);
                if let Some(mask) = style.mask_image.as_deref() {
                    if let Some(color_box) = area(style.background_clip) {
                        paint_masked_box(
                            &mut canvas,
                            document,
                            *rect,
                            color_box,
                            bg_logical,
                            mask,
                            style.background_color,
                            opacity,
                            viewport.scroll,
                        );
                    }
                } else if let Some(gradient) = style.background_gradient.as_deref()
                    && let (Some(origin), Some(clip)) = (area(gradient.origin), area(gradient.clip))
                {
                    if let Some(grad_rr) =
                        rounded_background_box(outer_logical, bw, *padding, gradient.clip)
                    {
                        canvas
                            .intersect_rounded_clip(grad_rr.to_physical(&canvas, viewport.scroll));
                    }
                    crate::gradient::paint_with_opacity(
                        &mut canvas,
                        [origin.x, origin.y, origin.w, origin.h],
                        [clip.x, clip.y, clip.w, clip.h],
                        gradient,
                        opacity,
                        viewport.scroll,
                    );
                }
            }
            Paint::Rect(rect, color) => paint_rect(
                &mut canvas,
                *rect,
                Color {
                    rgb: color.rgb,
                    alpha: color.alpha * opacity,
                },
                viewport.scroll,
            ),
            Paint::Text(rect, node, text) => {
                let style = &layout.styles[*node];
                let (sx, sy) = layout
                    .scene
                    .node_scales
                    .get(*node)
                    .copied()
                    .unwrap_or((1.0, 1.0));
                let eff_font_size = style.font_size * sx.min(sy);
                if text_runs.len() < super::render::MAX_TEXT_RUNS && !text.is_empty() {
                    let clipped_out = layout.scene.clips[index].is_some_and(|clip| {
                        clip.w <= 0.0
                            || clip.h <= 0.0
                            || rect.x + rect.w <= clip.x
                            || rect.x >= clip.x + clip.w
                            || rect.y + rect.h <= clip.y
                            || rect.y >= clip.y + clip.h
                    });
                    if !clipped_out && rect.w > 0.0 && rect.h > 0.0 {
                        text_runs.push(super::render::TextRun {
                            node: *node,
                            x: rect.x.round() as i32,
                            y: rect.y.round() as i32 - viewport.scroll,
                            width: rect.w.ceil().max(1.0) as u32,
                            height: rect.h.ceil().max(1.0) as u32,
                            font_size: eff_font_size,
                            text: text.clone(),
                        });
                    }
                }
                let shadow_pad = style.text_shadows.iter().fold(0.0f32, |acc, sh| {
                    acc.max(
                        sh.offset_x.abs() * sx
                            + sh.offset_y.abs() * sy
                            + sh.blur_radius * 1.6
                            + 2.0,
                    )
                });
                let vis_rect = if shadow_pad > 0.0 {
                    Rect {
                        x: rect.x - shadow_pad,
                        y: rect.y - shadow_pad,
                        w: rect.w + 2.0 * shadow_pad,
                        h: rect.h + 2.0 * shadow_pad,
                    }
                } else {
                    *rect
                };
                if !visible(vis_rect, viewport) || eff_font_size <= 0.0 {
                    continue;
                }
                let bold = style.font_weight >= 600;
                for sh in style.text_shadows.iter().rev() {
                    canvas.text_shadow_styled(
                        layout.fonts.select_family(&style.font_families),
                        (
                            rect.x + sh.offset_x * sx,
                            rect.y - viewport.scroll as f32 + sh.offset_y * sy,
                        ),
                        text,
                        eff_font_size,
                        sh.color.rgb,
                        bold,
                        style.italic,
                        sh.color.alpha * opacity,
                        sh.blur_radius * 0.5 * (sx + sy),
                    );
                }
                let text_alpha = style.color.alpha * opacity;
                if text_alpha > 0.0 {
                    canvas.text_styled_alpha(
                        layout.fonts.select_family(&style.font_families),
                        (
                            rect.x.round() as i32,
                            rect.y.round() as i32 - viewport.scroll,
                        ),
                        text,
                        eff_font_size,
                        style.color.rgb,
                        bold,
                        style.italic,
                        text_alpha,
                    );
                    if style.underline {
                        paint_rect(
                            &mut canvas,
                            Rect {
                                x: rect.x.round(),
                                y: (rect.y + eff_font_size).round(),
                                w: rect.w.ceil(),
                                h: 1.0,
                            },
                            Color {
                                rgb: style.color.rgb,
                                alpha: text_alpha,
                            },
                            viewport.scroll,
                        );
                    }
                }
            }
            Paint::Image(rect, source, fallback) => {
                if !visible(*rect, viewport) || rect.w <= 0.0 || rect.h <= 0.0 {
                    continue;
                }
                let key = (source.clone(), rect.w.ceil() as u32, rect.h.ceil() as u32);
                let inline_data = match source {
                    ImageSource::Resource(url) if !document.resources.contains_key(url) => {
                        crate::images::decode_data_url(url).ok()
                    }
                    _ => None,
                };
                let resource = match source {
                    ImageSource::Resource(url) => document
                        .resources
                        .get(url)
                        .map(|resource| (resource.bytes.as_slice(), resource.content_type.as_str()))
                        .or_else(|| {
                            inline_data
                                .as_ref()
                                .map(|(ct, bytes)| (bytes.as_slice(), ct.as_str()))
                        }),
                    ImageSource::InlineSvg(id) => layout
                        .inline_svg
                        .get(id)
                        .and_then(|source| source.as_deref())
                        .map(|bytes| (bytes, "image/svg+xml")),
                };
                if !decoded.contains_key(&key)
                    && let Some((bytes, mime)) = resource
                {
                    if image_cache_admits(key.1, key.2, decoded_bytes, decoded.len()) {
                        // The admitted base source is the cache/structure gate.
                        // Inline SVG gets its actual CSS viewport only on this
                        // decoded-cache miss, so viewBox meet/slice/none stays
                        // the SVG renderer's job. External images are unchanged.
                        let result = match source {
                            ImageSource::InlineSvg(id) => {
                                crate::inline_svg::source_with_styles_at_size(
                                    document,
                                    *id,
                                    &layout.styles,
                                    key.1,
                                    key.2,
                                )
                                .and_then(|source| {
                                    crate::images::decode(
                                        &source,
                                        "image/svg+xml",
                                        Some(key.1),
                                        Some(key.2),
                                    )
                                })
                            }
                            ImageSource::Resource(_) => {
                                crate::images::decode(bytes, mime, Some(key.1), Some(key.2))
                            }
                        };
                        let image = match result {
                            Ok(image) => Some(image),
                            Err(error) => {
                                let (source_url, node) = match source {
                                    ImageSource::Resource(url) => {
                                        (url.as_str(), fallback.as_ref().map(|(id, _)| *id))
                                    }
                                    ImageSource::InlineSvg(id) => {
                                        (document.base_url.as_str(), Some(*id))
                                    }
                                };
                                layout.diagnostics.record(
                                    "image-unsupported",
                                    format_args!("{error}"),
                                    format_args!("{source_url}"),
                                    node,
                                    None,
                                );
                                None
                            }
                        };
                        if let Some(image) = &image {
                            decoded_bytes += image.pixels.len();
                        }
                        decoded.insert(key.clone(), image);
                    }
                }
                if let Some(Some(image)) = decoded.get(&key) {
                    crate::images::blit(
                        &mut canvas,
                        image,
                        rect.x.round() as i32,
                        rect.y.round() as i32 - viewport.scroll,
                    );
                } else if let Some((node, alt)) = fallback {
                    paint_rect(
                        &mut canvas,
                        *rect,
                        Color {
                            rgb: 0xdddddd,
                            alpha: 1.0,
                        },
                        viewport.scroll,
                    );
                    let s = &layout.styles[*node];
                    let alt = super::render::fit_tail(layout.fonts, alt, s.font_size, rect.w);
                    canvas.text(
                        layout.fonts,
                        rect.x.round() as i32,
                        rect.y.round() as i32 - viewport.scroll,
                        &alt,
                        s.font_size,
                        s.color.rgb,
                    );
                }
            }
            Paint::Control(rect, node, visual) => {
                if !visible(*rect, viewport) {
                    continue;
                }
                let focused = controls.focused_input == Some(*node);
                let style = &layout.styles[*node];
                let rx = rect.x.round() as i32;
                let y = rect.y.round() as i32 - viewport.scroll;
                let rw = rect.w.ceil().max(0.0) as u32;
                let rh = rect.h.ceil().max(0.0) as u32;
                match visual {
                    ControlVisual::Checkbox { checked } | ControlVisual::Radio { checked } => {
                        let is_radio = matches!(visual, ControlVisual::Radio { .. });
                        canvas.rect(rx, y, rw, rh, if focused { 0x277453 } else { 0x666666 });
                        canvas.rect(
                            rx + 1,
                            y + 1,
                            rw.saturating_sub(2),
                            rh.saturating_sub(2),
                            0xffffff,
                        );
                        if *checked {
                            // Preserve a visible mark even when CSS makes the
                            // control smaller than twice its usual inset.
                            let inset = if is_radio { 4 } else { 3 };
                            let pad = inset.min(rw.min(rh).saturating_sub(1) / 2);
                            let iw = rw.saturating_sub(pad * 2);
                            let ih = rh.saturating_sub(pad * 2);
                            if iw > 0 && ih > 0 {
                                canvas.rect(rx + pad as i32, y + pad as i32, iw, ih, 0x277453);
                            }
                        }
                    }
                    ControlVisual::Select { label } => {
                        canvas.rect(rx, y, rw, rh, if focused { 0x277453 } else { 0x888888 });
                        canvas.rect(
                            rx + 1,
                            y + 1,
                            rw.saturating_sub(2),
                            rh.saturating_sub(2),
                            0xffffff,
                        );
                        let avail = (rect.w - 22.0).max(0.0);
                        let shown =
                            super::render::fit_tail(layout.fonts, label, style.font_size, avail);
                        canvas.text_weight(
                            layout.fonts,
                            (rx + 4, y + 2),
                            &shown,
                            style.font_size,
                            style.color.rgb,
                            style.font_weight >= 600,
                        );
                        if rect.w >= 16.0 {
                            canvas.text_weight(
                                layout.fonts,
                                (rx + rw as i32 - 14, y + 2),
                                "▾",
                                style.font_size,
                                style.color.rgb,
                                false,
                            );
                        }
                    }
                    ControlVisual::Text { text, .. } | ControlVisual::Button { label: text } => {
                        let submit = matches!(visual, ControlVisual::Button { .. });
                        let is_multiline = matches!(
                            visual,
                            ControlVisual::Text {
                                multiline: true,
                                ..
                            }
                        );
                        let ua_default_chrome = style.background_color.alpha == 0.0
                            && style.background_gradient.is_none()
                            && style.background_images.is_empty()
                            && style.border_width == [2.0; 4]
                            && style
                                .border_color
                                .iter()
                                .all(|c| c.rgb == 0x888888 && c.alpha == 1.0)
                            && !has_nonzero_border_radius(style);
                        let draw_ua_box = ua_default_chrome
                            || (focused && !submit && style.border_width == [0.0; 4]);
                        if draw_ua_box && ua_default_chrome {
                            canvas.rect(rx, y, rw, rh, if focused { 0x277453 } else { 0x888888 });
                            canvas.rect(
                                rx + 1,
                                y + 1,
                                (rect.w - 2.0).max(0.0) as u32,
                                (rect.h - 2.0).max(0.0) as u32,
                                if submit { 0xeeeeee } else { 0xffffff },
                            );
                        }
                        if submit {
                            let avail =
                                (rect.w - if ua_default_chrome { 4.0 } else { 0.0 }).max(0.0);
                            let single_text;
                            let display_text = if text.contains('\n') {
                                single_text = text.replace('\n', " ");
                                single_text.as_str()
                            } else {
                                text.as_str()
                            };
                            let bold = style.font_weight >= 600;
                            let shown = fit_head_styled(
                                layout.fonts,
                                &style.font_families,
                                display_text,
                                style.font_size,
                                bold,
                                avail,
                            );
                            let fam = layout.fonts.select_family(&style.font_families);
                            let line_h = fam.line_height(style.font_size) as f32;
                            let tw = fam.width_weight(&shown, style.font_size, bold);
                            let tx = rx + ((rect.w - tw).max(0.0) / 2.0).round() as i32;
                            let ty = y + ((rect.h - line_h).max(0.0) / 2.0).round() as i32;
                            canvas.text_styled_alpha(
                                layout.fonts.select_family(&style.font_families),
                                (tx, ty),
                                &shown,
                                style.font_size,
                                style.color.rgb,
                                bold,
                                style.italic,
                                style.color.alpha * opacity,
                            );
                        } else {
                            let borderless = !ua_default_chrome;
                            let pad_x = if borderless { 4 } else { 3 };
                            let avail = (rect.w - (pad_x * 2) as f32).max(0.0);
                            let placeholder = if text.is_empty() && !focused {
                                document
                                    .nodes
                                    .get(*node)
                                    .and_then(|n| n.attr("placeholder"))
                                    .unwrap_or("")
                            } else {
                                ""
                            };
                            if !placeholder.is_empty() {
                                let bold = style.font_weight >= 600;
                                let shown = fit_head_styled(
                                    layout.fonts,
                                    &style.font_families,
                                    placeholder,
                                    style.font_size,
                                    bold,
                                    avail,
                                );
                                let line_h = layout
                                    .fonts
                                    .select_family(&style.font_families)
                                    .line_height(style.font_size)
                                    as f32;
                                let rows_one = document
                                    .nodes
                                    .get(*node)
                                    .and_then(|n| n.attr("rows"))
                                    .is_some_and(|r| r.trim() == "1");
                                let ty = if !is_multiline || rows_one {
                                    y + ((rect.h - line_h).max(0.0) / 2.0).round() as i32
                                } else {
                                    y + 3
                                };
                                canvas.text_styled_alpha(
                                    layout.fonts.select_family(&style.font_families),
                                    (rx + pad_x, ty),
                                    &shown,
                                    style.font_size,
                                    0x757575,
                                    false,
                                    style.italic,
                                    opacity * 0.9,
                                );
                            } else if is_multiline && text.contains('\n') && !focused {
                                let lh = layout
                                    .fonts
                                    .select_family(&style.font_families)
                                    .line_height(style.font_size)
                                    .max(1);
                                let mut ly = y + 2;
                                for line_str in text.split('\n').take(16) {
                                    if ly + lh > y + rh as i32 {
                                        break;
                                    }
                                    let shown = super::render::fit_tail(
                                        layout.fonts,
                                        line_str,
                                        style.font_size,
                                        avail,
                                    );
                                    canvas.text_weight(
                                        layout.fonts,
                                        (rx + pad_x, ly),
                                        &shown,
                                        style.font_size,
                                        style.color.rgb,
                                        style.font_weight >= 600,
                                    );
                                    ly += lh;
                                }
                            } else {
                                let single_text;
                                let display_text = if text.contains('\n') {
                                    single_text = text.replace('\n', " ");
                                    single_text.as_str()
                                } else {
                                    text.as_str()
                                };
                                let (shown, caret_x) = if focused
                                    && let Some((sa, sb, caret)) = controls.input_selection
                                {
                                    let (shown, sx0, sx1, cx) = super::render::slice_visible_input(
                                        layout.fonts,
                                        display_text,
                                        style.font_size,
                                        avail,
                                        sa,
                                        sb,
                                        caret,
                                    );
                                    if sx1 > sx0 {
                                        canvas.rect(
                                            rx + pad_x + sx0,
                                            y + 2,
                                            (sx1 - sx0) as u32 + 1,
                                            (rect.h - 4.0).max(0.0) as u32,
                                            0xc6dfed,
                                        );
                                    }
                                    (shown, Some(cx))
                                } else {
                                    let shown = super::render::fit_tail(
                                        layout.fonts,
                                        display_text,
                                        style.font_size,
                                        avail,
                                    );
                                    if focused && controls.select_all {
                                        canvas.rect(
                                            rx + pad_x,
                                            y + 2,
                                            layout.fonts.width(&shown, style.font_size).ceil()
                                                as u32,
                                            (rect.h - 4.0).max(0.0) as u32,
                                            0xc6dfed,
                                        );
                                    }
                                    (shown, None)
                                };
                                if borderless {
                                    let line_h = layout
                                        .fonts
                                        .select_family(&style.font_families)
                                        .line_height(style.font_size)
                                        as f32;
                                    let text_y =
                                        y + ((rect.h - line_h).max(0.0) / 2.0).round() as i32;
                                    canvas.text_styled_alpha(
                                        layout.fonts.select_family(&style.font_families),
                                        (rx + pad_x, text_y),
                                        &shown,
                                        style.font_size,
                                        style.color.rgb,
                                        style.font_weight >= 600,
                                        style.italic,
                                        style.color.alpha * opacity,
                                    );
                                } else {
                                    canvas.text_weight(
                                        layout.fonts,
                                        (rx + 3, y + 2),
                                        &shown,
                                        style.font_size,
                                        style.color.rgb,
                                        style.font_weight >= 600,
                                    );
                                }
                                if let Some(cx) = caret_x {
                                    let draw_x = (rx + pad_x + cx).min(rx + rw as i32 - 3);
                                    canvas.rect(
                                        draw_x,
                                        y + 2,
                                        2,
                                        (rect.h - 4.0).max(2.0) as u32,
                                        0x277453,
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    canvas.restore_clip(full_clip);
    let hits = layout
        .scene
        .hits
        .into_iter()
        .filter_map(|(r, action)| {
            let top = (r.y - viewport.scroll as f32).max(0.0);
            let bottom = (r.y + r.h - viewport.scroll as f32).min(viewport.height as f32);
            let left = r.x.max(0.0);
            let right = (r.x + r.w).min(viewport.width as f32);
            (bottom > top && right > left).then(|| Hit {
                x: left.floor() as i32,
                y: top.floor() as i32,
                w: (right - left).ceil() as u32,
                h: (bottom - top).ceil() as u32,
                action,
            })
        })
        .collect();
    // Existing Chassis/CDP expects viewport-relative boxes, including offscreen boxes.
    layout.scene.boxes.retain(|b| b.node < orig_nodes_len);
    for b in &mut layout.scene.boxes {
        b.y -= viewport.scroll;
    }
    if materialized.is_some() {
        for run in &mut text_runs {
            while run.node >= orig_nodes_len {
                run.node = document.nodes[run.node].parent;
            }
        }
        for entry in &mut layout.diagnostics.entries {
            if let Some(mut n) = entry.node {
                while n >= orig_nodes_len {
                    n = document.nodes[n].parent;
                }
                entry.node = Some(n);
            }
        }
    }
    let paint_ms = paint_started.elapsed().as_secs_f64() * 1000.0;
    Ok((
        Frame {
            canvas,
            hits,
            boxes: layout.scene.boxes,
            text_runs,
            content_height: height.ceil().max(0.0) as i32,
            diagnostics: layout.diagnostics,
        },
        layout_ms,
        paint_ms,
        paint_ops,
    ))
}

fn visible(r: Rect, v: Viewport) -> bool {
    r.x + r.w > 0.0
        && r.x < v.width as f32
        && r.y + r.h > v.scroll as f32
        && r.y < (v.scroll + v.height as i32) as f32
}

fn resolve_layout_image_url(base_url: &str, reference: &str) -> Option<String> {
    let trimmed = reference.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.len() >= 5 && trimmed.as_bytes()[..5].eq_ignore_ascii_case(b"data:") {
        return Some(trimmed.to_owned());
    }
    url::Url::parse(base_url)
        .and_then(|u| u.join(trimmed))
        .ok()
        .map(|mut url| {
            url.set_fragment(None);
            url.into()
        })
}

fn fit_head_styled(
    fonts: &mut Fonts,
    families: &[String],
    text: &str,
    size: f32,
    bold: bool,
    width: f32,
) -> String {
    let fam = fonts.select_family(families);
    if fam.width_weight(text, size, bold) <= width {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().take(512).collect();
    let mut low = 0usize;
    let mut high = chars.len();
    while low < high {
        let mid = (low + high).div_ceil(2);
        let candidate: String = chars[..mid].iter().collect();
        if fam.width_weight(&candidate, size, bold) <= width {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    chars[..low].iter().collect()
}

#[allow(clippy::too_many_arguments)]
fn paint_masked_box(
    canvas: &mut Canvas,
    document: &Document,
    box_rect: Rect,
    clip_box: Rect,
    rounded_clip: Option<crate::paint::RoundedRect>,
    mask: &crate::style::BackgroundImage,
    color: Color,
    opacity: f32,
    scroll: i32,
) {
    let alpha = (color.alpha * opacity).clamp(0.0, 1.0);
    if alpha <= 0.0 || box_rect.w <= 0.0 || box_rect.h <= 0.0 {
        return;
    }
    let Some(url) = resolve_layout_image_url(&document.base_url, &mask.url) else {
        return;
    };
    let inline_data = if !document.resources.contains_key(&url) {
        crate::images::decode_data_url(&url).ok()
    } else {
        None
    };
    let Some((bytes, mime)) = document
        .resources
        .get(&url)
        .map(|r| (r.bytes.as_slice(), r.content_type.as_str()))
        .or_else(|| {
            inline_data
                .as_ref()
                .map(|(ct, b)| (b.as_slice(), ct.as_str()))
        })
    else {
        return;
    };
    let natural = if matches!(mask.width, crate::style::Length::Auto)
        || matches!(mask.height, crate::style::Length::Auto)
    {
        crate::images::decode(bytes, mime, None, None)
            .ok()
            .map(|img| (img.width as f32, img.height as f32))
            .filter(|&(nw, nh)| nw > 0.0 && nh > 0.0)
    } else {
        None
    };
    let (w, h) = match (
        mask.width.resolve(box_rect.w),
        mask.height.resolve(box_rect.h),
    ) {
        (Some(w), Some(h)) => (w, h),
        (Some(w), None) => (w, natural.map_or(w, |(nw, nh)| w * nh / nw)),
        (None, Some(h)) => (natural.map_or(h, |(nw, nh)| h * nw / nh), h),
        (None, None) => natural.unwrap_or((box_rect.w, box_rect.h)),
    };
    let tw = w.ceil().clamp(0.0, 2048.0) as u32;
    let th = h.ceil().clamp(0.0, 2048.0) as u32;
    if tw == 0 || th == 0 {
        return;
    }
    let Ok(mut img) = crate::images::decode(bytes, mime, Some(tw), Some(th)) else {
        return;
    };
    let resolve_pos = |pos: crate::style::Length, rem: f32| match pos {
        crate::style::Length::Px(v) => v,
        crate::style::Length::Percent(p) => rem * p,
        crate::style::Length::Calc { px, percent, .. } => px + rem * percent,
        crate::style::Length::Auto => 0.0,
    };
    let dx = resolve_pos(mask.pos_x, box_rect.w - w);
    let dy = resolve_pos(mask.pos_y, box_rect.h - h);
    let cr = ((color.rgb >> 16) & 255) as u8;
    let cg = ((color.rgb >> 8) & 255) as u8;
    let cb = (color.rgb & 255) as u8;
    let fill_a = (alpha * 255.0).round() as u32;
    for px in img.pixels.chunks_exact_mut(4) {
        let ma = u32::from(px[3]);
        px[0] = cr;
        px[1] = cg;
        px[2] = cb;
        px[3] = ((ma * fill_a + 127) / 255) as u8;
    }
    let saved_clip = canvas.intersect_clip(
        clip_box.x.floor() as i32,
        clip_box.y.floor() as i32 - scroll,
        clip_box.w.ceil().max(0.0) as u32,
        clip_box.h.ceil().max(0.0) as u32,
    );
    if let Some(rr) = rounded_clip {
        canvas.intersect_rounded_clip(rr.to_physical(canvas, scroll));
    }
    crate::images::blit(
        canvas,
        &img,
        (box_rect.x + dx).round() as i32,
        (box_rect.y + dy).round() as i32 - scroll,
    );
    canvas.restore_clip(saved_clip);
}

fn image_cache_admits(width: u32, height: u32, bytes: usize, entries: usize) -> bool {
    width <= 2048
        && height <= 2048
        && u64::from(width) * u64::from(height) <= 1024 * 1024
        && entries < 128
        && u64::from(width) * u64::from(height) * 4
            <= (16 * 1024 * 1024usize).saturating_sub(bytes) as u64
}

fn paint_rect(canvas: &mut Canvas, r: Rect, color: Color, scroll: i32) {
    if color.alpha <= 0.0 || r.w <= 0.0 || r.h <= 0.0 {
        return;
    }
    if color.alpha >= 1.0 {
        canvas.rect(
            r.x.round() as i32,
            r.y.round() as i32 - scroll,
            r.w.ceil() as u32,
            r.h.ceil() as u32,
            color.rgb,
        );
    } else {
        let (clip_left, clip_top, clip_right, clip_bottom) = canvas.physical_clip_bounds();
        let left = canvas
            .physical_edge(r.x.round() as i64)
            .clamp(i64::from(clip_left), i64::from(clip_right)) as usize;
        let top = canvas
            .physical_edge((r.y.round() - scroll as f32) as i64)
            .clamp(i64::from(clip_top), i64::from(clip_bottom)) as usize;
        let right = canvas
            .physical_edge((r.x + r.w).ceil() as i64)
            .clamp(i64::from(clip_left), i64::from(clip_right)) as usize;
        let bottom = canvas
            .physical_edge((r.y + r.h - scroll as f32).ceil() as i64)
            .clamp(i64::from(clip_top), i64::from(clip_bottom)) as usize;
        let has_rc = canvas.has_rounded_clip();
        for y in top..bottom {
            for x in left..right {
                let mut a = color.alpha;
                if has_rc {
                    let cov = canvas.rounded_clip_coverage(x as u32, y as u32);
                    if cov == 0 {
                        continue;
                    }
                    a *= f32::from(cov) / 255.0;
                }
                let pixel = &mut canvas.pixels[y * canvas.width as usize + x];
                let channel = |shift: u32| {
                    (((color.rgb >> shift) & 255u32) as f32 * a
                        + ((*pixel >> shift) & 255u32) as f32 * (1.0 - a))
                        .round() as u32
                };
                *pixel = channel(16) << 16 | channel(8) << 8 | channel(0);
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum NodeClass {
    Ordinary,
    Replaced,
    Whitespace,
}

struct Layout<'a, 'c> {
    document: &'a Document,
    fonts: &'a mut Fonts,
    controls: &'a Controls<'c>,
    styles: Arc<[ComputedStyle]>,
    viewport: Viewport,
    viewport_overflow: Option<usize>,
    scene: Scene,
    intrinsic: HashMap<(usize, Option<u32>, bool), Intrinsic>,
    // Pass-local, at most8192 entries each (under2MiB of conservative table
    // storage including spare capacity). Depth stays in the key so a shallower
    // measurement cannot bypass the recursive admission at a deeper call site.
    content_intrinsic_cache: HashMap<(usize, usize, [Option<u32>; 2], bool), Intrinsic>,
    content_height_cache: HashMap<(usize, u32, [Option<u32>; 2], usize, bool), f32>,
    natural_images: HashMap<String, (f32, f32)>,
    natural_svg: HashMap<usize, (f32, f32)>,
    inline_svg: HashMap<usize, Option<Vec<u8>>>,
    inline_svg_bytes: usize,
    inline_svg_limit_reported: bool,
    diagnostics: crate::style::StyleDiagnostics,
    table_cache: HashMap<usize, Table>,
    /// Conservatively charged live formatting-context scratch, including
    /// contexts suspended while measuring descendants. Released with each pass.
    format_scratch: usize,
    // Classify once so margin and measurement callbacks do not
    // rescan long whitespace runs or structured button children.
    classes: Vec<NodeClass>,
    /// Pure orphan-cell containers admitted once per pass, without DOM changes.
    anonymous_tables: Vec<bool>,
    floats: Vec<PlacedFloat>,
    last_float_top: f32,
    // Only the current inline-block's own lines can supply its baseline.
    // Nested boxes save and restore this slot around their normal layout.
    inline_baseline: Option<(usize, Option<f32>)>,
    // Baselines exported into middle-aligned lines must use the metrics
    // of the text supplying the baseline, including through nested blocks.
    font_baseline: bool,
    budget: usize,
    exhausted: bool,
    failure: Option<(usize, &'static str)>,
}

/// CSS Overflow 3 viewport propagation: the root supplies overflow, except
/// an HTML root visible on both axes uses its first displayed body child.
/// That one supplier is not an element clip: the output surface clips at the
/// viewport after scrolling. Ordinary descendant scroll containers stay clipped.
fn viewport_overflow_node(document: &Document, styles: &[ComputedStyle]) -> Option<usize> {
    use crate::style::Overflow;
    let child = |parent: usize, tag: &str| {
        document
            .nodes
            .get(parent)?
            .children
            .iter()
            .copied()
            .find(|&id| document.nodes[id].tag == tag)
    };
    // Without an authored html tag the parser attaches body to #document.
    let root = child(0, "html");
    if root.is_none_or(|id| styles[id].layout.overflow == [Overflow::Visible; 2])
        && let Some(body) = child(root.unwrap_or(0), "body")
        && !matches!(styles[body].display, Display::None | Display::Contents)
    {
        return Some(body);
    }
    root
}

impl<'a, 'c> Layout<'a, 'c> {
    fn new(
        document: &'a Document,
        fonts: &'a mut Fonts,
        controls: &'a Controls<'c>,
        scene: Scene,
        styles: Arc<[ComputedStyle]>,
        viewport: Viewport,
    ) -> Self {
        let mut layout = Self {
            document,
            fonts,
            controls,
            scene,
            viewport_overflow: viewport_overflow_node(document, &styles),
            styles,
            viewport,
            intrinsic: HashMap::new(),
            content_intrinsic_cache: HashMap::new(),
            content_height_cache: HashMap::new(),
            natural_images: HashMap::new(),
            natural_svg: HashMap::new(),
            inline_svg: HashMap::new(),
            inline_svg_bytes: 0,
            inline_svg_limit_reported: false,
            diagnostics: Default::default(),
            table_cache: HashMap::new(),
            format_scratch: 0,
            classes: Vec::new(),
            anonymous_tables: Vec::new(),
            floats: Vec::new(),
            last_float_top: 0.0,
            inline_baseline: None,
            font_baseline: false,
            budget: 2_000_000,
            exhausted: false,
            failure: None,
        };
        layout.classify_nodes();
        anonymous_table::prepare(&mut layout);
        layout
    }

    // Structural border boxes retain fractions for layout and transforms.
    // An ancestor scale can enlarge even a subpixel box into visible content.
    fn visual_rect(&self, mut id: usize, r: Rect) -> Rect {
        if [r.x, r.y, r.w, r.h].iter().all(|v| v.fract() == 0.0) {
            return r;
        }
        if self.scene.node_scales.is_empty() {
            return r.pixel_aligned();
        }
        for _ in 0..=MAX_DEPTH {
            if self.styles[id].has_transform {
                break;
            }
            if id == 0 {
                return r.pixel_aligned();
            }
            id = self.document.nodes[id].parent;
        }
        r
    }

    fn classify_nodes(&mut self) {
        self.classes
            .resize(self.document.nodes.len(), NodeClass::Ordinary);
        for id in 0..self.document.nodes.len() {
            if !self.spend(0) {
                self.fail(id, "replaced-content classification work budget exhausted");
                return;
            }
            let tag = self.document.nodes[id].tag.as_str();
            self.classes[id] = match tag {
                "img" | "svg" | "canvas" | "input" | "textarea" | "button" | "select" => {
                    NodeClass::Replaced
                }
                "#text" if self.document.nodes[id].text.chars().all(is_css_space) => {
                    NodeClass::Whitespace
                }
                _ => continue,
            };
            if tag == "button" {
                for index in 0..self.document.nodes[id].children.len() {
                    if !self.spend(0) {
                        self.fail(id, "button-content classification work budget exhausted");
                        return;
                    }
                    let child = self.document.nodes[id].children[index];
                    if self.document.nodes[child].tag != "#text" {
                        self.classes[id] = NodeClass::Ordinary;
                        break;
                    }
                }
            }
        }
    }

    fn is_replaced(&self, id: usize) -> bool {
        self.classes[id] == NodeClass::Replaced
    }

    fn is_structured_button(&self, id: usize) -> bool {
        self.document.nodes[id].tag == "button" && !self.is_replaced(id)
    }

    fn is_aspect_ratio_only_svg(&self, id: usize) -> bool {
        let node = &self.document.nodes[id];
        if node.has("width") || node.has("height") {
            return false;
        }
        if node.tag == "svg" {
            return node
                .attributes
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case("viewbox"));
        }
        if node.tag != "img" {
            return false;
        }
        let Some(url) = self.image_url(id) else {
            return false;
        };
        if let Some(resource) = self.document.resources.get(&url) {
            return crate::images::svg_is_aspect_ratio_only(
                &resource.bytes,
                &resource.content_type,
            );
        }
        if let Ok((content_type, bytes)) = crate::images::decode_data_url(&url) {
            return crate::images::svg_is_aspect_ratio_only(&bytes, &content_type);
        }
        false
    }

    fn prepare_inline_svg(&mut self, id: usize) {
        if self.inline_svg.contains_key(&id) {
            return;
        }
        if self.inline_svg.len() >= 128 || self.inline_svg_bytes >= MAX_INLINE_SVG_BYTES {
            if !self.inline_svg_limit_reported {
                self.diagnostics.record(
                    "image-unsupported",
                    format_args!("Inline SVG source-cache admission limit"),
                    format_args!("{}", self.document.base_url),
                    Some(id),
                    None,
                );
                self.inline_svg_limit_reported = true;
            }
            return;
        }
        let result = crate::inline_svg::source_with_styles(self.document, id, &self.styles);
        let result = result.and_then(|bytes| {
            if bytes.len() > MAX_INLINE_SVG_BYTES.saturating_sub(self.inline_svg_bytes) {
                Err("Inline SVG source-cache byte limit".to_owned())
            } else {
                Ok(bytes)
            }
        });
        let source = match result {
            Ok(bytes) => {
                self.inline_svg_bytes += bytes.len();
                Some(bytes)
            }
            Err(error) => {
                self.diagnostics.record(
                    "image-unsupported",
                    format_args!("{error}"),
                    format_args!("{}", self.document.base_url),
                    Some(id),
                    None,
                );
                None
            }
        };
        if self.inline_svg.len() < 128 {
            self.inline_svg.insert(id, source);
        }
    }
    fn fail(&mut self, node: usize, reason: &'static str) {
        self.failure.get_or_insert((node, reason));
        self.exhausted = true;
    }
    fn scaled_border(&self, id: usize) -> ((f32, f32), [f32; 4]) {
        let s = &self.styles[id];
        let (sx, sy) = self
            .scene
            .node_scales
            .get(id)
            .copied()
            .unwrap_or((1.0, 1.0));
        let b = [
            s.border_width[0] * sy,
            s.border_width[1] * sx,
            s.border_width[2] * sy,
            s.border_width[3] * sx,
        ];
        ((sx, sy), b)
    }

    /// Overflow clips descendants at the padding edge. An unconstrained axis
    /// remains unbounded within this renderer's finite coordinate envelope.
    fn clip_for(&self, id: usize, r: Rect) -> Option<Rect> {
        use crate::style::Overflow;
        let s = &self.styles[id];
        if self.viewport_overflow == Some(id) {
            return None;
        }
        let x = !matches!(s.layout.overflow[0], Overflow::Visible);
        let y = !matches!(s.layout.overflow[1], Overflow::Visible);
        if !x && !y {
            return None;
        }
        let (_, b) = self.scaled_border(id);
        Some(Rect {
            x: if x { r.x + b[3] } else { -MAX_EXTENT },
            y: if y { r.y + b[0] } else { -MAX_EXTENT },
            w: if x {
                (r.w - b[1] - b[3]).max(0.0)
            } else {
                MAX_EXTENT * 2.0
            },
            h: if y {
                (r.h - b[0] - b[2]).max(0.0)
            } else {
                MAX_EXTENT * 2.0
            },
        })
    }

    fn rounded_clip_for(&self, id: usize, r: Rect) -> Option<crate::paint::RoundedRect> {
        use crate::style::Overflow;
        let s = &self.styles[id];
        if self.viewport_overflow == Some(id) || !has_nonzero_border_radius(s) {
            return None;
        }
        let x = !matches!(s.layout.overflow[0], Overflow::Visible);
        let y = !matches!(s.layout.overflow[1], Overflow::Visible);
        if !x || !y {
            return None;
        }
        let ((sx, sy), b) = self.scaled_border(id);
        Some(resolve_rounded_rect_scaled(s, r, (sx, sy)).inset(b))
    }

    pub(super) fn self_clip_for(
        &self,
        id: usize,
        r: Rect,
    ) -> (Option<Rect>, Option<crate::paint::RoundedRect>) {
        let s = &self.styles[id];
        if s.clip_rect.is_none() && s.clip_path_inset.is_none() {
            return (None, None);
        }
        let ((sx, sy), _) = self.scaled_border(id);
        let mut clip: Option<Rect> = None;
        let mut rounded: Option<crate::paint::RoundedRect> = None;
        if let Some([top, right, bottom, left]) = s.clip_rect
            && self.absolutely_positioned(id)
        {
            let cx0 = r.x + left.unwrap_or(0.0) * sx;
            let cy0 = r.y + top.unwrap_or(0.0) * sy;
            let cx1 = r.x + right.map_or(r.w, |v| v * sx);
            let cy1 = r.y + bottom.map_or(r.h, |v| v * sy);
            clip = Some(Rect {
                x: cx0,
                y: cy0,
                w: (cx1 - cx0).max(0.0),
                h: (cy1 - cy0).max(0.0),
            });
        }
        if let Some(ref inset) = s.clip_path_inset {
            let top = resolve_scaled_length(inset.inset[0], r.h, sy);
            let right = resolve_scaled_length(inset.inset[1], r.w, sx);
            let bottom = resolve_scaled_length(inset.inset[2], r.h, sy);
            let left = resolve_scaled_length(inset.inset[3], r.w, sx);
            let cw = (r.w - left - right).max(0.0);
            let ch = (r.h - top - bottom).max(0.0);
            let cx = if cw > 0.0 {
                r.x + left
            } else {
                r.x + left.clamp(0.0, r.w)
            };
            let cy = if ch > 0.0 {
                r.y + top
            } else {
                r.y + top.clamp(0.0, r.h)
            };
            let cp_rect = Rect {
                x: cx,
                y: cy,
                w: cw,
                h: ch,
            };
            clip = Some(clip.map_or(cp_rect, |prev| prev.intersect(cp_rect)));
            if cw > 0.0 && ch > 0.0 {
                let raw = inset.radii.map(|(rx, ry)| {
                    (
                        resolve_scaled_length(rx, r.w, sx),
                        resolve_scaled_length(ry, r.h, sy),
                    )
                });
                let rr = crate::paint::RoundedRect::from_raw(cx, cy, cw, ch, raw);
                if rr.has_any_radius() {
                    rounded = Some(rr);
                }
            }
        }
        (clip, rounded)
    }

    fn spend(&mut self, depth: usize) -> bool {
        if depth > MAX_DEPTH || self.budget == 0 {
            self.exhausted = true;
            false
        } else {
            self.budget -= 1;
            true
        }
    }

    /// Content min/max widths for a future formatting-context adapter. This
    /// node's CSS width/min-width and box edges are excluded; descendant outer
    /// contributions retain their own constraints. Replaced nodes use their
    /// natural content size. The document/style/text admission performed by
    /// `render_scaled` is a precondition, as it is for the paint path.
    ///
    /// All measurement borrows this pass's fonts, caches and cumulative work
    /// budget. None means the entire pass must be discarded, not a zero-sized
    /// leaf to cache. These entry points do not allocate or write a Scene.
    fn measure_content_intrinsic(&mut self, id: usize, depth: usize) -> Option<Intrinsic> {
        self.measure_intrinsic_at(id, depth, self.intrinsic_height(id, 0., None))
    }

    // Only the max-content width of a wrapping column uses the resolved
    // main size. Min-content remains a single-column contribution.
    fn measure_intrinsic_at(
        &mut self,
        id: usize,
        depth: usize,
        height: ContentHeight,
    ) -> Option<Intrinsic> {
        if self.exhausted || !self.spend(depth) {
            return None;
        }
        let key = (id, depth, height.key(), self.font_baseline);
        if let Some(size) = self.content_intrinsic_cache.get(&key) {
            return Some(*size);
        }
        let size = if self.styles[id].display == Display::None {
            Intrinsic::default()
        } else {
            self.content_intrinsic(id, depth, true, &self.styles[id].clone(), height, None)
        };
        if self.exhausted {
            return None;
        }
        let size = Intrinsic {
            min: size.min.clamp(0.0, MAX_EXTENT),
            max: size.max.clamp(0.0, MAX_EXTENT),
            ..size
        };
        if self.content_intrinsic_cache.len() < MAX_MEASURE_CACHE {
            self.content_intrinsic_cache.insert(key, size);
        }
        Some(size)
    }

    fn intrinsic_height(&self, id: usize, basis: f32, parent: Option<f32>) -> ContentHeight {
        let s = &self.styles[id];
        if s.height == Length::Auto && !wraps_columns(s) {
            return ContentHeight::default();
        }
        ContentHeight::resolve(s, self.edges(id, basis).1, parent, s.height)
    }

    // Fit-content's inline contribution preserves a replaced element's
    // definite opposite-axis size. Keep this outside the natural-size cache:
    // percentage heights and border-box edges depend on this containing block.
    fn measure_fit_content_intrinsic(
        &mut self,
        id: usize,
        basis: f32,
        containing_height: Option<f32>,
        depth: usize,
    ) -> Option<Intrinsic> {
        let measured = self.measure_intrinsic_at(
            id,
            depth,
            self.intrinsic_height(id, basis, containing_height),
        )?;
        if !matches!(
            self.document.nodes[id].tag.as_str(),
            "img" | "svg" | "canvas"
        ) {
            return Some(measured);
        }
        let natural = self.natural_replaced_size(id, true);
        let width = self.replaced_intrinsic_width(id, basis, containing_height, natural);
        Some(Intrinsic {
            min: width,
            max: width,
            ..Intrinsic::default()
        })
    }

    fn replaced_intrinsic_width(
        &self,
        id: usize,
        basis: f32,
        containing_height: Option<f32>,
        (natural_width, natural_height): (f32, f32),
    ) -> f32 {
        let style = &self.styles[id];
        if matches!(
            self.document.nodes[id].tag.as_str(),
            "img" | "svg" | "canvas"
        ) && natural_height > 0.0
            && let Some(height) = height_length(style.height, containing_height)
        {
            let (_, padding) = self.edges(id, basis);
            let edges = if style.layout.box_sizing == crate::style::BoxSizing::BorderBox {
                padding[0] + padding[2]
            } else {
                0.0
            };
            let content_height =
                (constrain_height(style, height, containing_height) - edges).max(0.0);
            return (content_height * natural_width / natural_height).clamp(0.0, MAX_EXTENT);
        }
        natural_width
    }

    /// Wrapped content height at a definite *content-box* width. This omits this
    /// node's sizing/edges. The optional definite content height is only the
    /// percentage-height basis for children; it does not force the result.
    /// Text leaves, block/inline flow and tables share the paint calculations.
    /// Replaced nodes use `measure_natural_replaced` instead: the adapter must
    /// apply its known dimensions/aspect ratio once, not reapply Mg box sizing.
    fn measure_content_height(
        &mut self,
        id: usize,
        content_width: f32,
        constraint: impl Into<ContentHeight>,
        depth: usize,
    ) -> Option<f32> {
        let constraint = constraint.into();
        let definite_content_height = constraint.definite;
        if self.exhausted
            || !measurement_dimension(content_width)
            || definite_content_height.is_some_and(|height| !measurement_dimension(height))
            || !self.spend(depth)
        {
            return None;
        }
        let key = (
            id,
            content_width.to_bits(),
            constraint.key(),
            depth,
            self.font_baseline,
        );
        if let Some(height) = self.content_height_cache.get(&key) {
            return Some(*height);
        }
        let height = if self.styles[id].display == Display::None {
            0.0
        } else if self.document.nodes[id].tag != "#text" && is_format(self.styles[id].display) {
            formatting::run::<false>(
                self,
                id,
                0.0,
                0.0,
                taffy::AvailableSpace::Definite(content_width),
                constraint,
                depth + 1,
            )?
            .height
        } else if self.is_replaced(id) {
            return None;
        } else if is_table(self.styles[id].display) {
            self.layout_table::<false>(
                id,
                0.0,
                0.0,
                content_width,
                definite_content_height,
                depth + 1,
            )
        } else if anonymous_table::contains(self, id) {
            anonymous_table::run::<false>(
                self,
                id,
                0.0,
                0.0,
                content_width,
                definite_content_height,
                depth + 1,
            )
        } else if self.document.nodes[id].tag == "#text" {
            let mut tokens = Vec::new();
            self.tokens(id, &mut tokens, depth + 1);
            let saved_floats = (
                std::mem::take(&mut self.floats),
                std::mem::replace(&mut self.last_float_top, 0.0),
            );
            let h = self.flow_tokens::<false>(
                id,
                0.0,
                0.0,
                content_width,
                definite_content_height,
                tokens,
                depth + 1,
            );
            let float_bottom = self.floats.iter().map(|f| f.y + f.h).fold(0.0f32, f32::max);
            self.floats = saved_floats.0;
            self.last_float_top = saved_floats.1;
            h.max(float_bottom)
        } else {
            let saved_floats = (
                std::mem::take(&mut self.floats),
                std::mem::replace(&mut self.last_float_top, 0.0),
            );
            let h = self.flow::<false>(
                id,
                0.0,
                0.0,
                content_width,
                definite_content_height,
                depth + 1,
            );
            let float_bottom = self.floats.iter().map(|f| f.y + f.h).fold(0.0f32, f32::max);
            self.floats = saved_floats.0;
            self.last_float_top = saved_floats.1;
            h.max(float_bottom)
        };
        if self.exhausted {
            return None;
        }
        if self.content_height_cache.len() < MAX_MEASURE_CACHE {
            self.content_height_cache.insert(key, height);
        }
        Some(height)
    }

    /// Natural replaced *content-box* dimensions, independent of CSS sizing and
    /// edges. Image decoding uses the same bounded, pass-local natural-size
    /// cache as paint; an unsupported resource retains the existing placeholder.
    fn measure_natural_replaced(&mut self, id: usize, depth: usize) -> Option<(f32, f32)> {
        if self.exhausted || !self.spend(depth) {
            return None;
        }
        if !self.is_replaced(id) {
            return None;
        }
        Some(self.natural_replaced_size(id, true))
    }

    /// Existing block/table/replaced layout as a measured *outer* size, including
    /// margins. Available width resolves percentage edges; containing height
    /// resolves percentage heights. Forced width is a border-box input, still
    /// subject to the legacy node's min/max width rules. The origin is zero;
    /// final positioned painting must keep its own fractional coordinates.
    #[allow(dead_code)] // Internal adapter boundary, exercised independently below.
    fn measure_outer(
        &mut self,
        id: usize,
        available_width: f32,
        containing_height: Option<f32>,
        forced_border_width: Option<f32>,
        depth: usize,
    ) -> Option<(f32, f32)> {
        if self.exhausted
            || !measurement_dimension(available_width)
            || containing_height.is_some_and(|height| !measurement_dimension(height))
            || forced_border_width.is_some_and(|width| !measurement_dimension(width))
        {
            return None;
        }
        let saved_floats = (self.floats.clone(), self.last_float_top);
        let (w, h) = self.block_layout::<false>(
            id,
            0.0,
            0.0,
            available_width,
            containing_height,
            forced_border_width,
            depth,
        );
        self.floats = saved_floats.0;
        self.last_float_top = saved_floats.1;
        (!self.exhausted).then_some((w, h.max(0.0)))
    }
    // The line advances by the authored height. Positive leading belongs
    // outside the text fragment and splits evenly above and below it.
    fn text_fragment(&self, node: usize, height: f32, physical: bool) -> (f32, f32, f32) {
        let s = &self.styles[node];
        if s.font_size > 0. && (physical || (s.line_height.is_some() && height > s.font_size)) {
            let face = self.fonts.select_family_ref(&s.font_families);
            let (ascent, natural) = face.css_line_metrics(s.font_size, s.font_weight >= 600);
            if natural > 0. && (physical || height > natural) {
                return (
                    ((height - natural) * 0.5).floor(),
                    natural,
                    s.font_size - ascent,
                );
            }
        }
        (line_leading(s.font_size, height), height, 0.)
    }

    fn line_height(&self, node: usize) -> f32 {
        let s = &self.styles[node];
        s.line_height
            .unwrap_or_else(|| {
                self.fonts
                    .select_family_ref(&s.font_families)
                    .css_line_height(s.font_size)
            })
            .clamp(0.0, 1024.0)
    }
    // Fold the outer margin of a definite, non-empty first or last
    // block into its auto-height parent. Keep both signs for the
    // adjoining group when it reaches the next sibling.
    fn adjoining_edge(&self, id: usize, edge: usize, target: usize) -> Option<AdjoiningMargins> {
        use crate::style::Overflow;
        let node = &self.document.nodes[id];
        let s = &self.styles[id];
        if s.display != Display::Block
            || s.layout.block_fallback
            || s.layout.unsupported
            || s.height != Length::Auto
            || s.padding[edge] != Length::Px(0.)
            || s.border_width[edge] != 0.
            || edge == 2 && s.min_height != Length::Auto && s.min_height != Length::Px(0.)
            || s.max_height != Length::Auto
            || s.layout.aspect_ratio.is_some()
            || self.styles[node.parent].display != Display::Block
        {
            return None;
        }
        // Clipping alone does not end a longer adjoining group.
        let owner = &self.styles[node.parent];
        if owner.border_width[edge] == 0.
            && !matches!(owner.padding[edge], Length::Px(v) if v > 0.)
            && (owner.layout.overflow.contains(&Overflow::Clip)
                || !self.establishes_bfc(node.parent))
        {
            return None;
        }
        let mut children = node.children.iter().copied();
        let mut next = || {
            if edge == 0 {
                children.next()
            } else {
                children.next_back()
            }
        };
        let mut child = next()?;
        if self.classes[child] == NodeClass::Whitespace
            && matches!(s.white_space, WhiteSpace::Normal | WhiteSpace::NoWrap)
        {
            child = next()?;
        }
        if target != id && target != child {
            return None;
        }
        let c = &self.styles[child];
        let (Length::Px(a), Length::Px(b)) = (s.margin[edge], c.margin[edge]) else {
            return None;
        };
        if b == 0.
            || c.display != Display::Block
            || !matches!(c.height, Length::Px(h) if h > 0.)
            || c.max_height != Length::Auto
            || self.establishes_bfc(id)
            || self.absolutely_positioned(child)
            || c.layout.float != crate::style::FloatSide::None
            || c.layout.clear != crate::style::ClearSide::None
            || matches!(
                node.tag.as_str(),
                "body" | "html" | "fieldset" | "details" | "summary"
            )
            || self.is_replaced(id)
            || self.is_structured_button(id)
            || self.document.nodes[child].tag == "#text"
        {
            return None;
        }
        let mut group = AdjoiningMargins::default();
        if target == id {
            group.add(a.clamp(-1024., MAX_EXTENT));
            group.add(b.clamp(-1024., MAX_EXTENT));
        }
        Some(group)
    }
    fn edges(&self, node: usize, basis: f32) -> ([f32; 4], [f32; 4]) {
        let (m, p, _) = self.block_edges(node, basis);
        (m, p)
    }

    fn block_edges(&self, node: usize, basis: f32) -> ([f32; 4], [f32; 4], [AdjoiningMargins; 2]) {
        let s = &self.styles[node];
        let mut m = s
            .margin
            .map(|v| v.resolve(basis).unwrap_or(0.0).clamp(-1024.0, MAX_EXTENT));
        let mut p = s
            .padding
            .map(|v| v.resolve(basis).unwrap_or(0.0).clamp(0.0, MAX_EXTENT));
        for (i, p) in p.iter_mut().enumerate() {
            *p += s.border_width[i].clamp(0.0, 1024.0);
        }
        let parent = if s.height == Length::Auto {
            node
        } else {
            self.document.nodes[node].parent
        };
        let groups = [0, 2].map(|edge| {
            if s.display == Display::Block
                && let Some(group) = self.adjoining_edge(parent, edge, node)
            {
                m[edge] = group.value();
                group
            } else {
                let mut group = AdjoiningMargins::default();
                group.add(m[edge]);
                group
            }
        });
        (m, p, groups)
    }
    fn action(&self, mut id: usize) -> Option<Action> {
        for _ in 0..MAX_DEPTH {
            let node = &self.document.nodes[id];
            if self.is_structured_button(id) {
                return self
                    .document
                    .item_nodes
                    .iter()
                    .position(|&n| n == id)
                    .and_then(|i| self.document.items.get(i))
                    .and_then(|item| match item {
                        Item::Submit { .. } => Some(Action::Submit(id)),
                        Item::Button { kind, .. } => Some(match kind {
                            crate::document::ButtonKind::Submit => Action::Submit(id),
                            crate::document::ButtonKind::Reset => Action::Reset(id),
                            crate::document::ButtonKind::Button => Action::Click(id),
                        }),
                        _ => None,
                    });
            }
            if node.tag == "a"
                && let Some(href) = node.attr("href")
            {
                let url = url::Url::parse(&self.document.base_url)
                    .and_then(|u| u.join(href))
                    .ok()?;
                let allow_chrome = self.document.base_url.starts_with("chrome://");
                if matches!(url.scheme(), "http" | "https")
                    || (allow_chrome && url.scheme() == "chrome")
                {
                    return Some(Action::Link {
                        node: id,
                        href: url.to_string(),
                    });
                }
                return None;
            }
            if node.tag == "summary" && id != 0 && self.document.nodes[node.parent].tag == "details"
            {
                let first_summary = self.document.nodes[node.parent]
                    .children
                    .iter()
                    .copied()
                    .find(|&c| self.document.nodes[c].tag == "summary");
                if Some(id) == first_summary {
                    return Some(Action::Click(id));
                }
            }
            if node.tag == "label" {
                return Some(Action::Click(id));
            }
            if id == 0 {
                return None;
            }
            id = node.parent;
        }
        None
    }
    fn hit(&mut self, id: usize, r: Rect) {
        if self.styles[id].visible
            && self.styles[id].pointer_events
            && let Some(action) = self.action(id)
        {
            // Only descendants need to add coverage to a link. The link's
            // own box already exists and transforms from its raw border.
            if let Action::Link { node, .. } = &action
                && *node != id
            {
                self.scene.box_for(*node, r);
            }
            self.scene.hit(id, r, action);
        }
    }
    fn resolve_background_image_rect(
        &self,
        r: Rect,
        bg: &crate::style::BackgroundImage,
        url: &str,
    ) -> Rect {
        let natural = if matches!(bg.width, Length::Auto) || matches!(bg.height, Length::Auto) {
            self.natural_images
                .get(url)
                .copied()
                .or_else(|| {
                    self.document
                        .resources
                        .get(url)
                        .and_then(|res| {
                            crate::images::decode(&res.bytes, &res.content_type, None, None).ok()
                        })
                        .or_else(|| {
                            crate::images::decode_data_url(url)
                                .ok()
                                .and_then(|(ct, bytes)| {
                                    crate::images::decode(&bytes, &ct, None, None).ok()
                                })
                        })
                        .map(|img| (img.width as f32, img.height as f32))
                })
                .filter(|&(nw, nh)| nw > 0.0 && nh > 0.0)
        } else {
            None
        };
        let (w, h) = match (bg.width.resolve(r.w), bg.height.resolve(r.h)) {
            (Some(w), Some(h)) => (w, h),
            (Some(w), None) => (w, natural.map_or(w, |(nw, nh)| w * nh / nw)),
            (None, Some(h)) => (natural.map_or(h, |(nw, nh)| h * nw / nh), h),
            (None, None) => natural.unwrap_or((r.w, r.h)),
        };
        let w = if w.is_finite() {
            w.clamp(0.0, MAX_EXTENT)
        } else {
            0.0
        };
        let h = if h.is_finite() {
            h.clamp(0.0, MAX_EXTENT)
        } else {
            0.0
        };
        let resolve_pos = |pos: Length, span: f32| -> f32 {
            let raw = pos.resolve(span).unwrap_or(0.0);
            if raw.is_finite() {
                raw.clamp(-MAX_EXTENT, MAX_EXTENT)
            } else {
                0.0
            }
        };
        let dx = resolve_pos(bg.pos_x, r.w - w);
        let dy = resolve_pos(bg.pos_y, r.h - h);
        Rect {
            x: r.x + dx,
            y: r.y + dy,
            w,
            h,
        }
    }
    fn decorate(&mut self, id: usize, r: Rect, padding: [f32; 4]) {
        let s = &self.styles[id];
        if !s.visible {
            return;
        }
        for (sh_idx, sh) in s.box_shadows.iter().enumerate().rev() {
            if !sh.inset {
                self.scene.paint(
                    id,
                    Paint::BoxShadow {
                        bounds: box_shadow_bounds(r, sh),
                        border_rect: r,
                        node: id,
                        padding,
                        shadow_idx: sh_idx,
                    },
                );
            }
        }
        let rounded = has_nonzero_border_radius(s);
        if rounded {
            self.scene
                .paint(id, Paint::RoundedDecoration(r, id, padding));
        } else {
            self.scene.paint(id, Paint::Background(r, id, padding));
            let edges = r.border_edges(s.border_width);
            for (i, edge) in edges.into_iter().enumerate() {
                self.scene.paint(id, Paint::Rect(edge, s.border_color[i]));
            }
        }
        let bg_rr = (rounded && (r.w > 0.0 || r.h > 0.0))
            .then(|| {
                let outer = resolve_rounded_rect(s, r);
                rounded_background_box(outer, s.border_width, padding, s.background_clip)
            })
            .flatten();
        let bg_clip = r.paint_edges();
        for bg in s.background_images.iter().rev() {
            let url = resolve_layout_image_url(&self.document.base_url, &bg.url)
                .unwrap_or_else(|| bg.url.clone());
            let img_rect = self.resolve_background_image_rect(r, bg, &url);
            self.scene
                .paint(id, Paint::Image(img_rect, ImageSource::Resource(url), None));
            if let Some(slot) = self.scene.clips.last_mut() {
                *slot = Some(slot.map_or(bg_clip, |prev| prev.intersect(bg_clip)));
            }
            if let Some(rr) = bg_rr
                && let Some(slot) = self.scene.rounded_clips.last_mut()
            {
                slot.push(rr);
            }
        }
        for (sh_idx, sh) in s.box_shadows.iter().enumerate().rev() {
            if sh.inset {
                self.scene.paint(
                    id,
                    Paint::BoxShadow {
                        bounds: box_shadow_bounds(r, sh),
                        border_rect: r,
                        node: id,
                        padding,
                        shadow_idx: sh_idx,
                    },
                );
            }
        }
    }
    fn image_url(&self, id: usize) -> Option<String> {
        let preferred_ref =
            self.document
                .effective_image_reference(id, self.viewport.width as f32, 1.0)?;
        let preferred = resolve_layout_image_url(&self.document.base_url, &preferred_ref)?;
        if self.document.resources.contains_key(&preferred)
            || (preferred.len() >= 5 && preferred.as_bytes()[..5].eq_ignore_ascii_case(b"data:"))
        {
            return Some(preferred);
        }
        for candidate_ref in self.document.all_image_candidate_references(id) {
            if let Some(resolved) =
                resolve_layout_image_url(&self.document.base_url, &candidate_ref)
                && self.document.resources.contains_key(&resolved)
            {
                return Some(resolved);
            }
        }
        Some(preferred)
    }
    fn replaced_size(
        &mut self,
        id: usize,
        basis: f32,
        containing_height: Option<f32>,
    ) -> (f32, f32) {
        let (width, mut height) = self.replaced_size_base(id, basis, containing_height);
        let has_w_intr = self.styles[id].layout.max_width_intrinsic.is_some()
            || self.styles[id].layout.min_width_intrinsic.is_some();
        let has_h_intr = self.styles[id].layout.max_height_intrinsic.is_some()
            || self.styles[id].layout.min_height_intrinsic.is_some();
        if !has_w_intr && !has_h_intr {
            return (width, height);
        }
        // Replaced content has equal intrinsic minimum/maximum widths. The
        // keyword constrains content independently of the declared sizing box.
        let (natural, natural_height) = self.natural_replaced_size(id, true);
        let intrinsic =
            self.replaced_intrinsic_width(id, basis, containing_height, (natural, natural_height));
        let (_, padding) = self.edges(id, basis);
        let s = &self.styles[id];
        let edges = if s.layout.box_sizing == crate::style::BoxSizing::BorderBox {
            padding[1] + padding[3]
        } else {
            0.0
        };
        let constrained = if has_w_intr {
            let minimum = if s.layout.min_width_intrinsic.is_some() {
                intrinsic
            } else {
                (s.min_width.resolve(basis).unwrap_or(0.0) - edges).max(0.0)
            };
            let maximum = if s.layout.max_width_intrinsic.is_some() {
                intrinsic
            } else {
                MAX_EXTENT
            };
            let c = width.min(maximum).max(minimum).clamp(0.0, MAX_EXTENT);
            if matches!(
                self.document.nodes[id].tag.as_str(),
                "img" | "svg" | "canvas"
            ) && height_length(s.height, containing_height).is_none()
                && natural > 0.0
                && natural_height > 0.0
            {
                let vertical = if s.layout.box_sizing == crate::style::BoxSizing::BorderBox {
                    padding[0] + padding[2]
                } else {
                    0.0
                };
                height = (constrain_height(
                    s,
                    natural_height * c / natural + vertical,
                    containing_height,
                ) - vertical)
                    .max(0.0);
            }
            c
        } else {
            width
        };
        if has_h_intr {
            if s.layout.max_height_intrinsic.is_some() {
                height = height.min(natural_height);
            }
            if s.layout.min_height_intrinsic.is_some() {
                height = height.max(natural_height);
            }
        }
        (constrained, height)
    }
    fn replaced_size_base(
        &mut self,
        id: usize,
        basis: f32,
        containing_height: Option<f32>,
    ) -> (f32, f32) {
        if matches!(
            self.styles[id].layout.width_intrinsic,
            Some(crate::style::IntrinsicSize::MinContent | crate::style::IntrinsicSize::MaxContent)
        ) {
            let natural = self.natural_replaced_size(id, true);
            let intrinsic = self.replaced_intrinsic_width(id, basis, containing_height, natural);
            let (_, padding) = self.edges(id, basis);
            let s = &self.styles[id];
            let (horizontal, vertical) =
                if s.layout.box_sizing == crate::style::BoxSizing::BorderBox {
                    (padding[1] + padding[3], padding[0] + padding[2])
                } else {
                    (0.0, 0.0)
                };
            // Keywords size content; numeric constraints use the declared box.
            let maximum = s
                .max_width
                .resolve(basis)
                .map_or(MAX_EXTENT, |v| (v - horizontal).max(0.0));
            let minimum = s
                .min_width
                .resolve(basis)
                .map_or(0.0, |v| (v - horizontal).max(0.0));
            let width = intrinsic.min(maximum).max(minimum).clamp(0.0, MAX_EXTENT);
            let auto_height = if matches!(
                self.document.nodes[id].tag.as_str(),
                "img" | "svg" | "canvas"
            ) && natural.0 > 0.0
                && natural.1 > 0.0
            {
                width * natural.1 / natural.0
            } else {
                natural.1
            };
            let height =
                height_length(s.height, containing_height).unwrap_or(auto_height + vertical);
            return (
                width,
                (constrain_height(s, height, containing_height) - vertical).max(0.0),
            );
        }
        if self.styles[id].layout.box_sizing == crate::style::BoxSizing::BorderBox {
            let (m, p) = self.edges(id, basis);
            let horizontal = p[1] + p[3];
            let vertical = p[0] + p[2];
            let explicit_width = self.styles[id]
                .width
                .resolve(basis)
                .map(|n| (n - horizontal).max(0.0));
            let height = height_length(self.styles[id].height, containing_height)
                .map(|n| (n - vertical).max(0.0));
            let width = explicit_width.or_else(|| {
                (height.is_none() && basis > 0.0 && self.is_aspect_ratio_only_svg(id))
                    .then_some((basis - m[1] - m[3] - horizontal).max(0.0))
            });
            let (natural_w, natural_h) = if width.is_some() && height.is_some() {
                (0.0, 0.0)
            } else {
                self.natural_replaced_size(id, width != Some(0.0) && height != Some(0.0))
            };
            let explicit_ar = (!self.styles[id].layout.aspect_ratio_auto)
                .then_some(self.styles[id].layout.aspect_ratio)
                .flatten();
            let ratio = explicit_ar.unwrap_or_else(|| (natural_w / natural_h.max(1.0)).max(0.001));
            let has_ratio = explicit_ar.is_some()
                || (matches!(
                    self.document.nodes[id].tag.as_str(),
                    "img" | "svg" | "canvas"
                ) && natural_w > 0.0
                    && natural_h > 0.0);
            let s = &self.styles[id];
            let mut w = width.unwrap_or_else(|| {
                if explicit_ar.is_some() {
                    height.map_or(natural_w, |h| {
                        ((h + vertical) * ratio - horizontal).max(0.0)
                    })
                } else if has_ratio {
                    height.map_or(natural_w, |h| h * ratio)
                } else {
                    natural_w
                }
            });
            let max_w = s
                .max_width
                .resolve(basis)
                .map(|n| (n - horizontal).max(0.0))
                .unwrap_or(MAX_EXTENT);
            let min_w = s
                .min_width
                .resolve(basis)
                .map(|n| (n - horizontal).max(0.0))
                .unwrap_or(0.0);
            w = w.min(max_w).max(min_w).clamp(0.0, MAX_EXTENT);
            let h = height.unwrap_or_else(|| {
                if explicit_ar.is_some() && width.is_some() {
                    ((w + horizontal) / ratio - vertical).max(0.0)
                } else if has_ratio && width.is_some() {
                    w / ratio
                } else if let Some(ar) = explicit_ar {
                    ((w + horizontal) / ar - vertical).max(0.0)
                } else {
                    natural_h
                }
            });
            let h = (constrain_height(s, h + vertical, containing_height) - vertical).max(0.0);
            return (w, h);
        }
        let explicit_width = self.styles[id].width.resolve(basis);
        let height = height_length(self.styles[id].height, containing_height);
        if let (Some(width), Some(height)) = (explicit_width, height) {
            return (
                width.clamp(0.0, MAX_EXTENT),
                constrain_height(&self.styles[id], height, containing_height),
            );
        }
        let width = explicit_width.or_else(|| {
            if height.is_none() && basis > 0.0 && self.is_aspect_ratio_only_svg(id) {
                let (m, p) = self.edges(id, basis);
                Some((basis - m[1] - m[3] - p[1] - p[3]).max(0.0))
            } else {
                None
            }
        });
        let (default_w, default_h) =
            self.natural_replaced_size(id, width != Some(0.0) && height != Some(0.0));
        let node = &self.document.nodes[id];
        let s = &self.styles[id];
        let explicit_ar = (!s.layout.aspect_ratio_auto)
            .then_some(s.layout.aspect_ratio)
            .flatten();
        let has_intrinsic_ratio = matches!(node.tag.as_str(), "img" | "svg" | "canvas")
            && default_w > 0.0
            && default_h > 0.0;
        if !has_intrinsic_ratio && explicit_ar.is_none() {
            return (
                width.unwrap_or(default_w).clamp(0.0, MAX_EXTENT),
                constrain_height(s, height.unwrap_or(default_h), containing_height),
            );
        }
        let ratio = explicit_ar.unwrap_or_else(|| default_w / default_h.max(1.0));
        let used_height = constrain_height(
            s,
            height.unwrap_or_else(|| {
                if let Some(w) = width {
                    w / ratio.max(0.001)
                } else if let Some(ar) = explicit_ar {
                    default_w / ar.max(0.001)
                } else {
                    default_h
                }
            }),
            containing_height,
        );
        (
            width.unwrap_or(used_height * ratio).clamp(0.0, MAX_EXTENT),
            used_height,
        )
    }
    // Natural content dimensions only: no CSS sizes, margins, padding or borders.
    // The legacy paint path still skips decoding explicitly zero-sized images.
    fn natural_replaced_size(&mut self, id: usize, decode_image: bool) -> (f32, f32) {
        if self.document.nodes[id].tag == "svg" {
            if !decode_image {
                return (18.0, 18.0);
            }
            if let Some(size) = self.natural_svg.get(&id) {
                return *size;
            }
            if self.natural_images.len() + self.natural_svg.len() >= 128 {
                return (18.0, 18.0);
            }
            self.prepare_inline_svg(id);
            let decoded = self
                .inline_svg
                .get(&id)
                .and_then(|source| source.as_deref())
                .map(|source| crate::images::decode(source, "image/svg+xml", None, None));
            let size = match decoded {
                Some(Ok(image)) => (image.width as f32, image.height as f32),
                Some(Err(error)) => {
                    self.diagnostics.record(
                        "image-unsupported",
                        format_args!("{error}"),
                        format_args!("{}", self.document.base_url),
                        Some(id),
                        None,
                    );
                    self.inline_svg.insert(id, None);
                    (18.0, 18.0)
                }
                None => (18.0, 18.0),
            };
            if self.natural_images.len() + self.natural_svg.len() < 128 {
                self.natural_svg.insert(id, size);
            }
            return size;
        }
        let image_url = self.image_url(id);
        if self.document.nodes[id].tag == "img"
            && decode_image
            && let Some(url) = &image_url
            && !self.natural_images.contains_key(url)
            && self.natural_images.len() + self.natural_svg.len() < 128
        {
            let dimensions = self
                .document
                .resources
                .get(url)
                .and_then(|resource| {
                    crate::images::decode(&resource.bytes, &resource.content_type, None, None).ok()
                })
                .or_else(|| {
                    crate::images::decode_data_url(url)
                        .ok()
                        .and_then(|(ct, bytes)| crate::images::decode(&bytes, &ct, None, None).ok())
                })
                .map(|image| (image.width as f32, image.height as f32))
                .unwrap_or((18.0, 18.0));
            self.natural_images.insert(url.clone(), dimensions);
        }
        let node = &self.document.nodes[id];
        let s = &self.styles[id];
        if node.tag == "canvas" {
            let parse_canvas_dim = |raw: Option<&str>, default: f32| -> f32 {
                let Some(raw) = raw else {
                    return default;
                };
                let trimmed = raw.trim_start_matches(is_css_space);
                let rest = trimmed.strip_prefix('+').unwrap_or(trimmed);
                let digit_len = rest.bytes().take_while(u8::is_ascii_digit).count();
                if digit_len == 0 {
                    return default;
                }
                match rest[..digit_len].parse::<u64>() {
                    Ok(v) if v <= i32::MAX as u64 => (v as f32).min(MAX_EXTENT),
                    _ => default,
                }
            };
            (
                parse_canvas_dim(node.attr("width"), 300.0),
                parse_canvas_dim(node.attr("height"), 150.0),
            )
        } else if node.tag == "img" {
            image_url
                .as_ref()
                .and_then(|url| self.natural_images.get(url))
                .copied()
                .unwrap_or((18.0, 18.0))
        } else if node.tag == "input"
            && node.attr("type").is_some_and(|t| {
                t.eq_ignore_ascii_case("checkbox") || t.eq_ignore_ascii_case("radio")
            })
        {
            (16.0, 16.0)
        } else if node.tag == "select" {
            let max_label_w = self
                .document
                .item_nodes
                .iter()
                .position(|&n| n == id)
                .and_then(|i| self.document.items.get(i))
                .and_then(|item| match item {
                    Item::Select { options, .. } => Some(
                        options
                            .iter()
                            .map(|o| {
                                self.fonts
                                    .width_weight(&o.label, s.font_size, s.font_weight >= 600)
                            })
                            .fold(24.0f32, f32::max),
                    ),
                    _ => None,
                })
                .unwrap_or(64.0);
            (max_label_w + 24.0, self.line_height(id).max(20.0))
        } else if node.tag == "button"
            || (node.tag == "input"
                && node.attr("type").is_some_and(|kind| {
                    kind.eq_ignore_ascii_case("submit")
                        || kind.eq_ignore_ascii_case("button")
                        || kind.eq_ignore_ascii_case("reset")
                        || kind.eq_ignore_ascii_case("image")
                }))
        {
            let mut owned_fallback = String::new();
            let label = self
                .document
                .item_nodes
                .iter()
                .position(|&n| n == id)
                .and_then(|i| self.document.items.get(i))
                .and_then(|item| match item {
                    Item::Submit { label, .. } | Item::Button { label, .. } => Some(label.as_str()),
                    _ => None,
                })
                .unwrap_or_else(|| {
                    if node.tag == "button" {
                        owned_fallback = collapse(&collect_node_text(self.document, id))
                            .trim()
                            .to_owned();
                        owned_fallback.as_str()
                    } else {
                        node.attr("value").unwrap_or("Submit")
                    }
                });
            (
                self.fonts
                    .width_weight(label, s.font_size, s.font_weight >= 600),
                self.line_height(id),
            )
        } else if node.tag == "textarea" {
            let cols = node
                .attr("cols")
                .and_then(|s| s.parse::<f32>().ok())
                .unwrap_or(20.0)
                .clamp(1.0, 1000.0);
            let rows = node
                .attr("rows")
                .and_then(|s| s.parse::<f32>().ok())
                .unwrap_or(2.0)
                .clamp(1.0, 200.0);
            (
                self.fonts.width("0", s.font_size) * cols,
                self.line_height(id) * rows,
            )
        } else {
            let size = node
                .attr("size")
                .and_then(|s| s.parse::<f32>().ok())
                .unwrap_or(20.0)
                .clamp(1.0, 1000.0);
            (
                self.fonts.width("0", s.font_size) * size,
                self.line_height(id),
            )
        }
    }
    fn intrinsic(&mut self, id: usize, depth: usize) -> Intrinsic {
        self.intrinsic_with_parent(id, depth, None)
    }

    fn intrinsic_with_parent(&mut self, id: usize, depth: usize, parent: Option<f32>) -> Intrinsic {
        let key = (id, parent.map(f32::to_bits), self.font_baseline);
        if let Some(size) = self.intrinsic.get(&key) {
            return *size;
        }
        if !self.spend(depth) || self.styles[id].display == Display::None {
            return Intrinsic::default();
        }
        let s = self.styles[id].clone();
        let (margin, padding) = self.edges(id, 0.);
        let height = ContentHeight::resolve(&s, padding, parent, s.height);
        let mut result = self.content_intrinsic(id, depth, false, &s, height, parent);
        let edges = margin[1] + margin[3] + padding[1] + padding[3];
        let sizing_edges = if s.layout.box_sizing == crate::style::BoxSizing::BorderBox {
            padding[1] + padding[3]
        } else {
            0.0
        };
        if s.layout.width_max_content {
            // Descendants with this preferred width do not shrink their
            // contribution to their longest word under a min-content query.
            // Definite constraints still cap the contribution; the existing
            // minimum handling below has precedence over this maximum.
            if let Length::Px(maximum) = s.max_width {
                result.max = result.max.min((maximum - sizing_edges).max(0.0));
            }
            result.min = result.max;
        } else if s.layout.width_intrinsic == Some(crate::style::IntrinsicSize::MinContent) {
            if let Length::Px(maximum) = s.max_width {
                result.min = result.min.min((maximum - sizing_edges).max(0.0));
            }
            result.max = result.min;
        }
        if s.layout.max_width_intrinsic == Some(crate::style::IntrinsicSize::MinContent) {
            result.max = result.max.min(result.min);
        }
        let flex = matches!(s.display, Display::Flex | Display::InlineFlex)
            && !self.is_replaced(id)
            && s.layout.max_width_intrinsic.is_none()
            && !s.layout.max_width_fit_content;
        if let Length::Px(width) = s.width {
            let width = (width - sizing_edges).max(0.0);
            if flex {
                // The parent measures this box, including a definite zero.
                // Overflowing flex items still paint beyond that width.
                result = Intrinsic {
                    min: width,
                    max: width,
                    ..Intrinsic::default()
                };
            } else {
                // A cell's width contributes to its preferred column size.
                // Only the contents and min-width constrain its minimum.
                if s.display != Display::TableCell {
                    result.min = result.min.max(width);
                }
                result.max = result.max.max(width);
            }
        }
        if flex && let Length::Px(maximum) = s.max_width {
            let maximum = (maximum - sizing_edges).max(0.);
            result.min = result.min.min(maximum);
            result.max = result.max.min(maximum);
        }
        if let Length::Px(width) = s.min_width {
            let width = (width - sizing_edges).max(0.0);
            result.min = result.min.max(width);
            result.max = result.max.max(width);
        }
        result.min = (result.min + edges).clamp(0.0, MAX_EXTENT);
        result.max = (result.max + edges).max(result.min).min(MAX_EXTENT);
        if !matches!(s.display, Display::Inline | Display::Contents) || self.is_replaced(id) {
            result.has_content = true;
        }
        if self.intrinsic.len() < MAX_MEASURE_CACHE {
            self.intrinsic.insert(key, result);
        }
        result
    }
    // The caller spends the current node. Descendant intrinsic contributions
    // retain their own CSS sizing/edges; this node's own constraints are omitted.
    fn content_intrinsic(
        &mut self,
        id: usize,
        depth: usize,
        natural_replaced: bool,
        s: &ComputedStyle,
        height: ContentHeight,
        parent_height: Option<f32>,
    ) -> Intrinsic {
        if self.document.nodes[id].tag != "#text" && is_format(s.display) {
            // The cross size of a single flex line is definite even under
            // a min-content query. Keep columns on their one-column minimum.
            let flex = matches!(s.display, Display::Flex | Display::InlineFlex);
            let row =
                flex && matches!(
                    s.layout.flex_direction,
                    FlexDirection::Row | FlexDirection::RowReverse
                ) && s.layout.flex_wrap == FlexWrap::NoWrap;
            let mut measure = |space, use_height: bool| {
                let constraint = if use_height {
                    height
                } else {
                    ContentHeight::default()
                };
                formatting::run::<false>(self, id, 0., 0., space, constraint, depth + 1)
            };
            let min = measure(taffy::AvailableSpace::MinContent, row);
            let max = measure(taffy::AvailableSpace::MaxContent, flex);
            return match (min, max) {
                (Some(min), Some(max)) => Intrinsic {
                    min: min.width,
                    max: max.width,
                    ..Intrinsic::default()
                },
                _ => {
                    self.exhausted = true;
                    Intrinsic::default()
                }
            };
        }
        let node = &self.document.nodes[id];
        if node.tag == "#text" {
            let text = collapse(material_icon_ligature(&node.text, &s.font_families));
            let trim = matches!(s.white_space, WhiteSpace::Normal | WhiteSpace::NoWrap);
            let start = trim && text.starts_with(' ');
            let end = trim && text.ends_with(' ');
            let space = if start || end {
                text_advance(self.fonts, s, " ")
            } else {
                0.
            };
            let text = if trim { text.trim_matches(' ') } else { &text };
            let max = text_advance(self.fonts, s, text);
            let min = if matches!(s.white_space, WhiteSpace::NoWrap | WhiteSpace::Pre) {
                max
            } else {
                text.split(is_css_space)
                    .map(|word| text_advance(self.fonts, s, word))
                    .fold(0.0, f32::max)
            };
            Intrinsic {
                min,
                max,
                start_space: if start { space } else { 0. },
                end_space: if end { space } else { 0. },
                has_content: !text.is_empty(),
            }
        } else if self.is_replaced(id) {
            let (w, _) = if natural_replaced {
                self.natural_replaced_size(id, true)
            } else {
                self.replaced_size(id, 0.0, parent_height)
            };
            Intrinsic {
                min: w,
                max: w,
                ..Intrinsic::default()
            }
        } else if (is_table(s.display) && !self.table(id).rows.is_empty())
            || anonymous_table::contains(self, id)
        {
            let (mins, maxs) = self.table_columns(id, depth + 1);
            let spacing = self.table_spacing(id)[0] * (mins.len() + 1) as f32;
            let mut size = Intrinsic {
                min: mins.iter().sum::<f32>() + spacing,
                max: maxs.iter().sum::<f32>() + spacing,
                ..Intrinsic::default()
            };
            // A caption spans the table border box, so do not add grid
            // insets to its intrinsic contribution a second time.
            let p = self.edges(id, 0.).1;
            let inset = if is_table(s.display) { p[1] + p[3] } else { 0. };
            for caption in self.table(id).captions.clone() {
                let cap = self.intrinsic(caption, depth + 1);
                size.min = size.min.max(cap.min - inset);
                size.max = size.max.max(cap.max - inset);
            }
            size
        } else {
            let children = node.children.clone();
            let mut current = 0.0f32;
            let mut float_left_w = 0.0f32;
            let mut float_right_w = 0.0f32;
            let mut pending_space = 0.0;
            let mut result = Intrinsic::default();
            let inline = matches!(s.display, Display::Inline | Display::Contents);
            for child in children {
                // Text snapshots carry the parent's full style for painting.
                // Inline text contributes its glyph advances, without another
                // copy of the parent's box, positioning or float properties.
                let child_node = &self.document.nodes[child];
                if child_node.tag == "#text" {
                    let space = s.white_space != WhiteSpace::Pre
                        && self.classes[child] == NodeClass::Whitespace;
                    if !space || result.has_content || inline {
                        let text = self
                            .measure_content_intrinsic(child, depth + 1)
                            .unwrap_or_default();
                        if space && text.max > 0. {
                            pending_space = text.max;
                        } else {
                            result.add_inline(&mut current, &mut pending_space, text);
                        }
                    }
                    continue;
                }
                if self.hidden_or_out_of_flow(child) {
                    continue;
                }
                if self.document.nodes[child].tag == "br" {
                    let br_clear = self.styles[child].layout.clear;
                    result.max = result.max.max(float_left_w + float_right_w + current);
                    current = 0.0;
                    pending_space = 0.0;
                    result.has_content = false;
                    match br_clear {
                        crate::style::ClearSide::Left => float_left_w = 0.0,
                        crate::style::ClearSide::Right => float_right_w = 0.0,
                        crate::style::ClearSide::Both => {
                            float_left_w = 0.0;
                            float_right_w = 0.0;
                        }
                        crate::style::ClearSide::None => {}
                    }
                    continue;
                }
                let child_clear = self.styles[child].layout.clear;
                if child_clear != crate::style::ClearSide::None {
                    result.max = result.max.max(float_left_w + float_right_w + current);
                    match child_clear {
                        crate::style::ClearSide::Left => float_left_w = 0.0,
                        crate::style::ClearSide::Right => float_right_w = 0.0,
                        crate::style::ClearSide::Both => {
                            float_left_w = 0.0;
                            float_right_w = 0.0;
                        }
                        crate::style::ClearSide::None => {}
                    }
                }
                let v = self.intrinsic_with_parent(child, depth + 1, height.definite);
                result.min = result.min.max(v.min);
                match self.styles[child].layout.float {
                    crate::style::FloatSide::Left => {
                        float_left_w += v.max;
                        result.max = result.max.max(float_left_w + float_right_w + current);
                    }
                    crate::style::FloatSide::Right => {
                        float_right_w += v.max;
                        result.max = result.max.max(float_left_w + float_right_w + current);
                    }
                    crate::style::FloatSide::None => {
                        if is_block(self.styles[child].display) {
                            result.max = result
                                .max
                                .max(float_left_w + float_right_w + current)
                                .max(float_left_w + float_right_w + v.max);
                            current = 0.0;
                            pending_space = 0.0;
                            result.has_content = false;
                        } else {
                            result.add_inline(&mut current, &mut pending_space, v);
                        }
                    }
                }
            }
            result.max = result.max.max(float_left_w + float_right_w + current);
            if inline {
                result.end_space = pending_space;
            } else {
                result.start_space = 0.;
            }
            if matches!(s.white_space, WhiteSpace::NoWrap | WhiteSpace::Pre) {
                result.min = result.max;
            }
            result
        }
    }
    fn table(&mut self, id: usize) -> &Table {
        if !self.table_cache.contains_key(&id) {
            let mut rows = Vec::new();
            let mut captions = Vec::new();
            let mut collapsed_cols = Vec::new();
            let mut todo: Vec<(usize, bool)> = self.document.nodes[id]
                .children
                .iter()
                .rev()
                .map(|&c| (c, false))
                .collect();
            let mut count = 0;
            while let Some((child, grp_collapsed)) = todo.pop() {
                if self.styles[child].display == Display::None {
                    continue;
                }
                let collapsed = grp_collapsed
                    || self.styles[child].visibility == crate::style::Visibility::Collapse;
                let node = &self.document.nodes[child];
                match self.styles[child].display {
                    Display::TableCaption if !self.hidden_or_out_of_flow(child) => {
                        captions.push(child)
                    }
                    Display::TableColumnGroup
                        if node
                            .children
                            .iter()
                            .any(|&c| self.styles[c].display == Display::TableColumn) =>
                    {
                        todo.extend(node.children.iter().rev().map(|&c| (c, collapsed)));
                    }
                    Display::TableColumnGroup | Display::TableColumn => {
                        let span = node
                            .attr("span")
                            .and_then(|n| n.parse::<usize>().ok())
                            .unwrap_or(1)
                            .clamp(1, MAX_COLUMNS);
                        collapsed_cols
                            .resize((collapsed_cols.len() + span).min(MAX_COLUMNS), collapsed);
                    }
                    Display::TableRow => {
                        let mut column = 0;
                        let mut cells = Vec::new();
                        for &cell in &self.document.nodes[child].children {
                            if self.styles[cell].display != Display::TableCell
                                || column >= MAX_COLUMNS
                            {
                                continue;
                            }
                            let span = self.document.nodes[cell]
                                .attr("colspan")
                                .and_then(|n| n.parse::<usize>().ok())
                                .unwrap_or(1)
                                .clamp(1, MAX_COLUMNS - column);
                            cells.push(Cell {
                                node: cell,
                                column,
                                span,
                            });
                            column += span;
                        }
                        count = count.max(column);
                        rows.push((Some(child), collapsed, cells));
                    }
                    Display::TableRowGroup
                    | Display::TableHeaderGroup
                    | Display::TableFooterGroup => {
                        todo.extend(node.children.iter().rev().map(|&c| (c, collapsed)));
                    }
                    _ => {}
                }
            }
            self.table_cache.insert(
                id,
                Table {
                    captions,
                    rows,
                    collapsed_cols,
                    columns: count,
                },
            );
        }
        &self.table_cache[&id]
    }
    fn table_spacing(&self, id: usize) -> [f32; 2] {
        if self.styles[id].border_collapse {
            [0.0, 0.0]
        } else {
            self.styles[id].border_spacing.map(|n| n.clamp(0.0, 1024.0))
        }
    }
    fn table_columns(&mut self, id: usize, depth: usize) -> (Vec<f32>, Vec<f32>) {
        let columns = self.table(id).columns;
        let collapsed_cols = self.table(id).collapsed_cols.clone();
        let rows = self.table(id).rows.clone();
        let mut min = vec![0.0f32; columns];
        let mut max = min.clone();
        let mut spans = Vec::new();
        for (_, _, cells) in rows {
            for cell in cells {
                let intrinsic = self.intrinsic(cell.node, depth + 1);
                if cell.span == 1 {
                    min[cell.column] = min[cell.column].max(intrinsic.min);
                    max[cell.column] = max[cell.column].max(intrinsic.max);
                } else {
                    spans.push((cell, intrinsic));
                }
            }
        }
        for (cell, intrinsic) in spans {
            let range = cell.column..cell.column + cell.span;
            let spacing = self.table_spacing(id)[0] * (cell.span - 1) as f32;
            distribute_deficit(&mut min[range.clone()], (intrinsic.min - spacing).max(0.0));
            distribute_deficit(&mut max[range.clone()], (intrinsic.max - spacing).max(0.0));
            for i in range {
                max[i] = max[i].max(min[i]);
            }
        }
        for (c, &is_col_collapsed) in collapsed_cols.iter().enumerate() {
            if is_col_collapsed && c < columns {
                min[c] = 0.0;
                max[c] = 0.0;
            }
        }
        (min, max)
    }

    /// Returns outer width and height, including margins.
    fn block(
        &mut self,
        id: usize,
        x: f32,
        y: f32,
        available: f32,
        containing_height: Option<f32>,
        forced: Option<f32>,
        depth: usize,
    ) -> (f32, f32) {
        let (w, h) =
            self.block_layout::<true>(id, x, y, available, containing_height, forced, depth);
        (w, h.max(0.0))
    }

    // One calculation path for paint and measurement. EMIT=false never touches
    // Scene: no temporary paint commands, rounded boxes, hits or scene shifts.
    fn block_layout<const EMIT: bool>(
        &mut self,
        id: usize,
        x: f32,
        y: f32,
        available: f32,
        containing_height: Option<f32>,
        forced: Option<f32>,
        depth: usize,
    ) -> (f32, f32) {
        self.block_layout_context::<EMIT>(
            id,
            x,
            y,
            available,
            containing_height,
            forced,
            depth,
            false,
        )
    }

    // Admission and layout share the same sizing calculation. This step
    // only measures intrinsic content and never lays out an extra line.
    fn block_sizing(
        &mut self,
        id: usize,
        s: &ComputedStyle,
        available: f32,
        containing_height: Option<f32>,
        forced: Option<f32>,
        intrinsic_depth: usize,
        shrink_to_fit: bool,
    ) -> Option<BlockSizing> {
        let (margin, padding) = self.edges(id, available);
        let is_table = is_table(s.display);
        let horizontal = padding[1] + padding[3];
        let sizing_edges = if is_table || s.layout.box_sizing == crate::style::BoxSizing::BorderBox
        {
            0.0
        } else {
            horizontal
        };
        let constraints = ContentHeight::resolve(s, padding, containing_height, s.height);
        // Intrinsic width keywords always size the content box. Apply the
        // outer edges once, independently of numeric box-sizing.
        let stretch = (available - margin[1] - margin[3] - horizontal).max(0.);
        let intrinsic_width = |layout: &mut Self, keyword| {
            layout
                .measure_intrinsic_at(id, intrinsic_depth, constraints)
                .map(|size| size.width(keyword, stretch) + horizontal)
        };
        let mut width = if let Some(f) = forced {
            f
        } else if let Some(w) = s.width.resolve(available) {
            w + sizing_edges
        } else if let Some(kw) = s.layout.width_intrinsic {
            intrinsic_width(self, kw)?
        } else if is_table {
            let i = self.intrinsic(id, intrinsic_depth);
            i.max.min(available).max(i.min)
        } else if let Some(ar) = s.layout.aspect_ratio
            && let Some(def_h) = height_length(s.height, containing_height)
        {
            let used_border_h = if s.layout.box_sizing == crate::style::BoxSizing::BorderBox {
                constrain_height(s, def_h, containing_height).max(padding[0] + padding[2])
            } else {
                constrain_height(s, def_h, containing_height) + padding[0] + padding[2]
            };
            if s.layout.box_sizing == crate::style::BoxSizing::BorderBox {
                (used_border_h * ar).max(horizontal)
            } else {
                (used_border_h - padding[0] - padding[2]).max(0.0) * ar + horizontal
            }
        } else if shrink_to_fit || s.layout.float != crate::style::FloatSide::None {
            // Automatic floats and atomic inlines use the space between
            // the resolved edges (CSS 2 §10.3.5 and §10.3.9).
            intrinsic_width(self, IntrinsicSize::FitContent)?
        } else {
            (available - margin[1] - margin[3]).max(horizontal)
        };
        if let Some(max) = s.max_width.resolve(available) {
            width = width.min(max + sizing_edges);
        }
        if let Some(kw) = s.layout.max_width_intrinsic {
            width = width.min(intrinsic_width(self, kw)?);
        }
        width = width.max(s.min_width.resolve(available).unwrap_or(0.0) + sizing_edges);
        if let Some(kw) = s.layout.min_width_intrinsic {
            width = width.max(intrinsic_width(self, kw)?);
        }
        width = width.max(horizontal).clamp(0.0, MAX_EXTENT);
        Some(BlockSizing {
            width,
            margin,
            padding,
            constraints,
        })
    }

    fn block_layout_context<const EMIT: bool>(
        &mut self,
        id: usize,
        x: f32,
        y: f32,
        available: f32,
        containing_height: Option<f32>,
        forced: Option<f32>,
        depth: usize,
        shrink_to_fit: bool,
    ) -> (f32, f32) {
        if !self.spend(depth) || self.styles[id].display == Display::None {
            return (0.0, 0.0);
        }
        if self.is_replaced(id) {
            return self.replaced::<EMIT>(id, x, y, available, containing_height, None);
        }
        let styles = Arc::clone(&self.styles);
        let s = &styles[id];
        let Some(BlockSizing {
            width,
            mut margin,
            padding,
            constraints,
        }) = self.block_sizing(
            id,
            s,
            available,
            containing_height,
            forced,
            depth + 1,
            shrink_to_fit,
        )
        else {
            return (0., 0.);
        };
        let is_table = is_table(s.display);
        let horizontal = padding[1] + padding[3];
        let specified_height = constraints.definite;
        let extra = (available - width - margin[1] - margin[3]).max(0.0);
        // Atomic inlines and floats use zero for auto horizontal margins.
        match (s.margin[3], s.margin[1]) {
            _ if shrink_to_fit => {}
            (Length::Auto, Length::Auto) => {
                margin[3] = extra / 2.0;
                margin[1] = extra / 2.0;
            }
            (Length::Auto, _) => margin[3] = extra,
            (_, Length::Auto) => margin[1] = extra,
            _ if is_table && id != 0 => {
                let parent = self.document.nodes[id].parent;
                if self.styles[parent].text_align == TextAlign::Center {
                    margin[3] += extra / 2.0;
                } else if self.styles[parent].text_align == TextAlign::Right
                    || (s.display == Display::Table
                        && self.styles[parent].direction == crate::style::TextDirection::Rtl)
                {
                    margin[3] += extra;
                }
            }
            _ if forced.is_none()
                && id != 0
                && !matches!(
                    s.display,
                    Display::InlineBlock
                        | Display::InlineFlex
                        | Display::InlineGrid
                        | Display::InlineTable
                        | Display::TableCell
                )
                && self.styles[self.document.nodes[id].parent].direction
                    == crate::style::TextDirection::Rtl =>
            {
                margin[3] = available - width - margin[1];
            }
            _ => {}
        }
        let (dx, dy) = if s.layout.position == crate::style::Position::Relative {
            (
                s.layout.inset[3]
                    .resolve(available)
                    .or_else(|| s.layout.inset[1].resolve(available).map(|v| -v))
                    .unwrap_or(0.0),
                height_length_signed(s.layout.inset[0], containing_height)
                    .or_else(|| {
                        height_length_signed(s.layout.inset[2], containing_height).map(|v| -v)
                    })
                    .unwrap_or(0.0),
            )
        } else {
            (0.0, 0.0)
        };
        let bx = x + margin[3] + dx;
        let by = y + margin[0] + dy;
        let self_start_mark = if EMIT {
            self.scene.mark()
        } else {
            (0, 0, 0, 0)
        };
        // Reserve decoration before children so parent backgrounds stay behind them.
        let start = if EMIT {
            let start = self.scene.paints.len();
            self.decorate(
                id,
                Rect {
                    x: bx,
                    y: by,
                    w: width,
                    h: 0.0,
                },
                padding,
            );
            start
        } else {
            0
        };
        let children_start = if EMIT {
            self.scene.mark()
        } else {
            (0, 0, 0, 0)
        };
        let content_x = bx + padding[3];
        let content_y = by + padding[0];
        let content_w = (width - horizontal).max(0.0);
        let ar_content_height = if specified_height.is_none()
            && s.layout.height_intrinsic.is_none()
            && !is_table
            && s.display != Display::TableCell
        {
            s.layout.aspect_ratio.map(|ar| {
                let raw = if s.layout.box_sizing == crate::style::BoxSizing::BorderBox {
                    (width / ar - padding[0] - padding[2]).max(0.0)
                } else {
                    content_w / ar
                };
                if s.layout.box_sizing == crate::style::BoxSizing::BorderBox {
                    (constrain_height(s, raw + padding[0] + padding[2], containing_height)
                        - padding[0]
                        - padding[2])
                        .max(0.0)
                } else {
                    constrain_height(s, raw, containing_height)
                }
            })
        } else {
            None
        };
        // The synthetic document represents the initial containing block.
        // Minimum/maximum height alone must not make an auto height definite.
        let child_height = if id == 0 {
            containing_height
        } else {
            specified_height.or(ar_content_height)
        };
        let saved_floats = self.establishes_bfc(id).then(|| {
            (
                std::mem::take(&mut self.floats),
                std::mem::replace(&mut self.last_float_top, content_y),
            )
        });
        let mut content_h = if is_format(s.display) {
            formatting::run::<EMIT>(
                self,
                id,
                content_x,
                content_y,
                taffy::AvailableSpace::Definite(content_w),
                ContentHeight {
                    definite: child_height,
                    ..constraints
                }
                .flex_bounds(s, |v| {
                    // The intrinsic minimum is taken from the unclamped content.
                    if s.layout.min_height_intrinsic.is_some() {
                        return None;
                    }
                    ContentHeight::resolve(s, padding, containing_height, v).definite
                }),
                depth + 1,
            )
            .map_or_else(|| 0.0, |size| size.height)
        } else if is_table {
            self.layout_table::<EMIT>(id, content_x, content_y, content_w, child_height, depth + 1)
        } else if anonymous_table::contains(self, id) {
            anonymous_table::run::<EMIT>(
                self,
                id,
                content_x,
                content_y,
                content_w,
                child_height,
                depth + 1,
            )
        } else {
            self.flow::<EMIT>(id, content_x, content_y, content_w, child_height, depth + 1)
        };
        if let Some((owner, Some(offset))) = &mut self.inline_baseline
            && *owner == id
        {
            // Keep the top margin and padding, excluding relative positioning.
            *offset -= y + dy;
        }
        if let Some((prev_floats, prev_top)) = saved_floats {
            let float_bottom = self
                .floats
                .iter()
                .map(|f| f.y + f.h - content_y)
                .fold(0.0f32, f32::max);
            self.floats = prev_floats;
            self.last_float_top = prev_top;
            if specified_height.is_none() {
                content_h = content_h.max(float_bottom);
            }
        }
        // Table and cell heights remain minimums for their contents. Ordinary
        // blocks can overflow their specified height without enlarging it.
        let used_height = if is_table || s.display == Display::TableCell {
            content_h.max(specified_height.unwrap_or(0.0))
        } else if let Some(spec) = specified_height {
            spec
        } else if let Some(ar_h) = ar_content_height {
            if s.min_height == Length::Auto
                && s.layout.overflow == [crate::style::Overflow::Visible; 2]
            {
                let max_ch = height_length(s.max_height, containing_height)
                    .map(|mh| {
                        if s.layout.box_sizing == crate::style::BoxSizing::BorderBox {
                            (mh - padding[0] - padding[2]).max(0.0)
                        } else {
                            mh
                        }
                    })
                    .unwrap_or(MAX_EXTENT);
                ar_h.max(content_h.min(max_ch))
            } else {
                ar_h
            }
        } else {
            content_h
        };
        let mut h = if s.layout.box_sizing == crate::style::BoxSizing::BorderBox {
            constrain_height(s, used_height + padding[0] + padding[2], containing_height)
                .max(padding[0] + padding[2])
        } else {
            constrain_height(s, used_height, containing_height) + padding[0] + padding[2]
        };
        let intrinsic_border_h = content_h + padding[0] + padding[2];
        if s.layout.max_height_intrinsic.is_some() {
            h = h.min(intrinsic_border_h);
        }
        if s.layout.min_height_intrinsic.is_some() {
            h = h.max(intrinsic_border_h);
        }
        let h = h.clamp(0.0, MAX_EXTENT);
        let rect = Rect {
            x: bx,
            y: by,
            w: width,
            h,
        };
        // Update reserved background/border boxes after determining content height.
        if EMIT {
            formatting::record_abspos_children(
                self,
                id,
                Rect {
                    x: content_x,
                    y: content_y,
                    w: content_w,
                    h: (h - padding[0] - padding[2]).max(0.0),
                },
            );
            let visual = self.visual_rect(id, rect);
            if s.display != Display::TableCell {
                if let Some(clip) = self.clip_for(id, visual) {
                    self.scene.clip(children_start, clip);
                }
                if let Some(rr) = self.rounded_clip_for(id, visual) {
                    self.scene.clip_rounded(children_start, rr);
                }
            }
            self.finish_decoration(start, id, visual, padding);
            self.scene.border_for(id, rect);
            if s.display != Display::TableCell || forced.is_none() {
                // Ordinary flow exposes the full measured extent, including
                // fractional text advances. Only paint and hits use visual edges.
                self.scene.box_for(id, rect);
                self.hit(id, visual);
            }
            self.finish_box(id, rect, self_start_mark);
        }
        (width + margin[1] + margin[3], h + margin[0] + margin[2])
    }
    fn finish_box(&mut self, id: usize, r: Rect, start: (usize, usize, usize, usize)) {
        let (clip, rounded) = self.self_clip_for(id, self.visual_rect(id, r));
        if let Some(c) = clip {
            self.scene.clip(start, c);
        }
        if let Some(rr) = rounded {
            self.scene.clip_rounded(start, rr);
        }
        if self.styles[id].layout.position == crate::style::Position::Sticky {
            self.scene
                .sticky_ranges
                .push((id, start, self.scene.mark(), r));
        }
    }
    fn finish_decoration(&mut self, start: usize, id: usize, r: Rect, padding: [f32; 4]) {
        if !self.styles[id].visible {
            return;
        }
        let s = self.styles[id].clone();
        let mut cursor = start;
        for (_, sh) in s.box_shadows.iter().enumerate().rev() {
            if !sh.inset {
                if let Some(Paint::BoxShadow {
                    bounds,
                    border_rect,
                    ..
                }) = self.scene.paints.get_mut(cursor)
                {
                    *bounds = box_shadow_bounds(r, sh);
                    *border_rect = r;
                }
                cursor += 1;
            }
        }
        let rounded = has_nonzero_border_radius(&s);
        if rounded {
            if let Some(Paint::RoundedDecoration(old, ..)) = self.scene.paints.get_mut(cursor) {
                *old = r;
            }
            cursor += 1;
        } else {
            let rects = std::iter::once(r).chain(r.border_edges(s.border_width));
            for (i, rect) in rects.enumerate() {
                if let Some(Paint::Rect(old, _) | Paint::Background(old, ..)) =
                    self.scene.paints.get_mut(cursor + i)
                {
                    *old = rect;
                }
            }
            cursor += 5;
        }
        let bg_rr = rounded
            .then(|| {
                let outer = resolve_rounded_rect(&s, r);
                rounded_background_box(outer, s.border_width, padding, s.background_clip)
            })
            .flatten();
        let bg_clip = r.paint_edges();
        for (i, bg) in s.background_images.iter().rev().enumerate() {
            let url = resolve_layout_image_url(&self.document.base_url, &bg.url)
                .unwrap_or_else(|| bg.url.clone());
            let img_rect = self.resolve_background_image_rect(r, bg, &url);
            let idx = cursor + i;
            if let Some(Paint::Image(old, ..)) = self.scene.paints.get_mut(idx) {
                *old = img_rect;
            }
            if let Some(slot) = self.scene.clips.get_mut(idx) {
                *slot = Some(bg_clip);
            }
            if let Some(rr) = bg_rr
                && let Some(slot) = self.scene.rounded_clips.get_mut(idx)
            {
                slot.clear();
                slot.push(rr);
            }
        }
        cursor += s.background_images.len();
        for (_, sh) in s.box_shadows.iter().enumerate().rev() {
            if sh.inset {
                if let Some(Paint::BoxShadow {
                    bounds,
                    border_rect,
                    ..
                }) = self.scene.paints.get_mut(cursor)
                {
                    *bounds = box_shadow_bounds(r, sh);
                    *border_rect = r;
                }
                cursor += 1;
            }
        }
    }
    // The advance includes signed margins. Clamp the combined box, not
    // a negative margin that overlaps the grid.
    fn layout_captions<const EMIT: bool>(
        &mut self,
        id: usize,
        mut r: Rect,
        bottom: bool,
        depth: usize,
    ) -> f32 {
        let y = r.y;
        for c in self.table(id).captions.clone() {
            if self.styles[c].caption_bottom == bottom {
                r.y += self
                    .block_layout::<EMIT>(c, r.x, r.y, r.w, None, None, depth + 1)
                    .1;
            }
        }
        r.y - y
    }
    fn layout_table<const EMIT: bool>(
        &mut self,
        id: usize,
        x: f32,
        y: f32,
        width: f32,
        containing_height: Option<f32>,
        depth: usize,
    ) -> f32 {
        if self.table(id).captions.is_empty() {
            return self.table_grid::<EMIT>(id, x, y, width, containing_height, 0., depth);
        }
        let p = self.edges(id, width).1;
        let mut outer = Rect {
            x: x - p[3],
            y,
            w: width + p[1] + p[3],
            h: 0.,
        };
        let top = self.layout_captions::<EMIT>(id, outer, false, depth);
        let grid = self
            .table_grid::<EMIT>(id, x, y + top, width, containing_height, 0., depth)
            .max(containing_height.unwrap_or_default());
        outer.y += top + grid;
        (top + grid + self.layout_captions::<EMIT>(id, outer, true, depth)).max(0.)
    }
    fn table_grid<const EMIT: bool>(
        &mut self,
        id: usize,
        x: f32,
        y: f32,
        width: f32,
        grid: Option<f32>,
        minimum: f32,
        depth: usize,
    ) -> f32 {
        // Without internal table boxes the ordinary children form the
        // contents of one anonymous cell. Preserve their flow and hit targets.
        if self.table(id).rows.is_empty() {
            return self.flow::<EMIT>(id, x, y, width, grid, depth + 1);
        }
        let (mut min, mut max) = self.table_columns(id, depth + 1);
        let collapsed_cols = self.table(id).collapsed_cols.clone();
        let rows = self.table(id).rows.clone();
        let spacing = self.table_spacing(id);
        let mut fixed: Vec<_> = (0..min.len())
            .map(|c| collapsed_cols.get(c) == Some(&true))
            .collect();
        let space = spacing[0] * (fixed.iter().filter(|&&v| !v).count() + 1) as f32;
        for (_, _, cells) in &rows {
            for cell in cells {
                if cell.span == 1 && collapsed_cols.get(cell.column) != Some(&true) {
                    let style = &self.styles[cell.node];
                    if let Some(w) = style.width.resolve(width) {
                        max[cell.column] = max[cell.column].max(w);
                        fixed[cell.column] = true;
                    }
                }
            }
        }
        let available = (width - space).max(0.0);
        let total_max = max.iter().sum::<f32>();
        let widths: Vec<f32> = if available > total_max && fixed.iter().any(|f| !f) {
            let flexible = max
                .iter()
                .zip(&fixed)
                .filter(|(_, fixed)| !**fixed)
                .map(|(max, _)| *max)
                .sum::<f32>();
            let count = fixed.iter().filter(|f| !**f).count() as f32;
            max.iter()
                .zip(&fixed)
                .map(|(max, fixed)| {
                    max + if *fixed {
                        0.0
                    } else {
                        (available - total_max)
                            * if flexible > 0.0 {
                                max / flexible
                            } else {
                                1.0 / count
                            }
                    }
                })
                .collect()
        } else {
            // Honor constrained columns before growing auto columns.
            let preferred: f32 = (0..min.len())
                .map(|i| if fixed[i] { max[i] } else { min[i] })
                .sum();
            for i in 0..min.len() {
                if available >= preferred && fixed[i] {
                    min[i] = max[i];
                } else if available < preferred && !fixed[i] {
                    max[i] = min[i];
                }
            }
            allocate_columns(&min, &max, available)
        };
        let is_rtl = self.styles[id].direction == crate::style::TextDirection::Rtl;
        let total_table_w = (widths.iter().sum::<f32>() + space).max(width);
        let mut top = y;
        // The extra space can stretch an auto row without giving its
        // percentage children a definite height.
        let grid_h = grid
            .filter(|_| is_table(self.styles[id].display))
            .unwrap_or_default()
            .max(minimum);
        let grid_end = top + grid_h;
        let single = rows.len() == 1;
        top += spacing[1];
        for (row, row_collapsed, cells) in rows {
            if row_collapsed {
                continue;
            }
            let row_start = if EMIT && let Some(row) = row {
                let start = self.scene.paints.len();
                self.decorate(
                    row,
                    Rect {
                        x,
                        y: top,
                        w: width,
                        h: 0.0,
                    },
                    self.styles[row].border_width,
                );
                start
            } else {
                0
            };
            let row_style = row.map(|r| &self.styles[r]);
            let specified = row_style.and_then(|s| height_length(s.height, grid));
            let mut height =
                row_style.map_or(0., |s| constrain_height(s, specified.unwrap_or(0.), grid));
            let row_height = specified.map(|_| height);
            let mut ranges = Vec::new();
            if single && row_height.is_none() {
                height = height.max(grid_h - 2. * spacing[1]);
            }
            for cell in cells {
                let active_cols = (cell.column..cell.column + cell.span)
                    .filter(|&c| collapsed_cols.get(c) != Some(&true))
                    .count();
                if active_cols == 0 {
                    continue;
                }
                let preceding_active = (0..cell.column)
                    .filter(|&c| collapsed_cols.get(c) != Some(&true))
                    .count();
                let cw = widths[cell.column..cell.column + cell.span]
                    .iter()
                    .sum::<f32>()
                    + spacing[0] * (active_cols - 1) as f32;
                let offset_before = spacing[0]
                    + widths[..cell.column].iter().sum::<f32>()
                    + spacing[0] * preceding_active as f32;
                let left = if is_rtl {
                    x + total_table_w - offset_before - cw
                } else {
                    x + offset_before
                };
                let start = if EMIT {
                    self.scene.mark()
                } else {
                    (0, 0, 0, 0)
                };
                let (_, h) = self.block_layout::<EMIT>(
                    cell.node,
                    left,
                    top,
                    cw,
                    row_height,
                    Some(cw),
                    depth + 1,
                );
                height = height.max(h);
                if EMIT {
                    ranges.push((cell.node, start, self.scene.mark(), h, left, cw));
                }
            }
            for (cell, start, end, h, left, cw) in ranges {
                let dy = match self.styles[cell].vertical_align {
                    VerticalAlign::Bottom => height - h,
                    VerticalAlign::Middle => (height - h) / 2.0,
                    _ => 0.0,
                };
                if dy > 0.0 {
                    self.scene.shift_range(start, end, 0.0, dy);
                }
                let cell_rect = Rect {
                    x: left,
                    y: top,
                    w: cw,
                    h: height,
                };
                let (_, cell_padding) = self.edges(cell, cw);
                // The cell background/border spans the complete row, not only its content.
                self.scene.border_for(cell, cell_rect);
                let mark = self.scene.mark();
                // Preserve the measured box of a cell sized against a definite row.
                let bounds = if row_height.is_some() && self.styles[cell].height != Length::Auto {
                    Rect {
                        y: top + dy,
                        h,
                        ..cell_rect
                    }
                } else {
                    cell_rect
                };
                self.scene.box_for(cell, bounds);
                let cell_rect = self.visual_rect(cell, cell_rect);
                self.hit(cell, cell_rect);
                if let Some(clip) = self.self_clip_for(cell, cell_rect).0 {
                    self.scene.clip(mark, clip);
                }
                self.finish_decoration(start.0, cell, cell_rect, cell_padding);
                if let Some(clip) = self.clip_for(cell, cell_rect) {
                    self.scene.clip_range(start, end, clip, Some(cell));
                }
                if let Some(rr) = self.rounded_clip_for(cell, cell_rect) {
                    for p in start.0..end.0 {
                        if self.scene.paint_nodes[p] != cell {
                            self.scene.rounded_clips[p].push(rr);
                        }
                    }
                }
            }
            if EMIT && let Some(row) = row {
                let row_rect = Rect {
                    x,
                    y: top,
                    w: width,
                    h: height,
                };
                self.scene.border_for(row, row_rect);
                self.finish_decoration(
                    row_start,
                    row,
                    self.visual_rect(row, row_rect),
                    self.styles[row].border_width,
                );
                self.scene.box_for(row, row_rect);
            }
            top = (top + height + spacing[1]).min(MAX_EXTENT);
        }
        top.max(grid_end) - y
    }
    fn tokens(&mut self, id: usize, out: &mut Vec<Token>, depth: usize) -> InlineEnd {
        use InlineEnd::*;
        if self.absolutely_positioned(id) {
            if out.len() < MAX_OPS {
                out.push(Token::StaticPos(id));
                if self.styles[id].display != Display::None {
                    return Fragment;
                }
            }
            return Transparent;
        }
        if !self.spend(depth) || out.len() >= MAX_OPS || self.styles[id].display == Display::None {
            return Transparent;
        }
        let node = &self.document.nodes[id];
        let s = self.styles[id].clone();
        if node.tag == "#text" {
            if s.white_space == WhiteSpace::NoWrap {
                // Shape a nowrap text run as the same unbreakable phrase used
                // by intrinsic sizing. Keep edge spaces collapsible across nodes.
                let text = collapse(material_icon_ligature(&node.text, &s.font_families));
                let word = text.trim_matches(is_css_space);
                let parts = [
                    text.starts_with(' ').then_some(" "),
                    (!word.is_empty()).then_some(word),
                    (!word.is_empty() && text.ends_with(' ')).then_some(" "),
                ];
                if parts.iter().flatten().count() > MAX_OPS.saturating_sub(out.len()) {
                    self.exhausted = true;
                    return Transparent;
                }
                for part in parts.into_iter().flatten() {
                    let width = text_advance(self.fonts, &s, part);
                    if part == " " {
                        if !matches!(out.last(), Some(Token::Space { .. })) {
                            out.push(Token::Space { node: id, width });
                        }
                    } else {
                        out.push(Token::Word {
                            node: id,
                            text: part.to_owned(),
                            width,
                        });
                    }
                }
                return if word.is_empty() {
                    Transparent
                } else {
                    Fragment
                };
            }
            let start = out.len();
            let mut word = String::new();
            for ch in material_icon_ligature(&node.text, &s.font_families).chars() {
                if out.len() >= MAX_OPS {
                    self.exhausted = true;
                    break;
                }
                if is_css_space(ch) {
                    if !word.is_empty() {
                        let width = text_advance(self.fonts, &s, &word);
                        out.push(Token::Word {
                            node: id,
                            text: std::mem::take(&mut word),
                            width,
                        });
                    }
                    if !matches!(out.last(), Some(Token::Space { .. })) {
                        out.push(Token::Space {
                            node: id,
                            width: text_advance(self.fonts, &s, " "),
                        });
                    }
                } else {
                    word.push(ch);
                }
            }
            if !word.is_empty() {
                let width = text_advance(self.fonts, &s, &word);
                out.push(Token::Word {
                    node: id,
                    text: word,
                    width,
                });
            }
            if matches!(&out[start..], [] | [Token::Space { .. }]) {
                return Transparent;
            }
        } else if node.tag == "br" {
            out.push(Token::Break(id));
            return ForcedBreak;
        } else if s.layout.float != crate::style::FloatSide::None {
            out.push(Token::Float(id));
        } else if self.is_replaced(id) && is_block(s.display) {
            out.push(Token::Block(id));
        } else if self.is_replaced(id)
            || matches!(
                s.display,
                Display::InlineBlock
                    | Display::InlineTable
                    | Display::InlineFlex
                    | Display::InlineGrid
            )
        {
            out.push(Token::Box(id));
        } else if is_block(s.display) {
            out.push(Token::Block(id));
        } else {
            let (margin, padding) = self.edges(id, 0.0);
            let (start_gap, end_gap) = if s.direction == crate::style::TextDirection::Rtl {
                (margin[1] + padding[1], margin[3] + padding[3])
            } else {
                (margin[3] + padding[3], margin[1] + padding[1])
            };
            if start_gap != 0.0 {
                out.push(Token::Gap(start_gap));
            }
            let mut end = if s.display == Display::Contents {
                Transparent
            } else {
                Fragment
            };
            for child in node.children.clone() {
                match self.tokens(child, out, depth + 1) {
                    Transparent => {}
                    next => end = next,
                }
            }
            if end_gap != 0.0 && !matches!(end, ForcedBreak) {
                out.push(Token::Gap(end_gap));
            }
            return end;
        }
        Fragment
    }
    fn establishes_bfc(&self, id: usize) -> bool {
        if id == 0 {
            return true;
        }
        let s = &self.styles[id];
        if s.layout.float != crate::style::FloatSide::None
            || self.absolutely_positioned(id)
            || matches!(
                s.display,
                Display::InlineBlock
                    | Display::TableCell
                    | Display::TableCaption
                    | Display::Table
                    | Display::InlineTable
                    | Display::Flex
                    | Display::InlineFlex
                    | Display::Grid
                    | Display::InlineGrid
            )
            || (self.viewport_overflow != Some(id)
                && s.layout.overflow != [crate::style::Overflow::Visible; 2])
        {
            return true;
        }
        let mut parent = self.document.nodes[id].parent;
        while parent != 0 && self.styles[parent].display == Display::Contents {
            parent = self.document.nodes[parent].parent;
        }
        parent != 0 && is_format(self.styles[parent].display)
    }

    fn clear_y(&self, clear: crate::style::ClearSide) -> f32 {
        use crate::style::{ClearSide, FloatSide};
        let mut y = f32::NEG_INFINITY;
        for f in &self.floats {
            let matches_side = match clear {
                ClearSide::None => false,
                ClearSide::Left => f.side == FloatSide::Left,
                ClearSide::Right => f.side == FloatSide::Right,
                ClearSide::Both => true,
            };
            if matches_side {
                y = y.max(f.y + f.h);
            }
        }
        y
    }

    fn float_band(&self, x: f32, width: f32, y_top: f32, h: f32) -> (f32, f32, Option<f32>) {
        let mut left = x;
        let mut right = x + width;
        let mut next_bottom: Option<f32> = None;
        let y_end = y_top + h.max(0.01);
        for f in &self.floats {
            let f_bottom = f.y + f.h;
            if f_bottom > y_top + 0.001 && (h <= 0.0 || f.y < y_end - 0.001) {
                match f.side {
                    crate::style::FloatSide::Left => left = left.max(f.x + f.w),
                    crate::style::FloatSide::Right => right = right.min(f.x),
                    crate::style::FloatSide::None => {}
                }
                next_bottom = Some(next_bottom.map_or(f_bottom, |cur| cur.min(f_bottom)));
            }
        }
        (left, right, next_bottom)
    }

    fn measure_or_emit_float<const EMIT: bool>(
        &mut self,
        child: usize,
        x: f32,
        y: f32,
        containing_w: f32,
        containing_h: Option<f32>,
        depth: usize,
    ) -> (f32, f32) {
        if self.is_replaced(child) {
            return self.replaced::<EMIT>(child, x, y, containing_w, containing_h, None);
        }
        if self.is_structured_button(child) {
            return self.inline_button::<EMIT>(child, x, y, containing_w, containing_h, depth);
        }
        self.block_layout_context::<EMIT>(
            child,
            x,
            y,
            containing_w,
            containing_h,
            None,
            depth,
            true,
        )
    }

    fn absolutely_positioned(&self, id: usize) -> bool {
        use crate::style::Position;
        matches!(
            self.styles[id].layout.position,
            Position::Absolute | Position::Fixed
        )
    }

    fn hidden_or_out_of_flow(&self, id: usize) -> bool {
        self.styles[id].display == Display::None || self.absolutely_positioned(id)
    }

    // A zero-height box can still contain a line. Carry margins through
    // only if no in-flow content or formatting boundary intervenes.
    fn end_margins(
        &self,
        margins: &mut AdjoiningMargins,
        id: usize,
        groups: [AdjoiningMargins; 2],
        outer: f32,
    ) -> f32 {
        let through = outer == groups[0].value() + groups[1].value()
            && self.styles[id].display == Display::Block
            && !self.establishes_bfc(id)
            && !self.is_replaced(id)
            && self.document.nodes[id].children.iter().all(|&child| {
                self.hidden_or_out_of_flow(child)
                    || (self.classes[child] == NodeClass::Whitespace
                        && matches!(
                            self.styles[id].white_space,
                            WhiteSpace::Normal | WhiteSpace::NoWrap
                        ))
            });
        if !through {
            *margins = AdjoiningMargins::default();
        }
        margins.join(groups[1])
    }

    fn flow<const EMIT: bool>(
        &mut self,
        id: usize,
        x: f32,
        y: f32,
        width: f32,
        containing_height: Option<f32>,
        depth: usize,
    ) -> f32 {
        let mut tokens = Vec::new();
        let node = &self.document.nodes[id];
        let first_summary = |owner: usize| {
            self.document.nodes[owner]
                .children
                .iter()
                .copied()
                .find(|&child| self.document.nodes[child].tag == "summary")
        };
        let disclosure = match node.tag.as_str() {
            "summary"
                if self.document.nodes[node.parent].tag == "details"
                    && first_summary(node.parent) == Some(id) =>
            {
                Some(node.parent)
            }
            "details" if first_summary(id).is_none() => Some(id),
            _ => None,
        };
        if let Some(owner) = disclosure {
            let s = &self.styles[id];
            let marker = if self.document.nodes[owner].has("open") {
                "▾"
            } else {
                "▸"
            };
            let font = self.fonts.select_family(&s.font_families);
            let mut width = |text: &str| font.width_weight(text, s.font_size, s.font_weight >= 600);
            tokens.push(Token::Word {
                node: id,
                text: marker.into(),
                width: width(marker),
            });
            tokens.push(Token::Space {
                node: id,
                width: width(" "),
            });
            if owner == id {
                tokens.push(Token::Word {
                    node: id,
                    text: "Details".into(),
                    width: width("Details"),
                });
            }
        }
        for child in self.document.nodes[id].children.clone() {
            if is_table(self.styles[id].display)
                && self.styles[child].display == Display::TableCaption
                && !self.hidden_or_out_of_flow(child)
            {
                continue;
            }
            self.tokens(child, &mut tokens, depth + 1);
        }
        self.flow_tokens::<EMIT>(id, x, y, width, containing_height, tokens, depth)
    }
    fn flow_tokens<const EMIT: bool>(
        &mut self,
        id: usize,
        x: f32,
        y: f32,
        width: f32,
        containing_height: Option<f32>,
        tokens: Vec<Token>,
        depth: usize,
    ) -> f32 {
        let finish_line = |layout: &mut Self, top, line: &[Token], used| {
            let (left, right, _) = layout.float_band(x, width, top, layout.line_height(id).max(1.));
            layout.line::<EMIT>(
                id,
                left,
                top,
                (right - left).max(0.),
                containing_height,
                line,
                used,
                depth + 1,
            )
        };
        let mut margins = AdjoiningMargins::default();
        let mut top = y;
        let mut line = Vec::new();
        let mut used = 0.0;
        let mut pending_space = None;
        let mut tokens = tokens.into_iter();
        while let Some(token) = tokens.next() {
            if !matches!(
                token,
                Token::Space { .. } | Token::StaticPos(_) | Token::Block(_)
            ) {
                margins = AdjoiningMargins::default();
            }
            match token {
                Token::Space { node, width } => {
                    if !line.is_empty() {
                        pending_space = Some((node, width));
                    }
                }
                Token::StaticPos(child) => {
                    if EMIT && self.scene.static_positions.len() < MAX_OPS {
                        let is_rtl = self.styles[id].direction == crate::style::TextDirection::Rtl;
                        let was_block = !self.styles[child].layout.original_was_inline_level;
                        let inline_adv = if was_block || line.is_empty() {
                            0.0
                        } else {
                            used + pending_space.map_or(0.0, |(_, w)| w)
                        };
                        let sx = if is_rtl {
                            x + width - inline_adv
                        } else {
                            x + inline_adv
                        };
                        let sy = if was_block && !line.is_empty() {
                            top + self.line_height(id)
                        } else {
                            top
                        };
                        self.scene.static_positions.insert(child, (sx, sy, is_rtl));
                    }
                }
                Token::Float(child) => {
                    let (fw, fh) = self.measure_or_emit_float::<false>(
                        child,
                        0.0,
                        0.0,
                        width,
                        containing_height,
                        depth + 1,
                    );
                    let child_clear = self.styles[child].layout.clear;
                    if !line.is_empty() {
                        let (bl, br, _) = if self.floats.is_empty() {
                            (x, x + width, None)
                        } else {
                            self.float_band(x, width, top, fh.max(self.line_height(id)))
                        };
                        if child_clear != crate::style::ClearSide::None
                            || used + fw > (br - bl) + 0.01
                        {
                            top += self.line::<EMIT>(
                                id,
                                bl,
                                top,
                                (br - bl).max(0.0),
                                containing_height,
                                &line,
                                used,
                                depth + 1,
                            );
                            line.clear();
                            used = 0.0;
                            pending_space = None;
                        }
                    }
                    let mut fy = top.max(self.last_float_top);
                    if child_clear != crate::style::ClearSide::None {
                        let cy_clear = self.clear_y(child_clear);
                        if cy_clear.is_finite() {
                            fy = fy.max(cy_clear);
                        }
                    }
                    let side = self.styles[child].layout.float;
                    let mut cy = fy;
                    let fx = loop {
                        let (bl, br, next_b) = self.float_band(x, width, cy, fh);
                        if fw <= (br - bl) + 0.01 || next_b.is_none() {
                            break match side {
                                crate::style::FloatSide::Right => br - fw,
                                _ => bl,
                            };
                        }
                        let Some(nb) = next_b.filter(|&nb| nb > cy) else {
                            break match side {
                                crate::style::FloatSide::Right => br - fw,
                                _ => bl,
                            };
                        };
                        cy = nb;
                    };
                    fy = cy.min(MAX_EXTENT);
                    if EMIT {
                        self.measure_or_emit_float::<true>(
                            child,
                            fx,
                            fy,
                            width,
                            containing_height,
                            depth + 1,
                        );
                    }
                    self.last_float_top = self.last_float_top.max(fy);
                    if self.floats.len() < MAX_OPS {
                        self.floats.push(PlacedFloat {
                            side,
                            x: fx,
                            y: fy,
                            w: fw,
                            h: fh,
                        });
                    }
                }
                Token::Block(child) => {
                    if !line.is_empty() {
                        top += finish_line(self, top, &line, used);
                        line.clear();
                    }
                    used = 0.0;
                    pending_space = None;
                    let (m, p, groups) = self.block_edges(child, width);
                    let replaced = self.is_replaced(child);
                    let avoids_floats =
                        !replaced && !self.floats.is_empty() && self.establishes_bfc(child);
                    // Compute the adjoining margins before testing whether the
                    // resulting border edge actually needs clearance.
                    if !avoids_floats {
                        top += margins.join(groups[0]);
                    }
                    let child_clear = self.styles[child].layout.clear;
                    if child_clear != crate::style::ClearSide::None && !self.floats.is_empty() {
                        let cy_clear = self.clear_y(child_clear);
                        if cy_clear.is_finite() {
                            if top + m[0] < cy_clear {
                                // Only actual clearance separates an empty
                                // block's margins from the preceding sibling.
                                top = cy_clear - m[0];
                                margins = AdjoiningMargins::default();
                                margins.join(groups[0]);
                            }
                            self.last_float_top = self.last_float_top.max(top + m[0]);
                        }
                    }
                    if avoids_floats {
                        let cs = self.styles[child].clone();
                        let is_tbl = is_table(cs.display);
                        let is_auto_w = cs.width == Length::Auto
                            && cs.layout.width_intrinsic.is_none()
                            && !is_tbl
                            && !(cs.layout.aspect_ratio.is_some()
                                && height_length(cs.height, containing_height).is_some());
                        let mut cy = top;
                        let (_, used_outer_h) = loop {
                            let (bl, br, next_b) = self.float_band(x, width, cy + m[0], 1.0);
                            if next_b.is_none() {
                                break self.block_layout::<EMIT>(
                                    child,
                                    x,
                                    cy,
                                    width,
                                    containing_height,
                                    None,
                                    depth + 1,
                                );
                            }
                            if is_auto_w {
                                let cand_bx = (x + m[3]).max(bl);
                                let cand_w = (br - cand_bx - m[1]).max(p[1] + p[3]);
                                let min_border_w =
                                    (self.intrinsic(child, depth + 1).min - m[1] - m[3])
                                        .max(p[1] + p[3]);
                                if cand_bx + cand_w.max(min_border_w) + m[1].max(0.0) <= br + 0.01 {
                                    break self.block_layout::<EMIT>(
                                        child,
                                        cand_bx - m[3],
                                        cy,
                                        width,
                                        containing_height,
                                        Some(cand_w.max(min_border_w)),
                                        depth + 1,
                                    );
                                }
                            } else {
                                let (outer_w, _) = self.block_layout::<false>(
                                    child,
                                    0.0,
                                    0.0,
                                    width,
                                    containing_height,
                                    None,
                                    depth + 1,
                                );
                                let border_w = (outer_w - m[1] - m[3]).max(0.0);
                                let is_rtl =
                                    self.styles[id].direction == crate::style::TextDirection::Rtl;
                                let cand_bx = if is_rtl {
                                    (br - m[1] - border_w).min(x + width - m[1] - border_w)
                                } else {
                                    (x + m[3]).max(bl)
                                };
                                if cand_bx >= bl - 0.01 && cand_bx + border_w <= br + 0.01 {
                                    break self.block_layout::<EMIT>(
                                        child,
                                        cand_bx - m[3],
                                        cy,
                                        width,
                                        containing_height,
                                        Some(border_w),
                                        depth + 1,
                                    );
                                }
                            }
                            let Some(nb) = next_b.filter(|&nb| nb - m[0] > cy) else {
                                break self.block_layout::<EMIT>(
                                    child,
                                    x,
                                    cy,
                                    width,
                                    containing_height,
                                    None,
                                    depth + 1,
                                );
                            };
                            cy = nb - m[0];
                        };
                        top = cy + used_outer_h;
                        margins = AdjoiningMargins::default();
                    } else {
                        // Follow the last real in-flow line through ordinary blocks.
                        // Empty and positioned siblings must not erase an earlier line.
                        let parent = self.inline_baseline.filter(|(owner, _)| {
                            *owner == id
                                && !is_format(self.styles[child].display)
                                && !is_table(self.styles[child].display)
                                && self.floats.is_empty()
                        });
                        if parent.is_some() {
                            self.inline_baseline = Some((child, None));
                        }
                        let (_, outer) = if replaced {
                            if !self.spend(depth + 1) {
                                break;
                            }
                            self.replaced::<EMIT>(child, x, top, width, containing_height, Some(id))
                        } else {
                            self.block_layout::<EMIT>(
                                child,
                                x,
                                top,
                                width,
                                containing_height,
                                None,
                                depth + 1,
                            )
                        };
                        if let Some((_, earlier)) = parent {
                            let last = self.inline_baseline.and_then(|(_, offset)| offset);
                            self.inline_baseline = Some((id, last.map(|b| top + b).or(earlier)));
                        }
                        top += outer;
                        top += self.end_margins(&mut margins, child, groups, outer);
                    }
                }
                Token::Break(br_id) => {
                    let br_clear = self.styles[br_id].layout.clear;
                    if br_clear == crate::style::ClearSide::None || self.floats.is_empty() {
                        // Inline boxes around a break contribute to the line,
                        // even if they contain no glyphs or horizontal edges.
                        let mut node = self.document.nodes[br_id].parent;
                        let mut tallest = id;
                        while node != id && node != 0 && self.spend(depth) {
                            match self.styles[node].display {
                                Display::Inline => {
                                    if self.line_height(node) > self.line_height(tallest) {
                                        tallest = node;
                                    }
                                }
                                Display::Contents => {}
                                _ => break,
                            }
                            node = self.document.nodes[node].parent;
                        }
                        // A blank line still owns a baseline. Include the
                        // block's strut when there is no other text to measure.
                        let blank = line.iter().all(|t| matches!(t, Token::Gap(_)));
                        if tallest != id || blank {
                            line.push(Token::Strut(tallest));
                        }
                    }
                    if line.is_empty() {
                        if br_clear != crate::style::ClearSide::None && !self.floats.is_empty() {
                            let cy_clear = self.clear_y(br_clear);
                            if cy_clear > top {
                                top = cy_clear;
                                self.last_float_top = self.last_float_top.max(top);
                            } else {
                                top += self.line_height(id);
                            }
                        } else {
                            top += self.line_height(id);
                        }
                    } else {
                        top += finish_line(self, top, &line, used);
                        if br_clear != crate::style::ClearSide::None && !self.floats.is_empty() {
                            let cy_clear = self.clear_y(br_clear);
                            if cy_clear > top {
                                top = cy_clear;
                                self.last_float_top = self.last_float_top.max(top);
                            }
                        }
                    }
                    line.clear();
                    used = 0.0;
                    pending_space = None;
                }
                token => {
                    let tw = match &token {
                        Token::Word { width, .. } => *width,
                        Token::Gap(w) => *w,
                        Token::Box(child) => {
                            self.inline_box_width(*child, width, containing_height, depth + 1)
                        }
                        _ => 0.0,
                    };
                    let sw = pending_space.map_or(0.0, |(_, w)| w);
                    let nowrap = matches!(
                        self.styles[id].white_space,
                        WhiteSpace::NoWrap | WhiteSpace::Pre
                    );
                    // An inline edge or a change of style within a word
                    // does not provide a soft wrap opportunity. Look ahead
                    // once per sequence, including closing padding.
                    let atomic = matches!(token, Token::Box(_));
                    let can_break = line.is_empty()
                        || pending_space.is_some()
                        || atomic
                        || matches!(line.last(), Some(Token::Box(_)));
                    if !nowrap && can_break {
                        let mut advance = tw;
                        if !atomic {
                            for next in tokens.as_slice() {
                                match next {
                                    Token::Word { width, .. } | Token::Gap(width) => {
                                        advance += width
                                    }
                                    Token::StaticPos(_) => {}
                                    _ => break,
                                }
                            }
                        }
                        let lh = self.line_height(id).max(1.);
                        let available = if self.floats.is_empty() {
                            width
                        } else {
                            let (left, right, _) = self.float_band(x, width, top, lh);
                            (right - left).max(0.)
                        };
                        if !line.is_empty() && used + sw + advance > available {
                            top += finish_line(self, top, &line, used);
                            line.clear();
                            used = 0.0;
                            pending_space = None;
                        }
                        if line.is_empty() && !self.floats.is_empty() {
                            while let (left, right, Some(bottom)) =
                                self.float_band(x, width, top, lh)
                            {
                                if advance <= (right - left) + 0.01 || bottom <= top {
                                    break;
                                }
                                top = bottom;
                            }
                        }
                    }
                    if let Some((node, w)) = pending_space.take() {
                        line.push(Token::Space { node, width: w });
                        used += w;
                    }
                    used += tw;
                    line.push(token);
                }
            }
            if top >= MAX_EXTENT {
                break;
            }
        }
        if !line.is_empty() {
            top += finish_line(self, top, &line, used);
        }
        (top - y).max(0.0)
    }
    fn inline_box_width(
        &mut self,
        id: usize,
        width: f32,
        containing_height: Option<f32>,
        depth: usize,
    ) -> f32 {
        if matches!(
            self.styles[id].layout.width_intrinsic,
            Some(crate::style::IntrinsicSize::MinContent | crate::style::IntrinsicSize::MaxContent)
        ) && !self.is_replaced(id)
        {
            let saved_floats = (self.floats.clone(), self.last_float_top);
            let w = self
                .block_layout::<false>(id, 0.0, 0.0, width, containing_height, None, depth + 1)
                .0;
            self.floats = saved_floats.0;
            self.last_float_top = saved_floats.1;
            w
        } else if self.is_structured_button(id) {
            self.inline_button::<false>(id, 0.0, 0.0, width, containing_height, depth)
                .0
        } else if self.is_definite_atomic_inline(id, width, containing_height) {
            self.allocate_atomic_inline::<false>(id, 0.0, 0.0, width, containing_height, depth)
                .0
        } else if self.is_auto_atomic_inline(id) && self.has_horizontal_edges(id, width) {
            let styles = Arc::clone(&self.styles);
            self.block_sizing(id, &styles[id], width, containing_height, None, depth, true)
                .map_or(0.0, |b| b.width + b.margin[1] + b.margin[3])
        } else if matches!(
            self.document.nodes[id].tag.as_str(),
            "img" | "svg" | "canvas"
        ) && self.styles[id].width == Length::Auto
        {
            // A definite percentage height can change an image's auto width.
            // Use that same width for wrapping/alignment and for painting.
            let (w, _) = self.replaced_size(id, width, containing_height);
            let (m, p) = self.edges(id, width);
            w + m[1] + m[3] + p[1] + p[3]
        } else {
            self.intrinsic(id, depth).max.min(width)
        }
    }

    fn is_atomic_inline(&self, id: usize) -> bool {
        matches!(
            self.styles[id].display,
            Display::InlineBlock | Display::InlineFlex | Display::InlineGrid
        ) && !self.is_replaced(id)
            && !self.is_structured_button(id)
    }

    fn is_definite_atomic_inline(
        &self,
        id: usize,
        width: f32,
        containing_height: Option<f32>,
    ) -> bool {
        let s = &self.styles[id];
        self.is_atomic_inline(id)
            && (s.width.resolve(width).is_some()
                || (s.layout.aspect_ratio.is_some()
                    && height_length(s.height, containing_height).is_some()))
    }

    fn is_auto_atomic_inline(&self, id: usize) -> bool {
        self.is_atomic_inline(id)
            && self.styles[id].width == Length::Auto
            && self.styles[id].layout.width_intrinsic.is_none()
    }

    fn has_horizontal_edges(&self, id: usize, width: f32) -> bool {
        let (m, p) = self.edges(id, width);
        m[1] != 0.0 || m[3] != 0.0 || p[1] != 0.0 || p[3] != 0.0
    }

    // Admission, line height and painting share the same border-box
    // allocation. Keep the real containing content width as the percentage
    // basis; an intrinsic outer advance is never a forced border-box width.
    fn allocate_atomic_inline<const EMIT: bool>(
        &mut self,
        id: usize,
        x: f32,
        y: f32,
        width: f32,
        containing_height: Option<f32>,
        depth: usize,
    ) -> (f32, f32) {
        self.block_layout_context::<EMIT>(id, x, y, width, containing_height, None, depth + 1, true)
    }

    // Structured inline buttons shrink-wrap only when width is auto. A definite
    // CSS width is interpreted by the same box-sizing path as block buttons,
    // not treated as an intrinsic content width and padded a second time.
    fn inline_button<const EMIT: bool>(
        &mut self,
        id: usize,
        x: f32,
        y: f32,
        width: f32,
        containing_height: Option<f32>,
        depth: usize,
    ) -> (f32, f32) {
        let forced = if self.styles[id].width.resolve(width).is_some()
            || matches!(
                self.styles[id].layout.width_intrinsic,
                Some(
                    crate::style::IntrinsicSize::MinContent
                        | crate::style::IntrinsicSize::MaxContent
                )
            ) {
            None
        } else {
            let outer = self.intrinsic(id, depth + 1).max.min(width);
            let (margin, _) = self.edges(id, width);
            Some((outer - margin[1] - margin[3]).max(0.0))
        };
        self.block_layout::<EMIT>(id, x, y, width, containing_height, forced, depth + 1)
    }

    // Share allocation and baseline collection. Measurement preserves the
    // existing fallback for replaced, inline table and keyword-size controls.
    fn layout_inline_box<const EMIT: bool>(
        &mut self,
        id: usize,
        x: f32,
        y: f32,
        width: f32,
        containing_height: Option<f32>,
        depth: usize,
        physical: bool,
    ) -> (f32, f32, Option<f32>) {
        let s = &self.styles[id];
        let collect = matches!(s.display, Display::InlineBlock | Display::InlineFlex)
            && s.vertical_align == VerticalAlign::Baseline
            && s.layout.overflow == [crate::style::Overflow::Visible; 2]
            && !self.is_replaced(id)
            && !self.is_structured_button(id);
        let saved = std::mem::replace(&mut self.inline_baseline, collect.then_some((id, None)));
        let font_baseline = std::mem::replace(&mut self.font_baseline, physical && collect);
        let (w, h) = if self.is_replaced(id) {
            self.replaced::<EMIT>(id, x, y, width, containing_height, None)
        } else if matches!(
            s.layout.width_intrinsic,
            Some(IntrinsicSize::MinContent | IntrinsicSize::MaxContent)
        ) {
            self.block_layout::<EMIT>(id, x, y, width, containing_height, None, depth + 1)
        } else if self.is_structured_button(id) {
            self.inline_button::<EMIT>(id, x, y, width, containing_height, depth + 1)
        } else if self.is_definite_atomic_inline(id, width, containing_height) {
            self.allocate_atomic_inline::<EMIT>(id, x, y, width, containing_height, depth + 1)
        } else if self.is_auto_atomic_inline(id) && self.has_horizontal_edges(id, width) {
            self.allocate_atomic_inline::<EMIT>(id, x, y, width, containing_height, depth)
        } else if EMIT || self.is_auto_atomic_inline(id) {
            // Without horizontal edges, keep the chosen width as the basis
            // for vertical percentages (AUTO_INLINE_HEIGHT.md).
            let w = self.intrinsic(id, depth + 1).max.min(width);
            self.block_layout::<EMIT>(id, x, y, w, containing_height, Some(w), depth + 1)
        } else {
            let (_, h) = self.replaced_size(id, width, containing_height);
            let (m, p) = self.edges(id, width);
            (0., h + m[0] + m[2] + p[0] + p[2])
        };
        let baseline = std::mem::replace(&mut self.inline_baseline, saved).and_then(|(_, b)| b);
        self.font_baseline = font_baseline;
        let h = h.max(0.);
        let offset = if self.styles[id].vertical_align == VerticalAlign::Middle {
            // Midpoint of the margin box, half the parent's x-height above its baseline.
            let parent = &self.styles[self.document.nodes[id].parent];
            let face = self.fonts.select_family_ref(&parent.font_families);
            Some((h + face.x_height(parent.font_size, parent.font_weight >= 600)) * 0.5)
        } else {
            baseline
        };
        (w, h, offset)
    }

    #[cfg(test)]
    fn line_metrics(
        &mut self,
        id: usize,
        width: f32,
        containing_height: Option<f32>,
        tokens: &[Token],
        depth: usize,
    ) -> (f32, f32) {
        let m = self.measure_line(id, width, containing_height, tokens, depth);
        (m.height, m.ascent)
    }

    fn use_font_baselines(&mut self, id: usize, tokens: &[Token], depth: usize) -> bool {
        if self.font_baseline {
            return true;
        }
        let height = self.styles[id].line_height;
        let mut words = false;
        let mut flex = false;
        for token in tokens {
            match token {
                Token::Word { node, .. } => {
                    let s = &self.styles[*node];
                    words |= s.display != Display::Inline || !on_line_edge(s);
                }
                Token::Box(n) => {
                    let s = &self.styles[*n];
                    if s.vertical_align == VerticalAlign::Middle {
                        return true;
                    }
                    flex |= flex_item_metrics(s);
                }
                _ => {}
            }
        }
        if !flex || height == Some(0.) || (words && height.is_none()) {
            return false;
        }
        // With surrounding text, keep the existing normal line height.
        // A wrapping item can also need a strut on a line without words.
        tokens.iter().any(|token| {
            let Token::Box(n) = token else {
                return false;
            };
            let s = &self.styles[*n];
            flex_item_metrics(s)
                && self.is_atomic_inline(*n)
                && (words || s.layout.flex_wrap != FlexWrap::NoWrap)
                && formatting::has_baseline_item(self, *n, depth + 1)
        })
    }

    fn measure_line(
        &mut self,
        id: usize,
        width: f32,
        containing_height: Option<f32>,
        tokens: &[Token],
        depth: usize,
    ) -> LineMetrics {
        let physical = self.use_font_baselines(id, tokens, depth);
        let mut text_height = if physical && self.styles[id].font_size > 0. {
            self.line_height(id)
        } else {
            self.styles[id].line_height.unwrap_or(0.)
        };
        let mut ascent = if text_height > 0. {
            self.styles[id].font_size
        } else {
            0.
        };
        let mut text_above = if physical { f32::NEG_INFINITY } else { 0. };
        let mut ink_above = text_above;
        let mut text_below = text_above;
        let mut padded = false;
        let mut add_text = |font_size: f32, h: f32, (leading, ink, shift): (f32, f32, f32)| {
            let top = font_size + leading - if physical { shift } else { 0. };
            padded |= ink < h;
            text_above = text_above.max(top);
            ink_above = ink_above.max(top - shift);
            text_below = text_below.max(h - top);
        };
        if text_height > 0. {
            add_text(
                ascent,
                text_height,
                self.text_fragment(id, text_height, physical),
            );
        }
        let mut height = 0f32;
        let mut edge_height = 0f32;
        let mut bottom = f32::NEG_INFINITY;
        // An overflowing text line may put the baseline outside its margin box.
        let mut above = f32::NEG_INFINITY;
        let mut below = f32::NEG_INFINITY;
        let mut shared = false;
        let mut has_text = false;
        for token in tokens {
            match token {
                Token::Word { node, .. } | Token::Space { node, .. } | Token::Strut(node) => {
                    let h = self.line_height(*node);
                    has_text |= h > 0.;
                    let s = &self.styles[*node];
                    // Only inline text participates directly. An atomic box's
                    // own vertical alignment does not apply to its contents.
                    if s.display == Display::Inline && on_line_edge(s) {
                        edge_height = edge_height.max(h);
                    } else {
                        add_text(s.font_size, h, self.text_fragment(*node, h, physical));
                        text_height = text_height.max(h);
                        ascent = ascent.max(s.font_size);
                    }
                }
                Token::Box(child) => {
                    let (_, h, offset) = self.layout_inline_box::<false>(
                        *child,
                        0.,
                        0.,
                        width,
                        containing_height,
                        depth,
                        physical,
                    );
                    if on_line_edge(&self.styles[*child]) {
                        edge_height = edge_height.max(h);
                        continue;
                    }
                    height = height.max(h);
                    if matches!(
                        self.styles[*child].vertical_align,
                        VerticalAlign::Baseline | VerticalAlign::Middle
                    ) {
                        if let Some(b) = offset {
                            shared = true;
                            above = above.max(b);
                            below = below.max(h - b);
                        } else {
                            bottom = bottom.max(h);
                        }
                    }
                }
                _ => {}
            }
        }
        let mut edge_shift = 0.;
        let padded = (physical && text_above.is_finite()) || (padded && has_text);
        if padded {
            text_height = text_above + text_below;
            if !physical {
                edge_shift = text_above - ink_above;
            }
            shared |= bottom.is_finite();
        }
        if bottom.is_finite() {
            above = above.max(bottom + edge_shift);
            below = below.max(-edge_shift);
        }
        height = height.max(text_height);
        let text_leading = if padded {
            text_above - ascent
        } else {
            line_leading(ascent, text_height)
        };
        let leading = if padded || height == text_height {
            text_leading
        } else {
            line_leading(ascent, height)
        };
        let baseline = if shared {
            if text_height > 0. {
                let b = ascent + text_leading;
                above = above.max(b);
                below = below.max(text_height - b);
            }
            height = height.max(above + below);
            above
        } else {
            ascent + leading
        };
        LineMetrics {
            height: height.max(edge_height),
            ascent,
            baseline,
            leading,
            edge_shift,
            physical,
            shared,
            has_text,
        }
    }
    fn ellipsize_line_tokens(
        &mut self,
        id: usize,
        avail_w: f32,
        containing_height: Option<f32>,
        tokens: &[Token],
        depth: usize,
    ) -> (Vec<Token>, f32) {
        let ellipsis_w = text_advance(self.fonts, &self.styles[id], "\u{2026}");
        if ellipsis_w >= avail_w {
            return (
                vec![Token::Word {
                    node: id,
                    text: "\u{2026}".to_owned(),
                    width: ellipsis_w,
                }],
                ellipsis_w,
            );
        }
        let target_w = (avail_w - ellipsis_w).max(0.0);
        let mut out = Vec::new();
        let mut acc = 0.0f32;
        let mut last_node = id;
        for token in tokens {
            match token {
                Token::Word {
                    node,
                    text,
                    width: tw,
                } => {
                    last_node = *node;
                    if acc + *tw <= target_w + 0.01 {
                        out.push(token.clone());
                        acc += *tw;
                    } else {
                        let ws = &self.styles[*node];
                        let mut best = String::new();
                        let mut best_w = 0.0;
                        let mut cand = String::new();
                        for ch in text.chars() {
                            cand.push(ch);
                            let cw = text_advance(self.fonts, ws, &cand);
                            if acc + cw <= target_w + 0.01 {
                                best.push(ch);
                                best_w = cw;
                            } else {
                                break;
                            }
                        }
                        if !best.is_empty() {
                            out.push(Token::Word {
                                node: *node,
                                text: best,
                                width: best_w,
                            });
                            acc += best_w;
                        }
                        break;
                    }
                }
                Token::Space {
                    node, width: sw, ..
                } => {
                    if acc + *sw <= target_w + 0.01 {
                        last_node = *node;
                        out.push(token.clone());
                        acc += *sw;
                    } else {
                        break;
                    }
                }
                Token::Gap(gw) => {
                    if acc + *gw <= target_w + 0.01 {
                        out.push(token.clone());
                        acc += *gw;
                    } else {
                        break;
                    }
                }
                Token::Box(child) => {
                    let bw = self.inline_box_width(*child, avail_w, containing_height, depth + 1);
                    if acc + bw <= target_w + 0.01 {
                        last_node = *child;
                        out.push(token.clone());
                        acc += bw;
                    } else {
                        break;
                    }
                }
                _ => {}
            }
        }
        // Trim trailing collapsible space right before the ellipsis.
        while matches!(out.last(), Some(Token::Space { .. })) {
            if let Some(Token::Space { width: sw, .. }) = out.pop() {
                acc = (acc - sw).max(0.0);
            }
        }
        if let Some(Token::Word {
            node: wn,
            text: wt,
            width: ww,
        }) = out.last_mut()
            && self.document.nodes[*wn].parent == id
        {
            acc = (acc - *ww).max(0.0);
            wt.push('\u{2026}');
            *ww = text_advance(self.fonts, &self.styles[*wn], wt);
            acc += *ww;
        } else {
            out.push(Token::Word {
                node: last_node,
                text: "\u{2026}".to_owned(),
                width: ellipsis_w,
            });
            acc += ellipsis_w;
        }
        (out, acc)
    }

    fn line<const EMIT: bool>(
        &mut self,
        id: usize,
        x: f32,
        y: f32,
        width: f32,
        containing_height: Option<f32>,
        tokens: &[Token],
        used: f32,
        depth: usize,
    ) -> f32 {
        let LineMetrics {
            height,
            ascent,
            baseline,
            leading,
            edge_shift,
            physical,
            shared,
            has_text,
        } = self.measure_line(id, width, containing_height, tokens, depth);
        if let Some((owner, last)) = &mut self.inline_baseline
            && *owner == id
        {
            *last = (has_text || shared).then_some(y + baseline);
        }
        let ellipsized_storage: Vec<Token>;
        let (tokens, used) = if EMIT
            && self.styles[id].text_overflow_ellipsis
            && !matches!(
                self.styles[id].layout.overflow[0],
                crate::style::Overflow::Visible
            )
            && used > width + 0.05
            && width > 0.0
        {
            let (t, u) = self.ellipsize_line_tokens(id, width, containing_height, tokens, depth);
            ellipsized_storage = t;
            (ellipsized_storage.as_slice(), u)
        } else {
            (tokens, used)
        };
        let is_rtl = self.styles[id].direction == crate::style::TextDirection::Rtl;
        let mut left = x + match (self.styles[id].text_align, is_rtl) {
            (TextAlign::Center, _) => (width - used).max(0.0) / 2.0,
            (TextAlign::Right, _) | (TextAlign::End, false) | (TextAlign::Start, true) => {
                (width - used).max(0.0)
            }
            _ => 0.0,
        };
        let rtl_order = is_rtl.then(|| rtl_visual_indices(tokens));
        for step in 0..tokens.len() {
            let token_idx = rtl_order.as_ref().map_or(step, |order| order[step]);
            let token = &tokens[token_idx];
            match token {
                Token::Word {
                    node,
                    text,
                    width: tw,
                } => {
                    if EMIT {
                        let s = &self.styles[*node];
                        let h = self.line_height(*node);
                        let (own_leading, fragment_height, shift) =
                            self.text_fragment(*node, h, physical);
                        let ty = if s.display == Display::Inline && on_line_edge(s) {
                            let dy = if s.vertical_align == VerticalAlign::Top {
                                0.
                            } else {
                                height - h
                            };
                            y + dy + own_leading
                        } else if physical {
                            y + baseline - s.font_size + shift
                        } else if shared {
                            y + baseline - s.font_size
                        } else {
                            y + (ascent - s.font_size).max(0.0) + leading
                        };
                        let r = Rect {
                            x: left,
                            y: if physical { ty.round() } else { ty },
                            w: *tw,
                            h: fragment_height,
                        };
                        if s.visible {
                            self.scene.paint(*node, Paint::Text(r, *node, text.clone()));
                            self.hit(*node, r);
                        }
                        self.scene.box_for(*node, r);
                    }
                    left += tw;
                }
                Token::Space { width, .. } | Token::Gap(width) => left += width,
                Token::Box(child) => {
                    let start = if EMIT {
                        self.scene.mark()
                    } else {
                        (0, 0, 0, 0)
                    };
                    let (w, h, offset) = self.layout_inline_box::<EMIT>(
                        *child,
                        left,
                        y,
                        width,
                        containing_height,
                        depth,
                        physical,
                    );
                    if EMIT {
                        let shift = match self.styles[*child].vertical_align {
                            VerticalAlign::Top => 0.,
                            VerticalAlign::Baseline | VerticalAlign::Middle if shared => {
                                baseline - offset.unwrap_or(h + edge_shift)
                            }
                            _ => height - h,
                        };
                        if shift > 0. {
                            // Middle alignment often produces a half pixel.
                            // Move boxes, hits, clips and paint by the same amount.
                            self.scene.shift(
                                start,
                                0.,
                                if physical { shift.round() } else { shift },
                            );
                        }
                    }
                    left += w;
                }
                _ => {}
            }
        }
        height
    }
    // CSS 2 §10.3.4. Size against the full containing block first. Only
    // the placement of the border box depends on the space beside floats.
    fn position_replaced_block(
        &mut self,
        id: usize,
        parent: usize,
        x: f32,
        basis: f32,
        margin: [f32; 4],
        rect: &mut Rect,
    ) -> bool {
        let rtl = self.styles[parent].direction == crate::style::TextDirection::Rtl;
        let specified = self.styles[id].margin;
        loop {
            // Retrying at successive float bottoms can require many scans.
            let Some(remaining) = self.budget.checked_sub(self.floats.len()) else {
                self.budget = 0;
                self.exhausted = true;
                return false;
            };
            self.budget = remaining;
            let (left, right, next) = self.float_band(x, basis, rect.y, rect.h);
            let mut start = x + margin[3];
            let mut end = x + basis - margin[1];
            if left > x {
                start = start.max(left);
            }
            if right < x + basis {
                end = end.min(right);
            }
            let free = end - start - rect.w;
            rect.x = start
                + match (specified[3], specified[1]) {
                    (Length::Auto, Length::Auto) if free >= 0. => free / 2.,
                    (Length::Auto, _) if free >= 0. => free,
                    (_, Length::Auto) if free >= 0. => 0.,
                    _ if rtl => free,
                    _ => 0.,
                };
            let Some(bottom) = next.filter(|&b| b > rect.y) else {
                break;
            };
            if rect.w <= right - left + 0.01
                && (left <= x || rect.x >= left - 0.01)
                && (right >= x + basis || rect.x + rect.w <= right + 0.01)
            {
                break;
            }
            rect.y = bottom;
        }
        true
    }

    fn replaced<const EMIT: bool>(
        &mut self,
        id: usize,
        x: f32,
        y: f32,
        basis: f32,
        containing_height: Option<f32>,
        block_parent: Option<usize>,
    ) -> (f32, f32) {
        let (w, h) = self.replaced_size(id, basis, containing_height);
        let (m, p) = self.edges(id, basis);
        let l = &self.styles[id].layout;
        let (dx, dy) = if l.position == crate::style::Position::Relative {
            (
                l.inset[3]
                    .resolve(basis)
                    .or_else(|| l.inset[1].resolve(basis).map(|n| -n))
                    .unwrap_or(0.0),
                height_length_signed(l.inset[0], containing_height)
                    .or_else(|| height_length_signed(l.inset[2], containing_height).map(|n| -n))
                    .unwrap_or(0.0),
            )
        } else {
            (0.0, 0.0)
        };
        let mut r = Rect {
            x: x + m[3],
            y: y + m[0],
            w: w + p[1] + p[3],
            h: h + p[0] + p[2],
        };
        let mut advance = (r.w + m[1] + m[3], r.h + m[0] + m[2]);
        if let Some(parent) = block_parent {
            let before = r.y;
            if !self.position_replaced_block(id, parent, x, basis, m, &mut r) {
                return (0., 0.);
            }
            advance.1 += r.y - before;
        }
        if !EMIT {
            return advance;
        }
        r.x += dx;
        r.y += dy;
        let self_start_mark = self.scene.mark();
        let content = Rect {
            x: r.x + p[3],
            y: r.y + p[0],
            w,
            h,
        };
        self.paint_replaced_allocated(id, r, content);
        self.finish_box(id, r, self_start_mark);
        advance
    }

    /// Paint an already measured border/content pair. Formatting algorithms own
    /// sizing; this must not resolve CSS dimensions or add margins a second time.
    fn paint_replaced_allocated(&mut self, id: usize, r: Rect, content: Rect) {
        self.scene.border_for(id, r);
        let (r, content) = (self.visual_rect(id, r), self.visual_rect(id, content));
        let insets = r.insets_to(content);
        self.decorate(id, r, insets);
        if self.document.nodes[id].tag == "svg" {
            self.prepare_inline_svg(id);
        }
        let node = &self.document.nodes[id];
        if !self.styles[id].visible && node.tag != "svg" {
            self.scene.box_for(id, r);
            return;
        }
        if node.tag == "svg" {
            self.scene.paint(
                id,
                Paint::Image(
                    content,
                    ImageSource::InlineSvg(id),
                    self.styles[id]
                        .visible
                        .then(|| (id, node.attr("aria-label").unwrap_or("").to_owned())),
                ),
            );
            self.hit(id, r);
        } else if node.tag == "canvas" {
            let canvas_url = node
                .attr("data-mg-canvas")
                .and_then(|raw| resolve_layout_image_url(&self.document.base_url, raw))
                .or_else(|| self.image_url(id));
            if let Some(url) = canvas_url
                && (self.document.resources.contains_key(&url)
                    || (url.len() >= 5 && url.as_bytes()[..5].eq_ignore_ascii_case(b"data:")))
                && content.w > 0.0
                && content.h > 0.0
            {
                self.scene
                    .paint(id, Paint::Image(content, ImageSource::Resource(url), None));
            }
            self.hit(id, r);
        } else if node.tag == "img" {
            let start = self.scene.mark();
            if let Some(url) = self.image_url(id)
                && (self.document.resources.contains_key(&url)
                    || (url.len() >= 5 && url.as_bytes()[..5].eq_ignore_ascii_case(b"data:")))
            {
                self.scene.paint(
                    id,
                    Paint::Image(
                        content,
                        ImageSource::Resource(url),
                        Some((id, node.attr("alt").unwrap_or("").to_owned())),
                    ),
                );
            } else if content.w > 0.0 && content.h > 0.0 {
                self.scene.paint(
                    id,
                    Paint::Rect(
                        content,
                        Color {
                            rgb: 0xdddddd,
                            alpha: 1.0,
                        },
                    ),
                );
                if let Some(alt) = node.attr("alt").filter(|s| !s.is_empty()) {
                    self.scene
                        .paint(id, Paint::Text(content, id, alt.to_owned()));
                }
            }
            // Replaced content follows the curved content edge, even with
            // visible overflow. Leave the border and background outside it.
            if has_nonzero_border_radius(&self.styles[id]) {
                let outer = resolve_rounded_rect(&self.styles[id], r);
                self.scene.clip_rounded(start, outer.inset(insets));
            }
            self.hit(id, r);
        } else {
            let item = self
                .document
                .item_nodes
                .iter()
                .position(|&n| n == id)
                .and_then(|i| self.document.items.get(i));
            let (visual, hit_action) = match item {
                Some(Item::Input { value, kind, .. }) => {
                    let value = self
                        .controls
                        .values
                        .and_then(|values| values.get(&id))
                        .unwrap_or(value);
                    let shown = if kind == "password" {
                        "•".repeat(value.chars().count())
                    } else {
                        value.clone()
                    };
                    (
                        ControlVisual::Text {
                            text: shown,
                            multiline: node.tag == "textarea",
                        },
                        Some(Action::Input(id)),
                    )
                }
                Some(Item::Submit { label, .. }) => (
                    ControlVisual::Button {
                        label: label.clone(),
                    },
                    Some(Action::Submit(id)),
                ),
                Some(Item::Button { kind, label, .. }) => (
                    ControlVisual::Button {
                        label: label.clone(),
                    },
                    Some(match kind {
                        crate::document::ButtonKind::Submit => Action::Submit(id),
                        crate::document::ButtonKind::Reset => Action::Reset(id),
                        crate::document::ButtonKind::Button => Action::Click(id),
                    }),
                ),
                Some(Item::Toggle { checked, radio, .. }) => {
                    let is_on = self
                        .controls
                        .checked
                        .and_then(|m| m.get(&id).copied())
                        .unwrap_or(*checked);
                    (
                        if *radio {
                            ControlVisual::Radio { checked: is_on }
                        } else {
                            ControlVisual::Checkbox { checked: is_on }
                        },
                        Some(Action::Toggle(id)),
                    )
                }
                Some(Item::Select {
                    options, selected, ..
                }) => {
                    let label = if let Some(val) =
                        self.controls.values.and_then(|values| values.get(&id))
                    {
                        options
                            .iter()
                            .find(|o| !o.disabled && o.value == *val)
                            .or_else(|| options.iter().find(|o| o.value == *val))
                            .map(|o| o.label.clone())
                            .unwrap_or_default()
                    } else {
                        selected
                            .and_then(|idx| options.get(idx))
                            .map(|o| o.label.clone())
                            .unwrap_or_default()
                    };
                    (ControlVisual::Select { label }, Some(Action::Select(id)))
                }
                _ => {
                    let visual = if node.tag == "input"
                        && node
                            .attr("type")
                            .is_some_and(|t| t.eq_ignore_ascii_case("checkbox"))
                    {
                        ControlVisual::Checkbox {
                            checked: node.has("checked"),
                        }
                    } else if node.tag == "input"
                        && node
                            .attr("type")
                            .is_some_and(|t| t.eq_ignore_ascii_case("radio"))
                    {
                        ControlVisual::Radio {
                            checked: node.has("checked"),
                        }
                    } else if node.tag == "select" {
                        ControlVisual::Select {
                            label: String::new(),
                        }
                    } else if node.tag == "button"
                        || (node.tag == "input"
                            && node.attr("type").is_some_and(|t| {
                                t.eq_ignore_ascii_case("submit")
                                    || t.eq_ignore_ascii_case("button")
                                    || t.eq_ignore_ascii_case("reset")
                            }))
                    {
                        let label = if node.tag == "button" {
                            collapse(&collect_node_text(self.document, id))
                                .trim()
                                .to_owned()
                        } else {
                            node.attr("value").unwrap_or("Submit").to_owned()
                        };
                        ControlVisual::Button { label }
                    } else if node.tag == "textarea" {
                        ControlVisual::Text {
                            text: collect_node_text(self.document, id),
                            multiline: true,
                        }
                    } else {
                        ControlVisual::Text {
                            text: node.attr("value").unwrap_or("").to_owned(),
                            multiline: false,
                        }
                    };
                    (visual, None)
                }
            };
            self.scene.paint(id, Paint::Control(r, id, visual));
            if self.styles[id].pointer_events
                && let Some(action) = hit_action
            {
                self.scene.hit(id, r, action);
            }
        }
        self.scene.box_for(id, r);
    }

    /// Emit once from the final border rectangle, retaining fractional origins
    /// until Scene records paint/inspection/hit geometry. The allocation already
    /// includes resolved min/max sizes, box sizing, margins and alignment.
    fn paint_allocated(
        &mut self,
        id: usize,
        wrapper: Rect,
        padding: [f32; 4],
        constraint: impl Into<ContentHeight>,
        depth: usize,
    ) {
        let constraint = constraint.into();
        let mut definite_content_height = constraint.definite;
        if !self.spend(depth) {
            return;
        }
        let self_start_mark = self.scene.mark();
        // The allocation covers the table wrapper. Only the grid receives
        // the table border and background. Captions use its outer width.
        let mut r = wrapper;
        let captions = is_table(self.styles[id].display)
            && !self.is_replaced(id)
            && !self.table(id).captions.is_empty();
        if captions {
            let top = self.layout_captions::<true>(id, wrapper, false, depth + 1);
            let bottom = self.layout_captions::<false>(id, wrapper, true, depth + 1);
            r.y += top;
            r.h = (r.h - top - bottom).max(0.);
            definite_content_height = definite_content_height.map(|h| (h - top - bottom).max(0.));
        }
        let content = Rect {
            x: r.x + padding[3],
            y: r.y + padding[0],
            w: (r.w - padding[1] - padding[3]).max(0.0),
            h: (r.h - padding[0] - padding[2]).max(0.0),
        };
        if self.is_replaced(id) {
            self.paint_replaced_allocated(id, r, content);
            self.finish_box(id, r, self_start_mark);
            return;
        }
        self.scene.border_for(id, wrapper);
        let visual = self.visual_rect(id, r);
        self.decorate(id, visual, padding);
        let children_start = self.scene.mark();
        let saved_floats = (
            std::mem::take(&mut self.floats),
            std::mem::replace(&mut self.last_float_top, content.y),
        );
        match self.styles[id].display {
            display if is_format(display) => {
                formatting::run::<true>(
                    self,
                    id,
                    content.x,
                    content.y,
                    taffy::AvailableSpace::Definite(content.w),
                    constraint.allocated(&self.styles[id], content.h),
                    depth + 1,
                );
            }
            Display::Table | Display::InlineTable => {
                self.table_grid::<true>(
                    id,
                    content.x,
                    content.y,
                    content.w,
                    definite_content_height,
                    if captions { content.h } else { 0.0 },
                    depth + 1,
                );
            }
            _ if anonymous_table::contains(self, id) => {
                anonymous_table::run::<true>(
                    self,
                    id,
                    content.x,
                    content.y,
                    content.w,
                    definite_content_height,
                    depth + 1,
                );
            }
            _ => {
                self.flow::<true>(
                    id,
                    content.x,
                    content.y,
                    content.w,
                    definite_content_height,
                    depth + 1,
                );
            }
        }
        self.floats = saved_floats.0;
        self.last_float_top = saved_floats.1;
        formatting::record_abspos_children(self, id, content);
        if let Some(clip) = self.clip_for(id, visual) {
            self.scene.clip(children_start, clip);
        }
        if let Some(rr) = self.rounded_clip_for(id, visual) {
            self.scene.clip_rounded(children_start, rr);
        }
        if captions {
            self.layout_captions::<true>(
                id,
                Rect {
                    y: r.y + r.h,
                    ..wrapper
                },
                true,
                depth + 1,
            );
        }
        let outer = self.visual_rect(id, wrapper);
        self.scene.box_for(id, outer);
        self.hit(id, outer);
        self.finish_box(id, wrapper, self_start_mark);
    }

    // Shifted and transformed descendants must reapply the same visual
    // clips as in-flow children, without rounding containing blocks.
    fn visual_borders(&self) -> Vec<Option<Rect>> {
        let mut borders = vec![None; self.document.nodes.len()];
        for &(node, r) in &self.scene.borders {
            if let Some(slot) = borders.get_mut(node) {
                *slot = Some(self.visual_rect(node, r));
            }
        }
        borders
    }

    fn collect_clips(
        &self,
        owner: usize,
        borders: &[Option<Rect>],
        viewport_fixed: impl Fn(usize) -> bool,
    ) -> (Option<Rect>, Vec<crate::paint::RoundedRect>) {
        let mut clip: Option<Rect> = None;
        let mut rounded = Vec::new();
        let mut intersect = |r: Rect| {
            let r = r.paint_edges();
            clip = Some(clip.map_or(r, |prev| prev.intersect(r)));
        };
        let mut node = owner;
        loop {
            if let Some(r) = borders.get(node).copied().flatten() {
                if node != owner {
                    if let Some(c) = self.clip_for(node, r) {
                        intersect(c);
                    }
                    rounded.extend(self.rounded_clip_for(node, r));
                }
                let (own, mask) = self.self_clip_for(node, r);
                if let Some(c) = own {
                    intersect(c);
                }
                rounded.extend(mask);
            }
            if node == 0 || viewport_fixed(node) {
                break;
            }
            node = self.document.nodes[node].parent;
            if node == 0 {
                break;
            }
        }
        (clip, rounded)
    }

    fn update_paint_clip(
        &mut self,
        p: usize,
        borders: &[Option<Rect>],
        mut clip: Option<Rect>,
        mut rounded: Vec<crate::paint::RoundedRect>,
    ) {
        let owner = self.scene.paint_nodes[p];
        // Sticky positioning and transforms rebuild clips. Use the actual
        // mapped content box for both the image and its missing-source fallback.
        if self.document.nodes[owner].tag == "img"
            && has_nonzero_border_radius(&self.styles[owner])
            && let Some(border) = borders[owner]
            && let Paint::Image(content, _, Some(_))
            | Paint::Rect(content, _)
            | Paint::Text(content, ..) = self.scene.paints[p]
        {
            let scale = self.scaled_border(owner).0;
            let outer = resolve_rounded_rect_scaled(&self.styles[owner], border, scale);
            rounded.push(outer.inset(border.insets_to(content)));
        }
        if matches!(
            self.scene.paints[p],
            Paint::Image(_, ImageSource::Resource(_), None)
        ) && let Some(own_r) = borders.get(owner).copied().flatten()
        {
            let bg_c = own_r.paint_edges();
            clip = Some(clip.map_or(bg_c, |prev| prev.intersect(bg_c)));
            if has_nonzero_border_radius(&self.styles[owner]) {
                let own_parent_w = if owner == 0 {
                    own_r.w
                } else {
                    borders
                        .get(self.document.nodes[owner].parent)
                        .copied()
                        .flatten()
                        .map_or(self.viewport.width as f32, |r| r.w)
                };
                let (_, own_pad) = self.edges(owner, own_parent_w);
                let ((osx, osy), scaled_bw) = self.scaled_border(owner);
                let scaled_pad = [
                    own_pad[0] * osy,
                    own_pad[1] * osx,
                    own_pad[2] * osy,
                    own_pad[3] * osx,
                ];
                let outer = resolve_rounded_rect_scaled(&self.styles[owner], own_r, (osx, osy));
                if let Some(bg_rr) = rounded_background_box(
                    outer,
                    scaled_bw,
                    scaled_pad,
                    self.styles[owner].background_clip,
                ) {
                    rounded.insert(0, bg_rr);
                }
            }
        }
        self.scene.clips[p] = clip;
        self.scene.rounded_clips[p] = rounded;
    }

    fn apply_sticky_offsets(&mut self, doc_scroll_height: f32) {
        use crate::style::Overflow;
        if self.scene.sticky_ranges.is_empty() || self.exhausted {
            return;
        }
        let mut ranges = std::mem::take(&mut self.scene.sticky_ranges);
        // Process outer sticky containers before nested sticky descendants.
        for idx in (0..ranges.len()).rev() {
            let (id, start, end, rect) = ranges[idx];
            if id == 0 {
                continue;
            }
            let mut border_boxes = vec![None; self.document.nodes.len()];
            for &(node, br) in &self.scene.borders {
                if let Some(slot) = border_boxes.get_mut(node) {
                    *slot = Some(br);
                }
            }
            // Nearest block/flex/grid/table-cell containing block.
            let mut cb = self.document.nodes[id].parent;
            while cb != 0
                && matches!(
                    self.styles[cb].display,
                    Display::Inline
                        | Display::Contents
                        | Display::TableRow
                        | Display::TableRowGroup
                        | Display::TableHeaderGroup
                        | Display::TableFooterGroup
                )
            {
                cb = self.document.nodes[cb].parent;
            }
            let root_canvas_h = doc_scroll_height.max(self.viewport.height as f32);
            let mut cb_border = border_boxes.get(cb).copied().flatten().unwrap_or(Rect {
                x: 0.0,
                y: 0.0,
                w: self.viewport.width as f32,
                h: root_canvas_h,
            });
            if cb == 0 {
                cb_border.h = cb_border.h.max(root_canvas_h);
            }
            let cb_parent_w = if cb == 0 {
                cb_border.w
            } else {
                let p = self.document.nodes[cb].parent;
                border_boxes
                    .get(p)
                    .copied()
                    .flatten()
                    .map_or(self.viewport.width as f32, |r| r.w)
            };
            let (_, cb_pad) = self.edges(cb, cb_parent_w);
            let cb_content = Rect {
                x: cb_border.x + cb_pad[3],
                y: cb_border.y + cb_pad[0],
                w: (cb_border.w - cb_pad[1] - cb_pad[3]).max(0.0),
                h: (cb_border.h - cb_pad[0] - cb_pad[2]).max(0.0),
            };
            // Nearest scroll container ancestor (or viewport).
            let mut scroll_anc = self.document.nodes[id].parent;
            let mut scrollport = None;
            while scroll_anc != 0 {
                if Some(scroll_anc) != self.viewport_overflow
                    && self.styles[scroll_anc].layout.overflow != [Overflow::Visible; 2]
                    && !matches!(
                        self.styles[scroll_anc].display,
                        Display::Inline | Display::Contents
                    )
                {
                    if let Some(sb) = border_boxes.get(scroll_anc).copied().flatten() {
                        let b = self.styles[scroll_anc].border_width;
                        scrollport = Some(Rect {
                            x: sb.x + b[3],
                            y: sb.y + b[0],
                            w: (sb.w - b[1] - b[3]).max(0.0),
                            h: (sb.h - b[0] - b[2]).max(0.0),
                        });
                    }
                    break;
                }
                scroll_anc = self.document.nodes[scroll_anc].parent;
            }
            let scrollport = scrollport.unwrap_or(Rect {
                x: 0.0,
                y: self.viewport.scroll as f32,
                w: self.viewport.width as f32,
                h: self.viewport.height as f32,
            });
            let inset = self.styles[id].layout.inset;
            let top_in = height_length_signed(inset[0], Some(scrollport.h));
            let right_in = inset[1].resolve(scrollport.w);
            let bottom_in = height_length_signed(inset[2], Some(scrollport.h));
            let left_in = inset[3].resolve(scrollport.w);
            if top_in.is_none() && right_in.is_none() && bottom_in.is_none() && left_in.is_none() {
                continue;
            }
            let (m, _) = self.edges(id, cb_content.w);
            let min_x = cb_content.x + m[3];
            let max_x = (cb_content.x + cb_content.w - m[1] - rect.w).max(min_x);
            let min_y = cb_content.y + m[0];
            let max_y = (cb_content.y + cb_content.h - m[2] - rect.h).max(min_y);
            let mut new_x = rect.x;
            let mut new_y = rect.y;
            let cb_rtl = self.styles[cb].direction == crate::style::TextDirection::Rtl;
            if cb_rtl {
                if let Some(left) = left_in {
                    new_x = new_x.max((scrollport.x + left).min(max_x));
                }
                if let Some(right) = right_in {
                    new_x = new_x.min((scrollport.x + scrollport.w - right - rect.w).max(min_x));
                }
            } else {
                if let Some(right) = right_in {
                    new_x = new_x.min((scrollport.x + scrollport.w - right - rect.w).max(min_x));
                }
                if let Some(left) = left_in {
                    new_x = new_x.max((scrollport.x + left).min(max_x));
                }
            }
            if let Some(bottom) = bottom_in {
                new_y = new_y.min((scrollport.y + scrollport.h - bottom - rect.h).max(min_y));
            }
            if let Some(top) = top_in {
                new_y = new_y.max((scrollport.y + top).min(max_y));
            }
            let dx = new_x - rect.x;
            let dy = new_y - rect.y;
            if dx == 0.0 && dy == 0.0 {
                continue;
            }
            for op in &mut self.scene.paints[start.0..end.0] {
                op.shift_by(dx, dy);
            }
            for b in &mut self.scene.boxes[start.1..end.1] {
                b.x += dx.round() as i32;
                b.y += dy.round() as i32;
            }
            for (r, _) in &mut self.scene.hits[start.2..end.2] {
                r.x += dx;
                r.y += dy;
            }
            for &(node, _) in &self.scene.borders[start.3..end.3] {
                let _ = node;
            }
            for (_, r) in &mut self.scene.borders[start.3..end.3] {
                r.x += dx;
                r.y += dy;
            }
            // Update nested sticky entries and out-of-flow static/abspos anchors inside `id`.
            for inner in &mut ranges[..idx] {
                if inner.1.0 >= start.0 && inner.2.0 <= end.0 {
                    inner.3.x += dx;
                    inner.3.y += dy;
                }
            }
            let is_descendant = |mut node: usize| {
                while node != 0 {
                    if node == id {
                        return true;
                    }
                    node = self.document.nodes[node].parent;
                }
                false
            };
            for (&child, pos) in &mut self.scene.static_positions {
                if child != id && is_descendant(child) {
                    pos.0 += dx;
                    pos.1 += dy;
                }
            }
            for (&child, align) in &mut self.scene.abspos_alignments {
                if child != id && is_descendant(child) {
                    align.rect.x += dx;
                    align.rect.y += dy;
                }
            }
            // Recompute clips on shifted paints so ancestor overflow clips stay stationary
            // while sticky/descendant clips move with the sticky subtree.
            let borders = self.visual_borders();
            for p in start.0..end.0 {
                let owner = self.scene.paint_nodes[p];
                let (clip, rounded) = self.collect_clips(owner, &borders, |_| false);
                self.update_paint_clip(p, &borders, clip, rounded);
            }
        }
    }

    fn apply_transforms(&mut self) {
        if self.exhausted || self.scene.node_scales.is_empty() {
            return;
        }
        let n = self.document.nodes.len();

        let mut postorder = Vec::new();
        let mut stack = vec![(0usize, false)];
        while let Some((u, children_done)) = stack.pop() {
            if children_done {
                if u != 0
                    && self.document.nodes[u].tag != "#text"
                    && self.styles[u].transform.is_some()
                    && !matches!(
                        self.styles[u].display,
                        Display::None
                            | Display::Contents
                            | Display::TableColumn
                            | Display::TableColumnGroup
                    )
                    && (self.styles[u].display != Display::Inline || self.is_replaced(u))
                {
                    postorder.push(u);
                }
            } else {
                stack.push((u, true));
                for &child in self.document.nodes[u].children.iter().rev() {
                    if child < n && self.styles[child].display != Display::None {
                        stack.push((child, false));
                    }
                }
            }
        }
        if postorder.is_empty() {
            return;
        }

        let mut border_counts = vec![0u32; n];
        for &(node, _) in &self.scene.borders {
            if let Some(c) = border_counts.get_mut(node) {
                *c += 1;
            }
        }
        let mut box_counts = vec![0u32; n];
        for b in &self.scene.boxes {
            if let Some(c) = box_counts.get_mut(b.node) {
                *c += 1;
            }
        }

        let mut any_transformed = vec![false; n];
        let mut in_subtree = vec![false; n];
        let mut sub_nodes = Vec::new();

        for id in postorder {
            let ref_box = self
                .scene
                .borders
                .iter()
                .rev()
                .find(|&&(node, _)| node == id)
                .map(|&(_, br)| br)
                .or_else(|| {
                    self.scene
                        .boxes
                        .iter()
                        .rev()
                        .find(|b| b.node == id)
                        .map(|b| Rect {
                            x: b.x as f32,
                            y: b.y as f32,
                            w: b.width as f32,
                            h: b.height as f32,
                        })
                });
            let Some(ref_box) = ref_box else {
                continue;
            };
            let Some(ref tf) = self.styles[id].transform else {
                continue;
            };
            let ox = ref_box.x + tf.origin[0].resolve(ref_box.w).unwrap_or(ref_box.w * 0.5);
            let oy = ref_box.y + tf.origin[1].resolve(ref_box.h).unwrap_or(ref_box.h * 0.5);
            let mut sx = 1.0f32;
            let mut sy = 1.0f32;
            let mut tx = 0.0f32;
            let mut ty = 0.0f32;
            for op in &tf.ops {
                match *op {
                    crate::style::TransformOp2D::Translate(lx, ly) => {
                        let dx = lx.resolve(ref_box.w).unwrap_or(0.0);
                        let dy = ly.resolve(ref_box.h).unwrap_or(0.0);
                        tx += sx * dx;
                        ty += sy * dy;
                    }
                    crate::style::TransformOp2D::Scale(kx, ky) => {
                        sx *= kx;
                        sy *= ky;
                    }
                    crate::style::TransformOp2D::Matrix { a, d, e, f } => {
                        tx += sx * e;
                        ty += sy * f;
                        sx *= a;
                        sy *= d;
                    }
                }
            }
            let ax = sx.abs();
            let ay = sy.abs();
            let map_rect = |r: Rect| -> Rect {
                let x0 = ox + sx * (r.x - ox) + tx;
                let x1 = ox + sx * (r.x + r.w - ox) + tx;
                let y0 = oy + sy * (r.y - oy) + ty;
                let y1 = oy + sy * (r.y + r.h - oy) + ty;
                let rx = x0.min(x1);
                let ry = y0.min(y1);
                Rect {
                    x: rx.clamp(-MAX_EXTENT, MAX_EXTENT),
                    y: ry.clamp(-MAX_EXTENT, MAX_EXTENT),
                    w: (x1 - x0).abs().min(MAX_EXTENT * 2.0),
                    h: (y1 - y0).abs().min(MAX_EXTENT * 2.0),
                }
            };
            let map_edges = |e: [f32; 4]| -> [f32; 4] {
                let (top, bottom) = if sy < 0.0 {
                    (e[2] * ay, e[0] * ay)
                } else {
                    (e[0] * ay, e[2] * ay)
                };
                let (right, left) = if sx < 0.0 {
                    (e[3] * ax, e[1] * ax)
                } else {
                    (e[1] * ax, e[3] * ax)
                };
                [top, right, bottom, left]
            };

            sub_nodes.clear();
            let mut walk = vec![id];
            while let Some(v) = walk.pop() {
                if v < n && !in_subtree[v] {
                    in_subtree[v] = true;
                    any_transformed[v] = true;
                    self.scene.node_scales[v].0 *= ax;
                    self.scene.node_scales[v].1 *= ay;
                    sub_nodes.push(v);
                    for &c in &self.document.nodes[v].children {
                        walk.push(c);
                    }
                }
            }

            for (p, op) in self.scene.paints.iter_mut().enumerate() {
                let owner = self.scene.paint_nodes[p];
                if !in_subtree.get(owner).copied().unwrap_or(false) {
                    continue;
                }
                match op {
                    Paint::Background(rect, _, padding)
                    | Paint::RoundedDecoration(rect, _, padding) => {
                        *rect = map_rect(*rect);
                        *padding = map_edges(*padding);
                    }
                    Paint::BoxShadow {
                        bounds,
                        border_rect,
                        padding,
                        ..
                    } => {
                        *bounds = map_rect(*bounds);
                        *border_rect = map_rect(*border_rect);
                        *padding = map_edges(*padding);
                    }
                    _ => {
                        let r = op.rect_mut();
                        *r = map_rect(*r);
                    }
                }
            }
            for (node, br) in &mut self.scene.borders {
                if in_subtree.get(*node).copied().unwrap_or(false) {
                    *br = map_rect(*br);
                }
            }
            for b in &mut self.scene.boxes {
                if in_subtree.get(b.node).copied().unwrap_or(false)
                    && !(border_counts.get(b.node).copied().unwrap_or(0) == 1
                        && box_counts.get(b.node).copied().unwrap_or(0) == 1)
                {
                    let mr = map_rect(Rect {
                        x: b.x as f32,
                        y: b.y as f32,
                        w: b.width as f32,
                        h: b.height as f32,
                    });
                    b.x = mr.x.round() as i32;
                    b.y = mr.y.round() as i32;
                    b.width = mr.w.ceil().max(0.0) as u32;
                    b.height = mr.h.ceil().max(0.0) as u32;
                }
            }
            for (h_idx, (hr, _)) in self.scene.hits.iter_mut().enumerate() {
                let owner = self.scene.hit_nodes[h_idx];
                if in_subtree.get(owner).copied().unwrap_or(false) {
                    *hr = map_rect(*hr);
                }
            }

            for &v in &sub_nodes {
                in_subtree[v] = false;
            }
        }

        let updated_borders = self.visual_borders();
        type NodeClipEntry = (Option<Rect>, Vec<crate::paint::RoundedRect>);
        let mut node_clips: Vec<Option<NodeClipEntry>> = vec![None; n];
        {
            let is_viewport_fixed = |node: usize| -> bool {
                if node == 0 || self.styles[node].layout.position != crate::style::Position::Fixed {
                    return false;
                }
                let mut p = self.document.nodes[node].parent;
                while p != 0 {
                    if self.styles[p].has_transform {
                        return false;
                    }
                    p = self.document.nodes[p].parent;
                }
                true
            };
            for owner in 0..n {
                if !any_transformed[owner] {
                    continue;
                }
                node_clips[owner] =
                    Some(self.collect_clips(owner, &updated_borders, is_viewport_fixed));
            }
        }

        for p in 0..self.scene.paints.len() {
            let owner = self.scene.paint_nodes[p];
            let Some((clip, base_rrs)) = node_clips.get(owner).and_then(|c| c.as_ref()) else {
                continue;
            };
            self.update_paint_clip(p, &updated_borders, *clip, base_rrs.clone());
        }

        for b in &mut self.scene.boxes {
            let Some((rect_clip, _)) = node_clips.get(b.node).and_then(|c| c.as_ref()) else {
                continue;
            };
            let base_r = if border_counts.get(b.node).copied().unwrap_or(0) == 1
                && box_counts.get(b.node).copied().unwrap_or(0) == 1
                && let Some(br) = updated_borders.get(b.node).copied().flatten()
            {
                br
            } else {
                Rect {
                    x: b.x as f32,
                    y: b.y as f32,
                    w: b.width as f32,
                    h: b.height as f32,
                }
            };
            let final_r = if let Some(c) = *rect_clip {
                base_r.intersect(c)
            } else {
                base_r
            };
            b.x = final_r.x.round() as i32;
            b.y = final_r.y.round() as i32;
            b.width = final_r.w.ceil().max(0.0) as u32;
            b.height = final_r.h.ceil().max(0.0) as u32;
        }

        for (h_idx, (hr, _)) in self.scene.hits.iter_mut().enumerate() {
            let owner = self.scene.hit_nodes[h_idx];
            let Some((Some(clip), _)) = node_clips.get(owner).and_then(|c| c.as_ref()) else {
                continue;
            };
            let clip = *clip;
            if hr.x < clip.x
                || hr.y < clip.y
                || hr.x + hr.w > clip.x + clip.w
                || hr.y + hr.h > clip.y + clip.h
            {
                *hr = hr.paint_edges().intersect(clip);
            }
        }
    }

    pub(super) fn first_baseline(
        &mut self,
        id: usize,
        width: f32,
        depth: usize,
        export: bool,
    ) -> Option<f32> {
        if !self.spend(depth) || self.hidden_or_out_of_flow(id) || self.is_replaced(id) {
            return None;
        }
        if self.document.nodes[id].tag == "#text" {
            if self.document.nodes[id].text.trim().is_empty() {
                return None;
            }
            let lh = self.line_height(id);
            let fs = self.styles[id].font_size;
            return (!export || lh > 0.).then(|| {
                let (leading, _, shift) = self.text_fragment(id, lh, self.font_baseline);
                fs + leading - if self.font_baseline { shift } else { 0. }
            });
        }
        let (_, p) = self.edges(id, width);
        let inner_w = (width - p[1] - p[3]).max(0.0);
        let mut y = p[0];
        let mut margins = AdjoiningMargins::default();
        let display = self.styles[id].display;
        let collapse = !is_format(display) && self.floats.is_empty();
        let mut seek_legend = self.document.nodes[id].tag == "fieldset"
            && matches!(display, Display::Block | Display::InlineBlock);
        for child in self.document.nodes[id].children.clone() {
            let style = &self.styles[child];
            if self.hidden_or_out_of_flow(child)
                || style.layout.float != crate::style::FloatSide::None
            {
                continue;
            }
            let tag = self.document.nodes[child].tag.as_str();
            let height = |layout: &mut Self| {
                layout
                    .block_layout::<false>(child, 0.0, 0.0, inner_w, None, None, depth + 1)
                    .1
            };
            if tag != "#text" && is_block(style.display) {
                let (m, _, groups) = self.block_edges(child, inner_w);
                if collapse {
                    y += margins.join(groups[0]);
                }
                // The rendered legend reserves space before the fieldset's
                // content box. Only the content can supply its first baseline.
                if seek_legend && tag == "legend" {
                    seek_legend = false;
                } else if let Some(b) = self.first_baseline(child, inner_w, depth + 1, export) {
                    return Some(y + m[0] + b);
                }
                let h = height(self);
                y += h;
                if collapse {
                    y += self.end_margins(&mut margins, child, groups, h);
                }
            } else if style.display == Display::InlineBlock
                && style.layout.overflow != [crate::style::Overflow::Visible; 2]
            {
                return Some(y + height(self).max(0.0));
            } else if let Some(b) = self.first_baseline(child, inner_w, depth + 1, export) {
                return Some(y + b);
            }
        }
        None
    }
}

fn is_strong_ltr_token(token: &Token) -> bool {
    matches!(token, Token::Word { text, .. } if text.chars().any(|c| c.is_ascii_alphabetic()))
}

fn rtl_visual_indices(tokens: &[Token]) -> Vec<usize> {
    let mut runs: Vec<std::ops::Range<usize>> = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        if is_strong_ltr_token(&tokens[i]) {
            let start = i;
            i += 1;
            while i + 1 < tokens.len()
                && matches!(tokens[i], Token::Space { .. })
                && is_strong_ltr_token(&tokens[i + 1])
            {
                i += 2;
            }
            runs.push(start..i);
        } else {
            runs.push(i..i + 1);
            i += 1;
        }
    }
    let mut out = Vec::with_capacity(tokens.len());
    for run in runs.into_iter().rev() {
        out.extend(run);
    }
    out
}

fn collect_node_text(doc: &Document, root: usize) -> String {
    let mut out = String::new();
    let mut stack = vec![root];
    let mut visited = 0usize;
    while let Some(id) = stack.pop() {
        visited += 1;
        if visited > crate::document::MAX_NODES {
            break;
        }
        let node = &doc.nodes[id];
        if node.tag == "#text" {
            out.push_str(&node.text);
        } else if !matches!(node.tag.as_str(), "script" | "style" | "template") {
            stack.extend(node.children.iter().rev().copied());
        }
    }
    out
}

fn is_table(display: Display) -> bool {
    matches!(display, Display::Table | Display::InlineTable)
}

fn is_format(display: Display) -> bool {
    matches!(
        display,
        Display::Flex | Display::InlineFlex | Display::Grid | Display::InlineGrid
    )
}

fn is_block(display: Display) -> bool {
    matches!(
        display,
        Display::Block
            | Display::Flex
            | Display::Grid
            | Display::Table
            | Display::TableRowGroup
            | Display::TableHeaderGroup
            | Display::TableFooterGroup
            | Display::TableRow
            | Display::TableCell
            | Display::ListItem
    )
}
fn measurement_dimension(value: f32) -> bool {
    value.is_finite() && (0.0..=MAX_EXTENT).contains(&value)
}
fn is_css_space(ch: char) -> bool {
    matches!(ch, ' ' | '\t' | '\n' | '\r' | '\x0c')
}
fn material_icon_ligature<'a>(text: &'a str, families: &[String]) -> &'a str {
    if families.iter().any(|f| {
        f.eq_ignore_ascii_case("Google Material Icons") || f.eq_ignore_ascii_case("Material Icons")
    }) {
        match text.trim() {
            "chevron_right" => "›",
            "chevron_left" => "‹",
            _ => text,
        }
    } else {
        text
    }
}
fn collapse(text: &str) -> String {
    let mut result = String::new();
    let mut space = false;
    for ch in text.chars() {
        if is_css_space(ch) {
            if !space {
                result.push(' ');
            }
            space = true;
        } else {
            result.push(ch);
            space = false;
        }
    }
    result
}
fn distribute_deficit(widths: &mut [f32], target: f32) {
    let missing = (target - widths.iter().sum::<f32>()).max(0.0);
    if !widths.is_empty() {
        let each = missing / widths.len() as f32;
        for width in widths {
            *width += each;
        }
    }
}
fn allocate_columns(min: &[f32], max: &[f32], available: f32) -> Vec<f32> {
    let total_min = min.iter().sum::<f32>();
    let total_max = max.iter().sum::<f32>();
    let extra = (available - total_min).max(0.0);
    if total_max > total_min && available < total_max {
        min.iter()
            .zip(max)
            .map(|(min, max)| min + extra * (max - min) / (total_max - total_min))
            .collect()
    } else if total_max > 0.0 {
        max.iter()
            .map(|max| max + (available - total_max).max(0.0) * max / total_max)
            .collect()
    } else {
        vec![
            if min.is_empty() {
                0.0
            } else {
                available / min.len() as f32
            };
            min.len()
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    mod atomic_inline_tests {
        use super::*;
        include!("styled_layout/atomic_inline_tests.rs");

        mod formatting_inline_tests {
            use super::*;
            include!("styled_layout/formatting_inline_tests.rs");
        }

        mod auto_inline_height_tests {
            use super::*;
            include!("styled_layout/auto_inline_height_tests.rs");
        }
    }

    #[test]
    fn columns_share_space_without_violating_intrinsic_minimums() {
        assert_eq!(
            allocate_columns(&[10.0, 20.0], &[30.0, 60.0], 60.0),
            vec![20.0, 40.0]
        );
        assert_eq!(
            allocate_columns(&[10.0, 20.0], &[30.0, 60.0], 10.0),
            vec![10.0, 20.0]
        );
        assert_eq!(
            allocate_columns(&[10.0, 20.0], &[30.0, 60.0], 180.0),
            vec![60.0, 120.0]
        );
    }
    #[test]
    fn spanning_cells_distribute_only_missing_width() {
        let mut cols = [12.0, 18.0];
        distribute_deficit(&mut cols, 40.0);
        assert_eq!(cols, [17.0, 23.0]);
    }
    #[test]
    fn whitespace_keeps_nonbreaking_spaces() {
        assert_eq!(collapse("a\n\t b\u{a0}c"), "a b\u{a0}c");
    }

    fn fonts() -> Fonts {
        Fonts::from_bytes(
            std::fs::read(
                std::env::var("MGBROWSER_FONT")
                    .unwrap_or_else(|_| "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf".into()),
            )
            .unwrap(),
        )
        .unwrap()
    }
    fn styles(document: &Document) -> Vec<ComputedStyle> {
        document
            .nodes
            .iter()
            .map(|node| {
                let mut s = ComputedStyle {
                    font_size: 12.0,
                    line_height: Some(15.0),
                    ..ComputedStyle::default()
                };
                s.display = match node.tag.as_str() {
                    "#document" | "html" | "body" | "center" | "div" => Display::Block,
                    "table" => Display::Table,
                    "tbody" => Display::TableRowGroup,
                    "tr" => Display::TableRow,
                    "td" | "th" => Display::TableCell,
                    "head" | "style" => Display::None,
                    _ => Display::Inline,
                };
                if node.tag == "center" {
                    s.text_align = TextAlign::Center;
                }
                if let Some(width) = node.attr("width").and_then(|n| n.parse().ok()) {
                    s.width = Length::Px(width);
                }
                s
            })
            .collect()
    }
    fn render_test(
        document: &Document,
        styles: Vec<ComputedStyle>,
        width: u32,
        scroll: i32,
    ) -> Frame {
        render(
            document,
            &mut fonts(),
            Viewport {
                width,
                height: 300,
                scroll,
            },
            &Controls::default(),
            styles,
        )
        .unwrap()
    }
    fn element_box<'a>(document: &Document, frame: &'a Frame, selector: &str) -> &'a LayoutBox {
        let id = document.query_selector(0, selector).unwrap().unwrap();
        frame.boxes.iter().rev().find(|b| b.node == id).unwrap()
    }

    pub(super) fn measurement_layout<'a, 'c>(
        document: &'a Document,
        fonts: &'a mut Fonts,
        controls: &'a Controls<'c>,
        styles: Vec<ComputedStyle>,
    ) -> Layout<'a, 'c> {
        Layout::new(
            document,
            fonts,
            controls,
            Scene::default(),
            styles.into(),
            Viewport {
                width: 800,
                height: 600,
                scroll: 0,
            },
        )
    }

    fn assert_no_scene_allocation(layout: &Layout<'_, '_>) {
        assert_eq!(layout.scene.mark(), (0, 0, 0, 0));
        assert_eq!(layout.scene.clips.capacity(), 0);
        assert_eq!(layout.scene.rounded_clips.capacity(), 0);
        assert_eq!(layout.scene.sticky_ranges.capacity(), 0);
        assert_eq!(layout.scene.borders.capacity(), 0);
        assert_eq!(layout.scene.paints.capacity(), 0);
        assert_eq!(layout.scene.paint_nodes.capacity(), 0);
        assert_eq!(layout.scene.boxes.capacity(), 0);
        assert_eq!(layout.scene.box_scroll.capacity(), 0);
        assert_eq!(layout.scene.hits.capacity(), 0);
        assert_eq!(layout.scene.hit_nodes.capacity(), 0);
    }

    #[test]
    fn paint_free_outer_measurement_matches_legacy_sizes_and_work() {
        let document = crate::document::parse(
            "<style>*{font-size:12px;line-height:15px} #root{padding:3.5px;border:1px solid;margin:2px} td{padding:2px} #short{height:8px} #inline{display:inline-block;padding:1px} #hidden{visibility:hidden}</style><div id=root><a href=/x>alpha beta gamma delta epsilon</a><br><span id=inline>nested words wrap here</span><input size=4><img width=11 height=7><div id=short>overflow wraps below its box</div><table width='87%'><tr><td width=20>A</td><td>longer cell text here</td></tr><tr><td colspan=2><table><tr><td>nested table</td><td>other</td></tr></table></td></tr></table><div id=hidden>hidden geometry</div></div>",
            "https://fixture.example/",
        );
        let id = document.query_selector(0, "#root").unwrap().unwrap();
        let controls = Controls::default();
        for width in [45.0, 123.5, 257.0] {
            for containing_height in [None, Some(160.0)] {
                let computed =
                    crate::style::compute_styles(&document, &document.stylesheets, (width, 300.0))
                        .unwrap();
                let mut measured_fonts = fonts();
                let mut measured =
                    measurement_layout(&document, &mut measured_fonts, &controls, computed.clone());
                let size = measured
                    .measure_outer(id, width, containing_height, None, 0)
                    .unwrap();
                assert_no_scene_allocation(&measured);
                let mut painted_fonts = fonts();
                let mut painted =
                    measurement_layout(&document, &mut painted_fonts, &controls, computed);
                assert_eq!(
                    size,
                    painted.block(id, 0.0, 0.0, width, containing_height, None, 0)
                );
                assert_eq!(measured.budget, painted.budget);
                assert!(!painted.scene.paints.is_empty());
                assert!(!painted.scene.boxes.is_empty());
                assert!(!painted.scene.hits.is_empty());
                assert!(!measured.exhausted && !painted.exhausted);
                // Measuring an already-painted pass must not append, clear or
                // shift its scene. Cached intrinsic work remains shared.
                let mark = painted.scene.mark();
                let boxes = format!("{:?}", painted.scene.boxes);
                assert_eq!(
                    painted.measure_outer(id, width, containing_height, None, 0),
                    Some(size)
                );
                assert_eq!(painted.scene.mark(), mark);
                assert_eq!(format!("{:?}", painted.scene.boxes), boxes);
            }
        }
    }

    #[test]
    fn paint_free_content_intrinsic_excludes_own_constraints_and_edges() {
        let document = crate::document::parse(
            "<div id=root>alpha beta<div id=child>gamma</div></div>",
            "https://fixture.example/",
        );
        let id = document.query_selector(0, "#root").unwrap().unwrap();
        let child = document.query_selector(0, "#child").unwrap().unwrap();
        let mut computed = styles(&document);
        computed[id].width = Length::Px(500.0);
        computed[id].min_width = Length::Px(600.0);
        computed[id].margin = [Length::Px(3.0); 4];
        computed[id].padding = [Length::Px(5.0); 4];
        computed[id].border_width = [2.0; 4];
        computed[child].width = Length::Px(80.0);
        computed[child].padding = [Length::Px(4.0); 4];
        let mut fonts = fonts();
        let controls = Controls::default();
        let mut layout = measurement_layout(&document, &mut fonts, &controls, computed);
        let content = layout.measure_content_intrinsic(id, 0).unwrap();
        assert_eq!(content.min, 88.0);
        assert_eq!(content.max, 88.0);
        let outer = layout.intrinsic(id, 0);
        assert_eq!(outer.min, 620.0);
        assert_eq!(outer.max, 620.0);
        assert_no_scene_allocation(&layout);
    }

    #[test]
    fn measurement_cache_hits_preserve_keys_budget_and_empty_scene() {
        let document = crate::document::parse(
            "<div id=root><div id=half>alpha beta</div></div>",
            "https://fixture.example/",
        );
        let id = document.query_selector(0, "#root").unwrap().unwrap();
        let half = document.query_selector(0, "#half").unwrap().unwrap();
        let mut computed = styles(&document);
        computed[half].height = Length::Percent(0.5);
        let mut fonts = fonts();
        let controls = Controls::default();
        let mut layout = measurement_layout(&document, &mut fonts, &controls, computed);
        let automatic = layout.measure_content_height(id, 100.0, None, 0).unwrap();
        let remaining = layout.budget;
        assert_eq!(
            layout.measure_content_height(id, 100.0, None, 0),
            Some(automatic)
        );
        assert_eq!(
            layout.budget,
            remaining - 1,
            "cache hit still spends entry work"
        );
        assert_eq!(
            layout.measure_content_height(id, 100.0, Some(100.0), 0),
            Some(50.0)
        );
        assert_ne!(automatic, 50.0);
        assert!(layout.measure_content_height(id, 100.0, None, 1).is_some());
        assert_eq!(
            layout.content_height_cache.len(),
            3,
            "definiteness and depth are cache inputs"
        );
        let size = layout.measure_content_intrinsic(id, 0).unwrap();
        let remaining = layout.budget;
        let cached = layout.measure_content_intrinsic(id, 0).unwrap();
        assert_eq!((size.min, size.max), (cached.min, cached.max));
        assert_eq!(layout.budget, remaining - 1);
        assert_no_scene_allocation(&layout);
        layout.budget = 0;
        assert!(layout.measure_content_height(id, 100.0, None, 0).is_none());
        assert!(layout.measure_content_intrinsic(id, 0).is_none());
        assert_eq!(
            layout.content_height_cache.len(),
            3,
            "failed work is not cached"
        );
    }

    #[test]
    fn measurement_cache_capacity_is_bounded_without_truncating_measurement() {
        let document = crate::document::parse("<div id=hidden></div>", "https://fixture.example/");
        let id = document.query_selector(0, "#hidden").unwrap().unwrap();
        let mut computed = styles(&document);
        computed[id].display = Display::None;
        let mut fonts = fonts();
        let controls = Controls::default();
        let mut layout = measurement_layout(&document, &mut fonts, &controls, computed);
        for width in 0..MAX_MEASURE_CACHE + 10 {
            assert_eq!(
                layout.measure_content_height(id, width as f32, None, 0),
                Some(0.0)
            );
        }
        assert_eq!(layout.content_height_cache.len(), MAX_MEASURE_CACHE);
        assert!(!layout.exhausted);
        assert!(
            layout.content_height_cache.capacity()
                * (std::mem::size_of::<(usize, u32, [Option<u32>; 2], usize, bool)>()
                    + std::mem::size_of::<f32>()
                    + 16)
                < 2 * 1024 * 1024
        );
        assert_no_scene_allocation(&layout);
    }

    #[test]
    fn paint_free_wrapping_uses_content_width_and_definite_height_only_for_children() {
        let document = crate::document::parse(
            "<div id=root>alpha beta gamma delta epsilon</div><div id=percent><div id=half></div></div><table id=table><tr><td>alpha beta gamma delta</td><td>other</td></tr></table>",
            "https://fixture.example/",
        );
        let id = document.query_selector(0, "#root").unwrap().unwrap();
        let text = document.nodes[id].children[0];
        let percent = document.query_selector(0, "#percent").unwrap().unwrap();
        let half = document.query_selector(0, "#half").unwrap().unwrap();
        let table = document.query_selector(0, "#table").unwrap().unwrap();
        let mut computed = styles(&document);
        computed[id].width = Length::Px(900.0);
        computed[id].height = Length::Px(200.0);
        computed[id].padding = [Length::Px(10.0); 4];
        computed[half].height = Length::Percent(0.5);
        let mut fonts = fonts();
        let controls = Controls::default();
        let mut layout = measurement_layout(&document, &mut fonts, &controls, computed);
        let narrow = layout.measure_content_height(id, 65.5, None, 0).unwrap();
        let wide = layout.measure_content_height(id, 600.0, None, 0).unwrap();
        assert!(narrow > wide);
        assert_eq!(wide, 15.0);
        assert_eq!(
            layout.measure_content_height(text, 65.5, None, 0),
            Some(narrow)
        );
        assert_eq!(
            layout.measure_content_height(percent, 100.0, None, 0),
            Some(0.0)
        );
        assert_eq!(
            layout.measure_content_height(percent, 100.0, Some(80.0), 0),
            Some(40.0)
        );
        let table_height = layout.measure_content_height(table, 70.5, None, 0).unwrap();
        assert_no_scene_allocation(&layout);
        assert_eq!(narrow, layout.flow::<true>(id, 0.0, 0.0, 65.5, None, 1));
        assert_eq!(
            table_height,
            layout.layout_table::<true>(table, 0.0, 0.0, 70.5, None, 1)
        );
    }

    #[test]
    fn paint_free_replaced_natural_size_ignores_css_and_reuses_bounded_cache() {
        let mut document = crate::document::parse(
            "<img id=image src=natural.svg width=0 height=0><input id=input size=4>",
            "https://fixture.example/",
        );
        document.resources.insert("https://fixture.example/natural.svg".into(), crate::document::ResourceData {
            bytes: b"<svg xmlns='http://www.w3.org/2000/svg' width='40' height='20'><rect width='40' height='20'/></svg>".to_vec(),
            content_type: "image/svg+xml".into(),
        });
        let image = document.query_selector(0, "#image").unwrap().unwrap();
        let input = document.query_selector(0, "#input").unwrap().unwrap();
        let mut computed = styles(&document);
        computed[image].height = Length::Px(0.0);
        computed[input].width = Length::Px(600.0);
        computed[input].height = Length::Px(200.0);
        let mut fonts = fonts();
        let expected_input_width = fonts.width("0", 12.0) * 4.0;
        let controls = Controls::default();
        let mut layout = measurement_layout(&document, &mut fonts, &controls, computed);
        assert_eq!(layout.replaced_size(image, 200.0, None), (0.0, 0.0));
        assert!(layout.natural_images.is_empty());
        assert_eq!(
            layout.measure_natural_replaced(image, 0),
            Some((40.0, 20.0))
        );
        assert_eq!(
            layout.measure_content_intrinsic(image, 0).unwrap().max,
            40.0
        );
        assert_eq!(layout.natural_images.len(), 1);
        assert_eq!(layout.replaced_size(image, 200.0, None), (0.0, 0.0));
        assert_eq!(
            layout.measure_natural_replaced(input, 0),
            Some((expected_input_width, 15.0))
        );
        assert_eq!(layout.measure_content_height(image, 200.0, None, 0), None);
        assert_no_scene_allocation(&layout);
    }

    #[test]
    fn block_image_retries_charge_every_float_scan_before_layout() {
        let document = crate::document::parse("<div><img></div>", "https://fixture.example/");
        let id = document.query_selector(0, "img").unwrap().unwrap();
        let parent = document.nodes[id].parent;
        let controls = Controls::default();
        let mut fonts = fonts();
        let mut style = styles(&document);
        style[id].width = Length::Px(60.);
        style[id].height = Length::Px(4.);
        style[id].margin = [Length::Px(0.); 4];
        for (budget, exhausted) in [(6, false), (5, true)] {
            let mut layout = measurement_layout(&document, &mut fonts, &controls, style.clone());
            for y in [0., 10.] {
                layout.floats.push(PlacedFloat {
                    side: crate::style::FloatSide::Left,
                    x: 0.,
                    y,
                    w: 110.,
                    h: 10.,
                });
            }
            layout.budget = budget;
            let size = layout.replaced::<false>(id, 0., 0., 160., None, Some(parent));
            assert_eq!(layout.exhausted, exhausted);
            assert_eq!(layout.budget, 0);
            assert_eq!(size, if exhausted { (0., 0.) } else { (60., 24.) });
            assert_no_scene_allocation(&layout);
        }
    }

    #[test]
    fn paint_free_measurement_budget_is_cumulative_and_failure_is_not_a_size() {
        let document =
            crate::document::parse("<div>alpha beta gamma</div>", "https://fixture.example/");
        let id = document.query_selector(0, "div").unwrap().unwrap();
        let controls = Controls::default();
        let mut fonts = fonts();
        let mut layout = measurement_layout(&document, &mut fonts, &controls, styles(&document));
        layout.budget = 12;
        let mut calls = 0;
        while layout.measure_content_height(id, 60.0, None, 0).is_some() {
            calls += 1;
            assert!(calls < 12, "measurement must not reset the work budget");
        }
        assert!(calls > 1);
        assert!(layout.exhausted);
        assert_eq!(layout.budget, 0);
        assert!(layout.measure_outer(id, 60.0, None, None, 0).is_none());
        assert!(layout.measure_content_intrinsic(id, 0).is_none());
        assert_no_scene_allocation(&layout);

        let mut fresh = measurement_layout(&document, &mut fonts, &controls, styles(&document));
        assert!(
            fresh
                .measure_outer(id, f32::INFINITY, None, None, 0)
                .is_none()
        );
        assert!(
            fresh
                .measure_content_height(id, 60.0, Some(f32::NAN), 0)
                .is_none()
        );
        assert!(fresh.measure_content_intrinsic(id, MAX_DEPTH + 1).is_none());
        assert!(fresh.exhausted);
        assert_no_scene_allocation(&fresh);
    }
    #[test]
    fn dom_table_shares_columns_and_spans_across_rows() {
        let doc = crate::document::parse(
            "<table width=240><tr><td id=a>1</td><td id=b>longer text</td></tr><tr><td id=c>100</td><td id=d>end</td></tr><tr><td id=span colspan=2>footer</td></tr></table>",
            "https://example.test/",
        );
        let frame = render_test(&doc, styles(&doc), 500, 0);
        let a = element_box(&doc, &frame, "#a");
        let b = element_box(&doc, &frame, "#b");
        let c = element_box(&doc, &frame, "#c");
        let d = element_box(&doc, &frame, "#d");
        let span = element_box(&doc, &frame, "#span");
        assert_eq!(a.x, c.x);
        assert_eq!(a.width, c.width);
        assert_eq!(b.x, d.x);
        assert_eq!(span.x, a.x);
        assert!(span.width >= a.width + b.width + 1);
        assert!(c.y > a.y);
        assert!(span.y > c.y);
    }
    #[test]
    fn centered_percentage_table_respects_minimum_width() {
        let doc = crate::document::parse(
            "<body><center><table id=panel><tr><td>content</td></tr></table></center></body>",
            "https://example.test/",
        );
        let mut s = styles(&doc);
        let table = doc.query_selector(0, "table").unwrap().unwrap();
        let body = doc.query_selector(0, "body").unwrap().unwrap();
        s[body].margin = [Length::Px(8.0); 4];
        s[table].width = Length::Percent(0.85);
        s[table].min_width = Length::Px(796.0);
        let frame = render_test(&doc, s, 1024, 0);
        let panel = element_box(&doc, &frame, "#panel");
        assert_eq!(panel.x, 84);
        assert_eq!(panel.width, 857);
        assert_eq!(panel.y, 8);
    }
    #[test]
    fn wrapped_link_hits_follow_scrolling_and_keep_url() {
        let doc = crate::document::parse(
            "<div width=95><a href='/destination'>first second third fourth fifth sixth seventh eighth</a></div>",
            "https://example.test/",
        );
        let s = styles(&doc);
        let first = render_test(&doc, s.clone(), 200, 0);
        let scrolled = render_test(&doc, s, 200, 20);
        assert!(first.hits.len() >= 8);
        assert!(first.content_height >= 45);
        assert!(first.hits.iter().any(|hit| hit.y >= 30));
        assert!(scrolled.hits.len() < first.hits.len());
        assert!(scrolled.hits.iter().all(|hit|matches!(&hit.action,Action::Link{href,..} if href=="https://example.test/destination")));
        assert_eq!(first.content_height, scrolled.content_height);
    }
    #[test]
    fn zero_sized_image_keeps_no_visible_placeholder_or_hit() {
        let doc = crate::document::parse(
            "<a href='/x'><img width=0 height=0 alt=spacer></a>",
            "https://example.test/",
        );
        let mut s = styles(&doc);
        let image = doc.query_selector(0, "img").unwrap().unwrap();
        s[image].height = Length::Px(0.0);
        let frame = render_test(&doc, s, 200, 0);
        assert!(frame.hits.is_empty());
        assert!(frame.canvas.pixels.iter().all(|pixel| *pixel == 0xffffff));
    }

    #[test]
    fn image_admission_checks_dimensions_before_multiplication() {
        assert!(!image_cache_admits(u32::MAX, u32::MAX, 0, 0));
        assert!(!image_cache_admits(2048, 2048, 0, 0));
        assert!(image_cache_admits(1024, 1024, 12 * 1024 * 1024, 127));
        assert!(!image_cache_admits(1024, 1024, 12 * 1024 * 1024 + 1, 127));
        assert!(!image_cache_admits(1, 1, 0, 128));
        assert!(!image_cache_admits(1, 1, usize::MAX, 0));
    }

    #[test]
    fn scaled_translucent_rect_keeps_opaque_edges_and_scroll_alignment() {
        for scale in [1.0, 1.25, 2.0] {
            let mut alpha = Canvas::new_scaled(8, 6, 0xffffff, scale);
            let mut opaque = Canvas::new_scaled(8, 6, 0xffffff, scale);
            let rect = Rect {
                x: -1.0,
                y: 3.0,
                w: 4.0,
                h: 3.0,
            };
            paint_rect(&mut alpha, rect, Color { rgb: 0, alpha: 0.5 }, 2);
            paint_rect(
                &mut opaque,
                rect,
                Color {
                    rgb: 0x808080,
                    alpha: 1.0,
                },
                2,
            );
            assert_eq!(alpha.pixels, opaque.pixels);
            assert_eq!(
                alpha.pixels[alpha.physical_edge(1) as usize * alpha.width as usize],
                0x808080
            );
            assert_eq!(
                alpha.pixels[alpha.physical_edge(4) as usize * alpha.width as usize],
                0xffffff
            );
        }
    }

    #[test]
    fn natural_dimensions_are_cached_by_resource_url_not_image_node() {
        let doc = crate::document::parse(
            "<img src='shared.svg#first'><img src='shared.svg#second'><img src='shared.svg' width=0 height=0>",
            "https://example.test/",
        );
        let ids = doc.query_selector_all(0, "img").unwrap();
        let mut computed = styles(&doc);
        computed[ids[2]].height = Length::Px(0.0);
        let mut fonts = fonts();
        let controls = Controls::default();
        let mut layout = measurement_layout(&doc, &mut fonts, &controls, computed);
        assert_eq!(layout.replaced_size(ids[0], 200.0, None), (18.0, 18.0));
        assert_eq!(layout.replaced_size(ids[1], 200.0, None), (18.0, 18.0));
        assert_eq!(layout.natural_images.len(), 1);
        assert!(
            layout
                .natural_images
                .contains_key("https://example.test/shared.svg")
        );
        assert_eq!(layout.replaced_size(ids[2], 200.0, None), (0.0, 0.0));
        assert_eq!(layout.natural_images.len(), 1);
    }

    #[test]
    fn oversized_background_dimension_does_not_overflow() {
        let mut doc = crate::document::parse("<div>visible</div>", "https://example.test/");
        doc.resources.insert(
            "https://example.test/image.svg".into(),
            crate::document::ResourceData {
                bytes: b"<svg/>".to_vec(),
                content_type: "image/svg+xml".into(),
            },
        );
        let mut computed = styles(&doc);
        let id = doc.query_selector(0, "div").unwrap().unwrap();
        computed[id]
            .background_images
            .push(crate::style::BackgroundImage {
                url: "https://example.test/image.svg".into(),
                width: Length::Px(f32::MAX),
                height: Length::Px(f32::MAX),
                pos_x: Length::Px(0.0),
                pos_y: Length::Px(0.0),
            });
        let frame = render_test(&doc, computed, 200, 0);
        assert!(frame.canvas.pixels.iter().any(|pixel| *pixel != 0xffffff));
    }

    #[test]
    fn styled_limits_reject_whole_path_without_truncating_document() {
        let doc = crate::document::parse(
            &format!("<div>{}</div>", "x".repeat(MAX_TEXT_RUN + 1)),
            "https://example.test/",
        );
        assert!(
            render(
                &doc,
                &mut fonts(),
                Viewport {
                    width: 200,
                    height: 100,
                    scroll: 0
                },
                &Controls::default(),
                styles(&doc)
            )
            .is_none()
        );
        assert_eq!(
            doc.nodes.iter().map(|node| node.text.len()).sum::<usize>(),
            MAX_TEXT_RUN + 1
        );
        let doc = crate::document::parse(
            &format!(
                "<script>{}</script><div>readable</div>",
                "x".repeat(MAX_TEXT_RUN + 1)
            ),
            "https://example.test/",
        );
        let mut computed = styles(&doc);
        let script = doc.query_selector(0, "script").unwrap().unwrap();
        computed[script].display = Display::None;
        assert!(
            render(
                &doc,
                &mut fonts(),
                Viewport {
                    width: 200,
                    height: 100,
                    scroll: 0
                },
                &Controls::default(),
                computed
            )
            .is_some()
        );
    }

    #[test]
    fn nested_table_is_contained_and_keeps_independent_columns() {
        let doc = crate::document::parse(
            "<table width=300><tr><td width=50 id=left>L</td><td id=host><table width=180><tr><td id=inner1>A</td><td id=inner2>B</td></tr></table></td></tr></table>",
            "https://example.test/",
        );
        let frame = render_test(&doc, styles(&doc), 400, 0);
        let host = element_box(&doc, &frame, "#host");
        let first = element_box(&doc, &frame, "#inner1");
        let second = element_box(&doc, &frame, "#inner2");
        assert!(first.x > host.x);
        assert!(second.x > first.x);
        assert!(second.x + second.width as i32 <= host.x + host.width as i32);
    }

    #[test]
    fn negative_vertical_block_margin_advances_following_siblings() {
        let doc = crate::document::parse(
            "<style>body{margin:0}#box{height:100px;width:100px}#top{height:25px;width:100px;margin-top:-100px}#bottom{height:25px;width:100px;margin-top:50px}</style><div id=box></div><div id=top></div><div id=bottom></div>",
            "https://example.test/",
        );
        let frame = render_test(
            &doc,
            crate::style::compute_styles(&doc, &doc.stylesheets, (200.0, 100.0)).unwrap(),
            200,
            0,
        );
        let main = element_box(&doc, &frame, "#box");
        let top = element_box(&doc, &frame, "#top");
        let bottom = element_box(&doc, &frame, "#bottom");
        assert_eq!((main.y, main.height), (0, 100));
        assert_eq!((top.y, top.height), (0, 25));
        assert_eq!((bottom.y, bottom.height), (75, 25));
    }

    #[test]
    fn font_face_family_measures_and_paints_matching_glyphs() {
        let mut doc = crate::document::parse(
            "<style>@font-face { font-family: 'Ahem'; src: url('/fonts/Ahem.ttf'); } body { margin: 0 } #flexbox { font: 50px/1 Ahem; display: flex; flex-direction: column; align-items: flex-start; width: 300px; height: 100px; }</style><div id=flexbox><div id=item>XXXX</div></div>",
            "https://example.test/css/test.html",
        );
        let ahem = std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../tools/wpt/upstream/fonts/Ahem.ttf"),
        )
        .unwrap();
        doc.resources.insert(
            "https://example.test/fonts/Ahem.ttf".into(),
            crate::document::ResourceData {
                bytes: ahem,
                content_type: "font/ttf".into(),
            },
        );
        let frame = render_test(
            &doc,
            crate::style::compute_styles(&doc, &doc.stylesheets, (400.0, 200.0)).unwrap(),
            400,
            0,
        );
        let item = element_box(&doc, &frame, "#item");
        assert_eq!((item.x, item.y, item.width, item.height), (0, 0, 200, 50));
    }

    #[test]
    fn sticky_topbar_clamps_to_viewport_top_and_containing_block_bottom() {
        let doc = crate::document::parse(
            "<style>body { margin: 0 } #section { height: 200px } #bar { position: sticky; top: 0; height: 40px; background: #224466 } #after { height: 600px }</style><div id=section><div id=bar>Top</div></div><div id=after></div>",
            "https://example.test/",
        );
        let styles = crate::style::compute_styles(&doc, &doc.stylesheets, (400.0, 300.0)).unwrap();

        // Scroll 0: header starts at y=0.
        let f0 = render_test(&doc, styles.clone(), 400, 0);
        assert_eq!(element_box(&doc, &f0, "#bar").y, 0);

        // Scroll 100 (within 200px container): sticky bar stays clamped at viewport y=0.
        let f100 = render_test(&doc, styles.clone(), 400, 100);
        assert_eq!(element_box(&doc, &f100, "#bar").y, 0);
        assert_eq!(f100.canvas.pixels[10 * 400 + 10], 0x224466);

        // Scroll 180 (past 200 - 40 = 160 max_y): clamped to bottom of #section -> viewport y = 160 - 180 = -20.
        let f180 = render_test(&doc, styles, 400, 180);
        assert_eq!(element_box(&doc, &f180, "#bar").y, -20);

        // Root canvas sticky (cb == 0 via display: contents on html & body) stays pinned across deep scroll.
        let root_doc = crate::document::parse(
            "<style>html, body { display: contents } #top { position: sticky; top: 0; height: 32px; background: #cc3300 } #long { height: 1200px }</style><div id=top>Nav</div><div id=long></div>",
            "https://example.test/",
        );
        let root_styles =
            crate::style::compute_styles(&root_doc, &root_doc.stylesheets, (400.0, 200.0)).unwrap();
        let f500 = render_test(&root_doc, root_styles, 400, 500);
        let top_box = element_box(&root_doc, &f500, "#top");
        assert_eq!(
            (top_box.x, top_box.y, top_box.width, top_box.height),
            (8, 0, 384, 32),
            "top_box={top_box:?}"
        );
        assert_eq!(f500.canvas.pixels[25 * 400 + 200], 0xcc3300);
    }

    #[test]
    fn data_svg_and_picture_srcset_measure_and_paint_supported_raster() {
        let data_svg = "data:image/svg+xml,%3Csvg%20xmlns='http://www.w3.org/2000/svg'%20width='24'%20height='12'%3E%3Cdefs%3E%3ClinearGradient%20id='g'%3E%3Cstop%20offset='0%25'%20stop-color='%23ff0000'/%3E%3Cstop%20offset='100%25'%20stop-color='%23ff0000'/%3E%3C/linearGradient%3E%3C/defs%3E%3Crect%20width='24'%20height='12'%20fill='url(%23g)'/%3E%3C/svg%3E";
        let doc = crate::document::parse(
            &format!(
                r#"<style>body {{ margin: 0 }} img {{ display: block }}</style><picture><source type="image/avif" srcset="/bad.avif 1x"><source srcset="{data_svg} 1x"><img id="logo" src="/missing.png"></picture>"#
            ),
            "https://example.test/",
        );
        let styles = crate::style::compute_styles(&doc, &doc.stylesheets, (200.0, 100.0)).unwrap();
        let frame = render_test(&doc, styles, 200, 0);
        let b = element_box(&doc, &frame, "#logo");
        assert_eq!((b.width, b.height), (24, 12));
        assert_eq!(frame.canvas.pixels[2 * 200 + 2], 0xff0000);
    }
}
