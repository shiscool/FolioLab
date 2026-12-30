//! The document and its PDFium handles stay on a worker. Only page pixels,
//! text positions and outline entries cross into the egui thread.
use super::bilingual::{extract_layout_blocks, PageLayoutBlock};
use super::geometry::Glyph;
use super::search::index::{Results, Scan};
mod text;
use crate::models::NormRect;
use eframe::egui;
use pdfium_render::prelude::*;
use std::collections::HashMap;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{
    mpsc::{self, Receiver, Sender},
    Arc, OnceLock,
};
use std::time::Duration;
pub(crate) use text::{PdfTextReader, VerifiedPdf};

#[cfg(embedded_pdfium)]
fn extract_embedded_pdfium() -> Option<PathBuf> {
    const BYTES: &[u8] = include_bytes!(env!("EMBEDDED_PDFIUM_PATH"));
    // Use the same profile boundary as PaperApp, including isolated demo/test runs.
    let profile = std::env::var_os("LPV_DATA_DIR")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            dirs::data_local_dir()
                .unwrap_or_else(std::env::temp_dir)
                .join("LocalPaperVault")
        });
    let runtime_dir = profile.join("runtime");
    std::fs::create_dir_all(&runtime_dir).ok()?;
    let target = runtime_dir.join("pdfium.dll");
    let needs_write = std::fs::metadata(&target)
        .map(|m| m.len() != BYTES.len() as u64)
        .unwrap_or(true);
    if needs_write {
        let tmp = runtime_dir.join(format!("pdfium.{}.tmp", std::process::id()));
        if std::fs::write(&tmp, BYTES).is_ok() {
            let _ = std::fs::rename(&tmp, &target);
            let _ = std::fs::remove_file(&tmp);
        }
        if !target.is_file() {
            let _ = std::fs::write(&target, BYTES);
        }
    }
    target.is_file().then_some(target)
}

fn bind_pdfium() -> Result<Pdfium, String> {
    let name = Pdfium::pdfium_platform_library_name();
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join(&name));
            candidates.push(dir.join("Local-Paper-Vault").join(&name));
            if let Some(parent) = dir.parent() {
                candidates.push(parent.join(&name));
            }
            // Also support cargo run --release from this checkout, without
            // searching the caller's arbitrary current working directory.
            #[cfg(all(windows, target_arch = "x86_64"))]
            if dir.ends_with("target/release") {
                if let Some(root) = dir
                    .parent()
                    .and_then(Path::parent)
                    .filter(|d| d.join("Cargo.toml").is_file())
                {
                    candidates.push(root.join("runtime/windows-x64").join(&name));
                }
            }
        }
    }
    if cfg!(any(debug_assertions, test)) {
        let project = Path::new(env!("CARGO_MANIFEST_DIR"));
        #[cfg(all(windows, target_arch = "x86_64"))]
        candidates.push(project.join("runtime/windows-x64").join(&name));
        candidates.push(project.join(&name));
    }
    #[cfg(test)]
    if let Some(path) = std::env::var_os("LPV_TEST_PDFIUM") {
        candidates.insert(0, PathBuf::from(path));
    }
    #[cfg(embedded_pdfium)]
    if let Some(extracted) = extract_embedded_pdfium() {
        candidates.push(extracted);
    }
    let path = candidates
        .into_iter()
        .find(|p| p.is_file())
        .ok_or_else(|| {
            "未找到 pdfium.dll。请把对应架构的 PDFium 放到程序同目录后重启，或用外部程序打开。"
                .to_owned()
        })?;
    Pdfium::bind_to_library(&path)
        .map(Pdfium::new)
        .map_err(|e| format!("无法加载 {}，请检查 PDFium 版本与位数。{e}", path.display()))
}

struct Rendered {
    image: egui::ColorImage,
    glyphs: Arc<[Glyph]>,
}

