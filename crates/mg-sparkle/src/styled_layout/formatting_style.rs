//! Allocation-free adapters from Mg's computed snapshot to Taffy's style traits.
//!
//! The owner validates each view before invoking layout. Taffy handles geometry,
//! not painting, clipping, scrolling or stacking: those remain Mg responsibilities.

use crate::style as mg;
use taffy::geometry::{Line, MinMax, Point, Rect, Size};
use taffy::style::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BoxMode {
    /// Mg has already laid out the root's outer box. Keep its formatting rules.
    RootContent,
    Item,
    /// Anonymous text item: inherit typography in measurement, not box styles.
    Anonymous,
}

#[derive(Clone, Copy, Default)]
pub(super) struct Measurements {
    pub(super) min_width: Option<f32>,
    pub(super) max_width: Option<f32>,
    pub(super) min_height: Option<f32>,
    pub(super) max_height: Option<f32>,
    pub(super) row_basis: Option<f32>,
    pub(super) caption_height: f32,
    pub(super) image_content_width: Option<f32>,
}

#[derive(Clone, Copy)]
pub(super) struct StyleView<'a> {
    pub(super) style: &'a mg::ComputedStyle,
    pub(super) mode: BoxMode,
    pub(super) natural_ratio: Option<f32>,
    pub(super) stretched_height: Option<f32>,
    pub(super) measured: Measurements,
    pub(super) parent_size: (Option<f32>, Option<f32>),
    pub(super) container_is_row: bool,
    pub(super) container_is_flex: bool,
    pub(super) justify_as_flex_start: bool,
}

impl<'a> StyleView<'a> {
    pub(super) fn root_content(style: &'a mg::ComputedStyle) -> Self {
        Self {
            style,
            mode: BoxMode::RootContent,
            natural_ratio: None,
            stretched_height: None,
            measured: Measurements::default(),
            parent_size: (None, None),
            container_is_row: true,
            container_is_flex: false,
            justify_as_flex_start: false,
        }
    }
    pub(super) fn item(style: &'a mg::ComputedStyle, natural_ratio: Option<f32>) -> Self {
        Self {
            mode: BoxMode::Item,
            natural_ratio,
            ..Self::root_content(style)
        }
    }
    pub(super) fn anonymous(style: &'a mg::ComputedStyle) -> Self {
        Self {
            mode: BoxMode::Anonymous,
            ..Self::root_content(style)
        }
    }
    pub(super) fn flex_overrides_main(self) -> bool {
        self.item_box()
            && self.container_is_flex
            && (self.style.layout.flex_basis != mg::FlexBasis::Auto
                || self.style.layout.flex_basis_intrinsic.is_some())
    }
    pub(super) fn overrides_auto_height(self) -> bool {
        self.flex_overrides_main() && !self.container_is_row && self.parent_size.1.is_none()
    }
    // A fixed basis floors the column's intrinsic contribution. Only
    // an automatic minimum can raise it to the item's content size.
    pub(super) fn column_contribution_cap(self) -> Option<f32> {
        if !self.overrides_auto_height() {
            return None;
        }
        let mg::Length::Px(basis) = self.preferred_height() else {
            return None;
        };
        let s = self.style;
        if s.min_height != mg::Length::Auto
            || s.layout.min_height_intrinsic.is_some()
            || !matches!(
                s.layout.overflow[1],
                mg::Overflow::Visible | mg::Overflow::Clip
            )
        {
            return Some(basis);
        }
        super::height_length(s.height, None)
    }
    pub(super) fn with_parent_size(
        mut self,
        width: Option<f32>,
        height: Option<f32>,
        container_is_row: bool,
        container_is_flex: bool,
    ) -> Self {
        self.parent_size = (width, height);
        self.container_is_row = container_is_row;
        self.container_is_flex = container_is_flex;
        self
    }
    /// Measured intrinsic content width expressed in this item's sizing box:
    /// add padding/borders for BorderBox, but not for ContentBox. RootContent
    /// deliberately strips the constraint: Mg's outer wrapper must enforce it.
    #[cfg(test)]
    fn with_intrinsic_min_width(mut self, width: f32) -> Self {
        self.measured.min_width = Some(width);
        self
    }
    pub(super) fn preferred_height(self) -> mg::Length {
        if !self.container_is_row && self.flex_overrides_main() {
            return match self.used_flex_basis() {
                mg::FlexBasis::Length(length) => length,
                _ => mg::Length::Auto,
            };
        }
        self.style.height
    }
    // In an indefinite column a percentage basis behaves as content.
    // Otherwise Taffy falls back to the overridden height as if it were auto.
    fn used_flex_basis(self) -> mg::FlexBasis {
        use mg::FlexBasis::{Content, Length};
        let basis = self.style.layout.flex_basis;
        if self.container_is_row || self.parent_size.1.is_some() {
            return basis;
        }
        match basis {
            Length(mg::Length::Percent(_)) => Content,
            Length(mg::Length::Calc { percent, .. }) if percent != 0.0 => Content,
            other => other,
        }
    }
    // Matching limits and collapse struts give Taffy a numerical height,
    // even when the container is indefinite. The item still uses its content
    // height and an unresolved percentage does not qualify for stretch.
    fn indefinite_flex_percent(self, value: &mg::Length) -> bool {
        self.container_is_flex
            && self.parent_size.1.is_none()
            && matches!(value, mg::Length::Percent(_))
    }
    fn captioned_height(self, value: &mg::Length) -> Dimension {
        if self.indefinite_flex_percent(value) {
            return Dimension::max_content();
        }
        if self.measured.caption_height != 0.
            && let Some(h) = super::height_length(*value, self.parent_size.1)
        {
            return Dimension::length((h + self.measured.caption_height).max(0.));
        }
        dimension(value, self.parent_size.1)
    }
    fn item_box(self) -> bool {
        self.mode == BoxMode::Item
    }
    fn formatting(self) -> bool {
        self.mode != BoxMode::Anonymous
    }
    /// Taffy 0.14 applies `aspect_ratio` to `size()` before checking
    /// `flex-basis: content` (transferring an overridden main-size property
    /// into a synthetic cross size) and transfers definite cross sizes under
    /// `Dimension::content()` using outer border-box dimensions instead of
    /// inner content-box dimensions. For a flex item with an aspect ratio and
    /// `flex-basis: content` (when main size is `auto` or main minimum is not
    /// `auto`), mapping main size and `flex_basis` to `auto` preserves CSS
    /// Flexbox 1 §9.2.1/§9.2.3 content-box aspect-ratio sizing.
    fn flex_content_aspect_ratio_as_auto(self) -> bool {
        if !self.item_box()
            || !self.container_is_flex
            || self.effective_aspect_ratio().is_none()
            || self.style.layout.flex_basis_intrinsic.is_some()
            || self.used_flex_basis() != mg::FlexBasis::Content
        {
            return false;
        }
        let s = self.style;
        let l = &s.layout;
        let (main, minimum, min_keyword, overflow) = if self.container_is_row {
            (
                s.width == mg::Length::Auto
                    && l.width_intrinsic.is_none()
                    && !l.width_fit_content
                    && !l.width_max_content,
                s.min_width,
                l.min_width_intrinsic,
                l.overflow[0],
            )
        } else {
            (
                s.height == mg::Length::Auto && l.height_intrinsic.is_none(),
                s.min_height,
                l.min_height_intrinsic,
                l.overflow[1],
            )
        };
        main || minimum != mg::Length::Auto
            || min_keyword.is_some()
            || overflow != mg::Overflow::Visible
    }
    pub(super) fn root_auto_repeat_content_bound(
        self,
        bound: mg::Length,
        is_width: bool,
    ) -> Option<f32> {
        let mg::Length::Px(px) = bound else {
            return None;
        };
        if !px.is_finite() || px < 0.0 {
            return None;
        }
        if self.style.layout.box_sizing != mg::BoxSizing::BorderBox {
            return Some(px);
        }
        let sides = if is_width { [1, 3] } else { [0, 2] };
        let mut inset = 0.0f32;
        for s in sides {
            let mg::Length::Px(pad) = self.style.padding[s] else {
                return None;
            };
            inset += pad + self.style.border_width[s];
        }
        Some((px - inset).max(0.0))
    }

