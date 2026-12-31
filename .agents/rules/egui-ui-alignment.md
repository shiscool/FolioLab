---
trigger: always_on
description: FolioLab egui UI pixel alignment, multi-window visual consistency, context menu safety, and workflow confirmation rules.
---

# FolioLab UI 与协作工程强约束规则

每次修改或新增 FolioLab 的任何 UI 面板、弹窗、工具栏或独立窗口，**必须严格遵守以下 5 条铁律**，违背任何一条均视为未完成：

## 1. 同行控件像素级严格居中对齐（彻底杜绝按钮/下拉框错位）
- **禁止**在垂直容器内使用 `ui.horizontal_centered(|ui| ...)`（它会纵向占满全部剩余高度，把后续内容挤出屏幕）。
- **必须**使用 `crate::theme::row_centered(ui, height, |ui| { ... })`（标准行高 `28.0`，紧凑行高 `24.0`）。
- **禁止在水平工具栏/筛选行中使用原生 `egui::ComboBox`**：`egui::ComboBox` 内部自带顶对齐包装与额外内边距，会导致下拉框永远比同行的标签/按钮下沉 3~4px！凡位于工具栏、筛选栏、表单横排的下拉选择框，**必须使用 `crate::theme::aligned_dropdown`（严格 `28.0px` 定高自绘按钮 + `popup_below_widget`）**，保证与同行所有控件中轴线 0px 偏差。
- 右对齐操作栏必须置于 `Layout::right_to_left(Align::Center)` 中，并在其左侧控件预留宽度或使用自适应截断，确保窗口缩窄时永不裁剪按钮。

## 2. 所有新开发 / 独立窗口必须与主窗口 100% 视觉风格统一（含防黑线与防闪烁铁律）
- 凡是独立 OS 窗口（`ViewportBuilder` / `show_viewport_immediate`），**必须与主窗口共用同一套视觉外壳与设计系统**：
  1. **无边框一体顶栏**：使用 `.with_decorations(false)` + `crate::theme::titlebar_drag_behavior` + `crate::theme::window_controls` + `crate::theme::handle_window_resize_edges`，禁止出现系统默认白色标题栏。
  2. **主题与浅色模式一致**：必须使用 `apply_theme_with_accent` 与 `ThemePalette`，禁止给面板加突兀黑边（浅色模式下使用 `Stroke::NONE` + 细腻 `p.hairline` 分隔线）。
  3. **壁纸与磨砂玻璃引擎统一**：独立窗口必须接入 `WallpaperEngine`（纯净 / 极光粒子 / 静谧星尘 / 本地壁纸 + 透明度控制 + `for_wallpaper` 磨砂玻璃配色），保持与主窗口一致的视觉质感。
  4. **设置与弹窗组件统一**：设置界面优先复用主窗口居中圆角双栏设置模态窗（`settings_modal_card`）的卡片与分栏规范，不另造风格割裂的页面；禁止重复在顶栏与侧栏同时放两个设置入口。
- **防独立窗口黑线缝隙（高频回归根因与解法）**：
  - **问题根因**：`eframe` 子视口默认底层清屏色为纯黑（`Color32::BLACK`）；若顶栏 `TopBottomPanel` 与内容区 `CentralPanel` 之间存在 1px 舍入间隙、或未在 `LayerId::background()` 预先填充 `cp.canvas`，顶部标题栏下方就会露出一整条突兀黑线！
  - **参考解法（如有更优方案可替代）**：每个独立视口进入闭包后，先在 `LayerId::background()` 全屏填充 `cp.canvas`（开启壁纸时直接将壁纸整屏绘制在背景层），顶栏 `TopBottomPanel` 与内容区 `CentralPanel` 统一使用 `Frame::NONE.fill(Color32::TRANSPARENT)` 且 `.show_separator_line(false)`，避免面板间拼接产生黑线或白线缝隙。
- **防独立窗口打开闪烁与抖动（高频回归根因与解法）**：
  - **问题根因**：(a) 每帧无条件调用 `apply_theme_with_accent(child, ...)` 会每帧覆写 `egui::Visuals` 触发全量重排重绘；(b) 每帧把 `outer_rect`/`inner_rect` 回写进 `ViewportBuilder` 或每帧改变动态标题会触发 Windows DPI 震荡与重绘闪烁。
  - **参考解法（如有更优方案可替代）**：(a) 每个独立视口在 `child.data` 中按视口缓存 `applied_theme: Option<(bool, AccentPreset)>`，仅在主题变化时调用一次 `apply_theme_with_accent`；(b) 仅在窗口从关闭变为打开时传一次静态位置/尺寸快照（首次默认相对父窗口居中，后续记住上次关闭位置），禁止每帧回写。