fn render(doc: &PdfDocument<'_>, page_index: usize, target: u32) -> Result<Rendered, String> {
    let page = doc
        .pages()
        .get(page_index as u16)
        .map_err(|e| e.to_string())?;
    let config = PdfRenderConfig::new()
        .set_target_width(target as i32)
        .set_maximum_width(3200)
        .set_maximum_height(4096);
    let bitmap = page
        .render_with_config(&config)
        .map_err(|e| e.to_string())?;
    let size = [bitmap.width() as usize, bitmap.height() as usize];
    if size[0] == 0 || size[1] == 0 {
        return Err("页面尺寸无效".into());
    }
    let image = egui::ColorImage::from_rgba_unmultiplied(size, &bitmap.as_rgba_bytes());
    let mut glyphs = vec![];
    // PageToDevice applies crop boxes and rotations too. Use the same
    // transform as the bitmap instead of assuming a bottom-left crop origin.
    if let Ok(text) = page.text() {
        let bounds =
            egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(size[0] as f32, size[1] as f32));
        for c in text.chars().iter().take(100_000) {
            let Some(ch) = c.unicode_char().filter(|x| !x.is_control()) else {
                continue;
            };
            let Ok(box_pdf) = c.loose_bounds().or_else(|_| c.tight_bounds()) else {
                continue;
            };
            let Ok((x1, y1)) = page.points_to_pixels(box_pdf.left(), box_pdf.top(), &config) else {
                continue;
            };
            let Ok((x2, y2)) = page.points_to_pixels(box_pdf.right(), box_pdf.bottom(), &config)
            else {
                continue;
            };
            let rect = egui::Rect::from_two_pos(
                egui::pos2(x1 as f32, y1 as f32),
                egui::pos2(x2 as f32, y2 as f32),
            );
            if let Some(area) = NormRect::from_screen(rect, bounds) {
                glyphs.push(Glyph { area, ch });
            }
        }
    }
    Ok(Rendered {
        image,
        glyphs: glyphs.into(),
    })
}

enum Reply {
    Metadata(usize, Vec<(String, usize)>, Vec<f32>),
    Page(usize, u32, Result<Rendered, String>),
    Error(String),
}

struct CachedPage {
    width: u32,
    tex: egui::TextureHandle,
    glyphs: Arc<[Glyph]>,
}

pub(super) struct PageView {
    pub texture: egui::TextureId,
    pub glyphs: Arc<[Glyph]>,
}

// pdfium-render serializes separate Pdfium initializations, not individual
// calls through one shared instance. Native handles and *all* PDFium calls,
// including page/document destruction, must live on the same worker.
type DocumentId = uuid::Uuid;

fn extract_page_glyphs(page: &PdfPage<'_>, target: u32) -> Vec<Glyph> {
    let config = PdfRenderConfig::new()
        .set_target_width(target as i32)
        .set_maximum_width(3200)
        .set_maximum_height(4096);
    let page_w = page.width().value.max(1.0);
    let page_h = page.height().value.max(1.0);
    let pixel_w = target as f32;
    let pixel_h = (pixel_w * page_h / page_w).max(1.0);
    let mut glyphs = Vec::new();
    if let Ok(text) = page.text() {
        let bounds = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(pixel_w, pixel_h));
        for c in text.chars().iter().take(100_000) {
            let Some(ch) = c.unicode_char().filter(|x| !x.is_control()) else {
                continue;
            };
            let Ok(box_pdf) = c.loose_bounds().or_else(|_| c.tight_bounds()) else {
                continue;
            };
            let Ok((x1, y1)) = page.points_to_pixels(box_pdf.left(), box_pdf.top(), &config) else {
                continue;
            };
            let Ok((x2, y2)) = page.points_to_pixels(box_pdf.right(), box_pdf.bottom(), &config)
            else {
                continue;
            };
            let rect = egui::Rect::from_two_pos(
                egui::pos2(x1 as f32, y1 as f32),
                egui::pos2(x2 as f32, y2 as f32),
            );
            if let Some(area) = NormRect::from_screen(rect, bounds) {
                glyphs.push(Glyph { area, ch });
            }
        }
    }
    glyphs
}

