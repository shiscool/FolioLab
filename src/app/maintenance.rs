use super::*;
use crate::backup;

pub(super) enum Task {
    Backup(Receiver<Result<PathBuf, String>>),
    Staging(Receiver<Result<PathBuf, String>>),
    Installing(Receiver<Result<PathBuf, String>>),
}

impl PaperApp {
    fn check_maintenance(&self) -> Result<(), String> {
        if self.maintenance.is_some()
            || self.import_rx.is_some()
            || !self.lan.jobs.is_empty()
            || self.ai.job.is_some()
            || self.inserting
            || self.searching_online
            || self.open_rx.is_some()
            || self.sources.pending.is_some()
        {
            Err("请等后台导入、传输或编辑任务完成后再操作备份。".into())
        } else {
            Ok(())
        }
    }

    /// Backups and native updates must see the same state as a normal exit.
    pub(super) fn checkpoint_profile(&mut self) -> Result<(), String> {
        self.checkpoint_form()?;
        self.checkpoint_workspace()
    }

    pub(super) fn backup_library(&mut self) -> Result<(), String> {
        self.check_maintenance()?;
        let Some(parent) = rfd::FileDialog::new()
            .set_title(tr(self.language, "backup_folder"))
            .pick_folder()
        else {
            return Ok(());
        };
        self.start_snapshot(parent);
        Ok(())
    }

    pub(super) fn start_snapshot(&mut self, parent: PathBuf) {
        if let Err(error) = self.checkpoint_profile() {
            self.set_notice(NoticeKind::Error, error);
            return;
        }
        let (tx, rx) = mpsc::channel();
        let dir = self.data_dir.clone();
        self.maintenance = Some(Task::Backup(rx));
        self.set_notice(NoticeKind::Info, "正在备份本机文库、托管群组及附件…");
        let community = self.backup_community;
        std::thread::spawn(move || {
            let _ = tx.send(backup::snapshot(&dir, &parent, community));
        });
    }

    pub(super) fn restore_library(&mut self) -> Result<(), String> {
        self.check_maintenance()?;
        let Some(source) = rfd::FileDialog::new()
            .set_title(tr(self.language, "restore_folder"))
            .pick_folder()
        else {
            return Ok(());
        };
        self.start_restore(source);
        Ok(())
    }

    pub(super) fn start_restore(&mut self, source: PathBuf) {
        if let Err(error) = self.checkpoint_profile() {
            self.set_notice(NoticeKind::Error, error);
            return;
        }
        let (tx, rx) = mpsc::channel();
        let dir = self.data_dir.clone();
        self.maintenance = Some(Task::Staging(rx));
        std::thread::spawn(move || {
            let _ = tx.send(backup::stage_restore(&dir, &source));
        });
    }

    fn publish_restore(&mut self, stage: PathBuf) -> Result<(), String> {
        self.lan = lan::Lan::default();
        let (tx, rx) = mpsc::channel();
        let dir = self.data_dir.clone();
        let placeholder = Connection::open_in_memory().map_err(|e| e.to_string())?;
        if stage.join("community.sqlite3").exists() {
            drop(self.community.db.take());
        }
        let previous = std::mem::replace(&mut self.db, placeholder);
        self.maintenance = Some(Task::Installing(rx));
        std::thread::spawn(move || {
            drop(previous);
            let _ = tx.send(backup::install_restore(&dir, &stage));
        });
        Ok(())
    }

    pub(super) fn maintenance_frame(&mut self, ctx: &egui::Context, p: &ThemePalette) -> bool {
        let Some(task) = &self.maintenance else {
            return false;
        };
        let (rx, description) = match task {
            Task::Backup(rx) => (rx, None),
            Task::Staging(rx) => (rx, Some("正在校验数据库并准备附件…")),
            Task::Installing(rx) => (rx, Some("正在替换文库并保留恢复前副本…")),
        };
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Disconnected) => Err("文库维护任务意外结束。".into()),
            Err(mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(80));
                if let Some(description) = description {
                    if ctx.input(|i| i.viewport().close_requested()) {
                        ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                    }
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE.fill(p.canvas))
                        .show(ctx, |ui| {
                            ui.add_space(120.);
                            ui.vertical_centered(|ui| {
                                ui.spinner();
                                ui.label(description);
                            });
                        });
                    return true;
                }
                return false;
            }
        };
        let task = self.maintenance.take();
        match task {
            Some(Task::Backup(_)) => match result {
                Ok(path) => self.set_notice(
                    NoticeKind::Success,
                    format!("文库已备份至 {}", path.display()),
                ),
                Err(e) => self.set_notice(NoticeKind::Error, format!("备份失败：{e}")),
            },
            Some(Task::Staging(_)) => match result.and_then(|path| self.publish_restore(path)) {
                Ok(()) => {
                    ctx.request_repaint();
                    return true;
                }
                Err(e) => self.set_notice(
                    NoticeKind::Error,
                    format!("备份校验失败，当前文库未替换。{e}"),
                ),
            },
            Some(Task::Installing(_)) => match Self::open_library(self.data_dir.clone()) {
                Ok(app) => {
                    *self = app;
                    match result {
                        Ok(old) => self.set_notice(
                            NoticeKind::Success,
                            format!("已完成恢复。原文库保存在 {}", old.display()),
                        ),
                        Err(e) => self.set_notice(NoticeKind::Error, e),
                    }
                }
                Err(e) => self.set_notice(
                    NoticeKind::Error,
                    format!("无法重新打开文库，请检查恢复前的副本。{e}"),
                ),
            },
            None => {}
        }
        false
    }
}
