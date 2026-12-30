//! Only one page is outstanding per caller. Native handles stay on the same
//! worker as rendering. Visible pages can run between successive AI requests.
use super::*;
use crate::evidence::{Anchor, Highlight};
use crate::reader::search::index::{raw_text, resolve_anchor};
use std::fs::File;
use std::sync::atomic::{AtomicBool, Ordering};

pub(super) enum Operation {
    Open(DocumentId, File, Sender<Result<usize, String>>),
    Page(DocumentId, usize, Sender<Result<String, String>>),
    Locate(DocumentId, Anchor, Sender<Result<Highlight, String>>),
}

impl Operation {
    pub(super) fn process<'a>(
        self,
        library: &'a Result<Pdfium, String>,
        texts: &mut HashMap<DocumentId, PdfDocument<'a>>,
    ) {
        match self {
            Self::Open(key, file, tx) => {
                let result = library.as_ref().map_err(Clone::clone).and_then(|lib| {
                    let doc = lib
                        .load_pdf_from_reader(file, None)
                        .map_err(|e| format!("无法打开论文附件，文件可能已损坏或加密。{e}"))?;
                    let count = doc.pages().len() as usize;
                    if count == 0 {
                        return Err("PDF 没有可读页面。".into());
                    }
                    texts.insert(key, doc);
                    Ok(count)
                });
                if tx.send(result).is_err() {
                    texts.remove(&key);
                }
            }
            Self::Page(key, index, tx) => {
                let result = texts
                    .get(&key)
                    .ok_or_else(|| "PDF 已关闭".to_owned())
                    .and_then(|doc| {
                        let page = doc.pages().get(index as u16).map_err(|e| e.to_string())?;
                        raw_text(&page)
                    });
                // A forward scan ends on the last page. Do not leave the
                // Windows read handle open until a later queued Drop request.
                if texts
                    .get(&key)
                    .is_some_and(|doc| index + 1 == doc.pages().len() as usize)
                {
                    texts.remove(&key);
                }
                let _ = tx.send(result);
            }
            Self::Locate(key, anchor, tx) => {
                // Single use. Drop both document and reader handle before
                // publishing either success or failure to the UI thread.
                let result = texts
                    .remove(&key)
                    .ok_or_else(|| "PDF 已关闭".to_owned())
                    .and_then(|doc| {
                        if !anchor.valid() || anchor.page >= doc.pages().len() as usize {
                            return Err("原文页码超出了 PDF 范围。".to_owned());
                        }
                        let page = doc
                            .pages()
                            .get(anchor.page as u16)
                            .map_err(|e| e.to_string())?;
                        resolve_anchor(&page, &anchor)
                    });
                let _ = tx.send(result);
            }
        }
    }
}

/// Hash and parse the same open handle. A replaced path cannot inherit a
/// cached document or a persisted citation.
pub(crate) struct VerifiedPdf {
    file: File,
    pub hash: String,
}

impl VerifiedPdf {
    pub fn open(path: &Path, expected: Option<&str>, cancel: &AtomicBool) -> Result<Self, String> {
        use sha2::{Digest, Sha256};
        use std::io::{Read, Seek};
        let mut options = File::options();
        options.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(1); // FILE_SHARE_READ, including the reader tab
        }
        let mut file = options
            .open(path)
            .map_err(|e| format!("无法读取原 PDF，请检查附件是否存在。{e}"))?;
        let mut state = Sha256::new();
        let mut buf = [0_u8; 65536];
        loop {
            if cancel.load(Ordering::Acquire) {
                return Err("已取消".into());
            }
            let n = file.read(&mut buf).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            state.update(&buf[..n]);
        }
        let hash = format!("{:x}", state.finalize());
        if expected.is_some_and(|s| !s.eq_ignore_ascii_case(&hash)) {
            return Err("PDF 附件已变更，无法核对原文。请重新关联正确的文件。".into());
        }
        file.rewind().map_err(|e| e.to_string())?;
        Ok(Self { file, hash })
    }
}

pub(crate) struct PdfTextReader {
    key: DocumentId,
    tx: Sender<Request>,
    pub pages: usize,
}
impl Drop for PdfTextReader {
    fn drop(&mut self) {
        let _ = self.tx.send(Request::Close(self.key));
    }
}

impl PdfTextReader {
    pub fn open(file: VerifiedPdf, cancel: &AtomicBool) -> Result<Self, String> {
        let mut reader = Self {
            key: DocumentId::new_v4(),
            tx: dispatcher()?,
            pages: 0,
        };
        reader.pages = reader.call(cancel, |key, tx| Operation::Open(key, file.file, tx))?;
        Ok(reader)
    }
    fn call<T>(
        &self,
        cancel: &AtomicBool,
        request: impl FnOnce(DocumentId, Sender<Result<T, String>>) -> Operation,
    ) -> Result<T, String> {
        if cancel.load(Ordering::Acquire) {
            return Err("已取消".into());
        }
        let (tx, rx) = mpsc::channel();
        self.tx
            .send(Request::Text(request(self.key, tx)))
            .map_err(|_| "PDF 服务已停止。".to_owned())?;
        let started = std::time::Instant::now();
        loop {
            if cancel.load(Ordering::Acquire) {
                return Err("已取消".into());
            }
            match rx.recv_timeout(Duration::from_millis(80)) {
                Ok(response) => return response,
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err("PDF 服务已停止。".into()),
                Err(mpsc::RecvTimeoutError::Timeout)
                    if started.elapsed() >= Duration::from_secs(60) =>
                {
                    return Err("读取 PDF 页面超时。".into())
                }
                _ => {}
            }
        }
    }
    /// A forward scan closes the document on the final page.
    pub fn page(&self, page: usize, cancel: &AtomicBool) -> Result<String, String> {
        if page >= self.pages {
            return Err("无效的 PDF 页码。".into());
        }
        self.call(cancel, |key, tx| Operation::Page(key, page, tx))
    }
    pub fn locate(self, anchor: Anchor, cancel: &AtomicBool) -> Result<Highlight, String> {
        if !anchor.valid() || anchor.page >= self.pages {
            return Err("无效的原文位置。".into());
        }
        self.call(cancel, |key, tx| Operation::Locate(key, anchor, tx))
    }
}
