//! Provenance is application data, never part of a model's serialized messages.
//! Character indices are native PDFium indices. Byte offsets refer exclusively
//! to the final UTF-8 answer, after replacing the model's segment identifiers.
pub(crate) mod ui;
use crate::models::{valid_hash, NormRect};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub(crate) fn fingerprint(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.as_bytes()))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Anchor {
    pub page: usize,
    pub first: usize,
    pub end: usize,
    pub digest: String,
}

impl Anchor {
    pub fn valid(&self) -> bool {
        self.page < u16::MAX as usize
            && self.first < self.end
            && self.end - self.first <= 2048
            && valid_hash(&self.digest)
    }

    pub fn label(&self) -> String {
        format!("[p.{}]", self.page + 1)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Citation {
    pub start: usize,
    pub end: usize,
    pub target: Anchor,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Trace {
    pub file_hash: String,
    pub pages: usize,
    pub readable: usize,
    pub failed: usize,
    pub passages: usize,
    pub sent: usize,
    pub selected: usize,
    pub batches: usize,
    pub fallback_batches: usize,
    pub invalid: usize,
    pub links: Vec<Citation>,
}

impl Trace {
    pub fn validate(&self, text: &str) -> bool {
        if !valid_hash(&self.file_hash)
            || self.pages == 0
            || self.pages > u16::MAX as usize
            || self.readable > self.pages
            || self.failed > self.pages - self.readable
            || self.sent > self.passages
            || self.selected > self.sent
            || self.fallback_batches > self.batches
            || self.links.len() > 256
        {
            return false;
        }
        let mut end = 0;
        for link in &self.links {
            if !link.target.valid()
                || link.target.page >= self.pages
                || link.start < end
                || text.get(link.start..link.end) != Some(link.target.label().as_str())
            {
                return false;
            }
            end = link.end;
        }
        true
    }

    pub fn decode(raw: &str, answer: &str) -> Option<Self> {
        let stored: Self = serde_json::from_str(raw).ok()?;
        stored.validate(answer).then_some(stored)
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Answer {
    pub text: String,
    pub trace: Option<Trace>,
}

impl Answer {
    pub fn plain(text: String) -> Self {
        Self { text, trace: None }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Link {
    pub file_hash: String,
    pub target: Anchor,
}

#[derive(Debug, Clone)]
pub(crate) struct Highlight {
    pub page: usize,
    pub rects: Vec<NormRect>,
    pub excerpt: String,
}
