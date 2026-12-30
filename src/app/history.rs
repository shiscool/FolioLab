use super::*;
use crate::database::ai_history as store;

#[derive(Default)]
pub(super) struct History {
    pub enabled: bool,
    pub loaded: HashSet<String>,
    pub open: bool,
    pub key: String,
    pub all: bool,
    pub query: String,
    pub offset: usize,
    pub more: bool,
    pub rows: Vec<store::Turn>,
    pub due: Option<Instant>,
    pub confirm: bool,
    pub error: String,
}

impl History {
    pub fn refresh(&mut self) {
        if self.open {
            self.due = Some(Instant::now());
        }
    }

    pub fn load_page(&mut self, db: &Connection, owner: &str) {
        self.due = None;
        self.error.clear();
        match store::page(
            db,
            owner,
            (!self.all).then_some(self.key.as_str()),
            &self.query,
            self.offset,
            store::PAGE_SIZE + 1,
        ) {
            Ok(mut rows) => {
                self.more = rows.len() > store::PAGE_SIZE;
                rows.truncate(store::PAGE_SIZE);
                self.rows = rows;
            }
            Err(err) => {
                self.more = false;
                self.rows.clear();
                self.error = err;
            }
        }
    }
}

impl PaperApp {
    pub(super) fn activate_saved_chat(&mut self, key: &str) {
        self.ai.activate_chat(key);
        if !self.ai.history.enabled || self.ai.history.loaded.contains(key) {
            return;
        }
        self.ai.history.loaded.insert(key.to_owned());
        // A newly activated tab reads only that thread. Selecting it again
        // during the same run reuses its draft, conversation and selection.
        if !self.ai.chat_history.is_empty() {
            return;
        }
        match store::recent(&self.db, &self.identity.user_id, key) {
            Ok(recent) => self.ai.chat_history = recent,
            Err(e) => self.set_notice(NoticeKind::Error, format!("读取 AI 历史失败 · {e}")),
        }
    }

    pub(super) fn ask_with_history(
        &mut self,
        key: String,
        context: String,
        path: Option<PathBuf>,
        question: String,
    ) {
        if self.ai.job.is_some() || question.trim().is_empty() {
            return;
        }
        self.activate_saved_chat(&key);
        let mut turn = None;
        if self.ai.history.enabled {
            match store::begin(
                &self.db,
                &self.identity.user_id,
                &key,
                &self.ai.client.config.model,
                question.trim(),
            ) {
                Ok(id) => {
                    turn = Some(id);
                    self.ai.history.refresh();
                }
                Err(e) => {
                    self.set_notice(NoticeKind::Error, format!("AI 提问未能保存到历史 · {e}"))
                }
            }
        }
        let expected = if let Some(id) = key
            .strip_prefix("paper:")
            .and_then(|s| s.parse::<i64>().ok())
        {
            self.db
                .query_row(
                    "SELECT COALESCE(file_hash,'') FROM papers WHERE id=?1",
                    [id],
                    |r| r.get::<_, String>(0),
                )
                .ok()
        } else if key.starts_with("reader:") {
            key.rsplit(':').next().map(str::to_owned)
        } else {
            None
        }
        .filter(|s| crate::models::valid_hash(s));
        self.ai.ask_verified(key, context, path, question, expected);
        if let Some(job) = self.ai.job.as_mut() {
            job.turn = turn;
        }
    }

    pub(super) fn set_history_enabled(&mut self, enabled: bool) {
        let result = self.db.execute(
            "INSERT INTO app_prefs(key,value) VALUES ('ai_history_enabled',?1)
             ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            [if enabled { "1" } else { "0" }],
        );
        if let Err(err) = result {
            self.set_notice(NoticeKind::Error, err.to_string());
            return;
        }
        self.ai.history.enabled = enabled;
    }

    pub(super) fn clear_saved_chat(&mut self, all: bool) -> Result<(), String> {
        let key = self.ai.chat_paper_key.as_str();
        store::clear(&self.db, &self.identity.user_id, (!all).then_some(key))?;
        if all {
            self.ai.clear_all_chats();
        } else {
            self.ai.clear_chat();
        }
        self.ai.history.rows.clear();
        self.ai.history.offset = 0;
        self.ai.history.confirm = false;
        self.ai.history.refresh();
        Ok(())
    }

    pub(super) fn show_history(&mut self, key: &str, confirm: bool) {
        let history = &mut self.ai.history;
        history.open = true;
        history.key = key.to_owned();
        history.query.clear();
        history.offset = 0;
        history.all = false;
        history.confirm = confirm;
        history.refresh();
    }
}
