//! Independent observations shared by Sparkle integration tests.
//! Each call builds fresh fonts and each suite supplies its own page and assertions.
use mg_sparkle::{
    document::Document,
    paint::Fonts,
    render::{Action, Controls, Frame, Hit, LayoutBox, Viewport, render_scaled},
};

pub fn fonts() -> Fonts {
    Fonts::from_bytes(
        std::fs::read(
            std::env::var("MGBROWSER_FONT")
                .unwrap_or_else(|_| "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf".into()),
        )
        .unwrap(),
    )
    .unwrap()
}

pub fn render_at(document: &Document, width: u32, height: u32, scroll: i32, scale: f32) -> Frame {
    render_scaled(
        document,
        &mut fonts(),
        Viewport {
            width,
            height,
            scroll,
        },
        &Controls::default(),
        scale,
    )
}

pub fn rect<'a>(document: &Document, frame: &'a Frame, selector: &str) -> &'a LayoutBox {
    let node = document.query_selector(0, selector).unwrap().unwrap();
    frame
        .boxes
        .iter()
        .rev()
        .find(|item| item.node == node)
        .unwrap_or_else(|| panic!("missing box for {selector}"))
}

pub fn geometry(rect: &LayoutBox) -> (i32, i32, u32, u32) {
    (rect.x, rect.y, rect.width, rect.height)
}

pub fn pixel(frame: &Frame, x: i32, y: i32) -> u32 {
    assert!(x >= 0 && y >= 0);
    let x = frame.canvas.physical_edge(i64::from(x)) as usize;
    let y = frame.canvas.physical_edge(i64::from(y)) as usize;
    assert!(x < frame.canvas.width as usize && y < frame.canvas.height as usize);
    frame.canvas.pixels[y * frame.canvas.width as usize + x]
}

pub fn contains(hit: &Hit, x: i32, y: i32) -> bool {
    x >= hit.x
        && y >= hit.y
        && i64::from(x) < i64::from(hit.x) + i64::from(hit.w)
        && i64::from(y) < i64::from(hit.y) + i64::from(hit.h)
}

pub fn hit(frame: &Frame, x: i32, y: i32) -> Option<&str> {
    frame.hits.iter().rev().find_map(|hit| {
        if x >= hit.x && y >= hit.y && x < hit.x + hit.w as i32 && y < hit.y + hit.h as i32 {
            if let Action::Link { href, .. } = &hit.action {
                return Some(href.as_str());
            }
        }
        None
    })
}

pub type Rect = (i32, i32, u32, u32);
pub type Probe = (i32, i32, u32, Option<&'static str>);

/// Check the geometry, physical pixels and topmost link identity in an inline fixture.
pub fn assert_inline_frame(
    document: &Document,
    frame: &Frame,
    label: &str,
    boxes: &[(&str, Rect)],
    probes: &[Probe],
) {
    for (selector, expected) in boxes {
        assert_eq!(
            geometry(rect(document, frame, selector)),
            *expected,
            "{label} {selector} at scale {}",
            frame.canvas.scale()
        );
    }
    for probe in probes {
        assert_probe(document, frame, *probe);
    }
}

fn assert_probe(document: &Document, frame: &Frame, probe: Probe) {
    let (x, y, color, path) = probe;
    assert_eq!(
        pixel(frame, x, y),
        color,
        "pixel ({x}, {y}) at scale {}",
        frame.canvas.scale()
    );
    let hit = frame.hits.iter().rev().find(|hit| contains(hit, x, y));
    if let Some(path) = path {
        let hit = hit.unwrap_or_else(|| panic!("no topmost link at ({x}, {y})"));
        let expected_node = document
            .query_selector(0, &format!("#{}", path.trim_start_matches('/')))
            .unwrap()
            .unwrap();
        assert!(
            matches!(&hit.action, Action::Link { node, href }
                if *node == expected_node && href == &format!("https://fixture.example{path}")),
            "wrong topmost hit at ({x}, {y}): {:?}",
            hit.action
        );
    } else {
        assert!(
            hit.is_none(),
            "unexpected topmost hit at ({x}, {y}): {hit:?}"
        );
    }
}
