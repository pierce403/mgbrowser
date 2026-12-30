//! Pass-local flex/grid geometry over Mg's DOM, not another owned document.
//!
//! Layout is measured completely before any scene emission. A failed callback
//! poisons the whole pass, including its caches. Limits bound admitted work and
//! scratch space; they are not process-level CPU or allocator containment.
use super::formatting_style::{LeafStyle, Measurements, StyleView};
use super::{Intrinsic, Layout, MAX_DEPTH, MAX_EXTENT, Rect, Token, is_css_space};
use crate::style::{
    AlignKeyword, AlignSafety, Alignment, BoxSizing, ComputedStyle, Display, FlexBasis,
    FlexDirection, FlexWrap, GridAutoFlow, GridLine, IntrinsicSize, Length, Overflow, Position,
    TextDirection, Visibility, WhiteSpace,
};
use std::{cell::Cell, ops::Range};
use taffy::{
    AvailableSpace, Cache, CacheTree, Layout as Geometry, LayoutFlexboxContainer,
    LayoutGridContainer, LayoutInput, LayoutOutput, LayoutPartialTree, MaybeResolve, NodeId,
    RequestedAxis, RunMode, SizingMode, TraversePartialTree, compute_cached_layout,
    compute_flexbox_layout, compute_grid_layout, compute_leaf_layout,
    geometry::{Line, Size},
    style::CoreStyle,
};

mod column_baseline;

const MAX_ITEMS: usize = 512;
const MAX_TRACKS: usize = 128;
const MAX_SCRATCH: usize = 16 * 1024 * 1024;
// Includes the slot, Cache, raw Layout, source IDs, sorting and conservative
// allowances for Taffy's temporary item/track vectors. Text is charged apart.
const ITEM_SCRATCH: usize = 4096;
const MAX_GRID_WORK: usize = 1_000_000;

#[derive(Clone, Copy)]
enum Kind {
    Root,
    Element,
    Anonymous { start: usize, end: usize },
}

struct Source {
    node: usize,
    split_before: bool,
}

struct Slot {
    node: usize,
    kind: Kind,
    natural: Option<Size<f32>>,
    ratio: Option<f32>,
    measured: Measurements,
    table_placement: Option<TablePlacement>,
    definite_height: bool,
    cache: Cache,
    geometry: Geometry,
    written: bool,
}

struct TablePlacement {
    width: f32,
    prior_minimum: Option<f32>,
}

impl Slot {
    fn grid_table(&self, layout: &Layout<'_, '_>) -> bool {
        matches!(self.kind, Kind::Element)
            && super::is_table(layout.styles[self.node].display)
            && !layout.is_replaced(self.node)
    }

    fn invalid_geometry(&self, x: f32, y: f32) -> bool {
        let rect = self.geometry;
        !self.written
            || !valid_size(rect.size)
            || !rect.location.x.is_finite()
            || !rect.location.y.is_finite()
            || (x + rect.location.x).abs() > MAX_EXTENT
            || (y + rect.location.y).abs() > MAX_EXTENT
            || [
                rect.padding.top,
                rect.padding.right,
                rect.padding.bottom,
                rect.padding.left,
                rect.border.top,
                rect.border.right,
                rect.border.bottom,
                rect.border.left,
            ]
            .iter()
            .any(|value| !dimension(*value))
    }

    fn new(node: usize, kind: Kind) -> Self {
        Self {
            node,
            kind,
            natural: None,
            ratio: None,
            measured: Measurements::default(),
            table_placement: None,
            definite_height: false,
            cache: Cache::new(),
            geometry: Geometry::default(),
            written: false,
        }
    }
}

struct Adapter<'l, 'a, 'c> {
    layout: &'l mut Layout<'a, 'c>,
    slots: Vec<Slot>,
    sources: Vec<Source>,
    depth: usize,
    charge: usize,
    parent_size: (Option<f32>, Option<f32>),
    invalid: Cell<bool>,
    export_baseline: bool,
    has_item_baseline: bool,
}

impl Drop for Adapter<'_, '_, '_> {
    fn drop(&mut self) {
        debug_assert!(self.layout.format_scratch >= self.charge);
        self.layout.format_scratch = self.layout.format_scratch.saturating_sub(self.charge);
    }
}

fn dimension(value: f32) -> bool {
    value.is_finite() && (0.0..=MAX_EXTENT).contains(&value)
}

fn space(value: AvailableSpace) -> bool {
    match value {
        AvailableSpace::Definite(value) => value.is_finite() && value.abs() <= MAX_EXTENT,
        AvailableSpace::MinContent | AvailableSpace::MaxContent => true,
    }
}

fn definite_width(width: Length, parent: Option<f32>) -> Option<f32> {
    match width {
        Length::Px(v) => Some(v),
        _ => width.resolve(parent?),
    }
}

fn contribution(size: Intrinsic, space: AvailableSpace) -> f32 {
    match space {
        AvailableSpace::MinContent => size.min,
        AvailableSpace::MaxContent => size.max,
        AvailableSpace::Definite(w) => size.width(IntrinsicSize::FitContent, w.max(0.)),
    }
}

