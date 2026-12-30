//! Bounded download metadata, Content-Disposition parsing, and filename sanitization.
//!
//! Chassis holds only bounded in-memory `PendingDownload` payloads and metadata;
//! the platform host writes files safely into the user's Downloads directory.

pub const MAX_DOWNLOAD_HISTORY: usize = 64;
pub const MAX_DOWNLOAD_BYTES: usize = 8 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DownloadState {
    InProgress,
    Completed,
    Failed,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DownloadEntry {
    pub id: u64,
    pub url: String,
    pub filename: String,
    pub saved_path: Option<String>,
    pub mime: String,
    pub bytes: usize,
    pub state: DownloadState,
    pub error: Option<String>,
}

#[derive(Clone, Debug)]
pub struct PendingDownload {
    pub id: u64,
    pub url: String,
    pub suggested_filename: String,
    pub mime: String,
    pub body: Vec<u8>,
}

/// Return the attachment flag and suggested filename before basename sanitization.
pub fn parse_content_disposition(header: &str) -> (bool, Option<String>) {
    // A semicolon inside a quoted value belongs to that value, even
    // when it appears in a parameter we do not otherwise recognize.
    let mut quoted = false;
    let mut escaped = false;
    let mut parts = header.split(|ch| {
        if escaped {
            escaped = false;
        } else if quoted && ch == '\\' {
            escaped = true;
        } else if ch == '"' {
            quoted = !quoted;
        } else if ch == ';' && !quoted {
            return true;
        }
        false
    });
    let attachment = parts
        .next()
        .is_some_and(|s| s.trim().eq_ignore_ascii_case("attachment"));
    let mut plain = None;
    let mut extended = None;
    for part in parts {
        let Some((key, value)) = part.split_once('=') else {
            continue;
        };
        let value = value.trim();
        if key.trim().eq_ignore_ascii_case("filename*") {
            if let Some(name) = extended_name(value).filter(|s| !s.trim().is_empty()) {
                extended = Some(name);
            }
        } else if key.trim().eq_ignore_ascii_case("filename")
            && let Some(name) = plain_name(value).filter(|s| !s.trim().is_empty())
        {
            plain = Some(name);
        }
    }
    (attachment, extended.or(plain))
}

fn plain_name(value: &str) -> Option<String> {
    let Some(rest) = value.strip_prefix('"') else {
        return Some(value.to_owned());
    };
    let mut chars = rest.chars();
    let mut name = String::with_capacity(rest.len());
    while let Some(ch) = chars.next() {
        match ch {
            '"' => return chars.as_str().is_empty().then_some(name),
            '\\' => name.push(chars.next()?),
            _ => name.push(ch),
        }
    }
    None
}

// Decode UTF-8 or legacy Latin-1 after the optional language tag.
// Leave the plain filename available when this value cannot be decoded.
fn extended_name(value: &str) -> Option<String> {
    let (charset, rest) = value.split_once('\'')?;
    let (_, encoded) = rest.split_once('\'')?;
    let latin1 =
        charset.eq_ignore_ascii_case("iso-8859-1") || charset.eq_ignore_ascii_case("latin1");
    if !latin1 && !charset.eq_ignore_ascii_case("utf-8") {
        return None;
    }
    let mut bytes = encoded.bytes();
    let mut out = Vec::with_capacity(encoded.len());
    while let Some(b) = bytes.next() {
        out.push(if b == b'%' {
            hex_nibble(bytes.next()?)? * 16 + hex_nibble(bytes.next()?)?
        } else if b.is_ascii_alphanumeric() || b"!#$&+-.^_`|~".contains(&b) {
            b
        } else {
            return None;
        });
    }
    if latin1 {
        Some(out.into_iter().map(char::from).collect())
    } else {
        String::from_utf8(out).ok()
    }
}

fn percent_decode_utf8(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_nibble(bytes[i + 1]), hex_nibble(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// True when a top-level HTTP response should be downloaded rather than replacing the page DOM.
pub fn should_download_response(content_type: &str, content_disposition: Option<&str>) -> bool {
    if let Some(cd) = content_disposition {
        let (is_attachment, _) = parse_content_disposition(cd);
        if is_attachment {
            return true;
        }
    }
    let mime = content_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if mime.is_empty() || mime.contains("html") || mime.starts_with("text/") {
        return false;
    }
    matches!(
        mime.as_str(),
        "application/pdf"
            | "application/zip"
            | "application/x-zip-compressed"
            | "application/gzip"
            | "application/x-gzip"
            | "application/x-tar"
            | "application/x-7z-compressed"
            | "application/vnd.rar"
            | "application/wasm"
            | "application/msword"
            | "application/epub+zip"
    ) || mime.starts_with("audio/")
        || mime.starts_with("video/")
        || mime.starts_with("font/")
}

/// Sanitize an untrusted filename into a safe, non-hidden basename (`<= 120` UTF-8 bytes).
pub fn sanitize_download_filename(
    preferred: Option<&str>,
    fallback_url: &str,
    mime: &str,
) -> String {
    let candidate = preferred
        .filter(|s| !s.trim().is_empty())
        .map(str::to_owned)
        .or_else(|| {
            url::Url::parse(fallback_url).ok().and_then(|u| {
                u.path_segments()
                    .and_then(|mut segs| segs.rfind(|s| !s.is_empty()))
                    .map(percent_decode_utf8)
            })
        })
        .unwrap_or_default();

    // Strip any path separators (`/` and `\`) to take only the final basename.
    let base = candidate
        .rsplit(['/', '\\'])
        .find(|part| !part.is_empty())
        .unwrap_or("");

    let mut clean = String::new();
    for ch in base.chars() {
        if ch.is_control() || matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
            clean.push('_');
        } else {
            clean.push(ch);
        }
    }
    let trimmed = clean
        .trim_matches(|c: char| c == '.' || c.is_whitespace())
        .to_owned();

    let mut result = if trimmed.is_empty() {
        let host = url::Url::parse(fallback_url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_owned))
            .unwrap_or_else(|| "download".into());
        host.chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || matches!(c, '-' | '_') {
                    c
                } else {
                    '_'
                }
            })
            .collect::<String>()
    } else {
        trimmed
    };

    if result.is_empty() {
        result = "download".into();
    }

    // Bound length to 108 bytes before optional extension.
    if result.len() > 108 {
        let mut cut = 108;
        while cut > 0 && !result.is_char_boundary(cut) {
            cut -= 1;
        }
        result.truncate(cut);
    }

    if !result.contains('.')
        && let Some(ext) = default_extension_for_mime(mime)
    {
        result.push('.');
        result.push_str(ext);
    }
    result
}