enum Request {
    Open(DocumentId, PathBuf, Sender<Reply>, std::sync::Weak<()>),
    Render(DocumentId, usize, u32),
    ExtractLayouts(
        DocumentId,
        Option<usize>,
        Sender<Result<Vec<(usize, Vec<PageLayoutBlock>, String)>, String>>,
    ),
    Text(text::Operation),
    Search(DocumentId, Scan),
    Close(DocumentId),
}

fn worker(inbox: Receiver<Request>) {
    let library = bind_pdfium();
    // Declared after the library so documents drop before the library.
    let mut documents: HashMap<DocumentId, (PdfDocument<'_>, Sender<Reply>, std::sync::Weak<()>)> =
        HashMap::new();
    let mut texts: HashMap<DocumentId, PdfDocument<'_>> = HashMap::new();
    let mut searches: VecDeque<(DocumentId, Scan)> = VecDeque::new();
    loop {
        let request = if searches.is_empty() {
            let Ok(request) = inbox.recv() else { break };
            request
        } else {
            match inbox.try_recv() {
                Ok(request) => request,
                Err(mpsc::TryRecvError::Disconnected) => break,
                Err(mpsc::TryRecvError::Empty) => {
                    if let Some((key, mut scan)) = searches.pop_front() {
                        if let Some((doc, _, alive)) = documents.get(&key) {
                            if alive.strong_count() > 0 && scan.step(doc) {
                                searches.push_back((key, scan));
                            }
                        }
                    }
                    continue;
                }
            }
        };
        match request {
            Request::Open(key, path, replies, alive) => {
                if alive.upgrade().is_none() {
                    continue;
                }
                let result = library.as_ref().map_err(Clone::clone).and_then(|pdfium| {
                    pdfium
                        .load_pdf_from_file(&path, None)
                        .map_err(|e| format!("无法读取 PDF，文件可能已损坏、加密或被移动。{e}"))
                });
                let doc = match result {
                    Ok(doc) => doc,
                    Err(e) => {
                        let _ = replies.send(Reply::Error(e));
                        continue;
                    }
                };
                let count = doc.pages().len() as usize;
                if count == 0 {
                    let _ = replies.send(Reply::Error("PDF 没有可阅读的页面。".into()));
                    continue;
                }
                let outline = doc
                    .bookmarks()
                    .iter()
                    .take(5000)
                    .filter_map(|b| {
                        let page = b.destination()?.page_index().ok()? as usize;
                        (page < count).then_some((b.title()?, page))
                    })
                    .collect();
                let mut aspects = Vec::with_capacity(count);
                for idx in 0..count {
                    let ratio = doc
                        .pages()
                        .get(idx as u16)
                        .ok()
                        .map(|p| {
                            let w = p.width().value.max(1.0);
                            let h = p.height().value.max(1.0);
                            (h / w).clamp(0.35, 3.0)
                        })
                        .unwrap_or(1.294);
                    aspects.push(ratio);
                }
                if replies.send(Reply::Metadata(count, outline, aspects)).is_ok() {
                    documents.insert(key, (doc, replies, alive));
                }
            }
            Request::Render(key, index, width) => {
                if let Some((doc, replies, alive)) = documents.get(&key) {
                    if alive.upgrade().is_some() {
                        let result = render(doc, index, width);
                        let _ = replies.send(Reply::Page(index, width, result));
                    }
                }
            }
            Request::ExtractLayouts(key, single_page, tx) => {
                let res = match documents.get(&key) {
                    Some((doc, _, alive)) if alive.upgrade().is_some() => {
                        let total = doc.pages().len() as usize;
                        let indices: Vec<usize> = match single_page {
                            Some(p) if p < total => vec![p],
                            Some(_) => Vec::new(),
                            None => (0..total).collect(),
                        };
                        let mut out = Vec::with_capacity(indices.len());
                        for idx in indices {
                            if let Ok(page) = doc.pages().get(idx as u16) {
                                let glyphs = extract_page_glyphs(&page, 1000);
                                let blocks = extract_layout_blocks(&glyphs);
                                let fallback_text = page
                                    .text()
                                    .map(|t| t.all())
                                    .unwrap_or_default();
                                out.push((idx, blocks, fallback_text));
                            }
                        }
                        Ok(out)
                    }
                    _ => Err("PDF 文档尚未加载完成。".to_owned()),
                };
                let _ = tx.send(res);
            }
            Request::Text(operation) => operation.process(&library, &mut texts),
            Request::Search(key, scan) => searches.push_back((key, scan)),
            Request::Close(key) => {
                searches.retain(|(id, _)| *id != key);
                documents.remove(&key);
                texts.remove(&key);
            }
        }
    }
}

fn dispatcher() -> Result<Sender<Request>, String> {
    static DISPATCHER: OnceLock<Result<Sender<Request>, String>> = OnceLock::new();
    DISPATCHER
        .get_or_init(|| {
            let (tx, rx) = mpsc::channel();
            std::thread::Builder::new()
                .name("vault-pdfium".into())
                .spawn(move || worker(rx))
                .map_err(|e| format!("无法启动阅读服务：{e}"))?;
            Ok(tx)
        })
        .clone()
}

pub(super) struct PdfEngine {
    key: DocumentId,
    alive: Arc<()>,
    pending: Option<(PathBuf, Sender<Reply>)>,
    requests: Option<Sender<Request>>,
    replies: Receiver<Reply>,
    outstanding: bool,
    pages: HashMap<usize, CachedPage>,
    failures: HashMap<usize, String>,
    pub outline: Vec<(String, usize)>,
    pub page_aspects: Vec<f32>,
    pub count: usize,
    pub error: Option<String>,
}

impl Drop for PdfEngine {
    fn drop(&mut self) {
        if let Some(tx) = &self.requests {
            let _ = tx.send(Request::Close(self.key));
        }
    }
}

impl PdfEngine {
    #[cfg(test)]
    fn open(path: PathBuf) -> Self {
        let mut engine = Self::deferred(path);
        engine.begin();
        engine
    }

    // A restored but inactive tab does not allocate native handles, read every
    // page or delay rendering the document the user is looking at.
    pub fn deferred(path: PathBuf) -> Self {
        let (sender, replies) = mpsc::channel();
        Self {
            key: DocumentId::new_v4(),
            alive: Arc::new(()),
            pending: Some((path, sender)),
            requests: None,
            replies,
            outstanding: false,
            pages: HashMap::new(),
            failures: HashMap::new(),
            outline: vec![],
            page_aspects: vec![],
            count: 0,
            error: None,
        }
    }

    fn begin(&mut self) {
        let Some((path, tx)) = self.pending.take() else {
            return;
        };
        match dispatcher().and_then(|requests| {
            requests
                .send(Request::Open(
                    self.key,
                    path,
                    tx,
                    Arc::downgrade(&self.alive),
                ))
                .map_err(|_| "PDF 渲染服务已停止。".to_owned())?;
            Ok(requests)
        }) {
            Ok(requests) => self.requests = Some(requests),
            Err(message) => self.error = Some(message),
        }
    }

    pub fn search(&self, query: &str) -> Result<Results, String> {
        let (scan, results) = Scan::new(query);
        self.requests
            .as_ref()
            .ok_or("PDF 渲染服务不可用。")?
            .send(Request::Search(self.key, scan))
            .map_err(|_| "PDF 渲染服务已停止。".to_owned())?;
        Ok(results)
    }

    pub fn extract_layouts(
        &self,
        single_page: Option<usize>,
    ) -> Receiver<Result<Vec<(usize, Vec<PageLayoutBlock>, String)>, String>> {
        let (tx, rx) = mpsc::channel();
        if let Some(req) = &self.requests {
            if req
                .send(Request::ExtractLayouts(self.key, single_page, tx.clone()))
                .is_err()
            {
                let _ = tx.send(Err("PDF 渲染服务已停止。".to_owned()));
            }
        } else {
            let _ = tx.send(Err(
                self.error
                    .clone()
                    .unwrap_or_else(|| "PDF 文档尚未打开。".to_owned()),
            ));
        }
        rx
    }

    pub fn poll(&mut self, ctx: &egui::Context) {
        self.begin();
        loop {
            match self.replies.try_recv() {
                Ok(Reply::Metadata(count, outline, aspects)) => {
                    self.count = count;
                    self.outline = outline;
                    self.page_aspects = aspects;
                }
                Ok(Reply::Page(index, width, pixels)) => {
                    self.outstanding = false;
                    match pixels {
                        Ok(page) => {
                            let tex = ctx.load_texture(
                                format!("pdf-{index}-{width}"),
                                page.image,
                                egui::TextureOptions::LINEAR,
                            );
                            self.pages.insert(
                                index,
                                CachedPage {
                                    width,
                                    tex,
                                    glyphs: page.glyphs,
                                },
                            );
                        }
                        Err(err) => {
                            self.failures
                                .insert(index, format!("第 {} 页渲染失败：{err}", index + 1));
                        }
                    }
                }
                Ok(Reply::Error(err)) => {
                    self.error = Some(err);
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.error
                        .get_or_insert_with(|| "PDF 渲染线程已退出，请重新打开文件。".to_string());
                    break;
                }
                Err(mpsc::TryRecvError::Empty) => break,
            }
        }
        if self.error.is_none() && (self.count == 0 || self.outstanding) {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
    }

    pub fn page_aspect(&self, page: usize) -> f32 {
        self.page_aspects.get(page).copied().unwrap_or(1.294)
    }

    /// Sliding cache window around `anchor_page` for silky-smooth continuous scrolling.
    pub fn ensure_window(
        &mut self,
        ctx: &egui::Context,
        anchor_page: usize,
        width: u32,
    ) -> Result<(), String> {
        if self.count == 0 {
            return Ok(());
        }
        self.pages.retain(|n, _| n.abs_diff(anchor_page) <= 5);
        if !self.outstanding {
            for offset in [0isize, 1, -1, 2, -2, 3, -3] {
                let Some(n) = anchor_page
                    .checked_add_signed(offset)
                    .filter(|n| *n < self.count)
                else {
                    continue;
                };
                if self.failures.contains_key(&n)
                    || self.pages.get(&n).is_some_and(|old| old.width == width)
                {
                    continue;
                }
                self.requests
                    .as_ref()
                    .ok_or("PDF 渲染服务不可用。")?
                    .send(Request::Render(self.key, n, width))
                    .map_err(|_| "PDF 渲染服务已停止。".to_owned())?;
                self.outstanding = true;
                ctx.request_repaint_after(Duration::from_millis(16));
                break;
            }
        }
        Ok(())
    }

    pub fn page_view(&self, page: usize) -> Result<Option<PageView>, String> {
        if let Some(err) = self.failures.get(&page) {
            return Err(err.clone());
        }
        Ok(self.pages.get(&page).map(|item| PageView {
            texture: item.tex.id(),
            glyphs: item.glyphs.clone(),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_or_unreadable_document_reports_an_error_on_worker() {
        let engine = PdfEngine::open(std::env::temp_dir().join("lpv-does-not-exist-9870.pdf"));
        let result = engine
            .replies
            .recv_timeout(Duration::from_secs(10))
            .unwrap();
        assert!(matches!(result,Reply::Error(s) if !s.is_empty()));
    }

    fn available() -> bool {
        cfg!(all(windows, target_arch = "x86_64")) || std::env::var_os("LPV_TEST_PDFIUM").is_some()
    }

    fn sample() -> PdfEngine {
        PdfEngine::open(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/two-pages.pdf"))
    }

    fn reply(engine: &PdfEngine) -> Reply {
        match engine
            .replies
            .recv_timeout(Duration::from_secs(20))
            .expect("PDF worker timeout")
        {
            Reply::Error(err) => panic!("{err}"),
            other => other,
        }
    }

    fn render_request(engine: &PdfEngine, page: usize, width: u32) {
        engine
            .requests
            .as_ref()
            .unwrap()
            .send(Request::Render(engine.key, page, width))
            .unwrap();
    }

    #[test]
    fn close_during_render_and_interleaved_readers_keep_independent_documents() {
        if !available() {
            return;
        }
        // Exercise simultaneous open, render, replacement, and drop. A reader
        // that remains idle must never own a lock which blocks another reader.
        let mut readers: Vec<_> = (0..16).map(|_| sample()).collect();
        for (i, reader) in readers.iter().enumerate() {
            assert!(matches!(reply(reader), Reply::Metadata(2, _, _)));
            render_request(reader, i % 2, 365 + i as u32);
        }
        for (i, reader) in readers.iter_mut().enumerate().step_by(3) {
            *reader = sample();
            assert!(matches!(reply(reader), Reply::Metadata(2, _, _)));
            render_request(reader, i % 2, 365 + i as u32);
        }
        for (i, reader) in readers.iter().enumerate() {
            let Reply::Page(page, width, Ok(rendered)) = reply(reader) else {
                panic!("Expected a rendered page")
            };
            assert_eq!((page, width), (i % 2, 365 + i as u32));
            assert_eq!(rendered.image.size[0], width as usize);
        }
    }

    #[test]
    fn search_geometry_tracks_real_glyphs_in_rotated_and_cjk_pages() {
        if !available() {
            return;
        }
        let engine = PdfEngine::open(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/search-long.pdf"),
        );
        let Reply::Metadata(count, _, _) = reply(&engine) else {
            panic!()
        };
        for (needle, page) in [("光子计数", 0), ("RotatedPassage", 2), ("TailMarker", 21)] {
            let feed = engine.search(needle).unwrap();
            let mut hits = vec![];
            for _ in 0..count {
                let batch = feed.rx.recv_timeout(Duration::from_secs(10)).unwrap();
                assert!(!batch.failed);
                hits.extend(batch.hits);
            }
            assert_eq!(hits.len(), 1, "{needle}");
            let hit = hits.pop().unwrap();
            assert_eq!(hit.page, page);
            assert!(!hit.rects.is_empty(), "{needle}");
            for width in [432, 913] {
                render_request(&engine, page, width);
                let Reply::Page(_, _, Ok(rendered)) = reply(&engine) else {
                    panic!()
                };
                let bounds = egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width as f32, rendered.image.size[1] as f32),
                );
                let inside: String = rendered
                    .glyphs
                    .iter()
                    .filter(|g| {
                        hit.rects.iter().any(|r| {
                            r.screen(bounds)
                                .expand(1.)
                                .contains(g.area.screen(bounds).center())
                        })
                    })
                    .map(|g| g.ch)
                    .collect();
                assert!(
                    inside.contains(needle),
                    "expected {needle}, covered {inside:?}"
                );
            }
        }
    }

    #[test]
    fn renders_pdfium_fixture_when_dll_is_supplied() {
        if !available() {
            return;
        }
        let engine = sample();
        let Reply::Metadata(count, outline, aspects) = reply(&engine) else {
            panic!("Expected metadata")
        };
        assert_eq!(count, 2);
        assert_eq!(aspects.len(), 2);
        assert_eq!(outline.first().unwrap().0, "Methods");
        let mut bounds: Option<NormRect> = None;
        for width in [720, 1260] {
            render_request(&engine, 0, width);
            let Reply::Page(0, _, Ok(page)) = reply(&engine) else {
                panic!("Expected first page")
            };
            assert_eq!(page.image.size[0], width as usize);
            assert!(page.image.pixels.iter().any(|p| p.r() < 100));
            let text: String = page.glyphs.iter().map(|g| g.ch).collect();
            assert!(text.contains("Test"), "{text}");
            let glyph = page.glyphs.iter().find(|g| g.ch == 'T').unwrap().area;
            if let Some(previous) = bounds {
                // Device-space extraction may round a glyph to a whole pixel.
                assert!((previous.x - glyph.x).abs() * width as f32 <= 2.);
                assert!((previous.y - glyph.y).abs() * page.image.size[1] as f32 <= 2.);
            }
            bounds = Some(glyph);
        }
    }
}