fn valid_size(size: Size<f32>) -> bool {
    dimension(size.width) && dimension(size.height)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum StaticAxisAlign {
    Start,
    Center,
    End,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct AbsposStaticAlignment {
    pub(super) rect: Rect,
    pub(super) h_align: StaticAxisAlign,
    pub(super) v_align: StaticAxisAlign,
    pub(super) h_safe_fallback: Option<StaticAxisAlign>,
    pub(super) v_safe_fallback: Option<StaticAxisAlign>,
}

pub(super) fn record_abspos_children(layout: &mut Layout<'_, '_>, id: usize, content_rect: Rect) {
    if !super::is_format(layout.styles[id].display) {
        return;
    }
    record_abspos_walk(layout, id, id, content_rect, 0);
}

fn record_abspos_walk(
    layout: &mut Layout<'_, '_>,
    root_id: usize,
    cursor_id: usize,
    content_rect: Rect,
    depth: usize,
) {
    if depth > MAX_DEPTH {
        return;
    }
    let children_len = layout.document.nodes[cursor_id].children.len();
    for idx in 0..children_len {
        let child = layout.document.nodes[cursor_id].children[idx];
        let child_tag_is_text = layout.document.nodes[child].tag == "#text";
        if child_tag_is_text {
            continue;
        }
        let child_display = layout.styles[child].display;
        let child_pos = layout.styles[child].layout.position;
        if child_display == Display::None {
            continue;
        }
        if matches!(child_pos, Position::Absolute | Position::Fixed) {
            let align = compute_abspos_alignment(
                &layout.styles[root_id],
                &layout.styles[child],
                content_rect,
            );
            layout.scene.abspos_alignments.insert(child, align);
        } else if child_display == Display::Contents {
            record_abspos_walk(layout, root_id, child, content_rect, depth + 1);
        }
    }
}

fn item_alignment(parent: &ComputedStyle, item: &ComputedStyle) -> Alignment {
    match item.layout.align_self.keyword {
        AlignKeyword::Auto => parent.layout.align_items,
        _ => item.layout.align_self,
    }
}

fn compute_abspos_alignment(
    parent_style: &ComputedStyle,
    child_style: &ComputedStyle,
    rect: Rect,
) -> AbsposStaticAlignment {
    let parent_rtl = parent_style.direction == TextDirection::Rtl;
    let child_rtl = child_style.direction == TextDirection::Rtl;
    let inline_start_parent = if parent_rtl {
        StaticAxisAlign::End
    } else {
        StaticAxisAlign::Start
    };
    let inline_end_parent = if parent_rtl {
        StaticAxisAlign::Start
    } else {
        StaticAxisAlign::End
    };
    let inline_start_child = if child_rtl {
        StaticAxisAlign::End
    } else {
        StaticAxisAlign::Start
    };
    let inline_end_child = if child_rtl {
        StaticAxisAlign::Start
    } else {
        StaticAxisAlign::End
    };

    if matches!(parent_style.display, Display::Flex | Display::InlineFlex) {
        let flex_dir = parent_style.layout.flex_direction;
        let main_is_h = matches!(flex_dir, FlexDirection::Row | FlexDirection::RowReverse);
        let main_rev = if main_is_h {
            (flex_dir == FlexDirection::RowReverse) ^ parent_rtl
        } else {
            flex_dir == FlexDirection::ColumnReverse
        };
        let main_start = if main_rev {
            StaticAxisAlign::End
        } else {
            StaticAxisAlign::Start
        };
        let main_end = if main_rev {
            StaticAxisAlign::Start
        } else {
            StaticAxisAlign::End
        };
        let jc = parent_style.layout.justify_content;
        let main_align = match jc.keyword {
            AlignKeyword::Auto
            | AlignKeyword::Normal
            | AlignKeyword::Stretch
            | AlignKeyword::FlexStart
            | AlignKeyword::SpaceBetween
            | AlignKeyword::Baseline => main_start,
            AlignKeyword::FlexEnd | AlignKeyword::LastBaseline => main_end,
            AlignKeyword::Center
            | AlignKeyword::AnchorCenter
            | AlignKeyword::SpaceAround
            | AlignKeyword::SpaceEvenly => StaticAxisAlign::Center,
            AlignKeyword::Start => {
                if main_is_h {
                    inline_start_parent
                } else {
                    StaticAxisAlign::Start
                }
            }
            AlignKeyword::End => {
                if main_is_h {
                    inline_end_parent
                } else {
                    StaticAxisAlign::End
                }
            }
            AlignKeyword::SelfStart => {
                if main_is_h {
                    inline_start_child
                } else {
                    StaticAxisAlign::Start
                }
            }
            AlignKeyword::SelfEnd => {
                if main_is_h {
                    inline_end_child
                } else {
                    StaticAxisAlign::End
                }
            }
            AlignKeyword::Left => StaticAxisAlign::Start,
            AlignKeyword::Right => {
                if main_is_h {
                    StaticAxisAlign::End
                } else {
                    StaticAxisAlign::Start
                }
            }
        };
        let main_safe = (jc.safety == AlignSafety::Safe).then_some(if main_is_h {
            inline_start_parent
        } else {
            StaticAxisAlign::Start
        });

        let cross_is_h = !main_is_h;
        let wrap_rev = parent_style.layout.flex_wrap == FlexWrap::WrapReverse;
        let cross_rev = if cross_is_h {
            wrap_rev ^ parent_rtl
        } else {
            wrap_rev
        };
        let cross_start = if cross_rev {
            StaticAxisAlign::End
        } else {
            StaticAxisAlign::Start
        };
        let cross_end = if cross_rev {
            StaticAxisAlign::Start
        } else {
            StaticAxisAlign::End
        };
        let ac = item_alignment(parent_style, child_style);
        let cross_align = match ac.keyword {
            AlignKeyword::Auto
            | AlignKeyword::Normal
            | AlignKeyword::Stretch
            | AlignKeyword::Baseline
            | AlignKeyword::FlexStart
            | AlignKeyword::SpaceBetween => cross_start,
            AlignKeyword::FlexEnd | AlignKeyword::LastBaseline => cross_end,
            AlignKeyword::Center
            | AlignKeyword::AnchorCenter
            | AlignKeyword::SpaceAround
            | AlignKeyword::SpaceEvenly => StaticAxisAlign::Center,
            AlignKeyword::Start => {
                if cross_is_h {
                    inline_start_parent
                } else {
                    StaticAxisAlign::Start
                }
            }
            AlignKeyword::End => {
                if cross_is_h {
                    inline_end_parent
                } else {
                    StaticAxisAlign::End
                }
            }
            AlignKeyword::SelfStart => {
                if cross_is_h {
                    inline_start_child
                } else {
                    StaticAxisAlign::Start
                }
            }
            AlignKeyword::SelfEnd => {
                if cross_is_h {
                    inline_end_child
                } else {
                    StaticAxisAlign::End
                }
            }
            AlignKeyword::Left => StaticAxisAlign::Start,
            AlignKeyword::Right => {
                if cross_is_h {
                    StaticAxisAlign::End
                } else {
                    StaticAxisAlign::Start
                }
            }
        };
        let cross_safe = (ac.safety == AlignSafety::Safe).then_some(if cross_is_h {
            inline_start_parent
        } else {
            StaticAxisAlign::Start
        });

        let (h_align, v_align, h_safe_fallback, v_safe_fallback) = if main_is_h {
            (main_align, cross_align, main_safe, cross_safe)
        } else {
            (cross_align, main_align, cross_safe, main_safe)
        };
        AbsposStaticAlignment {
            rect,
            h_align,
            v_align,
            h_safe_fallback,
            v_safe_fallback,
        }
    } else {
        let j = if child_style.layout.justify_self.keyword == AlignKeyword::Auto {
            parent_style.layout.justify_items
        } else {
            child_style.layout.justify_self
        };
        let h_align = match j.keyword {
            AlignKeyword::Auto
            | AlignKeyword::Normal
            | AlignKeyword::Stretch
            | AlignKeyword::Baseline
            | AlignKeyword::Start
            | AlignKeyword::FlexStart
            | AlignKeyword::SpaceBetween => inline_start_parent,
            AlignKeyword::End | AlignKeyword::FlexEnd | AlignKeyword::LastBaseline => {
                inline_end_parent
            }
            AlignKeyword::SelfStart => inline_start_child,
            AlignKeyword::SelfEnd => inline_end_child,
            AlignKeyword::Center
            | AlignKeyword::AnchorCenter
            | AlignKeyword::SpaceAround
            | AlignKeyword::SpaceEvenly => StaticAxisAlign::Center,
            AlignKeyword::Left => StaticAxisAlign::Start,
            AlignKeyword::Right => StaticAxisAlign::End,
        };
        let a = item_alignment(parent_style, child_style);
        let v_align = match a.keyword {
            AlignKeyword::End
            | AlignKeyword::FlexEnd
            | AlignKeyword::SelfEnd
            | AlignKeyword::LastBaseline => StaticAxisAlign::End,
            AlignKeyword::Center
            | AlignKeyword::AnchorCenter
            | AlignKeyword::SpaceAround
            | AlignKeyword::SpaceEvenly => StaticAxisAlign::Center,
            _ => StaticAxisAlign::Start,
        };
        AbsposStaticAlignment {
            rect,
            h_align,
            v_align,
            h_safe_fallback: (j.safety == AlignSafety::Safe).then_some(inline_start_parent),
            v_safe_fallback: (a.safety == AlignSafety::Safe).then_some(StaticAxisAlign::Start),
        }
    }
}

// Visits only this context's participants. No heap-backed traversal stack or
// copied subtree. The count/admission pass runs before any context allocation.
fn participants(
    layout: &mut Layout<'_, '_>,
    id: usize,
    depth: usize,
    visit: &mut impl FnMut(usize, bool, usize) -> bool,
) -> bool {
    if depth > MAX_DEPTH {
        layout.fail(id, "formatting participant depth bound exceeded");
        return false;
    }
    for index in 0..layout.document.nodes[id].children.len() {
        let child = layout.document.nodes[id].children[index];
        if layout.budget == 0 {
            layout.fail(child, "formatting participant work budget exhausted");
            return false;
        }
        if !layout.spend(depth) {
            return false;
        }
        let style = &layout.styles[child];
        if style.display == Display::None {
            continue;
        }
        let positioned = matches!(style.layout.position, Position::Absolute | Position::Fixed);
        let node = &layout.document.nodes[child];
        if !positioned && style.display == Display::Contents && node.tag != "#text" {
            if !participants(layout, child, depth + 1, visit) {
                return false;
            }
        } else if !visit(child, positioned, node.text.len()) {
            layout.fail(id, "formatting participant count bound exceeded");
            return false;
        }
    }
    true
}

// A collapsed, positioned or whitespace-only child cannot supply an
// inline flex baseline. Reuse the budgeted display:contents traversal.
pub(super) fn has_baseline_item(layout: &mut Layout<'_, '_>, id: usize, depth: usize) -> bool {
    let styles = layout.styles.clone();
    let nodes = &layout.document.nodes;
    let mut found = false;
    let mut count = 0;
    participants(layout, id, depth, &mut |child, positioned, _| {
        count += usize::from(!positioned);
        if !found && !positioned {
            found = if nodes[child].tag == "#text" {
                nodes[child].text.chars().any(|ch| !is_css_space(ch))
            } else {
                styles[child].visibility != Visibility::Collapse
            };
        }
        count <= MAX_ITEMS
    }) && found
}

/// Compute this formatting root's content box. The caller owns its outer box,
/// positioning and overflow. Nested contexts reenter via Mg's measurement APIs.
pub(super) fn run<const EMIT: bool>(
    layout: &mut Layout<'_, '_>,
    id: usize,
    x: f32,
    y: f32,
    width: AvailableSpace,
    height: impl Into<super::FormatHeight>,
    depth: usize,
) -> Option<Size<f32>> {
    let result = run_inner::<EMIT>(layout, id, x, y, width, height.into(), depth);
    if result.is_none() {
        layout.fail(id, "formatting admission or measurement rejected");
    }
    result
}

fn run_inner<const EMIT: bool>(
    layout: &mut Layout<'_, '_>,
    id: usize,
    x: f32,
    y: f32,
    width: AvailableSpace,
    bounds: super::FormatHeight,
    depth: usize,
) -> Option<Size<f32>> {
    let constraint = bounds.content;
    let height = constraint.definite;
    if layout.exhausted
        || !layout.spend(depth)
        || width.into_option().is_some_and(|value| !dimension(value))
        || height.is_some_and(|height| !dimension(height))
        || !x.is_finite()
        || !y.is_finite()
        || x.abs() > MAX_EXTENT
        || y.abs() > MAX_EXTENT
        || !super::is_format(layout.styles[id].display)
    {
        return None;
    }
    if let Err(reason) = StyleView::root_content(&layout.styles[id]).validate() {
        layout.fail(id, reason);
        return None;
    }
    let mut count = 0usize;
    let mut text_bytes = 0usize;
    if !participants(layout, id, depth + 1, &mut |_, positioned, bytes| {
        count += usize::from(!positioned);
        text_bytes = text_bytes.saturating_add(bytes);
        count <= MAX_ITEMS
    }) {
        return None;
    }
    // Tokens and the active wrapped line may each grow geometrically. Charge
    // metadata, word allocations and shaping scratch conservatively per byte.
    let text_charge = text_bytes.checked_mul(4 * std::mem::size_of::<Token>() + 64)?;
    let charge = (count + 1)
        .checked_mul(ITEM_SCRATCH)?
        .checked_add(text_charge)?;
    let total = layout.format_scratch.checked_add(charge)?;
    if total > MAX_SCRATCH {
        layout.fail(id, "formatting live scratch bound exceeded");
        return None;
    }
    layout.format_scratch = total;
    // ComputeSize omits the final item positions and root baseline.
    // Request them during measurement for inline flex baselines and
    // definite-width row flex items with table grid constraints.
    // All writes to the scene remain gated independently by EMIT.
    let flex = matches!(
        layout.styles[id].display,
        Display::Flex | Display::InlineFlex
    );
    let export_baseline = flex
        && width.into_option().is_some()
        && layout.inline_baseline.is_some_and(|(owner, _)| owner == id);
    let mut adapter = Adapter {
        export_baseline,
        has_item_baseline: false,
        layout,
        slots: Vec::new(),
        sources: Vec::new(),
        depth,
        charge,
        parent_size: (width.into_option(), height),
        invalid: Cell::new(false),
    };
    adapter.sources.reserve_exact(count);
    // Out-of-flow boxes separate adjacent text runs but consume no
    // flex/grid track, item or gap. Hidden nodes generate no box.
    let mut split = false;
    if !participants(adapter.layout, id, depth + 1, &mut |node, positioned, _| {
        if positioned {
            split = true;
        } else {
            adapter.sources.push(Source {
                node,
                split_before: std::mem::take(&mut split),
            });
        }
        true
    }) {
        return None;
    }
    adapter.slots.reserve_exact(count + 1);
    let mut root = Slot::new(id, Kind::Root);
    let style = &adapter.layout.styles[id];
    // A maximum can break lines without making the main size definite for
    // percentage descendants. Never apply that limit to a min-content query.
    if height.is_none() && width != AvailableSpace::MinContent && super::wraps_columns(style) {
        root.measured.max_height = constraint
            .maximum
            .or_else(|| adapter.layout.intrinsic_height(id, 0., None).maximum);
    }
    if bounds.minimum.is_some() || bounds.maximum.is_some() {
        root.measured.min_height = bounds.minimum;
        root.measured.max_height = root.measured.max_height.or(bounds.maximum);
    }
    adapter.slots.push(root);
    let mut index = 0;
    while index < adapter.sources.len() {
        let node = adapter.sources[index].node;
        if adapter.layout.document.nodes[node].tag == "#text" {
            let start = index;
            let mut visible = false;
            while index < adapter.sources.len()
                && (index == start || !adapter.sources[index].split_before)
                && adapter.layout.document.nodes[adapter.sources[index].node].tag == "#text"
            {
                visible |= adapter.layout.document.nodes[adapter.sources[index].node]
                    .text
                    .chars()
                    .any(|ch| !is_css_space(ch));
                index += 1;
            }
            // CSS suppresses an anonymous item containing only collapsible space.
            if visible {
                adapter
                    .slots
                    .push(Slot::new(id, Kind::Anonymous { start, end: index }));
            }
        } else {
            adapter.slots.push(Slot::new(node, Kind::Element));
            index += 1;
        }
    }
    adapter.slots[1..].sort_by_key(|slot| match slot.kind {
        Kind::Element => adapter.layout.styles[slot.node].layout.order,
        _ => 0,
    });
    let row = adapter.view(0).container_is_row;
    let single_line = style.layout.flex_wrap == FlexWrap::NoWrap;
    // Stretch falls back to flex-start on overflowing lines.
    // Space-between has a safe fallback, even for one reversed line.
    let reversed_stretch = style.layout.flex_wrap == FlexWrap::WrapReverse
        && matches!(
            style.layout.align_content.keyword,
            AlignKeyword::Auto | AlignKeyword::Normal | AlignKeyword::Stretch
        );
    let mut has_last = false;
    let mut check_tables = false;
    for index in 1..adapter.slots.len() {
        let node = adapter.slots[index].node;
        if matches!(adapter.slots[index].kind, Kind::Element) {
            let table = flex && adapter.slots[index].grid_table(adapter.layout);
            let caption_column = table
                && !row
                && width.into_option().is_some()
                && !adapter.layout.table(node).captions.is_empty();
            let style = &adapter.layout.styles[node];
            let image_ratio_needed = adapter.image(node)
                && (style.width == Length::Auto || style.height == Length::Auto);
            if image_ratio_needed {
                let size = adapter.natural(index)?;
                if size.width > 0. && size.height > 0. {
                    adapter.slots[index].ratio = Some(size.width / size.height);
                }
            }
            let style = &adapter.layout.styles[node];
            let item = &style.layout;
            if item.align_self == Alignment::new(AlignKeyword::LastBaseline)
                && flex
                && row
                && single_line
                && height.is_some()
                && !export_baseline
                && style.display == Display::Block
                && item.position == Position::Static
                && item.overflow == [Overflow::Visible; 2]
                && style.visibility == Visibility::Visible
                && style.margin[0] != Length::Auto
                && style.margin[2] != Length::Auto
                && !adapter.layout.is_replaced(node)
            {
                let units = Adapter::last_line_work(adapter.layout, node, depth + 1)?;
                let cost = units.checked_mul(4 * std::mem::size_of::<Token>() + 64)?;
                if adapter.layout.format_scratch.checked_add(cost)? > MAX_SCRATCH {
                    adapter
                        .layout
                        .fail(node, "last baseline scratch bound exceeded");
                    return None;
                }
                adapter.slots[index].measured.last_baseline = Some(0.);
                has_last = true;
            }
            let style = &adapter.layout.styles[node];
            let item = &style.layout;
            let border_box = item.box_sizing == BoxSizing::BorderBox;
            let (min_width, min_height) = (style.min_width, style.min_height);
            // A flexed table cannot shrink past its grid's minimum, even
            // when the author supplies a smaller minimum for the wrapper.
            check_tables |= caption_column || (table && row && width.into_option().is_some());
            // For auto widths, transfer the minimum in the sizing box.
            // Preserve a wider content floor. Taffy then adds padding and
            // borders once, instead of scaling them through the ratio.
            let floor = if flex
                && row
                && !border_box
                && style.width == Length::Auto
                && let Some(ratio) = row_height_ratio(style)
                && let Some(min) = super::height_length(min_height, adapter.parent_size.1)
                && !adapter.layout.is_replaced(node)
            {
                let mut cross = min;
                if single_line
                    && height.is_some()
                    && let Some(w) = width.into_option()
                {
                    let edges = adapter.layout.edges(node, w);
                    cross = adapter.row_height(node, edges).definite.unwrap_or(min);
                }
                let max = super::height_length(style.max_height, adapter.parent_size.1)
                    .unwrap_or(f32::INFINITY)
                    .max(min);
                let cap =
                    definite_width(style.max_width, width.into_option()).unwrap_or(f32::INFINITY);
                Some((cross * ratio, cap.min(max * ratio)))
            } else {
                None
            };
            let min_w = item
                .min_width_intrinsic
                .or((table || floor.is_some()).then_some(IntrinsicSize::MinContent));
            let min_h = item.min_height_intrinsic.is_some() || (table && !row && !caption_column);
            let max_h = item.max_height_intrinsic.is_some();
            let max_width = item.max_width_intrinsic.or_else(|| {
                item.max_width_fit_content
                    .then_some(IntrinsicSize::FitContent)
            });
            for (minimum, keyword) in [(true, min_w), (false, max_width)] {
                let Some(keyword) = keyword else { continue };
                if keyword == IntrinsicSize::FitContent && !flex {
                    let reason = if minimum {
                        "fit-content min-width on a grid item requires its resolved grid-area width"
                    } else {
                        "fit-content max-width on a grid item requires its resolved grid-area width"
                    };
                    adapter.layout.fail(node, reason);
                    return None;
                }
                let basis = width.into_option().unwrap_or(0.);
                let (margin, padding) = adapter.layout.edges(node, basis);
                let edges = padding[1] + padding[3];
                let intrinsic = if keyword == IntrinsicSize::FitContent
                    && adapter.layout.is_replaced(node)
                {
                    adapter
                        .layout
                        .measure_fit_content_intrinsic(node, basis, height, depth + 1)?
                } else {
                    let view = adapter.view(index);
                    let wrap_height = super::ContentHeight::resolve(
                        view.style,
                        padding,
                        height,
                        view.preferred_height(),
                    );
                    adapter
                        .layout
                        .measure_intrinsic_at(node, depth + 1, wrap_height)?
                };
                let content = match (keyword, width) {
                    (IntrinsicSize::FitContent, AvailableSpace::MinContent) => intrinsic.min,
                    (IntrinsicSize::FitContent, AvailableSpace::MaxContent) => intrinsic.max,
                    _ => intrinsic.width(keyword, (basis - margin[1] - margin[3] - edges).max(0.)),
                };
                let mut value = content + if border_box { edges } else { 0. };
                if minimum && let Some((size, cap)) = floor {
                    value = value.max(size).min(cap);
                }
                if minimum && table {
                    value = value.max(min_width.resolve(basis).unwrap_or_default());
                }
                if !dimension(value) {
                    adapter.layout.fail(
                        node,
                        if minimum {
                            "formatting intrinsic minimum is outside finite extent"
                        } else {
                            "formatting intrinsic maximum is outside finite extent"
                        },
                    );
                    return None;
                }
                if minimum {
                    adapter.slots[index].measured.min_width = Some(value);
                } else {
                    adapter.slots[index].measured.max_width = Some(value);
                }
            }
            if min_h || max_h {
                let basis_w = width.into_option().unwrap_or(0.0);
                let (margin, padding) = adapter.layout.edges(node, basis_w);
                let v_edges = padding[0] + padding[2];
                let h_edges = padding[1] + padding[3];
                let style = &adapter.layout.styles[node];
                let own_w = definite_width(style.width, width.into_option())
                    .map(|w| (w - if border_box { h_edges } else { 0. }).max(0.));
                let content_h = if adapter.layout.is_replaced(node) {
                    let natural = adapter.natural(index)?;
                    if let Some(cw) = own_w
                        && natural.width > 0.0
                        && adapter.image(node)
                    {
                        cw * natural.height / natural.width
                    } else {
                        natural.height
                    }
                } else {
                    let measure_w = if let Some(w) = own_w {
                        w
                    } else {
                        let intr = adapter.layout.measure_content_intrinsic(node, depth + 1)?;
                        contribution(
                            intr,
                            width.map_definite_value(|w| w - margin[1] - margin[3] - h_edges),
                        )
                    };
                    let grid_height = if table {
                        adapter
                            .layout
                            .intrinsic_height(node, basis_w, height)
                            .definite
                    } else {
                        None
                    };
                    adapter.layout.measure_content_height(
                        node,
                        measure_w,
                        grid_height,
                        depth + 1,
                    )?
                };
                let mut box_h = content_h + if border_box { v_edges } else { 0. };
                if table {
                    box_h = box_h.max(super::height_length(min_height, height).unwrap_or_default());
                }
                if !dimension(box_h) {
                    adapter.layout.fail(
                        node,
                        "formatting intrinsic height bound is outside finite extent",
                    );
                    return None;
                }
                if min_h {
                    adapter.slots[index].measured.min_height = Some(box_h);
                }
                if max_h {
                    adapter.slots[index].measured.max_height = Some(box_h);
                }
            }
        }
        if flex && adapter.slots[index].ratio.is_some() {
            adapter.measure_image_minimum(index, row);
        }
        if let Err(reason) = adapter.view(index).validate() {
            adapter.layout.fail(node, reason);
            return None;
        }
        if flex
            && (single_line || reversed_stretch)
            && matches!(adapter.slots[index].kind, Kind::Element)
        {
            if row && single_line {
                adapter.measure_row_item(index, width)?;
            }
            adapter.measure_cross_edges(index, row);
        }
    }
    let column_baseline = adapter.prepare_column_baseline(height)?;
    let input = LayoutInput {
        run_mode: if EMIT || export_baseline || check_tables {
            RunMode::PerformLayout
        } else {
            RunMode::ComputeSize
        },
        sizing_mode: SizingMode::InherentSize,
        axis: RequestedAxis::Both,
        known_dimensions: Size {
            width: width.into_option(),
            height,
        },
        known_dimensions_are_definite: Size {
            width: true,
            height: true,
        },
        parent_size: Size {
            width: width.into_option(),
            height,
        },
        available_space: Size {
            width,
            height: height.map_or(AvailableSpace::MaxContent, AvailableSpace::Definite),
        },
        vertical_margins_are_collapsible: Line::FALSE,
    };
    let collapsed = |slot: &Slot, layout: &Layout<'_, '_>| {
        matches!(slot.kind, Kind::Element)
            && layout.styles[slot.node].visibility == Visibility::Collapse
    };
    let has_collapsed_flex = flex
        && adapter.slots[1..]
            .iter()
            .any(|slot| collapsed(slot, adapter.layout));
    let mut output = adapter.place(input, check_tables)?;
    if adapter.failed() || !valid_size(output.size) {
        adapter
            .layout
            .fail(id, "formatting result is failed or outside finite extent");
        return None;
    }
    if has_collapsed_flex {
        // CSS Flexbox 1 §4.4: collapsed flex items leave a cross-size strut and
        // are removed from main-axis layout and rendering.
        let strut_size = output.size;
        let is_col = !row;
        let mut max_item_cross = 0.0_f32;
        for slot in &adapter.slots[1..] {
            if collapsed(slot, adapter.layout) {
                let g = slot.geometry;
                let item_cross = if is_col {
                    g.size.width + g.margin.left + g.margin.right
                } else {
                    g.size.height + g.margin.top + g.margin.bottom
                };
                if item_cross.is_finite() {
                    max_item_cross = max_item_cross.max(item_cross);
                }
            }
        }
        adapter
            .slots
            .retain(|slot| !collapsed(slot, adapter.layout));
        // The strut includes the original grid. With the collapsed items
        // removed, wrapping can change, so discard width-dependent floors.
        for slot in &mut adapter.slots[1..] {
            if let Some(table) = slot.table_placement.take() {
                slot.measured.min_height = table.prior_minimum;
                slot.measured.caption_height = 0.;
            }
        }
        adapter.clear_placement();
        let mut input2 = input;
        if single_line {
            if is_col && input2.known_dimensions.width.is_none() {
                input2.known_dimensions.width = Some(strut_size.width);
                input2.known_dimensions_are_definite.width = true;
            } else if !is_col && input2.known_dimensions.height.is_none() {
                input2.known_dimensions.height = Some(strut_size.height);
                input2.known_dimensions_are_definite.height = true;
            }
        }
        output = adapter.place(input2, check_tables)?;
        if is_col && input.known_dimensions.width.is_none() {
            output.size.width = output.size.width.max(if single_line {
                strut_size.width
            } else {
                max_item_cross
            });
        } else if !is_col && input.known_dimensions.height.is_none() {
            output.size.height = output.size.height.max(if single_line {
                strut_size.height
            } else {
                max_item_cross
            });
        }
        if adapter.failed() || !valid_size(output.size) {
            adapter.layout.fail(
                id,
                "formatting collapsed result is failed or outside finite extent",
            );
            return None;
        }
    }
    if EMIT {
        if column_baseline {
            adapter.align_column_baseline(width.into_option())?;
        }
        let group = if has_last {
            adapter.align_last_baselines()?
        } else {
            0.
        };
        // Validate every final allocation before the first paint operation.
        for slot in &mut adapter.slots[1..] {
            if let Some(offset) = slot.measured.last_baseline {
                slot.geometry.location.y = group - offset;
            }
            if slot.invalid_geometry(x, y) {
                adapter.layout.fail(
                    slot.node,
                    "formatting final item geometry is missing or outside finite extent",
                );
                return None;
            }
        }
        for index in 1..adapter.slots.len() {
            if !adapter.layout.spend(depth + 1) {
                return None;
            }
            let geometry = adapter.slots[index].geometry;
            let rect = Rect {
                x: x + geometry.location.x,
                y: y + geometry.location.y,
                w: geometry.size.width,
                h: geometry.size.height,
            };
            match adapter.slots[index].kind {
                Kind::Element => {
                    let p = geometry.padding;
                    let b = geometry.border;
                    adapter.layout.paint_allocated(
                        adapter.slots[index].node,
                        rect,
                        [
                            p.top + b.top,
                            p.right + b.right,
                            p.bottom + b.bottom,
                            p.left + b.left,
                        ],
                        adapter.item_height(
                            index,
                            adapter.slots[index]
                                .definite_height
                                .then_some((rect.h - p.top - b.top - p.bottom - b.bottom).max(0.0)),
                        ),
                        depth + 1,
                    );
                }
                Kind::Anonymous { .. } => {
                    let tokens = adapter.anonymous_tokens(index)?;
                    let saved_floats = (
                        std::mem::take(&mut adapter.layout.floats),
                        std::mem::replace(&mut adapter.layout.last_float_top, rect.y),
                    );
                    adapter.layout.flow_tokens::<true>(
                        id,
                        rect.x,
                        rect.y,
                        rect.w,
                        adapter.slots[index].definite_height.then_some(rect.h),
                        tokens,
                        depth + 1,
                    );
                    adapter.layout.floats = saved_floats.0;
                    adapter.layout.last_float_top = saved_floats.1;
                }
                Kind::Root => unreachable!(),
            }
            if adapter.failed() {
                return None;
            }
        }
    }
    if export_baseline {
        // Anonymous item flow has the container's id. Only the final
        // startmost line selected by Taffy can supply this baseline.
        let offset = output
            .baselines
            .first
            .filter(|_| {
                let style = &adapter.layout.styles[id];
                adapter.has_item_baseline
                    || (super::flex_item_metrics(style)
                        && (style.layout.flex_wrap != FlexWrap::NoWrap
                            || adapter.layout.font_baseline))
            })
            .map(|baseline| y + baseline);
        adapter.layout.inline_baseline = Some((id, offset));
    }
    Some(output.size)
}

// Keep intrinsic keywords distinct from auto and leave scrollable
// and explicit main-axis minimums to the flex item sizing algorithm.
fn row_height_ratio(style: &ComputedStyle) -> Option<f32> {
    let l = &style.layout;
    let ratio = l.aspect_ratio?;
    (style.height == Length::Auto
        && !super::is_table(style.display)
        && style.min_width == Length::Auto
        && l.min_width_intrinsic.is_none()
        && l.max_width_intrinsic.is_none()
        && !l.max_width_fit_content
        && l.width_intrinsic.is_none()
        && l.height_intrinsic.is_none()
        && l.min_height_intrinsic.is_none()
        && l.max_height_intrinsic.is_none()
        && matches!(l.overflow[0], Overflow::Visible | Overflow::Clip))
    .then_some(ratio)
}

impl Adapter<'_, '_, '_> {
    fn spend_callback(&mut self, id: NodeId) -> bool {
        let node = self.slots[usize::from(id)].node;
        if self.depth + 1 > MAX_DEPTH {
            self.layout
                .fail(node, "formatting callback depth bound exceeded");
            return false;
        }
        if self.layout.budget == 0 {
            self.layout
                .fail(node, "formatting callback work budget exhausted");
            return false;
        }
        self.layout.spend(self.depth + 1)
    }

    fn failed(&self) -> bool {
        self.layout.exhausted || self.invalid.get()
    }

    fn view(&self, index: usize) -> StyleView<'_> {
        let slot = &self.slots[index];
        let style = &self.layout.styles[slot.node];
        let root_style = &self.layout.styles[self.slots[0].node];
        let is_flex = matches!(root_style.display, Display::Flex | Display::InlineFlex);
        let is_row = !is_flex
            || matches!(
                root_style.layout.flex_direction,
                FlexDirection::Row | FlexDirection::RowReverse
            );
        let mut view = match slot.kind {
            Kind::Root => StyleView::root_content(style),
            Kind::Anonymous { .. } => StyleView::anonymous(style),
            Kind::Element => StyleView::item(style, slot.ratio),
        };
        // Taffy transfers a stretch allocation as a border box. Supply
        // the definite content height before applying a content-box ratio.
        if is_flex
            && is_row
            && matches!(slot.kind, Kind::Element)
            && root_style.layout.flex_wrap == FlexWrap::NoWrap
            && style.layout.aspect_ratio.is_some()
            && style.layout.box_sizing == BoxSizing::ContentBox
            && style.height == Length::Auto
            && self.parent_size.1.is_some()
        {
            let edges = self
                .layout
                .edges(slot.node, self.parent_size.0.unwrap_or(0.));
            view.stretched_height = self.row_height(slot.node, edges).definite;
        }
        view.measured = slot.measured;
        view.with_parent_size(self.parent_size.0, self.parent_size.1, is_row, is_flex)
    }

    fn anonymous_tokens(&mut self, index: usize) -> Option<Vec<Token>> {
        let Kind::Anonymous { start, end } = self.slots[index].kind else {
            return None;
        };
        let mut tokens = Vec::new();
        for source in start..end {
            self.layout
                .tokens(self.sources[source].node, &mut tokens, self.depth + 1);
        }
        (!self.failed()).then_some(tokens)
    }

    fn anonymous_intrinsic(&mut self, index: usize) -> Option<Intrinsic> {
        let tokens = self.anonymous_tokens(index)?;
        let mut min = 0.0f32;
        let mut word_run = 0.0f32;
        let mut max = 0.0f32;
        let mut space = 0.0;
        let mut any_word = false;
        for token in tokens {
            match token {
                Token::Word { width, .. } => {
                    word_run += width;
                    min = min.max(word_run);
                    max += space + width;
                    space = 0.0;
                    any_word = true;
                }
                Token::Space { width, .. } if any_word => {
                    space = width;
                    word_run = 0.0;
                }
                Token::Space { .. } => {}
                _ => return None,
            }
        }
        if matches!(
            self.layout.styles[self.slots[0].node].white_space,
            WhiteSpace::NoWrap | WhiteSpace::Pre
        ) {
            min = max;
        }
        (dimension(min) && dimension(max)).then_some(Intrinsic {
            min,
            max,
            ..Intrinsic::default()
        })
    }

    // Charge each text run, break and inline edge before tokenization.
    // One temporary line is built at a time. Atomic descendants cannot
    // start a nested formatting context during this probe.
    fn last_line_work(layout: &mut Layout<'_, '_>, id: usize, depth: usize) -> Option<usize> {
        if !layout.spend(depth) {
            return None;
        }
        if layout.styles[id].display == Display::None {
            return Some(0);
        }
        let node = &layout.document.nodes[id];
        if matches!(node.tag.as_str(), "details" | "summary") {
            layout.fail(id, "last baseline on a disclosure box is not implemented");
            return None;
        }
        let mut n = node.text.len().checked_add(2)?;
        for &child in &node.children {
            let style = &layout.styles[child];
            if !matches!(
                style.display,
                Display::None | Display::Inline | Display::Contents
            ) && layout.document.nodes[child].tag != "#text"
            {
                layout.fail(child, "last baseline requires inline text");
                return None;
            }
            n = n.checked_add(Self::last_line_work(layout, child, depth + 1)?)?;
        }
        Some(n)
    }

    // A definite-height, single-line row needs no cross-size feedback.
    // Start each member at flex-end. The earliest last baseline is the
    // furthest down the entire group can go without moving any end edge.
    fn align_last_baselines(&mut self) -> Option<f32> {
        let mut group = f32::INFINITY;
        let layout = &mut self.layout;
        for slot in &mut self.slots[1..] {
            if !layout.spend(self.depth + 1) {
                return None;
            }
            if slot.measured.last_baseline.is_none() {
                continue;
            }
            if slot.invalid_geometry(0., 0.) {
                return None;
            }
            let id = slot.node;
            let g = slot.geometry;
            let (p, b) = (g.padding, g.border);
            let width = (g.size.width - p.left - b.left - p.right - b.right).max(0.);
            let mut tokens = Vec::new();
            for &child in &layout.document.nodes[id].children {
                layout.tokens(child, &mut tokens, self.depth + 3);
            }
            if layout.exhausted
                || tokens.len() >= super::MAX_OPS
                || tokens.iter().any(|t| {
                    !matches!(
                        t,
                        Token::Word { .. } | Token::Space { .. } | Token::Break(_) | Token::Gap(_)
                    )
                })
            {
                layout.fail(id, "last baseline requires inline text");
                return None;
            }
            // Height-only caches do not identify the last line at the
            // allocated width. Use the same inline formatting as paint.
            let saved = layout.inline_baseline.replace((id, None));
            let floats = std::mem::take(&mut layout.floats);
            let h = layout.flow_tokens::<false>(id, 0., 0., width, None, tokens, self.depth + 2);
            layout.floats = floats;
            let last = std::mem::replace(&mut layout.inline_baseline, saved)?.1;
            let offset = if last.is_none() && h > 0. {
                let lh = layout.line_height(id);
                let (leading, _, shift) = layout.text_fragment(id, lh, layout.font_baseline);
                h - lh + layout.styles[id].font_size + leading
                    - if layout.font_baseline { shift } else { 0. }
            } else if let Some(offset) = last {
                offset
            } else {
                layout.fail(id, "last baseline requires a text line");
                return None;
            };
            let baseline = p.top + b.top + offset;
            slot.measured.last_baseline = Some(baseline);
            group = group.min(g.location.y + baseline);
        }
        (!layout.exhausted && group.is_finite()).then_some(group)
    }

    fn item_baseline(&mut self, index: usize, size: Size<f32>, export: bool) -> Option<f32> {
        let slot = &self.slots[index];
        let node = slot.node;
        let depth = self.depth + 1;
        match slot.kind {
            Kind::Element
                if export
                    && matches!(
                        self.layout.styles[node].display,
                        Display::Flex | Display::InlineFlex
                    ) =>
            {
                // A nested row can select a later, baseline-aligned item.
                // Use the same allocated content box as the final paint pass.
                let p = self.layout.edges(node, self.parent_size.0.unwrap_or(0.)).1;
                let w = (size.width - p[1] - p[3]).max(0.);
                let h = slot
                    .definite_height
                    .then_some((size.height - p[0] - p[2]).max(0.));
                let height = self.item_height(index, h).allocated(
                    &self.layout.styles[node],
                    (size.height - p[0] - p[2]).max(0.),
                );
                let saved = self.layout.inline_baseline.replace((node, None));
                let result = run::<false>(
                    self.layout,
                    node,
                    0.,
                    p[0],
                    AvailableSpace::Definite(w),
                    height,
                    depth,
                );
                let nested = std::mem::replace(&mut self.layout.inline_baseline, saved);
                result?;
                nested?.1
            }
            Kind::Element => self.layout.first_baseline(node, size.width, depth, export),
            Kind::Anonymous { start, end } => self.sources[start..end].iter().find_map(|source| {
                self.layout
                    .first_baseline(source.node, size.width, depth, export)
            }),
            Kind::Root => None,
        }
    }

    // Carry the resolved maximum into both nested measurement and paint.
    fn item_height(&self, index: usize, definite: Option<f32>) -> super::ContentHeight {
        let id = self.slots[index].node;
        let style = &self.layout.styles[id];
        if definite.is_some() || !super::wraps_columns(style) {
            return definite.into();
        }
        let padding = self.layout.edges(id, self.parent_size.0.unwrap_or(0.)).1;
        super::ContentHeight::resolve(style, padding, self.parent_size.1, Length::Auto)
    }

    fn intrinsic(
        &mut self,
        index: usize,
        content_height: super::ContentHeight,
    ) -> Option<Intrinsic> {
        match self.slots[index].kind {
            Kind::Anonymous { .. } => self.anonymous_intrinsic(index),
            Kind::Element => self.layout.measure_intrinsic_at(
                self.slots[index].node,
                self.depth + 1,
                content_height,
            ),
            Kind::Root => None,
        }
    }

    // In a single-line row the stretched cross size is definite for
    // percentage children. Resolve limits in the item's own sizing box.
    fn row_height(&self, node: usize, (m, p): ([f32; 4], [f32; 4])) -> super::ContentHeight {
        let s = &self.layout.styles[node];
        let parent = self.parent_size.1;
        let mut height = s.height;
        if let Some(h) = parent
            && height == Length::Auto
            && s.layout.height_intrinsic.is_none()
            && s.margin[0] != Length::Auto
            && s.margin[2] != Length::Auto
            && matches!(
                item_alignment(&self.layout.styles[self.slots[0].node], s).keyword,
                AlignKeyword::Normal | AlignKeyword::Stretch
            )
        {
            let edges = if s.layout.box_sizing == BoxSizing::ContentBox {
                p[0] + p[2]
            } else {
                0.
            };
            height = Length::Px((h - m[0] - m[2] - edges).max(0.));
        }
        super::ContentHeight::resolve(s, p, parent, height)
    }

    // A stretched cross size cannot go below the border and padding,
    // even when margins alone exceed the line. Supply that minimum
    // in the item's sizing box before Taffy positions it.
    fn measure_cross_edges(&mut self, index: usize, row: bool) {
        let node = self.slots[index].node;
        let s = &self.layout.styles[node];
        let parent = &self.layout.styles[self.slots[0].node];
        let i = usize::from(!row);
        let stretch = matches!(
            item_alignment(parent, s).keyword,
            AlignKeyword::Normal | AlignKeyword::Stretch
        ) && s.margin[i] != Length::Auto
            && s.margin[i + 2] != Length::Auto;
        let reverse = parent.layout.flex_wrap == FlexWrap::WrapReverse;
        if !stretch && !reverse {
            return;
        }
        let Some(width) = self.parent_size.0 else {
            return;
        };
        let item = self.view(index);
        let size = item.size();
        let max = item.max_size();
        let m = &mut self.slots[index].measured;
        let (cross, minimum, measured, basis) = if row {
            (
                size.height,
                s.min_height,
                &mut m.min_height,
                self.parent_size.1,
            )
        } else {
            (
                size.width,
                s.min_width,
                &mut m.min_width,
                self.parent_size.0,
            )
        };
        let reserve = stretch && cross.is_auto() && measured.is_none();
        if !reserve && !reverse {
            return;
        }
        let (margin, padding) = self.layout.edges(node, width);
        let edges = padding[i] + padding[i + 2];
        let border_box = s.layout.box_sizing == BoxSizing::BorderBox;
        let floor = if border_box { edges } else { 0. };
        let resolved = measured.or_else(|| basis.and_then(|value| minimum.resolve(value)));
        if reserve && (minimum == Length::Auto || resolved.is_some_and(|v| v < floor)) {
            *measured = Some(floor);
        }
        if reverse && let Some(available) = basis {
            // One item whose outer cross size cannot fit leaves no extra
            // space for aligning lines. Do not guess an intrinsic size.
            let maximum = if row { max.height } else { max.width };
            let length = cross.maybe_resolve(basis, |_, _| 0.).unwrap_or(0.);
            let limit = maximum.maybe_resolve(basis, |_, _| 0.).unwrap_or(length);
            let inner = length.min(limit).max(resolved.unwrap_or(0.)).max(floor);
            m.cross_overflow = inner + (edges - floor) + margin[i] + margin[i + 2] > available;
        }
    }

    // Flexbox §9.9.3. Taffy's measured path can lose a basis clamp and
    // its fixed path can apply it after max-width. Supply a fixed contribution
    // in the item's sizing box for this intrinsic pass only. Taffy adds margins.
    fn measure_row_item(&mut self, index: usize, width: AvailableSpace) -> Option<()> {
        let node = self.slots[index].node;
        let style = &self.layout.styles[node];
        let l = &style.layout;
        let FlexBasis::Length(Length::Px(basis)) = l.flex_basis else {
            return Some(());
        };
        let (grow, shrink) = (l.flex_grow > 0., l.flex_shrink > 0.);
        if (grow && shrink)
            || l.width_intrinsic.is_some()
            || l.aspect_ratio.is_some()
            || self.layout.is_replaced(node)
            || super::is_table(style.display)
            || [style.width, style.min_width, style.max_width]
                .iter()
                .any(|v| !matches!(v, Length::Auto | Length::Px(_)))
        {
            return Some(());
        }
        let edges = self.layout.edges(node, width.into_option().unwrap_or(0.));
        let horizontal = edges.1[1] + edges.1[3];
        let inset = if l.box_sizing == BoxSizing::BorderBox {
            horizontal
        } else {
            0.
        };
        let m = self.slots[index].measured;
        let preferred = style.width.resolve(0.);
        let maximum = m
            .max_width
            .or(style.max_width.resolve(0.))
            .unwrap_or(f32::INFINITY);
        let scroll = !matches!(l.overflow[0], Overflow::Visible | Overflow::Clip);
        let minimum = m
            .min_width
            .or(style.min_width.resolve(0.))
            .or(scroll.then_some(0.));

        // Reserve the item's own edges before distributing negative free
        // space. Otherwise the leaf can grow after siblings have been sized.
        if width.into_option().is_some() {
            if horizontal > 0. {
                self.slots[index].measured.min_width = minimum.map(|v| v.max(inset));
            }
            return Some(());
        }

        // Only a content-based automatic minimum can require a measurement
        // when neither flex factor can move the item away from its basis.
        let (mut size, minimum) = if !grow
            && !shrink
            && let Some(min) = minimum
        {
            (basis, min)
        } else {
            let intrinsic = self.intrinsic(index, self.row_height(node, edges))?;
            let content = contribution(intrinsic, width);
            let auto_min = (intrinsic.min + inset)
                .min(preferred.unwrap_or(maximum))
                .min(maximum);
            (
                (content + inset).max(preferred.unwrap_or(0.)),
                minimum.unwrap_or(auto_min),
            )
        };
        if !grow {
            size = size.min(basis);
        }
        if !shrink {
            size = size.max(basis);
        }
        let size = size.min(maximum).max(minimum).max(inset);
        if !dimension(size) {
            self.layout
                .fail(node, "flex row contribution is outside finite extent");
            return None;
        }
        let m = &mut self.slots[index].measured;
        m.min_width = Some(size);
        m.max_width = Some(size);
        // A zero inner basis would discard a negative margin in Taffy's
        // shrink calculation. Otherwise avoid a lossy flex-fraction round trip.
        let (margin, _) = edges;
        let keep = shrink && size == inset && margin[1] + margin[3] < 0.;
        m.row_basis = Some(if keep { basis } else { size });
        Some(())
    }

    // Flexbox §4.5. Transfer a constrained natural content size. Taffy's
    // eager ratio would transfer the preferred main size back to the cross
    // axis before flexing, sometimes including the border and padding.
    fn measure_image_minimum(&mut self, index: usize, row: bool) {
        let slot = &self.slots[index];
        let Some(natural) = slot.natural else { return };
        let s = &self.layout.styles[slot.node];
        let l = &s.layout;
        let (main, min_main, max_main, cross, min_cross, max_cross) = if row {
            (
                s.width,
                s.min_width,
                s.max_width,
                s.height,
                s.min_height,
                s.max_height,
            )
        } else {
            (
                s.height,
                s.min_height,
                s.max_height,
                s.width,
                s.min_width,
                s.max_width,
            )
        };
        if cross != Length::Auto
            || l.aspect_ratio.is_some()
            || l.width_intrinsic.is_some()
            || l.height_intrinsic.is_some()
            || l.min_width_intrinsic.is_some()
            || l.min_height_intrinsic.is_some()
            || l.max_width_intrinsic.is_some()
            || l.max_height_intrinsic.is_some()
            || l.max_width_fit_content
        {
            return;
        }
        if min_cross == Length::Auto && max_cross == Length::Auto {
            // CSS Sizing §5.1. An inline SVG's viewBox supplies a ratio,
            // not natural dimensions. In a definite row its max-content
            // width fills the available space and its minimum is zero.
            if row
                && main == Length::Auto
                && let Some(width) = self.parent_size.0
                && self.layout.document.nodes[slot.node].tag == "svg"
                && self.layout.is_aspect_ratio_only_svg(slot.node)
            {
                let content = self.available_width(slot.node, width);
                let m = &mut self.slots[index].measured;
                m.image_content_width = Some(content);
                if min_main == Length::Auto {
                    m.min_width = Some(0.);
                }
            }
            return;
        }
        if ![main, min_main, max_main, min_cross, max_cross]
            .iter()
            .all(|v| matches!(v, Length::Auto | Length::Px(_)))
            || self.layout.is_aspect_ratio_only_svg(slot.node)
        {
            return;
        }
        let (start, end, parent_cross, mut content) = if row {
            (0, 2, self.parent_size.1, natural.height)
        } else {
            (3, 1, self.parent_size.0, natural.width)
        };
        let parent = &self.layout.styles[self.slots[0].node];
        let (margin, p) = self
            .layout
            .edges(slot.node, self.parent_size.0.unwrap_or(0.));
        let inset = p[start] + p[end];
        if let Some(stretch) = parent_cross
            && parent.layout.flex_wrap == FlexWrap::NoWrap
            && s.margin[start] != Length::Auto
            && s.margin[end] != Length::Auto
            && matches!(
                item_alignment(parent, s).keyword,
                AlignKeyword::Normal | AlignKeyword::Stretch
            )
        {
            content = stretch - margin[start] - margin[end] - inset;
        }
        let border = l.box_sizing == BoxSizing::BorderBox;
        let cross_edges = if border { inset } else { 0. };
        let min = min_cross.resolve(0.).unwrap_or(0.) - cross_edges;
        let max = max_cross.resolve(0.).unwrap_or(MAX_EXTENT) - cross_edges;
        content = content.min(max).max(min).max(0.);
        let width = if row {
            content * natural.width / natural.height
        } else {
            content
        };
        let m = &mut self.slots[index].measured;
        m.image_content_width = Some(width);
        if min_main != Length::Auto {
            return;
        }
        // A specified size and a maximum can cap this minimum. An explicit
        // flex basis cannot. Scrollable overflow instead gives a zero minimum.
        let mut size = if row {
            width
        } else {
            content * natural.height / natural.width
        };
        if border {
            size += if row { p[1] + p[3] } else { p[0] + p[2] };
        }
        size = size
            .min(main.resolve(0.).unwrap_or(MAX_EXTENT))
            .min(max_main.resolve(0.).unwrap_or(MAX_EXTENT));
        if !matches!(
            l.overflow[usize::from(!row)],
            Overflow::Visible | Overflow::Clip
        ) {
            size = 0.;
        }
        if row {
            m.min_width = Some(size);
        } else {
            m.min_height = Some(size);
        }
    }

    fn image(&self, node: usize) -> bool {
        matches!(
            self.layout.document.nodes[node].tag.as_str(),
            "img" | "svg" | "canvas"
        )
    }

    fn available_width(&self, node: usize, width: f32) -> f32 {
        let (margin, padding) = self.layout.edges(node, width);
        (width - margin[1] - margin[3] - padding[1] - padding[3]).max(0.)
    }

    fn natural(&mut self, index: usize) -> Option<Size<f32>> {
        let slot = &mut self.slots[index];
        if let Some(size) = slot.natural {
            return Some(size);
        }
        let (width, height) = self
            .layout
            .measure_natural_replaced(slot.node, self.depth + 1)?;
        let size = Size { width, height };
        slot.natural = Some(size);
        Some(size)
    }

    fn measure(
        &mut self,
        index: usize,
        input: LayoutInput,
        available: Size<AvailableSpace>,
    ) -> Option<Size<f32>> {
        if self.failed()
            || !self.layout.spend(self.depth + 1)
            || !space(available.width)
            || !space(available.height)
        {
            return None;
        }
        let node = self.slots[index].node;
        let anonymous = matches!(self.slots[index].kind, Kind::Anonymous { .. });
        let view = self.view(index);
        let row = view.container_is_flex && view.container_is_row;
        let column = view.container_is_flex && !view.container_is_row;
        let ignore_main_width = view.flex_overrides_main() && view.container_is_row;
        let ignore_main_height = view.flex_overrides_main() && !view.container_is_row;
        let own_width = !anonymous
            && !ignore_main_width
            && input.sizing_mode == SizingMode::InherentSize
            && definite_width(view.style.width, input.parent_size.width).is_some();
        let fixed_width = input.known_dimensions.width.is_some() || own_width;
        let own_height = !anonymous
            && !ignore_main_height
            && input.sizing_mode == SizingMode::InherentSize
            && super::height_length(self.layout.styles[node].height, input.parent_size.height)
                .is_some();
        let definite_height = (own_height
            || (input.known_dimensions.height.is_some()
                && input.known_dimensions_are_definite.height))
            .then(|| available.height.into_option())
            .flatten();
        if !anonymous && self.layout.is_replaced(node) {
            let natural = self.natural(index)?;
            let image = self.image(node);
            let width = if fixed_width {
                available
                    .width
                    .into_option()
                    .unwrap_or(natural.width)
                    .max(0.0)
            } else if image && definite_height.is_some() && natural.height > 0.0 {
                definite_height.unwrap() * natural.width / natural.height
            } else if let Some(width) = self.slots[index].measured.image_content_width {
                width
            } else if self.layout.is_aspect_ratio_only_svg(node) {
                available
                    .width
                    .into_option()
                    .or_else(|| {
                        input
                            .parent_size
                            .width
                            .map(|pw| self.available_width(node, pw))
                    })
                    .unwrap_or(natural.width)
                    .max(0.0)
            } else {
                natural.width
            };
            let height = definite_height.unwrap_or_else(|| {
                if image && natural.width > 0.0 {
                    width * natural.height / natural.width
                } else {
                    natural.height
                }
            });
            let size = Size { width, height };
            return valid_size(size).then_some(size);
        }
        let constraint = self.item_height(index, definite_height);
        let width = if fixed_width {
            available.width.into_option()?.max(0.0)
        } else {
            let intrinsic = self.intrinsic(index, constraint)?;
            let available_width = if column
                && available.width == AvailableSpace::MaxContent
                && let Some(w) = input.parent_size.width
            {
                AvailableSpace::Definite(self.available_width(node, w))
            } else {
                available.width
            };
            contribution(intrinsic, available_width)
        };
        let height = if input.axis == RequestedAxis::Horizontal {
            0.0
        } else if anonymous {
            let tokens = self.anonymous_tokens(index)?;
            let saved_floats = (
                std::mem::take(&mut self.layout.floats),
                std::mem::replace(&mut self.layout.last_float_top, 0.0),
            );
            let h = self.layout.flow_tokens::<false>(
                self.slots[0].node,
                0.0,
                0.0,
                width,
                definite_height,
                tokens,
                self.depth + 1,
            );
            let float_bottom = self
                .layout
                .floats
                .iter()
                .map(|f| f.y + f.h)
                .fold(0.0f32, f32::max);
            self.layout.floats = saved_floats.0;
            self.layout.last_float_top = saved_floats.1;
            h.max(float_bottom)
        } else {
            self.layout
                .measure_content_height(node, width, constraint, self.depth + 1)?
        };
        // Resolve automatic cross size from the allocated inner width.
        // Apply a resolved cap before validating the transferred extent.
        let style = &self.layout.styles[node];
        let height = if !anonymous
            && row
            && input.known_dimensions.width.is_some()
            && input.known_dimensions.height.is_none()
            && input.axis != RequestedAxis::Horizontal
            && let Some(ratio) = row_height_ratio(style)
        {
            let cap =
                super::height_length(style.max_height, self.parent_size.1).unwrap_or(f32::INFINITY);
            let from_width = if style.layout.box_sizing == BoxSizing::BorderBox {
                let p = self.layout.edges(node, self.parent_size.0.unwrap_or(0.)).1;
                (((width + p[1] + p[3]) / ratio).min(cap) - p[0] - p[2]).max(0.)
            } else {
                (width / ratio).min(cap)
            };
            // CSS Sizing §4.3 preserves content under an automatic minimum.
            if style.min_height == Length::Auto {
                height.max(from_width)
            } else {
                from_width
            }
        } else {
            height
        };
        let size = Size { width, height };
        (!self.failed() && valid_size(size)).then_some(size)
    }

    fn clear_placement(&mut self) {
        for slot in &mut self.slots {
            slot.cache.clear();
            slot.written = false;
        }
        self.has_item_baseline = false;
    }

    // Table cells and captions can wrap at the final flexed width.
    // Check the allocation once in both measurement and paint.
    fn place(&mut self, input: LayoutInput, check_tables: bool) -> Option<LayoutOutput> {
        self.preflight()?;
        let root = NodeId::from(0usize);
        let output = self.compute_child_layout(root, input);
        if !check_tables || self.failed() || !valid_size(output.size) {
            return Some(output);
        }
        let Some(container_width) = self.parent_size.0 else {
            return Some(output);
        };
        let row = self.view(0).container_is_row;
        let mut rerun = false;
        for slot in &mut self.slots[1..] {
            let id = slot.node;
            if !slot.grid_table(self.layout) || (!row && self.layout.table(id).captions.is_empty())
            {
                continue;
            }
            if slot.invalid_geometry(0., 0.) {
                self.layout.fail(id, "missing table geometry after flexing");
                return None;
            }
            let g = slot.geometry;
            let p = g.padding;
            let b = g.border;
            let width = (g.size.width - p.left - p.right - b.left - b.right).max(0.);
            slot.table_placement = Some(TablePlacement {
                width: g.size.width,
                prior_minimum: slot.measured.min_height,
            });
            // A row keeps the specified grid height. In a column the
            // flex basis sizes the grid separately from its content minimum.
            let basis = if row {
                self.layout
                    .intrinsic_height(id, container_width, self.parent_size.1)
            } else {
                super::ContentHeight::default()
            };
            let Some(h) = self
                .layout
                .measure_content_height(id, width, basis, self.depth + 1)
            else {
                self.layout.fail(id, "table grid measurement rejected");
                return None;
            };
            let edges = p.top + p.bottom + b.top + b.bottom;
            let s = &self.layout.styles[id];
            let border_box = s.layout.box_sizing == BoxSizing::BorderBox;
            let author = super::height_length(s.min_height, self.parent_size.1);
            let mut caption_height = 0.;
            if !self.layout.table(id).captions.is_empty() {
                let r = Rect {
                    w: g.size.width,
                    ..Rect::default()
                };
                caption_height = self
                    .layout
                    .layout_captions::<false>(id, r, false, self.depth + 2)
                    + self
                        .layout
                        .layout_captions::<false>(id, r, true, self.depth + 2);
                if !dimension(caption_height.abs()) {
                    self.layout.fail(id, "table captions outside finite extent");
                    return None;
                }
            }
            // A row minimum sizes the grid. In a column the minimum
            // constrains the entire item, which already includes captions.
            let inset = if border_box { edges } else { 0. };
            let floor = (h + inset)
                .max(author.unwrap_or_default() + if row { caption_height } else { 0. })
                .max(slot.measured.min_height.unwrap_or_default());
            if !dimension(floor) {
                self.layout.fail(id, "table minimum outside finite extent");
                return None;
            }
            if floor + (edges - inset) > g.size.height || caption_height != 0. {
                slot.measured.min_height = Some(floor);
                slot.measured.caption_height = caption_height;
                rerun = true;
            }
        }
        if !rerun {
            return Some(output);
        }
        self.clear_placement();
        self.preflight()?;
        let output = self.compute_child_layout(root, input);
        for slot in &self.slots[1..] {
            if let Some(table) = &slot.table_placement
                && (slot.invalid_geometry(0., 0.) || slot.geometry.size.width != table.width)
            {
                self.layout.fail(
                    slot.node,
                    "invalid table geometry after enforcing grid height",
                );
                return None;
            }
        }
        Some(output)
    }

    fn preflight(&mut self) -> Option<()> {
        let count = self.slots.len() - 1;
        let root = &self.layout.styles[self.slots[0].node];
        let mut work = count.checked_mul(count)?.max(1);
        if matches!(root.display, Display::Grid | Display::InlineGrid) {
            let grid = root.layout.grid.as_deref();
            let root_view = StyleView::root_content(root);
            let Some((columns, col_reps)) = expanded_explicit_tracks(
                grid.map_or(&[][..], |g| g.template_columns.as_slice()),
                grid.and_then(|g| g.col_auto_repeat.as_ref()),
                root.layout.gap[1],
                self.parent_size.0,
                root_view.root_auto_repeat_content_bound(root.min_width, true),
                root_view.root_auto_repeat_content_bound(root.max_width, true),
            ) else {
                self.layout.fail(
                    self.slots[0].node,
                    "formatting grid implicit column bound exceeded",
                );
                return None;
            };
            let Some((rows, row_reps)) = expanded_explicit_tracks(
                grid.map_or(&[][..], |g| g.template_rows.as_slice()),
                grid.and_then(|g| g.row_auto_repeat.as_ref()),
                root.layout.gap[0],
                self.parent_size.1,
                root_view.root_auto_repeat_content_bound(root.min_height, false),
                root_view.root_auto_repeat_content_bound(root.max_height, false),
            ) else {
                self.layout.fail(
                    self.slots[0].node,
                    "formatting grid implicit row bound exceeded",
                );
                return None;
            };
            let column_flow = grid.is_some_and(|grid| {
                matches!(
                    grid.auto_flow,
                    GridAutoFlow::Column | GridAutoFlow::ColumnDense
                )
            });
            let mut col = AxisBound::with_names(
                columns,
                grid.map_or(&[][..], |g| g.col_line_names.as_slice()),
                grid.and_then(|g| g.col_auto_repeat.as_ref().map(|ar| (ar, col_reps))),
            );
            let mut row = AxisBound::with_names(
                rows,
                grid.map_or(&[][..], |g| g.row_line_names.as_slice()),
                grid.and_then(|g| g.row_auto_repeat.as_ref().map(|ar| (ar, row_reps))),
            );
            let auto_pair = [GridLine::Auto, GridLine::Auto];
            for slot in &self.slots[1..] {
                let (columns, rows) = if matches!(slot.kind, Kind::Element) {
                    let style = &self.layout.styles[slot.node].layout;
                    (&style.grid_column, &style.grid_row)
                } else {
                    (&auto_pair, &auto_pair)
                };
                if col.item(columns).is_none() || row.item(rows).is_none() {
                    self.layout.fail(
                        slot.node,
                        "formatting grid line or span is outside admission bounds",
                    );
                    return None;
                }
            }
            let Some(columns) = col.tracks(column_flow) else {
                self.layout.fail(
                    self.slots[0].node,
                    "formatting grid implicit column bound exceeded",
                );
                return None;
            };
            let Some(rows) = row.tracks(!column_flow) else {
                self.layout.fail(
                    self.slots[0].node,
                    "formatting grid implicit row bound exceeded",
                );
                return None;
            };
            let cells = columns.checked_mul(rows)?;
            work = work
                .checked_add(count.checked_mul(columns.checked_add(rows)?)?)?
                .checked_add(cells.checked_mul(count.max(1))?)?;
            if work > MAX_GRID_WORK {
                self.layout.fail(
                    self.slots[0].node,
                    "formatting grid placement work bound exceeded",
                );
                return None;
            }
            // Occupancy plus conservative track/intermediate allocation space.
            let additional = cells
                .checked_mul(16)?
                .checked_add((columns + rows).checked_mul(512)?)?;
            let total = self.layout.format_scratch.checked_add(additional)?;
            if total > MAX_SCRATCH {
                self.layout
                    .fail(self.slots[0].node, "formatting grid scratch bound exceeded");
                return None;
            }
            self.layout.format_scratch = total;
            self.charge += additional;
        }
        if work > self.layout.budget {
            self.layout.fail(
                self.slots[0].node,
                "formatting placement preflight exceeds remaining work budget",
            );
            return None;
        }
        self.layout.budget -= work;
        Some(())
    }
}