    fn limits(self, minimum: bool) -> Size<LengthPercentageAuto> {
        let s = self.style;
        let m = self.measured;
        let (width, height, w, h) = if minimum {
            (s.min_width, s.min_height, m.min_width, m.min_height)
        } else {
            (s.max_width, s.max_height, m.max_width, m.max_height)
        };
        if self.item_box() {
            let limit = |value: Option<f32>, length, basis| {
                value.map_or_else(|| lpa(length, basis, minimum), LengthPercentageAuto::length)
            };
            return Size {
                width: limit(w, &width, self.parent_size.0),
                height: if h.is_none() && self.indefinite_flex_percent(&height) {
                    LengthPercentageAuto::auto()
                } else {
                    limit(h, &height, self.parent_size.1)
                },
            };
        }
        let grid = self.grid();
        let bound = |v: Option<f32>| {
            v.map_or_else(LengthPercentageAuto::auto, LengthPercentageAuto::length)
        };
        Size {
            width: bound(
                grid.filter(|g| g.col_auto_repeat.is_some())
                    .and_then(|_| self.root_auto_repeat_content_bound(width, true)),
            ),
            height: bound(h.or_else(|| {
                grid.filter(|g| g.row_auto_repeat.is_some())
                    .and_then(|_| self.root_auto_repeat_content_bound(height, false))
            })),
        }
    }
    /// Refuse lost or unimplemented semantics before giving Taffy any values.
    /// Outer-root positioning is deliberately not handled by this content view.
    pub(super) fn validate(self) -> Result<(), &'static str> {
        if !self.formatting() {
            return Ok(());
        }
        let l = &self.style.layout;
        if l.unsupported && (self.item_box() || !l.outer_calc_only) {
            return Err("computed layout contains an unrepresented CSS value");
        }
        if self.item_box() && l.position == mg::Position::Fixed {
            return Err("fixed items require a viewport containing block");
        }
        let missing = |value: Option<f32>| {
            self.item_box() && !value.is_some_and(|v| v.is_finite() && v >= 0.)
        };
        let m = self.measured;
        if (l.max_width_fit_content || l.max_width_intrinsic.is_some()) && missing(m.max_width) {
            return Err("intrinsic max-width requires a finite content measurement");
        }
        if l.min_width_intrinsic.is_some() && missing(m.min_width) {
            return Err("intrinsic min-width requires a finite content measurement");
        }
        if l.min_height_intrinsic.is_some() && missing(m.min_height) {
            return Err("intrinsic min-height requires a finite content measurement");
        }
        if l.max_height_intrinsic.is_some() && missing(m.max_height) {
            return Err("intrinsic max-height requires a finite content measurement");
        }
        if let mg::FlexBasis::Length(length) = l.flex_basis
            && !finite_length(length)
        {
            return Err("non-finite flex basis");
        }
        if !l.flex_grow.is_finite()
            || l.flex_grow < 0.
            || !l.flex_shrink.is_finite()
            || l.flex_shrink < 0.
        {
            return Err("non-finite or negative flex factor");
        }
        content_alignment(l.align_content)?;
        self.content_justification()?;
        for value in [l.align_items, l.justify_items, l.align_self, l.justify_self] {
            item_alignment(value)?;
        }
        for length in l
            .inset
            .iter()
            .chain(l.gap.iter())
            .chain(self.style.margin.iter())
            .chain(self.style.padding.iter())
            .chain([
                &self.style.width,
                &self.style.height,
                &self.style.min_width,
                &self.style.min_height,
                &self.style.max_width,
                &self.style.max_height,
            ])
        {
            if !finite_length(*length) {
                return Err("non-finite layout length");
            }
        }
        if l.gap
            .iter()
            .chain(self.style.padding.iter())
            .any(|v| matches!(v, mg::Length::Auto))
        {
            return Err("auto padding or gap is not represented by this adapter");
        }
        if self
            .style
            .border_width
            .iter()
            .any(|v| !v.is_finite() || *v < 0.)
        {
            return Err("non-finite or negative border width");
        }
        if self
            .natural_ratio
            .is_some_and(|v| !v.is_finite() || v <= 0.)
            || l.aspect_ratio.is_some_and(|v| !v.is_finite() || v <= 0.)
        {
            return Err("invalid intrinsic image aspect ratio");
        }
        for value in l.grid_row.iter().chain(l.grid_column.iter()) {
            match value {
                mg::GridLine::Line(n)
                    if *n == 0 || n.unsigned_abs() as usize > mg::MAX_GRID_TRACKS =>
                {
                    return Err("grid line exceeds the bounded numeric range");
                }
                mg::GridLine::Span(n) if *n == 0 || *n as usize > mg::MAX_GRID_TRACKS => {
                    return Err("grid span exceeds the bounded numeric range");
                }
                mg::GridLine::NamedLine(name, n)
                    if name.is_empty()
                        || name.len() > 256
                        || n.unsigned_abs() as usize > mg::MAX_GRID_TRACKS =>
                {
                    return Err("named grid line exceeds the bounded range");
                }
                mg::GridLine::NamedSpan(name, n)
                    if name.is_empty()
                        || name.len() > 256
                        || *n == 0
                        || *n as usize > mg::MAX_GRID_TRACKS =>
                {
                    return Err("named grid span exceeds the bounded range");
                }
                _ => {}
            }
        }
        if let Some(grid) = &l.grid {
            let validate_track = |track: &mg::TrackSize| -> Result<(), &'static str> {
                match *track {
                    mg::TrackSize::FitContent(len) => {
                        if !finite_length(len) || matches!(len, mg::Length::Auto) {
                            return Err("invalid grid fit-content track length");
                        }
                    }
                    mg::TrackSize::Breadth(breadth) => {
                        let (min, max) = match breadth {
                            mg::TrackBreadth::Fr(v) => {
                                (mg::TrackBreadth::Auto, mg::TrackBreadth::Fr(v))
                            }
                            v => (v, v),
                        };
                        for b in [min, max] {
                            match b {
                                mg::TrackBreadth::Fr(v) if !v.is_finite() || v < 0. => {
                                    return Err("invalid grid fraction");
                                }
                                mg::TrackBreadth::Length(v)
                                    if !finite_length(v) || matches!(v, mg::Length::Auto) =>
                                {
                                    return Err("invalid grid track length");
                                }
                                _ => {}
                            }
                        }
                    }
                    mg::TrackSize::MinMax(min, max) => {
                        if matches!(min, mg::TrackBreadth::Fr(_)) {
                            return Err("flexible grid minimum is invalid");
                        }
                        for b in [min, max] {
                            match b {
                                mg::TrackBreadth::Fr(v) if !v.is_finite() || v < 0. => {
                                    return Err("invalid grid fraction");
                                }
                                mg::TrackBreadth::Length(v)
                                    if !finite_length(v) || matches!(v, mg::Length::Auto) =>
                                {
                                    return Err("invalid grid track length");
                                }
                                _ => {}
                            }
                        }
                    }
                }
                Ok(())
            };
            for tracks in [
                &grid.template_rows,
                &grid.template_columns,
                &grid.auto_rows,
                &grid.auto_columns,
            ] {
                if tracks.len() > mg::MAX_GRID_TRACKS {
                    return Err("grid track list exceeds the bounded numeric range");
                }
                for track in tracks {
                    validate_track(track)?;
                }
            }
            for (ar_opt, tmpl) in [
                (&grid.row_auto_repeat, &grid.template_rows),
                (&grid.col_auto_repeat, &grid.template_columns),
            ] {
                if let Some(ar) = ar_opt {
                    if ar.insert_index > tmpl.len()
                        || ar.tracks.is_empty()
                        || ar.tracks.len() > mg::MAX_GRID_TRACKS
                        || (!ar.line_names.is_empty() && ar.line_names.len() != ar.tracks.len() + 1)
                    {
                        return Err("invalid grid auto-repeat clause");
                    }
                    for track in &ar.tracks {
                        validate_track(track)?;
                    }
                }
            }
        }
        Ok(())
    }

    pub(super) fn effective_aspect_ratio(self) -> Option<f32> {
        let l = &self.style.layout;
        if l.aspect_ratio_auto {
            self.natural_ratio.or(l.aspect_ratio)
        } else {
            l.aspect_ratio.or(self.natural_ratio)
        }
    }

    /// Physical justification follows the actual formatting axis, not flex
    /// item order or an irrelevant flex-direction declaration on a grid.
    fn content_justification(self) -> Result<Option<JustifyContent>, &'static str> {
        use mg::AlignKeyword as K;
        let mut value = self.style.layout.justify_content;
        if !matches!(value.keyword, K::Left | K::Right) || value.legacy {
            return content_alignment(value);
        }
        let column = match self.style.display {
            mg::Display::Flex | mg::Display::InlineFlex => {
                let direction = self.style.layout.flex_direction;
                if value.safety == mg::AlignSafety::Safe
                    && matches!(
                        direction,
                        mg::FlexDirection::RowReverse | mg::FlexDirection::ColumnReverse
                    )
                {
                    // Taffy's safe overflow fallback is logical Start, not
                    // placement-start. Refuse this new combination explicitly.
                    return Err("safe physical justification in reverse flex is not implemented");
                }
                matches!(
                    direction,
                    mg::FlexDirection::Column | mg::FlexDirection::ColumnReverse
                )
            }
            mg::Display::Grid | mg::Display::InlineGrid => false,
            _ => return Ok(None), // Inert; this does not create a formatting context.
        };
        let rtl_inline = !column && self.style.direction == mg::TextDirection::Rtl;
        value.keyword = if !column {
            match (value.keyword, rtl_inline) {
                (K::Right, false) | (K::Left, true) => K::End,
                _ => K::Start,
            }
        } else {
            K::Start
        };
        content_alignment(value)
    }

    fn grid(self) -> Option<&'a mg::GridStyle> {
        self.formatting()
            .then_some(self.style.layout.grid.as_deref())
            .flatten()
    }
    fn flex_alignment(self, value: mg::Alignment) -> Option<AlignItems> {
        // Seed column baselines at the real cross-start. Taffy omits the
        // RTL reversal for baseline in wrapped columns. Mg groups the
        // synthesized left edges after layout, using the original styles.
        if self.container_is_flex
            && !self.container_is_row
            && value.keyword == mg::AlignKeyword::Baseline
        {
            Some(AlignItems::FLEX_START)
        } else {
            item_alignment(value).ok().flatten()
        }
    }
    fn gap_value(self) -> Size<LengthPercentage> {
        if self.formatting() {
            // A cyclic flex gap resolves against zero even in final layout.
            // Keep the constant part of calc() and let grid resolve its own gaps.
            let gap = |value: &mg::Length, basis: Option<f32>| {
                if self.mode == BoxMode::RootContent && self.container_is_flex && basis.is_none() {
                    LengthPercentage::length(value.resolve(0.).unwrap_or_default())
                } else {
                    lp(value, basis)
                }
            };
            Size {
                width: gap(&self.style.layout.gap[1], self.parent_size.0),
                height: gap(&self.style.layout.gap[0], self.parent_size.1),
            }
        } else {
            Size {
                width: LengthPercentage::length(0.),
                height: LengthPercentage::length(0.),
            }
        }
    }
}

