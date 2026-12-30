//! Integration tests for Milestone 5 CSS Visuals, Grid/Intrinsic Layout, and Clipping/Transforms:
//! 1. Named grid lines, `fit-content(...)` tracks, and `repeat(auto-fill | auto-fit, ...)`
//! 2. Intrinsic box sizing (`min-content`, `max-content`, `fit-content`) and `<canvas>` 300x150 sizing
//! 3. `box-shadow` (outer, inset, blur, spread, stacking) and `text-shadow`
//! 4. Multi-stop linear, repeating-linear, radial, and repeating-radial gradients
//! 5. 2D `transform` (`translate` / `scale`), `clip-path: inset(...)` / `clip: rect(...)`, and `text-overflow: ellipsis`

use mg_sparkle::{
    document::{Document, parse},
    paint::Fonts,
    render::{Controls, Frame, LayoutBox, Viewport, render_scaled},
};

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

fn render_html(body: &str, width: u32, height: u32) -> (Document, Frame) {
    let doc = parse(
        &format!(
            "<!doctype html><html><head><style>\
             html,body{{margin:0;padding:0;background:#ffffff}}\
             *{{margin:0;padding:0;border:0}}\
             </style></head><body>{body}</body></html>"
        ),
        "https://visual.example/",
    );
    let mut f = fonts();
    let frame = render_scaled(
        &doc,
        &mut f,
        Viewport {
            width,
            height,
            scroll: 0,
        },
        &Controls::default(),
        1.0,
    );
    assert!(
        frame.diagnostics.entries.is_empty(),
        "unexpected diagnostics: {:?}",
        frame.diagnostics.entries
    );
    (doc, frame)
}

fn box_of<'a>(doc: &Document, frame: &'a Frame, selector: &str) -> &'a LayoutBox {
    let node = doc.query_selector(0, selector).unwrap().unwrap();
    frame
        .boxes
        .iter()
        .rev()
        .find(|b| b.node == node)
        .unwrap_or_else(|| panic!("missing LayoutBox for {selector}"))
}

fn pixel(frame: &Frame, x: u32, y: u32) -> u32 {
    frame.canvas.pixels[(y * frame.canvas.width + x) as usize]
}

#[test]
fn writing_mode_horizontal_uses_real_logical_axes_and_stylo_cascade() {
    let (doc, frame) = render_html(
        "<style>#row{writing-mode:vertical-rl;display:flex;direction:rtl}\
         @supports (writing-mode: horizontal-tb) {#row{writing-mode:horizontal-tb;\
         inline-size:80px;block-size:30px}}</style>\
         <div id=row><a id=item style='writing-mode:inherit;inline-size:20px;\
         block-size:10px;margin-inline-start:4px;background:blue'></a></div>",
        160,
        80,
    );
    let row = box_of(&doc, &frame, "#row");
    let item = box_of(&doc, &frame, "#item");
    assert_eq!((row.width, row.height), (80, 30));
    assert_eq!(
        (item.x - row.x, item.y - row.y, item.width, item.height),
        (56, 0, 20, 10)
    );
    assert_eq!(pixel(&frame, item.x as u32 + 2, 2) & 0xffffff, 0x0000ff);
}

