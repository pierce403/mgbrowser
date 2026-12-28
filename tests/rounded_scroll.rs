//! Rounded backgrounds, borders and overflow masks share the document-to-viewport transform.
use mg_sparkle::{
    document::parse,
    paint::Fonts,
    render::{Controls, Frame, Viewport, render_scaled},
};

fn render(html: &str, scroll: i32, scale: f32) -> Frame {
    let mut fonts = Fonts::from_bytes(
        std::fs::read(
            std::env::var("MGBROWSER_FONT")
                .unwrap_or_else(|_| "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf".into()),
        )
        .unwrap(),
    )
    .unwrap();
    let document = parse(html, "https://fixture.test/");
    let frame = render_scaled(
        &document,
        &mut fonts,
        Viewport {
            width: 320,
            height: 200,
            scroll,
        },
        &Controls::default(),
        scale,
    );
    assert!(
        frame.diagnostics.entries.is_empty(),
        "{:?}",
        frame.diagnostics
    );
    frame
}

#[test]
fn fixed_rounded_controls_keep_their_height_when_the_page_scrolls() {
    let html = "<style>html,body{margin:0;background:white}#header{position:fixed;top:8px;left:8px;width:240px;height:48px;border-radius:28px;background:#f0f4f9;border:1px solid #dddddd;box-sizing:border-box}#button{position:fixed;top:12px;left:256px;width:56px;height:40px;border-radius:100px;background:#0b57d0}#page{height:1200px}</style><div id=header></div><div id=button></div><div id=page></div>";
    for scale in [1.0, 1.35, 2.0] {
        let initial = render(html, 0, scale);
        assert!(initial.canvas.pixels.contains(&0xf0f4f9));
        assert!(initial.canvas.pixels.contains(&0x0b57d0));
        for scroll in [64, 338, 600] {
            let scrolled = render(html, scroll, scale);
            assert!(
                initial.canvas.pixels == scrolled.canvas.pixels,
                "fixed rounded controls changed at scroll {scroll}, scale {scale}"
            );
        }
    }
}

#[test]
fn scrolled_rounded_overflow_mask_matches_the_same_box_at_the_viewport_origin() {
    let css = "<style>html,body{margin:0;background:white}#box{width:160px;height:48px;border-radius:24px;border:4px solid #008800;box-sizing:border-box;overflow:hidden;background:red}#child{width:220px;height:160px;background:#0000ff}</style>";
    let box_html = "<div id=box><div id=child></div></div>";
    let origin = format!("{css}{box_html}");
    let displaced = format!("{css}<div style='height:600px'></div>{box_html}");
    for scale in [1.0, 1.35, 2.0] {
        let expected = render(&origin, 0, scale);
        assert!(expected.canvas.pixels.contains(&0x008800));
        assert!(expected.canvas.pixels.contains(&0x0000ff));
        let scrolled = render(&displaced, 600, scale);
        assert!(
            expected.canvas.pixels == scrolled.canvas.pixels,
            "rounded overflow mask changed after viewport translation at scale {scale}"
        );
    }
}

const CARD: &str = "data:image/svg+xml,%3Csvg%20xmlns='http://www.w3.org/2000/svg'%20width='64'%20height='40'%3E%3Crect%20width='64'%20height='40'%20fill='green'/%3E%3C/svg%3E";

#[test]
fn rounded_image_uses_the_content_edge_with_visible_overflow() {
    let html = format!(
        r#"<style>*{{margin:0;padding:0}}img{{display:block;overflow:visible}}
        #round{{border-radius:50%}}#padded{{border-radius:24px;border:4px solid blue;
        padding:4px 12px 8px 4px;background:red}}</style>
        <a href='/open'><img src="{CARD}" id=round></a>
        <img src="{CARD}" id=padded><img src="{CARD}">"#
    );
    for scale in [1., 1.25, 2.] {
        let f = render(&html, 0, scale);
        let at = |x, y| {
            let edge = |v| f.canvas.physical_edge(v) as usize;
            f.canvas.pixels[edge(y) * f.canvas.width as usize + edge(x)]
        };
        assert!(
            f.hits
                .iter()
                .any(|h| (h.x, h.y, h.w, h.h) == (0, 0, 64, 40))
        );
        for (x, y, color) in [
            (0, 0, 0xffffff),
            (63, 39, 0xffffff),
            (32, 20, 0x008000),
            (32, 41, 0x0000ff),
            (32, 46, 0xff0000),
            (8, 48, 0x0000ff),
            (10, 50, 0xff0000),
            (71, 48, 0xff0000),
            (8, 87, 0xff0000),
            (71, 87, 0xff0000),
            (32, 48, 0x008000),
            (8, 64, 0x008000),
            (71, 64, 0x008000),
            (0, 100, 0x008000),
            (63, 139, 0x008000),
        ] {
            assert_eq!(at(x, y), color, "pixel {x},{y} at scale {scale}");
        }
    }
}

#[test]
fn rounded_image_keeps_its_mask_through_scroll_scale_and_ancestor_clips() {
    let html = format!(
        r#"<style>*{{margin:0;padding:0}}.mask{{overflow:hidden;width:144px;
        height:68px;border-radius:0 0 32px 0}}img{{display:block;border-radius:12px 0 0 0;
        transform-origin:0 0;transform:translate(16px,8px) scale(2)}}</style>
        <div style='height:400px'></div><div class=mask><img src="{CARD}"></div>"#
    );
    let f = render(&html, 400, 1.);
    let at = |x: usize, y: usize| f.canvas.pixels[y * f.canvas.width as usize + x];
    for (x, y) in [(16, 8), (21, 13), (143, 67), (60, 68)] {
        assert_eq!(at(x, y), 0xffffff, "outside at {x},{y}");
    }
    for (x, y) in [(40, 8), (16, 32), (143, 8), (60, 67)] {
        assert_eq!(at(x, y), 0x008000, "inside at {x},{y}");
    }
}

#[test]
fn rounded_image_matches_a_fresh_mask_after_sticky_repositioning() {
    let html = format!(
        r#"<style>*{{margin:0;padding:0}}img{{display:block;border-radius:12px}}
        .bar{{position:sticky;top:0}}body{{height:1200px}}</style>
        <div class=bar><img src="{CARD}"></div>"#
    );
    let first = render(&html, 0, 1.);
    let moved = render(&html, 400, 1.);
    assert_eq!(moved.canvas.pixels[0], 0xffffff);
    assert_eq!(moved.canvas.pixels[32], 0x008000);
    assert!(first.canvas.pixels == moved.canvas.pixels);
}

#[test]
fn rounded_image_clips_the_missing_source_and_alt_text_after_translation() {
    for scale in [1., 1.25, 2.] {
        let f = render(
            "<style>*{margin:0;padding:0}img{display:block;width:64px;height:40px;\
             border-radius:16px;color:blue;font:16px/20px sans-serif;\
             transform:translate(12px,8px)}</style><img src='/missing' alt='WWW'>",
            0,
            scale,
        );
        let edge = |v| f.canvas.physical_edge(v) as usize;
        let at = |x, y| f.canvas.pixels[edge(y) * f.canvas.width as usize + edge(x)];
        for (x, y) in [(12, 8), (13, 10), (75, 8), (12, 47), (75, 47)] {
            assert_eq!(at(x, y), 0xffffff, "corner {x},{y} at scale {scale}");
        }
        assert_eq!(at(44, 36), 0xdddddd);
        assert!(f.canvas.pixels.contains(&0x0000ff), "alt text at {scale}");
    }
}