## 3. 分栏堆叠、右键子菜单、卡片等高、全宽滚动与状态条边界
- 任何 `ui.horizontal` / `ui.horizontal_top` 下的 `allocate_ui` 或 `ScrollArea::vertical`，内部**必须显式包裹 `ui.vertical(|ui| { ... })`**，防止继承横向布局；相邻分栏间绘制 `1px` `p.hairline_soft` 分隔线。
- **ScrollArea 全宽可滚动铁律**：`ScrollArea::vertical()` 内部首层 `ui.vertical(|ui| { ... })` **必须设置 `ui.set_min_width(ui.available_width())`**，否则当子元素（如图片）窄于弹窗时，右侧空白区域不归属滚动内容区，导致鼠标放右侧无法滚轮滑动！
- 卡片如需响应右键菜单或点击，必须用 `ui.scope_builder(UiBuilder::new().sense(Sense::click()), |ui| { ... })` 包裹，禁止直接对 `Frame::show().response` 绑定 `.context_menu(...)`。
- 右键菜单内的二级子菜单**禁止在靠右区域直接使用原生 `ui.menu_button`**（屏幕边缘裁剪会把它挤回主菜单正上方遮挡选项），必须使用智能左右翻转的 `ctx_submenu`（右侧空间不足时自动向左展开），且弹出层必须使用不透明 `Color32::from_rgb(p.canvas.r(), p.canvas.g(), p.canvas.b())` 防止壁纸透底糊字。
- 列表卡片保持统一高度，标签/计数优先同行紧凑排布；底部 Toast/状态提示条必须在 `SidePanel::left` 之后声明或浮于右侧内容区底部，**绝不侵入左侧边栏**。

## 4. 表单简洁、输入框防重叠与交互一致性
- 输入框默认不填冗余 `hint_text` 与大段说明废话，依靠清晰简洁的字段标签表意。
- 树形父目录（合集、群组、公开文库池子目录）保持统一交互：左侧 `▸/▾` 箭头直接展开/收起；点击父节点第 1 次选中并展开、第 2 次收起。
- **严禁多余横线与树形竖线**：`modal_window` 标题栏已自带分隔线，弹窗内容顶部**禁止**再手动调用 `ui.separator()`；所有折叠树/目录列表必须设置 `ui.visuals_mut().indent_has_left_vline = false`，杜绝无意义的左侧竖线与抽屉内多余横线。
- **输入框与右侧操作图标防重叠铁律（高频回归根因与解法）**：
  - **问题根因**：在 `row_centered` / `ui.horizontal` 中直接放 `TextEdit::multiline().desired_width(avail - N)` 再接 `right_to_left` 图标组时，`TextEdit` 自身边距与 `item_spacing` 会让输入框右边缘侵入并遮挡左侧第一个图标（表情/插图图标）。
  - **参考解法（如有更优方案可替代）**：先按右侧图标数量精确预留宽度（`right_w = icon_count * 32.0 + 12.0`），再用 `ui.allocate_ui(egui::vec2((total_w - right_w).max(80.0), row_h), |ui| { ... })` 硬隔离 `TextEdit` 宽度，杜绝任何窗口尺寸下的重叠。
- **全局留言/评论发送按钮统一规范**：所有留言与评论输入栏的发送按钮统一使用 **纸飞机图标按钮（`Icon::Send`）**，禁止使用占宽的「发送 / 发送留言」文字按钮。
- **图标按钮优先级高于文字按钮**：凡顶栏、工具栏、底栏与操作栏中的高频操作（返回本地文库、发送、插图、新建、加入、置顶、折叠等），**优先使用语义清晰的矢量图标按钮（配合悬停 Tooltip 提示功能与快捷键）而非占宽文字按钮**，保持界面清爽紧凑。
- **按钮与输入框像素级对齐**：凡单行表单、搜索栏、工具栏中同时出现标签、输入框、下拉框与按钮，必须全部放入 `crate::theme::row_centered(ui, 28.0, |ui| { ... })`，下拉框统一用 `aligned_dropdown`（且弹出层宽度与触发按钮一致），多行文本框必须设置舒适内边距（如 `margin(Margin::symmetric(10, 6))`）防止光标紧贴左框。
- 全局所有文本输入与渲染支持 Windows 微软输入法（`Win + .`）Unicode 表情符号与颜文字（加载 `seguiemj.ttf` / `seguisym.ttf` 字体回退）。

## 5. 需求拆解与确认策略
- **仅当用户明确要求先拆解/分析需求**（如「先分析需求」「拆解一下需求给我 md」）时，才生成需求拆解 `.md` 文档并等待用户确认后再编码。
- 对于明确的小需求或常规修改，直接执行实现并验证，不再额外暂停确认。