fn track_fixed_size_in_axis(track: &crate::style::TrackSize, basis: f32) -> Option<f32> {
    use crate::style::{TrackBreadth as B, TrackSize as T};
    let resolve_breadth = |b: &B| -> Option<f32> {
        match b {
            B::Length(len) => len.resolve(basis).map(|v| v.max(0.0)),
            _ => None,
        }
    };
    match track {
        T::Breadth(B::Fr(_)) | T::FitContent(_) => None,
        T::Breadth(b) => resolve_breadth(b),
        T::MinMax(min, max) => {
            let min_v = resolve_breadth(min);
            let max_v = resolve_breadth(max);
            match (min_v, max_v) {
                (Some(mn), Some(mx)) => Some(mx.max(mn)),
                (None, Some(mx)) => Some(mx),
                (Some(mn), None) => Some(mn),
                (None, None) => None,
            }
        }
    }
}

fn has_fixed_track_component(track: &crate::style::TrackSize, basis: Option<f32>) -> bool {
    use crate::style::{TrackBreadth as B, TrackSize as T};
    let breadth_fixed = |b: &B| match b {
        B::Length(Length::Px(_) | Length::Percent(_)) => true,
        B::Length(Length::Calc { percent, .. }) => *percent == 0.0 || basis.is_some(),
        _ => false,
    };
    match track {
        T::Breadth(B::Fr(_)) | T::FitContent(_) => false,
        T::Breadth(b) => breadth_fixed(b),
        T::MinMax(min, max) => breadth_fixed(min) || breadth_fixed(max),
    }
}