fn finite_length(value: mg::Length) -> bool {
    match value {
        mg::Length::Auto => true,
        mg::Length::Px(v) | mg::Length::Percent(v) => v.is_finite(),
        mg::Length::Calc {
            px,
            percent,
            bound_px,
            ..
        } => px.is_finite() && percent.is_finite() && bound_px.is_finite(),
    }
}
fn resolve_calc_against(value: &mg::Length, basis: Option<f32>) -> Option<f32> {
    let mg::Length::Calc { percent, .. } = value else {
        return None;
    };
    if *percent == 0.0 {
        value.resolve(0.0)
    } else {
        basis.and_then(|b| value.resolve(b))
    }
}
fn lp(value: &mg::Length, basis: Option<f32>) -> LengthPercentage {
    match value {
        mg::Length::Px(v) => LengthPercentage::length(*v),
        mg::Length::Percent(v) => LengthPercentage::percent(*v),
        mg::Length::Calc { .. } => {
            LengthPercentage::length(resolve_calc_against(value, basis).unwrap_or(0.0))
        }
        // Invalid for the properties calling this helper; validate rejects it.
        mg::Length::Auto => LengthPercentage::length(0.),
    }
}
fn lpa(value: &mg::Length, basis: Option<f32>, indefinite_zero: bool) -> LengthPercentageAuto {
    match value {
        mg::Length::Px(v) => LengthPercentageAuto::length(*v),
        mg::Length::Percent(v) => LengthPercentageAuto::percent(*v),
        mg::Length::Calc { .. } => match resolve_calc_against(value, basis) {
            Some(v) => LengthPercentageAuto::length(v),
            None if indefinite_zero => LengthPercentageAuto::length(0.0),
            None => LengthPercentageAuto::auto(),
        },
        mg::Length::Auto => LengthPercentageAuto::auto(),
    }
}
fn intrinsic_dimension(k: mg::IntrinsicSize) -> Dimension {
    match k {
        mg::IntrinsicSize::MinContent => Dimension::min_content(),
        mg::IntrinsicSize::MaxContent => Dimension::max_content(),
        mg::IntrinsicSize::FitContent => Dimension::fit_content(),
    }
}
fn dimension(value: &mg::Length, basis: Option<f32>) -> Dimension {
    match value {
        mg::Length::Px(v) => Dimension::length(*v),
        mg::Length::Percent(v) => Dimension::percent(*v),
        mg::Length::Calc { .. } => {
            resolve_calc_against(value, basis).map_or_else(Dimension::auto, Dimension::length)
        }
        mg::Length::Auto => Dimension::auto(),
    }
}
fn rect<T: Copy>(values: [T; 4]) -> Rect<T> {
    Rect {
        top: values[0],
        right: values[1],
        bottom: values[2],
        left: values[3],
    }
}
fn overflow(value: mg::Overflow) -> Overflow {
    match value {
        mg::Overflow::Visible => Overflow::Visible,
        mg::Overflow::Hidden => Overflow::Hidden,
        mg::Overflow::Clip => Overflow::Clip,
        // Preserve scroll-container sizing semantics. Mg paints/clips only the
        // initial offset and retains the explicit unsupported-scrolling warning;
        // this mapping adds no element-scroll input, state or scrollbars.
        mg::Overflow::Auto | mg::Overflow::Scroll => Overflow::Scroll,
    }
}
fn safety(value: mg::AlignSafety) -> AlignmentSafety {
    if value == mg::AlignSafety::Safe {
        AlignmentSafety::Safe
    } else {
        AlignmentSafety::Unsafe
    }
}
fn item_alignment(value: mg::Alignment) -> Result<Option<AlignItems>, &'static str> {
    use mg::AlignKeyword as K;
    if value.legacy {
        return Err("legacy alignment is not implemented");
    }
    let keyword = match value.keyword {
        K::Auto | K::Normal => return Ok(None),
        K::Start => AlignItemsKeyword::Start,
        K::End => AlignItemsKeyword::End,
        K::FlexStart => AlignItemsKeyword::FlexStart,
        K::FlexEnd => AlignItemsKeyword::FlexEnd,
        K::SelfStart => AlignItemsKeyword::SelfStart,
        K::SelfEnd => AlignItemsKeyword::SelfEnd,
        K::Center => AlignItemsKeyword::Center,
        K::Baseline => AlignItemsKeyword::Baseline,
        K::Stretch => AlignItemsKeyword::Stretch,
        _ => return Err("item alignment keyword is not implemented"),
    };
    Ok(Some(AlignItems {
        keyword,
        safety: safety(value.safety),
    }))
}
fn content_alignment(value: mg::Alignment) -> Result<Option<AlignContent>, &'static str> {
    use mg::AlignKeyword as K;
    if value.legacy {
        return Err("legacy alignment is not implemented");
    }
    let keyword = match value.keyword {
        K::Auto | K::Normal => return Ok(None),
        K::Start => AlignContentKeyword::Start,
        K::End => AlignContentKeyword::End,
        K::FlexStart => AlignContentKeyword::FlexStart,
        K::FlexEnd => AlignContentKeyword::FlexEnd,
        K::Center => AlignContentKeyword::Center,
        K::Stretch => AlignContentKeyword::Stretch,
        K::SpaceBetween => AlignContentKeyword::SpaceBetween,
        K::SpaceAround => AlignContentKeyword::SpaceAround,
        K::SpaceEvenly => AlignContentKeyword::SpaceEvenly,
        _ => return Err("content alignment keyword is not implemented"),
    };
    Ok(Some(AlignContent {
        keyword,
        safety: safety(value.safety),
    }))
}

