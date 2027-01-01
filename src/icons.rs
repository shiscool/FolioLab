use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Stroke, Vec2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Icon {
    Logo,
    Locate,
    Disclosure { open: bool },
    Group,
    Sparkles,
    Download,
    Upload,
    PanelLeft { open: bool },
    PanelRight { open: bool },
    Search,
    Settings,
    Library,
    Clock,
    Bookmark,
    BookOpen,
    CheckCircle,
    Copy,
    Trash,
    Folder,
    Plus,
    Sun,
    Moon,
    Quote,
    FileText,
    Globe,
    ShieldCheck,
    MessageSquare,
    Undo,
    Redo,
    FolderPlus,
    Scissors,
    Heart,
    Bell,
    Star,
    Smile,
    Image,
    User,
    Send,
    Edit,
    Link,
    RoleTeacher,
    RoleStudent,
    RoleAlumni,
    Flame,
    Pin,
    ArrowLeft,
    ChevronRight,
}

/// Paint a crisp, anti-aliased Lucide-style vector icon inside `rect`.
pub(crate) fn paint_icon(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    let c = rect.center();
    let s = rect.width().min(rect.height());
    let stroke = Stroke::new((s * 0.095).clamp(1.25, 1.8), color);
    let thin = Stroke::new((s * 0.08).clamp(1.1, 1.5), color);

    match icon {
        Icon::Locate => {
            painter.circle_stroke(c, s * 0.34, stroke);
            painter.circle_filled(c, s * 0.105, color);
            for axis in [Vec2::X, Vec2::Y, -Vec2::X, -Vec2::Y] {
                painter.line_segment([c + axis * s * 0.29, c + axis * s * 0.48], stroke);
            }
        }
        Icon::Disclosure { open } => {
            let (x, y) = if open {
                (Vec2::X, Vec2::Y)
            } else {
                (Vec2::Y, Vec2::X)
            };
            painter.line_segment([c - x * s * 0.26 - y * s * 0.13, c + y * s * 0.13], stroke);
            painter.line_segment([c + y * s * 0.13, c + x * s * 0.26 - y * s * 0.13], stroke);
        }
        Icon::Sparkles => {
            for (pt, sz) in [
                (c + egui::vec2(-0.1 * s, 0.09 * s), 0.34 * s),
                (c + egui::vec2(0.29 * s, -0.28 * s), 0.14 * s),
            ] {
                let pts: Vec<_> = [
                    (0., -1.),
                    (0.3, -0.3),
                    (1., 0.),
                    (0.3, 0.3),
                    (0., 1.),
                    (-0.3, 0.3),
                    (-1., 0.),
                    (-0.3, -0.3),
                ]
                .into_iter()
                .map(|(x, y)| pt + egui::vec2(x * sz, y * sz))
                .collect();
                painter.add(egui::Shape::closed_line(pts, thin));
            }
        }
        Icon::Group => {
            let v = |x: f32, y: f32| c + egui::vec2(x * s, y * s);
            painter.circle_stroke(v(-0.1, -0.2), s * 0.17, stroke);
            painter.add(egui::Shape::line(
                vec![
                    v(-0.43, 0.37),
                    v(-0.41, 0.22),
                    v(-0.28, 0.11),
                    v(0.08, 0.11),
                    v(0.21, 0.22),
                    v(0.23, 0.37),
                ],
                stroke,
            ));
            painter.add(egui::Shape::line(
                vec![v(0.17, -0.36), v(0.3, -0.3), v(0.32, -0.16), v(0.23, -0.05)],
                thin,
            ));
            painter.line_segment([v(0.31, 0.11), v(0.44, 0.29)], thin);
        }
        Icon::Download | Icon::Upload => {
            let d = if matches!(icon, Icon::Download) {
                1.0
            } else {
                -1.0
            };
            let v = |x: f32, y: f32| c + egui::vec2(x * s, y * s);
            painter.line_segment([v(0., -0.12 - 0.3 * d), v(0., -0.12 + 0.3 * d)], stroke);
            painter.add(egui::Shape::line(
                vec![
                    v(-0.22, -0.12 + 0.08 * d),
                    v(0., -0.12 + 0.3 * d),
                    v(0.22, -0.12 + 0.08 * d),
                ],
                stroke,
            ));
            painter.add(egui::Shape::line(
                vec![v(-0.39, 0.17), v(-0.39, 0.41), v(0.39, 0.41), v(0.39, 0.17)],
                stroke,
            ));
        }
        Icon::Logo => {
            // Warm open-book / archival vault mark
            let w = s * 0.44;
            let h = s * 0.36;
            let left_pts = vec![
                Pos2::new(c.x, c.y - h * 0.55),
                Pos2::new(c.x - w, c.y - h * 0.85),
                Pos2::new(c.x - w, c.y + h * 0.65),
                Pos2::new(c.x, c.y + h * 0.95),
            ];
            let right_pts = vec![
                Pos2::new(c.x, c.y - h * 0.55),
                Pos2::new(c.x + w, c.y - h * 0.85),
                Pos2::new(c.x + w, c.y + h * 0.65),
                Pos2::new(c.x, c.y + h * 0.95),
            ];
            painter.add(egui::Shape::line(left_pts, stroke));
            painter.add(egui::Shape::line(right_pts, stroke));
            painter.line_segment(
                [
                    Pos2::new(c.x, c.y - h * 0.55),
                    Pos2::new(c.x, c.y + h * 0.95),
                ],
                stroke,
            );
        }
        Icon::PanelLeft { open } => {
            // Exact Antigravity / macOS sidebar toggle icon
            let box_rect = Rect::from_center_size(c, Vec2::new(s * 0.84, s * 0.72));
            let r = CornerRadius::same((s * 0.14).round() as u8);
            painter.rect_stroke(box_rect, r, stroke, egui::StrokeKind::Middle);
            let split_x = box_rect.left() + box_rect.width() * 0.34;
            if open {
                let left_fill =
                    Rect::from_min_max(box_rect.min, Pos2::new(split_x, box_rect.max.y));
                painter.rect_filled(
                    left_fill,
                    CornerRadius {
                        nw: r.nw,
                        sw: r.sw,
                        ne: 0,
                        se: 0,
                    },
                    color,
                );
            } else {
                painter.line_segment(
                    [
                        Pos2::new(split_x, box_rect.top()),
                        Pos2::new(split_x, box_rect.bottom()),
                    ],
                    stroke,
                );
            }
        }
        Icon::PanelRight { open } => {
            let box_rect = Rect::from_center_size(c, Vec2::new(s * 0.84, s * 0.72));
            let r = CornerRadius::same((s * 0.14).round() as u8);
            painter.rect_stroke(box_rect, r, stroke, egui::StrokeKind::Middle);
            let split_x = box_rect.right() - box_rect.width() * 0.34;
            if open {
                let right_fill =
                    Rect::from_min_max(Pos2::new(split_x, box_rect.top()), box_rect.max);
                painter.rect_filled(
                    right_fill,
                    CornerRadius {
                        nw: 0,
                        sw: 0,
                        ne: r.ne,
                        se: r.se,
                    },
                    color,
                );
            } else {
                painter.line_segment(
                    [
                        Pos2::new(split_x, box_rect.top()),
                        Pos2::new(split_x, box_rect.bottom()),
                    ],
                    stroke,
                );
            }
        }
        Icon::Search => {
            let lens_c = Pos2::new(c.x - s * 0.08, c.y - s * 0.08);
            let r = s * 0.27;
            painter.circle_stroke(lens_c, r, stroke);
            let handle_start = Pos2::new(lens_c.x + r * 0.72, lens_c.y + r * 0.72);
            let handle_end = Pos2::new(c.x + s * 0.36, c.y + s * 0.36);
            painter.line_segment([handle_start, handle_end], stroke);
        }
        Icon::Settings => {
            // Crisp 8-tooth gear icon matching Antigravity's settings icon
            let inner_r = s * 0.13;
            let mid_r = s * 0.27;
            let outer_r = s * 0.39;
            painter.circle_filled(c, inner_r, color);
            painter.circle_stroke(c, mid_r, stroke);
            for i in 0..8 {
                let angle = (i as f32) * std::f32::consts::FRAC_PI_4;
                let (sin, cos) = angle.sin_cos();
                let p0 = Pos2::new(c.x + cos * (mid_r - 0.5), c.y + sin * (mid_r - 0.5));
                let p1 = Pos2::new(c.x + cos * outer_r, c.y + sin * outer_r);
                painter.line_segment([p0, p1], Stroke::new((s * 0.12).clamp(1.6, 2.3), color));
            }
        }
        Icon::Library => {
            // 3 vertical books on shelf
            let top = c.y - s * 0.34;
            let bot = c.y + s * 0.34;
            let x1 = c.x - s * 0.28;
            let x2 = c.x - s * 0.05;
            let x3 = c.x + s * 0.16;
            painter.line_segment([Pos2::new(x1, top), Pos2::new(x1, bot)], stroke);
            painter.line_segment([Pos2::new(x2, top + s * 0.08), Pos2::new(x2, bot)], stroke);
            painter.line_segment(
                [Pos2::new(x3, top + s * 0.04), Pos2::new(x3 + s * 0.14, bot)],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(c.x - s * 0.36, bot),
                    Pos2::new(c.x + s * 0.36, bot),
                ],
                thin,
            );
        }
        Icon::Clock => {
            let r = s * 0.36;
            painter.circle_stroke(c, r, stroke);
            painter.line_segment([c, Pos2::new(c.x, c.y - r * 0.58)], stroke);
            painter.line_segment([c, Pos2::new(c.x + r * 0.45, c.y + r * 0.22)], stroke);
        }
        Icon::Bookmark => {
            let w = s * 0.27;
            let h = s * 0.36;
            let pts = vec![
                Pos2::new(c.x - w, c.y - h),
                Pos2::new(c.x + w, c.y - h),
                Pos2::new(c.x + w, c.y + h),
                Pos2::new(c.x, c.y + h * 0.35),
                Pos2::new(c.x - w, c.y + h),
                Pos2::new(c.x - w, c.y - h),
            ];
            painter.add(egui::Shape::line(pts, stroke));
        }
        Icon::BookOpen => {
            let w = s * 0.38;
            let h = s * 0.28;
            painter.add(egui::Shape::line(
                vec![
                    Pos2::new(c.x, c.y - h * 0.5),
                    Pos2::new(c.x - w, c.y - h * 0.8),
                    Pos2::new(c.x - w, c.y + h * 0.7),
                    Pos2::new(c.x, c.y + h),
                    Pos2::new(c.x + w, c.y + h * 0.7),
                    Pos2::new(c.x + w, c.y - h * 0.8),
                    Pos2::new(c.x, c.y - h * 0.5),
                ],
                stroke,
            ));
            painter.line_segment(
                [Pos2::new(c.x, c.y - h * 0.5), Pos2::new(c.x, c.y + h)],
                thin,
            );
        }
        Icon::CheckCircle => {
            let r = s * 0.36;
            painter.circle_stroke(c, r, stroke);
            let pts = vec![
                Pos2::new(c.x - r * 0.45, c.y + r * 0.02),
                Pos2::new(c.x - r * 0.10, c.y + r * 0.36),
                Pos2::new(c.x + r * 0.46, c.y - r * 0.30),
            ];
            painter.add(egui::Shape::line(pts, stroke));
        }
        Icon::Copy => {
            let back = Rect::from_center_size(
                Pos2::new(c.x - s * 0.10, c.y - s * 0.10),
                Vec2::splat(s * 0.48),
            );
            let front = Rect::from_center_size(
                Pos2::new(c.x + s * 0.10, c.y + s * 0.10),
                Vec2::splat(s * 0.48),
            );
            let r = CornerRadius::same(2);
            painter.rect_stroke(back, r, thin, egui::StrokeKind::Middle);
            painter.rect_stroke(front, r, stroke, egui::StrokeKind::Middle);
        }
        Icon::Trash => {
            let top = c.y - s * 0.24;
            let bot = c.y + s * 0.36;
            painter.line_segment(
                [
                    Pos2::new(c.x - s * 0.34, top),
                    Pos2::new(c.x + s * 0.34, top),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(c.x - s * 0.14, top - s * 0.12),
                    Pos2::new(c.x + s * 0.14, top - s * 0.12),
                ],
                stroke,
            );
            let body = Rect::from_min_max(
                Pos2::new(c.x - s * 0.24, top),
                Pos2::new(c.x + s * 0.24, bot),
            );
            painter.rect_stroke(
                body,
                CornerRadius::same(2),
                stroke,
                egui::StrokeKind::Middle,
            );
            painter.line_segment(
                [
                    Pos2::new(c.x - s * 0.08, top + s * 0.14),
                    Pos2::new(c.x - s * 0.08, bot - s * 0.10),
                ],
                thin,
            );
            painter.line_segment(
                [
                    Pos2::new(c.x + s * 0.08, top + s * 0.14),
                    Pos2::new(c.x + s * 0.08, bot - s * 0.10),
                ],
                thin,
            );
        }
        Icon::Folder => {
            let l = c.x - s * 0.36;
            let r = c.x + s * 0.36;
            let t = c.y - s * 0.28;
            let b = c.y + s * 0.30;
            let pts = vec![
                Pos2::new(l, t),
                Pos2::new(l + s * 0.26, t),
                Pos2::new(l + s * 0.34, t + s * 0.11),
                Pos2::new(r, t + s * 0.11),
                Pos2::new(r, b),
                Pos2::new(l, b),
                Pos2::new(l, t),
            ];
            painter.add(egui::Shape::line(pts, stroke));
        }
        Icon::Plus => {
            let d = s * 0.30;
            painter.line_segment([Pos2::new(c.x - d, c.y), Pos2::new(c.x + d, c.y)], stroke);
            painter.line_segment([Pos2::new(c.x, c.y - d), Pos2::new(c.x, c.y + d)], stroke);
        }
        Icon::Sun => {
            let r = s * 0.19;
            painter.circle_stroke(c, r, stroke);
            for i in 0..8 {
                let angle = (i as f32) * std::f32::consts::FRAC_PI_4;
                let (sin, cos) = angle.sin_cos();
                let p0 = Pos2::new(c.x + cos * (r + s * 0.08), c.y + sin * (r + s * 0.08));
                let p1 = Pos2::new(c.x + cos * (s * 0.40), c.y + sin * (s * 0.40));
                painter.line_segment([p0, p1], thin);
            }
        }
        Icon::Moon => {
            // Crescent moon using polyline arc
            let r = s * 0.33;
            let mut pts = Vec::new();
            for i in 0..=14 {
                let t = -0.35 + (i as f32 / 14.0) * 1.45 * std::f32::consts::PI;
                pts.push(Pos2::new(c.x + t.cos() * r, c.y + t.sin() * r));
            }
            painter.add(egui::Shape::line(pts, stroke));
            let inner = Pos2::new(c.x + r * 0.32, c.y - r * 0.25);
            painter.circle_stroke(inner, r * 0.04, thin);
        }
        Icon::Quote => {
            // Crisp academic citation brackets `[≡]` — unmistakably a citation icon, not punctuation
            let l = c.x - s * 0.34;
            let r = c.x + s * 0.34;
            let t = c.y - s * 0.34;
            let b = c.y + s * 0.34;
            let hook = s * 0.14;
            // Left bracket `[`
            painter.add(egui::Shape::line(
                vec![
                    Pos2::new(l + hook, t),
                    Pos2::new(l, t),
                    Pos2::new(l, b),
                    Pos2::new(l + hook, b),
                ],
                stroke,
            ));
            // Right bracket `]`
            painter.add(egui::Shape::line(
                vec![
                    Pos2::new(r - hook, t),
                    Pos2::new(r, t),
                    Pos2::new(r, b),
                    Pos2::new(r - hook, b),
                ],
                stroke,
            ));
            // Centered reference bar `1` / citation lines inside brackets
            painter.line_segment(
                [
                    Pos2::new(c.x, c.y - s * 0.18),
                    Pos2::new(c.x, c.y + s * 0.18),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(c.x - s * 0.08, c.y - s * 0.11),
                    Pos2::new(c.x, c.y - s * 0.18),
                ],
                thin,
            );
            painter.line_segment(
                [
                    Pos2::new(c.x - s * 0.08, c.y + s * 0.18),
                    Pos2::new(c.x + s * 0.09, c.y + s * 0.18),
                ],
                thin,
            );
        }
        Icon::FileText => {
            let r = Rect::from_center_size(c, Vec2::new(s * 0.64, s * 0.78));
            painter.rect_stroke(r, CornerRadius::same(2), stroke, egui::StrokeKind::Middle);
            for dy in [-0.14, 0.03, 0.20] {
                let x1 = if dy > 0.15 {
                    r.right() - s * 0.22
                } else {
                    r.right() - s * 0.13
                };
                painter.line_segment(
                    [
                        Pos2::new(r.left() + s * 0.13, c.y + s * dy),
                        Pos2::new(x1, c.y + s * dy),
                    ],
                    thin,
                );
            }
        }
        Icon::Globe => {
            let r = s * 0.41;
            painter.circle_stroke(c, r, stroke);
            painter.line_segment([Pos2::new(c.x - r, c.y), Pos2::new(c.x + r, c.y)], thin);
            painter.line_segment([Pos2::new(c.x, c.y - r), Pos2::new(c.x, c.y + r)], thin);
            let pts_l: Vec<Pos2> = (-4..=4)
                .map(|i| {
                    let t = i as f32 / 4.0;
                    let y = c.y + t * r * 0.92;
                    let x = c.x - (1.0 - t * t).max(0.0).sqrt() * r * 0.48;
                    Pos2::new(x, y)
                })
                .collect();
            let pts_r: Vec<Pos2> = (-4..=4)
                .map(|i| {
                    let t = i as f32 / 4.0;
                    let y = c.y + t * r * 0.92;
                    let x = c.x + (1.0 - t * t).max(0.0).sqrt() * r * 0.48;
                    Pos2::new(x, y)
                })
                .collect();
            painter.add(egui::Shape::line(pts_l, thin));
            painter.add(egui::Shape::line(pts_r, thin));
        }
        Icon::ShieldCheck => {
            let v = |x: f32, y: f32| c + Vec2::new(x * s, y * s);
            painter.add(egui::Shape::closed_line(
                vec![
                    v(0.0, -0.44),
                    v(0.36, -0.28),
                    v(0.34, 0.08),
                    v(0.0, 0.44),
                    v(-0.34, 0.08),
                    v(-0.36, -0.28),
                ],
                stroke,
            ));
            painter.add(egui::Shape::line(
                vec![v(-0.15, 0.02), v(-0.03, 0.14), v(0.18, -0.11)],
                stroke,
            ));
        }
        Icon::MessageSquare => {
            let v = |x: f32, y: f32| c + Vec2::new(x * s, y * s);
            painter.add(egui::Shape::closed_line(
                vec![
                    v(-0.40, -0.34),
                    v(0.40, -0.34),
                    v(0.40, 0.22),
                    v(-0.08, 0.22),
                    v(-0.30, 0.42),
                    v(-0.30, 0.22),
                    v(-0.40, 0.22),
                ],
                stroke,
            ));
            painter.line_segment([v(-0.20, -0.10), v(0.20, -0.10)], thin);
            painter.line_segment([v(-0.20, 0.06), v(0.08, 0.06)], thin);
        }
        Icon::Undo => {
            let v = |x: f32, y: f32| c + Vec2::new(x * s, y * s);
            painter.add(egui::Shape::line(
                vec![v(-0.14, -0.30), v(-0.36, -0.08), v(-0.14, 0.14)],
                stroke,
            ));
            painter.add(egui::Shape::line(
                vec![
                    v(-0.34, -0.08),
                    v(0.14, -0.08),
                    v(0.32, 0.02),
                    v(0.34, 0.20),
                    v(0.16, 0.32),
                    v(-0.08, 0.32),
                ],
                stroke,
            ));
        }
        Icon::Redo => {
            let v = |x: f32, y: f32| c + Vec2::new(x * s, y * s);
            painter.add(egui::Shape::line(
                vec![v(0.14, -0.30), v(0.36, -0.08), v(0.14, 0.14)],
                stroke,
            ));
            painter.add(egui::Shape::line(
                vec![
                    v(0.34, -0.08),
                    v(-0.14, -0.08),
                    v(-0.32, 0.02),
                    v(-0.34, 0.20),
                    v(-0.16, 0.32),
                    v(0.08, 0.32),
                ],
                stroke,
            ));
        }
        Icon::FolderPlus => {
            let v = |x: f32, y: f32| c + Vec2::new(x * s, y * s);
            painter.add(egui::Shape::closed_line(
                vec![
                    v(-0.42, -0.30),
                    v(-0.12, -0.30),
                    v(-0.02, -0.18),
                    v(0.42, -0.18),
                    v(0.42, 0.34),
                    v(-0.42, 0.34),
                ],
                stroke,
            ));
            painter.line_segment([v(0.0, -0.04), v(0.0, 0.20)], thin);
            painter.line_segment([v(-0.12, 0.08), v(0.12, 0.08)], thin);
        }
        Icon::Scissors => {
            let v = |x: f32, y: f32| c + Vec2::new(x * s, y * s);
            painter.circle_stroke(v(-0.24, -0.22), s * 0.13, stroke);
            painter.circle_stroke(v(-0.24, 0.22), s * 0.13, stroke);
            painter.line_segment([v(-0.12, -0.14), v(0.36, 0.26)], stroke);
            painter.line_segment([v(-0.12, 0.14), v(0.36, -0.26)], stroke);
        }
        Icon::Heart => {
            // Classic upright plump heart (two symmetric circular top lobes + smooth curved bottom tip)
            let mut pts = Vec::with_capacity(34);
            let r = 0.215 * s;
            let left_c = c + Vec2::new(-0.185 * s, -0.115 * s);
            let right_c = c + Vec2::new(0.185 * s, -0.115 * s);
            // Bottom tip
            pts.push(c + Vec2::new(0.0, 0.36 * s));
            // Left lower cheek -> left lobe top -> center cleft
            for i in 0..=10 {
                let a = std::f32::consts::FRAC_PI_4 * 3.0 + (i as f32 / 10.0) * (std::f32::consts::PI * 1.15);
                pts.push(left_c + Vec2::new(a.cos() * r, a.sin() * r));
            }
            pts.push(c + Vec2::new(0.0, -0.16 * s));
            // Center cleft -> right lobe top -> right lower cheek
            for i in 0..=10 {
                let a = std::f32::consts::PI * 1.10 + (i as f32 / 10.0) * (std::f32::consts::PI * 1.15);
                pts.push(right_c + Vec2::new(a.cos() * r, a.sin() * r));
            }
            painter.add(egui::Shape::closed_line(pts, stroke));
        }
        Icon::Bell => {
            let v = |x: f32, y: f32| c + Vec2::new(x * s, y * s);
            painter.add(egui::Shape::line(
                vec![
                    v(-0.34, 0.22),
                    v(-0.26, 0.10),
                    v(-0.26, -0.10),
                    v(-0.14, -0.30),
                    v(0.0, -0.34),
                    v(0.14, -0.30),
                    v(0.26, -0.10),
                    v(0.26, 0.10),
                    v(0.34, 0.22),
                    v(-0.34, 0.22),
                ],
                stroke,
            ));
            painter.line_segment([v(-0.10, 0.34), v(0.10, 0.34)], stroke);
        }
        Icon::Star => {
            let mut pts = Vec::with_capacity(10);
            for i in 0..10 {
                let angle = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
                let r = if i % 2 == 0 { s * 0.42 } else { s * 0.19 };
                pts.push(c + Vec2::new(angle.cos() * r, angle.sin() * r));
            }
            painter.add(egui::Shape::closed_line(pts, stroke));
        }
        Icon::Smile => {
            painter.circle_stroke(c, s * 0.40, stroke);
            painter.circle_filled(c + Vec2::new(-0.14 * s, -0.09 * s), s * 0.055, color);
            painter.circle_filled(c + Vec2::new(0.14 * s, -0.09 * s), s * 0.055, color);
            painter.add(egui::Shape::line(
                vec![
                    c + Vec2::new(-0.18 * s, 0.09 * s),
                    c + Vec2::new(-0.08 * s, 0.19 * s),
                    c + Vec2::new(0.08 * s, 0.19 * s),
                    c + Vec2::new(0.18 * s, 0.09 * s),
                ],
                thin,
            ));
        }
        Icon::Image => {
            let r = Rect::from_center_size(c, Vec2::new(s * 0.78, s * 0.66));
            painter.rect_stroke(r, CornerRadius::same(2), stroke, egui::StrokeKind::Middle);
            painter.circle_filled(
                Pos2::new(r.left() + r.width() * 0.30, r.top() + r.height() * 0.32),
                s * 0.065,
                color,
            );
            painter.add(egui::Shape::line(
                vec![
                    Pos2::new(r.left() + s * 0.08, r.bottom() - s * 0.08),
                    Pos2::new(r.left() + r.width() * 0.38, r.top() + r.height() * 0.56),
                    Pos2::new(r.left() + r.width() * 0.56, r.top() + r.height() * 0.72),
                    Pos2::new(r.left() + r.width() * 0.74, r.top() + r.height() * 0.44),
                    Pos2::new(r.right() - s * 0.08, r.bottom() - s * 0.08),
                ],
                thin,
            ));
        }
        Icon::User => {
            let v = |x: f32, y: f32| c + Vec2::new(x * s, y * s);
            painter.circle_stroke(v(0.0, -0.18), s * 0.18, stroke);
            painter.add(egui::Shape::line(
                vec![
                    v(-0.34, 0.38),
                    v(-0.30, 0.20),
                    v(-0.16, 0.10),
                    v(0.16, 0.10),
                    v(0.30, 0.20),
                    v(0.34, 0.38),
                ],
                stroke,
            ));
        }
        Icon::Send => {
            let v = |x: f32, y: f32| c + Vec2::new(x * s, y * s);
            painter.add(egui::Shape::closed_line(
                vec![v(-0.38, -0.32), v(0.42, 0.0), v(-0.38, 0.32), v(-0.20, 0.0)],
                stroke,
            ));
        }
        Icon::Pin => {
            let v = |x: f32, y: f32| c + Vec2::new(x * s, y * s);
            // Tilted pushpin: head bar, tapered body, shoulder flange, and pin needle
            painter.line_segment([v(0.06, -0.38), v(0.38, -0.06)], stroke);
            painter.line_segment([v(0.14, -0.30), v(-0.10, -0.06)], stroke);
            painter.line_segment([v(0.30, -0.14), v(0.06, 0.10)], stroke);
            painter.line_segment([v(-0.22, -0.14), v(0.14, 0.22)], stroke);
            painter.line_segment([v(-0.04, 0.04), v(-0.36, 0.36)], stroke);
        }
        Icon::Edit => {
            let v = |x: f32, y: f32| c + Vec2::new(x * s, y * s);
            painter.add(egui::Shape::closed_line(
                vec![
                    v(-0.34, 0.36),
                    v(-0.30, 0.12),
                    v(0.16, -0.34),
                    v(0.34, -0.16),
                    v(-0.12, 0.30),
                ],
                stroke,
            ));
        }
        Icon::Link => {
            let v = |x: f32, y: f32| c + Vec2::new(x * s, y * s);
            painter.add(egui::Shape::line(
                vec![
                    v(-0.06, -0.18),
                    v(0.10, -0.34),
                    v(0.28, -0.34),
                    v(0.36, -0.20),
                    v(0.36, -0.06),
                    v(0.18, 0.12),
                ],
                stroke,
            ));
            painter.add(egui::Shape::line(
                vec![
                    v(0.06, 0.18),
                    v(-0.10, 0.34),
                    v(-0.28, 0.34),
                    v(-0.36, 0.20),
                    v(-0.36, 0.06),
                    v(-0.18, -0.12),
                ],
                stroke,
            ));
            painter.line_segment([v(-0.14, 0.14), v(0.14, -0.14)], thin);
        }
        Icon::RoleTeacher => {
            // Academic mortarboard / lectern badge for Teacher (老师)
            let v = |x: f32, y: f32| c + Vec2::new(x * s, y * s);
            painter.add(egui::Shape::closed_line(
                vec![v(0.0, -0.34), v(0.42, -0.10), v(0.0, 0.14), v(-0.42, -0.10)],
                stroke,
            ));
            painter.add(egui::Shape::line(
                vec![v(-0.24, 0.04), v(-0.24, 0.28), v(0.0, 0.38), v(0.24, 0.28), v(0.24, 0.04)],
                thin,
            ));
            painter.line_segment([v(0.38, -0.06), v(0.38, 0.24)], thin);
        }
        Icon::RoleStudent => {
            let v = |x: f32, y: f32| c + Vec2::new(x * s, y * s);
            painter.circle_stroke(v(0.0, -0.20), s * 0.15, stroke);
            painter.add(egui::Shape::line(
                vec![v(-0.32, 0.34), v(-0.30, 0.23), v(-0.19, 0.10),
                     v(0.0, 0.06), v(0.19, 0.10), v(0.30, 0.23), v(0.32, 0.34)],
                stroke,
            ));
        }
        Icon::RoleAlumni => {
            // Ribbon medal badge for Alumni (校友)
            let v = |x: f32, y: f32| c + Vec2::new(x * s, y * s);
            painter.circle_stroke(v(0.0, -0.12), s * 0.24, stroke);
            painter.add(egui::Shape::line(
                vec![v(-0.14, 0.09), v(-0.22, 0.40), v(0.0, 0.28), v(0.22, 0.40), v(0.14, 0.09)],
                thin,
            ));
        }
        Icon::Flame => {
            // Urgent flame badge for 加急 blogs
            let v = |x: f32, y: f32| c + Vec2::new(x * s, y * s);
            painter.add(egui::Shape::closed_line(
                vec![
                    v(0.04, -0.40),
                    v(0.24, -0.14),
                    v(0.30, 0.10),
                    v(0.18, 0.34),
                    v(0.0, 0.40),
                    v(-0.22, 0.32),
                    v(-0.30, 0.08),
                    v(-0.14, -0.16),
                    v(-0.06, -0.02),
                ],
                stroke,
            ));
        }
        Icon::ArrowLeft => {
            let v = |x: f32, y: f32| c + Vec2::new(x * s, y * s);
            painter.line_segment([v(0.34, 0.0), v(-0.32, 0.0)], stroke);
            painter.add(egui::Shape::line(
                vec![v(-0.04, -0.28), v(-0.34, 0.0), v(-0.04, 0.28)],
                stroke,
            ));
        }
        Icon::ChevronRight => {
            let v = |x: f32, y: f32| c + Vec2::new(x * s, y * s);
            painter.add(egui::Shape::line(
                vec![v(-0.14, -0.28), v(0.18, 0.0), v(-0.14, 0.28)],
                stroke,
            ));
        }
    }
}