fn default_extension_for_mime(mime: &str) -> Option<&'static str> {
    let base = mime
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    match base.as_str() {
        "text/html" | "application/xhtml+xml" => Some("html"),
        "text/plain" => Some("txt"),
        "text/css" => Some("css"),
        "text/csv" => Some("csv"),
        "application/json" => Some("json"),
        "application/javascript" | "text/javascript" => Some("js"),
        "application/pdf" => Some("pdf"),
        "application/zip" | "application/x-zip-compressed" => Some("zip"),
        "application/gzip" | "application/x-gzip" => Some("gz"),
        "application/x-tar" => Some("tar"),
        "image/png" => Some("png"),
        "image/jpeg" => Some("jpg"),
        "image/gif" => Some("gif"),
        "image/webp" => Some("webp"),
        "image/svg+xml" => Some("svg"),
        "application/octet-stream" => Some("bin"),
        _ => None,
    }
}

pub(crate) struct FetchedDownload {
    pub id: u64,
    pub url: String,
    pub suggested: Option<String>,
    pub result: Result<crate::net::Response, String>,
}

// Discard a finished row before one that still owns a fetch or save.
fn trim_download_history(entries: &mut Vec<DownloadEntry>) {
    if entries.len() > MAX_DOWNLOAD_HISTORY {
        let i = entries
            .iter()
            .position(|d| d.state != DownloadState::InProgress)
            .unwrap_or(0);
        entries.remove(i);
    }
}