impl CoreStyle for StyleView<'_> {
    type CustomIdent = String;
    fn box_generation_mode(&self) -> BoxGenerationMode {
        if self.formatting() && self.style.display == mg::Display::None {
            BoxGenerationMode::None
        } else {
            BoxGenerationMode::Normal
        }
    }
    fn is_block(&self) -> bool {
        self.item_box() && self.style.display == mg::Display::Block
    }
    fn is_compressible_replaced(&self) -> bool {
        self.item_box() && self.natural_ratio.is_some()
    }
    fn box_sizing(&self) -> BoxSizing {
        if self.item_box() && self.style.layout.box_sizing == mg::BoxSizing::BorderBox {
            BoxSizing::BorderBox
        } else {
            BoxSizing::ContentBox
        }
    }
    fn overflow(&self) -> Point<Overflow> {
        if self.formatting() {
            Point {
                x: overflow(self.style.layout.overflow[0]),
                y: overflow(self.style.layout.overflow[1]),
            }
        } else {
            Point {
                x: Overflow::Visible,
                y: Overflow::Visible,
            }
        }
    }
    fn direction(&self) -> Direction {
        if self.formatting() && self.style.direction == mg::TextDirection::Rtl {
            Direction::Rtl
        } else {
            Direction::Ltr
        }
    }
    fn position(&self) -> Position {
        if self.item_box() && self.style.layout.position == mg::Position::Absolute {
            Position::Absolute
        } else {
            Position::Relative
        }
    }
    fn inset(&self) -> Rect<LengthPercentageAuto> {
        if self.item_box() && self.style.layout.position != mg::Position::Static {
            let (pw, ph) = self.parent_size;
            rect([
                lpa(&self.style.layout.inset[0], ph, false),
                lpa(&self.style.layout.inset[1], pw, false),
                lpa(&self.style.layout.inset[2], ph, false),
                lpa(&self.style.layout.inset[3], pw, false),
            ])
        } else {
            rect([LengthPercentageAuto::auto(); 4])
        }
    }
    fn size(&self) -> Size<Dimension> {
        if self.item_box() {
            // An overridden height must not contribute to the intrinsic
            // height of an indefinite column through Taffy's preferred size.
            let clear_main =
                self.flex_content_aspect_ratio_as_auto() || self.overrides_auto_height();
            Size {
                width: if self.measured.row_basis.is_some() || (clear_main && self.container_is_row)
                {
                    Dimension::auto()
                } else if let Some(k) = self.style.layout.width_intrinsic {
                    intrinsic_dimension(k)
                } else if self.style.layout.width_fit_content {
                    Dimension::fit_content()
                } else if self.style.layout.width_max_content {
                    Dimension::max_content()
                } else {
                    dimension(&self.style.width, self.parent_size.0)
                },
                height: if clear_main && !self.container_is_row {
                    Dimension::auto()
                } else if let Some(k) = self.style.layout.height_intrinsic {
                    intrinsic_dimension(k)
                } else {
                    self.stretched_height.map_or_else(
                        || self.captioned_height(&self.style.height),
                        Dimension::length,
                    )
                },
            }
        } else {
            Size {
                width: Dimension::auto(),
                height: Dimension::auto(),
            }
        }
    }
    fn min_size(&self) -> Size<LengthPercentageAuto> {
        self.limits(true)
    }
    fn max_size(&self) -> Size<LengthPercentageAuto> {
        self.limits(false)
    }
    fn aspect_ratio(&self) -> Option<f32> {
        let intrinsic_w = self.style.layout.width_max_content
            || matches!(
                self.style.layout.width_intrinsic,
                Some(mg::IntrinsicSize::MinContent | mg::IntrinsicSize::MaxContent)
            );
        let intrinsic_h = matches!(
            self.style.layout.height_intrinsic,
            Some(mg::IntrinsicSize::MinContent | mg::IntrinsicSize::MaxContent)
        );
        if self.item_box()
            && !intrinsic_w
            && !intrinsic_h
            && self.measured.image_content_width.is_none()
        {
            self.effective_aspect_ratio()
        } else {
            // A min/max-content size must be measured, not synthesized from an
            // opposite-axis border-box size before Taffy resolves the keyword.
            // Mg's replaced measurement transfers the natural content ratio
            // after subtracting padding/borders and preserves forced used sizes.
            None
        }
    }
    fn margin(&self) -> Rect<LengthPercentageAuto> {
        if self.item_box() {
            let pw = self.parent_size.0;
            rect(self.style.margin.each_ref().map(|m| lpa(m, pw, true)))
        } else {
            rect([LengthPercentageAuto::length(0.); 4])
        }
    }
    fn padding(&self) -> Rect<LengthPercentage> {
        if self.item_box() {
            let pw = self.parent_size.0;
            rect(self.style.padding.each_ref().map(|p| lp(p, pw)))
        } else {
            rect([LengthPercentage::length(0.); 4])
        }
    }
    fn border(&self) -> Rect<LengthPercentage> {
        if self.item_box() {
            rect(self.style.border_width.map(LengthPercentage::length))
        } else {
            rect([LengthPercentage::length(0.); 4])
        }
    }
}