/// Clean icon-only ghost button (like Antigravity's top toolbar icons in 图2 & 图3).
pub(crate) fn icon_button(
    ui: &mut egui::Ui,
    icon: Icon,
    color: Color32,
    hover_bg: Color32,
    active_bg: Option<Color32>,
    size: f32,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let bg = if let Some(abg) = active_bg {
            abg
        } else if response.hovered() {
            hover_bg
        } else {
            Color32::TRANSPARENT
        };
        if bg != Color32::TRANSPARENT {
            ui.painter().rect_filled(rect, CornerRadius::same(7), bg);
        }
        let icon_rect = Rect::from_center_size(rect.center(), Vec2::splat(size * 0.62));
        paint_icon(ui.painter(), icon_rect, icon, color);
    }
    response
}

/// Unified icon toggle button state:
/// - inactive: transparent background, muted icon
/// - hover: card background, ink icon
/// - selected: white/card background, primary icon + 1px primary outline
pub(crate) fn icon_button_state(
    ui: &mut egui::Ui,
    p: &crate::theme::ThemePalette,
    icon: Icon,
    selected: bool,
    size: f32,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let bg = if selected {
            p.surface_card
        } else if response.hovered() {
            p.surface_card
        } else {
            Color32::TRANSPARENT
        };
        if bg != Color32::TRANSPARENT {
            ui.painter()
                .rect_filled(rect, CornerRadius::same(7), bg);
        }
        if selected {
            ui.painter().rect_stroke(
                rect,
                CornerRadius::same(7),
                Stroke::new(1.0_f32, p.primary),
                egui::StrokeKind::Inside,
            );
        }
        let icon_rect = Rect::from_center_size(rect.center(), Vec2::splat(size * 0.62));
        paint_icon(
            ui.painter(),
            icon_rect,
            icon,
            if selected {
                p.primary
            } else if response.hovered() {
                p.ink
            } else {
                p.muted
            },
        );
    }
    response
}