impl crate::Browser {
    pub fn downloads(&self) -> &[DownloadEntry] {
        &self.downloads
    }

    pub fn set_downloads(&mut self, mut entries: Vec<DownloadEntry>) {
        if entries.len() > MAX_DOWNLOAD_HISTORY {
            entries.drain(..entries.len() - MAX_DOWNLOAD_HISTORY);
        }
        let changed = self.downloads_open && self.downloads != entries;
        self.downloads = entries;
        if changed {
            self.list_changed();
        }
        self.refresh_current_internal_page();
        self.dirty = true;
    }

    /// Apply one save result from another tab in the same session.
    /// Keep pending rows and their original order even if a later save finishes first.
    pub fn merge_download(&mut self, entry: DownloadEntry) {
        let mut entries = self.downloads.clone();
        entries.retain(|old| old.id != entry.id);
        entries.push(entry);
        entries.sort_by_key(|row| row.id);
        trim_download_history(&mut entries);
        self.set_downloads(entries);
    }

    pub(crate) fn has_finished_downloads(&self) -> bool {
        self.downloads
            .iter()
            .any(|row| row.state != DownloadState::InProgress)
    }

    pub fn download_clear_requested(&self) -> bool {
        self.download_clear
    }

    /// Apply a list clear without canceling outstanding requests or writes.
    pub fn clear_finished_downloads(&mut self) {
        self.download_clear = false;
        self.finished_downloads.clear();
        if !self.has_finished_downloads() {
            return;
        }
        self.downloads
            .retain(|d| d.state == DownloadState::InProgress);
        if self.downloads_open {
            self.list_changed();
        }
        self.refresh_current_internal_page();
        self.dirty = true;
    }

    pub fn take_pending_downloads(&mut self) -> Vec<PendingDownload> {
        std::mem::take(&mut self.pending_downloads)
    }

    /// Drain locally finished rows for other tabs. Imported rows are not reissued.
    pub fn take_download_results(&mut self) -> Vec<DownloadEntry> {
        if self.finished_downloads.is_empty() {
            return Vec::new();
        }
        let ids = std::mem::take(&mut self.finished_downloads);
        self.downloads
            .iter()
            .filter(|d| ids.contains(&d.id))
            .cloned()
            .collect()
    }

    pub fn complete_download(&mut self, id: u64, result: Result<String, String>) {
        if let Some(entry) = self.downloads.iter_mut().find(|d| d.id == id) {
            match result {
                Ok(path) => {
                    entry.state = DownloadState::Completed;
                    entry.saved_path = Some(path.clone());
                    entry.error = None;
                    self.status = format!("Saved {} → {}", entry.filename, path);
                }
                Err(err) => {
                    entry.state = DownloadState::Failed;
                    entry.error = Some(err.clone());
                    self.status = format!("Download failed: {err}");
                }
            }
            if self.finished_downloads.len() == MAX_DOWNLOAD_HISTORY {
                self.finished_downloads.remove(0);
            }
            self.finished_downloads.push(id);
            if self.downloads_open {
                self.list_changed();
            }
            self.refresh_current_internal_page();
            self.dirty = true;
        }
    }

    pub(crate) fn link_download_attribute(&self, mut node: usize) -> Option<String> {
        while node < self.document.nodes.len() {
            let n = &self.document.nodes[node];
            if n.tag == "a" {
                if n.has("download") {
                    return Some(n.attr("download").unwrap_or("").to_owned());
                }
                return None;
            }
            if node == 0 {
                break;
            }
            node = n.parent;
        }
        None
    }