fn expanded_explicit_tracks(
    tracks: &[crate::style::TrackSize],
    auto_repeat: Option<&crate::style::GridAutoRepeat>,
    gap: Length,
    container_size: Option<f32>,
    min_bound: Option<f32>,
    max_bound: Option<f32>,
) -> Option<(usize, usize)> {
    let Some(ar) = auto_repeat else {
        return (tracks.len() <= MAX_TRACKS).then_some((tracks.len(), 0));
    };
    if ar.tracks.is_empty() {
        return None;
    }
    let (avail_opt, is_min_strategy) = if let Some(sz) = container_size {
        (Some(sz), false)
    } else if let Some(mx) = max_bound {
        (Some(mx), false)
    } else if let Some(mn) = min_bound {
        (Some(mn), true)
    } else {
        (None, false)
    };
    if !tracks
        .iter()
        .chain(ar.tracks.iter())
        .all(|t| has_fixed_track_component(t, container_size))
    {
        return Some((0, 0));
    }
    let reps = match avail_opt {
        None => 1usize,
        Some(inner_sz) => {
            let inner = inner_sz.max(0.0);
            let mut non_rep_used = 0.0f32;
            for t in tracks {
                non_rep_used += track_fixed_size_in_axis(t, inner)?;
            }
            let mut per_rep_track = 0.0f32;
            for t in &ar.tracks {
                per_rep_track += track_fixed_size_in_axis(t, inner)?;
            }
            let gap_px = gap.resolve(inner).unwrap_or(0.0).max(0.0);
            let first_used = non_rep_used
                + per_rep_track
                + ((tracks.len() + ar.tracks.len()).saturating_sub(1) as f32 * gap_px);
            if first_used > inner {
                1usize
            } else {
                let per_rep_used = per_rep_track + (ar.tracks.len() as f32) * gap_px;
                if !per_rep_used.is_finite() || per_rep_used <= 0.0 {
                    return None;
                }
                let fit = (inner - first_used) / per_rep_used;
                if !fit.is_finite() || fit > MAX_TRACKS as f32 {
                    return None;
                }
                let add = if is_min_strategy {
                    fit.ceil() as usize
                } else {
                    fit.floor() as usize
                };
                1usize.checked_add(add)?
            }
        }
    };
    let expanded = tracks
        .len()
        .checked_add(reps.checked_mul(ar.tracks.len())?)?;
    (expanded <= MAX_TRACKS).then_some((expanded, reps))
}