#[test]
fn writing_mode_nested_feature_queries_keep_horizontal_fallback_visible() {
    let (doc, frame) = render_html(
        r#"<style>
           #label{display:block;width:20px;height:12px}
           @supports (writing-mode: vertical-lr) {#label{display:none}}
           @media screen {
             @supports not (WRITING-MODE: /**/ v\65 rtical-rl !important) {
               #label{width:36px;background:green}
             }
           }
           @supports (writing-mode:tb) or (display:grid) {#label{height:24px}}
           </style><div id=label></div>"#,
        160,
        80,
    );
    let label = box_of(&doc, &frame, "#label");
    assert_eq!((label.width, label.height), (36, 24));
    assert_eq!(pixel(&frame, 12, 12) & 0xffffff, 0x008000);
}

#[test]
fn writing_mode_hidden_subtrees_leave_diagnostics_for_visible_content() {
    use mg_sparkle::style::{StyleDiagnostics, compute_styles_with_diagnostics};
    let doc = parse(
        &format!(
            "<div style='display:none;writing-mode:vertical-rl'>{}</div>\
             <p id=visible style='writing-mode:vertical-lr'>text</p>",
            "<span>hidden</span>".repeat(70)
        ),
        "https://visual.example/",
    );
    let mut diagnostics = StyleDiagnostics::default();
    compute_styles_with_diagnostics(&doc, &doc.stylesheets, (160., 80.), &mut diagnostics).unwrap();
    let visible = doc.query_selector(0, "#visible").unwrap().unwrap();
    assert_eq!(diagnostics.omitted, 0);
    assert_eq!(diagnostics.entries.len(), 1);
    assert_eq!(diagnostics.entries[0].node, Some(visible));
    assert_eq!(diagnostics.entries[0].kind, "css-unsupported");
    assert!(diagnostics.entries[0].message.contains("writing-mode"));
}

#[test]
fn grid_named_lines_span_and_template_area_implicit_lines_resolve_positions() {
    let (doc, frame) = render_html(
        "<div style='display:grid;width:400px;\
            grid-template-columns:[outer-start] 60px [main-start col] 1fr [col] 80px [main-end outer-end];\
            grid-template-rows:[top] 30px [mid] 50px [bot]'>\
            <div id=hdr style='grid-column:outer-start / outer-end;grid-row:top / mid'></div>\
            <div id=body style='grid-column:main-start / main-end;grid-row:mid / bot'></div>\
            <div id=spanned style='grid-column:col 1 / span 1 col;height:20px'></div>\
         </div>\
         <div style='display:grid;width:300px;grid-template-columns:50px 1fr 70px;grid-template-areas:\"nav hero side\"'>\
            <div id=implicit_hero style='grid-column:hero-start / hero-end;height:25px'></div>\
         </div>",
        420,
        240,
    );
    let hdr = box_of(&doc, &frame, "#hdr");
    let body = box_of(&doc, &frame, "#body");
    let spanned = box_of(&doc, &frame, "#spanned");
    let implicit_hero = box_of(&doc, &frame, "#implicit_hero");

    assert_eq!((hdr.x, hdr.y, hdr.width, hdr.height), (0, 0, 400, 30));
    // 400 - 60 - 80 = 260px for the 1fr track, so main-start..main-end = 260 + 80 = 340px at x=60.
    assert_eq!((body.x, body.y, body.width, body.height), (60, 30, 340, 50));
    // First `col` line is at x=60; `span 1 col` reaches second `col` line at x=320 => width 260.
    assert_eq!((spanned.x, spanned.width), (60, 260));
    // Implicit `hero-start` / `hero-end` from `grid-template-areas`: x=50, width = 300 - 50 - 70 = 180.
    assert_eq!(
        (implicit_hero.x, implicit_hero.width, implicit_hero.height),
        (50, 180, 25)
    );
}

#[test]
fn grid_fit_content_clamps_wide_item_and_preserves_narrow_item() {
    let (doc, frame) = render_html(
        "<div style='display:grid;width:300px;grid-template-columns:fit-content(120px) 1fr'>\
            <div id=narrow><span style='display:inline-block;width:60px;height:20px'></span></div>\
            <div id=narrow_rest style='height:20px'></div>\
         </div>\
         <div style='display:grid;width:300px;grid-template-columns:fit-content(120px) 1fr'>\
            <div id=wide><span style='display:inline-block;width:90px;height:20px'></span> <span style='display:inline-block;width:90px;height:20px'></span></div>\
            <div id=wide_rest style='height:20px'></div>\
         </div>",
        320,
        200,
    );
    assert_eq!(box_of(&doc, &frame, "#narrow").width, 60);
    assert_eq!(box_of(&doc, &frame, "#narrow_rest").width, 240);
    assert_eq!(box_of(&doc, &frame, "#wide").width, 120);
    assert_eq!(box_of(&doc, &frame, "#wide_rest").width, 180);
}

#[test]
fn grid_auto_fill_retains_empty_tracks_while_auto_fit_collapses_them() {
    let (doc, frame) = render_html(
        "<div style='display:grid;width:400px;grid-template-columns:repeat(auto-fill,minmax(100px,1fr))'>\
            <div id=fill1 style='height:20px'></div>\
            <div id=fill2 style='height:20px'></div>\
         </div>\
         <div style='display:grid;width:400px;grid-template-columns:repeat(auto-fit,minmax(100px,1fr))'>\
            <div id=fit1 style='height:20px'></div>\
            <div id=fit2 style='height:20px'></div>\
         </div>",
        420,
        160,
    );
    let fill1 = box_of(&doc, &frame, "#fill1");
    let fill2 = box_of(&doc, &frame, "#fill2");
    assert_eq!((fill1.x, fill1.width), (0, 100));
    assert_eq!((fill2.x, fill2.width), (100, 100));

    let fit1 = box_of(&doc, &frame, "#fit1");
    let fit2 = box_of(&doc, &frame, "#fit2");
    assert_eq!((fit1.x, fit1.width), (0, 200));
    assert_eq!((fit2.x, fit2.width), (200, 200));
}

#[test]
fn intrinsic_sizing_keywords_apply_to_width_height_min_max_and_flex_basis() {
    let (doc, frame) = render_html(
        "<div id=minw style='width:min-content;line-height:20px'>\
            <span style='display:inline-block;width:70px;height:20px'></span> \
            <span style='display:inline-block;width:50px;height:20px'></span>\
         </div>\
         <div style='width:300px'>\
            <div id=maxw style='max-width:max-content'>\
                <div style='width:110px;height:18px'></div>\
            </div>\
         </div>\
         <div id=minh style='height:10px;min-height:max-content'>\
            <div style='width:40px;height:46px'></div>\
         </div>\
         <div style='display:flex;width:300px'>\
            <div id=fb_min style='flex:0 0 min-content;line-height:20px'>\
                <span style='display:inline-block;width:45px;height:20px'></span> \
                <span style='display:inline-block;width:35px;height:20px'></span>\
            </div>\
            <div id=fb_max style='flex:0 0 max-content'>\
                <div style='width:85px;height:20px'></div>\
            </div>\
         </div>",
        340,
        260,
    );
    let minw = box_of(&doc, &frame, "#minw");
    assert_eq!(minw.width, 70);
    assert!(minw.height >= 40, "two wrapped lines expected: {minw:?}");

    assert_eq!(box_of(&doc, &frame, "#maxw").width, 110);
    assert_eq!(box_of(&doc, &frame, "#minh").height, 46);
    assert_eq!(box_of(&doc, &frame, "#fb_min").width, 45);
    assert_eq!(box_of(&doc, &frame, "#fb_max").width, 85);
}

#[test]
fn canvas_element_defaults_to_300x150_and_honors_attributes_and_aspect_ratio() {
    let (doc, frame) = render_html(
        "<canvas id=c_default style='display:block'></canvas>\
         <canvas id=c_attrs width=240 height=120 style='display:block'></canvas>\
         <canvas id=c_scaled width=200 height=100 style='display:block;width:80px'></canvas>\
         <canvas id=c_invalid width='-10' height='bogus' style='display:block'></canvas>",
        450,
        550,
    );
    let c_default = box_of(&doc, &frame, "#c_default");
    let c_attrs = box_of(&doc, &frame, "#c_attrs");
    let c_scaled = box_of(&doc, &frame, "#c_scaled");
    let c_invalid = box_of(&doc, &frame, "#c_invalid");

    assert_eq!((c_default.width, c_default.height), (300, 150));
    assert_eq!((c_attrs.width, c_attrs.height), (240, 120));
    assert_eq!((c_scaled.width, c_scaled.height), (80, 40));
    assert_eq!((c_invalid.width, c_invalid.height), (300, 150));
}

#[test]
fn box_shadow_ignores_nan_alpha_for_sharp_blurred_and_collapsed_masks() {
    use mg_sparkle::paint::{Canvas, RoundedRect};

    let r = RoundedRect::from_raw(0., 0., 10., 10., [(5., 5.); 4]);
    for (offset, blur, spread, inset) in [
        (0., 0., 0., false),
        (3., 0., 0., false),
        (4., 3., 0., false),
        (3., 0., 0., true),
        (0., 0., 6., true),
    ] {
        let mut canvas = Canvas::new(18, 18, 0xffffff);
        canvas.paint_box_shadow(r, r, offset, 0., blur, spread, 0xe82584, f32::NAN, inset, 0);
        assert!(
            canvas.pixels.iter().all(|&p| p == 0xffffff),
            "{offset} {blur} {spread} {inset}"
        );
    }
}

#[test]
fn box_shadow_sharp_edges_share_subsamples_inside_rounded_clips() {
    use mg_sparkle::paint::{Canvas, RoundedRect};

    let border = RoundedRect::from_raw(4., 6., 15., 12., [(6., 4.), (2., 3.), (4., 2.), (0., 0.)]);
    let padding = border.inset([1., 2., 2., 1.]);
    let scroll = 3;
    for scale in [0.75, 1., 1.25, 2.] {
        for inset in [false, true] {
            for (dx, dy, spread) in [
                (0., 0., 0.),
                (2.5, -1., 0.75),
                (-3., 2., -1.25),
                (0., 0., 9.),
            ] {
                let mut c = Canvas::new_scaled(24, 20, 0xffffff, scale);
                let clip = RoundedRect::from_raw(1., 1., 21., 17., [(4., 5.); 4]);
                c.intersect_rounded_clip(clip.to_physical(&c, 0));
                c.paint_box_shadow(border, padding, dx, dy, 0., spread, 0, 0.75, inset, scroll);
                let rect = if inset { padding } else { border };
                let shape = rect
                    .offset_and_spread(dx, dy, if inset { -spread } else { spread })
                    .to_physical(&c, scroll);
                let mask = rect.to_physical(&c, scroll);
                // Compute each point independently, without the full-pixel shortcuts.
                for y in 0..c.height {
                    for x in 0..c.width {
                        let mut hits = 0;
                        for i in 0..16 {
                            let sx = x as f32 + ((i % 4) as f32 + 0.5) / 4.;
                            let sy = y as f32 + ((i / 4) as f32 + 0.5) / 4.;
                            if mask.contains_point(sx, sy) == inset
                                && shape.contains_point(sx, sy) != inset
                            {
                                hits += 1;
                            }
                        }
                        let clip = f32::from(c.rounded_clip_coverage(x, y)) / 255.;
                        let alpha = 0.75 * hits as f32 / 16. * clip;
                        let gray = (255. * (1. - alpha)).round() as u32;
                        assert_eq!(
                            c.pixels[(y * c.width + x) as usize],
                            gray * 0x010101,
                            "{x} {y} at {scale}, inset={inset}, offset=({dx},{dy}), spread={spread}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn box_shadow_renders_outer_masked_blur_inset_clip_and_list_order() {
    let (doc, frame) = render_html(
        "<div id=b1 style='margin:20px;width:40px;height:30px;box-shadow:10px 8px 0px 2px #ff0000'></div>\
         <div id=b2 style='margin:20px;width:40px;height:30px;border:4px solid #00aa00;box-shadow:inset 8px 8px 0px 0px #0000ff, 0px 0px 0px 4px #ff00ff'></div>",
        140,
        180,
    );
    let b1 = box_of(&doc, &frame, "#b1");
    let b2 = box_of(&doc, &frame, "#b2");

    // First box has transparent background: interior must remain white (outer box-shadow masked inside border-box!).
    assert_eq!(
        pixel(&frame, (b1.x + 15) as u32, (b1.y + 15) as u32),
        0xffffff
    );
    // Outer shadow shifted by (+10, +8) with +2px spread paints red outside the right edge:
    assert_eq!(
        pixel(
            &frame,
            (b1.x + b1.width as i32 + 5) as u32,
            (b1.y + 15) as u32
        ),
        0xff0000
    );

    // Second box has 4px green border and both an inset blue shadow and an outer 4px magenta spread ring:
    assert_eq!(
        pixel(&frame, (b2.x - 2) as u32, (b2.y + 10) as u32),
        0xff00ff
    );
    assert_eq!(
        pixel(&frame, (b2.x + 1) as u32, (b2.y + 10) as u32),
        0x00aa00
    );
    assert_eq!(
        pixel(&frame, (b2.x + 6) as u32, (b2.y + 6) as u32),
        0x0000ff
    );
    assert_eq!(
        pixel(&frame, (b2.x + 35) as u32, (b2.y + 25) as u32),
        0xffffff
    );
}

#[test]
fn text_shadow_renders_sharp_and_blurred_shadows_under_glyphs() {
    let (_, frame) = render_html(
        "<div style='padding:10px;font-size:20px;line-height:24px;color:#000000;text-shadow:30px 0px 0px #ff0000'>H</div>\
         <div style='padding:10px;font-size:20px;line-height:24px;color:#000000;text-shadow:0px 14px 4px #0000ff'>H</div>",
        140,
        120,
    );
    assert!(
        frame.canvas.pixels[..140 * 48].contains(&0xff0000),
        "expected sharp red text-shadow pixels in upper row"
    );
    let blue_tinted = frame.canvas.pixels[140 * 48..]
        .iter()
        .filter(|&&px| {
            let r = (px >> 16) & 0xff;
            let b = px & 0xff;
            b > r && px != 0xffffff && px != 0x000000
        })
        .count();
    assert!(
        blue_tinted > 10,
        "expected blurred blue text-shadow halo pixels, got {blue_tinted}"
    );
}

#[test]
fn gradients_render_multi_stop_midpoint_hint_repeating_and_radial_shapes() {
    let (_, frame) = render_html(
        "<div style='width:100px;height:10px;background:linear-gradient(90deg,#ff0000 0%,10%,#0000ff 100%)'></div>\
         <div style='width:40px;height:40px;background:repeating-radial-gradient(circle at 20px 20px,#ff0000 0px,#ff0000 5px,#00ff00 5px,#00ff00 10px)'></div>",
        120,
        70,
    );
    // With a 10% midpoint hint between red (0%) and blue (100%), at x=50 (50%) blue channel strongly dominates red.
    let mid_px = pixel(&frame, 50, 5);
    let mid_r = (mid_px >> 16) & 0xff;
    let mid_b = mid_px & 0xff;
    assert!(
        mid_b > mid_r + 120,
        "10% color hint should shift midpoint toward blue, got #{mid_px:06x}"
    );

    // Repeating radial rings centered at (20, 10 + 20) = (20, 30):
    // r = 2px -> red, r = 7px -> green, r = 12px -> red, r = 17px -> green.
    assert_eq!(pixel(&frame, 22, 30), 0xff0000);
    assert_eq!(pixel(&frame, 27, 30), 0x00ff00);
    assert_eq!(pixel(&frame, 32, 30), 0xff0000);
    assert_eq!(pixel(&frame, 37, 30), 0x00ff00);
}

#[test]
fn transforms_translate_scale_center_establish_fixed_cb_and_stacking_context() {
    let (doc, frame) = render_html(
        "<div style='position:relative;width:200px;height:120px'>\
            <div id=centered style='position:absolute;left:50%;top:50%;width:80px;height:40px;background:#ff0000;transform:translate(-50%,-50%)'>\
                <div id=fixed_child style='position:fixed;left:4px;top:6px;width:20px;height:10px;background:#00ff00'></div>\
            </div>\
         </div>\
         <div id=scaled style='margin-left:20px;margin-top:10px;width:40px;height:20px;background:#0000ff;transform:scale(2)'></div>",
        260,
        220,
    );
    let centered = box_of(&doc, &frame, "#centered");
    assert_eq!(
        (centered.x, centered.y, centered.width, centered.height),
        (60, 40, 80, 40)
    );
    assert_eq!(pixel(&frame, 100, 60), 0xff0000);

    // `position: fixed` inside a transformed ancestor uses `#centered` as its containing block!
    let fixed_child = box_of(&doc, &frame, "#fixed_child");
    assert_eq!(
        (
            fixed_child.x,
            fixed_child.y,
            fixed_child.width,
            fixed_child.height
        ),
        (64, 46, 20, 10)
    );
    assert_eq!(pixel(&frame, 70, 50), 0x00ff00);

    // `#scaled` untransformed rect is (20, 130, 40, 20) with center (40, 140).
    // `scale(2)` around center produces (0, 120, 80, 40).
    let scaled = box_of(&doc, &frame, "#scaled");
    assert_eq!(
        (scaled.x, scaled.y, scaled.width, scaled.height),
        (0, 120, 80, 40)
    );
    assert_eq!(pixel(&frame, 5, 125), 0x0000ff);
    assert_eq!(pixel(&frame, 75, 155), 0x0000ff);
}

#[test]
fn visually_hidden_clip_rect_and_clip_path_inset_collapse_and_round_clip() {
    let (doc, frame) = render_html(
        "<div style='position:relative;width:120px;height:80px'>\
            <div id=legacy_sr style='position:absolute;left:0;top:0;width:80px;height:40px;background:#ff0000;clip:rect(0,0,0,0)'>Hidden</div>\
            <div id=modern_sr style='width:80px;height:40px;background:#ff0000;clip-path:inset(50%)'>Hidden</div>\
            <div id=inset_box style='width:60px;height:40px;background:#0000ff;clip-path:inset(10px)'></div>\
         </div>",
        160,
        140,
    );
    let legacy_sr = box_of(&doc, &frame, "#legacy_sr");
    let modern_sr = box_of(&doc, &frame, "#modern_sr");
    assert_eq!((legacy_sr.width, legacy_sr.height), (0, 0));
    assert_eq!((modern_sr.width, modern_sr.height), (0, 0));
    assert!(
        !frame.canvas.pixels.contains(&0xff0000),
        "clipped screen-reader-only boxes must paint zero red pixels"
    );

    // `#inset_box` is at y=40..80, x=0..60; `clip-path: inset(10px)` clips it to x=10..50, y=50..70.
    let inset_box = box_of(&doc, &frame, "#inset_box");
    assert_eq!(
        (inset_box.x, inset_box.y, inset_box.width, inset_box.height),
        (10, 50, 40, 20)
    );
    assert_eq!(pixel(&frame, 5, 60), 0xffffff);
    assert_eq!(pixel(&frame, 20, 60), 0x0000ff);
    assert_eq!(pixel(&frame, 55, 60), 0xffffff);
}

#[test]
fn text_overflow_ellipsis_truncates_single_line_hidden_overflow_with_ellipsis_glyph() {
    let (_, frame) = render_html(
        "<div id=ell style='width:90px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;font-size:14px;line-height:20px;color:#112233'>\
            Supercalifragilisticexpialidocious long single line text\
         </div>",
        240,
        40,
    );
    let joined: String = frame.text_runs.iter().map(|r| r.text.as_str()).collect();
    assert!(
        joined.ends_with('…'),
        "expected truncated text runs to end with ellipsis, got {joined:?}"
    );
    for run in &frame.text_runs {
        assert!(
            run.x + run.width as i32 <= 92,
            "ellipsized text run overflowed 90px container: {run:?}"
        );
    }
    // Pixels well to the right of the 90px box must remain untouched white.
    assert_eq!(pixel(&frame, 120, 10), 0xffffff);
}

#[test]
fn column_wrap_max_content_uses_line_widths_and_gap() {
    for display in ["flex", "inline-flex"] {
        for (flow, left, right) in [
            ("column wrap", 0, 38),
            ("column-reverse wrap", 0, 38),
            ("column wrap-reverse", 69, 0),
        ] {
            let (doc, frame) = render_html(
                &format!(
                    "<div id=wrap style='display:{display};flex-flow:{flow};height:60px;\
                width:max-content;column-gap:5px;align-content:space-around;background:green'>\
                <div id=a style='width:33px;flex:0 0 40px'></div>\
                <div id=b style='width:64px;flex:0 0 40px'></div></div>"
                ),
                180,
                120,
            );
            let wrap = box_of(&doc, &frame, "#wrap");
            assert_eq!((wrap.width, wrap.height), (102, 60), "{display} {flow}");
            assert_eq!(box_of(&doc, &frame, "#a").x - wrap.x, left);
            assert_eq!(box_of(&doc, &frame, "#b").x - wrap.x, right);
            assert_eq!(pixel(&frame, 101, 30) & 0xffffff, 0x008000);
            assert_eq!(pixel(&frame, 102, 30) & 0xffffff, 0xffffff);
        }
    }
}

#[test]
fn column_wrap_intrinsic_width_uses_definite_content_height_only() {
    for (parent, sizing, expected) in [
        ("", "height:68px", 70),
        ("", "height:80px;max-height:68px", 70),
        ("", "height:68px;min-height:72px", 46),
        (
            "",
            "height:80px;box-sizing:border-box;padding:5px 0;border:1px solid",
            72,
        ),
        ("height:136px", "height:50%", 70),
        ("", "height:50%", 46),
        ("", "height:auto", 46),
        ("", "height:68px;flex-wrap:nowrap", 46),
        ("", "height:68px;width:min-content", 46),
        ("", "height:68px;width:fit-content", 70),
        ("", "height:68px;width:95px;max-width:max-content", 70),
        ("", "height:68px;width:25px;min-width:max-content", 70),
    ] {
        let (doc, frame) = render_html(
            &format!(
                "<section style='{parent}'><div id=wrap style='display:flex;flex-flow:column wrap;\
            width:max-content;{sizing}'>\
            <div style='width:46px;flex:0 0 36px'></div>\
            <div style='width:24px;flex:0 0 36px'></div></div></section>"
            ),
            180,
            180,
        );
        assert_eq!(
            box_of(&doc, &frame, "#wrap").width,
            expected,
            "{parent} {sizing}"
        );
    }
}

#[test]
fn column_wrap_uses_visual_order_and_constrained_item_contributions() {
    let (doc, frame) = render_html(
        "<div id=wrap style='display:flex;flex-flow:column wrap;width:max-content;\
        height:60px;gap:4px 7px'>\
        <div style='height:35px;width:23px'></div>\
        <div id=last style='order:2;height:60px;max-width:31px'><div style='width:85px'></div></div>\
        <div id=middle style='order:1;height:21px'><div style='width:47px'></div></div></div>",
        180,
        120,
    );
    assert_eq!(box_of(&doc, &frame, "#wrap").width, 85);
    assert_eq!(box_of(&doc, &frame, "#last").x, 54);
    assert_eq!(box_of(&doc, &frame, "#middle").y, 39);
}

#[test]
fn column_item_height_overridden_by_flex_basis_preserves_descendant_percentage_rules() {
    for (container, basis, expected) in [
        ("", "content", 0),
        ("", "0%", 0),
        ("", "50%", 0),
        ("", "calc(50% + 4px)", 0),
        ("", "auto", 40),
        ("", "60px", 30),
        ("height:90px", "content", 45),
        ("height:90px", "50%", 45),
        ("flex-direction:row", "content", 40),
    ] {
        let (doc, frame) = render_html(
            &format!(
                "<section style='display:flex;flex-direction:column;{container}'>\
             <div id=item style='flex:1 1 {basis};height:80px;min-height:0'>\
             <div style='width:35px;height:46px'></div>\
             <div id=percent style='width:35px;height:50%;background:blue'></div>\
             <div id=tail style='width:35px;height:6px;background:green'></div>\
             </div></section>"
            ),
            140,
            180,
        );
        let tail = box_of(&doc, &frame, "#tail");
        assert_eq!(tail.y, 46 + expected, "{container} {basis}");
        assert_eq!(pixel(&frame, 12, tail.y as u32) & 0xffffff, 0x008000);
    }
}

#[test]
fn column_wrap_max_height_limits_lines_without_making_descendants_definite() {
    for (sizing, width, height, x) in [
        ("max-height:70px", 80, 45, 50),
        ("max-height:100px", 50, 90, 0),
        ("max-height:70px;min-height:100px", 50, 100, 0),
        ("max-height:70px;width:min-content", 50, 45, 50),
        (
            "max-height:80px;box-sizing:border-box;padding:5px 0",
            80,
            55,
            50,
        ),
    ] {
        let (doc, frame) = render_html(
            &format!(
                "<div id=wrap style='display:flex;flex-flow:column wrap;width:max-content;{sizing}'>\
             <div style='flex:none;width:50px;height:45px'></div>\
             <div id=second style='flex:none;width:30px;height:45px'></div></div>"
            ),
            180,
            160,
        );
        let wrap = box_of(&doc, &frame, "#wrap");
        assert_eq!((wrap.width, wrap.height), (width, height), "{sizing}");
        assert_eq!(box_of(&doc, &frame, "#second").x, x, "{sizing}");
    }
    let (doc, frame) = render_html(
        "<div id=wrap style='display:flex;flex-flow:column wrap;width:max-content;max-height:75px'>\
        <div style='width:40px;flex:0 0 content;height:75px;min-height:0'>\
        <div style='height:25px'></div>\
        <div style='height:50%'></div><div id=tail style='height:5px'></div></div></div>",
        140,
        120,
    );
    assert_eq!(box_of(&doc, &frame, "#wrap").height, 30);
    assert_eq!(box_of(&doc, &frame, "#tail").y, 25);
}

#[test]
fn column_wrap_stretched_flex_item_uses_allocated_content_height() {
    for (outer, align, width, second_x) in [
        (112, "stretch", 46, 0),
        (64, "stretch", 74, 46),
        (64, "flex-start", 46, 0),
    ] {
        let (doc, frame) = render_html(
            &format!(
                "<div style='display:flex;align-items:{align};height:{outer}px'>\
             <div id=wrap style='display:flex;flex-flow:column wrap;width:max-content;padding:4px 0'>\
             <span style='width:46px;height:48px'></span>\
             <span id=second style='width:28px;height:48px'></span></div></div>"
            ),
            200,
            180,
        );
        assert_eq!(
            box_of(&doc, &frame, "#wrap").width,
            width,
            "{outer} {align}"
        );
        assert_eq!(
            box_of(&doc, &frame, "#second").x,
            second_x,
            "{outer} {align}"
        );
    }
}

#[test]
fn column_wrap_relative_height_cap_uses_the_containing_blocks_content_box() {
    for (parent, cap, expected_w, expected_x, expected_h) in [
        ("height:120px", "max-height:50%", 84, 47, 44),
        (
            "display:flex;align-items:flex-start;height:120px",
            "max-height:50%",
            84,
            47,
            44,
        ),
        ("height:220px", "max-height:50%", 47, 0, 88),
        (
            "height:120px;box-sizing:border-box;padding:10px 0",
            "max-height:75%",
            84,
            47,
            44,
        ),
        ("height:120px", "height:50%", 84, 47, 60),
        ("", "max-height:50%", 47, 0, 88),
    ] {
        let (doc, frame) = render_html(
            &format!(
                "<section id=parent style='width:max-content;{parent}'>\
             <div id=wrap style='display:flex;flex-flow:column wrap;{cap}'>\
             <div style='min-width:47px;min-height:44px'></div>\
             <div id=last style='min-width:37px;min-height:44px'></div></div></section>"
            ),
            200,
            240,
        );
        let outer = box_of(&doc, &frame, "#parent");
        let wrap = box_of(&doc, &frame, "#wrap");
        let last = box_of(&doc, &frame, "#last");
        assert_eq!(
            (outer.width, wrap.width, last.x, wrap.height),
            (expected_w, expected_w, expected_x, expected_h),
            "{parent} {cap}"
        );
    }
}

#[test]
fn column_intrinsic_height_ignores_a_preferred_height_overridden_by_flex_basis() {
    for (basis, preferred, expected) in [
        ("content", 100, 48),
        ("content", 20, 48),
        ("0%", 100, 48),
        ("0%", 20, 48),
        ("calc(50% + 4px)", 100, 48),
        ("60px", 100, 60),
        ("60px", 20, 60),
        ("12px", 100, 48),
        ("12px", 20, 20),
        ("auto", 100, 100),
    ] {
        let (doc, frame) = render_html(
            &format!(
                "<section id=outer style='display:flex;flex-direction:column'>\
                 <div id=item style='flex:0 0 {basis};height:{preferred}px'>\
                 <div style='height:48px'></div></div></section>"
            ),
            160,
            160,
        );
        for id in ["#outer", "#item"] {
            assert_eq!(
                box_of(&doc, &frame, id).height,
                expected,
                "{basis} {preferred} {id}"
            );
        }
    }
}

#[test]
fn column_item_intrinsic_width_uses_the_flex_basis_instead_of_the_overridden_height() {
    for (sizing, width, x) in [
        ("height:60px;flex:0 0 120px", 47, 0),
        ("height:120px;flex:0 0 60px;min-height:0", 84, 47),
        ("height:120px;flex:0 0 37.5%;min-height:0", 84, 47),
    ] {
        let (doc, frame) = render_html(
            &format!(
                "<section style='display:flex;flex-direction:column;align-items:flex-start;height:160px'>\
                 <div id=wrap style='display:flex;flex-flow:column wrap;min-width:max-content;width:1px;{sizing}'>\
                 <div style='width:47px;height:44px;flex:none'></div>\
                 <div id=last style='width:37px;height:44px;flex:none'></div></div></section>"
            ),
            180,
            180,
        );
        assert_eq!(box_of(&doc, &frame, "#wrap").width, width, "{sizing}");
        assert_eq!(box_of(&doc, &frame, "#last").x, x, "{sizing}");
    }
}

#[test]
fn overwritten_height_still_caps_the_column_automatic_minimum() {
    for (sizing, height, x) in [
        ("height:160px", 96, 0),
        ("height:60px", 60, 46),
        ("height:60px;min-height:100px", 100, 0),
        ("height:60px;padding:4px 0", 68, 46),
        ("height:60px;padding:4px 0;box-sizing:border-box", 60, 46),
    ] {
        let (doc, frame) = render_html(
            &format!(
                "<section style='display:flex;flex-direction:column;width:92px'>\
                 <div id=wrap style='display:flex;flex-flow:column wrap;flex:1 0 0px;{sizing}'>\
                 <div style='width:46px;flex:1 0 0px'><div style='height:48px'></div></div>\
                 <div id=last style='width:46px;flex:1 0 0px'><div style='height:48px'></div></div></div></section>"
            ),
            180,
            180,
        );
        assert_eq!(box_of(&doc, &frame, "#wrap").height, height, "{sizing}");
        assert_eq!(box_of(&doc, &frame, "#last").x, x, "{sizing}");
    }
}

#[test]
fn stretch_transfers_aspect_ratio_to_intrinsic_width_in_the_correct_box() {
    for layout in [
        "display:inline-flex",
        "display:flex;width:fit-content",
        "display:flex;width:max-content",
    ] {
        for (sizing, width) in [("content-box", 120), ("border-box", 132)] {
            let (doc, frame) = render_html(
                &format!(
                    "<div id=wrap style='{layout};height:72px'>\
                     <div id=child style='aspect-ratio:2 / 1;box-sizing:{sizing};margin:6px;\
                     padding:2px;border:4px solid green'></div></div>"
                ),
                180,
                140,
            );
            let child = box_of(&doc, &frame, "#child");
            assert_eq!(
                box_of(&doc, &frame, "#wrap").width,
                width,
                "{layout} {sizing}"
            );
            assert_eq!(
                (child.width, child.height),
                (width - 12, 60),
                "{layout} {sizing}"
            );
        }
    }
}

#[test]
fn definite_column_basis_respects_an_explicit_minimum_and_scroll_overflow() {
    for (sizing, expected) in [
        ("flex:1 1 12px;min-height:0", 12),
        ("flex:1 0 12px;min-height:22px", 22),
        ("flex:1 0 12px;overflow:hidden", 12),
        ("flex:1 0 12px;overflow:clip", 20),
        ("flex:1 0 0%;min-height:0", 48),
    ] {
        let (doc, frame) = render_html(
            &format!(
                "<section id=outer style='display:flex;flex-direction:column'>\
                 <div id=item style='height:20px;{sizing}'>\
                 <div style='height:48px'></div></div></section>"
            ),
            160,
            160,
        );
        for id in ["#outer", "#item"] {
            assert_eq!(box_of(&doc, &frame, id).height, expected, "{sizing} {id}");
        }
    }
}

fn plain_frame(prefix: &str, attr: &str) -> (Document, Frame) {
    let html = format!(
        "{prefix}<html><body><div id=row{attr}>Read <a href='/more'>more</a></div>\
         <div hidden id=no>Hidden</div><p id=next>Next</p></body></html>"
    );
    let doc = parse(&html, "https://visual.example/");
    let frame = render_scaled(
        &doc,
        &mut fonts(),
        Viewport {
            width: 204,
            height: 96,
            scroll: 0,
        },
        &Controls::default(),
        1.,
    );
    assert!(frame.diagnostics.entries.is_empty());
    (doc, frame)
}

#[test]
fn plain_html_defaults_survive_an_inert_inline_style() {
    for prefix in [
        "<!doctype html>",
        "\u{feff}\n<!--intro-->\r<!DoCtYpE\tHtML >",
        "<!DOCTYPE html SYSTEM \"about:legacy-compat\">",
        "<!doctype HTML sYstEm\n'about:legacy-compat' >",
    ] {
        let (_, styled) = plain_frame(prefix, " style=''");
        let (doc, plain) = plain_frame(prefix, "");
        assert_eq!(plain.boxes, styled.boxes, "{prefix}");
        assert!(plain.canvas.pixels == styled.canvas.pixels);
        assert_eq!(plain.text_runs, styled.text_runs);
        let row = box_of(&doc, &plain, "#row");
        assert_eq!((row.x, row.width), (8, 188));
        let hidden = doc.query_selector(0, "#no").unwrap().unwrap();
        assert!(!plain.boxes.iter().any(|b| b.node == hidden));
        assert!(plain.hits.iter().any(|hit| hit.x > row.x && hit.y == row.y));
    }
}

#[test]
fn plain_html_leading_bom_never_takes_up_a_line() {
    for prefix in ["<!doctype html>", "<!DOCTYPE html PUBLIC 'legacy'>"] {
        let (_, without) = plain_frame(prefix, " style='color:blue'");
        let (_, with) = plain_frame(&format!("\u{feff}{prefix}"), " style='color:blue'");
        assert_eq!(with.boxes, without.boxes, "{prefix}");
        assert_eq!(with.text_runs, without.text_runs, "{prefix}");
        assert!(with.canvas.pixels == without.canvas.pixels, "{prefix}");
    }
    let doc = parse(
        "<!doctype html><p>a\u{feff}b</p>",
        "https://visual.example/",
    );
    assert!(doc.nodes.iter().any(|node| node.text == "a\u{feff}b"));
    let xml = parse("<!DOCTYPE html><html/>", "https://visual.example/a.xhtml");
    assert!(!xml.has_html_doctype());
}

#[test]
fn plain_html_fragments_keep_readable_flow() {
    let (_, fragment) = plain_frame("", "");
    for prefix in [
        "<!-- <!doctype html> -->",
        "<!doctype html-invalid>",
        "<!doctypehtml>",
        "<!doctype svg>",
        "<!doctype html SYSTEM>",
        "<!doctype html SYSTEM about:legacy-compat>",
        "<!doctype html SYSTEM 'ABOUT:legacy-compat'>",
        "<!doctype html PUBLIC 'about:legacy-compat'>",
        "<!doctype html SYSTEM 'about:legacy-compat' extra>",
    ] {
        let (_, frame) = plain_frame(prefix, "");
        assert!(frame.canvas.pixels == fragment.canvas.pixels, "{prefix}");
    }
    let (_, styled) = plain_frame("", " style=''");
    assert!(fragment.canvas.pixels != styled.canvas.pixels);
}

#[test]
fn plain_html_keeps_readable_text_when_layout_rejects_a_long_word() {
    let body = format!("<p>Readable prefix</p><p>{}</p>", "a".repeat(16_385));
    let paint = |prefix: &str| {
        let doc = parse(&format!("{prefix}{body}"), "https://visual.example/");
        render_scaled(
            &doc,
            &mut fonts(),
            Viewport {
                width: 240,
                height: 96,
                scroll: 0,
            },
            &Controls::default(),
            1.,
        )
    };
    let fragment = paint("");
    let fallback = paint("<!doctype html>");
    assert!(fragment.diagnostics.entries.is_empty());
    assert!(
        fallback
            .diagnostics
            .entries
            .iter()
            .any(|d| d.kind == "layout-fallback")
    );
    assert!(fallback.canvas.pixels == fragment.canvas.pixels);
    assert_eq!(fallback.text_runs, fragment.text_runs);
    assert!(!fallback.text_runs.is_empty());
}

#[test]
fn anonymous_flex_runs_split_at_out_of_flow_boxes_without_allocating_them_space() {
    for (between, split) in [
        ("<span style='display:none'></span>", false),
        ("<span style='display:contents'></span>", false),
        (
            "<span style='position:absolute;width:70px;height:80px'></span>",
            true,
        ),
        ("<span style='position:fixed'></span>", true),
        (
            "<span style='position:absolute;display:none'></span>",
            false,
        ),
        (
            "<span style='display:contents'><b style='position:absolute'></b></span>",
            true,
        ),
        (
            "<b style='position:fixed'></b> <i style='position:absolute'></i>",
            true,
        ),
    ] {
        let (doc, frame) = render_html(
            &format!(
                "<div id=wrap style='display:flex;flex-direction:column;gap:7px;line-height:24px'>\
                 First {between}last</div>"
            ),
            180,
            120,
        );
        let first = frame
            .text_runs
            .iter()
            .find(|run| run.text.contains("First"))
            .unwrap();
        let last = frame
            .text_runs
            .iter()
            .find(|run| run.text.contains("last"))
            .unwrap();
        assert_eq!(last.y - first.y, if split { 31 } else { 0 }, "{between}");
        assert_eq!(
            box_of(&doc, &frame, "#wrap").height,
            if split { 55 } else { 24 },
            "{between}"
        );
    }
}

#[test]
fn anonymous_items_use_flattened_text_sources_for_baselines() {
    let (_, frame) = render_html(
        "<div style='display:flex;align-items:baseline;gap:7px;line-height:24px'>\
         <span style='display:contents'>Start<i style='position:absolute'></i>End</span></div>",
        180,
        80,
    );
    let start = frame
        .text_runs
        .iter()
        .find(|run| run.text == "Start")
        .unwrap();
    let end = frame
        .text_runs
        .iter()
        .find(|run| run.text == "End")
        .unwrap();
    assert_eq!(start.y, end.y);
    assert!((end.x - start.x - start.width as i32 - 7).abs() <= 1);
}

#[test]
fn anonymous_grid_text_uses_rows_only_for_visible_sequences() {
    for (between, gap) in [
        ("<span style='display:none'>ignored</span>", 0),
        (
            "<span style='position:absolute;width:90px;height:75px'></span>",
            29,
        ),
        (
            "<span style='position:fixed'></span> \n <span style='position:absolute'></span>",
            29,
        ),
    ] {
        let (doc, frame) = render_html(
            &format!(
                "<div id=grid style='display:grid;row-gap:9px;line-height:20px'>\
                 First {between}last</div>"
            ),
            200,
            120,
        );
        let y = |text| {
            frame
                .text_runs
                .iter()
                .find(|run| run.text == text)
                .unwrap()
                .y
        };
        assert_eq!(y("last") - y("First"), gap, "{between}");
        assert_eq!(box_of(&doc, &frame, "#grid").height as i32, 20 + gap);
    }
}

#[test]
fn anonymous_text_separator_does_not_count_against_the_flex_item_limit() {
    // Exactly 512 in-flow sources. Only the two text runs have nonzero sizes.
    let (_, frame) = render_html(
        &format!(
            "<div style='display:flex'>{}one<b style='position:absolute'></b>two</div>",
            "<i></i>".repeat(510)
        ),
        200,
        100,
    );
    assert_eq!(
        frame
            .text_runs
            .iter()
            .map(|r| r.text.as_str())
            .collect::<Vec<_>>(),
        ["one", "two"]
    );
}

#[test]
fn adjacent_block_siblings_share_vertical_margins() {
    for (bottom, top, gap) in [
        (16, 16, 16),
        (8, 18, 18),
        (-4, 18, 14),
        (15, -6, 9),
        (-5, -8, -8),
        (0, 10, 10),
    ] {
        let (doc, frame) = render_html(
            &format!(
                "<section id=outer><div style='margin-bottom:{bottom}px;height:24px'></div>\n\
             <div id=b style='margin-top:{top}px;height:12px;background:green'></div></section>"
            ),
            180,
            120,
        );
        let second = box_of(&doc, &frame, "#b");
        assert_eq!(second.y, 24 + gap, "{bottom} {top}");
        assert_eq!(box_of(&doc, &frame, "#outer").height as i32, 36 + gap);
        assert_eq!(pixel(&frame, 5, second.y as u32) & 0xffffff, 0x008000);
    }
}

#[test]
fn float_clearance_uses_the_collapsed_gap_between_block_siblings() {
    // The first block starts either beside the float or immediately below it.
    for (side, first, clear, bottom, top, y) in [
        ("left", "both", "none", 18, 10, 78),
        ("right", "none", "right", 24, 10, 44),
        ("left", "none", "both", 8, 10, 40),
        ("left", "none", "right", 8, 10, 30),
        ("right", "both", "both", -4, -2, 56),
        ("left", "none", "none", 9, -5, 24),
    ] {
        let (doc, frame) = render_html(
            &format!(
                "<section style='overflow:hidden'><div style='float:{side};width:32px;height:40px'></div>\
                 <div style='clear:{first};height:20px;margin-bottom:{bottom}px'></div>\
                 <a id=b href=/target style='display:block;clear:{clear};margin-top:{top}px;\
                 height:12px;background:green'></a></section>"
            ),
            180,
            120,
        );
        let target = box_of(&doc, &frame, "#b");
        assert_eq!(target.y, y, "{side} {first} {clear} {bottom} {top}");
        assert_eq!(
            box_of(&doc, &frame, "section").height as i32,
            (y + 12).max(40)
        );
        assert_eq!(pixel(&frame, 90, y as u32) & 0xffffff, 0x008000);
        assert!(frame.hits.iter().any(|h| (h.y, h.h) == (y, 12)));
    }
}

#[test]
fn empty_block_margins_separate_only_when_clearance_moves_the_block() {
    for (height, before, after, following, y, next) in [
        (8, 2, 0, 0, 22, 23),
        (22, 2, 0, 0, 22, 23),
        (23, 2, 0, 0, 23, 26),
        (30, 2, 0, 0, 30, 33),
        (8, 8, -3, 8, 25, 25),
        (30, 8, -3, 8, 30, 38),
    ] {
        let (doc, frame) = render_html(
            &format!(
                "<section style='overflow:hidden'><div style='float:left;width:32px;height:{height}px'></div>\
                 <div style='height:20px;margin-bottom:{before}px'></div>\
                 <div id=empty style='clear:left;margin:{after}px 0 3px'></div>\
                 <div id=next style='height:4px;margin-top:{following}px;background:blue'></div></section>"
            ),
            180,
            120,
        );
        assert_eq!(box_of(&doc, &frame, "#empty").y, y);
        assert_eq!(box_of(&doc, &frame, "#next").y, next);
        assert_eq!(pixel(&frame, 90, next as u32) & 0xffffff, 0x0000ff);
    }
}

#[test]
fn adjoining_margins_cross_only_empty_flow_and_collapsible_whitespace() {
    for (between, gap) in [
        ("<div style='display:none'></div>", 16),
        ("<span style='position:absolute;height:22px'></span>", 16),
        ("<div style='margin:22px 0 -7px'></div>", 15),
        (
            "<div style='margin-top:22px;margin-bottom:18px;border:1px solid'></div>",
            42,
        ),
        ("<br>", 44),
        ("text", 44),
    ] {
        let (doc, frame) = render_html(
            &format!(
                "<section style='line-height:20px'><div style='margin-bottom:16px;height:24px'></div> {between} \
             <div id=b style='margin-top:8px;height:12px'></div></section>"
            ),
            180,
            120,
        );
        assert_eq!(box_of(&doc, &frame, "#b").y, 24 + gap, "{between}");
    }
}

#[test]
fn flex_and_grid_items_keep_both_vertical_margins() {
    for display in ["flex;flex-direction:column", "grid"] {
        let (doc, frame) = render_html(
            &format!(
                "<div style='display:{display}'><div style='height:10px;margin-bottom:15px'></div>\
             <div id=b style='height:15px;margin-top:10px'></div></div>"
            ),
            180,
            120,
        );
        assert_eq!(box_of(&doc, &frame, "#b").y, 35, "{display}");
    }
}

#[test]
fn adjoining_margins_pass_through_empty_flow_but_not_clipped_text() {
    for (inner, y) in [
        ("", 14),
        (" \n ", 14),
        ("<span style='display:none'>hidden</span>", 14),
        ("<div style='position:absolute;height:10px'></div>", 14),
        ("ink", -2),
    ] {
        let (doc, frame) = render_html(
            &format!(
                "<section id=outer><div style='margin-bottom:16px;height:24px'></div>\
             <div style='height:0;margin:-24px 0 -26px'>{inner}</div>\
             <div id=b style='margin-top:8px;height:12px'></div></section>"
            ),
            180,
            120,
        );
        assert_eq!(box_of(&doc, &frame, "#b").y, y, "{inner:?}");
        assert_eq!(
            box_of(&doc, &frame, "#outer").height as i32,
            y + 12,
            "{inner:?}"
        );
    }
}

#[test]
fn adjoining_margins_match_the_measured_flex_baseline() {
    for (between, gap) in [
        ("", 16),
        ("<div style='margin:22px 0 -7px'></div>", 15),
        ("<div style='margin:22px 0 -7px'> \n </div>", 15),
    ] {
        let (doc, frame) = render_html(
            &format!(
                "<section style='display:flex;align-items:baseline;line-height:20px'>\
               <div id=first><div style='height:24px;margin-bottom:16px'></div>{between}\
               <div id=label style='margin-top:8px'>label</div></div><div>peer</div></section>"
            ),
            220,
            120,
        );
        let y = |text| {
            frame
                .text_runs
                .iter()
                .find(|run| run.text == text)
                .unwrap()
                .y
        };
        assert_eq!(
            box_of(&doc, &frame, "#label").y - box_of(&doc, &frame, "#first").y,
            24 + gap,
            "{between}"
        );
        assert_eq!(y("label"), y("peer"), "{between}");
    }
}

#[test]
fn details_disclosure_text_stays_on_the_first_summary_or_implicit_label() {
    for (attrs, marker) in [("", "▸"), (" open", "▾")] {
        for (contents, label) in [
            ("<summary>Read</summary><summary>More</summary>", "Read"),
            ("<div>Section</div>", "Details"),
        ] {
            let (_, frame) =
                render_html(&format!("<details{attrs}>{contents}</details>"), 240, 120);
            let runs = &frame.text_runs;
            assert_eq!(runs.iter().filter(|r| r.text == marker).count(), 1);
            let word = runs.iter().find(|r| r.text == label).unwrap();
            assert_eq!(runs[0].text, marker);
            assert_eq!(word.y, runs[0].y);
            assert!(word.x > runs[0].x);
        }
    }
}

#[test]
fn row_cross_size_reaches_min_content_queries_with_percentage_height() {
    for (direction, height, width) in [("row", 42, 30 + 76), ("row-reverse", 60, 30 + 112)] {
        for sizing in ["min-content", "max-content", "fit-content"] {
            let (doc, frame) = render_html(
                &format!(
                    "<div id=root style='height:{height}px;width:{sizing};background:green'>\
                      <div id=row style='display:flex;flex-direction:{direction};height:100%'>\
                        <div style='width:30px'></div>\
                        <div id=ratio style='margin:2px 0;aspect-ratio:2/1'></div>\
                      </div></div>"
                ),
                260,
                150,
            );
            for selector in ["#root", "#row"] {
                assert_eq!(
                    box_of(&doc, &frame, selector).width,
                    width,
                    "{sizing} {direction} {selector}"
                );
            }
            let ratio = box_of(&doc, &frame, "#ratio");
            assert_eq!((ratio.width, ratio.height), (width - 30, height - 4));
            assert_eq!(pixel(&frame, width - 1, 0) & 0xffffff, 0x008000);
        }
    }
}

#[test]
fn stretched_flex_items_reserve_padding_and_border_before_placement() {
    // The available cross size is no larger than the margins. In RTL
    // columns the right edge must stay fixed as the border box grows.
    for (flow, size, sizing, limit, expected) in [
        ("column", "height:30px", "content-box", "", (66, 81, 16, 44)),
        (
            "column",
            "height:30px",
            "border-box",
            "min-width:0",
            (66, 81, 16, 30),
        ),
        (
            "column",
            "height:30px",
            "content-box",
            "min-width:8px",
            (58, 81, 24, 44),
        ),
        ("row", "width:30px", "content-box", "", (132, 81, 46, 14)),
        (
            "row",
            "width:30px",
            "border-box",
            "max-height:2px",
            (148, 81, 30, 14),
        ),
        (
            "row",
            "width:30px",
            "content-box",
            "min-height:8px",
            (132, 81, 46, 22),
        ),
    ] {
        let bounds = if flow == "column" {
            "width:4px;height:100px"
        } else {
            "width:100px;height:4px"
        };
        let (doc, frame) = render_html(
            &format!(
                "<section style='display:flex;flex-direction:{flow};align-items:stretch;\
                 direction:rtl;{bounds};margin:80px'>\
                 <a id=a href=/a style='flex:none;box-sizing:{sizing};{size};{limit};\
                 margin:1px 2px 3px 4px;padding:5px 6px;border:2px solid;background:green'></a></section>"
            ),
            360,
            300,
        );
        let a = box_of(&doc, &frame, "#a");
        assert_eq!(
            (a.x, a.y, a.width, a.height),
            expected,
            "{flow} {sizing} {limit}"
        );
        assert!(frame.hits.iter().any(|h| (h.x, h.y, h.w, h.h) == expected));
        assert_eq!(
            pixel(&frame, a.x as u32 + 3, a.y as u32 + 3) & 0xffffff,
            0x008000
        );
    }
}

#[test]
fn row_cross_size_reaches_percentage_canvas_in_stretched_auto_item() {
    for (attr, expected) in [
        ("", 120),
        ("padding:3px;border:2px solid", 110),
        ("align-self:flex-start", 20),
        ("height:35px", 70),
    ] {
        let (doc, frame) = render_html(
            &format!(
                "<div id=row style='display:inline-flex;height:60px'>\
                 <div id=box style='{attr}'><canvas id=picture width=20 height=10 style='width:auto;height:100%'></canvas></div></div>"
            ),
            260,
            140,
        );
        assert_eq!(box_of(&doc, &frame, "#row").width, expected, "{attr}");
        assert_eq!(box_of(&doc, &frame, "#box").width, expected, "{attr}");
        assert_eq!(
            box_of(&doc, &frame, "#picture").width,
            if attr.starts_with("padding") {
                100
            } else {
                expected
            },
            "{attr}"
        );
    }
}

#[test]
fn direct_table_cells_share_the_same_geometry_as_an_explicit_row() {
    for (tag, style) in [
        ("table", ""),
        ("div", "display:table;"),
        ("div", "display:inline-table;"),
    ] {
        let render = |wrap: bool| {
            let cells = "<div id=a style='display:table-cell;width:30px;height:10px;background:green'></div>\
                         \n<span style='display:none'>hidden</span>\
                         <a id=b href='/next' style='display:table-cell;width:45px;height:20px;background:blue'>go</a>";
            let row = if wrap {
                format!("<div style='display:table-row'>{cells}</div>")
            } else {
                cells.to_owned()
            };
            render_html(
                &format!("<{tag} style='{style}border-spacing:2px'>{row}</{tag}>"),
                200,
                100,
            )
        };
        let (direct, frame) = render(false);
        let (explicit, control) = render(true);
        for selector in ["#a", "#b"] {
            let rect = box_of(&direct, &frame, selector);
            let other = box_of(&explicit, &control, selector);
            assert_eq!(
                (rect.x, rect.y, rect.width, rect.height),
                (other.x, other.y, other.width, other.height)
            );
        }
        assert!(
            frame.canvas.pixels == control.canvas.pixels,
            "{tag} {style}"
        );
        assert!(!frame.hits.is_empty());
        assert!(direct.query_selector(0, "tr").unwrap().is_none());
    }
}

#[test]
fn table_flex_item_cannot_be_shrunk_below_its_cells() {
    for (direction, constraint, item, next_y) in [
        ("row", "width:100px", "min-width:50px", 0),
        ("column", "width:50px;height:0", "min-height:0", 50),
    ] {
        let (doc, frame) = render_html(
            &format!(
                "<div style='display:flex;flex-direction:{direction};{constraint}'>\
                 <div id=table style='display:table;{item};background:green'>\
                   <div id=cell style='display:table-cell'><div style='width:100px;height:50px'></div></div>\
                 </div><div id=next style='min-width:0;flex:0 1 50px;background:red'></div></div>"
            ),
            200,
            120,
        );
        let table = box_of(&doc, &frame, "#table");
        let next = box_of(&doc, &frame, "#next");
        assert_eq!((table.width, table.height), (100, 50), "{direction}");
        assert_eq!(next.y, next_y);
        if direction == "row" {
            assert_eq!((next.x, next.width), (100, 0));
        }
        assert_eq!(pixel(&frame, 99, 49) & 0xffffff, 0x008000);
    }
}

#[test]
fn table_without_internal_boxes_keeps_ordinary_content_in_the_flow() {
    for (css, expected_width) in [("width:200px", 100), ("width:50px", 100)] {
        let (doc, frame) = render_html(
            &format!(
                "<div style='display:flex;{css}'>\
                 <div id=table style='display:table;flex:1 0;min-width:0;background:green'>\
                   <div id=content style='width:100px;height:50px'>inside</div>\
                 </div><div style='flex:1 0'></div></div>"
            ),
            240,
            120,
        );
        assert_eq!(
            box_of(&doc, &frame, "#table").width,
            expected_width,
            "{css}"
        );
        assert_eq!(box_of(&doc, &frame, "#content").height, 50);
        assert!(frame.text_runs.iter().any(|run| run.text == "inside"));
        assert_eq!(pixel(&frame, 99, 49) & 0xffffff, 0x008000);
    }
}

#[test]
fn table_cell_preferred_width_shares_space_with_the_neighbor_minimum() {
    for (minimum, width) in [(0, 70), (80, 80)] {
        let (doc, frame) = render_html(
            &format!(
                "<div style='display:flex;flex-direction:column;width:100px'>\
             <div id=t style='display:table;width:100%'>\
               <div id=left style='display:table-cell;width:100px;min-width:{minimum}px'></div>\
               <div id=right style='display:table-cell'><div style='width:30px;height:20px'></div></div>\
             </div></div>"
            ),
            200,
            120,
        );
        let left = box_of(&doc, &frame, "#left");
        let right = box_of(&doc, &frame, "#right");
        assert_eq!(left.width, width);
        assert_eq!((right.x, right.width), (width as i32, 30));
        assert_eq!(box_of(&doc, &frame, "#t").width, width + 30);
    }
}

#[test]
fn table_preferred_column_gets_space_before_auto_columns_grow() {
    for row in [false, true] {
        let cells = "<div id=preferred style='display:table-cell;width:60px'></div>\
             <div id=auto style='display:table-cell'><i style='display:inline-block;width:40px;height:10px'></i>\
             <i style='display:inline-block;width:40px;height:10px'></i></div>";
        let body = if row {
            format!("<div style='display:table-row'>{cells}</div>")
        } else {
            cells.to_owned()
        };
        let (doc, frame) = render_html(
            &format!("<div style='display:table;width:120px'>{body}</div>"),
            200,
            150,
        );
        assert_eq!(box_of(&doc, &frame, "#preferred").width, 60, "{row}");
        assert_eq!(box_of(&doc, &frame, "#auto").width, 60, "{row}");
    }
}

#[test]
fn table_flex_item_uses_final_width_to_measure_line_height() {
    let measure = |width| {
        let (doc, frame) = render_html(
            &format!(
                "<div style='display:flex;width:100px;line-height:20px'>\
             <div id=table style='display:table;width:{width}px;flex:1 1 0'>\
              <div style='display:table-cell'><i style='display:inline-block;width:40px;height:10px'></i>\
              <i style='display:inline-block;width:40px;height:10px'></i></div>\
             </div></div>"
            ),
            220,
            150,
        );
        let bounds = box_of(&doc, &frame, "#table");
        (bounds.width, bounds.height)
    };
    let wide = measure(100);
    assert_eq!(wide.0, 100);
    assert!(wide.1 > 0 && wide.1 < 40);
    assert_eq!(measure(40), wide);
}

#[test]
fn direct_table_cells_keep_the_column_limit_and_mixed_content_diagnostic() {
    let cell = "<span style='display:table-cell;width:1px;height:1px'></span>";
    let draw = |wrapper: &str, children: &str| {
        let doc = parse(
            &format!(
                "<!doctype html><main style='{wrapper}'><div style='display:table'>{children}</div></main>"
            ),
            "https://visual.example/",
        );
        render_scaled(
            &doc,
            &mut fonts(),
            Viewport {
                width: 320,
                height: 100,
                scroll: 0,
            },
            &Controls::default(),
            1.,
        )
    };
    assert!(draw("", &cell.repeat(256)).diagnostics.entries.is_empty());
    assert!(
        draw("display:none", &cell.repeat(257))
            .diagnostics
            .entries
            .is_empty()
    );
    let overflow = draw("", &cell.repeat(257));
    assert!(overflow.diagnostics.entries.iter().any(|d| {
        d.kind == "layout-fallback" && d.message.contains("anonymous table column limit")
    }));
    let mixed = draw("", &format!("{cell}<div>ordinary</div>"));
    assert!(
        mixed.diagnostics.entries.iter().any(|d| {
            d.kind == "css-unsupported" && d.message.contains("Anonymous tables mixed")
        })
    );
}

#[test]
fn table_captions_keep_side_order_and_reserve_space_in_a_stretched_row() {
    for (tag, cells) in [
        ("table", "<td id=cell style='background:#13824c'></td>"),
        (
            "div",
            "<div style='display:table-row'><div id=cell style='display:table-cell;background:#13824c'></div></div>",
        ),
    ] {
        let (doc, frame) = render_html(
            &format!(
                "<div style='display:flex;width:100px;height:100px'>\
                 <{tag} style='display:table;flex:1;border-spacing:0;caption-side:bottom'>\
                 <div id=bottom style='display:table-caption;height:20px;background:blue'></div>\
                 {cells}\
                 <div id=top style='display:table-caption;caption-side:top;height:10px;background:red'></div>\
                 </{tag}></div>"
            ),
            220,
            140,
        );
        for (selector, y, h, color) in [
            ("#top", 0, 10, 0xff0000),
            ("#cell", 10, 70, 0x13824c),
            ("#bottom", 80, 20, 0x0000ff),
        ] {
            let b = box_of(&doc, &frame, selector);
            assert_eq!((b.y, b.width, b.height), (y, 100, h), "{tag} {selector}");
            assert_eq!(pixel(&frame, 99, y as u32 + h - 1) & 0xffffff, color);
        }
    }
}

#[test]
fn table_caption_contributes_to_intrinsic_width_and_sits_outside_grid_height() {
    let (doc, frame) = render_html(
        "<div id=t style='display:table;height:40px;border-spacing:0'>\
         <div style='display:table-caption'><div id=label style='width:80px;height:12px'></div></div>\
         <div id=c style='display:table-cell;width:30px;height:10px;background:green'></div>\
         </div><div id=after style='height:1px'></div>",
        200,
        100,
    );
    let t = box_of(&doc, &frame, "#t");
    assert_eq!((t.width, t.height), (80, 52));
    assert_eq!(box_of(&doc, &frame, "#c").y, 12);
    assert_eq!(box_of(&doc, &frame, "#after").y, 52);
    assert_eq!(pixel(&frame, 79, 51) & 0xffffff, 0x008000);
}

#[test]
fn table_grid_height_uses_the_resolved_content_box_before_captions() {
    for (sizing, outer) in [
        ("box-sizing:border-box;height:50px;border:5px solid", 60),
        ("height:50%", 60),
        ("height:30%;min-height:45px", 55),
    ] {
        let (doc, f) = render_html(
            &format!(
                "<div style='height:100px'><table id=t style='{sizing};width:100px;border-spacing:0'>\
            <caption style='height:10px'></caption><tr><td></td></tr></table></div>"
            ),
            200,
            120,
        );
        assert_eq!(box_of(&doc, &f, "#t").height, outer, "{sizing}");
    }
}

#[test]
fn table_cell_links_are_clipped_after_receiving_their_full_height() {
    for (clip, visible) in [("none", true), ("inset(50%)", false)] {
        let (_, f) = render_html(
            &format!(
                "<div style='display:table;width:40px;height:40px;border-spacing:0'>\
            <a href='/x' style='display:table-cell;width:40px;height:20px;clip-path:{clip}'></a></div>"
            ),
            100,
            80,
        );
        assert_eq!(f.hits.iter().any(|h| h.w > 0 && h.h > 0), visible, "{clip}");
        if visible {
            assert!(f.hits.iter().any(|h| h.h == 40));
        }
    }
}

#[test]
fn nested_bottom_table_captions_keep_their_flow_height() {
    let mut body = "<div style='height:10px'></div>".to_string();
    for _ in 0..21 {
        body = format!(
            "<div style='display:table;width:80px;border-spacing:0'>\
               <div style='display:table-caption;caption-side:bottom'>{body}</div>\
               <div style='display:table-cell;height:1px'></div></div>"
        );
    }
    let (doc, f) = render_html(
        &format!("{body}<div id=after style='height:1px'></div>"),
        100,
        80,
    );
    assert_eq!(box_of(&doc, &f, "#after").y, 31);
}

#[test]
fn table_flex_row_percentages_use_the_grid_without_captions() {
    for (side, y, label_y) in [("top", 20, 0), ("bottom", 0, 200)] {
        let (doc, frame) = render_html(
            &format!(
                "<div style='display:flex;height:220px;width:100px'>\
                 <table style='border-spacing:0;flex:1'>\
                 <caption id=cap style='height:20px;caption-side:{side}'></caption>\
                 <tr id=row style='height:50%'><td id=cell style='height:50%;padding:0'></td></tr>\
                 </table></div>"
            ),
            320,
            240,
        );
        let row = box_of(&doc, &frame, "#row");
        assert_eq!(
            (row.x, row.y, row.width, row.height),
            (0, y, 100, 100),
            "{side}"
        );
        assert_eq!(box_of(&doc, &frame, "#cell").height, 50);
        assert_eq!(box_of(&doc, &frame, "#cap").y, label_y);
    }
}

#[test]
fn late_body_matches_an_explicit_body_for_layout_and_clicks() {
    let before = "<p id=lead>Read this</p><div id=back style='position:absolute;width:80px;height:20px;background:red;z-index:-1'></div>";
    let after = "<a id=item href='/story' style='display:block;width:80px;height:20px;background:green'></a>";
    let body = "<body style='margin:13px;height:140px'>";
    for root in ["", "<html>"] {
        let frame = |markup: &str| {
            let doc = parse(
                &format!(
                    "<!doctype html>{root}<title>Test</title><style>p{{margin:0}}</style>{markup}</body>"
                ),
                "https://visual.example/",
            );
            let f = render_scaled(
                &doc,
                &mut fonts(),
                Viewport {
                    width: 240,
                    height: 180,
                    scroll: 0,
                },
                &Controls::default(),
                1.,
            );
            assert!(f.diagnostics.entries.is_empty());
            (doc, f)
        };
        let (_, control) = frame(&format!("{body}{before}{after}"));
        let (doc, f) = frame(&format!("{before}{body}{after}"));
        let b = doc.query_selector(0, "body").unwrap().unwrap();
        for selector in ["#lead", "#back", "#item"] {
            let id = doc.query_selector(0, selector).unwrap().unwrap();
            assert_eq!(doc.nodes[id].parent, b, "{selector}");
            assert_eq!(box_of(&doc, &f, selector).x, 13, "{selector}");
        }
        let at = box_of(&doc, &f, "#item");
        assert!(f.hits.iter().any(|h| h.x == 13 && h.y == at.y && h.w == 80));
        assert!(f.canvas.pixels == control.canvas.pixels);
        // The two input orders assign different IDs to the same text.
        let lead = doc.query_selector(0, "#lead").unwrap().unwrap();
        assert!(!f.text_runs.is_empty());
        assert_eq!(f.text_runs.len(), control.text_runs.len());
        for (run, expected) in f.text_runs.iter().zip(&control.text_runs) {
            assert_eq!(doc.nodes[run.node].parent, lead);
            assert_eq!(run.node + 1, expected.node);
            assert_eq!(
                (
                    &run.text,
                    run.x,
                    run.y,
                    run.width,
                    run.height,
                    run.font_size
                ),
                (
                    &expected.text,
                    expected.x,
                    expected.y,
                    expected.width,
                    expected.height,
                    expected.font_size
                )
            );
        }
        assert_eq!(
            doc.nodes[b]
                .children
                .iter()
                .map(|&id| doc.nodes[id].tag.as_str())
                .collect::<Vec<_>>(),
            ["p", "div", "a"]
        );
        mg_sparkle::document::project_nodes(doc.nodes, "https://visual.example/").unwrap();
    }
}

#[test]
fn late_body_preserves_metadata_and_merges_only_missing_attributes() {
    let doc = parse(
        "<html><head><title>News</title></head><script></script>\nFirst<body id=page class=first><b>Second</b><body id=other lang=en class=second><em>Third</em></body></html>",
        "https://visual.example/",
    );
    let id = doc.query_selector(0, "#page").unwrap().unwrap();
    let body = &doc.nodes[id];
    assert_eq!(doc.nodes.iter().filter(|n| n.tag == "body").count(), 1);
    assert_eq!(body.attr("class"), Some("first"));
    assert_eq!(body.attr("lang"), Some("en"));
    assert_eq!(doc.nodes[body.children[0]].text, "\nFirst");
    assert_eq!(body.children.len(), 3);
    let script = doc.query_selector(0, "script").unwrap().unwrap();
    assert_eq!(doc.nodes[script].parent, body.parent);
    let fragment =
        mg_sparkle::document::parse_html_fragment("<p>first</p><body id=late><b>second</b></body>");
    assert_eq!(fragment[0].children.len(), 2);
    let xhtml = parse(
        "<html xmlns='http://www.w3.org/1999/xhtml'><p>first</p><body><b>second</b></body></html>",
        "https://visual.example/doc.xhtml",
    );
    assert!(
        !xhtml
            .nodes
            .iter()
            .any(|n| n.tag == "p" && xhtml.nodes[n.parent].tag == "body")
    );
}

#[test]
fn late_body_rejects_template_attributes_and_keeps_the_attribute_limit() {
    let repeated = (0..275)
        .map(|i| format!("<body data-{i}='{i}'>"))
        .collect::<String>();
    let doc = parse(
        &format!("<body id=one><template><body class=bad></body></template>{repeated}<p>ok</p>"),
        "https://visual.example/",
    );
    let id = doc.query_selector(0, "body").unwrap().unwrap();
    let body = &doc.nodes[id];
    assert_eq!(body.attr("class"), None);
    assert_eq!(body.attr("data-254"), Some("254"));
    assert_eq!(body.attr("data-255"), None);
    assert_eq!(body.attributes.len(), 256);
    assert_eq!(doc.nodes.iter().filter(|n| n.tag == "body").count(), 1);
    assert!(doc.query_selector(0, "body p").unwrap().is_some());
    mg_sparkle::document::project_nodes(doc.nodes, "https://visual.example/").unwrap();
}

#[test]
fn late_body_can_follow_an_unclosed_head_and_a_body_end_tag() {
    let doc = parse(
        "<html><head><title>News</title><body id=main><p>one</p></body><body lang=en><p>two</p></body></html>",
        "https://visual.example/",
    );
    let body = doc.query_selector(0, "body").unwrap().unwrap();
    assert_eq!(doc.nodes[doc.nodes[body].parent].tag, "html");
    assert_eq!(doc.nodes[body].attr("lang"), Some("en"));
    assert_eq!(doc.nodes[body].children.len(), 2);
    assert!(doc.query_selector(0, "head title").unwrap().is_some());
    mg_sparkle::document::project_nodes(doc.nodes, "https://visual.example/").unwrap();
}

#[test]
fn late_body_end_tokens_do_not_expose_hidden_content() {
    let doc = parse(
        "<!doctype html><body><div hidden><body></body>secret</div><p>shown</p>",
        "https://visual.example/",
    );
    let secret = doc.nodes.iter().find(|n| n.text == "secret").unwrap();
    assert!(doc.nodes[secret.parent].has("hidden"));
    assert!(doc.query_selector(0, "body p").unwrap().is_some());
    let frame = render_scaled(
        &doc,
        &mut fonts(),
        Viewport {
            width: 200,
            height: 100,
            scroll: 0,
        },
        &Controls::default(),
        1.,
    );
    assert!(frame.text_runs.iter().any(|r| r.text == "shown"));
    assert!(!frame.text_runs.iter().any(|r| r.text.contains("secret")));
}

#[test]
fn late_body_keeps_the_existing_arena_depth_bound() {
    for suffix in ["<body>last", ""] {
        for (count, inner) in [(255, "first"), (254, "<textarea>first</textarea>")] {
            let html = format!(
                "{}{inner}{}{suffix}",
                "<div>".repeat(count),
                "</div>".repeat(count)
            );
            let doc = parse(&html, "https://visual.example/");
            assert!(doc.nodes.iter().any(|n| n.text == "first"));
            assert_eq!(
                doc.nodes.iter().any(|n| n.text == "last"),
                !suffix.is_empty()
            );
            mg_sparkle::document::project_nodes(doc.nodes, "https://visual.example/").unwrap();
        }
    }
}

#[test]
fn late_body_keeps_nonbreaking_spaces_and_decodes_attributes_once() {
    for body in ["", "<body title='one &amp;amp; two'>"] {
        let html = format!("<!doctype html><title>News</title>&nbsp;{body}<p>first</p>");
        let doc = parse(&html, "https://visual.example/");
        let id = doc.query_selector(0, "body").unwrap().unwrap();
        assert_eq!(doc.nodes[doc.nodes[id].children[0]].text, "\u{a0}");
        if !body.is_empty() {
            assert_eq!(doc.nodes[id].attr("title"), Some("one &amp; two"));
        }
    }
    let xml = parse(
        "<html xmlns='http://www.w3.org/1999/xhtml'><body title='one &amp;amp; two'/></html>",
        "https://visual.example/doc.xhtml",
    );
    let id = xml.query_selector(0, "body").unwrap().unwrap();
    assert_eq!(xml.nodes[id].attr("title"), Some("one &amp; two"));
}

#[test]
fn viewport_overflow_keeps_scrolled_links_when_root_tags_are_omitted() {
    let content = "<div style='height:160px'></div>\
            <a href='/news' id=link style='display:block;width:90px;height:30px;background:green'></a>\
            <div style='height:60px'></div>";
    let draw = |root: &str, body: &str, overflow: &str, scale: f32| {
        let doc = parse(
            &format!(
                "<!doctype html>{root}<style>html,body{{margin:0}} body{{height:100px;overflow:{overflow}}}</style>{body}{content}"
            ),
            "https://visual.example/",
        );
        let f = render_scaled(
            &doc,
            &mut fonts(),
            Viewport {
                width: 160,
                height: 100,
                scroll: 150,
            },
            &Controls::default(),
            scale,
        );
        assert!(f.diagnostics.entries.is_empty(), "{:?}", f.diagnostics);
        (doc, f)
    };
    for overflow in ["auto", "scroll", "hidden", "clip"] {
        for scale in [1., 1.25, 2.] {
            let (_, reference) = draw("<html>", "<body>", overflow, scale);
            for body in ["", "<body>"] {
                let (doc, f) = draw("", body, overflow, scale);
                let link = box_of(&doc, &f, "#link");
                assert_eq!(f.content_height, 250, "{overflow},{body},{scale}");
                assert_eq!((link.x, link.y, link.width, link.height), (0, 10, 90, 30));
                assert!(
                    f.hits
                        .iter()
                        .any(|hit| (hit.x, hit.y, hit.w, hit.h) == (0, 10, 90, 30))
                );
                assert_eq!(pixel(&f, 10, 30) & 0xffffff, 0x008000);
                assert!(f.canvas.pixels == reference.canvas.pixels);
            }
        }
    }
}

#[test]
fn viewport_overflow_keeps_an_ordinary_scroll_container_clipped() {
    let doc = parse(
        "<!doctype html><body style='margin:0;overflow:hidden;height:10px'>\
        <main style='height:20px;overflow:hidden'>\
        <a id=link href='/news' style='width:80px;height:70px;display:block;background:green'></a></main>",
        "https://visual.example/",
    );
    let f = render_scaled(
        &doc,
        &mut fonts(),
        Viewport {
            width: 160,
            height: 100,
            scroll: 0,
        },
        &Controls::default(),
        1.,
    );
    assert!(f.diagnostics.entries.is_empty());
    assert_eq!(box_of(&doc, &f, "#link").height, 20);
    assert!(f.hits.iter().any(|hit| hit.h == 20));
    assert_eq!(pixel(&f, 10, 19) & 0xffffff, 0x008000);
    assert_eq!(pixel(&f, 10, 20) & 0xffffff, 0xffffff);
}

#[test]
fn item_edge_rounding_tiles_flex_and_grid_without_overlapping_hits() {
    for layout in [
        "display:flex",
        "display:flex;flex-direction:row-reverse",
        "display:grid;grid-template-columns:repeat(3,1fr)",
    ] {
        for scale in [1., 1.25, 2.] {
            let doc = parse(
                &format!(
                    "<!doctype html><style>body{{margin:0}}a{{height:20px;flex:1 1 0;background:green}}</style>\
                 <div style='{layout};width:100px'><a id=a href='/a'></a>\
                 <a id=b href='/b' style='background:blue'></a><a id=c href='/c'></a></div>"
                ),
                "https://visual.example/",
            );
            let f = render_scaled(
                &doc,
                &mut fonts(),
                Viewport {
                    width: 160,
                    height: 80,
                    scroll: 0,
                },
                &Controls::default(),
                scale,
            );
            assert!(
                f.diagnostics.entries.is_empty(),
                "{layout} {:?}",
                f.diagnostics
            );
            let mut rects = ["#a", "#b", "#c"].map(|s| box_of(&doc, &f, s));
            rects.sort_by_key(|r| r.x);
            assert_eq!(
                rects.map(|r| (r.x, r.width)),
                [(0, 33), (33, 34), (67, 33)],
                "{layout} {scale}"
            );
            for x in 0..=100 {
                let hits = f
                    .hits
                    .iter()
                    .filter(|h| h.x <= x && x < h.x + h.w as i32)
                    .count();
                assert_eq!(hits, usize::from(x < 100), "{layout} {x}");
                let expected = match x {
                    0..=32 | 67..=99 => 0x008000,
                    33..=66 => 0x0000ff,
                    _ => 0xffffff,
                };
                let physical = f.canvas.physical_edge(i64::from(x));
                assert_eq!(
                    pixel(&f, physical as u32, 5) & 0xffffff,
                    expected,
                    "{layout} {scale} {x}"
                );
            }
        }
    }
}

#[test]
fn item_edge_rounding_preserves_partial_rows_and_columns() {
    for (direction, dimension) in [("row", "width"), ("column", "height")] {
        let (doc, f) = render_html(
            &format!(
                "<div style='display:flex;flex-direction:{direction};width:100px;height:100px'>\
             <div style='{dimension}:40px'></div>\
             <a href='/after' id=link style='flex-basis:60%;background:green'></a></div>"
            ),
            160,
            160,
        );
        let r = box_of(&doc, &f, "#link");
        let (x, y, w, h) = if direction == "row" {
            (40, 0, 60, 100)
        } else {
            (0, 40, 100, 60)
        };
        assert_eq!((r.x, r.y, r.width, r.height), (x, y, w, h), "{direction}");
        assert_eq!(pixel(&f, 99, 99) & 0xffffff, 0x008000);
        assert_eq!(pixel(&f, 100, 99) & 0xffffff, 0xffffff);
        assert_eq!(pixel(&f, 99, 100) & 0xffffff, 0xffffff);
        assert!(
            f.hits
                .iter()
                .any(|hit| (hit.x, hit.y, hit.w, hit.h) == (x, y, w, h))
        );
    }
}

#[test]
fn item_edge_rounding_keeps_fractional_sizes_for_descendant_layout() {
    let (doc, f) = render_html(
        "<div style='display:flex;width:30.25px'><div id=outer style='display:flex;flex:1 1 0'>\
         <div id=inner style='width:48%;height:20px;background:green'></div>\
         </div></div>",
        120,
        90,
    );
    // 48% of 30.25 is 14.52, whereas rounding the parent first gives 14.4.
    assert_eq!(box_of(&doc, &f, "#inner").width, 15);
    assert_eq!(box_of(&doc, &f, "#outer").width, 30);
}

#[test]
fn item_edge_rounding_keeps_subpixel_geometry_until_transforms() {
    for (container, link) in [
        ("", "transform-origin:0 0;transform:scaleX(80)"),
        ("transform-origin:0 0;transform:scaleX(80)", ""),
        ("display:flex", "transform-origin:0 0;transform:scaleX(80)"),
        ("display:flex;transform-origin:0 0;transform:scaleX(80)", ""),
    ] {
        let (doc, f) = render_html(
            &format!(
                "<div style='{container}'><a id=scaled href='/scaled' style='display:block;width:0.25px;\
                 height:20px;background:green;{link}'></a></div>"
            ),
            100,
            60,
        );
        assert_eq!(box_of(&doc, &f, "#scaled").width, 20, "{container} {link}");
        let h = f.hits.first().expect("scaled link must be clickable");
        assert_eq!((h.x, h.w), (0, 20), "{container} {link}");
        assert_eq!(pixel(&f, 19, 5) & 0xffffff, 0x008000, "{container} {link}");
        assert_eq!(pixel(&f, 20, 5) & 0xffffff, 0xffffff, "{container} {link}");
    }
}

#[test]
fn item_edge_rounding_clips_in_flow_and_positioned_descendants_together() {
    for extra in ["", "border-radius:2px"] {
        let (doc, f) = render_html(
            &format!(
                "<style>a{{display:block;width:40px;height:10px;background:green}}</style>\
                 <div style='display:flex;width:30.25px'><div style='flex:1;position:relative;\
                 height:20px;overflow:hidden;{extra}'><a id=flow href='/flow'></a>\
                 <a id=abs href='/abs' style='position:absolute;left:0;top:10px'></a></div></div>"
            ),
            100,
            60,
        );
        for (id, y) in [("#flow", 5), ("#abs", 15)] {
            assert_eq!(box_of(&doc, &f, id).width, 30, "{id} {extra}");
            assert_eq!(pixel(&f, 29, y) & 0xffffff, 0x008000);
            assert_eq!(pixel(&f, 30, y) & 0xffffff, 0xffffff);
        }
        assert_eq!(f.hits.len(), 2);
        assert!(f.hits.iter().all(|h| (h.x, h.w) == (0, 30)));
    }
}

#[test]
fn item_edge_rounding_reapplies_clips_after_sticky_and_transform_offsets() {
    for (parent, child) in [
        ("position:sticky;top:10px", ""),
        ("", "transform:translateY(10px)"),
    ] {
        let (doc, f) = render_html(
            &format!(
                "<div style='display:flex;width:30.25px;height:80px'>\
                 <div style='flex:1;height:30px;overflow:hidden;border-radius:2px;{parent}'>\
                 <a id=link href='/moved' style='display:block;width:40px;height:20px;\
                 background:green;{child}'></a></div></div>"
            ),
            100,
            90,
        );
        let link = box_of(&doc, &f, "#link");
        assert_eq!((link.y, link.width), (10, 30), "{parent} {child}");
        assert_eq!(pixel(&f, 29, 15) & 0xffffff, 0x008000);
        assert_eq!(pixel(&f, 30, 15) & 0xffffff, 0xffffff);
        assert_eq!(f.hits.len(), 1);
        assert_eq!((f.hits[0].y, f.hits[0].w), (10, 30));
    }
}

#[test]
fn auto_float_text_uses_margins_padding_and_borders_once() {
    let advance = fonts().width("filler", 16.);
    for side in ["left", "right"] {
        let (doc, f) = render_html(
            &format!(
                "<style>.label{{float:{side};font-size:16px;line-height:20px;margin:0 12px;\
                 padding:0 4px;border:1px solid blue;background:green}}</style>\
                 <div id=first class=label>filler</div><div id=second class=label>filler</div>\
                 <div id=clear style='clear:both;height:10px'></div>"
            ),
            320,
            80,
        );
        let w = advance + 10.;
        for (i, sel) in ["#first", "#second"].into_iter().enumerate() {
            let offset = (w + 24.) * i as f32 + 12.;
            let x = if side == "left" {
                offset
            } else {
                320. - offset - w
            };
            let r = box_of(&doc, &f, sel);
            assert_eq!(
                (r.x, r.width),
                (x.round() as i32, w.ceil() as u32),
                "{side} {sel}"
            );
            let end = (x + w).round() as u32;
            assert_eq!(pixel(&f, end - 1, 8) & 0xffffff, 0x0000ff);
            assert_eq!(pixel(&f, end, 8) & 0xffffff, 0xffffff);
        }
        assert_eq!(box_of(&doc, &f, "#clear").y, 22);
    }
}

#[test]
fn auto_float_resolves_percentage_edges_before_clamping_and_placing_links() {
    for (sizing, max, expected_width) in [
        ("content-box", "none", 74),
        ("border-box", "none", 74),
        ("content-box", "40px", 64),
        ("border-box", "40px", 40),
    ] {
        let (doc, f) = render_html(
            &format!(
                "<div style='width:200px'><a id=first href='/first' style='float:left;\
                 margin:0 10%;padding:0 5%;border:2px solid blue;box-sizing:{sizing};\
                 max-width:{max};overflow:hidden;background:green'>\
                 <span style='display:block;width:50px;height:20px'></span></a>\
                 <a id=next href='/next' style='float:left;width:30px;height:20px;background:red'></a></div>"
            ),
            300,
            80,
        );
        let first = box_of(&doc, &f, "#first");
        let next = box_of(&doc, &f, "#next");
        assert_eq!(
            (first.x, first.width),
            (20, expected_width),
            "{sizing} {max}"
        );
        assert_eq!((next.x, next.y), (40 + expected_width as i32, 0));
        assert_eq!(pixel(&f, 20 + expected_width - 1, 5) & 0xffffff, 0x0000ff);
        assert_eq!(pixel(&f, 20 + expected_width, 5) & 0xffffff, 0xffffff);
        assert_eq!(pixel(&f, next.x as u32, 5) & 0xffffff, 0xff0000);
        assert!(f.hits.iter().any(|h| (h.x, h.w) == (20, expected_width)));
    }
}

#[test]
fn auto_float_shrink_to_fit_tracks_text_limits_and_signed_margins() {
    let min = fonts().width("mmmm", 16.);
    let max = fonts().width("mmmm mmmm", 16.);
    for available in [50, 110, 220] {
        let (doc, f) = render_html(
            &format!(
                "<div style='width:{available}px'><div id=label style='float:left;margin-left:-5px;\
                 margin-right:25px;padding:0 5px;font-size:16px;line-height:20px'>mmmm mmmm</div></div>"
            ),
            240,
            100,
        );
        let label = box_of(&doc, &f, "#label");
        let width = max.min(min.max(available as f32 - 30.)) + 10.;
        assert_eq!(
            (label.x, label.width),
            (-5, width.ceil() as u32),
            "{available}"
        );
        assert_eq!(label.height, if available == 220 { 20 } else { 40 });
    }
}

#[test]
fn auto_float_keeps_explicit_widths_and_transferred_ratio_sizes() {
    for (style, width) in [
        ("width:60px", 74),
        ("width:60px;box-sizing:border-box", 60),
        ("height:30px;aspect-ratio:2/1", 74),
        ("width:fit-content", 44),
        ("width:auto;min-width:60px", 74),
        ("width:max-content", 44),
        ("width:min-content", 44),
    ] {
        let (doc, f) = render_html(
            &format!(
                "<div id=label style='float:right;margin:0 auto;padding:0 5px;\
                 border:2px solid blue;{style}'><div style='width:30px;height:10px'></div></div>"
            ),
            200,
            100,
        );
        let label = box_of(&doc, &f, "#label");
        assert_eq!(
            (label.x, label.width),
            (200 - width as i32, width),
            "{style}"
        );
    }
}

const INLINE_EDGE_FORMATS: [&str; 4] = [
    "display:inline-block",
    "display:inline-flex",
    "display:inline-flex;flex-direction:column",
    "display:inline-grid",
];

#[test]
fn auto_inline_horizontal_edges_count_plain_text_advance_once() {
    let (doc, f) = render_html(
        "<div style='line-height:0'><span id=label style='display:inline-block;\
         font-size:16px;line-height:20px;margin:0 12px;padding:0 4px;border:1px solid blue'>\
         filler</span><span id=next style='display:inline-block;width:10px;height:22px'></span></div>",
        300,
        90,
    );
    let advance = fonts().width("filler", 16.);
    let label = box_of(&doc, &f, "#label");
    assert_eq!((label.x, label.width), (12, (advance + 10.).ceil() as u32));
    assert_eq!(box_of(&doc, &f, "#next").x, (advance + 34.).round() as i32);
}

#[test]
fn auto_inline_horizontal_edges_wrap_the_same_advance_that_hits_and_paints() {
    for format in INLINE_EDGE_FORMATS {
        for (width, x, y) in [(100, 55, 0), (99, 5, 12)] {
            let doc = parse(
                &format!(
                    "<!doctype html><style>body{{margin:0;line-height:0}}\
                     a{{{format};margin:0 5px;padding:0 4px;border-left:1px solid blue;\
                     border-right:1px solid blue;background:green}}\
                     span{{display:block;width:30px;height:12px;flex:none}}</style>\
                     <div id=line style='width:{width}px'><a id=a href='/a'><span></span></a>\
                     <a id=b href='/b'><span></span></a></div>"
                ),
                "https://visual.example/",
            );
            for scale in [1., 1.25, 2.] {
                let f = render_scaled(
                    &doc,
                    &mut fonts(),
                    Viewport {
                        width: 160,
                        height: 80,
                        scroll: 0,
                    },
                    &Controls::default(),
                    scale,
                );
                assert!(
                    f.diagnostics.entries.is_empty(),
                    "{format} {:?}",
                    f.diagnostics
                );
                assert_eq!(
                    box_of(&doc, &f, "#line").height,
                    (y + 12) as u32,
                    "{format} {width}"
                );
                for (id, bx, by) in [("#a", 5, 0), ("#b", x, y)] {
                    let r = box_of(&doc, &f, id);
                    assert_eq!(
                        (r.x, r.y, r.width, r.height),
                        (bx, by, 40, 12),
                        "{format} {width}"
                    );
                    assert!(
                        f.hits
                            .iter()
                            .any(|h| (h.x, h.y, h.w, h.h) == (bx, by, 40, 12))
                    );
                    for (dx, color) in [
                        (-1, 0xffffff),
                        (0, 0x0000ff),
                        (38, 0x008000),
                        (39, 0x0000ff),
                        (40, 0xffffff),
                    ] {
                        let px = f.canvas.physical_edge(i64::from(bx + dx)) as u32;
                        let py = f.canvas.physical_edge(i64::from(by + 5)) as u32;
                        assert_eq!(
                            pixel(&f, px, py) & 0xffffff,
                            color,
                            "{format} {width} {scale} {dx}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn auto_inline_horizontal_edges_obey_signed_margins_and_width_constraints() {
    for format in INLINE_EDGE_FORMATS {
        for (sizing, constraint, border) in [
            ("content-box", "", 54),
            ("content-box", "min-width:45px;max-width:35px", 69),
            ("border-box", "min-width:45px;max-width:35px", 45),
            ("border-box", "max-width:40px", 40),
        ] {
            let (doc, f) = render_html(
                &format!(
                    "<div style='width:200px;line-height:0'><span id=box style='{format};\
                     box-sizing:{sizing};margin:0 -5% 0 10%;padding:0 5%;border:2px solid;{constraint}'>\
                     <span id=child style='display:block;width:30px;height:12px;flex:none'></span></span>\
                     <span id=next style='display:inline-block;width:10px;height:16px'></span></div>"
                ),
                280,
                80,
            );
            let r = box_of(&doc, &f, "#box");
            assert_eq!(
                (r.x, r.width),
                (20, border),
                "{format} {sizing} {constraint}"
            );
            assert_eq!(box_of(&doc, &f, "#child").x, 32, "{format}");
            assert_eq!(box_of(&doc, &f, "#next").x, 10 + border as i32);
        }
    }
}

#[test]
fn auto_inline_horizontal_edges_keep_negative_advances_and_zero_auto_margins() {
    for format in INLINE_EDGE_FORMATS {
        for (margins, x, next) in [
            ("0 -50px 0 5px", 45, 25),
            ("0 auto 0 5px", 45, 75),
            ("0 5px 0 auto", 40, 75),
        ] {
            let (doc, f) = render_html(
                &format!(
                    "<div style='line-height:0'><span style='display:inline-block;width:40px;height:12px'></span>\
                     <span id=auto style='{format};margin:{margins}'>\
                     <span style='display:block;width:30px;height:12px;flex:none'></span></span>\
                     <span id=next style='display:inline-block;width:10px;height:12px'></span></div>"
                ),
                240,
                80,
            );
            let a = box_of(&doc, &f, "#auto");
            assert_eq!((a.x, a.width), (x, 30), "{format} {margins}");
            assert_eq!(box_of(&doc, &f, "#next").x, next, "{format} {margins}");
        }
    }
}

#[test]
fn nested_text_does_not_duplicate_fixed_inline_boxes_when_wrapping() {
    for text in ["", "hi"] {
        for (width, bx, by) in [(276, 146, 0), (275, 8, 18)] {
            let pair = format!("<span class=entry>{text}</span><span class=entry>{text}</span>");
            let (doc, f) = render_html(
                &format!(
                    "<style>.group{{display:inline-block;margin:0 8px;border:1px solid blue}}\
                     .entry{{display:inline-block;width:48px;height:16px;margin:0 6px;\
                     font-size:12px;line-height:16px;background:green}}</style>\
                     <div id=line style='width:{width}px;line-height:0'>\
                     <div id=a class=group>{pair}</div><div id=b class=group>{pair}</div></div>"
                ),
                340,
                90,
            );
            for (selector, x, y) in [("#a", 8, 0), ("#b", bx, by)] {
                let r = box_of(&doc, &f, selector);
                assert_eq!(
                    (r.x, r.y, r.width, r.height),
                    (x, y, 122, 18),
                    "{selector} {width} {text}"
                );
                assert_eq!(pixel(&f, x as u32 + 121, y as u32 + 5) & 0xffffff, 0x0000ff);
            }
            assert_eq!(box_of(&doc, &f, "#line").height, by as u32 + 18);
        }
    }
}

#[test]
fn nested_text_inherits_typography_without_adding_outer_edges() {
    let mut font = fonts();
    for keyword in ["min-content", "max-content", "fit-content"] {
        for size in [12., 24.] {
            let (doc, f) = render_html(
                &format!(
                    "<div id=outer style='width:{keyword}'><div id=inner style='font-size:{size}px;\
                     margin:0 12px;padding:0 4px;border:1px solid blue'>filler</div></div>"
                ),
                320,
                90,
            );
            let width = font.width("filler", size);
            assert_eq!(
                box_of(&doc, &f, "#outer").width,
                (width + 34.).ceil() as u32,
                "{keyword} {size}"
            );
            let child = box_of(&doc, &f, "#inner");
            assert_eq!((child.x, child.width), (12, (width + 10.).ceil() as u32));
        }
    }
}

#[test]
fn nested_text_preserves_anonymous_space_without_box_edges() {
    let (doc, f) = render_html(
        "<div id=outer style='width:max-content'><div style='margin:0 15px;font-size:16px'>\
         <span style='display:inline-block;width:20px;height:10px'></span> \
         <span style='display:inline-block;width:30px;height:10px'></span></div></div>",
        340,
        80,
    );
    let space = fonts().width(" ", 16.);
    assert_eq!(
        box_of(&doc, &f, "#outer").width,
        (80. + space).ceil() as u32
    );
}
#[test]
fn inline_block_baseline_aligns_labels_and_moves_their_link_targets() {
    let doc = parse(
        "<!doctype html><style>body{margin:0;line-height:0}a{display:inline-block;\
         text-decoration:none}#small{width:48px;font:14px/14px sans-serif;background:green}\
         #tall{width:68px;height:46px;font:22px/22px sans-serif;background:blue}</style>\
         <div id=line><a id=small href=/small>Go</a><a id=tall href=/tall>Now</a></div>",
        "https://visual.example/",
    );
    for scale in [1., 1.25, 2.] {
        let frame = render_scaled(
            &doc,
            &mut fonts(),
            Viewport {
                width: 180,
                height: 100,
                scroll: 0,
            },
            &Controls::default(),
            scale,
        );
        assert!(
            frame.diagnostics.entries.is_empty(),
            "{:?}",
            frame.diagnostics
        );
        assert_eq!(box_of(&doc, &frame, "#line").height, 46);
        for (selector, x, y, w, h) in [("#small", 0, 8, 48, 14), ("#tall", 48, 0, 68, 46)] {
            let r = box_of(&doc, &frame, selector);
            assert_eq!(
                (r.x, r.y, r.width, r.height),
                (x, y, w, h),
                "{selector} {scale}"
            );
            assert!(
                frame
                    .hits
                    .iter()
                    .any(|hit| (hit.x, hit.y, hit.w, hit.h) == (x, y, w, h))
            );
        }
        for (y, color) in [(7, 0xffffff), (8, 0x008000), (21, 0x008000), (22, 0xffffff)] {
            let py = frame.canvas.physical_edge(y) as u32;
            let px = frame.canvas.physical_edge(43) as u32;
            assert_eq!(pixel(&frame, px, py) & 0xffffff, color, "{scale} {y}");
        }
    }
}

#[test]
fn inline_block_baseline_uses_last_text_line_or_bottom_margin_edge() {
    for (content, extra, expected) in [
        ("M", "", 4),
        ("M<br>M", "", 20),
        ("M M", "", 20),
        ("<span>M</span> <span>M</span>", "", 20),
        ("M M", "overflow:hidden", 50),
        ("", "", 50),
    ] {
        let (doc, frame) = render_html(
            &format!(
                "<div style='line-height:0'><span id=label style='display:inline-block;\
                 font:12px/12px sans-serif'>ok</span><span id=tall style='display:inline-block;\
                 height:56px;margin-bottom:6px;width:16px;font:16px/16px sans-serif;\
                 {extra}'>{content}</span></div>"
            ),
            200,
            100,
        );
        assert_eq!(box_of(&doc, &frame, "#tall").y, 0);
        assert_eq!(
            box_of(&doc, &frame, "#label").y,
            expected,
            "{content} {extra}"
        );
    }
}

#[test]
fn inline_block_baseline_reserves_ascent_and_descent_across_boxes() {
    for direction in ["ltr", "rtl"] {
        for (edges, y, next) in [
            ("", 10, 64),
            ("margin-top:3px;padding-top:2px;border-top:1px solid", 7, 64),
            ("position:relative;top:3px", 13, 64),
        ] {
            let (doc, frame) = render_html(
                &format!(
                    "<div id=line style='direction:{direction};line-height:0'>\
                     <span id=deep style='display:inline-block;height:54px;\
                     font:12px/12px sans-serif;{edges}'>a</span><span id=high \
                     style='display:inline-block;font:22px/22px sans-serif'>B</span>\
                     </div><div id=next style='height:8px'></div>"
                ),
                200,
                120,
            );
            assert_eq!(box_of(&doc, &frame, "#deep").y, y, "{direction} {edges}");
            assert_eq!(box_of(&doc, &frame, "#high").y, 0);
            assert_eq!(box_of(&doc, &frame, "#line").height, next as u32);
            assert_eq!(box_of(&doc, &frame, "#next").y, next);
        }
    }
}

#[test]
fn inline_block_baseline_lines_up_with_surrounding_text() {
    let (doc, frame) = render_html(
        "<div id=line style='font:16px/16px sans-serif'>left<span id=badge \
         style='display:inline-block;font:10px/10px sans-serif;height:70px'>sale</span>right</div>",
        240,
        125,
    );
    let top = |label| frame.text_runs.iter().find(|r| r.text == label).unwrap().y;
    assert_eq!(box_of(&doc, &frame, "#badge").y, 6);
    assert_eq!(box_of(&doc, &frame, "#line").height, 76);
    assert_eq!(top("left"), top("right"));
    assert_eq!(top("sale") - top("left"), 6);
}

#[test]
fn inline_block_baseline_keeps_overflow_and_nested_lines_separate() {
    let (doc, frame) = render_html(
        "<div id=short style='line-height:0'><span id=clamp style='display:inline-block;\
         height:6px;font:20px/20px sans-serif'>text</span></div>\
         <div id=line style='line-height:0'><span id=deep style='display:inline-block;\
         height:50px;padding-top:3px'><span style='display:inline-block;\
         font:14px/14px sans-serif'>nested</span></span><span id=label \
         style='display:inline-block;font:12px/12px sans-serif'>peer</span></div>",
        240,
        105,
    );
    assert_eq!(box_of(&doc, &frame, "#short").height, 6);
    assert_eq!(box_of(&doc, &frame, "#deep").y, 6);
    assert_eq!(box_of(&doc, &frame, "#label").y, 11);
    assert_eq!(box_of(&doc, &frame, "#line").height, 53);
}
#[test]
fn inline_block_baseline_follows_text_through_ordinary_in_flow_blocks() {
    for display in [
        "inline-block",
        "inline-flex",
        "inline-flex;flex-direction:column",
    ] {
        for contents in [
            "sample",
            "<div>sample</div>",
            "<div style='position:absolute;top:0;font:8px/8px sans-serif'>outside</div><div>sample</div>",
        ] {
            let (doc, frame) = render_html(
                &format!(
                    "<section id=line style='line-height:0'><span id=peer style='display:inline-block;\
                     font:12px/12px sans-serif'>peer</span><div id=label style='display:{display};\
                     width:100px;height:42px;padding:4px 2px 12px;border:2px solid;margin-top:3px;\
                     font:18px/18px sans-serif'>{contents}</div></section>"
                ),
                250,
                110,
            );
            assert_eq!(box_of(&doc, &frame, "#label").y, 3);
            assert_eq!(box_of(&doc, &frame, "#peer").y, 15, "{display} {contents}");
            assert_eq!(box_of(&doc, &frame, "#line").height, 65, "{display}");
        }
    }
}

#[test]
fn inline_block_baseline_normal_blocks_keep_last_text_and_ignore_relative_offsets() {
    let (doc, frame) = render_html(
        "<div style='line-height:0'><span id=peer style='display:inline-block;font:12px/12px sans-serif'>x</span>\
         <div style='display:inline-block;height:76px;padding-top:4px;font:16px/16px sans-serif'>\
         <div style='height:8px'></div><div style='margin-top:3px;position:relative;top:7px'>\
         <div>one<br>two</div></div><div style='height:6px'></div></div></div>",
        200,
        130,
    );
    assert_eq!(box_of(&doc, &frame, "#peer").y, 35);
    assert_eq!(
        frame.text_runs.iter().find(|r| r.text == "two").unwrap().y,
        38
    );
}

#[test]
fn inline_block_baseline_inline_flex_uses_first_participating_item() {
    for (rule, y) in [
        ("", 4),
        ("#b{order:-1}", 12),
        ("#box{align-items:baseline}", 12),
    ] {
        let (doc, frame) = render_html(
            &format!(
                "<style>{rule}</style><div id=line style='line-height:0'>\
                 <span id=peer style='display:inline-block;font:10px/10px sans-serif'>P</span>\
                 <div id=box style='display:inline-flex;height:48px'>\
                 <div id=a style='font:14px/14px sans-serif'>a</div>\
                 <div id=b style='font:22px/22px sans-serif'>b</div></div></div>"
            ),
            200,
            100,
        );
        assert_eq!(box_of(&doc, &frame, "#peer").y, y, "{rule}");
        assert_eq!(box_of(&doc, &frame, "#box").y, 0);
        assert_eq!(box_of(&doc, &frame, "#line").height, 48);
    }
}
#[test]
fn inline_block_baseline_nested_flex_exports_the_allocated_row() {
    let (doc, frame) = render_html(
        "<div style='line-height:0'><span id=peer style='display:inline-block;\
         font:10px/10px sans-serif'>P</span><div id=column style='display:inline-flex;\
         flex-direction:column;height:64px;justify-content:center'>\
         <div id=row style='display:flex;width:96px;padding-top:2px;border-top:2px solid'>\
         <div style='font:14px/14px sans-serif'>s</div>\
         <div style='font:20px/20px sans-serif;align-self:baseline'>t</div></div>\
         <div style='height:8px'></div></div></div>",
        200,
        100,
    );
    assert_eq!(box_of(&doc, &frame, "#column").y, 0);
    assert_eq!(box_of(&doc, &frame, "#row").y, 16);
    assert_eq!(box_of(&doc, &frame, "#peer").y, 30);
}
#[test]
fn inline_edge_alignment_excludes_tall_text_from_the_surrounding_baseline() {
    for direction in ["ltr", "rtl"] {
        let (doc, frame) = render_html(
            &format!(
                "<div style='direction:{direction};line-height:0'>\
                 <span id=peer style='display:inline-block;font:10px/10px sans-serif'>peer</span>\
                 <span id=card style='display:inline-block;font:14px/14px sans-serif'>\
                 token<span style='font:26px/26px sans-serif;vertical-align:top'>tall</span>\
                 <span style='font:12px/12px sans-serif;vertical-align:bottom'>end</span></span></div>"
            ),
            270,
            100,
        );
        let top = |label| frame.text_runs.iter().find(|r| r.text == label).unwrap().y;
        assert_eq!(box_of(&doc, &frame, "#peer").y, 4);
        let card = box_of(&doc, &frame, "#card");
        assert_eq!((card.y, card.height), (0, 26));
        assert_eq!((top("token"), top("tall"), top("end")), (0, 0, 14));
    }
}

#[test]
fn inline_edge_alignment_preserves_wrapped_line_origins_and_internal_baselines() {
    let (doc, frame) = render_html(
        "<div id=line style='font:14px/14px sans-serif'>first<br>next\
         <span style='vertical-align:top;font:28px/28px sans-serif'>tall</span>\
         <span style='vertical-align:bottom;display:inline-block;width:40px;height:20px;\
         font:12px/12px sans-serif'>inside</span></div><div id=after style='height:8px'></div>",
        275,
        100,
    );
    let top = |label| frame.text_runs.iter().find(|r| r.text == label).unwrap().y;
    assert_eq!(
        (top("first"), top("next"), top("tall"), top("inside")),
        (0, 14, 14, 22)
    );
    assert_eq!(box_of(&doc, &frame, "#line").height, 42);
    assert_eq!(box_of(&doc, &frame, "#after").y, 42);
}

#[test]
fn inline_edge_alignment_places_link_margin_boxes_at_line_edges() {
    for format in INLINE_EDGE_FORMATS {
        let doc = parse(
            &format!(
                "<!doctype html><style>body{{margin:0;line-height:0}}a{{{format};width:44px;\
                 font:12px/12px sans-serif;text-decoration:none}}\
                 #a{{vertical-align:top;height:16px;margin-top:3px;background:green}}\
                 #b{{vertical-align:bottom;height:12px;margin-bottom:5px;background:blue}}\
                 </style><div id=line><a id=a href=/a>up</a><span style='display:inline-block;\
                 width:60px;height:50px;font:20px/20px sans-serif'>peer</span>\
                 <a id=b href=/b>low</a></div>"
            ),
            "https://visual.example/",
        );
        for scale in [1., 1.25, 2.] {
            let frame = render_scaled(
                &doc,
                &mut fonts(),
                Viewport {
                    width: 200,
                    height: 100,
                    scroll: 0,
                },
                &Controls::default(),
                scale,
            );
            assert!(
                frame.diagnostics.entries.is_empty(),
                "{:?}",
                frame.diagnostics
            );
            assert_eq!(box_of(&doc, &frame, "#line").height, 50);
            for (selector, x, y, h, color) in
                [("#a", 0, 3, 16, 0x008000), ("#b", 104, 33, 12, 0x0000ff)]
            {
                let r = box_of(&doc, &frame, selector);
                assert_eq!(
                    (r.x, r.y, r.width, r.height),
                    (x, y, 44, h),
                    "{format} {selector}"
                );
                assert!(
                    frame
                        .hits
                        .iter()
                        .any(|hit| (hit.x, hit.y, hit.w, hit.h) == (x, y, 44, h))
                );
                for (dy, expected) in [
                    (-1, 0xffffff),
                    (0, color),
                    (h as i32 - 1, color),
                    (h as i32, 0xffffff),
                ] {
                    let px = frame.canvas.physical_edge(i64::from(x + 40)) as u32;
                    let py = frame.canvas.physical_edge(i64::from(y + dy)) as u32;
                    assert_eq!(
                        pixel(&frame, px, py) & 0xffffff,
                        expected,
                        "{scale} {format} {selector} {dy}"
                    );
                }
            }
        }
    }
}

#[test]
fn row_basis_limits_float_contributions_with_wide_and_empty_containing_blocks() {
    for available in [360, 0] {
        for (flex, content, expected) in [
            ("1 0 68px", 12, 68),
            ("1 0 68px", 114, 114),
            ("0 1 46px", 114, 46),
            ("0 1 46px", 18, 18),
            ("0 0 auto", 52, 52),
            ("1 1 68px", 12, 12),
        ] {
            let (doc, f) = render_html(
                &format!(
                    "<div style='width:{available}px'><div id=row style='display:flex;float:left;height:18px;background:green'>\
                     <div style='flex:{flex};min-width:0'><div style='width:{content}px'></div></div></div></div>"
                ),
                400,
                80,
            );
            let label = (available, flex, content);
            assert_eq!(box_of(&doc, &f, "#row").width, expected, "{label:?}");
            assert_eq!(pixel(&f, expected - 1, 5) & 0xffffff, 0x008000, "{label:?}");
            assert_eq!(pixel(&f, expected, 5) & 0xffffff, 0xffffff, "{label:?}");
        }
    }
}

#[test]
fn row_basis_applies_sizing_box_constraints_before_margins() {
    for (size, rule, expected) in [
        ("content-box", "max-width:58px", 70),
        ("border-box", "max-width:58px", 58),
        ("border-box", "max-width:58px;min-width:72px", 72),
        ("border-box", "max-width:4px", 12),
    ] {
        let (doc, f) = render_html(
            &format!(
                "<div id=row style='display:flex;width:max-content'>\
                 <div id=item style='flex:0 0 135px;box-sizing:{size};{rule};margin:0 5px 0 3px;\
                 border:2px solid green;padding:4px'></div></div>"
            ),
            280,
            80,
        );
        let item = box_of(&doc, &f, "#item");
        assert_eq!((item.x, item.width), (3, expected), "{size} {rule}");
        assert_eq!(
            box_of(&doc, &f, "#row").width,
            expected + 8,
            "{size} {rule}"
        );
    }
}

#[test]
fn row_basis_keeps_the_automatic_minimum_distinct_from_zero() {
    for (rule, expected) in [
        ("", 86),
        ("width:43px", 55),
        ("overflow:hidden", 32),
        ("min-width:0", 32),
        ("min-width:44px", 56),
        ("max-width:50px", 62),
    ] {
        let (doc, f) = render_html(
            &format!(
                "<div id=row style='display:flex;width:min-content'>\
                 <div id=item style='flex:0 1 20px;border:2px solid;padding:4px;{rule}'>\
                 <div style='width:74px'></div></div></div>"
            ),
            280,
            80,
        );
        assert_eq!(box_of(&doc, &f, "#row").width, expected, "{rule}");
        assert_eq!(box_of(&doc, &f, "#item").width, expected, "{rule}");
    }
}

#[test]
fn row_basis_preserves_gaps_reverse_order_and_definite_flexing() {
    for (width, row_w, first_w) in [
        ("min-content", 88, 42),
        ("max-content", 88, 42),
        ("144px", 144, 98),
    ] {
        for (direction, first_x, second_x) in
            [("row", 0, first_w as i32 + 8), ("row-reverse", 46, 0)]
        {
            let doc = parse(
                &format!(
                    "<!doctype html><style>body{{margin:0}}#row{{display:flex;flex-direction:{direction};width:{width};gap:8px}}\
                     a{{height:20px;min-width:0}}#a{{flex:1 0 42px;background:green}}#b{{flex:0 1 38px;background:blue}}</style>\
                     <div id=row><a id=a href='/a'></a><a id=b href='/b'><span style='display:block;width:98px'></span></a></div>"
                ),
                "https://visual.example/",
            );
            for scale in [1., 1.25, 2.] {
                let f = render_scaled(
                    &doc,
                    &mut fonts(),
                    Viewport {
                        width: 200,
                        height: 64,
                        scroll: 0,
                    },
                    &Controls::default(),
                    scale,
                );
                assert!(f.diagnostics.entries.is_empty(), "{:?}", f.diagnostics);
                assert_eq!(box_of(&doc, &f, "#row").width, row_w, "{width}");
                for (sel, x, w, color) in [
                    ("#a", first_x, first_w, 0x008000),
                    ("#b", second_x, 38, 0x0000ff),
                ] {
                    let r = box_of(&doc, &f, sel);
                    assert_eq!((r.x, r.width), (x, w), "{direction} {width} {scale} {sel}");
                    assert!(f.hits.iter().any(|h| (h.x, h.w, h.h) == (x, w, 20)));
                    for edge in [x, x + w as i32 - 1] {
                        let px = f.canvas.physical_edge(i64::from(edge));
                        assert_eq!(pixel(&f, px as u32, 4) & 0xffffff, color);
                    }
                }
            }
        }
    }
}

#[test]
fn row_basis_prefers_the_larger_size_before_flex_and_css_limits() {
    for (flex, width, expected) in [
        ("1 0 46px", 84, 84),
        ("1 0 46px", 30, 62),
        ("0 1 78px", 84, 78),
        ("0 1 78px", 30, 62),
        ("0 0 40px", 84, 40),
    ] {
        for keyword in ["min-content", "max-content"] {
            let (doc, f) = render_html(
                &format!(
                    "<div id=row style='display:flex;width:{keyword}'>\
                     <div style='flex:{flex};width:{width}px;min-width:0;margin:0 7px 0 -3px'>\
                     <div style='width:62px'></div></div></div>"
                ),
                200,
                80,
            );
            assert_eq!(
                box_of(&doc, &f, "#row").width,
                expected + 4,
                "{keyword} {flex} {width}"
            );
        }
    }
}

#[test]
fn row_basis_transfers_the_actual_content_height_to_percentage_children() {
    for (attr, expected, picture) in [
        ("", 120, 120),
        ("padding:3px;border:2px solid", 110, 100),
        ("margin:5px 0;padding:3px;border:2px solid", 90, 80),
        ("align-self:flex-start", 20, 20),
        ("max-height:35px", 70, 70),
        (
            "max-height:35px;box-sizing:border-box;padding:3px;border:2px solid",
            60,
            50,
        ),
        ("height:35px", 70, 70),
        ("margin-top:auto", 20, 20),
    ] {
        let (doc, f) = render_html(
            &format!(
                "<div id=row style='display:inline-flex;height:60px'>\
                 <div id=box style='flex:0 1 200px;{attr}'><canvas id=picture width=20 height=10 style='width:auto;height:100%'></canvas></div></div>"
            ),
            260,
            140,
        );
        assert_eq!(box_of(&doc, &f, "#row").width, expected, "{attr}");
        assert_eq!(box_of(&doc, &f, "#box").width, expected, "{attr}");
        assert_eq!(box_of(&doc, &f, "#picture").width, picture, "{attr}");
    }
}

#[test]
fn row_basis_retains_negative_margins_when_the_content_width_reaches_zero() {
    for sizing in ["border-box", "content-box"] {
        let (doc, f) = render_html(
            &format!(
                "<div id=row style='display:inline-flex;height:16px'>\
                 <div id=empty style='flex:0 1 60px;box-sizing:{sizing};padding:0 20px;margin-right:-10px'></div></div>\
                 <span id=next style='display:inline-block;width:10px;height:16px'></span>"
            ),
            160,
            80,
        );
        assert_eq!(box_of(&doc, &f, "#row").width, 30, "{sizing}");
        assert_eq!(box_of(&doc, &f, "#empty").width, 40);
        assert_eq!(box_of(&doc, &f, "#next").x, 30);
    }
}

#[test]
fn row_basis_reserves_padding_before_sharing_negative_free_space() {
    for (width, sizing, constraints) in [
        ("max-content", "border-box", ""),
        ("60px", "border-box", ""),
        ("60px", "border-box", "min-width:0"),
        ("60px", "border-box", "padding:0 25%;border:5px solid"),
        ("60px", "content-box", "flex-basis:60px"),
    ] {
        let (doc, f) = render_html(
            &format!(
                "<div id=row style='display:flex;width:{width};height:22px'>\
                 <div id=a style='flex:0 3 100px;box-sizing:{sizing};padding:0 20px;overflow:hidden;{constraints}'></div>\
                 <div id=b style='flex:0 1 60px;width:20px;min-width:0;background:blue'></div></div>"
            ),
            180,
            80,
        );
        let row = box_of(&doc, &f, "#row");
        let a = box_of(&doc, &f, "#a");
        let b = box_of(&doc, &f, "#b");
        assert_eq!(
            (row.width, a.width, b.x, b.width),
            (60, 40, 40, 20),
            "{width} {sizing} {constraints}"
        );
        assert_eq!(pixel(&f, 59, 5) & 0xffffff, 0x0000ff);
        assert_eq!(pixel(&f, 60, 5) & 0xffffff, 0xffffff);
    }
}

#[test]
fn fieldset_baseline_comes_from_content_after_the_rendered_legend() {
    for (leading, peer_y, body_y) in [
        ("<legend>Title</legend>", 20, 20),
        ("", 0, 0),
        ("<legend hidden>Hidden</legend>", 0, 0),
        ("<legend style='position:absolute'>Overlay</legend>", 0, 0),
        ("<legend style='position:fixed'>Overlay</legend>", 0, 0),
        ("<legend style='visibility:hidden'>Title</legend>", 20, 20),
        (
            "<legend style='position:absolute'>Overlay</legend><legend>Title</legend>",
            20,
            20,
        ),
        ("<legend style='float:left'>Float</legend>", 0, 0),
        (
            "<legend style='float:left'>Float</legend><legend>Title</legend>",
            20,
            20,
        ),
        ("<legend>First<br>Second</legend>", 40, 40),
        (
            "<legend hidden>Hidden</legend><legend>Title</legend>",
            20,
            20,
        ),
        (
            "<legend>First</legend><legend style='font:16px/16px sans-serif'>Second</legend>",
            20,
            36,
        ),
        ("<legend></legend>", 0, 0),
        ("<legend></legend><legend>Second</legend>", 4, 20),
        ("<legend style='margin-bottom:5px'>Title</legend>", 25, 25),
        ("<h2>Heading</h2>", 4, 20),
        ("<div><legend>Nested</legend></div>", 4, 20),
    ] {
        let (doc, f) = render_html(
            &format!(
                "<style>*{{font:16px/16px sans-serif}}legend,h2{{font:20px/20px sans-serif}}</style>\
                 <div style='display:flex;align-items:baseline'>\
                 <div id=peer>Peer</div><fieldset style='width:160px'>{leading}\
                 <div id=body>Content<br>Next</div></fieldset></div>"
            ),
            320,
            100,
        );
        assert_eq!(box_of(&doc, &f, "#peer").y, peer_y, "{leading}");
        assert_eq!(box_of(&doc, &f, "#body").y, body_y, "{leading}");
    }
}

#[test]
fn fieldset_baseline_synthesizes_the_bottom_edge_for_legend_only() {
    let (doc, f) = render_html(
        "<style>*{font:16px/16px sans-serif}legend{height:30px}</style>\
         <div style='display:flex;align-items:baseline'><div id=peer>Peer</div>\
         <fieldset id=field><legend>Title</legend></fieldset></div>",
        320,
        100,
    );
    let field = box_of(&doc, &f, "#field");
    assert_eq!((field.y, field.height), (0, 30));
    assert_eq!(box_of(&doc, &f, "#peer").y, 14);
}

#[test]
fn fieldset_baseline_distinguishes_the_first_and_last_content_lines() {
    for (display, field_display, content, expected) in [
        ("flex", "block", "One", 24),
        ("flex", "block", "One<br>Two", 24),
        ("block", "inline-block", "One", 24),
        ("block", "inline-block", "One<br>Two", 40),
    ] {
        let (doc, f) = render_html(
            &format!(
                "<style>#peer{{font:12px/12px sans-serif;display:inline-block}}\
                 fieldset{{font:16px/16px sans-serif;display:{field_display};width:130px}}\
                 legend{{font:20px/20px sans-serif}}</style>\
                 <div style='display:{display};align-items:baseline'>\
                 <div id=peer>Peer</div><fieldset><legend>Title</legend>{content}</fieldset></div>"
            ),
            320,
            100,
        );
        assert_eq!(box_of(&doc, &f, "#peer").y, expected, "{display} {content}");
    }
}

#[test]
fn fieldset_baseline_keeps_link_ink_and_hits_on_the_same_line() {
    for scale in [1., 1.25, 2.] {
        let doc = parse(
            "<!doctype html><style>*{margin:0;padding:0;border:0;font:16px/16px sans-serif}\
             #row{display:flex;align-items:baseline}legend{font:20px/20px sans-serif}\
             a{display:block;width:80px;height:16px;background:green}</style>\
             <div id=row><a id=peer href='/peer'>Peer</a><fieldset><legend>Title</legend>\
             <a id=body href='/body'>Content</a></fieldset></div>",
            "https://visual.example/",
        );
        let f = render_scaled(
            &doc,
            &mut fonts(),
            Viewport {
                width: 240,
                height: 100,
                scroll: 0,
            },
            &Controls::default(),
            scale,
        );
        assert!(f.diagnostics.entries.is_empty(), "{:?}", f.diagnostics);
        for (sel, x) in [("#peer", 0), ("#body", 80)] {
            let r = box_of(&doc, &f, sel);
            assert_eq!(
                (r.x, r.y, r.width, r.height),
                (x, 20, 80, 16),
                "{scale} {sel}"
            );
            assert!(
                f.hits
                    .iter()
                    .any(|h| (h.x, h.y, h.w, h.h) == (x, 20, 80, 16))
            );
            let column = f.canvas.physical_edge(i64::from(x + 78)) as u32;
            for (y, color) in [
                (19, 0xffffff),
                (20, 0x008000),
                (35, 0x008000),
                (36, 0xffffff),
            ] {
                let line = f.canvas.physical_edge(y) as u32;
                assert_eq!(
                    pixel(&f, column, line) & 0xffffff,
                    color,
                    "{scale} {sel} {y}"
                );
            }
        }
    }
}

#[test]
fn block_image_ends_the_line_and_preserves_height_and_adjacent_margins() {
    let (doc, f) = render_html(
        "<style>img{display:block;width:30px;height:30px;border:2px solid purple;margin-bottom:2px}\
         #lead,#tail{display:inline-block;width:40px;height:12px;vertical-align:top}\
         #b{margin-top:7px}#c{margin-top:-5px}#group{width:max-content;font:0/0 sans-serif}</style>\
         <div id=group><span id=lead></span><img id=a><img id=b><img id=c><span id=tail></span></div>",
        260,
        170,
    );
    for (sel, y) in [("#a", 12), ("#b", 53), ("#c", 84)] {
        let r = box_of(&doc, &f, sel);
        assert_eq!((r.x, r.y, r.width, r.height), (0, y, 34, 34), "{sel}");
    }
    let tail = box_of(&doc, &f, "#tail");
    assert_eq!((tail.x, tail.y), (0, 120));
    let group = box_of(&doc, &f, "#group");
    assert_eq!((group.width, group.height), (40, 132));
}

#[test]
fn block_image_positions_its_border_box_using_the_containing_direction() {
    for (style, direction, x, y, w, after) in [
        ("", "ltr", 0, 0, 60, 30),
        ("margin-left:auto;margin-right:10px", "ltr", 90, 0, 60, 30),
        ("margin-right:auto;margin-left:10px", "ltr", 10, 0, 60, 30),
        ("margin:0 auto", "ltr", 50, 0, 60, 30),
        (
            "box-sizing:border-box;width:60px;height:30px;margin:0 auto",
            "ltr",
            50,
            0,
            60,
            30,
        ),
        (
            "margin-left:10px;margin-right:12px;direction:ltr",
            "rtl",
            88,
            0,
            60,
            30,
        ),
        (
            "margin:3px auto 4px;position:relative;left:2px;top:5px",
            "ltr",
            52,
            8,
            60,
            37,
        ),
        ("width:200px;margin:auto", "ltr", 0, 0, 208, 30),
        ("width:200px;margin:auto", "rtl", -48, 0, 208, 30),
    ] {
        let (doc, f) = render_html(
            &format!(
                "<div style='width:160px;direction:{direction};text-align:right'>\
                <img id=img style='display:block;width:52px;height:22px;padding:3px;border:1px solid green;{style}'>\
                <div id=after style='height:8px'></div></div>"
            ),
            300,
            80,
        );
        let r = box_of(&doc, &f, "#img");
        assert_eq!(
            (r.x, r.y, r.width, r.height),
            (x, y, w, 30),
            "{style} {direction}"
        );
        assert_eq!(box_of(&doc, &f, "#after").y, after, "{style} {direction}");
    }
}

#[test]
fn block_image_avoids_floats_without_changing_the_percentage_basis() {
    for (side, float_width, extra, x, y) in [
        ("left", 90, "", 90, 0),
        ("left", 105, "", 0, 35),
        ("left", 90, "margin:auto", 95, 0),
        ("right", 90, "margin:auto", 5, 0),
        ("left", 90, "clear:both", 0, 35),
        ("left", 90, "margin:0 auto 0 96px", 96, 0),
        ("left", 90, "margin:0 4px 0 auto", 96, 0),
        ("left", 90, "margin:0 auto 0 4px", 90, 0),
        ("right", 90, "margin:0 auto 0 4px", 4, 0),
        ("left", 90, "margin:0 auto 0 -15px", 90, 0),
        ("right", 90, "margin:0 -10px 0 auto", 10, 0),
    ] {
        let (doc, f) = render_html(
            &format!(
                "<div style='width:160px'><div style='float:{side};width:{float_width}px;height:35px'></div>\
                <img id=img style='display:block;width:37.5%;height:30px;{extra}'>\
                <div id=after style='height:8px'></div></div>"
            ),
            260,
            100,
        );
        let r = box_of(&doc, &f, "#img");
        assert_eq!(
            (r.x, r.y, r.width, r.height),
            (x, y, 60, 30),
            "{side} {float_width} {extra}"
        );
        assert_eq!(box_of(&doc, &f, "#after").y, y + 30);
    }
}

#[test]
fn block_image_keeps_inline_and_floated_images_out_of_normal_block_alignment() {
    let (doc, f) = render_html(
        "<style>img{width:24px;height:16px;margin:auto}#float{display:block;float:left}\
         #first{display:inline}#second{display:inline-block}</style>\
         <div style='width:160px;font:0/0 sans-serif'><img id=float><img id=first><img id=second></div>",
        240,
        80,
    );
    for (sel, x) in [("#float", 0), ("#first", 24), ("#second", 48)] {
        let r = box_of(&doc, &f, sel);
        assert_eq!((r.x, r.y, r.width, r.height), (x, 0, 24, 16), "{sel}");
    }
}

#[test]
fn block_image_scaled_links_follow_the_painted_natural_size() {
    let mut doc = parse(
        "<!doctype html><style>*{margin:0;padding:0;border:0}img{display:block;margin:0 auto}</style>\
         <div style='width:160px'><a href='/first'><img id=first src='/card.svg'></a>\
         <a href='/second'><img id=second src='/card.svg'></a></div>",
        "https://visual.example/",
    );
    doc.resources.insert("https://visual.example/card.svg".into(),mg_sparkle::document::ResourceData {
        content_type:"image/svg+xml".into(),
        bytes:b"<svg xmlns='http://www.w3.org/2000/svg' width='32' height='16'><rect width='32' height='16' fill='green'/></svg>".to_vec(),
    });
    for scale in [1., 1.25, 2.] {
        let f = render_scaled(
            &doc,
            &mut fonts(),
            Viewport {
                width: 240,
                height: 80,
                scroll: 0,
            },
            &Controls::default(),
            scale,
        );
        assert!(f.diagnostics.entries.is_empty(), "{:?}", f.diagnostics);
        for (sel, y) in [("#first", 0), ("#second", 16)] {
            let r = box_of(&doc, &f, sel);
            assert_eq!(
                (r.x, r.y, r.width, r.height),
                (64, y, 32, 16),
                "{scale} {sel}"
            );
            assert!(
                f.hits
                    .iter()
                    .any(|h| (h.x, h.y, h.w, h.h) == (64, y, 32, 16))
            );
            let line = f.canvas.physical_edge(i64::from(y + 8)) as u32;
            for (x, color) in [
                (63, 0xffffff),
                (64, 0x008000),
                (95, 0x008000),
                (96, 0xffffff),
            ] {
                let column = f.canvas.physical_edge(x) as u32;
                assert_eq!(
                    pixel(&f, column, line) & 0xffffff,
                    color,
                    "{sel} {x} {scale}"
                );
            }
        }
    }
}

#[test]
fn block_image_uses_the_flow_parent_across_inline_and_contents_wrappers() {
    for (wrapper, margin, x) in [
        ("inline", "0", 100),
        ("contents", "0", 100),
        ("inline", "0 auto 0 12px", 12),
    ] {
        let (doc, f) = render_html(
            &format!(
                "<div style='direction:rtl;width:160px'><a style='direction:ltr;display:{wrapper}'>\
                <img id=img style='display:block;width:37.5%;height:30px;margin:{margin}'></a></div>"
            ),
            240,
            80,
        );
        let r = box_of(&doc, &f, "#img");
        assert_eq!(
            (r.x, r.y, r.width, r.height),
            (x, 0, 60, 30),
            "{wrapper} {margin}"
        );
    }
}

fn check_flex_image_sizes(parent: &str, base: &str, cases: &[(&str, (u32, u32))]) {
    let mut fonts = fonts();
    for (css, expected) in cases {
        let mut doc = parse(
            &format!(
                "<!doctype html><style>*{{margin:0;padding:0;border:0}}</style>\
                <div style='display:flex;align-items:flex-start;{parent}'>\
                <img id=picture src='/card.svg' style='border:1px solid green;padding:2px 4px;{base};{css}'></div>"
            ),
            "https://visual.example/",
        );
        doc.resources.insert("https://visual.example/card.svg".into(),mg_sparkle::document::ResourceData {
            content_type:"image/svg+xml".into(),
            bytes:b"<svg xmlns='http://www.w3.org/2000/svg' width='32' height='16'><rect width='32' height='16' fill='green'/></svg>".to_vec(),
        });
        let frame = render_scaled(
            &doc,
            &mut fonts,
            Viewport {
                width: 260,
                height: 200,
                scroll: 0,
            },
            &Controls::default(),
            1.,
        );
        assert!(
            frame.diagnostics.entries.is_empty(),
            "{parent} {css} {:?}",
            frame.diagnostics
        );
        let r = box_of(&doc, &frame, "#picture");
        assert_eq!((r.width, r.height), *expected, "{parent} {css}");
    }
}

#[test]
fn flex_image_minimum_uses_natural_ratio_and_cross_limits_in_rows() {
    for align in ["flex-start", "stretch"] {
        check_flex_image_sizes(
            &format!("width:0;align-items:{align}"),
            "min-height:30px",
            &[
                ("width:100px", (70, 36)),
                ("width:100px;box-sizing:border-box", (58, 30)),
                ("flex-basis:10px", (70, 36)),
                ("flex-basis:100px", (70, 36)),
                ("width:20px", (30, 36)),
                ("max-width:25px", (35, 36)),
                ("width:100px;flex-basis:10px", (70, 36)),
                ("width:100px;min-height:12px", (42, 22)),
                ("min-height:0;max-height:8px;flex-basis:100px", (26, 14)),
                ("width:100px;min-height:60px;max-height:5px", (110, 66)),
                ("width:100px;max-width:21px", (31, 36)),
                ("width:100px;min-width:5px", (15, 36)),
                ("min-width:0", (10, 36)),
                ("overflow:hidden", (10, 36)),
                ("width:100px;overflow:clip", (70, 36)),
                ("height:35px;width:100px", (80, 41)),
            ],
        );
    }
}

#[test]
fn flex_image_minimum_uses_natural_ratio_and_cross_limits_in_columns() {
    check_flex_image_sizes(
        "flex-direction:column;width:160px;height:1px",
        "min-width:60px",
        &[
            ("height:100px", (70, 36)),
            ("height:100px;box-sizing:border-box", (60, 31)),
            ("flex-basis:10px", (70, 36)),
            ("flex-basis:100px", (70, 36)),
            ("height:20px", (70, 26)),
            ("max-height:25px", (70, 31)),
            ("height:100px;min-width:12px", (42, 22)),
            ("min-width:0;max-width:8px;flex-basis:100px", (18, 10)),
            ("height:100px;max-height:21px", (70, 27)),
            ("min-height:0", (70, 6)),
            ("overflow:hidden", (70, 6)),
            ("height:100px;align-self:stretch", (160, 81)),
            (
                "height:100px;box-sizing:border-box;align-self:stretch",
                (160, 81),
            ),
            ("flex-basis:10px;align-self:stretch", (160, 81)),
            ("height:20px;align-self:stretch", (160, 26)),
            ("overflow:hidden;align-self:stretch", (160, 6)),
        ],
    );
}

#[test]
fn flex_image_minimum_does_not_replace_the_basis_when_there_is_room() {
    check_flex_image_sizes(
        "width:160px",
        "min-height:30px",
        &[
            ("min-width:0", (70, 36)),
            ("overflow:hidden", (70, 36)),
            ("width:100px", (110, 56)),
            ("flex-basis:100px", (110, 56)),
        ],
    );
    check_flex_image_sizes(
        "flex-direction:column;width:160px;height:120px",
        "min-width:60px",
        &[
            ("min-height:0", (70, 36)),
            ("overflow:hidden", (70, 36)),
            ("height:100px", (210, 106)),
            ("flex-basis:100px", (210, 106)),
        ],
    );
}

#[test]
fn flex_contribution_uses_the_row_width_while_links_overflow_its_table() {
    for (start, end) in [
        ("", ""),
        (
            "<div style='display:table-row'><div style='display:table-cell'>",
            "</div></div>",
        ),
    ] {
        for (rule, w, h, x, y) in [
            ("width:0", 0, 12, 24, 0),
            ("width:40px", 40, 12, 24, 0),
            ("width:40px;flex-wrap:wrap", 40, 24, 0, 12),
        ] {
            for margin in [0, 3200] {
                let (doc, frame) = render_html(
                    &format!(
                        "<style>#t{{display:table;border-spacing:0;background:red}}\
                     a{{flex:none;width:24px;height:12px}}</style>\
                     <div id=t>{start}<div id=f style='display:flex;{rule}'>\
                     <a href='/a' style='background:green'></a>\
                     <a href='/b' style='background:blue;margin-right:{margin}px'></a>\
                     </div>{end}</div>"
                    ),
                    160,
                    60,
                );
                for id in ["#t", "#f"] {
                    let b = box_of(&doc, &frame, id);
                    assert_eq!((b.width, b.height), (w, h), "{rule} {start} {margin} {id}");
                }
                assert_eq!(pixel(&frame, 0, 0) & 0xffffff, 0x008000);
                assert_eq!(
                    pixel(&frame, x as u32 + 23, y as u32 + 11) & 0xffffff,
                    0x0000ff
                );
                assert_eq!(pixel(&frame, 48, 0) & 0xffffff, 0xffffff);
                assert!(
                    frame
                        .hits
                        .iter()
                        .any(|b| (b.x, b.y, b.w, b.h) == (x, y, 24, 12))
                );
            }
        }
    }
}

#[test]
fn flex_contribution_counts_borders_and_signed_margins_once() {
    for (rule, outer, inner) in [
        ("width:8px;padding:2px 4px;border:2px solid", 20, 20),
        (
            "width:8px;padding:2px 4px;border:2px solid;box-sizing:border-box",
            12,
            12,
        ),
        ("width:20px;padding:2px 4px;margin:0 9px 0 2px", 39, 28),
        ("width:20px;padding:2px 4px;margin:0 -4px", 20, 28),
        ("width:10px;min-width:15px;max-width:4px", 15, 15),
        ("width:25px;max-width:12px", 12, 12),
        ("max-width:22px", 22, 22),
        ("width:auto", 48, 48),
    ] {
        for wrapper in [
            "display:table;border-spacing:0",
            "float:left",
            "display:inline-block",
        ] {
            let (doc, frame) = render_html(
                &format!(
                    "<div id=t style='{wrapper}'><div id=f style='display:flex;{rule}'>\
                 <div style='flex:none;width:48px;height:12px'></div></div></div>"
                ),
                160,
                60,
            );
            for (id, expected) in [("#t", outer), ("#f", inner)] {
                assert_eq!(
                    box_of(&doc, &frame, id).width,
                    expected,
                    "{wrapper} {rule} {id}"
                );
            }
        }
    }
}

#[test]
fn flex_row_table_respects_the_cell_floor_after_stretching() {
    for (box_css, grid_width, grid_h) in [
        ("", 100, 100),
        ("min-height:0;max-height:45px", 100, 100),
        ("min-height:125px", 100, 125),
        ("box-sizing:border-box;border:4px solid blue", 92, 108),
    ] {
        let (doc, f) = render_html(
            &format!(
                "<div id=row style='display:flex;width:100px;height:50px'>\
           <table id=table style='position:relative;flex:1;border-spacing:0;{box_css}'>\
           <td id=cell><div style='height:100px'></div>\
           <a id=cover href='/open' style='position:absolute;inset:0;background:green'></a></td>\
           </table></div><div id=after style='height:1px'></div>"
            ),
            160,
            180,
        );
        let grid = box_of(&doc, &f, "#table");
        assert_eq!((grid.width, grid.height), (100, grid_h), "{box_css}");
        assert_eq!(box_of(&doc, &f, "#row").height, 50);
        assert_eq!(box_of(&doc, &f, "#after").y, 50);
        let cover = box_of(&doc, &f, "#cover");
        assert_eq!(
            (cover.width, cover.height),
            (grid_width, grid_h - (100 - grid_width))
        );
        assert_eq!(pixel(&f, 30, 99), 0x008000);
        assert!(
            f.hits
                .iter()
                .any(|h| h.w == cover.width && h.h == cover.height)
        );
    }
}

#[test]
fn flex_row_table_floor_measures_wrapping_at_the_flexed_width() {
    for (sibling, w, h) in [
        ("", 100, 30),
        (
            "<div style='flex:none;width:50px;visibility:collapse'></div>",
            100,
            30,
        ),
        ("<div style='flex:none;width:50px'></div>", 50, 40),
    ] {
        let (doc, f) = render_html(
            &format!(
                "<style>i{{display:inline-block;width:40px;height:20px;vertical-align:top}}</style>\
             <div id=row style='display:flex;width:100px;height:30px;line-height:20px'>\
             <div id=table style='display:table;position:relative;flex:1 1 0;width:100px;border-spacing:0'>\
             <div style='display:table-cell'><i></i> <i></i>\
             <div id=cover style='position:absolute;inset:0;background:green'></div></div></div>{sibling}</div>"
            ),
            180,
            120,
        );
        assert_eq!(box_of(&doc, &f, "#row").height, 30);
        for sel in ["#table", "#cover"] {
            let b = box_of(&doc, &f, sel);
            assert_eq!((b.width, b.height), (w, h), "{sel} {sibling}");
        }
        assert_eq!(pixel(&f, 10, 33), if h == 40 { 0x008000 } else { 0xffffff });
    }
}

#[test]
fn flex_row_table_display_does_not_turn_a_canvas_into_a_grid() {
    let (doc, f) = render_html(
        "<div style='display:flex;width:120px;height:40px'>\
         <canvas id=c style='display:table;width:50px;height:35px'></canvas></div>",
        180,
        120,
    );
    let c = box_of(&doc, &f, "#c");
    assert_eq!((c.width, c.height), (50, 35));
}
#[test]
fn flex_row_table_contributes_its_height_to_the_collapse_strut() {
    let (doc, f) = render_html(
        "<div style='display:flex;width:120px'>\
         <div id=t style='display:table;flex:1;max-height:45px'>\
         <div style='display:table-cell;height:100px'></div></div>\
         <div style='visibility:collapse;width:5px;height:5px'></div>\
         <div style='width:20px'><div id=half style='height:50%'></div></div></div>\
         <div id=after style='height:1px'></div>",
        180,
        120,
    );
    assert_eq!(box_of(&doc, &f, "#t").height, 100);
    assert_eq!(box_of(&doc, &f, "#after").y, 100);
    assert_eq!(box_of(&doc, &f, "#half").height, 50);
}

#[test]
fn table_flex_caption_wraps_the_grid_border_and_moves_the_next_item() {
    for (direction, props) in [
        ("row", "height:50px;flex:0 0 80px"),
        ("column", "width:80px;flex:0 0 50px"),
    ] {
        for (side, grid, cap) in [("top", 30, 0), ("bottom", 0, 70)] {
            for body in [
                "",
                "<div id=cell style='display:table-cell;height:15px'></div>",
                "<div id=child style='height:15px'></div>",
            ] {
                let (doc, f) = render_html(
                    &format!(
                        "<div style='display:flex;flex-direction:{direction};width:180px'>\
                     <div id=t style='display:table;box-sizing:content-box;border-spacing:0;border:10px solid black;background:green;{props}'>\
                     <a id=cap href='/caption' style='display:table-caption;caption-side:{side};height:20px;border:5px solid red;background:blue'></a>\
                     {body}</div><div id=next style='width:5px;height:5px;flex:none'></div></div>\
                     <div id=after style='height:6px'></div>"
                    ),
                    220,
                    140,
                );
                let t = box_of(&doc, &f, "#t");
                let c = box_of(&doc, &f, "#cap");
                assert_eq!(
                    (t.x, t.y, t.width, t.height),
                    (0, 0, 100, 100),
                    "{direction} {side} {body}"
                );
                assert_eq!((c.x, c.y, c.width, c.height), (0, cap, 100, 30));
                let next = box_of(&doc, &f, "#next");
                assert_eq!(
                    (next.x, next.y),
                    if direction == "row" {
                        (100, 0)
                    } else {
                        (0, 100)
                    }
                );
                assert_eq!(
                    box_of(&doc, &f, "#after").y,
                    if direction == "row" { 100 } else { 105 }
                );
                assert_eq!(pixel(&f, 0, cap as u32 + 6), 0xff0000);
                assert_eq!(pixel(&f, 50, cap as u32 + 6), 0x0000ff);
                assert_eq!(pixel(&f, 5, grid + 12), 0);
                assert_eq!(pixel(&f, 50, grid + 12), 0x008000);
                assert!(
                    f.hits
                        .iter()
                        .any(|hit| hit.y == cap && hit.w == 100 && hit.h == 30)
                );
                if body.contains("id=child") {
                    let child = box_of(&doc, &f, "#child");
                    assert_eq!(
                        (child.x, child.y, child.width, child.height),
                        (10, grid as i32 + 10, 80, 15)
                    );
                }
                if body.contains("id=cell") {
                    let cell = box_of(&doc, &f, "#cell");
                    assert_eq!(
                        (cell.x, cell.y, cell.width, cell.height),
                        (10, grid as i32 + 10, 80, 50)
                    );
                }
            }
        }
    }
}

#[test]
fn table_flex_caption_uses_the_final_width_and_signed_margins() {
    for (direction, props) in [
        ("row", "height:50px;flex:none"),
        ("column", "height:500px;flex:0 0 50px"),
    ] {
        for (css, content, cap_h, cell_y, total) in [
            ("", "<i></i> <i></i>", 40, 40, 90),
            ("height:10px;margin-bottom:-15px", "", 10, -5, 45),
        ] {
            let (doc, f) = render_html(
                &format!(
                    "<style>i{{display:inline-block;vertical-align:top;width:40px;height:20px}}</style>\
                 <div style='display:flex;flex-direction:{direction};line-height:20px;width:180px'>\
                 <div id=t style='display:table;width:100px;max-width:50px;{props}'>\
                 <div id=cap style='display:table-caption;{css}'>{content}</div>\
                 <div id=cell style='display:table-cell;height:15px'></div></div></div>\
                 <div id=next style='height:1px'></div>"
                ),
                200,
                120,
            );
            let table = box_of(&doc, &f, "#t");
            assert_eq!(
                (table.width, table.height),
                (50, total),
                "{direction} {css}"
            );
            assert_eq!(box_of(&doc, &f, "#cap").height, cap_h);
            let cell = box_of(&doc, &f, "#cell");
            assert_eq!((cell.y, cell.height), (cell_y, 50));
            assert_eq!(box_of(&doc, &f, "#next").y, total as i32);
        }
    }
}

#[test]
fn positive_leading_centers_inline_links_but_preserves_line_advances() {
    let doc = parse(
        "<!doctype html><style>*{margin:0;padding:0}body{font:16px/48px sans-serif}\
         a{color:black;text-decoration:none}</style>\
         <div id=lines><a href=/one>Test</a><br><a href=/two>Again</a></div>\
         <div id=after style='height:3px'></div>",
        "https://visual.example/",
    );
    for scale in [1., 1.25, 2.] {
        let frame = render_scaled(
            &doc,
            &mut fonts(),
            Viewport {
                width: 210,
                height: 104,
                scroll: 0,
            },
            &Controls::default(),
            scale,
        );
        assert!(
            frame.diagnostics.entries.is_empty(),
            "{:?}",
            frame.diagnostics
        );
        assert_eq!(box_of(&doc, &frame, "#lines").height, 96);
        assert_eq!(box_of(&doc, &frame, "#after").y, 96);
        assert_eq!(frame.hits.len(), 2);
        for (word, top) in [("Test", 14), ("Again", 62)] {
            let run = frame.text_runs.iter().find(|r| r.text == word).unwrap();
            assert_eq!((run.y, run.height), (top, 19), "{scale} {word}");
            assert!(
                frame
                    .hits
                    .iter()
                    .any(|r| (r.x, r.y, r.w, r.h) == (run.x, top, run.width, 19))
            );
            let row_has_ink =
                |y| (0..frame.canvas.width).any(|x| pixel(&frame, x, y) & 0xffffff != 0xffffff);
            let edge = |n: i32| frame.canvas.physical_edge(i64::from(n)) as u32;
            assert!((edge(top)..edge(top + 19)).any(row_has_ink));
            assert!(!(edge(top - 14)..edge(top)).any(row_has_ink));
            assert!(!(edge(top + 19)..edge(top + 34)).any(row_has_ink));
        }
    }
}

#[test]
fn positive_leading_combines_the_largest_distances_on_each_side_of_the_baseline() {
    for reverse in [false, true] {
        let peer = "<span style='font:18px/18px sans-serif'>Peer</span>";
        let link = "<a id=link href=/article style='font:16px/48px sans-serif'>Test</a>";
        let words = if reverse {
            format!("{peer}{link}")
        } else {
            format!("{link}{peer}")
        };
        let (doc, frame) = render_html(
            &format!(
                "<div style='font:0/0 sans-serif'>{words}</div><div id=tail style='height:2px'></div>"
            ),
            180,
            64,
        );
        let y = |word| frame.text_runs.iter().find(|r| r.text == word).unwrap().y;
        let r = box_of(&doc, &frame, "#link");
        assert_eq!(
            (
                y("Test"),
                y("Peer"),
                r.y,
                r.height,
                box_of(&doc, &frame, "#tail").y
            ),
            (14, 12, 14, 19, 48)
        );
    }
}

#[test]
fn positive_leading_follows_alignment_and_exports_the_adjusted_baseline() {
    let (doc, frame) = render_html(
        "<div style='font:0/0 sans-serif'><span style='display:inline-block;height:64px;width:2px'></span>\
         <span style='font:16px/48px sans-serif;vertical-align:top'>Top</span>\
         <span style='font:16px/48px sans-serif;vertical-align:bottom'>End</span></div>\
         <div id=after style='height:2px'></div>",
        220,
        90,
    );
    let y = |word| frame.text_runs.iter().find(|r| r.text == word).unwrap().y;
    assert_eq!(
        (y("Top"), y("End"), box_of(&doc, &frame, "#after").y),
        (14, 30, 64)
    );
    for display in [
        "inline-block",
        "inline-flex",
        "inline-flex;flex-direction:column",
    ] {
        let (doc, frame) = render_html(
            &format!(
                "<div style='font:0/0 sans-serif'><span id=peer style='display:inline-block;font:14px/14px sans-serif'>P</span>\
             <span style='display:{display};font:16px/48px sans-serif'><a href=/item>Test</a></span></div>\
             <div id=after style='height:2px'></div>"
            ),
            180,
            70,
        );
        assert_eq!(
            (
                box_of(&doc, &frame, "#peer").y,
                box_of(&doc, &frame, "#after").y
            ),
            (16, 48),
            "{display}"
        );
    }
}

#[test]
fn positive_leading_reserves_descent_below_baseline_aligned_boxes() {
    for (h, y, bottom) in [(8, 14, 48), (48, 33, 67), (49, 34, 68)] {
        for peer in [
            "<span id=peer></span>",
            "<span style='overflow:hidden' id=peer>Other</span>",
            "<img id=peer alt=''>",
            "<canvas id=peer></canvas>",
        ] {
            let (doc, frame) = render_html(
                &format!(
                    "<style>#line{{font:16px/48px sans-serif}}#peer{{display:inline-block;width:5px;height:{h}px}}</style>\
               <div id=line><a id=link href='/item'>Test</a>{peer}</div><div id=tail style='height:2px'></div>"
                ),
                180,
                104,
            );
            let r = box_of(&doc, &frame, "#link");
            let p = box_of(&doc, &frame, "#peer");
            assert_eq!(
                (
                    r.y,
                    r.height,
                    p.y + p.height as i32,
                    box_of(&doc, &frame, "#tail").y
                ),
                (y, 19, y + 15, bottom),
                "{h} {peer}"
            );
            assert!(frame.hits.iter().any(|hit| hit.y == y && hit.h == 19));
        }
    }
}

#[test]
fn middle_atomic_aligns_the_margin_box_on_the_parent_x_height() {
    for (font, label, h, margins, y, line) in [
        ("0/0", "", 24, "", 52, 76),
        (
            "13px/27px",
            "font:14px/18px sans-serif;height:40px;padding:10px;margin:12px 0;box-sizing:border-box",
            48,
            "",
            9,
            64,
        ),
        (
            "16px/16px",
            "display:inline-flex;font:16px/16px sans-serif",
            10,
            "margin:2px 0 6px",
            2,
            65,
        ),
    ] {
        let text = if label.is_empty() { "" } else { "A" };
        let doc = parse(
            &format!(
                "<!doctype html><style>*{{margin:0;padding:0;border:0}}#line{{font:{font} sans-serif}}\
           #a,#b{{display:inline-block;width:32px;height:64px}}#a{{{label}}}\
           #b{{vertical-align:middle;background:#304786;height:{h}px;{margins}}}</style>\
           <div id=line><span id=a>{text}</span><a id=b href='/next'></a></div><div id=tail style='height:2px'></div>"
            ),
            "https://visual.example/",
        );
        let mut font = fonts();
        for scale in [1., 1.25, 2.] {
            let f = render_scaled(
                &doc,
                &mut font,
                Viewport {
                    width: 180,
                    height: 104,
                    scroll: 0,
                },
                &Controls::default(),
                scale,
            );
            assert!(f.diagnostics.entries.is_empty(), "{:?}", f.diagnostics);
            let b = box_of(&doc, &f, "#b");
            assert_eq!(
                (b.y, b.height, box_of(&doc, &f, "#tail").y),
                (y, h, line),
                "{label} {scale}"
            );
            assert!(
                f.hits
                    .iter()
                    .any(|r| (r.x, r.y, r.w, r.h) == (b.x, y, 32, h))
            );
            let edge = |n: i32| f.canvas.physical_edge(i64::from(n)) as u32;
            let x = edge(b.x + 10);
            let (top, bottom) = (edge(y), edge(y + h as i32));
            for row in [top, bottom - 1] {
                assert_eq!(pixel(&f, x, row) & 0xffffff, 0x304786);
            }
            for row in [top - 1, bottom] {
                assert_eq!(pixel(&f, x, row) & 0xffffff, 0xffffff);
            }
        }
    }
}

#[test]
fn middle_atomic_uses_the_line_that_supplies_a_nested_baseline() {
    for display in ["inline-block", "inline-flex"] {
        let (doc, f) = render_html(
            &format!(
                "<div style='font:16px/24px sans-serif'>\
          <span style='display:{display};font:64px/8px sans-serif'><span style='display:block;font:16px/24px sans-serif'>Test</span></span>\
          <span id=icon style='display:inline-block;width:12px;height:12px;vertical-align:middle'></span></div>\
          <div id=tail style='height:2px'></div>"
            ),
            200,
            100,
        );
        let run = f.text_runs.iter().find(|r| r.text == "Test").unwrap();
        assert_eq!(
            (
                run.y,
                run.height,
                box_of(&doc, &f, "#icon").y,
                box_of(&doc, &f, "#tail").y
            ),
            (2, 19, 7, 24),
            "{display}"
        );
    }
}

#[test]
fn middle_atomic_accounts_for_negative_leading_and_a_different_inline_parent() {
    let (doc, f) = render_html(
        "<div style='font:48px/8px sans-serif'><a id=word href='/word'>Test</a><span id=bar style='vertical-align:middle;display:inline-block;width:12px;height:64px'></span></div>\
        <div id=next style='font:16px/40px sans-serif'><span style='display:inline-block;vertical-align:middle;width:14px;height:64px'></span>\
        <span style='font-size:20px'><span id=icon style='display:inline-block;vertical-align:middle;width:14px;height:24px'></span></span></div>",
        230,
        150,
    );
    let run = f.text_runs.iter().find(|r| r.text == "Test").unwrap();
    assert_eq!((run.y, run.height, box_of(&doc, &f, "#bar").y), (0, 56, 0));
    assert!(f.hits.iter().any(|r| r.y == 0 && r.h == 56));
    assert_eq!(
        (box_of(&doc, &f, "#next").y, box_of(&doc, &f, "#icon").y),
        (64, 83)
    );
}

#[test]
fn collapsible_intrinsic_edges_do_not_offset_centered_flex_content() {
    let doc = parse(
        "<!doctype html><style>*{margin:0;padding:0;border:0}body{font:16px/20px sans-serif}\
         div{display:flex;width:240px;justify-content:center}span{background:#13824c}</style>\
         <div><span id=a>Ink</span></div><div><span id=b>  Ink</span></div>\
         <div><span id=c>Ink\t</span></div><div><span id=d>\n Ink \t</span></div>\
         <div><span id=e><span>  Ink  </span></span></div>",
        "https://visual.example/",
    );
    let mut f = fonts();
    for scale in [1., 1.25, 2.] {
        let frame = render_scaled(
            &doc,
            &mut f,
            Viewport {
                width: 240,
                height: 100,
                scroll: 0,
            },
            &Controls::default(),
            scale,
        );
        assert!(
            frame.diagnostics.entries.is_empty(),
            "{:?}",
            frame.diagnostics
        );
        let expected = ((240. - f.width("Ink", 16.)) * 0.5).round() as i32;
        let r = box_of(&doc, &frame, "#a");
        let stride = frame.canvas.width as usize * frame.canvas.physical_edge(20) as usize;
        let page = &frame.canvas.pixels;
        for (i, id) in ["#a", "#b", "#c", "#d", "#e"].iter().enumerate() {
            let b = box_of(&doc, &frame, id);
            assert_eq!(
                (b.x, b.width, b.y, b.height),
                (expected, r.width, 20 * i as i32, 20),
                "{id} {scale}"
            );
            assert!(
                page[..stride] == page[stride * i..stride * (i + 1)],
                "{id} {scale}"
            );
        }
    }
}

#[test]
fn collapsible_intrinsic_inline_runs_preserve_just_one_separator() {
    for white in ["normal", "nowrap"] {
        let (doc, frame) = render_html(
            &format!(
                "<style>div{{font:16px/20px sans-serif;white-space:{white};width:max-content}}</style>\
            <div id=a>Ink Pen</div><div id=b>  Ink <span>  Pen </span></div>\
            <div id=c><span> Ink </span> <span> Pen </span></div>\
            <div id=d>Ink<span>  </span>Pen</div><div id=e> Ink <b style='display:none'>x</b> Pen </div>\
            <div id=more>&nbsp;Ink Pen&nbsp;</div><div id=nbsp>  &nbsp;Ink Pen&nbsp;  </div>\
            <div id=two> Ink <br> Pen </div><div id=word>Pen</div>\
            <div id=narrow style='width:min-content'>  Ink  <span> Pen </span>  </div>"
            ),
            260,
            260,
        );
        let width = |sel| box_of(&doc, &frame, sel).width;
        for k in ["#b", "#c", "#d", "#e"] {
            assert_eq!(width(k), width("#a"), "{white} {k}");
        }
        assert!(width("#more") > width("#a"));
        assert_eq!(width("#more"), width("#nbsp"));
        assert_eq!(width("#two"), width("#word"));
        assert_eq!(
            width("#narrow"),
            if white == "nowrap" {
                width("#a")
            } else {
                width("#word")
            }
        );
    }
}

#[test]
fn collapsible_intrinsic_keeps_preserved_space_modes_distinct() {
    for white in ["pre", "pre-wrap", "break-spaces"] {
        let (doc, frame) = render_html(
            &format!(
                "<style>div{{font:16px/20px sans-serif;white-space:{white};width:max-content}}</style>\
            <div id=a>Ink</div><div id=b> Ink </div>"
            ),
            210,
            90,
        );
        let a = box_of(&doc, &frame, "#a");
        let b = box_of(&doc, &frame, "#b");
        assert!(b.width > a.width, "{white}");
    }
}

#[test]
fn collapsible_intrinsic_zero_width_atoms_still_separate_spaces() {
    for display in ["inline-block", "inline-flex", "inline-grid"] {
        let (doc, frame) = render_html(
            &format!(
                "<style>div{{font:16px/20px sans-serif;width:max-content}}span{{display:{display}}}</style>\
             <div id=a>A <span></span> B</div>\
             <div id=b>A <span style='width:8px'></span> B</div>\
             <div id=c><span></span> B</div><div id=d><span style='width:8px'></span> B</div>\
             <div id=e>A <i><span></span></i> B</div>\
             <div id=f>A <span></span></div><div id=g>A <span style='width:8px'></span></div>"
            ),
            200,
            200,
        );
        let width = |sel| box_of(&doc, &frame, sel).width;
        for (zero, eight) in [("#a", "#b"), ("#c", "#d"), ("#e", "#b"), ("#f", "#g")] {
            assert_eq!(width(zero) + 8, width(eight), "{display} {zero}");
        }
    }
}

#[test]
fn collapsible_intrinsic_empty_decorated_inlines_do_not_split_spaces() {
    let (doc, frame) = render_html(
        "<style>div{font:16px/20px sans-serif;width:max-content}span{padding:0 5px}</style>\
         <div id=a>A B</div><div id=b>A<span> </span>B</div>\
         <div id=c>A <span></span> B</div><div id=d><span> </span> B</div>\
         <div id=e>B</div><div id=f> B <span></span></div>",
        200,
        200,
    );
    let width = |sel| box_of(&doc, &frame, sel).width;
    for (ink, decorated) in [("#a", "#b"), ("#a", "#c"), ("#e", "#d"), ("#e", "#f")] {
        assert_eq!(width(ink) + 10, width(decorated), "{decorated}");
    }
}

#[test]
fn collapsible_intrinsic_contents_passes_edge_spaces_through() {
    let (doc, frame) = render_html(
        "<style>div{font:16px/20px sans-serif;width:max-content}span{display:contents}</style>\
         <div id=a>A B C</div><div id=b>A<span> B </span>C</div>\
         <div id=c>A<span> </span>B<span> </span>C</div>\
         <div id=d>A <span> B </span> C</div>",
        190,
        120,
    );
    let width = |sel| box_of(&doc, &frame, sel).width;
    for id in ["#b", "#c", "#d"] {
        assert_eq!(width("#a"), width(id), "{id}");
    }
}

#[test]
fn flex_inline_svg_uses_the_row_space_not_the_viewbox_coordinate_extent() {
    for viewbox in ["16 8", "256 128"] {
        for (rule, expected) in [
            ("", (0, 100, 50)),
            ("margin:0 10px;flex:1 0 auto", (10, 80, 40)),
            ("padding:0 7px;margin:0 3px", (3, 94, 40)),
            ("flex:0 0 50px", (0, 50, 25)),
            ("width:44px", (0, 44, 22)),
            ("height:30px", (0, 60, 30)),
            ("max-width:64px", (0, 64, 32)),
            ("min-width:120px", (0, 120, 60)),
        ] {
            let (doc, f) = render_html(
                &format!(
                    "<style>a{{display:flex;width:100px;align-items:flex-start}}</style>\
                 <a href='/story'><svg id=graphic viewBox='0 0 {viewbox}' style='{rule}'>\
                 <rect width='100%' height='100%' fill='#13824c'/></svg></a>\
                 <div id=tail style='height:8px'></div>"
                ),
                340,
                160,
            );
            let r = box_of(&doc, &f, "#graphic");
            assert_eq!((r.x, r.width, r.height), expected, "{viewbox} {rule}");
            assert_eq!(
                box_of(&doc, &f, "#tail").y,
                expected.2 as i32,
                "{viewbox} {rule}"
            );
            assert_eq!(pixel(&f, 30, expected.2 - 1), 0x13824c, "{viewbox} {rule}");
            assert_eq!(pixel(&f, 30, expected.2), 0xffffff, "{viewbox} {rule}");
            assert!(
                f.hits
                    .iter()
                    .any(|h| (h.x, h.w, h.h) == (0, 100, expected.2)),
                "{viewbox} {rule}"
            );
        }
    }
}

#[test]
fn flex_inline_svg_shrinks_beside_a_peer_and_wraps_from_the_full_basis() {
    for (css, expected) in [
        ("", (30, 0, 70, 35)),
        ("flex-wrap:wrap", (0, 12, 100, 50)),
        ("height:145px;align-items:stretch", (30, 0, 70, 145)),
        ("height:125px;align-items:center", (30, 45, 70, 35)),
    ] {
        let (doc, f) = render_html(
            &format!(
                "<div style='display:flex;width:100px;{css}'><i style='flex:none;width:30px;height:12px'></i>\
             <svg id=graphic viewBox='0 0 240 120'><rect width='240' height='120' fill='green'/></svg></div>"
            ),
            330,
            200,
        );
        let r = box_of(&doc, &f, "#graphic");
        assert_eq!((r.x, r.y, r.width, r.height), expected, "{css}");
    }
}

#[test]
fn flex_inline_svg_keeps_distinct_image_and_explicit_size_rules() {
    let (doc, f) = render_html(
        "<style>div{display:flex;width:100px}b{width:25px;flex:none}</style>\
         <div><b></b><svg id=inline viewBox='0 0 100 50'><rect width='100' height='50'/></svg></div>\
         <div><b></b><img id=external src='data:image/svg+xml,%3Csvg%20xmlns=%22http://www.w3.org/2000/svg%22%20viewBox=%220%200%20100%2050%22%3E%3Crect%20width=%22100%22%20height=%2250%22/%3E%3C/svg%3E'></div>\
         <div><b></b><svg id=fixed width='60' height='30' viewBox='0 0 16 8'><rect width='16' height='8'/></svg></div>",
        200,
        170,
    );
    let size = |id| {
        let r = box_of(&doc, &f, id);
        (r.x, r.width, r.height)
    };
    assert_eq!(size("#external"), (25, 100, 50));
    assert_eq!(size("#fixed"), (25, 60, 30));
    assert_eq!(size("#inline"), (25, 75, 38));
}

#[test]
fn flex_line_limits_apply_before_alignment_and_stretch() {
    for (container, item, child, expected) in [
        ("min-height:72px", "", "height:10px", (0, 72, 10)),
        ("max-height:72px", "", "height:100px", (0, 72, 100)),
        (
            "min-height:45%;align-items:center",
            "",
            "height:10px",
            (31, 10, 10),
        ),
        (
            "max-height:45%;align-items:flex-end;flex-direction:row-reverse",
            "",
            "height:100px",
            (-28, 100, 100),
        ),
        (
            "min-height:72px",
            "margin-top:auto",
            "height:10px",
            (62, 10, 10),
        ),
        (
            "min-height:72px;max-height:36px;box-sizing:border-box;padding:4px 0;border:2px solid",
            "",
            "height:100px",
            (6, 60, 100),
        ),
        (
            "min-height:72px",
            "border:1px solid;margin:4px 0",
            "height:10px",
            (4, 64, 10),
        ),
        (
            "min-height:72px;display:inline-flex;vertical-align:top",
            "",
            "height:10px",
            (0, 72, 10),
        ),
        (
            "min-height:72px;flex-wrap:wrap",
            "",
            "height:10px",
            (0, 10, 10),
        ),
        (
            "min-height:72px;flex-direction:column",
            "",
            "height:10px",
            (0, 10, 10),
        ),
        ("min-height:72px", "", "height:50%", (0, 72, 36)),
        (
            "min-height:72px;align-items:flex-start",
            "",
            "height:50%",
            (0, 0, 0),
        ),
    ] {
        let (d, f) = render_html(
            &format!(
                "<section style='height:160px;width:224px'>\
            <div id=line style='display:flex;width:180px;align-content:flex-start;{container}'>\
            <div id=item style='width:100px;background:green;{item}'>\
            <div id=child style='width:15px;{child}'></div></div></div><div id=tail style='height:2px'></div></section>"
            ),
            240,
            190,
        );
        let r = box_of(&d, &f, "#item");
        assert_eq!(box_of(&d, &f, "#line").height, 72, "{container}");
        assert_eq!(box_of(&d, &f, "#tail").y, 72, "{container}");
        assert_eq!(
            (r.y, r.height, box_of(&d, &f, "#child").height),
            expected,
            "{container} {item} {child}"
        );
    }
}

#[test]
fn flex_line_limits_bound_the_background_and_link_but_preserve_child_overflow() {
    for (rule, child) in [("min-height:72px", 10), ("max-height:72px", 100)] {
        let d = parse(
            &format!(
                "<!doctype html><style>*{{margin:0;padding:0;border:0}}\
            div{{display:flex;align-content:start;width:160px;{rule}}}\
            a{{width:100px;box-sizing:border-box;border:2px solid #304786;background:#13824c}}\
            i{{display:block;width:10px;height:{child}px;background:#774422}}</style>\
            <div><a href='/article'><i></i></a></div>"
            ),
            "https://visual.example/",
        );
        let mut font = fonts();
        for scale in [1., 1.25, 2.] {
            let f = render_scaled(
                &d,
                &mut font,
                Viewport {
                    width: 180,
                    height: 130,
                    scroll: 0,
                },
                &Controls::default(),
                scale,
            );
            assert!(f.diagnostics.entries.is_empty(), "{:?}", f.diagnostics);
            let edge = |x| f.canvas.physical_edge(x) as u32;
            assert_eq!(
                pixel(&f, edge(60), edge(70) - 1),
                0x13824c,
                "{scale} {rule}"
            );
            assert_eq!(
                pixel(&f, edge(60), edge(72) - 1),
                0x304786,
                "{scale} {rule}"
            );
            assert_eq!(pixel(&f, edge(60), edge(72)), 0xffffff, "{scale} {rule}");
            if child > 72 {
                assert_eq!(pixel(&f, edge(6), edge(86)), 0x774422);
            }
            assert!(
                f.hits
                    .iter()
                    .any(|h| (h.x, h.y, h.w, h.h) == (0, 0, 100, 72)),
                "{scale} {rule}"
            );
        }
    }
}

#[test]
fn flex_line_limits_keep_intrinsic_floors_and_unclamped_column_bases() {
    // The intrinsic minimum beats the 40px cap. A column distributes
    // free space from two 20px bases before applying its item's minimum.
    for (parent, rule, h, expected) in [
        (
            "",
            "min-height:min-content;max-height:40px",
            80,
            (80, 80, 20),
        ),
        (
            "display:flex;flex-direction:column",
            "min-height:25%",
            20,
            (100, 100, 100),
        ),
        (
            "display:flex;flex-direction:column-reverse",
            "min-height:80px",
            20,
            (100, 100, 100),
        ),
        (
            "display:grid;align-items:start;grid-template-rows:80px 120px",
            "min-height:25%",
            8,
            (20, 20, 20),
        ),
    ] {
        let (d, f) = render_html(
            &format!(
                "<section style='width:200px;height:200px;{parent}'>\
            <div id=line style='display:flex;flex:auto;align-content:start;{rule}'>\
            <div id=item><div style='height:{h}px'></div></div></div>\
            <div id=tail style='flex:auto;height:20px'></div></section>"
            ),
            240,
            220,
        );
        let height = |id| box_of(&d, &f, id).height;
        assert_eq!(
            (height("#line"), height("#item"), height("#tail")),
            expected,
            "{rule} {parent}"
        );
    }
}

#[test]
fn flex_line_limits_equal_bounds_leave_percentage_items_indefinite() {
    for max in [40, 60] {
        for h in [12, 80] {
            let (d, f) = render_html(
                &format!(
                    "<div id=line style='display:flex;min-height:60px;max-height:{max}px;align-content:start'>\
                <div id=item style='height:50%'><div style='height:{h}px'></div></div>\
                <div id=stretch style='width:40px;max-height:30%'></div></div>"
                ),
                240,
                100,
            );
            assert_eq!(box_of(&d, &f, "#line").height, 60);
            assert_eq!(box_of(&d, &f, "#item").height, h);
            assert_eq!(box_of(&d, &f, "#stretch").height, 60);
        }
    }
}

#[test]
fn flex_line_limits_collapse_struts_do_not_resolve_percentage_heights() {
    for h in [0, 12, 130] {
        let (d, f) = render_html(
            &format!(
                "<div id=line style='display:flex;align-items:flex-start;min-height:100px'>\
            <div style='visibility:collapse;height:0'></div>\
            <div id=item style='width:10px;height:50%'><div style='height:{h}px'></div></div></div>"
            ),
            160,
            160,
        );
        assert_eq!(box_of(&d, &f, "#line").height, 100.max(h));
        assert_eq!(box_of(&d, &f, "#item").height, h);
    }
}

#[test]
fn flex_line_limits_equal_bounds_keep_large_rows_within_the_work_budget() {
    let items = "<div style='width:1px;height:1px'></div>".repeat(512);
    let rows = format!("<div style='display:flex;min-height:20px;max-height:20px'>{items}</div>")
        .repeat(4);
    let (d, f) = render_html(
        &format!("{rows}<div id=tail style='height:2px'></div>"),
        240,
        120,
    );
    assert_eq!(box_of(&d, &f, "#tail").y, 80);
}

#[test]
fn column_height_limits_distribute_space_before_alignment_and_auto_margins() {
    for (direction, lim, extra, a, b, rects) in [
        (
            "column",
            "min-height:90px",
            "",
            "flex:1 0 0",
            "flex:2 0 0",
            (0, 30, 30, 60),
        ),
        (
            "column",
            "min-height:45%",
            "justify-content:space-between",
            "height:14px",
            "height:20px",
            (0, 14, 70, 20),
        ),
        (
            "column",
            "min-height:90px",
            "",
            "margin-top:auto;height:14px",
            "height:20px",
            (56, 14, 70, 20),
        ),
        (
            "column-reverse",
            "max-height:45%",
            "",
            "flex:1 1 120px;min-height:0",
            "flex:1 1 60px;min-height:0",
            (30, 60, 0, 30),
        ),
        (
            "column",
            "max-height:90px",
            "",
            "flex:auto;min-height:0",
            "height:32px;flex:none",
            (0, 58, 58, 32),
        ),
        (
            "column",
            "min-height:90px;box-sizing:border-box;padding:4px 0;border:1px solid",
            "justify-content:center",
            "height:20px",
            "height:20px",
            (25, 20, 45, 20),
        ),
        (
            "column",
            "min-height:90px;max-height:40px",
            "justify-content:center",
            "height:50%",
            "height:20px",
            (30, 10, 40, 20),
        ),
        (
            "column wrap",
            "min-height:90px;max-height:90px",
            "justify-content:center",
            "flex:0 0 50%",
            "height:20px",
            (30, 10, 40, 20),
        ),
    ] {
        let child = if a.starts_with("flex:auto") { 120 } else { 10 };
        let (d, f) = render_html(
            &format!(
                "<section style='height:200px'><div id=column style='display:flex;width:160px;flex-flow:{direction};{lim};{extra}'>\
            <div id=a style='{a}'><div style='height:{child}px'></div></div>\
            <div id=b style='{b}'></div></div><div id=tail style='height:3px'></div></section>"
            ),
            220,
            220,
        );
        let x = box_of(&d, &f, "#a");
        let y = box_of(&d, &f, "#b");
        assert_eq!(box_of(&d, &f, "#column").height, 90);
        assert_eq!(box_of(&d, &f, "#tail").y, 90);
        assert_eq!(
            (x.y, x.height, y.y, y.height),
            rects,
            "{direction} {lim} {extra} {a} {b}"
        );
    }
}

#[test]
fn column_height_limits_wrap_before_distributing_remaining_space() {
    for (size, expected) in [
        ("max-height:90px;min-height:90px", (0, 15, 44, 15)),
        ("max-height:60px;min-height:90px", (0, 15, 44, 15)),
        ("min-height:90px", (0, 0, 0, 60)),
    ] {
        let (d, f) = render_html(
            &format!(
                "<div style='display:flex;flex-flow:column wrap;align-content:flex-start;justify-content:center;column-gap:4px;width:150px;{size}'>\
            <div id=a style='width:40px;height:60px'></div><div id=b style='width:30px;height:60px'></div></div>"
            ),
            180,
            160,
        );
        let a = box_of(&d, &f, "#a");
        let b = box_of(&d, &f, "#b");
        assert_eq!((a.x, a.y, b.x, b.y), expected, "{size}");
    }
}

#[test]
fn percentage_pixels_are_shared_by_block_paint_hits_and_layout() {
    for (basis, rule, size, painted) in [
        (200, "width:60%;height:60%", 120, 120),
        (100, "min-height:15%;width:100%;max-width:15%", 15, 15),
        (
            200,
            "min-width:60%;width:0;height:100%;max-height:60%",
            120,
            120,
        ),
        (
            200,
            "width:calc(60% + 1px);height:calc(60% + 1px)",
            121,
            121,
        ),
        (200, "width:60.001%;height:60.001%", 121, 120),
        (200, "width:59.999%;height:59.999%", 120, 120),
    ] {
        // Ordinary LayoutBox bounds enclose the full measurement.
        // Painting and pointer targeting round the two visual edges.
        let doc = parse(
            &format!(
                "<!doctype html><style>*{{margin:0;padding:0;border:0}}\
            section{{width:{basis}px;height:{basis}px}}a{{display:block;background:#13824c;{rule}}}</style>\
            <section><a href='/story'></a><p></p></section>"
            ),
            "https://visual.example/",
        );
        let mut font = fonts();
        for scale in [1., 1.25, 2.] {
            let frame = render_scaled(
                &doc,
                &mut font,
                Viewport {
                    width: 240,
                    height: 224,
                    scroll: 0,
                },
                &Controls::default(),
                scale,
            );
            assert!(
                frame.diagnostics.entries.is_empty(),
                "{rule} {:?}",
                frame.diagnostics
            );
            let b = box_of(&doc, &frame, "a");
            assert_eq!((b.width, b.height), (size, size), "{rule} {scale}");
            let edge = frame.canvas.physical_edge(i64::from(painted)) as u32;
            assert_eq!(
                pixel(&frame, edge - 1, edge - 1),
                0x13824c,
                "{rule} {scale}"
            );
            assert_eq!(pixel(&frame, edge, edge - 1), 0xffffff, "{rule} {scale}");
            assert_eq!(pixel(&frame, edge - 1, edge), 0xffffff, "{rule} {scale}");
            assert!(
                frame
                    .hits
                    .iter()
                    .any(|h| (h.x, h.y, h.w, h.h) == (0, 0, painted, painted)),
                "{rule} {scale}"
            );
        }
    }
}

#[test]
fn percentage_pixels_keep_real_fractional_remainders_near_a_pixel_boundary() {
    // Both percentages have the same f32 value as a nearby whole-pixel
    // ratio. Keep the positive height in the enclosing box, below
    // the threshold for a painted pixel.
    for (basis, percent, offset) in [(366, "65.847", 241), (254251, "51", 129668)] {
        let (d, f) = render_html(
            &format!(
                "<style>section{{width:{basis}px;height:{basis}px}}\
           a{{display:block;width:{percent}%;height:calc({percent}% - {offset}px);background:#13824c}}</style>\
           <section><a href='/story'></a></section>"
            ),
            256,
            180,
        );
        let b = box_of(&d, &f, "a");
        assert_eq!((b.width, b.height), (offset + 1, 1), "{basis} {percent}");
        assert_eq!(pixel(&f, 0, 0), 0xffffff, "{basis} {percent}");
    }
}

#[test]
fn flex_gap_limits_distinguish_intrinsic_definite_and_grid_bases() {
    for (layout, rule, gap, height, peer_y) in [
        ("display:flex;flex-flow:column wrap", "", "10%", 100, 50),
        (
            "display:flex;flex-direction:column",
            "",
            "calc(10% + 5px)",
            105,
            55,
        ),
        (
            "display:flex;flex-direction:column",
            "height:150px",
            "calc(10% + 5px)",
            150,
            70,
        ),
        (
            "display:flex;flex-flow:row wrap",
            "min-height:150px;max-height:150px",
            "10%",
            150,
            50,
        ),
        (
            "display:flex;flex-flow:row wrap",
            "height:150px",
            "10%",
            150,
            65,
        ),
        (
            "display:grid;grid-template-columns:60px",
            "",
            "10%",
            100,
            60,
        ),
        (
            "display:grid;grid-template-columns:60px",
            "height:150px",
            "10%",
            150,
            65,
        ),
    ] {
        let (d, f) = render_html(
            &format!(
                "<style>section{{display:flex;align-items:start;flex-direction:column}}\
            #box{{width:100px;{layout};{rule};align-content:flex-start;align-items:start;gap:{gap}}}\
            a{{display:block;width:60px;height:50px}}</style><section><div id=box>\
            <a id=first href=/one></a><a id=peer href=/two></a></div><p></p></section>"
            ),
            240,
            200,
        );
        let rect = |s| {
            let b = box_of(&d, &f, s);
            (b.y, b.height)
        };
        assert_eq!(
            [rect("#box"), rect("#first"), rect("#peer"), rect("p")],
            [(0, height), (0, 50), (peer_y, 50), (height as i32, 0)],
            "{layout} {rule} {gap}"
        );
    }
}

#[test]
fn flex_gap_limits_pack_wrapped_lines_from_the_correct_edge() {
    for (rule, first, last) in [
        ("max-height:95px", 45, -10),
        ("max-height:95px;align-content:space-between", 45, -10),
        ("max-height:95px;align-content:flex-end", 55, 0),
        ("min-height:150px;align-content:space-between", 100, 0),
        ("min-height:150px;align-content:flex-start", 100, 45),
        ("min-height:150px;align-content:center", 78, 23),
    ] {
        let (d, f) = render_html(
            &format!(
                "<style>#box{{display:flex;flex-flow:row wrap-reverse;width:100px;{rule};\
            gap:calc(10% + 5px)}}a{{display:block;width:60px;height:50px;background:#13824c}}</style>\
            <div id=box><a id=first href=/one></a><a id=last href=/two></a></div>"
            ),
            240,
            200,
        );
        let a = box_of(&d, &f, "#first");
        let b = box_of(&d, &f, "#last");
        assert_eq!((a.y, b.y), (first, last), "{rule}");
        assert_eq!(pixel(&f, 20, first as u32), 0x13824c, "{rule}");
        assert!(
            f.hits
                .iter()
                .any(|h| (h.y, h.h) == (last.max(0), (50 + last.min(0)) as u32)),
            "{rule}"
        );
    }
}

#[test]
fn flex_gap_limits_zero_minimum_keeps_the_reverse_overflow_fallback() {
    for (min, align, positions) in [
        ("auto", "normal", (10, -10)),
        ("0", "stretch", (10, -10)),
        ("0%", "space-between", (10, -10)),
        ("0", "safe flex-start", (20, 0)),
        ("0", "flex-start", (10, -10)),
    ] {
        let (d, f) = render_html(
            &format!(
                "<style>main{{height:180px}}#box{{display:flex;flex-flow:row wrap-reverse;\
           width:50px;min-height:{min};max-height:30px;align-content:{align}}}\
           i{{flex:none;width:50px;height:20px}}</style><main><div id=box><i id=a></i><i id=b></i></div></main>"
            ),
            200,
            180,
        );
        let a = box_of(&d, &f, "#a");
        let b = box_of(&d, &f, "#b");
        assert_eq!((a.y, b.y), positions, "{min} {align}");
    }
}

#[test]
fn inline_flex_item_baseline_uses_the_first_wrapped_border_edge() {
    // DejaVu Sans 16px/20px puts the strut baseline 15px down.
    // The first 10px item starts 5px lower. With a reversed 28px
    // wrapper the upper line ends at 28 - 10 - 5 = 13, so shift by 2.
    for (flow, height, rule, x, start, end, tail) in [
        ("row wrap", 55, "", 0, 25, 40, 80),
        ("row wrap", 55, "order:-1", 0, 45, 20, 75),
        ("row wrap-reverse", 28, "", 0, 40, 15, 50),
        (
            "row wrap-reverse",
            28,
            "position:relative;top:3px",
            0,
            40,
            18,
            50,
        ),
        ("row wrap-reverse", 28, "margin-bottom:4px", 0, 44, 15, 54),
        ("column wrap", 55, "", 0, 25, 40, 80),
        ("column-reverse wrap-reverse", 55, "", 40, 65, 40, 75),
    ] {
        let d = parse(
            &format!(
                "<!doctype html><style>*{{margin:0;padding:0;border:0}}\
        body{{font:16px/20px 'DejaVu Sans'}}main{{padding-top:20px}}\
        #box{{display:inline-flex;width:100px;height:{height}px;gap:5px;flex-flow:{flow};align-content:flex-start}}\
        a{{display:block;flex:none;width:60px}}#first{{height:10px;background:#13824c}}\
        #peer{{height:20px;background:#304786;{rule}}}#tail{{height:3px}}</style>\
        <main><div id=box><a id=first href='/one'></a><a id=peer href='/two'></a></div></main><div id=tail></div>"
            ),
            "https://visual.example/",
        );
        let mut family = fonts();
        for scale in [1., 1.25, 2.] {
            let f = render_scaled(
                &d,
                &mut family,
                Viewport {
                    width: 180,
                    height: 100,
                    scroll: 0,
                },
                &Controls::default(),
                scale,
            );
            assert!(f.diagnostics.entries.is_empty(), "{:?}", f.diagnostics);
            assert_eq!(box_of(&d, &f, "#tail").y, tail, "{flow} {rule}");
            for (id, y, h, ink) in [
                ("#first", start, 10, 0x13824c),
                ("#peer", end, 20, 0x304786),
            ] {
                let b = box_of(&d, &f, id);
                assert_eq!(
                    (b.x, b.y, b.width, b.height),
                    (x, y, 60, h),
                    "{id} {flow} {rule}"
                );
                assert!(
                    f.hits
                        .iter()
                        .any(|hit| (hit.x, hit.y, hit.w, hit.h) == (x, y, 60, h))
                );
                let edge = |p: i32| f.canvas.physical_edge(i64::from(p)) as u32;
                assert_eq!(pixel(&f, edge(x), edge(y)), ink);
                assert_eq!(pixel(&f, edge(x + 60) - 1, edge(y + h as i32) - 1), ink);
            }
        }
    }
}

#[test]
fn inline_flex_item_baseline_uses_font_ascent_in_a_column_next_to_text() {
    // With negative leading, the 20px line's baseline is 17px
    // from the top and the 10px line's is 8px from the top.
    for (font, mode, rule, first, peer, end) in [
        ("20px/20px", "column", "", 9, 21, 37),
        ("16px/16px", "column", "", 5, 17, 33),
        ("20px/28px", "column", "", 13, 25, 41),
        ("20px/20px", "column", "order:-1", 20, 4, 32),
        ("16px/20px", "column-reverse", "", 18, 2, 30),
    ] {
        let (d, f) = render_html(
            &format!(
                "<style>body{{font:{font} 'DejaVu Sans'}}\
        #box{{display:inline-flex;width:144px;flex-direction:{mode};align-items:start}}\
        a{{display:block;flex:none;width:64px}}\
        #first{{height:12px;font:10px/10px 'DejaVu Sans'}}\
        #peer{{height:16px;font:16px/16px 'DejaVu Sans';{rule}}}#tail{{height:3px}}</style>\
        <main><div id=box><a id=first href='/one'>a</a><a id=peer href='/two'>b</a></div>X</main><div id=tail></div>"
            ),
            190,
            80,
        );
        let y = |id| box_of(&d, &f, id).y;
        assert_eq!(
            (y("#first"), y("#peer"), y("#tail")),
            (first, peer, end),
            "{font} {mode} {rule}"
        );
    }
}

#[test]
fn inline_flex_item_baseline_ignores_replaced_controls() {
    for flow in ["nowrap", "wrap", "wrap-reverse"] {
        let (d, f) = render_html(
            &format!(
                "<div style='font-size:0;line-height:40px'>\
            <input type=checkbox id=check style='width:16px;height:16px;display:inline-flex;\
            flex-wrap:{flow};overflow:visible;vertical-align:baseline'></div>\
            <div id=after style='height:3px'></div>"
            ),
            100,
            80,
        );
        let r = box_of(&d, &f, "#check");
        assert_eq!(
            (r.x, r.y, r.width, r.height, box_of(&d, &f, "#after").y),
            (0, 24, 16, 16, 40),
            "{flow}"
        );
        assert!(
            f.hits
                .iter()
                .any(|h| (h.x, h.y, h.w, h.h) == (0, 24, 16, 16)),
            "{flow}"
        );
    }
}

#[test]
fn inline_flex_item_baseline_skips_an_empty_group_after_collapse() {
    for flow in ["row wrap", "row wrap-reverse", "column wrap"] {
        let (d, f) = render_html(
            &format!(
                "<div style='font:16px/16px DejaVu Sans'>\
            <span style='display:inline-block;font:11px/11px DejaVu Sans'>a</span>\
            <div id=box style='display:inline-flex;flex-flow:{flow};width:100px;height:24px;\
            padding:2px;border:2px solid;border-bottom:4px solid;margin:2px'>\
            <div style='height:10px;width:22px;visibility:collapse'></div></div></div>\
            <div id=after style='height:3px'></div>"
            ),
            230,
            80,
        );
        let b = box_of(&d, &f, "#box");
        assert_eq!(
            (b.y, b.height, box_of(&d, &f, "#after").y),
            (2, 34, 38),
            "{flow}"
        );
    }
}

#[test]
fn block_control_small_toggles_keep_their_marks_and_targets_beside_floats() {
    let d = parse(
        "<!doctype html><style>*{margin:0}input{display:block;width:8px;height:8px}#c,#d{width:6px;height:6px}</style>\
    <div style='float:left;width:20px;height:40px'></div>\
    <input id=a type=radio checked><input id=b type=radio>\
    <input id=c type=checkbox checked><input id=d type=checkbox>",
        "https://visual.example/",
    );
    for scale in [1., 1.25, 2.] {
        let f = render_scaled(
            &d,
            &mut fonts(),
            Viewport {
                width: 80,
                height: 48,
                scroll: 0,
            },
            &Controls::default(),
            scale,
        );
        assert!(f.diagnostics.entries.is_empty());
        for (sel, y, n, ink) in [
            ("#a", 0, 8, 0x277453),
            ("#b", 8, 8, 0xffffff),
            ("#c", 16, 6, 0x277453),
            ("#d", 22, 6, 0xffffff),
        ] {
            let r = box_of(&d, &f, sel);
            assert_eq!((r.x, r.y, r.width, r.height), (20, y, n, n));
            let e = |x: i32| f.canvas.physical_edge(i64::from(x)) as u32;
            let half = n as i32 / 2;
            assert_eq!(
                pixel(&f, e(20 + half), e(y + half)) & 0xffffff,
                ink,
                "{sel} at {scale}"
            );
            assert!(f.hits.iter().any(|h| (h.x, h.y, h.w, h.h) == (20, y, n, n)
                && matches!(h.action, mg_sparkle::render::Action::Toggle(_))));
        }
    }
}

#[test]
fn block_control_places_replaced_boxes_without_inline_leading_or_float_overlap() {
    for element in [
        "<input>",
        "<select></select>",
        "<textarea></textarea>",
        "<button>OK</button>",
        "<canvas></canvas>",
        "<svg></svg>",
    ] {
        let first = element.replacen('>', " id=a>", 1);
        let last = element.replacen('>', " id=b>", 1);
        let (d, f) = render_html(
            &format!(
                "<style>main>*{{display:block;width:25%;height:20px;margin:0 auto;box-sizing:border-box}}</style>\
        <div style='float:left;width:80px;height:15px'></div><main>{first}{last}</main><div id=end></div>"
            ),
            192,
            80,
        );
        let a = box_of(&d, &f, "#a");
        let b = box_of(&d, &f, "#b");
        assert_eq!(
            (a.x, a.y, a.width, b.x, b.y, box_of(&d, &f, "#end").y),
            (112, 0, 48, 72, 20, 40),
            "{element}"
        );
    }
}

#[test]
fn inline_closing_edges_do_not_add_a_line_after_a_break() {
    for (direction, edge, content, height) in [
        ("ltr", "padding-right:9px", "A<br>", 20),
        ("rtl", "padding-left:9px", "A<br>  ", 20),
        ("ltr", "border-right:9px solid", "A<b><br></b>", 20),
        ("ltr", "margin-right:9px", "A<br><br>", 40),
        ("ltr", "padding-right:9px", "A<br><i hidden>skip</i>", 20),
        ("ltr", "padding-right:9px;white-space:nowrap", "A<br> ", 20),
        (
            "ltr",
            "padding-right:9px",
            "A<br><i style='display:contents'></i>",
            20,
        ),
        ("ltr", "padding-right:9px", "A<br><i></i>", 40),
        ("rtl", "padding-left:9px", "A<br><i><b></b></i>", 40),
        ("ltr", "padding-right:9px", "A<br>B", 40),
        (
            "ltr",
            "padding-right:9px",
            "A<br><i style='position:absolute'></i>",
            40,
        ),
        (
            "rtl",
            "padding-left:9px",
            "A<br><i style='position:fixed'></i>",
            40,
        ),
        (
            "ltr",
            "padding-right:9px",
            "A<br><i hidden style='position:absolute'></i>",
            20,
        ),
    ] {
        let (d, f) = render_html(
            &format!(
                "<div id=one style='font:16px/20px sans-serif;direction:{direction}'>\
             <span style=\"{edge}\"><span>{content}</span></span></div>\
             <a id=tail href=/next style='display:block;width:80px;height:12px;background:green'></a>"
            ),
            220,
            100,
        );
        assert_eq!(
            box_of(&d, &f, "#one").height,
            height,
            "{direction} {edge} {content}"
        );
        let y = height as i32;
        assert_eq!(box_of(&d, &f, "#tail").y, y);
        assert!(
            f.hits
                .iter()
                .any(|h| (h.x, h.y, h.w, h.h) == (0, y, 80, 12))
        );
        assert_eq!(pixel(&f, 79, height) & 0xffffff, 0x008000);
        assert_eq!(pixel(&f, 79, height + 12) & 0xffffff, 0xffffff);
    }
}

#[test]
fn flex_row_ratio_grows_to_the_final_inner_width_before_clamping_height() {
    for (rule, expected) in [
        ("aspect-ratio:1/2;max-height:100px", 100),
        (
            "aspect-ratio:2;box-sizing:border-box;padding:3px 5px;border:2px solid",
            50,
        ),
        ("aspect-ratio:2;padding:3px 5px;border:2px solid", 53),
        ("aspect-ratio:1/2;height:27px", 27),
    ] {
        let (d, f) = render_html(
            &format!(
                "<div style='display:flex;align-items:flex-start;width:140px'>\
            <div id=box style='flex:1;{rule};background:#13824c'></div>\
            <div id=peer style='flex:none;width:40px;height:20px'></div></div><p></p>"
            ),
            200,
            230,
        );
        let b = box_of(&d, &f, "#box");
        assert_eq!((b.width, b.height), (100, expected), "{rule}");
        assert_eq!(box_of(&d, &f, "#peer").x, 100);
        assert_eq!(box_of(&d, &f, "p").y, expected as i32);
        assert_eq!(pixel(&f, 80, expected - 4) & 0xffffff, 0x13824c);
        assert_eq!(pixel(&f, 80, expected) & 0xffffff, 0xffffff);
    }
}

#[test]
fn flex_row_ratio_preserves_content_only_for_an_automatic_minimum_height() {
    for (limit, expected) in [("", 180), ("min-height:48px", 128), ("max-height:84px", 84)] {
        let (d, f) = render_html(
            &format!(
                "<div style='display:flex;align-items:flex-start;width:180px'>\
            <div id=box style='flex:1;aspect-ratio:1;{limit}'><div style='width:20px;height:180px'></div></div>\
            <div style='flex:none;width:52px;height:26px'></div></div><p></p>"
            ),
            240,
            240,
        );
        let b = box_of(&d, &f, "#box");
        assert_eq!((b.width, b.height), (128, expected), "{limit}");
        assert_eq!(box_of(&d, &f, "p").y, expected as i32);
    }
}

#[test]
fn flex_row_ratio_transfers_a_content_minimum_before_adding_padding() {
    for (cap, width) in [("", 110), ("max-width:40px", 54), ("max-width:50%", 74)] {
        let (d, f) = render_html(
            &format!(
                "<div style='display:flex;flex-direction:row-reverse;align-items:flex-start;width:120px'>\
            <div id=box style='flex:none;aspect-ratio:2;min-height:48px;padding:3px 5px;border:2px solid;{cap}'>\
            <div style='width:38px;height:18px'></div></div><div id=peer style='flex:none;width:5px'></div></div><p></p>"
            ),
            240,
            180,
        );
        let b = box_of(&d, &f, "#box");
        assert_eq!(
            (b.x, b.width, b.height),
            (120 - width as i32, width, 58),
            "{cap}"
        );
        assert_eq!(box_of(&d, &f, "#peer").x, b.x - 5);
        assert_eq!(box_of(&d, &f, "p").y, 58);
    }
}

#[test]
fn flex_row_ratio_does_not_force_a_minimum_on_scrollable_overflow() {
    for keyword in ["max-content", "min-content"] {
        let (d, f) = render_html(
            &format!(
                "<div style='display:flex;width:160px;align-items:flex-start'>\
           <div id=box style='flex:0 0 20px;width:{keyword};overflow:hidden;min-height:30px;aspect-ratio:2'></div>\
           <div id=peer style='flex:none;width:5px'></div></div>"
            ),
            240,
            90,
        );
        let b = box_of(&d, &f, "#box");
        assert_eq!((b.width, b.height), (20, 30), "{keyword}");
        assert_eq!(box_of(&d, &f, "#peer").x, 20);
    }
}

#[test]
fn flex_row_ratio_applies_resolved_maximum_before_extent_validation() {
    for limit in ["40px", "40%", "calc(20% + 20px)"] {
        for edge in ["", "box-sizing:border-box;padding:3px 5px;border:2px solid"] {
            let (d, f) = render_html(
                &format!(
                    "<div style='display:flex;width:200px;height:100px;align-items:flex-start'>\
                <div id=box style='flex:0 0 200px;max-width:200px;aspect-ratio:1/10000;max-height:{limit};{edge}'>\
                <div style='height:40px'></div></div></div>"
                ),
                240,
                140,
            );
            let b = box_of(&d, &f, "#box");
            assert_eq!((b.width, b.height), (200, 40), "{limit} {edge}");
        }
    }
}

#[test]
fn flex_row_ratio_respects_the_transferred_maximum_on_a_wide_child() {
    for limit in ["30%", "30px"] {
        let (d, f) = render_html(
            &format!(
                "<div style='display:flex;width:160px;height:100px;align-items:flex-start'>\
                 <div id=outer style='flex:0 0 60px;aspect-ratio:2;min-height:0;max-height:{limit};margin:0 5px'>\
                 <div id=child style='width:100px;height:10px'></div></div>\
                 <div id=peer style='flex:none;width:5px'></div></div>"
            ),
            200,
            120,
        );
        let outer = box_of(&d, &f, "#outer");
        assert_eq!((outer.x, outer.width, outer.height), (5, 60, 30), "{limit}");
        assert_eq!(box_of(&d, &f, "#child").width, 100);
        assert_eq!(box_of(&d, &f, "#peer").x, 70);
    }
}

#[test]
fn flex_row_ratio_transfers_stretch_before_padding_and_border() {
    for (flow, x) in [("row", 0), ("row-reverse", -10)] {
        for minimum in ["30px", "50%"] {
            let (d, f) = render_html(
                &format!(
                    "<div style='display:flex;flex-direction:{flow};width:180px;height:100px'>\
             <div id=outer style='flex:0 0 48px;aspect-ratio:2;min-height:{minimum};padding:5px 7px;border:2px solid'>\
             <div style='width:10px;height:48px'></div></div><div style='flex:none;width:40px'></div></div>"
                ),
                300,
                140,
            );
            let outer = box_of(&d, &f, "#outer");
            assert_eq!(
                (outer.x, outer.width, outer.height),
                (x, 190, 100),
                "{flow} {minimum}"
            );
        }
    }
}

#[test]
fn flex_row_ratio_sets_the_next_line_and_link_hit_after_wrapping() {
    let (d, f) = render_html(
        "<div style='display:flex;flex-wrap:wrap;width:172px;height:90px'>\
         <div id=box style='flex:1;aspect-ratio:2;min-height:0;padding:3px 6px;border:2px solid'>\
         <div style='width:130px;height:14px'></div></div>\
         <a id=tail href=/next style='display:block;flex:none;width:30px;height:12px;background:green'></a></div>",
        220,
        130,
    );
    let b = box_of(&d, &f, "#box");
    assert_eq!((b.width, b.height), (172, 88));
    assert_eq!(box_of(&d, &f, "#tail").y, 88);
    assert!(
        f.hits
            .iter()
            .any(|h| (h.x, h.y, h.w, h.h) == (0, 88, 30, 12))
    );
    assert_eq!(pixel(&f, 29, 88) & 0xffffff, 0x008000);
    assert_eq!(pixel(&f, 29, 100) & 0xffffff, 0xffffff);
}

#[test]
fn row_last_baseline_groups_do_not_move_first_baselines() {
    for direction in ["row", "row-reverse"] {
        for (content, height, top) in [
            ("two<br>lines", 40, 28),
            ("two lines", 40, 28),
            ("two<br>or<br>three", 60, 8),
            ("two", 20, 48),
        ] {
            let (doc, f)=render_html(&format!("<style>#row{{display:flex;flex-direction:{direction};font:16px/20px sans-serif;height:80px}}
            #row>div{{width:60px;align-self:last baseline}}#row>#a,#row>#d{{align-self:baseline}}
            #a{{margin-top:10px}}#b{{height:32px}}#c{{margin-bottom:5px}}</style>
            <div id=row><div id=a>first</div><div id=b>one</div><div id=c>{content}</div><div id=d>other</div></div>
            <div id=tail style='height:2px'></div>"),420,180);
            for (s, y, h) in [
                ("#row", 0, 80),
                ("#a", 10, 20),
                ("#b", 48, 32),
                ("#c", top, height),
                ("#d", 10, 20),
                ("#tail", 80, 2),
            ] {
                let r = box_of(&doc, &f, s);
                assert_eq!((r.y, r.height), (y, h), "{direction} {content} {s}");
            }
        }
    }
}

#[test]
fn row_last_baseline_uses_the_allocated_text_width_and_insets() {
    for (ht, y) in [(80, 48), (30, -2)] {
        let (doc, f) = render_html(
            &format!(
                "<style>#row{{display:flex;height:{ht}px;width:120px;font:16px/20px sans-serif}}
        #row>div{{flex:1 1 120px;min-width:0;align-self:last baseline}}
        #a{{padding:4px 0 6px;border:1px solid black}}#b{{margin-bottom:3px}}</style>
        <div id=row><div id=a>one</div><div id=b>two lines</div></div>"
            ),
            180,
            140,
        );
        for (sel, top, w, h) in [("#a", y, 61, 32), ("#b", y - 15, 59, 40)] {
            let r = box_of(&doc, &f, sel);
            assert_eq!((r.y, r.width, r.height), (top, w, h), "{ht} {sel}");
        }
    }
}

#[test]
fn row_last_baseline_moves_paint_and_link_hits_before_emission() {
    let doc = parse(
        "<!doctype html><style>*{margin:0;padding:0;border:0}\
        #row{display:flex;height:80px;font:16px/20px sans-serif}
    #row>a{display:block;align-self:last baseline;width:60px;background:#304786;color:white}
    #a{height:32px}#b{margin-bottom:5px}</style>
    <div id=row><a id=a href='/one'>one</a><a id=b href='/two'>two<br>lines</a></div>",
        "https://visual.example/",
    );
    let mut font = fonts();
    for scale in [1., 1.25, 2.] {
        let frame = render_scaled(
            &doc,
            &mut font,
            Viewport {
                width: 180,
                height: 100,
                scroll: 0,
            },
            &Controls::default(),
            scale,
        );
        assert!(
            frame.diagnostics.entries.is_empty(),
            "{:?}",
            frame.diagnostics.entries
        );
        for (s, x, y, h) in [("#a", 0, 48, 32), ("#b", 60, 28, 40)] {
            let r = box_of(&doc, &frame, s);
            assert_eq!((r.x, r.y, r.width, r.height), (x, y, 60, h));
            assert!(
                frame
                    .hits
                    .iter()
                    .any(|q| (q.x, q.y, q.w, q.h) == (x, y, 60, h))
            );
            let px = frame.canvas.physical_edge(i64::from(x) + 57) as u32;
            let start = frame.canvas.physical_edge(i64::from(y)) as u32;
            let end = frame.canvas.physical_edge(i64::from(y) + i64::from(h)) as u32;
            for (py, c) in [
                (start - 1, 0xffffff),
                (start, 0x304786),
                (end - 1, 0x304786),
                (end, 0xffffff),
            ] {
                assert_eq!(pixel(&frame, px, py) & 0xffffff, c, "{scale} {s} {py}");
            }
        }
    }
}

#[test]
fn row_last_baseline_rejects_unimplemented_contexts() {
    let mut font = fonts();
    for (parent, child) in [
        ("height:auto", ""),
        ("flex-wrap:wrap", ""),
        ("flex-direction:column", ""),
        ("display:grid", ""),
        ("align-items:last baseline", ""),
        ("", "margin-bottom:auto"),
        ("", "overflow:hidden"),
        ("", "display:flex"),
    ] {
        let doc = parse(
            &format!(
                "<!doctype html><style>#row{{display:flex;height:80px;{parent}}}\
                #a{{align-self:last baseline;{child}}}</style>
        <div id=row><div id=a>example</div></div>"
            ),
            "https://visual.example/",
        );
        let f = render_scaled(
            &doc,
            &mut font,
            Viewport {
                width: 220,
                height: 160,
                scroll: 0,
            },
            &Controls::default(),
            1.,
        );
        assert!(!f.diagnostics.entries.is_empty(), "{parent} {child}");
    }
}

#[test]
fn row_last_baseline_counts_empty_lines_created_by_breaks() {
    for (content, y, h) in [
        ("A<br>", 80, 20),
        ("A<br><br>", 60, 40),
        ("A<br>  <br>", 60, 40),
        ("A<br><span style=padding-left:1px><br></span>", 60, 40),
        ("<span style=padding-left:1px></span>", 80, 20),
        ("<br>A", 60, 40),
        ("<br>", 80, 20),
    ] {
        let (d, f) = render_html(
            &format!(
                "<style>#row{{display:flex;height:100px;font:16px/20px sans-serif}}
        #row>div{{width:100px;align-self:last baseline}}</style>
        <div id=row><div id=a>{content}</div><div id=b>B</div></div>"
            ),
            240,
            120,
        );
        let a = box_of(&d, &f, "#a");
        assert_eq!(
            (a.y, a.height, box_of(&d, &f, "#b").y),
            (y, h, 80),
            "{content}"
        );
    }
}

#[test]
fn row_last_baseline_does_not_skip_disclosure_markers() {
    let doc = parse(
        "<!doctype html><style>*{margin:0;padding:0;border:0}
    #row{display:flex;height:100px;font:16px/20px sans-serif}\
        #row>*{width:1px;min-width:0;align-self:last baseline}</style>
    <div id=row><details open>X</details><div id=b>B</div></div>",
        "https://visual.example/",
    );
    let f = render_scaled(
        &doc,
        &mut fonts(),
        Viewport {
            width: 240,
            height: 140,
            scroll: 0,
        },
        &Controls::default(),
        1.,
    );
    assert!(!f.diagnostics.entries.is_empty());
}

#[test]
fn row_last_baseline_charges_nested_text_before_layout() {
    let spans = format!("<span>{}</span>", "x ".repeat(8000)).repeat(9);
    let doc = parse(
        &format!(
            "<!doctype html><style>#row{{display:flex;height:100px;font:16px/20px sans-serif}}
    #a{{align-self:last baseline;white-space:pre}}</style>
    <div id=row><div id=a>{spans}</div></div>"
        ),
        "https://visual.example/",
    );
    let f = render_scaled(
        &doc,
        &mut fonts(),
        Viewport {
            width: 240,
            height: 140,
            scroll: 0,
        },
        &Controls::default(),
        1.,
    );
    assert!(
        f.diagnostics
            .entries
            .iter()
            .any(|e| e.message.contains("last baseline scratch")),
        "{:?}",
        f.diagnostics.entries
    );
}

#[test]
fn inline_boxes_around_breaks_set_the_line_height_without_adding_advance() {
    for (content, height) in [
        ("<br style='line-height:40px'>", 20),
        ("<span style='line-height:8px'><br></span>", 20),
        ("<span style='line-height:40px'><br></span>", 40),
        ("A<span style='line-height:40px'><br></span>B", 60),
        (
            "A<br><span style='padding-left:1px;line-height:40px'><br></span>",
            60,
        ),
        (
            "<span style='line-height:70px'><i style='line-height:20px'><br></i></span>",
            70,
        ),
        (
            "<span style='line-height:40px'><i style='line-height:50px'><br></i></span>",
            50,
        ),
        (
            "<span style='line-height:40px'><i style='display:contents;line-height:60px'><br></i></span>",
            40,
        ),
    ] {
        let (d, f) = render_html(
            &format!(
                "<div id=one style='font:16px/20px sans-serif'>{content}</div>\
                <a id=tail href=/next style='display:block;width:80px;height:12px;background:green'></a>"
            ),
            220,
            100,
        );
        assert_eq!(box_of(&d, &f, "#one").height, height, "{content}");
        assert_eq!(box_of(&d, &f, "#tail").y, height as i32, "{content}");
        assert!(
            f.hits
                .iter()
                .any(|h| (h.x, h.y, h.w, h.h) == (0, height as i32, 80, 12))
        );
        assert_eq!(pixel(&f, 79, height) & 0xffffff, 0x008000);
        assert_eq!(pixel(&f, 79, height + 12) & 0xffffff, 0xffffff);
    }
}

#[test]
fn row_last_baseline_includes_tall_blank_lines_with_or_without_padding() {
    let (d, f) = render_html(
        "<style>#row{display:flex;height:120px;font:16px/30px sans-serif}
        #row>div{width:80px;align-self:last baseline}span{line-height:70px}</style>
        <div id=row><div id=a>A<br><span><br></span></div>
        <div id=b>A<br><span style='padding-left:1px'><br></span></div>
        <div id=c>C</div></div>",
        260,
        140,
    );
    for selector in ["#a", "#b"] {
        let r = box_of(&d, &f, selector);
        assert_eq!((r.y, r.height), (20, 100), "{selector}");
    }
    assert_eq!(box_of(&d, &f, "#c").y, 70);
}

#[test]
fn inline_block_exports_the_last_blank_line_baseline_across_inline_edges() {
    for (rule, height, y) in [
        ("", 40, 20),
        ("padding-left:1px", 40, 20),
        ("line-height:40px", 60, 30),
        ("line-height:40px;padding-left:1px", 60, 30),
    ] {
        let (d, f) = render_html(
            &format!(
                "<style>#row{{font:16px/20px sans-serif}}
                #row>div{{display:inline-block;width:80px}}</style>
                <div id=row><div id=a>A<br><span style='{rule}'><br></span></div>\
                <div id=b>B</div></div>"
            ),
            210,
            100,
        );
        assert_eq!(box_of(&d, &f, "#a").height, height, "{rule}");
        assert_eq!(box_of(&d, &f, "#b").y, y, "{rule}");
    }
}

#[test]
fn reversed_flex_lines_keep_their_start_edge_when_an_item_cannot_fit() {
    for (parent, child, expected) in [
        ("height:4px", "width:30px", (84, 67, 46, 14)),
        (
            "height:4px",
            "width:30px;box-sizing:border-box;max-height:2px",
            (84, 67, 30, 14),
        ),
        (
            "height:4px;align-content:stretch",
            "width:30px;min-height:8px",
            (84, 59, 46, 22),
        ),
        (
            "height:4px;align-content:space-between",
            "width:30px;min-height:8px",
            (84, 81, 46, 22),
        ),
        (
            "height:4px;align-content:safe center",
            "width:30px",
            (84, 81, 46, 14),
        ),
        (
            "height:24px",
            "width:30px;height:32px;max-height:20px",
            (84, 67, 46, 34),
        ),
        (
            "height:40px",
            "width:30px;height:32px;max-height:4px",
            (84, 99, 46, 18),
        ),
        (
            "width:4px;flex-direction:column",
            "height:30px",
            (66, 81, 16, 44),
        ),
        (
            "width:4px;flex-direction:column;direction:rtl",
            "height:30px",
            (84, 81, 16, 44),
        ),
    ] {
        let (d, f) = render_html(
            &format!(
                "<section style='display:flex;flex-flow:row wrap-reverse;align-items:stretch;\
             margin:80px;width:100px;height:100px;{parent}'>\
             <a id=a href=/a style='flex:none;margin:1px 2px 3px 4px;padding:5px 6px;\
             border:2px solid;background:green;{child}'></a></section>"
            ),
            360,
            300,
        );
        let a = box_of(&d, &f, "#a");
        assert_eq!((a.x, a.y, a.width, a.height), expected, "{parent} {child}");
        assert!(f.hits.iter().any(|h| (h.x, h.y, h.w, h.h) == expected));
        assert_eq!(
            pixel(&f, a.x as u32 + 3, a.y as u32 + 3) & 0xffffff,
            0x008000
        );
    }
}

#[test]
fn reversed_line_overflow_depends_on_the_remaining_items_after_collapse() {
    for (height, items, y, h) in [
        (
            40,
            "<i style='visibility:collapse;min-height:60px'></i><i id=a style='min-height:8px'></i>",
            80,
            40,
        ),
        (
            40,
            "<i style='visibility:collapse;min-height:60px'></i><i id=a style='min-height:48px'></i>",
            72,
            48,
        ),
        (
            20,
            "<div id=a style='min-height:min-content'><div style='height:30px'></div></div>",
            70,
            30,
        ),
        (
            20,
            "<div id=a style='min-height:32px;margin-top:auto'></div>",
            68,
            32,
        ),
        (
            20,
            "<div id=a style='min-height:32px;position:relative;top:4px'></div>",
            72,
            32,
        ),
    ] {
        let (d, f) = render_html(
            &format!(
                "<style>#row{{display:flex;flex-flow:row wrap-reverse;width:80px;\
             height:{height}px;margin:80px;align-content:stretch}}#a{{width:20px}}</style>\
             <div id=row>{items}</div>"
            ),
            320,
            300,
        );
        let a = box_of(&d, &f, "#a");
        assert_eq!((a.y, a.height), (y, h), "{items}");
    }
}

#[test]
fn adjoining_block_edges_share_a_margin_with_their_siblings() {
    for (outer, inner, adjacent, space, style, expected) in [
        (12, 5, 6, "", "", (58, 20, 58, 90)),
        (3, 9, 6, " ", "", (55, 20, 55, 84)),
        (-5, -3, 0, "", "", (35, 20, 35, 50)),
        (3, 9, 6, "", "padding-top:1px", (52, 30, 62, 91)),
        (3, 9, 6, "", "padding-bottom:1px", (55, 30, 55, 91)),
        (3, 9, 6, "", "border:2px solid", (52, 42, 63, 100)),
        (3, 9, 6, "", "overflow:hidden", (52, 38, 61, 96)),
    ] {
        let (d, f) = render_html(
            &format!(
                "<style>section{{margin:30px;overflow:hidden}}\
                 #prev,#tail{{height:10px;margin:{adjacent}px 0}}\
                 #wrap{{margin:{outer}px 0;{style}}}\
                 #item{{margin:{inner}px 0;height:20px}}</style>\
                 <section><div id=prev></div><div id=wrap>{space}<div id=item></div>{space}</div>\
                 <div id=tail></div></section>"
            ),
            320,
            180,
        );
        let wrap = box_of(&d, &f, "#wrap");
        let item = box_of(&d, &f, "#item");
        let tail = box_of(&d, &f, "#tail");
        assert_eq!(
            (wrap.y, wrap.height, item.y, tail.y),
            expected,
            "{outer} {inner} {adjacent} {style}"
        );
    }
}

#[test]
fn adjoining_block_edges_keep_ancestors_in_the_same_group() {
    let (d, f) = render_html(
        "<section style='overflow:hidden'><div style='margin-top:10px'>\
         <div id=wrap style='min-height:20px;background:red'>\
         <div style='height:10px;margin-top:10px'></div></div></div></section>",
        320,
        160,
    );
    let wrap = box_of(&d, &f, "#wrap");
    assert_eq!((wrap.y, wrap.height), (10, 20));
}

#[test]
fn adjoining_block_edges_use_distinct_first_and_last_children() {
    for (min_height, top_margin, expected) in
        [(0, 12, (42, 32, 42, 58, 87)), (55, 6, (36, 55, 36, 52, 96))]
    {
        let (d, f) = render_html(
            &format!(
                "<section style='margin:30px;overflow:hidden'>\
                 <div id=wrap style='margin:4px 0 5px;min-height:{min_height}px'>\
                 <div id=first style='height:12px;margin:{top_margin}px 0 4px'></div>\
                 <div id=last style='height:16px;margin:3px 0 13px'></div></div>\
                 <div id=tail style='height:8px;margin-top:3px'></div></section>"
            ),
            320,
            180,
        );
        let wrap = box_of(&d, &f, "#wrap");
        let first = box_of(&d, &f, "#first");
        let last = box_of(&d, &f, "#last");
        let tail = box_of(&d, &f, "#tail");
        assert_eq!(
            (wrap.y, wrap.height, first.y, last.y, tail.y),
            expected,
            "min-height: {min_height}px"
        );
    }
}

#[test]
fn padded_blank_lines_advance_the_painted_text_at_normal_line_height() {
    for clear in ["", "clear:both"] {
        let (d, f) = render_html(
            &format!(
                "<div id=a style='font:16px/normal sans-serif'>\
                 A<br><span style='padding-left:1px'><br style='{clear}'></span>Z</div>\
                 <div id=one style='font:16px/normal sans-serif'>X</div>"
            ),
            240,
            160,
        );
        let line = box_of(&d, &f, "#one").height;
        let y = |word| f.text_runs.iter().find(|r| r.text == word).unwrap().y;
        assert_eq!(box_of(&d, &f, "#a").height, 3 * line, "{clear}");
        assert_eq!(y("Z") - y("A"), 2 * line as i32, "{clear}");
    }
}

#[test]
fn wrap_at_spaces_before_text_that_includes_inline_edges() {
    for (content, y, height) in [
        ("<span style='padding-right:60px'>X</span>", 0, 20),
        ("<span style='padding-left:60px'>X</span>Z", 0, 20),
        ("A<span style='padding-right:60px'>X</span>", 0, 20),
        ("A <span style='padding-right:60px'>X</span>", 20, 40),
        ("A <span style='padding-left:60px'>X</span>", 20, 40),
        ("<span style='padding-right:60px'>A</span> X", 20, 40),
    ] {
        let (d, f) = render_html(
            &format!("<div id=a style='width:60px;font:16px/20px sans-serif'>{content}</div>"),
            240,
            120,
        );
        let text = f.text_runs.iter().find(|r| r.text == "X").unwrap();
        assert_eq!(box_of(&d, &f, "#a").height, height, "{content}");
        assert!((y..y + 20).contains(&text.y), "{content}");
    }
}

#[test]
fn row_last_baseline_measures_the_line_that_is_actually_painted() {
    for (lh, content, word, lines) in [
        (
            "normal",
            "A<br><span style='padding-left:1px'><br></span>Z",
            "Z",
            3,
        ),
        ("20px", "A<br><br style='clear:both'>", "A", 2),
        ("20px", "<span style='padding-right:60px'>X</span>", "X", 1),
        ("20px", "<span style='padding-left:60px'>X</span>Z", "Z", 1),
    ] {
        let (d, f) = render_html(
            &format!(
                "<style>#row{{display:flex;height:100px;font:16px/{lh} sans-serif}}\
                 #row>div{{width:60px;min-width:0;align-self:last baseline}}</style>\
                 <div id=row><div id=a>{content}</div><div id=b>B</div></div>"
            ),
            240,
            120,
        );
        let a = box_of(&d, &f, "#a");
        let b = box_of(&d, &f, "#b");
        let y = |label| f.text_runs.iter().find(|r| r.text == label).unwrap().y;
        assert_eq!(a.height, lines * b.height, "{content}");
        assert_eq!(b.y + b.height as i32, 100, "{content}");
        let offset = if word == "A" { b.height as i32 } else { 0 };
        assert_eq!(y(word) + offset, y("B"), "{content}");
    }
}

#[test]
fn adjoining_block_edges_keep_both_signs_when_joining_the_next_sibling() {
    for (top, bottom, outer, expected) in [(6, -4, 0, (32, 63)), (-2, 13, -5, (26, 66))] {
        let (d, f) = render_html(
            &format!(
                "<section style='margin:30px;padding:1px'>\
                 <div id=wrap style='margin:-5px 0 {outer}px'>\
                 <div id=first style='height:12px;margin:{top}px 0 4px'></div>\
                 <div style='height:16px;margin:3px 0 {bottom}px'></div></div>\
                 <div id=tail style='height:8px;margin-top:3px'></div></section>",
            ),
            320,
            180,
        );
        let wrap = box_of(&d, &f, "#wrap");
        assert_eq!(wrap.height, 32, "{top} {bottom}");
        assert_eq!(wrap.y, box_of(&d, &f, "#first").y);
        assert_eq!((wrap.y, box_of(&d, &f, "#tail").y), expected);
    }
}

#[test]
fn adjoining_block_edges_skip_only_collapsible_whitespace() {
    let whitespace = " ".repeat(16_383);
    for (suffix, y) in [("", 52), ("x", 77), ("&nbsp;", 77)] {
        let (d, f) = render_html(
            &format!(
                "<section style='margin:30px;overflow:hidden;font:16px/20px sans-serif'>\
                 <div style='margin:6px 0;height:10px'></div>\
                 <div id=wrap style='margin:3px 0'>{whitespace}{suffix}\
                 <div id=item style='margin:5px 0;height:20px'></div></div></section>"
            ),
            320,
            180,
        );
        assert_eq!(box_of(&d, &f, "#wrap").y, 52);
        assert_eq!(box_of(&d, &f, "#item").y, y, "{suffix}");
    }
}

#[test]
fn adjoining_block_edges_respect_unsupported_display_boundaries() {
    let doc = parse(
        "<!doctype html><section style='overflow:hidden'>\
         <div id=wrap style='display:flow-root;margin:2px'>\
         <div id=item style='height:12px;margin:9px'></div></div></section>",
        "https://visual.example/",
    );
    let frame = render_scaled(
        &doc,
        &mut fonts(),
        Viewport {
            width: 320,
            height: 120,
            scroll: 0,
        },
        &Controls::default(),
        1.,
    );
    let wrap = box_of(&doc, &frame, "#wrap");
    let child = box_of(&doc, &frame, "#item");
    assert_eq!((wrap.height, child.y - wrap.y), (30, 9));
    assert!(frame.diagnostics.entries.iter().any(|d| {
        d.kind == "css-unsupported"
            && d.node == Some(wrap.node)
            && d.message.contains("display: flow-root")
    }));
}

#[test]
fn adjoining_block_edges_clip_inspector_boxes_at_the_owner() {
    let (doc, frame) = render_html(
        "<section style='margin:40px;overflow:hidden'>\
         <div style='height:0;margin:3px'></div>\
         <div id=wrap style='margin:-5px;min-height:35px'>\
         <div id=item style='height:12px;margin:3px'></div></div>\
         <div id=tail style='margin:4px;height:8px'></div></section>",
        320,
        160,
    );
    let wrap = box_of(&doc, &frame, "#wrap");
    let item = box_of(&doc, &frame, "#item");
    assert_eq!((wrap.y, wrap.height, item.y, item.height), (40, 33, 40, 10));
    assert_eq!(box_of(&doc, &frame, "#tail").y, 72);
}

#[test]
fn clipping_alone_does_not_end_an_adjoining_group() {
    let (doc, frame) = render_html(
        "<section style='overflow:hidden'>\
         <div id=wrap style='overflow:clip;margin-bottom:10px'>\
         <div style='padding-top:20px'>\
         <div style='height:10px;margin:-20px 0 10px'></div></div></div>\
         <div id=tail style='height:1px'></div></section>",
        320,
        160,
    );
    assert_eq!(box_of(&doc, &frame, "#wrap").height, 20);
    assert_eq!(box_of(&doc, &frame, "#tail").y, 30);
}
