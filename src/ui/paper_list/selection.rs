use super::*;

impl PaperApp {
    pub(super) fn click_paper(
        &mut self,
        id: i64,
        source: Option<i64>,
        groups: Option<&[ListRow]>,
        keys: egui::Modifiers,
        checkbox: bool,
    ) {
        self.f2_focus_collection = false;
        if self.selection_group != source {
            self.selected_ids.clear();
            self.selection_anchor = None;
            self.selection_group = source;
        }
        let ctrl = keys.command || keys.ctrl;
        if keys.shift {
            // Resolve the anchor by ID in the current sort order, including virtualized rows.
            let ids: Vec<_> = match groups {
                None => self.papers.iter().map(|paper| paper.id).collect(),
                Some(rows) => rows
                    .iter()
                    .filter_map(|row| match row {
                        ListRow::Paper(group, i) if Some(*group) == source => {
                            self.papers.get(*i).map(|p| p.id)
                        }
                        _ => None,
                    })
                    .collect(),
            };
            if let Some(end) = ids.iter().position(|v| *v == id) {
                let start = self
                    .selection_anchor
                    .and_then(|a| ids.iter().position(|v| *v == a))
                    .unwrap_or(end);
                self.selection_anchor = Some(ids[start]);
                if !ctrl {
                    self.selected_ids.clear();
                }
                self.selected_ids
                    .extend(&ids[start.min(end)..=start.max(end)]);
            }
            return;
        }
        if !(checkbox || ctrl) {
            self.selected_ids.clear();
        }
        if !self.selected_ids.insert(id) {
            self.selected_ids.remove(&id);
        }
        self.selection_anchor = Some(id);
    }
}

#[derive(Default)]
pub(super) struct SelectionArea {
    rows: Vec<(egui::Rect, i64, Option<i64>)>,
    controls: Vec<egui::Rect>,
}

#[derive(Clone, Default)]
struct Marquee {
    start: egui::Pos2,
    offset: f32,
    group: Option<i64>,
    prior_group: Option<i64>,
    prior: Arc<HashSet<i64>>,
    keys: egui::Modifiers,
    dragging: bool,
    blank: bool,
}

impl SelectionArea {
    pub(super) fn row(&mut self, rect: egui::Rect, id: i64, source: Option<i64>) {
        self.rows.push((rect, id, source));
    }
    pub(super) fn exclude(&mut self, rect: egui::Rect) {
        self.controls.push(rect);
    }

    pub(super) fn update(
        &self,
        app: &mut PaperApp,
        ui: &mut egui::Ui,
        p: &ThemePalette,
        groups: Option<&[ListRow]>,
        row_height: f32,
        mut scroll: egui::scroll_area::ScrollAreaOutput<()>,
        shortcuts: bool,
    ) {
        let bounds = scroll.inner_rect;
        let token = scroll
            .id
            .with(("marquee", app.selected_collection, app.show_trash));
        let (pressed, down, released, pos, keys, escape) = ui.input(|i| {
            (
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
                i.pointer.primary_released(),
                i.pointer.interact_pos(),
                i.modifiers,
                i.key_pressed(egui::Key::Escape),
            )
        });
        let mut state = ui.data_mut(|d| d.remove_temp::<Marquee>(token));
        if escape && shortcuts {
            if let Some(m) = state {
                app.selected_ids = (*m.prior).clone();
                app.selection_group = m.prior_group;
            } else {
                app.selected_ids.clear();
                app.selection_anchor = None;
            }
            return;
        }
        let Some(pos) = pos else {
            return;
        };
        let offset = scroll.state.offset.y;
        if pressed
            && bounds.contains(pos)
            && ui.rect_contains_pointer(bounds)
            && !self.controls.iter().any(|r| r.contains(pos))
        {
            let on_row = self.rows.iter().find(|r| r.0.contains(pos));
            let nearest = on_row.or_else(|| {
                self.rows.iter().min_by(|a, b| {
                    a.0.distance_sq_to_pos(pos)
                        .total_cmp(&b.0.distance_sq_to_pos(pos))
                })
            });
            state = Some(Marquee {
                start: pos,
                offset,
                group: nearest.map_or(app.selected_collection, |r| r.2),
                prior_group: app.selection_group,
                prior: Arc::new(app.selected_ids.clone()),
                keys,
                dragging: false,
                blank: on_row.is_none(),
            });
        }
        let Some(mut m) = state else {
            return;
        };
        let ctrl = m.keys.command || m.keys.ctrl;
        let start = m.start + egui::vec2(0., m.offset - offset);
        m.dragging |= start.distance(pos) > 5.;
        if m.dragging && (down || released) {
            let rect = egui::Rect::from_two_pos(start, bounds.clamp(pos));
            ui.painter().rect(
                rect.intersect(bounds),
                1.,
                p.primary.gamma_multiply(0.16),
                egui::Stroke::new(1_f32, p.primary),
                egui::StrokeKind::Inside,
            );
            let mut hits: Vec<_> = self
                .rows
                .iter()
                .filter(|r| r.2 == m.group && r.0.intersects(rect))
                .map(|r| r.1)
                .collect();
            // A long drag may extend beyond the virtualized rows in this frame.
            if !bounds.contains(start) {
                let pitch = row_height + ui.spacing().item_spacing.y;
                let a = ((rect.top() - bounds.top() + offset) / pitch).floor() as usize;
                let b = ((rect.bottom() - bounds.top() + offset) / pitch).floor() as usize;
                let n = groups.map_or(app.papers.len(), |rows| rows.len());
                hits = (a..(b + 1).min(n))
                    .filter_map(|i| {
                        let index = match groups {
                            None => i,
                            Some(rows) => match rows[i] {
                                ListRow::Paper(g, j) if Some(g) == m.group => j,
                                _ => return None,
                            },
                        };
                        app.papers.get(index).map(|p| p.id)
                    })
                    .collect();
            }
            // Recompute from the mouse-down snapshot every frame, including when reversing direction.
            let same = m.group == m.prior_group;
            let subtract = same
                && !m.keys.shift
                && !hits.is_empty()
                && hits.iter().all(|id| m.prior.contains(id));
            app.selection_group = m.group;
            app.selected_ids = if same && (ctrl || m.keys.shift || subtract) {
                (*m.prior).clone()
            } else {
                HashSet::new()
            };
            for &id in &hits {
                if subtract || (ctrl && !m.keys.shift && same && m.prior.contains(&id)) {
                    app.selected_ids.remove(&id);
                } else {
                    app.selected_ids.insert(id);
                }
            }
            if released {
                app.selection_anchor = if pos.y >= start.y {
                    hits.last()
                } else {
                    hits.first()
                }
                .copied();
            }
            if down {
                let dy = if pos.y < bounds.top() + 14. {
                    -10.
                } else if pos.y > bounds.bottom() - 14. {
                    10.
                } else {
                    0.
                };
                if dy != 0. {
                    scroll.state.offset.y =
                        (offset + dy).clamp(0., (scroll.content_size.y - bounds.height()).max(0.));
                    scroll.state.store(ui.ctx(), scroll.id);
                }
            }
            ui.ctx().request_repaint();
        } else if released && m.blank && !ctrl && !m.keys.shift {
            app.selected_ids.clear();
            app.selection_anchor = None;
        }
        if down {
            ui.data_mut(|d| d.insert_temp(token, m));
        }
    }
}