// Copy only the scalar geometry onto the stack so that the measurement
// callback can mutably borrow layout. Each entry defines the snapshot field,
// its source getter and the corresponding CoreStyle getter.
macro_rules! leaf_style {
    ($($name:ident: $ty:ty),+ $(,)?) => {
        #[derive(Clone, Copy)]
        pub(super) struct LeafStyle {
            $($name: $ty,)+
        }
        impl From<StyleView<'_>> for LeafStyle {
            fn from(view: StyleView<'_>) -> Self {
                Self { $($name: view.$name(),)+ }
            }
        }
        impl CoreStyle for LeafStyle {
            type CustomIdent = String;
            $(fn $name(&self) -> $ty { self.$name })+
        }
    };
}

leaf_style! {
    box_generation_mode: BoxGenerationMode,
    is_block: bool,
    is_compressible_replaced: bool,
    box_sizing: BoxSizing,
    direction: Direction,
    overflow: Point<Overflow>,
    position: Position,
    inset: Rect<LengthPercentageAuto>,
    size: Size<Dimension>,
    min_size: Size<LengthPercentageAuto>,
    max_size: Size<LengthPercentageAuto>,
    aspect_ratio: Option<f32>,
    margin: Rect<LengthPercentageAuto>,
    padding: Rect<LengthPercentage>,
    border: Rect<LengthPercentage>,
}

impl FlexboxContainerStyle for StyleView<'_> {
    fn flex_direction(&self) -> FlexDirection {
        if !self.formatting() {
            return FlexDirection::Row;
        }
        match self.style.layout.flex_direction {
            mg::FlexDirection::Row => FlexDirection::Row,
            mg::FlexDirection::RowReverse => FlexDirection::RowReverse,
            mg::FlexDirection::Column => FlexDirection::Column,
            mg::FlexDirection::ColumnReverse => FlexDirection::ColumnReverse,
        }
    }
    fn flex_wrap(&self) -> FlexWrap {
        if !self.formatting() {
            return FlexWrap::NoWrap;
        }
        match self.style.layout.flex_wrap {
            mg::FlexWrap::NoWrap => FlexWrap::NoWrap,
            mg::FlexWrap::Wrap => FlexWrap::Wrap,
            mg::FlexWrap::WrapReverse => FlexWrap::WrapReverse,
        }
    }
    fn gap(&self) -> Size<LengthPercentage> {
        self.gap_value()
    }
    fn align_content(&self) -> Option<AlignContent> {
        if !self.formatting() {
            return None;
        }
        let alignment = content_alignment(self.style.layout.align_content)
            .ok()
            .flatten();
        // An auto row with only a maximum has no extra height to distribute.
        // On overflow, stretch and space-between fall back to flex-start,
        // which is the bottom in wrap-reverse. Taffy falls back to start.
        if self.container_is_flex
            && self.container_is_row
            && self.style.layout.flex_wrap == mg::FlexWrap::WrapReverse
            && self.parent_size.1.is_none()
            && self.measured.min_height.unwrap_or(0.) == 0.
            && self.measured.max_height.is_some()
            && matches!(
                alignment,
                None | Some(AlignContent::STRETCH | AlignContent::SPACE_BETWEEN)
            )
        {
            return Some(AlignContent::FLEX_START);
        }
        alignment
    }
    fn align_items(&self) -> Option<AlignItems> {
        if self.formatting() {
            self.flex_alignment(self.style.layout.align_items)
        } else {
            None
        }
    }
    fn justify_content(&self) -> Option<JustifyContent> {
        if self.justify_as_flex_start {
            Some(JustifyContent::FLEX_START)
        } else if self.formatting() {
            self.content_justification().ok().flatten()
        } else {
            None
        }
    }
}
impl FlexboxItemStyle for StyleView<'_> {
    fn flex_basis(&self) -> Dimension {
        if !self.item_box() {
            return Dimension::auto();
        }
        if let Some(width) = self.measured.row_basis {
            return Dimension::length(width);
        }
        if let Some(k) = self.style.layout.flex_basis_intrinsic {
            return intrinsic_dimension(k);
        }
        match &self.used_flex_basis() {
            mg::FlexBasis::Length(value) if !self.container_is_row => self.captioned_height(value),
            mg::FlexBasis::Length(value) => dimension(value, self.parent_size.0),
            mg::FlexBasis::Auto => Dimension::auto(),
            mg::FlexBasis::Content => {
                if self.flex_content_aspect_ratio_as_auto() {
                    Dimension::auto()
                } else {
                    Dimension::content()
                }
            }
        }
    }
    fn flex_grow(&self) -> f32 {
        if self.item_box() {
            self.style.layout.flex_grow
        } else {
            0.
        }
    }
    fn flex_shrink(&self) -> f32 {
        if self.item_box() {
            self.style.layout.flex_shrink
        } else {
            1.
        }
    }
    fn align_self(&self) -> Option<AlignSelf> {
        if self.item_box() {
            // Unlike auto, normal does not inherit a parent's center/end.
            if self.style.layout.align_self.keyword == mg::AlignKeyword::Normal {
                Some(AlignSelf::STRETCH)
            } else {
                self.flex_alignment(self.style.layout.align_self)
            }
        } else {
            None
        }
    }
}

fn min_track(value: &mg::TrackBreadth, basis: Option<f32>) -> MinTrackSizingFunction {
    match value {
        mg::TrackBreadth::Auto => MinTrackSizingFunction::auto(),
        mg::TrackBreadth::MinContent => MinTrackSizingFunction::min_content(),
        mg::TrackBreadth::MaxContent => MinTrackSizingFunction::max_content(),
        mg::TrackBreadth::Length(mg::Length::Px(v)) => MinTrackSizingFunction::length(*v),
        mg::TrackBreadth::Length(mg::Length::Percent(v)) => MinTrackSizingFunction::percent(*v),
        mg::TrackBreadth::Length(len @ mg::Length::Calc { .. }) => resolve_calc_against(len, basis)
            .map_or_else(MinTrackSizingFunction::auto, MinTrackSizingFunction::length),
        _ => MinTrackSizingFunction::auto(), // validate rejects unrepresentable minima
    }
}
fn max_track(value: &mg::TrackBreadth, basis: Option<f32>) -> MaxTrackSizingFunction {
    match value {
        mg::TrackBreadth::Auto => MaxTrackSizingFunction::auto(),
        mg::TrackBreadth::MinContent => MaxTrackSizingFunction::min_content(),
        mg::TrackBreadth::MaxContent => MaxTrackSizingFunction::max_content(),
        mg::TrackBreadth::Fr(v) => MaxTrackSizingFunction::fr(*v),
        mg::TrackBreadth::Length(mg::Length::Px(v)) => MaxTrackSizingFunction::length(*v),
        mg::TrackBreadth::Length(mg::Length::Percent(v)) => MaxTrackSizingFunction::percent(*v),
        mg::TrackBreadth::Length(len @ mg::Length::Calc { .. }) => resolve_calc_against(len, basis)
            .map_or_else(MaxTrackSizingFunction::auto, MaxTrackSizingFunction::length),
        mg::TrackBreadth::Length(mg::Length::Auto) => MaxTrackSizingFunction::auto(),
    }
}
fn track(value: &mg::TrackSize, basis: Option<f32>) -> TrackSizingFunction {
    match value {
        mg::TrackSize::Breadth(mg::TrackBreadth::Fr(v)) => MinMax {
            min: MinTrackSizingFunction::auto(),
            max: MaxTrackSizingFunction::fr(*v),
        },
        mg::TrackSize::Breadth(v) => MinMax {
            min: min_track(v, basis),
            max: max_track(v, basis),
        },
        mg::TrackSize::MinMax(min, max) => MinMax {
            min: min_track(min, basis),
            max: max_track(max, basis),
        },
        mg::TrackSize::FitContent(len) => MinMax {
            min: MinTrackSizingFunction::auto(),
            max: match len {
                mg::Length::Px(v) => MaxTrackSizingFunction::fit_content_px(*v),
                mg::Length::Percent(v) => MaxTrackSizingFunction::fit_content_percent(*v),
                mg::Length::Calc { .. } => resolve_calc_against(len, basis).map_or_else(
                    MaxTrackSizingFunction::max_content,
                    MaxTrackSizingFunction::fit_content_px,
                ),
                mg::Length::Auto => MaxTrackSizingFunction::max_content(),
            },
        },
    }
}

