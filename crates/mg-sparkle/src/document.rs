//! A small, bounded HTML tokenizer/tree builder and readable document projection.
//!
//! This is our initial HTML subset, not the HTML Living Standard tree builder.
//! It deliberately executes no script. DOM inspection supports a documented
//! selector subset; this is separate from a future CSS cascade.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

const MAX_SOURCE: usize = 8 * 1024 * 1024;
pub(crate) const MAX_NODES: usize = 50_000;
pub(crate) const MAX_DEPTH: usize = 256;
const MAX_ATTRIBUTE: usize = 16_384;
const MAX_INTERNAL_CANVAS_ATTRIBUTE: usize = 256 * 1024;
pub const MAX_DATA_IMAGE_ATTRIBUTE: usize = 256 * 1024;
/// Internal live bitmap projection attribute populated on `<canvas>` elements before
/// `ArenaSnapshot` projection and hidden from JS DOM attribute APIs and HTML serialization.
pub const INTERNAL_CANVAS_ATTR: &str = "__mg_canvas_src";

pub fn is_allowed_data_image_attr(tag: &str, key: &str, value: &str) -> bool {
    let attr_ok = match tag {
        "img" | "input" | "source" => key.eq_ignore_ascii_case("src"),
        "image" => key.eq_ignore_ascii_case("href") || key.eq_ignore_ascii_case("xlink:href"),
        _ => false,
    };
    attr_ok
        && value
            .trim_start()
            .get(..11)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("data:image/"))
}
const MAX_FORMS: usize = 256;
const MAX_OUTPUT: usize = 8 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Document {
    pub title: String,
    pub items: Vec<Item>,
    /// Indices into the actual parser arena, aligned one-to-one with `items`.
    /// Linked text maps to its anchor; merged ordinary text maps to the lowest
    /// common ancestor of its source nodes. Breaks map to their block element.
    pub item_nodes: Vec<usize>,
    /// The actual bounded parser arena. Node zero is the document root.
    pub nodes: Vec<Node>,
    pub forms: Vec<Form>,
    /// Stable arena identities aligned with `forms`, independent of projection order.
    pub form_nodes: Vec<usize>,
    pub base_url: String,
    /// A standard zero-delay HTML meta refresh. Navigation caps belong to the
    /// browser; scripts and non-HTTP refresh destinations are never executed.
    pub refresh: Option<String>,
    /// Ordered inline and fetched author styles. Fetching belongs to Chassis.
    pub stylesheets: Vec<StylesheetSource>,
    /// Successfully fetched image bytes, keyed by absolute request URL.
    pub resources: HashMap<String, ResourceData>,
    /// Bounded, human-readable resource failures, without discarding the page.
    pub resource_warnings: Vec<String>,
    html_doctype: bool,
    scripting_enabled: bool,
    interactive_style_budget: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StylesheetSource {
    pub css: String,
    pub base_url: String,
    pub media: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResourceData {
    pub bytes: Vec<u8>,
    pub content_type: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StylesheetRequest {
    Inline(StylesheetSource),
    Linked { url: String, media: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonKind {
    Button,
    Reset,
    Submit,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectOption {
    pub node: usize,
    pub label: String,
    pub value: String,
    pub disabled: bool,
    pub selected: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    Text {
        text: String,
        href: Option<String>,
        heading: bool,
    },
    Break,
    Input {
        form: Option<usize>,
        name: String,
        value: String,
        kind: String,
    },
    Submit {
        form: usize,
        name: String,
        value: String,
        label: String,
    },
    Toggle {
        form: Option<usize>,
        node: usize,
        name: String,
        value: String,
        checked: bool,
        radio: bool,
    },
    Button {
        form: Option<usize>,
        node: usize,
        kind: ButtonKind,
        label: String,
    },
    Select {
        form: Option<usize>,
        node: usize,
        name: String,
        options: Vec<SelectOption>,
        selected: Option<usize>,
    },
    Image {
        alt: String,
        src: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Form {
    pub action: String,
    pub method: String,
    /// Hidden/default successful controls. Editable values and the activated
    /// submit button are merged by the browser at submission time.
    pub fields: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Node {
    pub tag: String,
    pub attributes: Vec<(String, String)>,
    pub text: String,
    pub parent: usize,
    pub children: Vec<usize>,
}

impl Node {
    fn new(tag: impl Into<String>, parent: usize) -> Self {
        Self {
            tag: tag.into(),
            parent,
            text: String::new(),
            attributes: Vec::new(),
            children: Vec::new(),
        }
    }

    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }

    pub fn has(&self, name: &str) -> bool {
        self.attr(name).is_some()
    }
}

impl Document {
    /// Whether this arena uses scripting-on HTML semantics. Inactive noscript
    /// content must stay hidden in both projected and styled DOM rendering.
    pub fn scripting_enabled(&self) -> bool {
        self.scripting_enabled
    }

    pub fn has_html_doctype(&self) -> bool {
        self.html_doctype
    }

    pub(crate) fn uses_style(&self, sheets: &[StylesheetSource]) -> bool {
        self.html_doctype
            || !sheets.is_empty()
            || !self.resources.is_empty()
            || self
                .nodes
                .iter()
                .any(|node| node.has("style") || matches!(node.tag.as_str(), "svg" | "canvas"))
    }

    /// A node projection does not carry the original doctype or fetched resources.
    pub fn take_page_resources(&mut self, page: &mut Self) {
        self.html_doctype = page.html_doctype;
        self.stylesheets = std::mem::take(&mut page.stylesheets);
        self.resources = std::mem::take(&mut page.resources);
        self.resource_warnings = std::mem::take(&mut page.resource_warnings);
    }

    /// Rebuild visible items after a native edit in the original parsing mode.
    pub fn reproject(&mut self, page_url: &str) -> Result<(), String> {
        let mut next = project_checked(&mut self.nodes, page_url, self.scripting_enabled)?;
        next.take_page_resources(self);
        next.interactive_style_budget = self.interactive_style_budget;
        *self = next;
        Ok(())
    }

    pub fn set_interactive_style_budget(&mut self, enabled: bool) {
        self.interactive_style_budget = enabled;
    }

    pub fn interactive_style_budget(&self) -> bool {
        self.interactive_style_budget
    }

    /// Resolve this exact anchor's own present href against the reconstructed
    /// document base, independently of its text/paint projection. This is URL
    /// data only; callers still own connectedness and navigation policy.
    pub fn anchor_href(&self, node: usize) -> Option<String> {
        let node = self.nodes.get(node)?;
        if node.tag != "a" {
            return None;
        }
        resolve(&self.base_url, node.attr("href")?)
    }

    /// Resolve a `<label>` element's associated labelable control (`for` id in
    /// the connected document tree, or the first labelable descendant).
    pub fn label_target(&self, label_id: usize) -> Option<usize> {
        let label = self.nodes.get(label_id)?;
        if label.tag != "label" {
            return None;
        }
        if let Some(target_id) = label.attr("for") {
            if target_id.is_empty() {
                return None;
            }
            let mut stack = vec![0usize];
            while let Some(id) = stack.pop() {
                let node = &self.nodes[id];
                if node.tag == "template" {
                    continue;
                }
                if is_labelable_node(node) && node.attr("id") == Some(target_id) {
                    return Some(id);
                }
                stack.extend(node.children.iter().rev().copied());
            }
            return None;
        }
        let mut stack: Vec<usize> = label.children.iter().rev().copied().collect();
        while let Some(id) = stack.pop() {
            let node = &self.nodes[id];
            if node.tag == "template" {
                continue;
            }
            if is_labelable_node(node) {
                return Some(id);
            }
            stack.extend(node.children.iter().rev().copied());
        }
        None
    }

    /// Attached, active nodes in tree order. Template contents and scripting-on
    /// noscript contents never gain automatic subresource fetch capabilities.
    pub fn resource_nodes(&self) -> Vec<usize> {
        let mut result = Vec::new();
        let mut pending = vec![0];
        while let Some(id) = pending.pop() {
            let node = &self.nodes[id];
            if node.tag == "template" || self.scripting_enabled && node.tag == "noscript" {
                continue;
            }
            result.push(id);
            pending.extend(node.children.iter().rev().copied());
        }
        result
    }

    /// Discover a bounded number of stylesheet sources without any network work.
    /// One extra entry lets the loader report its sheet-count admission failure.
    pub fn stylesheet_requests(&self) -> Vec<StylesheetRequest> {
        self.stylesheet_requests_with_limit(17)
    }

    /// Discover up to `limit` stylesheet sources in document order.
    pub fn stylesheet_requests_with_limit(&self, limit: usize) -> Vec<StylesheetRequest> {
        self.resource_nodes()
            .into_iter()
            .filter_map(|id| {
                let node = &self.nodes[id];
                if node.has("disabled")
                    || node.attr("type").is_some_and(|kind| {
                        !kind.trim().is_empty() && !kind.trim().eq_ignore_ascii_case("text/css")
                    })
                {
                    return None;
                }
                let media = node.attr("media").unwrap_or("").to_owned();
                match node.tag.as_str() {
                    "style" => Some(StylesheetRequest::Inline(StylesheetSource {
                        css: node
                            .children
                            .iter()
                            .filter_map(|&child| {
                                (self.nodes[child].tag == "#text")
                                    .then_some(self.nodes[child].text.as_str())
                            })
                            .collect(),
                        base_url: self.base_url.clone(),
                        media,
                    })),
                    "link"
                        if node.attr("rel").is_some_and(|rel| {
                            rel.split_ascii_whitespace()
                                .any(|word| word.eq_ignore_ascii_case("stylesheet"))
                                && !rel
                                    .split_ascii_whitespace()
                                    .any(|word| word.eq_ignore_ascii_case("alternate"))
                        }) =>
                    {
                        Some(StylesheetRequest::Linked {
                            url: resolve(&self.base_url, node.attr("href")?)?,
                            media,
                        })
                    }
                    _ => None,
                }
            })
            .take(limit)
            .collect()
    }

    /// Select the preferred image URL reference for an `<img>` element, honoring
    /// enclosing `<picture><source srcset type media>` and `<img srcset>` while
    /// skipping unsupported image formats (such as AVIF) when a supported
    /// PNG/JPEG/GIF/SVG/WebP candidate or `<img src>` fallback is available.
    pub fn effective_image_reference(
        &self,
        img_id: usize,
        viewport_w: f32,
        dpr: f32,
    ) -> Option<String> {
        let img = self.nodes.get(img_id)?;
        if img.tag == "canvas" {
            return img
                .attr(INTERNAL_CANVAS_ATTR)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
        }
        if img.tag != "img" {
            return None;
        }
        let viewport_w = viewport_w.max(1.0);
        let dpr = dpr.clamp(0.5, 4.0);
        let raw_src = img.attr("src").map(str::trim).filter(|s| !s.is_empty());
        let src_is_supported = raw_src.is_some_and(|s| !is_likely_unsupported_image_url(s));

        let parent_id = img.parent;
        if parent_id != img_id
            && let Some(parent) = self.nodes.get(parent_id)
            && parent.tag == "picture"
        {
            for &sibling_id in &parent.children {
                if sibling_id == img_id {
                    break;
                }
                let Some(source) = self.nodes.get(sibling_id) else {
                    continue;
                };
                if source.tag != "source" {
                    continue;
                }
                if let Some(mime_attr) = source.attr("type")
                    && !is_supported_image_mime(mime_attr)
                {
                    continue;
                }
                if let Some(media) = source.attr("media")
                    && !picture_media_matches(media, viewport_w)
                {
                    continue;
                }
                let Some(srcset) = source.attr("srcset") else {
                    continue;
                };
                let sizes_w = source
                    .attr("sizes")
                    .or_else(|| img.attr("sizes"))
                    .map_or(viewport_w, |s| parse_sizes_width(s, viewport_w));
                if let Some(chosen) = select_srcset_candidate(srcset, sizes_w, dpr, true) {
                    return Some(chosen);
                }
            }
        }

        if let Some(srcset) = img.attr("srcset") {
            let sizes_w = img
                .attr("sizes")
                .map_or(viewport_w, |s| parse_sizes_width(s, viewport_w));
            if let Some(chosen) = select_srcset_candidate(srcset, sizes_w, dpr, src_is_supported) {
                return Some(chosen);
            }
        }

        raw_src.map(str::to_owned)
    }

    /// Return all candidate URL references declared for an `<img>` (across
    /// enclosing `<picture><source>` siblings, `<img srcset>`, and `<img src>`),
    /// bounded to 32 candidates.
    pub fn all_image_candidate_references(&self, img_id: usize) -> Vec<String> {
        let mut out = Vec::new();
        let Some(img) = self.nodes.get(img_id) else {
            return out;
        };
        if img.tag == "canvas" {
            if let Some(src) = img
                .attr(INTERNAL_CANVAS_ATTR)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                out.push(src.to_owned());
            }
            return out;
        }
        if img.tag != "img" {
            return out;
        }
        let parent_id = img.parent;
        if parent_id != img_id
            && let Some(parent) = self.nodes.get(parent_id)
            && parent.tag == "picture"
        {
            for &sibling_id in &parent.children {
                if sibling_id == img_id || out.len() >= 32 {
                    break;
                }
                let Some(source) = self.nodes.get(sibling_id) else {
                    continue;
                };
                if source.tag != "source" {
                    continue;
                }
                if let Some(mime_attr) = source.attr("type")
                    && !is_supported_image_mime(mime_attr)
                {
                    continue;
                }
                if let Some(srcset) = source.attr("srcset") {
                    for (url, _) in parse_srcset_candidates(srcset) {
                        if out.len() < 32 {
                            out.push(url);
                        }
                    }
                }
            }
        }
        if let Some(srcset) = img.attr("srcset") {
            for (url, _) in parse_srcset_candidates(srcset) {
                if out.len() < 32 {
                    out.push(url);
                }
            }
        }
        if out.len() < 32
            && let Some(src) = img.attr("src").map(str::trim).filter(|s| !s.is_empty())
        {
            out.push(src.to_owned());
        }
        out
    }

    /// Return the first matching descendant in tree order. The root itself is
    /// excluded, as with DOM Element.querySelector. Matching may use ancestors
    /// outside the root's subtree, as ordinary descendant selectors do.
    ///
    /// Supported: tag names, `*`, IDs, classes, attribute presence/equality,
    /// compound combinations, and the whitespace descendant combinator.
    /// Other combinators, selector lists, pseudos, escapes, namespaces, and
    /// attribute operators/flags return an explicit error.
    pub fn query_selector(&self, root: usize, selector: &str) -> Result<Option<usize>, String> {
        Ok(self.query(root, selector, true)?.into_iter().next())
    }

    /// Return every matching descendant in tree order, with no duplicates.
    pub fn query_selector_all(&self, root: usize, selector: &str) -> Result<Vec<usize>, String> {
        self.query(root, selector, false)
    }

    fn query(&self, root: usize, selector: &str, first: bool) -> Result<Vec<usize>, String> {
        let parts = SelectorParser::parse(selector)?;
        let node = self
            .nodes
            .get(root)
            .ok_or("DOM root index is out of range")?;
        let mut pending: Vec<_> = node.children.iter().rev().copied().collect();
        let mut visited = vec![false; self.nodes.len()];
        visited[root] = true;
        let mut result = Vec::new();
        let mut budget = 4_000_000;
        while let Some(id) = pending.pop() {
            let node = self
                .nodes
                .get(id)
                .ok_or("DOM child index is out of range")?;
            if visited[id] {
                return Err("DOM contains a cycle or repeated child".to_owned());
            }
            visited[id] = true;
            if self.matches_selector(id, &parts, &mut budget)? {
                result.push(id);
                if first {
                    return Ok(result);
                }
            }
            pending.extend(node.children.iter().rev().copied());
        }
        Ok(result)
    }

    fn matches_selector(
        &self,
        id: usize,
        parts: &[SelectorPart],
        budget: &mut usize,
    ) -> Result<bool, String> {
        let mut remaining = parts.iter().rev();
        let last = remaining.next().ok_or("Empty selector")?;
        spend_selector_step(budget)?;
        if !last.matches(&self.nodes[id]) {
            return Ok(false);
        }
        let mut id = id;
        for part in remaining {
            loop {
                spend_selector_step(budget)?;
                if id == 0 {
                    return Ok(false);
                }
                id = self.nodes[id].parent;
                let node = self
                    .nodes
                    .get(id)
                    .ok_or("DOM parent index is out of range")?;
                if part.matches(node) {
                    break;
                }
            }
        }
        Ok(true)
    }
}

fn spend_selector_step(budget: &mut usize) -> Result<(), String> {
    *budget = budget
        .checked_sub(1)
        .ok_or("Selector traversal budget exceeded")?;
    Ok(())
}

#[derive(Debug)]
struct SelectorPart {
    tag: Option<String>,
    conditions: Vec<SelectorCondition>,
}

#[derive(Debug)]
enum SelectorCondition {
    Id(String),
    Class(String),
    Attribute(String, Option<String>),
}

impl SelectorPart {
    fn matches(&self, node: &Node) -> bool {
        if node.tag.starts_with('#') || self.tag.as_ref().is_some_and(|tag| *tag != node.tag) {
            return false;
        }
        self.conditions.iter().all(|condition| match condition {
            SelectorCondition::Id(value) => node.attr("id") == Some(value.as_str()),
            SelectorCondition::Class(value) => node.attr("class").is_some_and(|classes| {
                classes.split_ascii_whitespace().any(|class| class == value)
            }),
            SelectorCondition::Attribute(name, None) => node.has(name),
            SelectorCondition::Attribute(name, Some(value)) => {
                node.attr(name) == Some(value.as_str())
            }
        })
    }
}

struct SelectorParser<'a> {
    source: &'a str,
    pos: usize,
}

impl<'a> SelectorParser<'a> {
    fn parse(source: &'a str) -> Result<Vec<SelectorPart>, String> {
        if source.len() > 4096 {
            return Err("Selector exceeds 4096 bytes".to_owned());
        }
        let mut parser = Self { source, pos: 0 };
        let mut result = Vec::new();
        parser.whitespace();
        while parser.peek().is_some() {
            if result.len() == 32 {
                return Err("Selector exceeds 32 descendant components".to_owned());
            }
            result.push(parser.compound()?);
            parser.whitespace();
        }
        if result.is_empty() {
            return Err("Selector must not be empty".to_owned());
        }
        Ok(result)
    }

    fn compound(&mut self) -> Result<SelectorPart, String> {
        let mut part = SelectorPart {
            tag: None,
            conditions: Vec::new(),
        };
        let mut consumed = false;
        if self.peek() == Some('*') {
            self.pos += 1;
            consumed = true;
        } else if self.peek().is_some_and(identifier_start) {
            part.tag = Some(self.identifier()?.to_ascii_lowercase());
            consumed = true;
        }
        while let Some(ch) = self.peek() {
            if ch.is_ascii_whitespace() {
                break;
            }
            match ch {
                '#' | '.' => {
                    self.pos += 1;
                    let value = self.identifier()?;
                    part.conditions.push(if ch == '#' {
                        SelectorCondition::Id(value)
                    } else {
                        SelectorCondition::Class(value)
                    });
                }
                '[' => {
                    self.pos += 1;
                    self.whitespace();
                    let name = self.identifier()?.to_ascii_lowercase();
                    self.whitespace();
                    let value = if self.peek() == Some('=') {
                        self.pos += 1;
                        self.whitespace();
                        let value = match self.peek() {
                            Some(quote @ ('\'' | '"')) => {
                                self.pos += 1;
                                let begin = self.pos;
                                while self.peek().is_some_and(|ch| {
                                    ch != quote && ch != '\\' && ch != '\n' && ch != '\r'
                                }) {
                                    self.pos += self.peek().unwrap().len_utf8();
                                }
                                if self.peek() != Some(quote) {
                                    return Err(self.error());
                                }
                                let value = self.source[begin..self.pos].to_owned();
                                self.pos += 1;
                                value
                            }
                            _ => self.identifier()?,
                        };
                        self.whitespace();
                        Some(value)
                    } else {
                        None
                    };
                    if self.peek() != Some(']') {
                        return Err(self.error());
                    }
                    self.pos += 1;
                    part.conditions
                        .push(SelectorCondition::Attribute(name, value));
                }
                _ => return Err(self.error()),
            }
            consumed = true;
        }
        if !consumed {
            return Err(self.error());
        }
        Ok(part)
    }

    fn identifier(&mut self) -> Result<String, String> {
        let begin = self.pos;
        if !self.peek().is_some_and(identifier_start) {
            return Err(self.error());
        }
        while let Some(ch) = self.peek() {
            if !identifier_start(ch) && !ch.is_ascii_digit() {
                break;
            }
            self.pos += ch.len_utf8();
        }
        let value = &self.source[begin..self.pos];
        if value == "-"
            || value.starts_with('-') && value.as_bytes().get(1).is_some_and(u8::is_ascii_digit)
        {
            return Err(self.error());
        }
        Ok(value.to_owned())
    }

    fn whitespace(&mut self) {
        while self.peek().is_some_and(|ch| ch.is_ascii_whitespace()) {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<char> {
        self.source[self.pos..].chars().next()
    }

    fn error(&self) -> String {
        format!(
            "Unsupported or invalid selector syntax at byte {}",
            self.pos
        )
    }
}

fn identifier_start(ch: char) -> bool {
    ch.is_ascii_alphabetic() || ch == '_' || ch == '-' || !ch.is_ascii()
}

/// Parse a bounded document. Oversized input, excessive nodes, or excessive
/// nesting produce a readable prefix; malformed input never requires recursion
/// deeper than MAX_DEPTH. Network byte limits remain a separate layer.
pub fn parse(html: &str, page_url: &str) -> Document {
    parse_with_scripting(html, page_url, false)
}

/// The scripting flag controls noscript projection and its meta-refresh effects.
/// This remains the documented partial HTML tree builder (plus bounded XML/XHTML
/// parsing for XML/XHTML documents), not full HTML5 parsing.
pub fn parse_with_scripting(html: &str, page_url: &str, scripting: bool) -> Document {
    let html = html.strip_prefix('\u{feff}').unwrap_or(html);
    let xml = is_xml_source(html, page_url);
    let nodes = if xml {
        build_xml_tree(html)
    } else {
        build_tree(html)
    };
    let mut doc = project_arena(nodes, page_url, scripting).0;
    doc.html_doctype = !xml && html_doctype(html);
    doc
}

fn html_doctype(input: &str) -> bool {
    let mut start = input[..input.floor_char_boundary(MAX_SOURCE)].trim_ascii_start();
    while let Some(comment) = start.strip_prefix("<!--") {
        let Some((_, rest)) = comment.split_once("-->") else {
            return false;
        };
        start = rest.trim_ascii_start();
    }
    let Some((decl, _)) = start.split_once('>') else {
        return false;
    };
    let mut parts = decl.split_ascii_whitespace();
    parts
        .next()
        .is_some_and(|s| s.eq_ignore_ascii_case("<!doctype"))
        && parts.next().is_some_and(|s| s.eq_ignore_ascii_case("html"))
        && match parts.next() {
            None => true,
            Some(keyword) => {
                keyword.eq_ignore_ascii_case("system")
                    && matches!(
                        parts.next(),
                        Some("\"about:legacy-compat\"" | "'about:legacy-compat'")
                    )
                    && parts.next().is_none()
            }
        }
}

/// Project a worker-owned full arena without reparsing HTML or renumbering nodes.
/// Detached trees remain in the arena but cannot supply visible content/forms.
pub fn project_nodes(mut nodes: Vec<Node>, page_url: &str) -> Result<Document, String> {
    project_checked(&mut nodes, page_url, true)
}

fn project_checked(
    nodes: &mut Vec<Node>,
    page_url: &str,
    scripting: bool,
) -> Result<Document, String> {
    if nodes.is_empty() || nodes.len() > MAX_NODES {
        return Err("Invalid script snapshot node count".into());
    }
    let root = &nodes[0];
    if root.tag != "#document"
        || root.parent != 0
        || !root.text.is_empty()
        || !root.attributes.is_empty()
    {
        return Err("Invalid script snapshot document root".into());
    }
    let mut incoming = vec![0u8; nodes.len()];
    let mut bytes = 0usize;
    for (id, node) in nodes.iter().enumerate() {
        if node.parent >= nodes.len()
            || node.children.len() > MAX_NODES
            || node.attributes.len() > 256
        {
            return Err("Invalid script snapshot links/attributes".into());
        }
        let is_fragment_root = matches!(
            node.tag.as_str(),
            "#document-fragment" | "#document-subroot"
        );
        if node.tag == "#document" && id != 0
            || is_fragment_root
                && (id == 0
                    || node.parent != id
                    || !node.text.is_empty()
                    || !node.attributes.is_empty())
            || node.tag == "#text" && (!node.children.is_empty() || !node.attributes.is_empty())
            || node.tag != "#text" && !node.text.is_empty()
            || node.tag.is_empty()
            || node.tag.len() > MAX_ATTRIBUTE
            || !matches!(
                node.tag.as_str(),
                "#text" | "#document" | "#document-fragment" | "#document-subroot"
            ) && !node
                .tag
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b':'))
        {
            return Err("Invalid script snapshot node kind".into());
        }
        bytes = bytes
            .saturating_add(node.tag.len())
            .saturating_add(node.text.len());
        for (index, (key, value)) in node.attributes.iter().enumerate() {
            let max_attr_len = if node.tag == "canvas" && key == INTERNAL_CANVAS_ATTR {
                MAX_INTERNAL_CANVAS_ATTRIBUTE
            } else if is_allowed_data_image_attr(&node.tag, key, value) {
                MAX_DATA_IMAGE_ATTRIBUTE
            } else {
                MAX_ATTRIBUTE
            };
            if key.is_empty()
                || key.len() > 256
                || value.len() > max_attr_len
                || key.bytes().any(|c| {
                    c.is_ascii_control()
                        || c.is_ascii_whitespace()
                        || matches!(c, b'=' | b'/' | b'<' | b'>' | b'\'' | b'"')
                })
                || node.attributes[..index].iter().any(|(old, _)| old == key)
            {
                return Err("Invalid script snapshot attribute".into());
            }
            bytes = bytes.saturating_add(key.len()).saturating_add(value.len());
        }
        if bytes > MAX_OUTPUT {
            return Err("Script snapshot text limit exceeded".into());
        }
        for &child in &node.children {
            if child == 0
                || child == id
                || child >= nodes.len()
                || nodes[child].parent != id
                || incoming[child] != 0
            {
                return Err("Invalid script snapshot child identity".into());
            }
            incoming[child] = 1;
        }
    }
    let mut pending = Vec::new();
    for (id, node) in nodes.iter().enumerate() {
        if node.parent == id {
            if incoming[id] != 0 {
                return Err("Invalid detached script snapshot root".into());
            }
            pending.push((id, 0usize));
        } else if incoming[id] != 1 {
            return Err("Missing script snapshot parent edge".into());
        }
    }
    let mut visited = 0usize;
    while let Some((id, depth)) = pending.pop() {
        if depth > MAX_DEPTH || visited >= MAX_NODES {
            return Err("Script snapshot depth limit exceeded".into());
        }
        visited += 1;
        pending.extend(nodes[id].children.iter().map(|&child| (child, depth + 1)));
    }
    if visited != nodes.len() {
        return Err("Cyclic script snapshot arena".into());
    }
    let (mut document, overflow) = project_arena(std::mem::take(nodes), page_url, scripting);
    if overflow {
        *nodes = document.nodes;
        Err("Script snapshot projection limit exceeded".into())
    } else {
        document.materialize_inline_canvas_resources();
        Ok(document)
    }
}

impl Document {
    /// Materialize bounded inline `<canvas>` PNG projections (`__mg_canvas_src`) and
    /// inline `data:image/` attributes into `self.resources` without any file or network
    /// I/O (`<= 2 MiB` total).
    pub fn materialize_inline_canvas_resources(&mut self) {
        const MAX_INLINE_CANVAS_RESOURCE_BYTES: usize = 2 * 1024 * 1024;
        let mut total_bytes: usize = 0;
        let mut seen_entries = 0usize;
        for node in &self.nodes {
            let candidate = match node.tag.as_str() {
                "canvas" => node.attr(INTERNAL_CANVAS_ATTR),
                "img" | "input" => node.attr("src").filter(|v| {
                    v.trim_start()
                        .get(..11)
                        .is_some_and(|p| p.eq_ignore_ascii_case("data:image/"))
                }),
                "image" => node
                    .attr("href")
                    .or_else(|| node.attr("xlink:href"))
                    .filter(|v| {
                        v.trim_start()
                            .get(..11)
                            .is_some_and(|p| p.eq_ignore_ascii_case("data:image/"))
                    }),
                _ => None,
            };
            let Some(data_url) = candidate.map(str::trim).filter(|s| !s.is_empty()) else {
                continue;
            };
            if seen_entries >= 64 {
                break;
            }
            if let Some(existing) = self.resources.get(data_url) {
                total_bytes = total_bytes.saturating_add(existing.bytes.len());
                seen_entries += 1;
                continue;
            }
            if let Ok((content_type, bytes)) = crate::images::decode_data_url(data_url)
                && total_bytes.saturating_add(bytes.len()) <= MAX_INLINE_CANVAS_RESOURCE_BYTES
            {
                total_bytes = total_bytes.saturating_add(bytes.len());
                seen_entries += 1;
                self.resources.insert(
                    data_url.to_owned(),
                    ResourceData {
                        bytes,
                        content_type,
                    },
                );
            }
        }
    }
}

/// Discover bounded `@font-face` `(font-family, src_url)` pairs for `.woff2`/`.woff`/`.ttf`/`.otf`
/// sources without network I/O.
pub fn font_face_rules(css: &str) -> Vec<(String, String)> {
    scan_font_face_rules(css, None, false)
}

/// Discover up to 16 `@font-face` `(font-family, src_url)` pairs whose `unicode-range`
/// (if specified) intersects the codepoints used in `document`. Scans all `@font-face`
/// blocks in `css` before applying the 16-rule cap so unused script subsets (e.g.
/// Cyrillic/Greek subsets preceding Latin in Google Fonts stylesheets) do not exhaust
/// the cap.
pub fn font_face_rules_for_document(css: &str, document: &Document) -> Vec<(String, String)> {
    let codepoints = collect_document_codepoints(document);
    scan_font_face_rules(css, Some(&codepoints), false)
}

/// The renderer currently stores one normal base per family and synthesizes
/// bold/italic. Choose the normal face nearest weight 400, never an italic face
/// merely because it occurs first. Unicode filtering and the 16-family cap apply.
pub fn font_face_base_rules_for_document(css: &str, document: &Document) -> Vec<(String, String)> {
    let codepoints = collect_document_codepoints(document);
    scan_font_face_rules(css, Some(&codepoints), true)
}

fn font_base_weight(value: &str) -> u16 {
    let parse = |v: &str| match v {
        "normal" => Some(400),
        "bold" => Some(700),
        _ => v.parse::<u16>().ok(),
    };
    let mut words = value.split_ascii_whitespace();
    let low = words.next().and_then(parse).unwrap_or(400).clamp(1, 1000);
    let high = words.next().and_then(parse).unwrap_or(low).clamp(low, 1000);
    400u16.clamp(low, high)
}

fn collect_document_codepoints(document: &Document) -> Vec<u32> {
    let mut cps = Vec::new();
    cps.extend(document.title.chars().map(u32::from));
    if !document.nodes.is_empty() {
        let mut stack = vec![0usize];
        let mut seen = vec![false; document.nodes.len()];
        while let Some(id) = stack.pop() {
            if id >= document.nodes.len() || seen[id] {
                continue;
            }
            seen[id] = true;
            let node = &document.nodes[id];
            if matches!(node.tag.as_str(), "script" | "style" | "template") {
                continue;
            }
            if node.tag == "#text" {
                cps.extend(node.text.chars().map(u32::from));
                continue;
            }
            if matches!(node.tag.as_str(), "input" | "textarea" | "img") {
                for attr_name in ["value", "placeholder", "alt"] {
                    if let Some(val) = node.attr(attr_name) {
                        cps.extend(val.chars().map(u32::from));
                    }
                }
            }
            for &child in node.children.iter().rev() {
                stack.push(child);
            }
        }
    }
    let has_non_ws = cps
        .iter()
        .any(|&cp| char::from_u32(cp).is_some_and(|ch| !ch.is_whitespace()));
    if !has_non_ws {
        cps.extend(0x20u32..=0x7Eu32);
    }
    cps.sort_unstable();
    cps.dedup();
    cps
}

fn parse_unicode_ranges(value: &str) -> Vec<(u32, u32)> {
    let mut ranges = Vec::new();
    for raw_token in value.split(',') {
        let token = raw_token.trim();
        let Some(rest) = token
            .strip_prefix("U+")
            .or_else(|| token.strip_prefix("u+"))
        else {
            continue;
        };
        if rest.is_empty() || rest.len() > 13 {
            continue;
        }
        if rest.contains('?') {
            let hex_part = rest.trim_end_matches('?');
            let q_count = rest.len() - hex_part.len();
            if rest.len() > 6 || q_count == 0 || !hex_part.bytes().all(|b| b.is_ascii_hexdigit()) {
                continue;
            }
            let prefix = if hex_part.is_empty() {
                0
            } else {
                let Ok(v) = u32::from_str_radix(hex_part, 16) else {
                    continue;
                };
                v
            };
            let shift = (q_count as u32) * 4;
            let start = prefix.checked_shl(shift).unwrap_or(u32::MAX);
            if start <= 0x10FFFF {
                let mask = (1u32.checked_shl(shift).unwrap_or(0)).wrapping_sub(1);
                let end = (start | mask).min(0x10FFFF);
                ranges.push((start, end));
            }
        } else if let Some((lo_s, hi_s)) = rest.split_once('-') {
            if lo_s.is_empty()
                || lo_s.len() > 6
                || hi_s.is_empty()
                || hi_s.len() > 6
                || !lo_s.bytes().all(|b| b.is_ascii_hexdigit())
                || !hi_s.bytes().all(|b| b.is_ascii_hexdigit())
            {
                continue;
            }
            if let (Ok(lo), Ok(hi)) = (u32::from_str_radix(lo_s, 16), u32::from_str_radix(hi_s, 16))
                && lo <= hi
                && lo <= 0x10FFFF
            {
                ranges.push((lo, hi.min(0x10FFFF)));
            }
        } else if rest.len() <= 6
            && rest.bytes().all(|b| b.is_ascii_hexdigit())
            && let Ok(val) = u32::from_str_radix(rest, 16)
            && val <= 0x10FFFF
        {
            ranges.push((val, val));
        }
    }
    ranges
}

fn scan_font_face_rules(
    css: &str,
    codepoints: Option<&[u32]>,
    bases: bool,
) -> Vec<(String, String)> {
    let mut rules: Vec<(String, String)> = Vec::new();
    let mut weights = Vec::new();
    let mut at = 0;
    while at < css.len() && (bases || rules.len() < 16) {
        let rest = &css[at..];
        if rest.starts_with("/*") {
            at = rest.find("*/").map_or(css.len(), |end| at + end + 2);
            continue;
        }
        let ch = rest.chars().next().unwrap();
        if matches!(ch, '\'' | '"') {
            at += 1;
            while at < css.len() {
                let c = css[at..].chars().next().unwrap();
                at += c.len_utf8();
                if c == ch {
                    break;
                }
                if c == '\\' && at < css.len() {
                    at += css[at..].chars().next().unwrap().len_utf8();
                }
            }
            continue;
        }
        if rest
            .get(..10)
            .is_some_and(|s| s.eq_ignore_ascii_case("@font-face"))
        {
            at += 10;
            while at < css.len() && css[at..].chars().next().unwrap().is_ascii_whitespace() {
                at += 1;
            }
            if css[at..].starts_with('{') {
                at += 1;
                let block_start = at;
                let mut depth = 1usize;
                while at < css.len() && depth > 0 {
                    let r = &css[at..];
                    if r.starts_with("/*") {
                        at = r.find("*/").map_or(css.len(), |end| at + end + 2);
                        continue;
                    }
                    let c = r.chars().next().unwrap();
                    at += c.len_utf8();
                    if matches!(c, '\'' | '"') {
                        while at < css.len() {
                            let qc = css[at..].chars().next().unwrap();
                            at += qc.len_utf8();
                            if qc == c {
                                break;
                            }
                            if qc == '\\' && at < css.len() {
                                at += css[at..].chars().next().unwrap().len_utf8();
                            }
                        }
                    } else if c == '{' {
                        depth += 1;
                    } else if c == '}' {
                        depth -= 1;
                    }
                }
                let block_end = at.saturating_sub(usize::from(depth == 0));
                let block = &css[block_start..block_end];
                let mut family = None;
                let mut src = None;
                let mut unicode_range: Option<String> = None;
                let mut normal = true;
                let mut weight = 400u16;
                for decl in block.split(';') {
                    let Some((prop, val)) = decl.split_once(':') else {
                        continue;
                    };
                    let prop = prop.trim();
                    let val = val.trim();
                    if prop.eq_ignore_ascii_case("font-family") {
                        let name = val.trim_matches(['\'', '"']).trim();
                        if !name.is_empty() && name.len() <= 256 {
                            family = Some(name.to_owned());
                        }
                    } else if prop.eq_ignore_ascii_case("src") {
                        let lower = val.to_ascii_lowercase();
                        let mut search_from = 0usize;
                        while let Some(rel) = lower[search_from..].find("url(") {
                            let u_pos = search_from + rel;
                            let after_url = &val[u_pos + 4..];
                            let Some(close) = after_url.find(')') else {
                                break;
                            };
                            search_from = u_pos + 4 + close + 1;
                            let raw = after_url[..close].trim().trim_matches(['\'', '"']).trim();
                            let path = raw.split(['?', '#']).next().unwrap_or("");
                            let path_lower = path.to_ascii_lowercase();
                            if (path_lower.ends_with(".woff2")
                                || path_lower.ends_with(".woff")
                                || path_lower.ends_with(".ttf")
                                || path_lower.ends_with(".otf"))
                                && !raw.is_empty()
                                && raw.len() <= 4096
                            {
                                src = Some(raw.to_owned());
                                break;
                            }
                        }
                    } else if prop.eq_ignore_ascii_case("unicode-range") && !val.is_empty() {
                        unicode_range = Some(val.to_owned());
                    } else if prop.eq_ignore_ascii_case("font-style") {
                        normal = val.eq_ignore_ascii_case("normal");
                    } else if prop.eq_ignore_ascii_case("font-weight") {
                        weight = font_base_weight(&val.to_ascii_lowercase());
                    }
                }
                let range_matches = match (codepoints, unicode_range.as_deref()) {
                    (Some(cps), Some(ur)) => {
                        let ranges = parse_unicode_ranges(ur);
                        ranges.is_empty()
                            || ranges.iter().any(|&(lo, hi)| {
                                let idx = cps.partition_point(|&cp| cp < lo);
                                cps.get(idx).is_some_and(|&cp| cp <= hi)
                            })
                    }
                    _ => true,
                };
                if range_matches
                    && (!bases || normal)
                    && let (Some(f), Some(s)) = (family, src)
                {
                    if bases
                        && let Some(i) = rules
                            .iter()
                            .position(|(name, _)| name.eq_ignore_ascii_case(&f))
                    {
                        if weight.abs_diff(400) < weights[i] {
                            rules[i] = (f, s);
                            weights[i] = weight.abs_diff(400);
                        }
                    } else if rules.len() < 16 {
                        rules.push((f, s));
                        weights.push(weight.abs_diff(400));
                    }
                }
                continue;
            }
        }
        at += ch.len_utf8();
    }
    rules
}

fn project_arena(nodes: Vec<Node>, page_url: &str, scripting: bool) -> (Document, bool) {
    let mut tree_order = Vec::new();
    let mut pending = vec![0usize];
    while let Some(id) = pending.pop() {
        tree_order.push(id);
        pending.extend(nodes[id].children.iter().rev().copied());
    }
    let base_url = tree_order
        .iter()
        .map(|&id| &nodes[id])
        .filter(|node| node.tag == "base")
        .find_map(|node| resolve(page_url, node.attr("href")?))
        .unwrap_or_else(|| page_url.to_owned());
    let title = tree_order
        .iter()
        .copied()
        .find(|&id| nodes[id].tag == "title")
        .map(|id| collapse(&descendant_text(&nodes, id)).trim().to_owned())
        .unwrap_or_default();
    let mut document = Document {
        title,
        items: Vec::new(),
        item_nodes: Vec::new(),
        nodes: Vec::new(),
        forms: Vec::new(),
        form_nodes: Vec::new(),
        base_url,
        stylesheets: Vec::new(),
        resources: HashMap::new(),
        resource_warnings: Vec::new(),
        html_doctype: false,
        scripting_enabled: scripting,
        interactive_style_budget: false,
        refresh: tree_order.iter().find_map(|&id| {
            let node = &nodes[id];
            if node.tag != "meta" || !node.attr("http-equiv")?.eq_ignore_ascii_case("refresh") {
                return None;
            }
            let mut ancestor = node.parent;
            while ancestor != 0 {
                if nodes[ancestor].tag == "template"
                    || (scripting && nodes[ancestor].tag == "noscript")
                {
                    return None;
                }
                ancestor = nodes[ancestor].parent;
            }
            meta_refresh(node.attr("content")?, page_url)
        }),
    };
    let mut form_nodes = HashMap::new();
    let mut form_ids = HashMap::new();
    for &id in &tree_order {
        let node = &nodes[id];
        if node.tag != "form" || document.forms.len() == MAX_FORMS {
            continue;
        }
        let form = document.forms.len();
        let action = node.attr("action").unwrap_or("");
        let action = if action.trim().is_empty() {
            page_url.to_owned()
        } else {
            resolve(&document.base_url, action).unwrap_or_else(|| action.to_owned())
        };
        document.forms.push(Form {
            action,
            method: if node
                .attr("method")
                .is_some_and(|s| s.eq_ignore_ascii_case("post"))
            {
                "post".to_owned()
            } else {
                "get".to_owned()
            },
            fields: Vec::new(),
        });
        document.form_nodes.push(id);
        form_nodes.insert(id, form);
        if let Some(name) = node.attr("id") {
            form_ids.entry(name).or_insert(form);
        }
    }
    let mut output = Projection {
        nodes: &nodes,
        document,
        form_nodes,
        form_ids,
        bytes: 0,
        scripting,
    };
    output.walk(0, None, false, false, false);
    while matches!(output.document.items.last(), Some(Item::Break)) {
        output.document.items.pop();
        output.document.item_nodes.pop();
    }
    let overflow = output.bytes > MAX_OUTPUT;
    let mut document = output.document;
    document.nodes = nodes;
    let mut css_bytes = 0;
    for request in document.stylesheet_requests().into_iter().take(16) {
        if let StylesheetRequest::Inline(sheet) = request {
            css_bytes += sheet.css.len();
            if sheet.css.len() <= 256 * 1024 && css_bytes <= 1024 * 1024 {
                document.stylesheets.push(sheet);
            }
        }
    }
    (document, overflow)
}

fn resolve(base: &str, reference: &str) -> Option<String> {
    let url = url::Url::parse(base)
        .and_then(|base| base.join(reference.trim()))
        .or_else(|_| url::Url::parse(reference.trim()))
        .ok()?;
    if matches!(url.scheme(), "javascript" | "vbscript") {
        None
    } else {
        Some(url.into())
    }
}

fn meta_refresh(content: &str, page_url: &str) -> Option<String> {
    let (delay, destination) = content.split_once(';')?;
    if delay.trim().parse::<f64>().ok()? != 0.0 {
        return None;
    }
    let (key, destination) = destination.trim().split_once('=')?;
    if !key.trim().eq_ignore_ascii_case("url") {
        return None;
    }
    let destination = destination.trim();
    let destination = if destination.starts_with('"') && destination.ends_with('"')
        || destination.starts_with('\'') && destination.ends_with('\'')
    {
        destination.get(1..destination.len().checked_sub(1)?)?
    } else {
        destination
    };
    let resolved = resolve(page_url, destination)?;
    matches!(url::Url::parse(&resolved).ok()?.scheme(), "http" | "https").then_some(resolved)
}

fn is_xml_source(source: &str, page_url: &str) -> bool {
    let path = url::Url::parse(page_url)
        .ok()
        .map(|url| url.path().to_ascii_lowercase())
        .unwrap_or_else(|| page_url.to_ascii_lowercase());
    if path.ends_with(".xht") || path.ends_with(".xhtml") || path.ends_with(".xml") {
        return true;
    }
    if path.ends_with(".html") || path.ends_with(".htm") {
        return false;
    }
    let trimmed = source.trim_start_matches('\u{feff}').trim_start();
    if trimmed.starts_with("<?xml") {
        return true;
    }
    if let Some(rest) = trimmed
        .strip_prefix("<!DOCTYPE")
        .or_else(|| trimmed.strip_prefix("<!doctype"))
        && let Some(end) = rest.find('>')
    {
        return rest[..end].to_ascii_lowercase().contains("xhtml");
    }
    false
}

pub(crate) fn has_internal_dtd_or_entity(source: &str) -> bool {
    let lower = source.to_ascii_lowercase();
    if lower.contains("<!entity") {
        return true;
    }
    if let Some(pos) = lower.find("<!doctype") {
        let rest = &source[pos + "<!doctype".len()..];
        let mut quote = 0u8;
        for byte in rest.bytes() {
            if quote != 0 {
                if byte == quote {
                    quote = 0;
                }
            } else if byte == b'\'' || byte == b'"' {
                quote = byte;
            } else if byte == b'[' {
                return true;
            } else if byte == b'>' {
                break;
            }
        }
    }
    false
}

pub(crate) fn parse_xml_nodes(source: &str) -> Result<Vec<Node>, &'static str> {
    if source.len() > MAX_SOURCE || has_internal_dtd_or_entity(source) {
        return Err("XML document rejected");
    }
    if roxmltree::Document::parse_with_options(
        source,
        roxmltree::ParsingOptions {
            allow_dtd: true,
            nodes_limit: MAX_NODES as u32,
        },
    )
    .is_err()
    {
        return Err("Invalid XML markup");
    }
    Ok(build_xml_tree(source))
}

fn build_xml_tree(source: &str) -> Vec<Node> {
    let mut nodes = vec![Node::new("#document", 0)];
    if source.len() > MAX_SOURCE || has_internal_dtd_or_entity(source) {
        return nodes;
    }
    let Ok(xml) = roxmltree::Document::parse_with_options(
        source,
        roxmltree::ParsingOptions {
            allow_dtd: true,
            nodes_limit: MAX_NODES as u32,
        },
    ) else {
        return nodes;
    };
    let mut stack: Vec<(roxmltree::Node<'_, '_>, usize, usize)> = xml
        .root()
        .children()
        .rev()
        .map(|child| (child, 0usize, 1usize))
        .collect();
    while let Some((xml_node, parent_id, depth)) = stack.pop() {
        if nodes.len() >= MAX_NODES {
            break;
        }
        if xml_node.is_element() {
            if depth >= MAX_DEPTH {
                break;
            }
            let tag = xml_node.tag_name().name().to_ascii_lowercase();
            if tag.is_empty()
                || tag.len() > MAX_ATTRIBUTE
                || !tag
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b':'))
            {
                continue;
            }
            let mut element = Node::new(tag, parent_id);
            for attr in xml_node.attributes() {
                add_attribute(
                    &mut element,
                    attr.name().to_ascii_lowercase(),
                    attr.value(),
                    str::to_owned,
                );
            }
            let id = nodes.len();
            nodes.push(element);
            nodes[parent_id].children.push(id);
            for child in xml_node.children().rev() {
                stack.push((child, id, depth + 1));
            }
        } else if xml_node.is_text()
            && let Some(text) = xml_node.text()
        {
            add_text(&mut nodes, parent_id, text.to_owned());
        }
    }
    nodes
}

/// Parse an HTML fragment into a raw node arena (`nodes[0]` is `#document` whose
/// `children` are the fragment's top-level nodes) without synthesizing an
/// implicit `<body>` wrapper around fragment elements.
pub fn parse_html_fragment(html: &str) -> Vec<Node> {
    build_tree_inner(html, false)
}

fn build_tree(source: &str) -> Vec<Node> {
    build_tree_inner(source, true)
}

fn build_tree_inner(source: &str, synthesize_body: bool) -> Vec<Node> {
    let source = &source[..source.floor_char_boundary(MAX_SOURCE)];
    let mut nodes = vec![Node::new("#document", 0)];
    let mut body: Option<usize> = None;
    let mut can_wrap = true;
    let mut stack = vec![0];
    let mut pos = 0;
    while pos < source.len() && nodes.len() < MAX_NODES {
        if !source[pos..].starts_with('<') {
            let end = source[pos..].find('<').map_or(source.len(), |n| pos + n);
            add_text(
                &mut nodes,
                *stack.last().unwrap(),
                decode_entities(&source[pos..end]),
            );
            pos = end;
            continue;
        }
        if source[pos..].starts_with("<!--") {
            pos = source[pos + 4..]
                .find("-->")
                .map_or(source.len(), |n| pos + 4 + n + 3);
            continue;
        }
        let Some(end) = tag_end(source, pos + 1) else {
            add_text(
                &mut nodes,
                *stack.last().unwrap(),
                decode_entities(&source[pos..]),
            );
            break;
        };
        let inside = &source[pos + 1..end];
        pos = end + 1;
        if inside.starts_with(['!', '?']) {
            continue;
        }
        let closing = inside.starts_with('/');
        let inside = if closing { &inside[1..] } else { inside };
        let name_end = inside
            .bytes()
            .position(|byte| !byte.is_ascii_alphanumeric() && byte != b'-' && byte != b':')
            .unwrap_or(inside.len());
        if name_end == 0 || !inside.as_bytes()[0].is_ascii_alphabetic() {
            add_text(&mut nodes, *stack.last().unwrap(), format!("<{}>", inside));
            continue;
        }
        let tag = inside[..name_end].to_ascii_lowercase();
        // A body end token does not pop open descendants.
        if synthesize_body
            && tag == "body"
            && (closing || stack.iter().any(|&id| nodes[id].tag == "template"))
        {
            continue;
        }
        if closing {
            if let Some(index) = stack.iter().rposition(|id| nodes[*id].tag == tag) {
                stack.truncate(index.max(1));
            }
            continue;
        }
        if synthesize_body && tag == "body" {
            if let Some(id) = body {
                // Further body tokens supply only attributes still missing.
                attributes(&mut nodes[id], &inside[name_end..]);
                continue;
            }
            if stack.last().is_some_and(|&id| nodes[id].tag == "head") {
                stack.pop();
            }
            body = Some(nodes.len());
        }
        // Table optional end tags are scoped to the nearest table. In
        // particular a nested table must not close its containing outer cell.
        if matches!(
            tag.as_str(),
            "tr" | "td" | "th" | "thead" | "tbody" | "tfoot"
        ) && let Some(table) = stack.iter().rposition(|&id| nodes[id].tag == "table")
        {
            let close = stack
                .iter()
                .enumerate()
                .skip(table + 1)
                .find_map(|(index, &id)| {
                    let open = nodes[id].tag.as_str();
                    match tag.as_str() {
                        "td" | "th" => matches!(open, "td" | "th"),
                        "tr" => open == "tr",
                        _ => matches!(open, "thead" | "tbody" | "tfoot" | "tr"),
                    }
                    .then_some(index)
                });
            if let Some(index) = close {
                stack.truncate(index);
            }
        }
        // A few common optional-end-tag rules keep ordinary malformed pages
        // readable. This does not implement foster parenting or adoption agency.
        if tag == "optgroup" && stack.last().is_some_and(|id| nodes[*id].tag == "option") {
            stack.pop();
        }
        if matches!(
            tag.as_str(),
            "li" | "dt" | "dd" | "p" | "a" | "button" | "option" | "optgroup"
        ) {
            let mut close = None;
            for (index, &id) in stack.iter().enumerate().rev() {
                let open = nodes[id].tag.as_str();
                let matches_open = match tag.as_str() {
                    "dt" | "dd" => matches!(open, "dt" | "dd"),
                    _ => open == tag,
                };
                if matches_open {
                    close = Some(index);
                    break;
                }
                let barrier = match tag.as_str() {
                    "li" => matches!(
                        open,
                        "ul" | "ol" | "menu" | "dir" | "table" | "td" | "th" | "template"
                    ),
                    "dt" | "dd" => {
                        matches!(open, "dl" | "table" | "td" | "th" | "template")
                    }
                    "option" | "optgroup" => matches!(
                        open,
                        "select" | "datalist" | "table" | "td" | "th" | "template"
                    ),
                    "p" => matches!(open, "button" | "table" | "td" | "th" | "template"),
                    _ => matches!(
                        open,
                        "table" | "td" | "th" | "template" | "svg" | "foreignobject"
                    ),
                };
                if barrier {
                    break;
                }
            }
            if let Some(index) = close {
                stack.truncate(index.max(1));
            }
        } else if is_block(&tag) && stack.last().is_some_and(|id| nodes[*id].tag == "p") {
            stack.pop();
        }
        if tag == "form" && stack.iter().any(|id| nodes[*id].tag == "form") {
            continue;
        }
        if stack.len() >= MAX_DEPTH {
            break;
        }
        let parent = *stack.last().unwrap();
        // SVG uses foreign-content self-closing syntax. Ordinary HTML keeps
        // ignoring '/>', including inside the SVG foreignObject integration
        // point. This narrow namespace boundary is not a full HTML5 tree builder.
        let svg_context = tag == "svg"
            || stack
                .iter()
                .rev()
                .find_map(|id| match nodes[*id].tag.as_str() {
                    "svg" => Some(true),
                    "foreignobject" => Some(false),
                    _ => None,
                })
                .unwrap_or(false);
        let svg_self_closing = svg_context && inside.trim_end().ends_with('/');
        let id = nodes.len();
        // At the depth limit leave the readable prefix in place. A last
        // text child can already occupy the deepest permitted level.
        can_wrap &= stack.len() + 1 < MAX_DEPTH;
        let mut element = Node::new(&tag, parent);
        attributes(&mut element, &inside[name_end..]);
        if can_wrap
            && body == Some(id)
            && matches!(nodes[parent].tag.as_str(), "#document" | "html")
        {
            element.children = body_contents(&mut nodes, parent, true);
        }
        nodes.push(element);
        nodes[parent].children.push(id);
        if matches!(tag.as_str(), "script" | "style" | "textarea" | "title") {
            let end = raw_end(source, pos, &tag).unwrap_or(source.len());
            let text = if tag == "textarea" || tag == "title" {
                decode_entities(&source[pos..end])
            } else {
                source[pos..end].to_owned()
            };
            add_text(&mut nodes, id, text);
            pos = if end < source.len() {
                tag_end(source, end + 2).map_or(source.len(), |n| n + 1)
            } else {
                source.len()
            };
        } else if !is_void(&tag) && !svg_self_closing {
            // HTML self-closing syntax does not close ordinary HTML elements.
            stack.push(id);
        }
    }
    if synthesize_body
        && nodes.len() < MAX_NODES
        && can_wrap
        && body.is_none()
        && !nodes.iter().any(|n| n.tag == "frameset")
        && !nodes[0].children.iter().any(|&id| nodes[id].tag == "svg")
    {
        let container = nodes[0]
            .children
            .iter()
            .copied()
            .find(|&id| nodes[id].tag == "html")
            .unwrap_or(0);
        let children = body_contents(&mut nodes, container, false);
        if !children.is_empty() {
            let id = nodes.len();
            nodes[container].children.push(id);
            nodes.push(Node {
                children,
                ..Node::new("body", container)
            });
        }
    }
    nodes
}

// A late body start tag and an omitted one share the content already parsed.
// Keep the original node IDs, metadata and leading head whitespace.
fn body_contents(nodes: &mut [Node], parent: usize, explicit: bool) -> Vec<usize> {
    let id = nodes.len();
    let mut content = Vec::new();
    let mut siblings = std::mem::take(&mut nodes[parent].children);
    siblings.retain(|&child| {
        let n = &mut nodes[child];
        if matches!(
            n.tag.as_str(),
            "head" | "title" | "meta" | "link" | "style" | "base"
        ) || (content.is_empty()
            && ((explicit && n.tag == "script")
                || (n.tag == "#text" && n.text.trim_ascii().is_empty())))
        {
            return true;
        }
        n.parent = id;
        content.push(child);
        false
    });
    nodes[parent].children = siblings;
    content
}

fn add_text(nodes: &mut Vec<Node>, parent: usize, text: String) {
    if text.is_empty() || nodes.len() >= MAX_NODES {
        return;
    }
    let id = nodes.len();
    nodes.push(Node {
        text,
        ..Node::new("#text", parent)
    });
    nodes[parent].children.push(id);
}

fn tag_end(source: &str, start: usize) -> Option<usize> {
    let mut quote = 0;
    for (offset, byte) in source.as_bytes()[start..].iter().copied().enumerate() {
        if quote != 0 {
            if byte == quote {
                quote = 0;
            }
        } else if byte == b'\'' || byte == b'"' {
            quote = byte;
        } else if byte == b'>' {
            return Some(start + offset);
        }
    }
    None
}

fn raw_end(source: &str, mut start: usize, name: &str) -> Option<usize> {
    while let Some(offset) = source[start..].find("</") {
        let pos = start + offset;
        let begin = pos + 2;
        let end = begin + name.len();
        if source
            .as_bytes()
            .get(begin..end)
            .is_some_and(|s| s.eq_ignore_ascii_case(name.as_bytes()))
            && source
                .as_bytes()
                .get(end)
                .is_some_and(|b| b.is_ascii_whitespace() || *b == b'>' || *b == b'/')
        {
            return Some(pos);
        }
        start = begin;
    }
    None
}

fn attributes(element: &mut Node, source: &str) {
    let bytes = source.as_bytes();
    let mut pos = 0;
    while pos < bytes.len() {
        while pos < bytes.len() && (bytes[pos].is_ascii_whitespace() || bytes[pos] == b'/') {
            pos += 1;
        }
        let start = pos;
        while pos < bytes.len()
            && !bytes[pos].is_ascii_whitespace()
            && !matches!(bytes[pos], b'=' | b'/')
        {
            pos += 1;
        }
        if start == pos {
            pos += 1;
            continue;
        }
        let key = source[start..pos].to_ascii_lowercase();
        while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
            pos += 1;
        }
        let mut value = "";
        if bytes.get(pos) == Some(&b'=') {
            pos += 1;
            while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
                pos += 1;
            }
            if let Some(quote @ (b'\'' | b'"')) = bytes.get(pos).copied() {
                pos += 1;
                let start = pos;
                while pos < bytes.len() && bytes[pos] != quote {
                    pos += 1;
                }
                value = &source[start..pos];
                pos = (pos + 1).min(bytes.len());
            } else {
                let start = pos;
                while pos < bytes.len() && !bytes[pos].is_ascii_whitespace() {
                    pos += 1;
                }
                value = &source[start..pos];
            }
        }
        add_attribute(element, key, value, decode_entities);
    }
}

fn add_attribute(element: &mut Node, key: String, value: &str, decode: fn(&str) -> String) {
    let limit = if is_allowed_data_image_attr(&element.tag, &key, value) {
        MAX_DATA_IMAGE_ATTRIBUTE
    } else {
        MAX_ATTRIBUTE
    };
    if element.attributes.len() < 256
        && !key.is_empty()
        && key.len() <= 256
        && !key.bytes().any(|c| {
            c.is_ascii_control()
                || c.is_ascii_whitespace()
                || matches!(c, b'=' | b'/' | b'<' | b'>' | b'\'' | b'"')
        })
        && value.len() <= limit
        && !element.has(&key)
    {
        let decoded = decode(value);
        if decoded.len() <= limit {
            element.attributes.push((key, decoded));
        }
    }
}

fn is_void(tag: &str) -> bool {
    matches!(
        tag,
        "area"
            | "base"
            | "br"
            | "col"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}

fn is_labelable_node(node: &Node) -> bool {
    match node.tag.as_str() {
        "input" => !node
            .attr("type")
            .is_some_and(|t| t.eq_ignore_ascii_case("hidden")),
        "textarea" | "select" | "button" => true,
        _ => false,
    }
}

fn is_block(tag: &str) -> bool {
    matches!(
        tag,
        "address"
            | "article"
            | "aside"
            | "blockquote"
            | "body"
            | "br"
            | "dd"
            | "details"
            | "dialog"
            | "div"
            | "dl"
            | "dt"
            | "fieldset"
            | "figcaption"
            | "figure"
            | "footer"
            | "form"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "header"
            | "hr"
            | "li"
            | "main"
            | "nav"
            | "ol"
            | "p"
            | "pre"
            | "section"
            | "summary"
            | "table"
            | "tr"
            | "ul"
    )
}

fn collapse(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut space = false;
    for ch in text.chars() {
        if matches!(ch, ' ' | '\t' | '\n' | '\r' | '\u{c}') {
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

fn descendant_text(nodes: &[Node], root: usize) -> String {
    let mut result = String::new();
    let mut stack = vec![root];
    while let Some(id) = stack.pop() {
        if nodes[id].tag == "#text" {
            result.push_str(&nodes[id].text);
        } else if !matches!(nodes[id].tag.as_str(), "script" | "style" | "template") {
            stack.extend(nodes[id].children.iter().rev().copied());
        }
    }
    result
}

struct Projection<'a> {
    nodes: &'a [Node],
    document: Document,
    form_nodes: HashMap<usize, usize>,
    form_ids: HashMap<&'a str, usize>,
    bytes: usize,
    scripting: bool,
}

impl Projection<'_> {
    fn charge(&mut self, size: usize) -> bool {
        self.bytes = self.bytes.saturating_add(size);
        self.bytes <= MAX_OUTPUT
    }

    fn text(&mut self, id: usize, text: &str, href: Option<&str>, heading: bool) {
        let mut text = collapse(text);
        if text.is_empty() || !self.charge(text.len() + href.map_or(0, str::len)) {
            return;
        }
        if let Some(Item::Text {
            text: previous,
            href: previous_href,
            heading: previous_heading,
        }) = self.document.items.last_mut()
        {
            if previous_href.as_deref() == href
                && *previous_heading == heading
                && (href.is_none() || self.document.item_nodes.last() == Some(&id))
            {
                if previous.ends_with(' ') && text.starts_with(' ') {
                    text.remove(0);
                }
                previous.push_str(&text);
                if let Some(previous_id) = self.document.item_nodes.last_mut() {
                    *previous_id = common_ancestor(self.nodes, *previous_id, id);
                }
                return;
            }
        }
        if self.document.items.is_empty() || matches!(self.document.items.last(), Some(Item::Break))
        {
            text = text.trim_start_matches(' ').to_owned();
        }
        if !text.is_empty() {
            self.document.items.push(Item::Text {
                text,
                href: href.map(str::to_owned),
                heading,
            });
            self.document.item_nodes.push(id);
        }
    }

    fn line_break(&mut self, id: usize) {
        if let Some(Item::Text { text, .. }) = self.document.items.last_mut() {
            text.truncate(text.trim_end_matches(' ').len());
        }
        if !self.document.items.is_empty()
            && !matches!(self.document.items.last(), Some(Item::Break))
        {
            self.document.items.push(Item::Break);
            self.document.item_nodes.push(id);
        }
    }

    fn owner(&self, mut id: usize) -> Option<usize> {
        if let Some(name) = self.nodes[id].attr("form") {
            return self.form_ids.get(name).copied();
        }
        while id != 0 && self.nodes[id].parent != id {
            if let Some(form) = self.form_nodes.get(&id) {
                return Some(*form);
            }
            id = self.nodes[id].parent;
        }
        None
    }

    fn field(&mut self, form: usize, name: &str, value: &str) {
        if !name.is_empty() && self.charge(name.len() + value.len() + 32) {
            self.document.forms[form]
                .fields
                .push((name.to_owned(), value.to_owned()));
        }
    }

    fn walk(&mut self, id: usize, href: Option<&str>, heading: bool, hidden: bool, disabled: bool) {
        if self.bytes > MAX_OUTPUT {
            return;
        }
        let node = &self.nodes[id];
        if self.scripting && node.tag == "noscript" {
            return;
        }
        if matches!(
            node.tag.as_str(),
            "script" | "style" | "template" | "head" | "title"
        ) {
            return;
        }
        let hidden = hidden
            || node.has("hidden")
            || (node.tag == "dialog" && !node.has("open"))
            || node
                .attr("aria-hidden")
                .is_some_and(|s| s.eq_ignore_ascii_case("true"))
            || node.attr("style").is_some_and(inline_hidden);
        let disabled = disabled || (node.tag == "fieldset" && node.has("disabled"));
        let heading =
            heading || matches!(node.tag.as_str(), "h1" | "h2" | "h3" | "h4" | "h5" | "h6");
        let link = if node.tag == "a" {
            node.attr("href")
                .and_then(|s| resolve(&self.document.base_url, s))
        } else {
            None
        };
        let href = if node.tag == "a" {
            link.as_deref()
        } else {
            href
        };
        if node.tag == "#text" {
            if !hidden {
                let mut source = id;
                if href.is_some() {
                    while source != 0
                        && self.nodes[source].parent != source
                        && self.nodes[source].tag != "a"
                    {
                        source = self.nodes[source].parent;
                    }
                }
                self.text(source, &node.text, href, heading);
            }
            return;
        }
        if !hidden && is_block(&node.tag) {
            self.line_break(id);
        }
        if matches!(
            node.tag.as_str(),
            "input" | "textarea" | "button" | "select"
        ) {
            if !disabled && !node.has("disabled") {
                self.control(id, self.owner(id), hidden);
            }
            return;
        }
        if node.tag == "summary" && !hidden && self.nodes[node.parent].tag == "details" {
            let marker = if self.nodes[node.parent].has("open") {
                "▾ "
            } else {
                "▸ "
            };
            self.text(id, marker, href, heading);
        }
        if node.tag == "details" && !node.has("open") {
            let summary = node
                .children
                .iter()
                .copied()
                .find(|&child| self.nodes[child].tag == "summary");
            if let Some(summary) = summary {
                self.walk(summary, href, heading, hidden, disabled);
            } else if !hidden {
                self.text(id, "▸ Details", href, heading);
            }
            if !hidden && is_block(&node.tag) {
                self.line_break(id);
            }
            return;
        }
        if node.tag == "img" && !hidden {
            let alt = node.attr("alt").unwrap_or("");
            let src = node
                .attr("src")
                .and_then(|s| resolve(&self.document.base_url, s))
                .unwrap_or_default();
            if self.charge(alt.len() + src.len() + 32) {
                self.document.items.push(Item::Image {
                    alt: alt.to_owned(),
                    src,
                });
                self.document.item_nodes.push(id);
            }
        }
        for child in &node.children {
            self.walk(*child, href, heading, hidden, disabled);
        }
        if !hidden && is_block(&node.tag) {
            self.line_break(id);
        }
    }

    fn control(&mut self, id: usize, form: Option<usize>, hidden: bool) {
        let node = &self.nodes[id];
        let name = node.attr("name").unwrap_or("");
        let value = node.attr("value").unwrap_or("");
        let kind = node
            .attr("type")
            .unwrap_or(if node.tag == "button" {
                "submit"
            } else {
                "text"
            })
            .to_ascii_lowercase();
        if node.tag == "select" {
            let mut options = Vec::new();
            let mut stack: Vec<(usize, bool)> =
                node.children.iter().rev().map(|&c| (c, false)).collect();
            while let Some((child, group_disabled)) = stack.pop() {
                let child_node = &self.nodes[child];
                if child_node.tag == "option" {
                    let text = collapse(&descendant_text(self.nodes, child))
                        .trim()
                        .to_owned();
                    let label = child_node
                        .attr("label")
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                        .unwrap_or_else(|| text.clone());
                    let opt_value = child_node
                        .attr("value")
                        .map(str::to_owned)
                        .unwrap_or_else(|| text);
                    options.push(SelectOption {
                        node: child,
                        label,
                        value: opt_value,
                        disabled: group_disabled || child_node.has("disabled"),
                        selected: child_node.has("selected"),
                    });
                } else {
                    let sub_disabled = group_disabled
                        || (child_node.tag == "optgroup" && child_node.has("disabled"));
                    stack.extend(child_node.children.iter().rev().map(|&c| (c, sub_disabled)));
                }
            }
            let explicit = options.iter().rposition(|o| o.selected);
            let selected_idx = explicit.or_else(|| {
                (!node.has("multiple"))
                    .then(|| options.iter().position(|o| !o.disabled))
                    .flatten()
            });
            if !node.has("multiple") {
                for (i, opt) in options.iter_mut().enumerate() {
                    opt.selected = Some(i) == selected_idx;
                }
            }
            if hidden {
                if let Some(form_idx) = form {
                    if node.has("multiple") {
                        for opt in &options {
                            if opt.selected && !opt.disabled {
                                self.field(form_idx, name, &opt.value);
                            }
                        }
                    } else if let Some(idx) = selected_idx
                        && !options[idx].disabled
                    {
                        let v = options[idx].value.clone();
                        self.field(form_idx, name, &v);
                    }
                }
                return;
            }
            let options_cost: usize = options
                .iter()
                .map(|o| o.label.len() + o.value.len() + 24)
                .sum();
            if self.charge(name.len() + options_cost + 32) {
                self.document.items.push(Item::Select {
                    form,
                    node: id,
                    name: name.to_owned(),
                    options,
                    selected: selected_idx,
                });
                self.document.item_nodes.push(id);
            }
            return;
        }
        if node.tag == "input" && matches!(kind.as_str(), "checkbox" | "radio") {
            let checked = node.has("checked");
            let val = node.attr("value").unwrap_or("on").to_owned();
            if hidden {
                if checked && let Some(form_idx) = form {
                    self.field(form_idx, name, &val);
                }
                return;
            }
            if self.charge(name.len() + val.len() + 32) {
                self.document.items.push(Item::Toggle {
                    form,
                    node: id,
                    name: name.to_owned(),
                    value: val,
                    checked,
                    radio: kind == "radio",
                });
                self.document.item_nodes.push(id);
            }
            return;
        }
        if node.tag == "input" && kind == "file" {
            return;
        }
        if node.tag == "button"
            || (node.tag == "input"
                && matches!(kind.as_str(), "button" | "reset" | "submit" | "image"))
        {
            if hidden {
                return;
            }
            let btn_kind = match kind.as_str() {
                "button" => ButtonKind::Button,
                "reset" => ButtonKind::Reset,
                _ => ButtonKind::Submit,
            };
            let label = if node.tag == "button" {
                collapse(&descendant_text(self.nodes, id)).trim().to_owned()
            } else if !value.is_empty() {
                value.to_owned()
            } else {
                match btn_kind {
                    ButtonKind::Reset => "Reset".to_owned(),
                    ButtonKind::Button => String::new(),
                    ButtonKind::Submit => node.attr("alt").unwrap_or("Submit").to_owned(),
                }
            };
            if btn_kind == ButtonKind::Submit
                && let Some(form_idx) = form
            {
                if self.charge(name.len() + value.len() + label.len() + 32) {
                    self.document.items.push(Item::Submit {
                        form: form_idx,
                        name: name.to_owned(),
                        value: value.to_owned(),
                        label,
                    });
                    self.document.item_nodes.push(id);
                }
            } else if self.charge(label.len() + 32) {
                self.document.items.push(Item::Button {
                    form,
                    node: id,
                    kind: btn_kind,
                    label,
                });
                self.document.item_nodes.push(id);
            }
            return;
        }
        let value = if node.tag == "textarea" {
            descendant_text(self.nodes, id)
        } else {
            value.to_owned()
        };
        if kind == "hidden" || hidden {
            if let Some(form_idx) = form {
                self.field(form_idx, name, &value);
            }
            return;
        }
        if self.charge(name.len() + value.len() + kind.len() + 32) {
            self.document.items.push(Item::Input {
                form,
                name: name.to_owned(),
                value,
                kind: if node.tag == "textarea" {
                    "text".to_owned()
                } else {
                    kind
                },
            });
            self.document.item_nodes.push(id);
        }
    }
}

fn common_ancestor(nodes: &[Node], first: usize, second: usize) -> usize {
    let mut ancestors = Vec::new();
    let mut id = first;
    loop {
        ancestors.push(id);
        if id == 0 || nodes[id].parent == id {
            break;
        }
        id = nodes[id].parent;
    }
    let mut id = second;
    while !ancestors.contains(&id) {
        if id == 0 || nodes[id].parent == id {
            return 0;
        }
        id = nodes[id].parent;
    }
    id
}

fn inline_hidden(style: &str) -> bool {
    style.split(';').any(|declaration| {
        let Some((property, value)) = declaration.split_once(':') else {
            return false;
        };
        let value = value.split('!').next().unwrap_or("").trim();
        (property.trim().eq_ignore_ascii_case("display") && value.eq_ignore_ascii_case("none"))
            || (property.trim().eq_ignore_ascii_case("visibility")
                && value.eq_ignore_ascii_case("hidden"))
    })
}

fn decode_entities(source: &str) -> String {
    let mut output = String::with_capacity(source.len());
    let mut rest = source;
    while let Some(amp) = rest.find('&') {
        output.push_str(&rest[..amp]);
        rest = &rest[amp + 1..];
        let end = rest.bytes().take(32).position(|b| b == b';');
        let Some(end) = end else {
            output.push('&');
            continue;
        };
        let name = &rest[..end];
        let decoded = if let Some(hex) = name.strip_prefix("#x").or_else(|| name.strip_prefix("#X"))
        {
            u32::from_str_radix(hex, 16).ok().map(entity_char)
        } else if let Some(decimal) = name.strip_prefix('#') {
            decimal.parse().ok().map(entity_char)
        } else {
            match name {
                "amp" | "AMP" => Some('&'),
                "lt" | "LT" => Some('<'),
                "gt" | "GT" => Some('>'),
                "quot" | "QUOT" => Some('"'),
                "apos" => Some('\''),
                "nbsp" => Some('\u{a0}'),
                "deg" => Some('°'),
                "copy" => Some('©'),
                "reg" => Some('®'),
                "trade" => Some('™'),
                "mdash" => Some('\u{2014}'),
                "ndash" => Some('–'),
                "hellip" => Some('…'),
                "lsquo" => Some('‘'),
                "rsquo" => Some('’'),
                "ldquo" => Some('“'),
                "rdquo" => Some('”'),
                "bull" => Some('•'),
                "middot" => Some('·'),
                "laquo" => Some('«'),
                "raquo" => Some('»'),
                "times" => Some('×'),
                "divide" => Some('÷'),
                "euro" => Some('€'),
                "pound" => Some('£'),
                "yen" => Some('¥'),
                "cent" => Some('¢'),
                "lrm" => Some('\u{200e}'),
                "rlm" => Some('\u{200f}'),
                _ => None,
            }
        };
        if let Some(decoded) = decoded {
            output.push(decoded);
            rest = &rest[end + 1..];
        } else {
            output.push('&');
        }
    }
    output.push_str(rest);
    output
}

fn entity_char(value: u32) -> char {
    let value = match value {
        0 => 0xfffd,
        0x80 => 0x20ac,
        0x82 => 0x201a,
        0x83 => 0x0192,
        0x84 => 0x201e,
        0x85 => 0x2026,
        0x86 => 0x2020,
        0x87 => 0x2021,
        0x88 => 0x02c6,
        0x89 => 0x2030,
        0x8a => 0x0160,
        0x8b => 0x2039,
        0x8c => 0x0152,
        0x8e => 0x017d,
        0x91 => 0x2018,
        0x92 => 0x2019,
        0x93 => 0x201c,
        0x94 => 0x201d,
        0x95 => 0x2022,
        0x96 => 0x2013,
        0x97 => 0x2014,
        0x98 => 0x02dc,
        0x99 => 0x2122,
        0x9a => 0x0161,
        0x9b => 0x203a,
        0x9c => 0x0153,
        0x9e => 0x017e,
        0x9f => 0x0178,
        other => other,
    };
    char::from_u32(value).unwrap_or('\u{fffd}')
}

#[derive(Clone, Copy, Debug)]
enum SrcsetDescriptor {
    Density(f32),
    Width(u32),
}

fn is_supported_image_mime(mime: &str) -> bool {
    let essence = mime
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    matches!(
        essence.as_str(),
        "" | "image/png"
            | "image/jpeg"
            | "image/jpg"
            | "image/gif"
            | "image/svg+xml"
            | "image/webp"
    )
}

fn is_likely_unsupported_image_url(url: &str) -> bool {
    let trimmed = url.trim();
    if trimmed.len() >= 5 && trimmed.as_bytes()[..5].eq_ignore_ascii_case(b"data:") {
        let rest = &trimmed[5..];
        let meta = rest.split(',').next().unwrap_or("");
        let mime = meta.split(';').next().unwrap_or("");
        return !is_supported_image_mime(mime);
    }
    let no_frag = trimmed.split('#').next().unwrap_or(trimmed);
    let (path, query) = no_frag
        .split_once('?')
        .map_or((no_frag, ""), |(p, q)| (p, q));
    let lower_path = path.to_ascii_lowercase();
    if lower_path.ends_with(".avif")
        || lower_path.ends_with(".jxl")
        || lower_path.ends_with(".heic")
        || lower_path.ends_with(".heif")
        || lower_path.ends_with(".bmp")
        || lower_path.ends_with(".ico")
        || lower_path.ends_with(".tif")
        || lower_path.ends_with(".tiff")
    {
        return true;
    }
    let lower_q = query.to_ascii_lowercase();
    lower_q
        .split('&')
        .any(|kv| matches!(kv, "format=avif" | "fm=avif" | "f=avif"))
}

fn picture_media_matches(media: &str, viewport_w: f32) -> bool {
    let trimmed = media.trim();
    if trimmed.is_empty() {
        return true;
    }
    trimmed
        .split(',')
        .take(16)
        .any(|item| picture_single_media_matches(item.trim(), viewport_w))
}

fn picture_single_media_matches(query: &str, viewport_w: f32) -> bool {
    if query.is_empty() {
        return true;
    }
    let lower = query.to_ascii_lowercase();
    let (negated, mut rest) = if let Some(after) = lower
        .strip_prefix("not")
        .filter(|s| s.starts_with(char::is_whitespace) || s.starts_with('('))
    {
        (true, after.trim_start())
    } else if let Some(after) = lower
        .strip_prefix("only")
        .filter(|s| s.starts_with(char::is_whitespace))
    {
        (false, after.trim_start())
    } else {
        (false, lower.as_str())
    };
    let mut matched = true;
    if !rest.starts_with('(') {
        let token_end = rest
            .find(|c: char| c.is_ascii_whitespace() || c == '(')
            .unwrap_or(rest.len());
        let media_type = &rest[..token_end];
        match media_type {
            "all" | "screen" => {}
            _ => matched = false,
        }
        rest = rest[token_end..].trim_start();
        if let Some(after_and) = rest
            .strip_prefix("and")
            .filter(|s| s.starts_with(char::is_whitespace) || s.starts_with('('))
        {
            rest = after_and.trim_start();
        }
    }
    while !rest.is_empty() && matched {
        let Some(open) = rest.find('(') else {
            break;
        };
        let Some(close_rel) = rest[open + 1..].find(')') else {
            matched = false;
            break;
        };
        let cond = rest[open + 1..open + 1 + close_rel].trim();
        if let Some((prop, val)) = cond.split_once(':') {
            let prop = prop.trim();
            let px = parse_media_px(val.trim(), viewport_w);
            match (prop, px) {
                ("min-width", Some(min_w)) => matched &= viewport_w >= min_w,
                ("max-width", Some(max_w)) => matched &= viewport_w <= max_w,
                ("width", Some(exact_w)) => matched &= (viewport_w - exact_w).abs() < 0.5,
                ("prefers-color-scheme", _) => {
                    if val.trim() == "dark" {
                        matched = false;
                    }
                }
                _ => {}
            }
        }
        rest = rest[open + 1 + close_rel + 1..].trim_start();
        if let Some(after_and) = rest
            .strip_prefix("and")
            .filter(|s| s.starts_with(char::is_whitespace) || s.starts_with('('))
        {
            rest = after_and.trim_start();
        }
    }
    if negated { !matched } else { matched }
}

fn parse_media_px(value: &str, viewport_w: f32) -> Option<f32> {
    let v = value.trim().to_ascii_lowercase();
    if let Some(num) = v.strip_suffix("px") {
        num.trim().parse::<f32>().ok()
    } else if let Some(num) = v.strip_suffix("rem").or_else(|| v.strip_suffix("em")) {
        num.trim().parse::<f32>().ok().map(|n| n * 16.0)
    } else if let Some(num) = v.strip_suffix("vw") {
        num.trim()
            .parse::<f32>()
            .ok()
            .map(|n| n * 0.01 * viewport_w)
    } else {
        v.parse::<f32>().ok()
    }
}

fn parse_sizes_width(sizes: &str, viewport_w: f32) -> f32 {
    for entry in sizes.split(',').take(16) {
        let entry = entry.trim();
        if entry.is_empty() {
            continue;
        }
        if let Some(close) = entry.rfind(')') {
            let cond = entry[..=close].trim();
            let size_token = entry[close + 1..].trim();
            if picture_single_media_matches(cond, viewport_w)
                && let Some(px) = parse_media_px(size_token, viewport_w)
                && px > 0.0
            {
                return px;
            }
        } else if let Some(px) = parse_media_px(entry, viewport_w)
            && px > 0.0
        {
            return px;
        }
    }
    viewport_w
}

fn parse_srcset_candidates(srcset: &str) -> Vec<(String, SrcsetDescriptor)> {
    let mut out = Vec::new();
    let bytes = srcset.as_bytes();
    let len = bytes.len().min(32 * 1024);
    let mut i = 0usize;
    while i < len && out.len() < 32 {
        while i < len && (bytes[i].is_ascii_whitespace() || bytes[i] == b',') {
            i += 1;
        }
        if i >= len {
            break;
        }
        let url_start = i;
        while i < len && !bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let mut raw_url = &srcset[url_start..i];
        let mut desc_str = "";
        if raw_url.ends_with(',') {
            raw_url = raw_url.trim_end_matches(',');
        } else {
            while i < len && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            let desc_start = i;
            let mut paren = 0usize;
            while i < len {
                match bytes[i] {
                    b'(' => paren += 1,
                    b')' => paren = paren.saturating_sub(1),
                    b',' if paren == 0 => break,
                    _ => {}
                }
                i += 1;
            }
            desc_str = srcset[desc_start..i].trim();
            if i < len && bytes[i] == b',' {
                i += 1;
            }
        }
        if raw_url.is_empty() {
            continue;
        }
        let descriptor = parse_srcset_descriptor(desc_str);
        if let Some(d) = descriptor {
            out.push((raw_url.to_owned(), d));
        }
    }
    out
}

fn parse_srcset_descriptor(desc: &str) -> Option<SrcsetDescriptor> {
    let d = desc.trim();
    if d.is_empty() {
        return Some(SrcsetDescriptor::Density(1.0));
    }
    // Ignore multiple unknown tokens? HTML5 rejects invalid descriptors; handle single w or x token.
    if d.split_ascii_whitespace().count() > 1 {
        return None;
    }
    let lower = d.to_ascii_lowercase();
    if let Some(w_str) = lower.strip_suffix('w') {
        let w = w_str.parse::<u32>().ok().filter(|&w| w > 0)?;
        Some(SrcsetDescriptor::Width(w))
    } else if let Some(x_str) = lower.strip_suffix('x') {
        let x = x_str
            .parse::<f32>()
            .ok()
            .filter(|&x| x.is_finite() && x > 0.0)?;
        Some(SrcsetDescriptor::Density(x))
    } else {
        None
    }
}

fn select_srcset_candidate(
    srcset: &str,
    sizes_w: f32,
    dpr: f32,
    has_fallback: bool,
) -> Option<String> {
    let candidates = parse_srcset_candidates(srcset);
    if candidates.is_empty() {
        return None;
    }
    let supported: Vec<&(String, SrcsetDescriptor)> = candidates
        .iter()
        .filter(|(u, _)| !is_likely_unsupported_image_url(u))
        .collect();
    let pool: Vec<&(String, SrcsetDescriptor)> = if !supported.is_empty() {
        supported
    } else if has_fallback {
        return None;
    } else {
        candidates.iter().collect()
    };

    // Prefer candidates within Mg's bounded 1M-pixel small-image decoder cap (~1280w max)
    // when at least one such candidate exists.
    let within_cap: Vec<&(String, SrcsetDescriptor)> = pool
        .iter()
        .copied()
        .filter(|(_, d)| match d {
            SrcsetDescriptor::Width(w) => *w <= 1280,
            SrcsetDescriptor::Density(x) => *x <= 2.0,
        })
        .collect();
    let active = if within_cap.is_empty() {
        &pool
    } else {
        &within_cap
    };
    let effective_target_w = sizes_w.clamp(1.0, 1024.0);
    let density_of = |d: SrcsetDescriptor| match d {
        SrcsetDescriptor::Density(x) => x,
        SrcsetDescriptor::Width(w) => (w as f32) / effective_target_w,
    };

    let mut best_ge: Option<(&str, f32)> = None;
    let mut best_lt: Option<(&str, f32)> = None;
    for &&(ref url, desc) in active {
        let eff = density_of(desc);
        if eff >= dpr {
            if best_ge.is_none_or(|(_, prev)| eff < prev) {
                best_ge = Some((url.as_str(), eff));
            }
        } else if best_lt.is_none_or(|(_, prev)| eff > prev) {
            best_lt = Some((url.as_str(), eff));
        }
    }
    best_ge.or(best_lt).map(|(url, _)| url.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retained_dom_and_item_sources_describe_actual_nodes() {
        let doc = parse(
            r#"<html><head><script>if (a < b) text = '&amp;';</script></head><body><form id=search><input name=q><button>Search</button></form><p id=prose>Hello <strong>world</strong></p><a id=first href=/next>Read <b>this</b></a><a id=second href=/next>Other</a><div hidden id=secret>Hidden content</div><img src=/photo.png alt=Photo></body></html>"#,
            "https://example.org/",
        );
        assert_eq!(doc.nodes[0].tag, "#document");
        assert_eq!(doc.nodes[doc.nodes[0].children[0]].tag, "html");
        let script = doc.query_selector(0, "script").unwrap().unwrap();
        assert_eq!(
            doc.nodes[doc.nodes[script].children[0]].text,
            "if (a < b) text = '&amp;';"
        );
        let secret = doc.query_selector(0, "#secret").unwrap().unwrap();
        assert_eq!(
            doc.nodes[doc.nodes[secret].children[0]].text,
            "Hidden content"
        );
        assert_eq!(doc.items.len(), doc.item_nodes.len());
        for id in &doc.item_nodes {
            assert!(*id < doc.nodes.len());
        }
        let input = doc.query_selector(0, "input[name=q]").unwrap().unwrap();
        let button = doc.query_selector(0, "button").unwrap().unwrap();
        let first = doc.query_selector(0, "#first").unwrap().unwrap();
        let second = doc.query_selector(0, "#second").unwrap().unwrap();
        let prose = doc.query_selector(0, "#prose").unwrap().unwrap();
        assert!(
            doc.items
                .iter()
                .zip(&doc.item_nodes)
                .any(|(item, id)| matches!(item, Item::Input { .. }) && *id == input)
        );
        assert!(
            doc.items
                .iter()
                .zip(&doc.item_nodes)
                .any(|(item, id)| matches!(item, Item::Submit { .. }) && *id == button)
        );
        assert!(doc.items.iter().zip(&doc.item_nodes).any(
            |(item, id)| matches!(item, Item::Text { text, .. } if text == "Read this")
                && *id == first
        ));
        assert!(doc.items.iter().zip(&doc.item_nodes).any(
            |(item, id)| matches!(item, Item::Text { text, .. } if text == "Other")
                && *id == second
        ));
        assert!(doc.items.iter().zip(&doc.item_nodes).any(
            |(item, id)| matches!(item, Item::Text { text, .. } if text == "Hello world")
                && *id == prose
        ));
        assert!(!doc.item_nodes.contains(&secret));
    }

    #[test]
    fn selector_subset_returns_tree_order_with_scoped_descendants() {
        let doc = parse(
            r#"<main id=outer><section id=scope class="panel primary"><form id=search><input class="field focus" name=q data-label="Search terms"><input class=field name=other disabled></form><a class="fieldish" href=/next>Next</a></section><input class=field name=outside></main>"#,
            "https://example.org/",
        );
        let scope = doc.query_selector(0, "#scope").unwrap().unwrap();
        let first = doc
            .query_selector(scope, "INPUT.field[name=q][data-label='Search terms']")
            .unwrap()
            .unwrap();
        let second = doc.query_selector(scope, "[disabled]").unwrap().unwrap();
        assert_eq!(
            doc.query_selector_all(scope, ".field").unwrap(),
            [first, second]
        );
        assert_eq!(
            doc.query_selector_all(scope, "section.panel form#search input.field")
                .unwrap(),
            [first, second]
        );
        assert_eq!(
            doc.query_selector(scope, "main input[name=q]").unwrap(),
            Some(first)
        );
        assert_eq!(doc.query_selector(scope, "#scope").unwrap(), None);
        assert_eq!(doc.query_selector(scope, ".FIELD").unwrap(), None);
        assert!(
            doc.query_selector_all(scope, "*")
                .unwrap()
                .iter()
                .all(|id| !doc.nodes[*id].tag.starts_with('#'))
        );
        assert_eq!(doc.query_selector_all(0, "[name]").unwrap().len(), 3);
        assert!(doc.query_selector(doc.nodes.len(), "input").is_err());
    }

    #[test]
    fn unsupported_selectors_return_errors_instead_of_empty_success() {
        let doc = parse("<div><input name=q></div>", "https://example.org/");
        for selector in [
            "",
            " ",
            "div > input",
            "div+input",
            "div~input",
            "div,input",
            ":scope",
            "input:first-child",
            "[name^=q]",
            "[name=q i]",
            "[name",
            "[name='q]",
            "#",
            ".",
            r"#escaped\:id",
            "svg|a",
            "[name='a\\b']",
        ] {
            assert!(
                doc.query_selector(0, selector).is_err(),
                "selector unexpectedly supported: {selector:?}"
            );
            assert!(
                doc.query_selector_all(0, selector).is_err(),
                "selector unexpectedly supported: {selector:?}"
            );
        }
    }

    #[test]
    fn search_form_controls_and_relative_result_link() {
        let doc = parse(
            r#"<!doctype html><title>Research &amp; testing</title><form action="/search"><input type=hidden name=source value=hp><textarea name=q>rust &amp; browsers</textarea><button name=go value=1><b>Search</b></button><input disabled name=omit value=no></form><a href="/url?q=https%3A%2F%2Fexample.org%2F&amp;sa=U"><h3>First <span>result</span></h3></a>"#,
            "https://search.example.org/",
        );
        assert_eq!(doc.title, "Research & testing");
        assert_eq!(
            doc.forms,
            vec![Form {
                action: "https://search.example.org/search".to_owned(),
                method: "get".to_owned(),
                fields: vec![("source".to_owned(), "hp".to_owned())]
            }]
        );
        assert!(doc.items.contains(&Item::Input {
            form: Some(0),
            name: "q".to_owned(),
            value: "rust & browsers".to_owned(),
            kind: "text".to_owned()
        }));
        assert!(doc.items.contains(&Item::Submit {
            form: 0,
            name: "go".to_owned(),
            value: "1".to_owned(),
            label: "Search".to_owned()
        }));
        assert!(doc.items.iter().any(|item| matches!(item, Item::Text { text, href: Some(href), heading: true } if text == "First result" && href == "https://search.example.org/url?q=https%3A%2F%2Fexample.org%2F&sa=U")));
    }

    #[test]
    fn raw_text_and_hidden_content_do_not_become_links() {
        let doc = parse(
            r#"<head><title>Good</title><script>"<a href='/fake'>fake</a>"</script></head><p>Hello <b>world</b>!</p><div style="DISPLAY: none !important"><a href=/hidden>hidden</a></div><div aria-hidden=true>other hidden</div><template>template hidden</template><noscript><p>Please enable JavaScript. <a href=/help>Help</a></p></noscript>"#,
            "https://example.org/",
        );
        assert_eq!(
            doc.items
                .iter()
                .filter_map(|item| match item {
                    Item::Text {
                        href: Some(href), ..
                    } => Some(href.as_str()),
                    _ => None,
                })
                .collect::<Vec<_>>(),
            ["https://example.org/help"]
        );
        assert!(doc.items.contains(&Item::Text {
            text: "Hello world!".to_owned(),
            href: None,
            heading: false
        }));
    }

    #[test]
    fn common_entities_and_invalid_numeric_references() {
        assert_eq!(
            decode_entities("83&deg; / 53&deg; &unknown;"),
            "83° / 53° &unknown;"
        );
        assert_eq!(
            decode_entities("a &amp; &lt; &#x1F980; &#169; &#0; &#xD800; &#128; &unknown;"),
            "a & < 🦀 © � � € &unknown;"
        );
        assert_eq!(
            decode_entities("literal & and &amp; &#xnot;"),
            "literal & and & &#xnot;"
        );
    }

    #[test]
    fn svg_shape_self_closing_preserves_siblings_without_changing_html_slashes() {
        let doc = parse(
            "<svg viewBox='0 0 24 24'><path d='M0 0L4 4'/><circle cx=8 cy=8 r=2 /></svg><div id=html/><span>inside</span></div><p>after</p>",
            "https://example.test/",
        );
        let svg = doc.query_selector(0, "svg").unwrap().unwrap();
        let tags: Vec<_> = doc.nodes[svg]
            .children
            .iter()
            .map(|&id| doc.nodes[id].tag.as_str())
            .collect();
        assert_eq!(tags, ["path", "circle"]);
        assert!(
            doc.nodes[svg]
                .children
                .iter()
                .all(|&id| doc.nodes[id].children.is_empty())
        );
        let span = doc.query_selector(0, "span").unwrap().unwrap();
        assert_eq!(doc.nodes[doc.nodes[span].parent].tag, "div");
        let nested = parse(
            "<svg><foreignObject><div/><span>HTML</span></div></foreignObject><path/></svg>",
            "https://example.test/",
        );
        let span = nested.query_selector(0, "span").unwrap().unwrap();
        assert_eq!(nested.nodes[nested.nodes[span].parent].tag, "div");
        let path = nested.query_selector(0, "path").unwrap().unwrap();
        assert_eq!(nested.nodes[nested.nodes[path].parent].tag, "svg");
    }

    #[test]
    fn base_url_external_control_and_successful_defaults() {
        let doc = parse(
            r#"<base href="https://cdn.example.org/docs/"><form id=f><input type=hidden name=a value=1><input type=checkbox name=c checked><input type=checkbox name=skip><select name=s><option>first<option selected value=two>Second</select></form><input form=f name=q value='&quot;rust&quot;'><a href=../read>Read</a>"#,
            "https://example.org/original",
        );
        assert_eq!(doc.base_url, "https://cdn.example.org/docs/");
        assert_eq!(doc.forms[0].action, "https://example.org/original");
        assert_eq!(doc.forms[0].fields, [("a".into(), "1".into())]);
        assert!(doc.items.iter().any(|item| matches!(
            item,
            Item::Toggle {
                form: Some(0),
                name,
                value,
                checked: true,
                radio: false,
                ..
            } if name == "c" && value == "on"
        )));
        assert!(doc.items.iter().any(|item| matches!(
            item,
            Item::Toggle {
                form: Some(0),
                name,
                checked: false,
                radio: false,
                ..
            } if name == "skip"
        )));
        assert!(doc.items.iter().any(|item| matches!(
            item,
            Item::Select {
                form: Some(0),
                name,
                selected: Some(1),
                options,
                ..
            } if name == "s" && options.len() == 2 && options[1].value == "two"
        )));
        assert!(doc.items.contains(&Item::Input {
            form: Some(0),
            name: "q".into(),
            value: "\"rust\"".into(),
            kind: "text".into()
        }));
    }

    #[test]
    fn malformed_and_deep_input_stays_bounded() {
        let html = format!("<p>before{}tail", "<div>".repeat(10_000));
        let doc = parse(&html, "https://example.org/");
        assert!(doc.items.len() < MAX_DEPTH * 2);
        assert!(
            doc.items
                .iter()
                .any(|item| matches!(item, Item::Text { text, .. } if text == "before"))
        );
        for source in [
            "<",
            "<a href='broken",
            "<p>one<p>two",
            "<input == value>",
            "💛 < x > 💜",
            "<script>unterminated",
        ] {
            let _ = parse(source, "https://example.org/");
        }
    }

    #[test]
    fn table_optional_end_tags_are_scoped_to_the_nearest_table() {
        let doc = parse(
            "<table id=outer><tr id=first><td id=a>A<td id=b><table id=inner><tr><td>X<td>Y</table><tr id=gap style='height:10px'/><tr id=last><td>Z</table>",
            "https://example.org/",
        );
        let id = |selector| doc.query_selector(0, selector).unwrap().unwrap();
        assert_eq!(doc.nodes[id("#first")].parent, id("#outer"));
        assert_eq!(doc.nodes[id("#gap")].parent, id("#outer"));
        assert_eq!(doc.nodes[id("#last")].parent, id("#outer"));
        assert_eq!(doc.nodes[id("#a")].parent, id("#first"));
        assert_eq!(doc.nodes[id("#b")].parent, id("#first"));
        assert_eq!(doc.nodes[id("#inner")].parent, id("#b"));
        assert!(doc.nodes[id("#gap")].children.is_empty());
        let inner_row = doc.nodes[id("#inner")].children[0];
        assert_eq!(doc.nodes[inner_row].children.len(), 2);
    }

    #[test]
    fn stylesheet_discovery_preserves_order_media_and_active_content() {
        let source = "<base href='/assets/'><style media=screen>a{color:red}</style><link rel='stylesheet alternate' href=ignored.css><link rel='STYLESHEET' media=print href=print.css><template><link rel=stylesheet href=hidden.css></template><noscript><style>b{color:blue}</style></noscript><link disabled rel=stylesheet href=disabled.css>";
        let doc = parse(source, "https://example.org/");
        let sheets = doc.stylesheet_requests();
        assert_eq!(sheets.len(), 3);
        assert!(
            matches!(&sheets[0], StylesheetRequest::Inline(sheet) if sheet.css == "a{color:red}" && sheet.media == "screen")
        );
        assert!(
            matches!(&sheets[1], StylesheetRequest::Linked {url,media} if url == "https://example.org/assets/print.css" && media == "print")
        );
        assert!(
            matches!(&sheets[2], StylesheetRequest::Inline(sheet) if sheet.css == "b{color:blue}")
        );
        let scripting = parse_with_scripting(source, "https://example.org/", true);
        assert!(!doc.scripting_enabled());
        assert!(scripting.scripting_enabled());
        assert!(
            project_nodes(doc.nodes.clone(), "https://example.org/")
                .unwrap()
                .scripting_enabled()
        );
        assert_eq!(scripting.stylesheet_requests().len(), 2);
        assert_eq!(doc.stylesheets.len(), 2);
    }

    #[test]
    fn standard_noscript_zero_delay_refresh_is_resolved() {
        let doc = parse(
            r#"<noscript><meta content="0;URL='/retry?a=1&amp;b=2'" http-equiv=REFRESH><p>Enable JavaScript</p></noscript>"#,
            "https://example.org/search?q=rust",
        );
        assert_eq!(
            doc.refresh.as_deref(),
            Some("https://example.org/retry?a=1&b=2")
        );
        assert_eq!(meta_refresh("5;url=/later", "https://example.org/"), None);
        assert_eq!(
            meta_refresh("0;url=javascript:alert(1)", "https://example.org/"),
            None
        );
        assert_eq!(
            meta_refresh("0;url=data:text/html,hello", "https://example.org/"),
            None
        );
    }

    #[test]
    fn xhtml_strict_cdata_stylesheet_and_dtd_rejection() {
        let xhtml = r#"<!DOCTYPE html PUBLIC "-//W3C//DTD XHTML 1.0 Strict//EN" "http://www.w3.org/TR/xhtml1/DTD/xhtml1-strict.dtd">
<html xmlns="http://www.w3.org/1999/xhtml">
 <head>
  <title>CSS Reftest Reference</title>
  <link rel="author" title="Gérard Talbot" href="http://www.gtalbot.org/BrowserBugsSection/css21testsuite/" />
  <style type="text/css"><![CDATA[
  div
  {
  background-color: green;
  height: 100px;
  width: 100px;
  }
  ]]></style>
 </head>
 <body>
  <p>Test passes if there is a filled green square and <strong>no red</strong>.</p>
  <div></div>
 </body>
</html>"#;
        let doc = parse(
            xhtml,
            "http://127.0.0.1/css/reference/ref-filled-green-100px-square.xht",
        );
        assert_eq!(doc.title, "CSS Reftest Reference");
        assert_eq!(doc.stylesheets.len(), 1);
        assert!(doc.stylesheets[0].css.contains("background-color: green;"));
        assert!(!doc.stylesheets[0].css.contains("CDATA"));
        assert!(doc.items.iter().any(|item| matches!(
            item,
            Item::Text { text, .. } if text == "Test passes if there is a filled green square and no red."
        )));
        let div = doc.query_selector(0, "body div").unwrap().unwrap();
        assert_eq!(doc.nodes[div].tag, "div");

        let with_internal_dtd = r#"<!DOCTYPE html [<!ENTITY xxe "secret">]><html xmlns="http://www.w3.org/1999/xhtml"><body><p>&xxe;</p></body></html>"#;
        let rejected = parse(with_internal_dtd, "https://example.org/test.xht");
        assert_eq!(rejected.nodes.len(), 1);
        assert!(rejected.items.is_empty());

        let malformed = r#"<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml"><body><p>unclosed</body></html>"#;
        let rejected_malformed = parse(malformed, "https://example.org/test.xhtml");
        assert_eq!(rejected_malformed.nodes.len(), 1);
        assert!(rejected_malformed.items.is_empty());

        let implicit_body = parse(
            "<!DOCTYPE html><link rel='match' href='ref.xht'><style>.box{width:100px}</style><p>Hello</p><div class='box'></div>",
            "https://example.org/test.html",
        );
        assert!(implicit_body.query_selector(0, "body p").unwrap().is_some());
        assert!(
            implicit_body
                .query_selector(0, "body div.box")
                .unwrap()
                .is_some()
        );
    }

    #[test]
    fn font_face_rules_accept_woff2_woff_and_multi_url_fallbacks() {
        let css = r#"
            @font-face {
                font-family: 'M Plus 1M';
                src: url(mplus-1m-regular.woff2) format('woff2');
            }
            @font-face {
                font-family: "mplus-1m";
                src: local("M+ 1m"), url("legacy.eot?#iefix") format("embedded-opentype"),
                     url("./mplus-1m-regular.woff2?v=1#font") format("woff2"),
                     url("./mplus-1m-regular.woff") format("woff");
            }
            @font-face {
                font-family: FallbackWoff;
                src: url('/fonts/mono.woff') format('woff');
            }
        "#;
        assert_eq!(
            font_face_rules(css),
            vec![
                ("M Plus 1M".to_owned(), "mplus-1m-regular.woff2".to_owned()),
                (
                    "mplus-1m".to_owned(),
                    "./mplus-1m-regular.woff2?v=1#font".to_owned()
                ),
                ("FallbackWoff".to_owned(), "/fonts/mono.woff".to_owned()),
            ]
        );
    }

    #[test]
    fn font_face_rules_for_document_filters_unicode_range_subsets_before_cap() {
        let mut css = String::new();
        for i in 0..10 {
            css.push_str(&format!(
                "@font-face {{ font-family: 'NewsSans'; src: url('/f/cyr-{i}.woff2') format('woff2'); unicode-range: U+0400-045F, U+04??; }}\n"
            ));
        }
        for i in 0..5 {
            css.push_str(&format!(
                "@font-face {{ font-family: 'NewsSans'; src: url('/f/grk-{i}.woff2') format('woff2'); unicode-range: u+0370-03FF, U+1F00; }}\n"
            ));
        }
        css.push_str(
            "@font-face { font-family: 'NewsSans'; src: url('/f/latin-reg.woff2') format('woff2'); unicode-range: U+0000-00FF; }\n\
             @font-face { font-family: 'NewsSans'; src: url('/f/latin-bold.woff2') format('woff2'); unicode-range: U+00??; }\n\
             @font-face { font-family: 'NewsDisplay'; src: url('/f/display-latin.woff2') format('woff2'); unicode-range: U+0041-005A, U+0061-007A; }\n",
        );
        // Legacy unfiltered API still caps at first 16 rules.
        assert_eq!(font_face_rules(&css).len(), 16);

        let doc = parse(
            "<!doctype html><html><head><title>Google News</title></head><body><h1>Top headlines</h1></body></html>",
            "https://news.example.org/",
        );
        assert_eq!(
            font_face_rules_for_document(&css, &doc),
            vec![
                ("NewsSans".to_owned(), "/f/latin-reg.woff2".to_owned()),
                ("NewsSans".to_owned(), "/f/latin-bold.woff2".to_owned()),
                (
                    "NewsDisplay".to_owned(),
                    "/f/display-latin.woff2".to_owned()
                ),
            ]
        );

        // Blank skeleton document seeds ASCII 0x20..=0x7E so Latin fallback subsets still load.
        let skeleton = parse(
            "<!doctype html><html><body></body></html>",
            "https://news.example.org/",
        );
        assert_eq!(font_face_rules_for_document(&css, &skeleton).len(), 3);
    }

    #[test]
    fn responsive_webp_selection_respects_media_density_and_url_hints() {
        let doc = parse(
            r#"<picture>
                 <source type="image/avif" srcset="/skip.avif">
                 <source type="IMAGE/WebP; quality=80" media="(min-width: 600px)" srcset="/card 1x, /card-large 2x">
                 <source srcset="/small.webp 1x">
                 <img id="pic" src="/fallback.jpg">
               </picture>
               <img id="density" src="/fallback.jpg" srcset="/low.WeBp 1x, /high.webp 2x">"#,
            "https://example.org/",
        );
        let pic = doc.query_selector(0, "#pic").unwrap().unwrap();
        assert_eq!(
            doc.effective_image_reference(pic, 800., 2.).as_deref(),
            Some("/card-large")
        );
        assert_eq!(
            doc.effective_image_reference(pic, 480., 1.).as_deref(),
            Some("/small.webp")
        );
        let density = doc.query_selector(0, "#density").unwrap().unwrap();
        for (scale, expected) in [(1., "/low.WeBp"), (2., "/high.webp")] {
            assert_eq!(
                doc.effective_image_reference(density, 800., scale)
                    .as_deref(),
                Some(expected)
            );
        }
        for param in ["format", "fm", "f"] {
            let url = format!("/thumb?{param}=webp#card");
            assert_eq!(select_srcset_candidate(&url, 800., 1., true), Some(url));
        }
    }

    #[test]
    fn responsive_picture_and_srcset_skip_unsupported_formats_and_preserve_comma_urls() {
        let doc = parse(
            r#"<picture>
                <source type="image/avif" srcset="/hero.avif 1x, /hero@2x.avif 2x">
                <source type="image/jxl" srcset="/hero.jxl 800w">
                <source media="(max-width: 600px)" srcset="/mobile.png 480w">
                <source media="(min-width: 601px)" srcset="/cdn/w_400,c_fill/card.jpg 400w, /cdn/w_960,c_fill/card.jpg 960w, /cdn/w_2400,c_fill/card.jpg 2400w">
                <img id="pic" src="/fallback.png" alt="Hero">
            </picture>
            <img id="only-avif-srcset" src="/safe.png" srcset="/a.avif 1x, /b.avif 2x">
            <img id="density" src="/low.png" srcset="/std.png 1x, /hi.png 2x">"#,
            "https://example.org/",
        );
        let pic = doc.query_selector(0, "#pic").unwrap().unwrap();
        assert_eq!(
            doc.effective_image_reference(pic, 1280.0, 1.0).as_deref(),
            Some("/cdn/w_960,c_fill/card.jpg")
        );
        assert_eq!(
            doc.effective_image_reference(pic, 480.0, 1.0).as_deref(),
            Some("/mobile.png")
        );
        let fallback_img = doc.query_selector(0, "#only-avif-srcset").unwrap().unwrap();
        assert_eq!(
            doc.effective_image_reference(fallback_img, 1280.0, 1.0)
                .as_deref(),
            Some("/safe.png")
        );
        let density = doc.query_selector(0, "#density").unwrap().unwrap();
        assert_eq!(
            doc.effective_image_reference(density, 1280.0, 1.0)
                .as_deref(),
            Some("/std.png")
        );
        assert_eq!(
            doc.effective_image_reference(density, 1280.0, 2.0)
                .as_deref(),
            Some("/hi.png")
        );
    }
}