    fn download_queue_full(&mut self) -> bool {
        // Reserve a save slot for each link whose response is still pending.
        // An embedding host can take the files before completing the saves.
        if (self.downloads.len() < MAX_DOWNLOAD_HISTORY || self.has_finished_downloads())
            && self.pending_downloads.len() + self.dl_inflight < MAX_DOWNLOAD_HISTORY
        {
            return false;
        }
        self.warn_download("Download queue is full");
        true
    }

    pub(crate) fn start_download(&mut self, url: &str, suggested: Option<&str>) {
        let Ok(parsed) = url::Url::parse(url) else {
            self.status = "Invalid download URL".into();
            self.dirty = true;
            return;
        };
        if !matches!(parsed.scheme(), "http" | "https") {
            self.status = "Only HTTP(S) URLs can be downloaded".into();
            self.dirty = true;
            return;
        }
        if self.dl_inflight >= 4 {
            self.status = "Four downloads are already in progress; please wait".into();
            self.dirty = true;
            return;
        }
        if self.download_queue_full() {
            return;
        }
        let id = self.allocate_download_id();
        let clean_url = parsed.to_string();
        let initial_name =
            sanitize_download_filename(suggested, &clean_url, "application/octet-stream");
        self.push_download_entry(DownloadEntry {
            id,
            url: clean_url.clone(),
            filename: initial_name.clone(),
            saved_path: None,
            mime: "application/octet-stream".into(),
            bytes: 0,
            state: DownloadState::InProgress,
            error: None,
        });
        self.dl_inflight += 1;
        self.status = format!("Downloading {initial_name}...");
        self.dirty = true;
        let tx = self.dl_tx.clone();
        let session = self.session.clone();
        let suggested_owned = suggested.map(str::to_owned);
        std::thread::spawn(move || {
            let result = session.fetch(&clean_url);
            let _ = tx.send(FetchedDownload {
                id,
                url: clean_url,
                suggested: suggested_owned,
                result,
            });
        });
    }

    pub(crate) fn enqueue_loaded_download(
        &mut self,
        url: &str,
        content_disposition: Option<&str>,
        content_type: &str,
        body: Vec<u8>,
    ) {
        if self.download_queue_full() {
            return;
        }
        let id = self.allocate_download_id();
        let name = content_disposition.and_then(|cd| parse_content_disposition(cd).1);
        self.queue_download(id, url, name.as_deref(), content_type, body);
    }

    fn queue_download(
        &mut self,
        id: u64,
        url: &str,
        suggested: Option<&str>,
        content_type: &str,
        body: Vec<u8>,
    ) {
        let mime = content_type
            .split(';')
            .next()
            .unwrap_or("application/octet-stream")
            .trim()
            .to_owned();
        let filename = sanitize_download_filename(suggested, url, &mime);
        let bytes = body.len();
        let entry = DownloadEntry {
            id,
            url: url.to_owned(),
            filename: filename.clone(),
            saved_path: None,
            mime: mime.clone(),
            bytes,
            state: DownloadState::InProgress,
            error: None,
        };
        if let Some(row) = self.downloads.iter_mut().find(|row| row.id == id) {
            *row = entry;
        } else {
            self.push_download_entry(entry);
        }
        if bytes > MAX_DOWNLOAD_BYTES {
            self.complete_download(id, Err("Download exceeds 8 MiB limit".into()));
        } else {
            self.pending_downloads.push(PendingDownload {
                id,
                url: url.to_owned(),
                suggested_filename: filename.clone(),
                mime,
                body,
            });
            self.status = format!("Downloaded {filename} ({bytes} bytes) · saving...");
            self.refresh_current_internal_page();
            self.dirty = true;
        }
    }

    fn warn_download(&mut self, message: &'static str) {
        self.status = message.into();
        self.download_warning = Some(message);
        self.dirty = true;
    }