#[derive(Clone, Copy)]
pub(super) struct AutoRepeatRef<'a>(&'a mg::GridAutoRepeat, Option<f32>);

impl<'a> GenericRepetition for AutoRepeatRef<'a> {
    type CustomIdent = String;
    type RepetitionTrackList<'b>
        = TrackIter<'b>
    where
        Self: 'b;
    type TemplateLineNames<'b>
        = LineNames<'b>
    where
        Self: 'b;

    fn count(&self) -> RepetitionCount {
        match self.0.mode {
            mg::GridAutoRepeatMode::AutoFill => RepetitionCount::AutoFill,
            mg::GridAutoRepeatMode::AutoFit => RepetitionCount::AutoFit,
        }
    }

    fn tracks(&self) -> Self::RepetitionTrackList<'_> {
        TrackIter(self.0.tracks.iter(), self.1)
    }

    fn lines_names(&self) -> Self::TemplateLineNames<'_> {
        self.0
            .line_names
            .iter()
            .map((|v: &Vec<String>| v.iter()) as fn(&Vec<String>) -> std::slice::Iter<'_, String>)
    }
}

type Component<'a> = GenericGridTemplateComponent<String, AutoRepeatRef<'a>>;
#[derive(Clone)]
pub(super) struct TrackIter<'a>(std::slice::Iter<'a, mg::TrackSize>, Option<f32>);
impl Iterator for TrackIter<'_> {
    type Item = TrackSizingFunction;
    fn next(&mut self) -> Option<Self::Item> {
        self.0.next().map(|value| track(value, self.1))
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.0.size_hint()
    }
}
impl ExactSizeIterator for TrackIter<'_> {}

type LineNames<'a> = std::iter::Map<
    std::slice::Iter<'a, Vec<String>>,
    fn(&Vec<String>) -> std::slice::Iter<'_, String>,
>;

/// Integer repeats are already bounded and expanded by the snapshot; optional
/// `auto-fill` / `auto-fit` is emitted at `insert_index` without allocation.
#[derive(Clone)]
pub(super) struct TemplateIter<'a> {
    tracks: &'a [mg::TrackSize],
    auto_repeat: Option<&'a mg::GridAutoRepeat>,
    basis: Option<f32>,
    index: usize,
    emitted_repeat: bool,
}
impl<'a> TemplateIter<'a> {
    fn new(
        tracks: &'a [mg::TrackSize],
        auto_repeat: Option<&'a mg::GridAutoRepeat>,
        basis: Option<f32>,
    ) -> Self {
        Self {
            tracks,
            auto_repeat,
            basis,
            index: 0,
            emitted_repeat: false,
        }
    }
}
impl<'a> Iterator for TemplateIter<'a> {
    type Item = Component<'a>;
    fn next(&mut self) -> Option<Self::Item> {
        if !self.emitted_repeat
            && let Some(ar) = self.auto_repeat
            && self.index == ar.insert_index
        {
            self.emitted_repeat = true;
            return Some(GenericGridTemplateComponent::Repeat(AutoRepeatRef(
                ar, self.basis,
            )));
        }
        if let Some(value) = self.tracks.get(self.index) {
            self.index += 1;
            return Some(GenericGridTemplateComponent::Single(track(
                value, self.basis,
            )));
        }
        None
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        let total = self.tracks.len() + usize::from(self.auto_repeat.is_some());
        let used = self.index + usize::from(self.emitted_repeat);
        let rem = total.saturating_sub(used);
        (rem, Some(rem))
    }
}
impl ExactSizeIterator for TemplateIter<'_> {}

impl GridContainerStyle for StyleView<'_> {
    type Repetition<'a>
        = AutoRepeatRef<'a>
    where
        Self: 'a;
    type TemplateTrackList<'a>
        = TemplateIter<'a>
    where
        Self: 'a;
    type AutoTrackList<'a>
        = TrackIter<'a>
    where
        Self: 'a;
    type TemplateLineNames<'a>
        = LineNames<'a>
    where
        Self: 'a;
    type GridTemplateAreas<'a>
        = std::iter::Empty<GridTemplateArea<String>>
    where
        Self: 'a;

    fn grid_template_rows(&self) -> Option<TemplateIter<'_>> {
        self.grid()
            .filter(|g| !g.template_rows.is_empty() || g.row_auto_repeat.is_some())
            .map(|g| {
                TemplateIter::new(
                    &g.template_rows,
                    g.row_auto_repeat.as_ref(),
                    self.parent_size.1,
                )
            })
    }
    fn grid_template_columns(&self) -> Option<TemplateIter<'_>> {
        self.grid()
            .filter(|g| !g.template_columns.is_empty() || g.col_auto_repeat.is_some())
            .map(|g| {
                TemplateIter::new(
                    &g.template_columns,
                    g.col_auto_repeat.as_ref(),
                    self.parent_size.0,
                )
            })
    }
    fn grid_auto_rows(&self) -> TrackIter<'_> {
        TrackIter(
            self.grid()
                .map_or(&[][..], |g| g.auto_rows.as_slice())
                .iter(),
            self.parent_size.1,
        )
    }
    fn grid_auto_columns(&self) -> TrackIter<'_> {
        TrackIter(
            self.grid()
                .map_or(&[][..], |g| g.auto_columns.as_slice())
                .iter(),
            self.parent_size.0,
        )
    }
    fn grid_template_areas(&self) -> Option<Self::GridTemplateAreas<'_>> {
        None
    }
    fn grid_template_column_names(&self) -> Option<LineNames<'_>> {
        self.grid()
            .filter(|g| {
                !g.col_line_names.is_empty()
                    && (!g.template_columns.is_empty() || g.col_auto_repeat.is_some())
            })
            .map(|g| {
                g.col_line_names.iter().map(
                    (|v: &Vec<String>| v.iter())
                        as fn(&Vec<String>) -> std::slice::Iter<'_, String>,
                )
            })
    }
    fn grid_template_row_names(&self) -> Option<LineNames<'_>> {
        self.grid()
            .filter(|g| {
                !g.row_line_names.is_empty()
                    && (!g.template_rows.is_empty() || g.row_auto_repeat.is_some())
            })
            .map(|g| {
                g.row_line_names.iter().map(
                    (|v: &Vec<String>| v.iter())
                        as fn(&Vec<String>) -> std::slice::Iter<'_, String>,
                )
            })
    }
    fn grid_auto_flow(&self) -> GridAutoFlow {
        match self
            .grid()
            .map(|g| g.auto_flow)
            .unwrap_or(mg::GridAutoFlow::Row)
        {
            mg::GridAutoFlow::Row => GridAutoFlow::Row,
            mg::GridAutoFlow::Column => GridAutoFlow::Column,
            mg::GridAutoFlow::RowDense => GridAutoFlow::RowDense,
            mg::GridAutoFlow::ColumnDense => GridAutoFlow::ColumnDense,
        }
    }
    fn gap(&self) -> Size<LengthPercentage> {
        self.gap_value()
    }
    fn align_content(&self) -> Option<AlignContent> {
        FlexboxContainerStyle::align_content(self)
    }
    fn justify_content(&self) -> Option<JustifyContent> {
        FlexboxContainerStyle::justify_content(self)
    }
    fn align_items(&self) -> Option<AlignItems> {
        FlexboxContainerStyle::align_items(self)
    }
    fn justify_items(&self) -> Option<JustifyItems> {
        if self.formatting() {
            item_alignment(self.style.layout.justify_items)
                .ok()
                .flatten()
        } else {
            None
        }
    }
}