#[derive(Clone, Copy)]
struct AxisBound<'a> {
    explicit: usize,
    max_auto_span: usize,
    max_definite_span: usize,
    sum_span: usize,
    before: usize,
    after: usize,
    positioned: bool,
    line_names: &'a [Vec<String>],
    auto_repeat: Option<(&'a crate::style::GridAutoRepeat, usize)>,
}
impl<'a> AxisBound<'a> {
    #[cfg(test)]
    fn new(explicit: usize) -> Self {
        Self::with_names(explicit, &[], None)
    }
    fn with_names(
        explicit: usize,
        line_names: &'a [Vec<String>],
        auto_repeat: Option<(&'a crate::style::GridAutoRepeat, usize)>,
    ) -> Self {
        Self {
            explicit,
            max_auto_span: 1,
            max_definite_span: 1,
            sum_span: 0,
            before: 0,
            after: 0,
            positioned: false,
            line_names,
            auto_repeat,
        }
    }
    fn count_named_lines(&self, target: &str, is_end: bool) -> usize {
        let count_exact = |name: &str| -> usize {
            let mut n = self
                .line_names
                .iter()
                .flat_map(|set| set.iter())
                .filter(|s| s.as_str() == name)
                .count();
            if let Some((ar, reps)) = self.auto_repeat
                && reps > 0
            {
                let per_rep = ar
                    .line_names
                    .iter()
                    .flat_map(|set| set.iter())
                    .filter(|s| s.as_str() == name)
                    .count();
                n = n.saturating_add(per_rep.saturating_mul(reps));
            }
            n
        };
        let exact = count_exact(target);
        if exact > 0 {
            return exact;
        }
        let implicit = if is_end {
            format!("{target}-end")
        } else {
            format!("{target}-start")
        };
        count_exact(&implicit)
    }
    fn item(&mut self, lines: &[GridLine; 2]) -> Option<()> {
        let mut span = 1usize;
        for (side_idx, line) in lines.iter().enumerate() {
            let is_end = side_idx == 1;
            match line {
                GridLine::Span(value) if *value > 0 && usize::from(*value) <= MAX_TRACKS => {
                    span = span.max(usize::from(*value))
                }
                GridLine::Line(value)
                    if *value != 0 && usize::from(value.unsigned_abs()) <= MAX_TRACKS =>
                {
                    self.positioned = true;
                    let extra = usize::from(value.unsigned_abs()).saturating_sub(self.explicit + 1);
                    if *value < 0 {
                        self.before = self.before.max(extra);
                    } else {
                        self.after = self.after.max(extra);
                    }
                }
                GridLine::NamedLine(name, raw_idx)
                    if !name.is_empty() && usize::from(raw_idx.unsigned_abs()) <= MAX_TRACKS =>
                {
                    self.positioned = true;
                    let eff_idx = if *raw_idx == 0 { 1i16 } else { *raw_idx };
                    let needed = usize::from(eff_idx.unsigned_abs());
                    let occ = self.count_named_lines(name, is_end);
                    let extra = needed.saturating_sub(occ);
                    if eff_idx < 0 {
                        self.before = self.before.max(extra);
                    } else {
                        self.after = self.after.max(extra);
                    }
                }
                GridLine::NamedSpan(name, value)
                    if !name.is_empty() && *value > 0 && usize::from(*value) <= MAX_TRACKS =>
                {
                    let needed = usize::from(*value);
                    let occ = self.count_named_lines(name, is_end);
                    let extra = needed.saturating_sub(occ);
                    self.after = self.after.max(extra);
                    span = span.max(self.explicit.saturating_add(extra).max(1));
                }
                GridLine::Auto => {}
                _ => return None,
            }
        }
        let both_definite = matches!(
            lines,
            [
                GridLine::Line(_) | GridLine::NamedLine(_, _),
                GridLine::Line(_) | GridLine::NamedLine(_, _)
            ]
        );
        if let [GridLine::Line(start), GridLine::Line(end)] = lines {
            if start.signum() == end.signum() {
                span = span.max(usize::from(start.abs_diff(*end)));
            } else {
                span = span.max(self.explicit + self.before + self.after);
            }
        } else if both_definite {
            span = span.max(self.explicit + self.before + self.after);
        }
        if both_definite {
            self.max_definite_span = self.max_definite_span.max(span);
        } else {
            self.max_auto_span = self.max_auto_span.max(span);
        }
        self.sum_span = self.sum_span.checked_add(span)?;
        Some(())
    }
    fn tracks(self, auto_flow_axis: bool) -> Option<usize> {
        let base = self
            .explicit
            .max(self.max_definite_span)
            .max(self.max_auto_span)
            .max(1);
        let extra = if self.positioned {
            self.max_auto_span.checked_mul(2)?
        } else {
            0
        };
        let result = base
            .checked_add(self.before)?
            .checked_add(self.after)?
            .checked_add(extra)?
            .checked_add(if auto_flow_axis { self.sum_span } else { 0 })?;
        (result <= MAX_TRACKS).then_some(result)
    }
}

struct Children(Range<usize>);
impl Iterator for Children {
    type Item = NodeId;
    fn next(&mut self) -> Option<NodeId> {
        self.0.next().map(NodeId::from)
    }
}
impl TraversePartialTree for Adapter<'_, '_, '_> {
    type ChildIter<'a>
        = Children
    where
        Self: 'a;
    fn child_ids(&self, id: NodeId) -> Children {
        Children(if usize::from(id) == 0 {
            1..self.slots.len()
        } else {
            0..0
        })
    }
    fn child_count(&self, id: NodeId) -> usize {
        if usize::from(id) == 0 {
            self.slots.len() - 1
        } else {
            0
        }
    }
    fn get_child_id(&self, id: NodeId, index: usize) -> NodeId {
        debug_assert_eq!(usize::from(id), 0);
        NodeId::from(index + 1)
    }
}
impl LayoutPartialTree for Adapter<'_, '_, '_> {
    type CustomIdent = String;
    type CoreContainerStyle<'a>
        = StyleView<'a>
    where
        Self: 'a;
    fn get_core_container_style(&self, id: NodeId) -> StyleView<'_> {
        self.view(usize::from(id))
    }
    fn set_unrounded_layout(&mut self, id: NodeId, geometry: &Geometry) {
        if self.failed() || !self.spend_callback(id) {
            return;
        }
        let slot = &mut self.slots[usize::from(id)];
        slot.geometry = *geometry;
        slot.written = true;
    }
    fn compute_child_layout(&mut self, id: NodeId, mut input: LayoutInput) -> LayoutOutput {
        // This runs even when compute_cached_layout returns a hit.
        if self.failed() || !self.spend_callback(id) {
            return LayoutOutput::HIDDEN;
        }
        if usize::from(id) != 0
            && self.parent_size.1.is_none()
            && input.parent_size.height.is_some()
        {
            let root = self.view(0);
            if root.container_is_flex {
                input.parent_size.height = None;
            }
        }
        if input.run_mode == RunMode::PerformLayout && usize::from(id) != 0 {
            let index = usize::from(id);
            let node = self.slots[index].node;
            // Use the same basis override as measurement. A replaced main
            // size cannot make percentages definite at paint. Taffy still
            // supplies definite post-flexing, stretch and grid allocations.
            let view = self.view(index);
            let own = matches!(self.slots[index].kind, Kind::Element)
                && (!view.flex_overrides_main() || view.container_is_row)
                && (super::height_length(
                    self.layout.styles[node].height,
                    input.parent_size.height,
                )
                .is_some()
                    || (view.effective_aspect_ratio().is_some()
                        && input.known_dimensions.width.is_some()));
            self.slots[index].definite_height = own
                || (input.known_dimensions.height.is_some()
                    && input.known_dimensions_are_definite.height);
        }
        compute_cached_layout(self, id, input, |tree, id, input| {
            if tree.failed() {
                return LayoutOutput::HIDDEN;
            }
            let index = usize::from(id);
            let output = if index == 0 {
                match tree.layout.styles[tree.slots[0].node].display {
                    Display::Flex | Display::InlineFlex => compute_flexbox_layout(tree, id, input),
                    Display::Grid | Display::InlineGrid => compute_grid_layout(tree, id, input),
                    _ => {
                        tree.invalid.set(true);
                        LayoutOutput::HIDDEN
                    }
                }
            } else {
                let view = tree.view(index);
                let style = LeafStyle::from(view.with_parent_size(
                    input.parent_size.width.or(tree.parent_size.0),
                    input.parent_size.height.or(tree.parent_size.1),
                    view.container_is_row,
                    view.container_is_flex,
                ));
                let mut output = compute_leaf_layout(
                    input,
                    &style,
                    |_, _| 0.0,
                    |_, available| match tree.measure(index, input, available) {
                        Some(size) => size,
                        None => {
                            tree.layout.fail(
                                tree.slots[index].node,
                                "formatting leaf measurement rejected",
                            );
                            Size::ZERO
                        }
                    },
                );
                // Keep the preferred-height cap on content contributions
                // for a definite basis without capping the flex base itself.
                let view = tree.view(index);
                if input.sizing_mode == SizingMode::ContentSize
                    && input.known_dimensions.height.is_none()
                    && let Some(h) = view.column_contribution_cap()
                {
                    let padding = tree
                        .layout
                        .edges(tree.slots[index].node, view.parent_size.0.unwrap_or(0.))
                        .1;
                    let edges = padding[0] + padding[2];
                    let cap = if view.style.layout.box_sizing == BoxSizing::BorderBox {
                        h.max(edges)
                    } else {
                        h + edges
                    };
                    output.size.height = output.size.height.min(cap);
                }
                let root_style = &tree.layout.styles[tree.slots[0].node];
                if view.container_is_flex && (view.container_is_row || tree.export_baseline) {
                    let align = match tree.slots[index].kind {
                        Kind::Element => item_alignment(root_style, view.style),
                        _ => root_style.layout.align_items,
                    };
                    let export = tree.export_baseline && input.run_mode == RunMode::PerformLayout;
                    if export || (view.container_is_row && align.keyword == AlignKeyword::Baseline)
                    {
                        output.baselines.first = tree.item_baseline(index, output.size, export);
                        tree.has_item_baseline |= export && output.baselines.first.is_some();
                    }
                }
                output
            };
            if !valid_size(output.size) {
                tree.layout.fail(
                    tree.slots[index].node,
                    "formatting computed size is outside finite extent",
                );
                tree.invalid.set(true);
            }
            output
        })
    }
}
impl CacheTree for Adapter<'_, '_, '_> {
    fn cache_get(&mut self, id: NodeId, input: &LayoutInput) -> Option<LayoutOutput> {
        if self.failed() || !self.spend_callback(id) {
            return None;
        }
        self.slots[usize::from(id)].cache.get(input)
    }
    fn cache_store(&mut self, id: NodeId, input: &LayoutInput, output: LayoutOutput) {
        if self.failed() || !self.spend_callback(id) {
            return;
        }
        self.slots[usize::from(id)].cache.store(input, output);
    }
    fn cache_clear(&mut self, id: NodeId) {
        if self.failed() || !self.spend_callback(id) {
            return;
        }
        self.slots[usize::from(id)].cache.clear();
    }
}
impl LayoutFlexboxContainer for Adapter<'_, '_, '_> {
    type FlexboxContainerStyle<'a>
        = StyleView<'a>
    where
        Self: 'a;
    type FlexboxItemStyle<'a>
        = StyleView<'a>
    where
        Self: 'a;
    fn get_flexbox_container_style(&self, id: NodeId) -> StyleView<'_> {
        let mut view = self.view(usize::from(id));
        // Only retained items can force overflow after visibility:collapse.
        if view.style.layout.flex_wrap == FlexWrap::WrapReverse {
            view.measured.cross_overflow =
                self.slots[1..].iter().any(|s| s.measured.cross_overflow);
        }
        // Flex growth already happened. Keep the placement edge in reversed
        // flows even when Taffy's distributed fallback would choose start.
        view.justify_as_flex_start = match view.style.layout.justify_content.keyword {
            AlignKeyword::Stretch => true,
            AlignKeyword::SpaceBetween => self.child_count(id) == 1,
            _ => false,
        };
        view
    }
    fn get_flexbox_child_style(&self, id: NodeId) -> StyleView<'_> {
        self.view(usize::from(id))
    }
}
impl LayoutGridContainer for Adapter<'_, '_, '_> {
    type GridContainerStyle<'a>
        = StyleView<'a>
    where
        Self: 'a;
    type GridItemStyle<'a>
        = StyleView<'a>
    where
        Self: 'a;
    fn get_grid_container_style(&self, id: NodeId) -> StyleView<'_> {
        self.view(usize::from(id))
    }
    fn get_grid_child_style(&self, id: NodeId) -> StyleView<'_> {
        self.view(usize::from(id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_layout(html: &str, check: impl FnOnce(&mut Layout<'_, '_>, usize)) {
        let document = crate::document::parse(html, "https://fixture.example/");
        let root = document.query_selector(0, "#root").unwrap().unwrap();
        let styles =
            crate::style::compute_styles(&document, &document.stylesheets, (800.0, 600.0)).unwrap();
        let mut fonts = crate::paint::Fonts::from_bytes(
            std::fs::read(
                std::env::var("MGBROWSER_FONT")
                    .unwrap_or_else(|_| "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf".into()),
            )
            .unwrap(),
        )
        .unwrap();
        let controls = crate::render::Controls::default();
        let mut layout =
            super::super::tests::measurement_layout(&document, &mut fonts, &controls, styles);
        check(&mut layout, root);
    }

    #[test]
    fn inline_flex_item_baseline_scan_is_charged_before_emission() {
        with_layout(
            "<div id=root style='display:inline-flex;flex-wrap:wrap'> \
             <span style='display:contents'><b style='position:absolute'></b>\
             <i style='visibility:collapse'></i></span></div>",
            |layout, id| {
                assert!(!has_baseline_item(layout, id, 1));
                assert!(!layout.exhausted);
                layout.budget = 1;
                assert!(!has_baseline_item(layout, id, 1));
                assert!(layout.exhausted);
                assert_eq!(
                    layout.failure.unwrap().1,
                    "formatting participant work budget exhausted"
                );
                assert_eq!(layout.budget, 0);
                assert_eq!(layout.format_scratch, 0);
                assert_eq!(layout.scene.paints.capacity(), 0);
                assert_eq!(layout.scene.boxes.capacity(), 0);
                assert_eq!(layout.scene.hits.capacity(), 0);
            },
        );
    }

    #[test]
    fn scratch_is_released_after_success_and_partial_admission_failure() {
        with_layout(
            "<div id=root style='display:flex'><div style='width:20px;height:10px'></div><div style='width:20px;height:10px'></div></div>",
            |layout, id| {
                layout.format_scratch = 17;
                assert_eq!(
                    run::<false>(
                        layout,
                        id,
                        0.0,
                        0.0,
                        AvailableSpace::Definite(100.0),
                        None,
                        0
                    ),
                    Some(Size {
                        width: 100.0,
                        height: 10.0
                    })
                );
                assert_eq!(layout.format_scratch, 17);
                assert!(
                    layout.scene.paints.is_empty()
                        && layout.scene.boxes.is_empty()
                        && layout.scene.hits.is_empty()
                );
                // Admission spends five visits, then cannot prepay the four-unit
                // placement allowance. Its already-reserved scratch must unwind.
                layout.budget = 8;
                assert!(
                    run::<false>(
                        layout,
                        id,
                        0.0,
                        0.0,
                        AvailableSpace::Definite(100.0),
                        None,
                        0
                    )
                    .is_none()
                );
                assert!(layout.exhausted);
                assert_eq!(
                    layout.failure,
                    Some((
                        id,
                        "formatting placement preflight exceeds remaining work budget"
                    ))
                );
                assert_eq!(layout.format_scratch, 17);
                assert!(layout.budget < 8);
                assert_eq!(layout.scene.paints.capacity(), 0);
                assert_eq!(layout.scene.boxes.capacity(), 0);
                assert_eq!(layout.scene.hits.capacity(), 0);
            },
        );
    }

    #[test]
    fn participant_and_global_scratch_limits_reject_before_emission() {
        with_layout(
            &format!(
                "<div id=root style='display:flex'>{}</div>",
                "<div></div>".repeat(MAX_ITEMS + 1)
            ),
            |layout, id| {
                assert!(
                    run::<true>(
                        layout,
                        id,
                        0.0,
                        0.0,
                        AvailableSpace::Definite(100.0),
                        None,
                        0
                    )
                    .is_none()
                );
                assert!(layout.exhausted);
                assert_eq!(
                    layout.failure,
                    Some((id, "formatting participant count bound exceeded"))
                );
                assert_eq!(layout.format_scratch, 0);
                assert_eq!(layout.scene.paints.capacity(), 0);
            },
        );
        with_layout(
            "<div id=root style='display:flex'><div></div></div>",
            |layout, id| {
                layout.format_scratch = MAX_SCRATCH - 1;
                assert!(
                    run::<false>(
                        layout,
                        id,
                        0.0,
                        0.0,
                        AvailableSpace::Definite(100.0),
                        None,
                        0
                    )
                    .is_none()
                );
                assert_eq!(layout.format_scratch, MAX_SCRATCH - 1);
                assert!(layout.exhausted);
                assert_eq!(
                    layout.failure,
                    Some((id, "formatting live scratch bound exceeded"))
                );
                assert_eq!(layout.scene.paints.capacity(), 0);
            },
        );
    }

    #[test]
    fn callback_exhaustion_keeps_first_reason_and_releases_scratch() {
        with_layout(
            "<div id=root style='display:flex'><div style='width:20px;height:10px'></div><div style='width:20px;height:10px'></div></div>",
            |layout, id| {
                // Five admission visits and four prepaid placement units leave
                // no work for the first actual Taffy callback.
                layout.budget = 9;
                assert!(
                    run::<true>(
                        layout,
                        id,
                        0.0,
                        0.0,
                        AvailableSpace::Definite(100.0),
                        None,
                        0
                    )
                    .is_none()
                );
                assert_eq!(
                    layout.failure,
                    Some((id, "formatting callback work budget exhausted"))
                );
                assert!(layout.exhausted);
                assert_eq!(layout.budget, 0);
                assert_eq!(layout.format_scratch, 0);
                assert_eq!(layout.scene.paints.capacity(), 0);
                assert_eq!(layout.scene.boxes.capacity(), 0);
                assert_eq!(layout.scene.hits.capacity(), 0);
            },
        );
    }

    #[test]
    fn anonymous_text_scratch_is_admitted_before_tokenization() {
        let text = "x".repeat(super::super::MAX_TEXT_RUN);
        let body = format!("<span style='display:contents'>{text}</span>").repeat(5);
        with_layout(
            &format!("<div id=root style='display:flex'>{body}</div>"),
            |layout, id| {
                assert!(
                    run::<false>(
                        layout,
                        id,
                        0.0,
                        0.0,
                        AvailableSpace::Definite(100.0),
                        None,
                        0
                    )
                    .is_none()
                );
                assert!(layout.exhausted);
                assert_eq!(layout.format_scratch, 0);
                assert!(layout.intrinsic.is_empty());
                assert_eq!(layout.scene.paints.capacity(), 0);
            },
        );
    }

    #[test]
    fn text_under_contents_is_not_mistaken_for_an_empty_contents_element() {
        with_layout(
            "<div id=root style='display:flex;gap:10px;font-size:12px;line-height:20px'><span style='display:contents'>inside</span><div id=box style='width:20px;height:20px'></div></div>",
            |layout, id| {
                let text = layout
                    .document
                    .nodes
                    .iter()
                    .position(|node| node.tag == "#text" && node.text == "inside")
                    .unwrap();
                let box_id = layout.document.query_selector(0, "#box").unwrap().unwrap();
                assert!(
                    run::<true>(
                        layout,
                        id,
                        0.0,
                        0.0,
                        AvailableSpace::Definite(200.0),
                        None,
                        0
                    )
                    .is_some()
                );
                assert!(
                    layout
                        .scene
                        .boxes
                        .iter()
                        .any(|rect| rect.node == text && rect.width > 0)
                );
                assert!(
                    layout
                        .scene
                        .boxes
                        .iter()
                        .any(|rect| rect.node == box_id && rect.x > 10)
                );
                assert_eq!(layout.format_scratch, 0);
            },
        );
    }

    #[test]
    fn column_baseline_work_is_bounded_before_scene_emission() {
        with_layout(
            "<div id=root style='display:flex;flex-direction:column;align-items:baseline'><div style='width:20px;height:10px'></div><div style='width:30px;height:10px'></div></div>",
            |layout, id| {
                // Admission consumes these five visits. The new baseline scan
                // must reject before Taffy work, scene allocation, or painting.
                layout.budget = 5;
                assert!(
                    run::<true>(
                        layout,
                        id,
                        0.0,
                        0.0,
                        AvailableSpace::Definite(100.0),
                        None,
                        0
                    )
                    .is_none()
                );
                assert_eq!(
                    layout.failure,
                    Some((id, "column baseline alignment work budget exhausted"))
                );
                assert_eq!(layout.budget, 0);
                assert_eq!(layout.format_scratch, 0);
                assert_eq!(layout.scene.paints.capacity(), 0);
                assert_eq!(layout.scene.boxes.capacity(), 0);
                assert_eq!(layout.scene.hits.capacity(), 0);
            },
        );
        with_layout(
            "<div id=root style='display:flex;flex-direction:column;flex-wrap:wrap-reverse;align-items:baseline'><div style='width:20px;height:10px'></div><div style='width:30px;height:10px'></div></div>",
            |layout, id| {
                assert_eq!(
                    run::<false>(layout, id, 0.0, 0.0, AvailableSpace::MaxContent, None, 0),
                    Some(Size {
                        width: 30.0,
                        height: 20.0
                    })
                );
                assert_eq!(layout.format_scratch, 0);
                assert_eq!(layout.scene.paints.capacity(), 0);
                assert_eq!(layout.scene.boxes.capacity(), 0);
                assert_eq!(layout.scene.hits.capacity(), 0);
            },
        );
    }

    #[test]
    fn implicit_track_preflight_counts_spans_and_rejects_unbounded_growth() {
        let mut columns = AxisBound::new(12);
        columns.item(&[GridLine::Span(8), GridLine::Auto]).unwrap();
        columns.item(&[GridLine::Span(4), GridLine::Auto]).unwrap();
        assert_eq!(columns.tracks(false), Some(12));
        let mut rows = AxisBound::new(0);
        for _ in 0..128 {
            rows.item(&[GridLine::Auto, GridLine::Auto]).unwrap();
        }
        assert_eq!(rows.tracks(true), None);
        assert!(
            AxisBound::new(0)
                .item(&[GridLine::Line(0), GridLine::Auto])
                .is_none()
        );
        let mut displaced = AxisBound::new(12);
        displaced
            .item(&[GridLine::Line(-128), GridLine::Span(128)])
            .unwrap();
        assert_eq!(displaced.tracks(false), None);
    }

    #[test]
    fn wrapping_column_flexbox_sizes_items_as_fit_content() {
        with_layout(
            r#"<style>
            #root {
                display: flex;
                flex-wrap: wrap;
                align-content: center;
                flex-direction: column;
                align-items: flex-start;
                width: 100px;
                line-height: 1;
            }
            #root > div {
                min-height: 0;
                background: green;
            }
            #root * {
                vertical-align: top;
            }
            </style>
            <div id=root>
              <div id=first style="align-self: stretch;">
                <div style="display: inline-block; width: 20px; height: 40px;"></div>
              </div>
              <div id=second style="height: 60px;">
                <div style="display: inline-block; height: 15px; width: 20px;"></div>
                <div style="display: inline-block; height: 15px; width: 100px;"></div>
                <div style="display: inline-block; height: 15px; width: 100px;"></div>
                <div style="display: inline-block; height: 15px; width: 100px;"></div>
              </div>
            </div>"#,
            |layout, id| {
                assert_eq!(
                    run::<true>(
                        layout,
                        id,
                        0.0,
                        0.0,
                        AvailableSpace::Definite(100.0),
                        None,
                        0
                    ),
                    Some(Size {
                        width: 100.0,
                        height: 100.0
                    })
                );
                let first = layout
                    .document
                    .query_selector(0, "#first")
                    .unwrap()
                    .unwrap();
                let second = layout
                    .document
                    .query_selector(0, "#second")
                    .unwrap()
                    .unwrap();
                let first_box = layout.scene.boxes.iter().find(|b| b.node == first).unwrap();
                let second_box = layout
                    .scene
                    .boxes
                    .iter()
                    .find(|b| b.node == second)
                    .unwrap();
                assert_eq!(
                    (first_box.x, first_box.y, first_box.width, first_box.height),
                    (0, 0, 100, 40)
                );
                assert_eq!(
                    (
                        second_box.x,
                        second_box.y,
                        second_box.width,
                        second_box.height
                    ),
                    (0, 40, 100, 60)
                );
            },
        );
    }

    #[test]
    fn row_flexbox_baseline_aligns_normal_block_with_overflow_hidden() {
        with_layout(
            r#"<style>
            #root {
                display: flex;
                align-items: baseline;
                font-size: 25px;
                line-height: 1;
            }
            #overflow {
                overflow: hidden;
                height: 2em;
            }
            </style>
            <div id=root>
              <span id=first>XX</span>
              <div id=second><div id=overflow>YY</div></div>
            </div>"#,
            |layout, id| {
                assert!(
                    run::<true>(
                        layout,
                        id,
                        0.0,
                        0.0,
                        AvailableSpace::Definite(200.0),
                        None,
                        0
                    )
                    .is_some()
                );
                let first = layout
                    .document
                    .query_selector(0, "#first")
                    .unwrap()
                    .unwrap();
                let second = layout
                    .document
                    .query_selector(0, "#second")
                    .unwrap()
                    .unwrap();
                let first_box = layout.scene.boxes.iter().find(|b| b.node == first).unwrap();
                let second_box = layout
                    .scene
                    .boxes
                    .iter()
                    .find(|b| b.node == second)
                    .unwrap();
                assert_eq!(first_box.y, 0);
                assert_eq!(second_box.y, 0);
                assert_eq!(second_box.height, 50);
            },
        );
    }

    #[test]
    fn twelve_column_dense_coverage_grid_stays_within_work_budget() {
        with_layout(
            &format!(
                "<div id=root style='display:grid;grid-template-columns:repeat(12,minmax(0,1fr));gap:16px'>{}</div>",
                "<div style='grid-column:span 12;height:24px'>item</div>".repeat(51)
            ),
            |layout, id| {
                assert!(
                    run::<true>(
                        layout,
                        id,
                        0.0,
                        0.0,
                        AvailableSpace::Definite(1112.0),
                        None,
                        0
                    )
                    .is_some(),
                    "failure: {:?}",
                    layout.failure
                );
                assert!(!layout.exhausted);
            },
        );
    }
}