    /// Replace any earlier desktop notice when a save cannot start.
    pub fn take_download_warning(&mut self) -> Option<&'static str> {
        self.download_warning.take()
    }

    pub(crate) fn save_current_page(&mut self) {
        if self.page_url == "about:blank" {
            self.warn_download("Nothing to save on about:blank");
            return;
        }
        let source = if self.devtools.page_source.len() == self.page_source_bytes {
            &self.devtools.page_source
        } else if (self.page_mime.is_empty() || self.page_mime.contains("html"))
            && self.raw_page_html.len() == self.page_source_bytes
        {
            &self.raw_page_html
        } else {
            self.warn_download("Cannot save page: complete source unavailable");
            return;
        };
        let bytes = source.as_bytes().to_vec();
        self.enqueue_loaded_download(&self.page_url.clone(), None, "text/html", bytes);
    }

    pub(crate) fn poll_downloads(&mut self) {
        while let Ok(msg) = self.dl_rx.try_recv() {
            self.dl_inflight = self.dl_inflight.saturating_sub(1);
            match msg.result {
                Ok(resp) if (200..300).contains(&resp.status) => {
                    let cd_name = resp
                        .content_disposition
                        .as_deref()
                        .and_then(|cd| parse_content_disposition(cd).1);
                    let preferred = msg.suggested.as_deref().or(cd_name.as_deref());
                    if self.downloads.iter().any(|d| d.id == msg.id) {
                        self.queue_download(
                            msg.id,
                            resp.url.as_str(),
                            preferred,
                            &resp.content_type,
                            resp.body,
                        );
                    }
                    self.devtools
                        .sync_network_exchanges(&self.session.recent_exchanges());
                }
                Ok(resp) => {
                    let err = format!("HTTP {}", resp.status);
                    self.complete_download(msg.id, Err(err.clone()));
                    self.status = format!("Download failed ({err}): {}", msg.url);
                }
                Err(err) => self.complete_download(msg.id, Err(err)),
            }
        }
    }

    fn allocate_download_id(&self) -> u64 {
        // Session clones share a counter. A host can also supply earlier rows.
        loop {
            let id = self.session.next_download_id();
            if id != 0 && !self.downloads.iter().any(|entry| entry.id == id) {
                return id;
            }
        }
    }

    fn push_download_entry(&mut self, entry: DownloadEntry) {
        self.downloads.push(entry);
        trim_download_history(&mut self.downloads);
        if self.downloads_open {
            self.list_changed();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_content_disposition_and_sanitizes_traversal_or_dotfiles() {
        assert_eq!(
            parse_content_disposition("attachment; filename=\"report 2026.pdf\""),
            (true, Some("report 2026.pdf".into()))
        );
        assert_eq!(
            parse_content_disposition(
                "attachment; filename=\"fallback.txt\"; filename*=UTF-8''caf%C3%A9-notes.txt"
            ),
            (true, Some("café-notes.txt".into()))
        );
        assert_eq!(
            parse_content_disposition("inline; filename=preview.png"),
            (false, Some("preview.png".into()))
        );

        assert_eq!(
            sanitize_download_filename(
                Some("../../etc/.ssh/authorized_keys"),
                "https://example.com/a",
                "application/octet-stream"
            ),
            "authorized_keys.bin"
        );
        assert_eq!(
            sanitize_download_filename(Some(".bashrc"), "https://example.com/", "text/plain"),
            "bashrc.txt"
        );
        assert_eq!(
            sanitize_download_filename(
                None,
                "https://example.com/files/archive.tar.gz?x=1",
                "application/gzip"
            ),
            "archive.tar.gz"
        );
        assert_eq!(
            sanitize_download_filename(None, "https://example.com/", "text/html"),
            "example_com.html"
        );
        assert!(should_download_response("application/pdf", None));
        assert!(should_download_response(
            "text/html",
            Some("attachment; filename=\"saved.html\"")
        ));
        assert!(!should_download_response("text/html; charset=utf-8", None));
    }
}