fn placement(value: &mg::GridLine) -> GridPlacement<String> {
    match value {
        mg::GridLine::Auto => GridPlacement::Auto,
        mg::GridLine::Line(n) => taffy::style_helpers::line(*n),
        mg::GridLine::Span(n) => taffy::style_helpers::span(*n),
        mg::GridLine::NamedLine(name, n) => GridPlacement::NamedLine(name.clone(), *n),
        mg::GridLine::NamedSpan(name, n) => GridPlacement::NamedSpan(name.clone(), *n),
    }
}
impl GridItemStyle for StyleView<'_> {
    fn grid_row(&self) -> Line<GridPlacement<String>> {
        if self.item_box() {
            Line {
                start: placement(&self.style.layout.grid_row[0]),
                end: placement(&self.style.layout.grid_row[1]),
            }
        } else {
            Line {
                start: GridPlacement::Auto,
                end: GridPlacement::Auto,
            }
        }
    }
    fn grid_column(&self) -> Line<GridPlacement<String>> {
        if self.item_box() {
            Line {
                start: placement(&self.style.layout.grid_column[0]),
                end: placement(&self.style.layout.grid_column[1]),
            }
        } else {
            Line {
                start: GridPlacement::Auto,
                end: GridPlacement::Auto,
            }
        }
    }
    fn align_self(&self) -> Option<AlignSelf> {
        if !self.item_box() {
            return None;
        }
        if self.style.layout.align_self.keyword == mg::AlignKeyword::Normal {
            Some(
                if self.style.height != mg::Length::Auto
                    || self.style.layout.height_intrinsic.is_some()
                    || self.natural_ratio.is_some()
                    || (self.style.layout.aspect_ratio.is_some()
                        && (self.style.width != mg::Length::Auto
                            || self.style.layout.width_intrinsic.is_some()))
                {
                    AlignSelf::START
                } else {
                    AlignSelf::STRETCH
                },
            )
        } else {
            item_alignment(self.style.layout.align_self).ok().flatten()
        }
    }
    fn justify_self(&self) -> Option<AlignSelf> {
        if self.item_box() {
            if self.style.layout.justify_self.keyword == mg::AlignKeyword::Normal {
                Some(
                    if self.style.width != mg::Length::Auto
                        || (self.style.layout.aspect_ratio.is_some()
                            && (self.style.height != mg::Length::Auto
                                || self.style.layout.height_intrinsic.is_some()))
                    {
                        AlignSelf::START
                    } else {
                        AlignSelf::STRETCH
                    },
                )
            } else {
                item_alignment(self.style.layout.justify_self)
                    .ok()
                    .flatten()
            }
        } else {
            None
        }
    }
}

#[cfg(test)]
#[path = "physical_justify_tests.rs"]
mod physical_justify_tests;

#[cfg(test)]
mod tests {
    use super::*;

    fn computed(css: &str) -> mg::ComputedStyle {
        let doc = crate::document::parse(
            &format!("<html><body><div id=x style='{css}'></div></body></html>"),
            "https://fixture.example/",
        );
        let id = doc.query_selector(0, "#x").unwrap().unwrap();
        mg::compute_styles(&doc, &doc.stylesheets, (1024., 768.))
            .unwrap()
            .swap_remove(id)
    }

    #[test]
    fn root_content_strips_outer_box_but_preserves_formatting() {
        let s = computed(
            "display:flex;position:absolute;left:3px;width:40%;height:100px;padding:5px;margin:7px;border:2px solid;gap:12px 6px;flex-direction:column;align-items:safe center",
        );
        let root = StyleView::root_content(&s);
        assert!(root.validate().is_ok());
        assert_eq!(
            root.size(),
            Size {
                width: Dimension::auto(),
                height: Dimension::auto()
            }
        );
        assert_eq!(root.padding(), rect([LengthPercentage::length(0.); 4]));
        assert_eq!(root.margin(), rect([LengthPercentageAuto::length(0.); 4]));
        assert_eq!(root.border(), rect([LengthPercentage::length(0.); 4]));
        assert_eq!(root.position(), Position::Relative);
        assert_eq!(root.inset(), rect([LengthPercentageAuto::auto(); 4]));
        assert_eq!(root.flex_direction(), FlexDirection::Column);
        assert_eq!(
            FlexboxContainerStyle::gap(&root),
            Size {
                width: LengthPercentage::length(6.),
                height: LengthPercentage::length(12.)
            }
        );
        assert_eq!(
            FlexboxContainerStyle::align_items(&root).unwrap().safety,
            AlignmentSafety::Safe
        );
    }

    #[test]
    fn item_and_leaf_keep_physical_edges_percentages_and_intrinsic_ratio() {
        let s = computed(
            "position:absolute;left:25%;top:4px;width:40%;min-width:12px;max-height:80%;margin:1px 2px 3px 4px;padding:5%;border:2px solid;box-sizing:border-box",
        );
        let view = StyleView::item(&s, Some(1.5));
        assert!(view.validate().is_ok());
        let leaf = LeafStyle::from(view);
        assert_eq!(leaf.size().width, Dimension::percent(0.4));
        assert_eq!(leaf.margin().left, LengthPercentageAuto::length(4.));
        assert_eq!(leaf.margin().bottom, LengthPercentageAuto::length(3.));
        assert_eq!(leaf.inset().left, LengthPercentageAuto::percent(0.25));
        assert_eq!(leaf.padding().top, LengthPercentage::percent(0.05));
        assert_eq!(leaf.box_sizing(), BoxSizing::BorderBox);
        assert_eq!(leaf.position(), Position::Absolute);
        assert_eq!(leaf.aspect_ratio(), Some(1.5));
        assert!(leaf.is_compressible_replaced());
        fn assert_copy<T: Copy>() {}
        assert_copy::<LeafStyle>();
        assert!(std::mem::size_of::<LeafStyle>() < std::mem::size_of::<taffy::Style>());
    }

    #[test]
    fn max_content_replaced_width_is_measured_without_border_box_ratio_transfer() {
        for sizing in ["content-box", "border-box"] {
            let s = computed(&format!(
                "width:max-content;height:74px;box-sizing:{sizing};padding:5px;border:2px solid"
            ));
            let view = StyleView::item(&s, Some(2.));
            assert!(view.validate().is_ok());
            assert_eq!(view.size().width, Dimension::max_content());
            assert_eq!(view.size().height, Dimension::length(74.));
            assert_eq!(view.aspect_ratio(), None);
            assert!(view.is_compressible_replaced());
            let leaf = LeafStyle::from(view);
            assert_eq!(leaf.aspect_ratio(), None);
            assert!(leaf.is_compressible_replaced());
        }
        for width in ["auto", "fit-content", "80px"] {
            let s = computed(&format!("width:{width};height:74px;box-sizing:border-box"));
            assert_eq!(StyleView::item(&s, Some(2.)).aspect_ratio(), Some(2.));
        }
    }

    #[test]
    fn anonymous_items_do_not_inherit_parent_constraints_or_unsupported_position() {
        let mut s = computed(
            "display:grid;position:fixed;width:100px;grid-column:span 8;flex:2 3 20%;align-self:end;grid-template-columns:repeat(12,1fr)",
        );
        s.layout.unsupported = true;
        let anon = StyleView::anonymous(&s);
        assert!(anon.validate().is_ok());
        assert_eq!(anon.flex_grow(), 0.);
        assert_eq!(anon.flex_shrink(), 1.);
        assert_eq!(anon.flex_basis(), Dimension::auto());
        assert_eq!(GridItemStyle::align_self(&anon), None);
        assert_eq!(anon.grid_column().start, GridPlacement::Auto);
        assert!(anon.grid_template_columns().is_none());
        assert_eq!(anon.grid_auto_columns().len(), 0);
    }

    #[test]
    fn static_insets_are_ignored_and_content_box_is_the_css_default() {
        let s = computed("left:10px;top:20%;width:100px");
        let view = StyleView::item(&s, None);
        assert_eq!(view.box_sizing(), BoxSizing::ContentBox);
        assert_eq!(view.position(), Position::Relative);
        assert_eq!(view.inset(), rect([LengthPercentageAuto::auto(); 4]));
    }

    #[test]
    fn tracks_are_borrowed_exact_iterators_and_keep_fraction_minmax_semantics() {
        let s = computed(
            "display:grid;grid-template-columns:repeat(12,minmax(0,1fr));grid-auto-rows:20px 10%;grid-auto-flow:column dense;grid-column:2 / span 8;grid-row:-1 / auto",
        );
        let view = StyleView::item(&s, None);
        assert!(view.validate().is_ok());
        let mut tracks = view.grid_template_columns().unwrap();
        assert_eq!(tracks.len(), 12);
        match tracks.next().unwrap() {
            GenericGridTemplateComponent::Single(t) => {
                assert_eq!(t.min, MinTrackSizingFunction::length(0.));
                assert_eq!(t.max, MaxTrackSizingFunction::fr(1.));
            }
            _ => panic!("integer repeat was not flattened"),
        }
        assert_eq!(tracks.len(), 11);
        assert_eq!(tracks.clone().count(), 11);
        assert_eq!(view.grid_auto_rows().len(), 2);
        assert_eq!(view.grid_auto_flow(), GridAutoFlow::ColumnDense);
        assert_eq!(view.grid_column().end, taffy::style_helpers::span(8));
        assert_eq!(view.grid_row().start, taffy::style_helpers::line(-1));
        assert!(view.grid_template_row_names().is_none());
        assert!(view.grid_template_areas().is_none());
        let fr = track(&mg::TrackSize::Breadth(mg::TrackBreadth::Fr(2.)), None);
        assert_eq!(fr.min, MinTrackSizingFunction::auto());
        assert_eq!(fr.max, MaxTrackSizingFunction::fr(2.));
    }

    #[test]
    fn unsupported_semantics_are_rejected_before_layout() {
        for css in [
            "position:fixed",
            "align-items:last baseline",
            "width:min(50%, 10px)",
        ] {
            assert!(
                StyleView::item(&computed(css), None).validate().is_err(),
                "{css}"
            );
        }
        for css in ["position:sticky", "width:calc(50% + 10px)"] {
            assert!(
                StyleView::item(&computed(css), None).validate().is_ok(),
                "{css}"
            );
        }
        // Migrate the old Left refusal to its actual inert block behavior;
        // all unrelated unsupported cases above retain their assertions.
        let inert = computed("justify-content:left");
        let view = StyleView::item(&inert, None);
        assert!(view.validate().is_ok());
        assert_eq!(FlexboxContainerStyle::justify_content(&view), None);
        let mut s = computed("display:flex");
        s.layout.flex_grow = f32::NAN;
        assert!(StyleView::item(&s, None).validate().is_err());
        s.layout.flex_grow = 0.;
        assert!(StyleView::item(&s, Some(f32::INFINITY)).validate().is_err());
        s.layout.grid_row = [mg::GridLine::Line(0), mg::GridLine::Auto];
        assert!(StyleView::item(&s, None).validate().is_err());
    }

    #[test]
    fn flex_content_is_distinct_from_auto_and_self_normal_does_not_inherit() {
        let s = computed("flex-basis:content;width:120px;align-self:normal;justify-self:normal");
        let view = StyleView::item(&s, None);
        assert!(view.validate().is_ok());
        assert_eq!(view.flex_basis(), Dimension::content());
        assert_ne!(view.flex_basis(), Dimension::auto());
        assert_eq!(
            FlexboxItemStyle::align_self(&view),
            Some(AlignSelf::STRETCH)
        );
        assert_eq!(GridItemStyle::justify_self(&view), Some(AlignSelf::START));
        assert_eq!(GridItemStyle::align_self(&view), Some(AlignSelf::STRETCH));
        assert_eq!(
            GridItemStyle::align_self(&StyleView::item(&s, Some(1.5))),
            Some(AlignSelf::START)
        );
        let auto = computed("align-self:auto;justify-self:auto");
        let view = StyleView::item(&auto, None);
        assert_eq!(FlexboxItemStyle::align_self(&view), None);
        assert_eq!(GridItemStyle::align_self(&view), None);
        assert_eq!(GridItemStyle::justify_self(&view), None);
    }

    #[test]
    fn intrinsic_min_width_requires_measurement_without_clearing_other_loss() {
        for css in [
            "min-width:min-content",
            "min-width:max-content;box-sizing:border-box;padding:5px",
        ] {
            let s = computed(css);
            assert!(s.layout.min_width_intrinsic.is_some());
            let view = StyleView::item(&s, None);
            assert!(view.validate().is_err());
            assert!(view.with_intrinsic_min_width(f32::NAN).validate().is_err());
            let resolved = view.with_intrinsic_min_width(123.);
            assert!(resolved.validate().is_ok());
            assert_eq!(
                resolved.min_size().width,
                LengthPercentageAuto::length(123.)
            );
            assert_eq!(
                LeafStyle::from(resolved).min_size().width,
                LengthPercentageAuto::length(123.)
            );
            assert_eq!(
                StyleView::root_content(&s).min_size().width,
                LengthPercentageAuto::auto()
            );
        }
        let s = computed("min-width:min-content;width:min(50%, 3px)");
        assert!(s.layout.unsupported);
        assert!(
            StyleView::item(&s, None)
                .with_intrinsic_min_width(123.)
                .validate()
                .is_err()
        );
    }

    #[test]
    fn fit_content_width_is_a_keyword_not_auto_or_a_root_constraint() {
        let s = computed("width:fit-content;box-sizing:border-box;padding:5px");
        assert!(s.layout.width_fit_content);
        let view = StyleView::item(&s, None);
        assert!(view.validate().is_ok());
        assert_eq!(view.size().width, Dimension::fit_content());
        assert_eq!(LeafStyle::from(view).size().width, Dimension::fit_content());
        assert_eq!(StyleView::root_content(&s).size().width, Dimension::auto());
        let min_c = computed("width:min-content;height:fit-content");
        let min_view = StyleView::item(&min_c, None);
        assert!(min_view.validate().is_ok());
        assert_eq!(min_view.size().width, Dimension::min_content());
        assert_eq!(min_view.size().height, Dimension::fit_content());
        for css in [
            "width:fit-content(40px)",
            "width:fit-content;height:min(50%, 3px)",
        ] {
            assert!(
                StyleView::item(&computed(css), None).validate().is_err(),
                "{css}"
            );
        }
    }

    #[test]
    fn auto_and_scroll_retain_scroll_container_sizing_for_static_paint() {
        for css in ["overflow:auto", "overflow:scroll"] {
            let s = computed(css);
            let view = StyleView::item(&s, None);
            assert!(view.validate().is_ok());
            assert_eq!(
                view.overflow(),
                Point {
                    x: Overflow::Scroll,
                    y: Overflow::Scroll
                }
            );
            assert_eq!(LeafStyle::from(view).overflow(), view.overflow());
        }
    }
}
