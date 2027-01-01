//! CommonMark + GitHub Flavored Markdown rendering for notes, AI summaries and
//! public-library posts. Parsing follows the same approach used by egui_commonmark:
//! use `pulldown-cmark` for spec-compliant events, then render those events with
//! egui widgets and the application's own media/link handling.
use crate::community::MediaCache;
use crate::theme::{
    apply_context_menu_style, clean_attachment_display_name, ctx_menu_item, extract_line_images,
    render_centered_markdown_line, render_image_refs, strip_html_tags, strip_images_from_line,
    LineImage, ThemePalette, RADIUS_MD, RADIUS_SM, TEXT_SM, TEXT_XS,
};
use eframe::egui;
use pulldown_cmark::{
    Alignment, CodeBlockKind, Event, Options, Parser, Tag, TagEnd,
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct InlineStyle {
    bold: bool,
    italic: bool,
    strike: bool,
    code: bool,
    math: bool,
    sup: bool,
    sub: bool,
    link: Option<String>,
}

#[derive(Clone, Debug)]
enum Inline {
    Text { text: String, style: InlineStyle },
    SoftBreak,
    HardBreak,
    Image { alt: String, src: String },
    FootnoteRef(String),
    TaskListMarker(bool),
}

#[derive(Clone, Debug)]
struct ListItem {
    task: Option<bool>,
    blocks: Vec<Block>,
}

#[derive(Clone, Debug)]
enum Block {
    Paragraph(Vec<Inline>),
    Heading { level: u8, inlines: Vec<Inline> },
    CodeBlock { lang: String, code: String },
    BlockQuote(Vec<Block>),
    List {
        ordered: bool,
        start: u64,
        items: Vec<ListItem>,
    },
    Table {
        alignments: Vec<Alignment>,
        headers: Vec<Vec<Inline>>,
        rows: Vec<Vec<Vec<Inline>>>,
    },
    Rule,
    Html(String),
    FootnoteDefinition { label: String, blocks: Vec<Block> },
}

fn parser_options() -> Options {
    let mut options = Options::empty();
    options.insert(
        Options::ENABLE_TABLES
            | Options::ENABLE_FOOTNOTES
            | Options::ENABLE_STRIKETHROUGH
            | Options::ENABLE_TASKLISTS
            | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS
            | Options::ENABLE_PLUSES_DELIMITED_METADATA_BLOCKS
            | Options::ENABLE_GFM,
    );
    options
}

fn parse_document(markdown: &str) -> Vec<Block> {
    let events: Vec<Event<'static>> = Parser::new_ext(markdown, parser_options())
        .map(Event::into_static)
        .collect();
    let mut index = 0usize;
    parse_blocks_until(&events, &mut index, &|_| false)
}

fn parse_blocks_until(
    events: &[Event<'static>],
    index: &mut usize,
    stop: &dyn Fn(&TagEnd) -> bool,
) -> Vec<Block> {
    let mut blocks = Vec::new();
    while *index < events.len() {
        if let Event::End(end) = &events[*index] {
            if stop(end) {
                *index += 1;
                break;
            }
            *index += 1;
            continue;
        }
        if let Some(block) = parse_block(events, index) {
            blocks.push(block);
        }
    }
    blocks
}

fn parse_block(events: &[Event<'static>], index: &mut usize) -> Option<Block> {
    let event = events.get(*index)?;
    match event {
        Event::Start(Tag::Paragraph) => {
            *index += 1;
            let inlines = parse_inlines_until(events, index, &|end| {
                matches!(end, TagEnd::Paragraph)
            });
            Some(Block::Paragraph(inlines))
        }
        Event::Start(Tag::Heading { level, .. }) => {
            let level = *level as u8;
            *index += 1;
            let inlines = parse_inlines_until(events, index, &|end| {
                matches!(end, TagEnd::Heading(_))
            });
            Some(Block::Heading { level, inlines })
        }
        Event::Start(Tag::CodeBlock(kind)) => {
            let lang = match kind {
                CodeBlockKind::Fenced(info) => info
                    .split_whitespace()
                    .next()
                    .unwrap_or_default()
                    .to_owned(),
                CodeBlockKind::Indented => String::new(),
            };
            *index += 1;
            let mut code = String::new();
            while *index < events.len() {
                match &events[*index] {
                    Event::Text(text) | Event::Code(text) => {
                        code.push_str(text);
                        *index += 1;
                    }
                    Event::End(TagEnd::CodeBlock) => {
                        *index += 1;
                        break;
                    }
                    _ => *index += 1,
                }
            }
            Some(Block::CodeBlock { lang, code })
        }
        Event::Start(Tag::BlockQuote(_)) => {
            *index += 1;
            let blocks = parse_blocks_until(events, index, &|end| {
                matches!(end, TagEnd::BlockQuote(_))
            });
            Some(Block::BlockQuote(blocks))
        }
        Event::Start(Tag::List(start)) => Some(parse_list(events, index, *start)),
        Event::Start(Tag::Table(alignments)) => {
            let alignments = alignments.clone();
            Some(parse_table(events, index, alignments))
        }
        Event::Start(Tag::HtmlBlock) => {
            *index += 1;
            let mut html = String::new();
            while *index < events.len() {
                match &events[*index] {
                    Event::Html(text) | Event::Text(text) => {
                        html.push_str(text);
                        *index += 1;
                    }
                    Event::End(TagEnd::HtmlBlock) => {
                        *index += 1;
                        break;
                    }
                    _ => *index += 1,
                }
            }
            Some(Block::Html(html))
        }
        Event::Start(Tag::FootnoteDefinition(label)) => {
            let label = label.to_string();
            *index += 1;
            let blocks = parse_blocks_until(events, index, &|end| {
                matches!(end, TagEnd::FootnoteDefinition)
            });
            Some(Block::FootnoteDefinition { label, blocks })
        }
        Event::Start(Tag::MetadataBlock(_)) => {
            // YAML/front-matter is metadata for the note database, not body text.
            *index += 1;
            while *index < events.len() {
                if matches!(&events[*index], Event::End(TagEnd::MetadataBlock(_))) {
                    *index += 1;
                    break;
                }
                *index += 1;
            }
            None
        }
        Event::Rule => {
            *index += 1;
            Some(Block::Rule)
        }
        Event::Html(html) => {
            *index += 1;
            Some(Block::Html(html.to_string()))
        }
        Event::Text(text) => {
            let mut inlines = vec![Inline::Text {
                text: text.to_string(),
                style: InlineStyle::default(),
            }];
            *index += 1;
            while *index < events.len() {
                match &events[*index] {
                    Event::Text(next) => {
                        inlines.push(Inline::Text {
                            text: next.to_string(),
                            style: InlineStyle::default(),
                        });
                        *index += 1;
                    }
                    Event::SoftBreak => {
                        inlines.push(Inline::SoftBreak);
                        *index += 1;
                    }
                    Event::HardBreak => {
                        inlines.push(Inline::HardBreak);
                        *index += 1;
                    }
                    _ => break,
                }
            }
            Some(Block::Paragraph(inlines))
        }
        _ => {
            *index += 1;
            None
        }
    }
}

fn parse_list(events: &[Event<'static>], index: &mut usize, start: Option<u64>) -> Block {
    let ordered = start.is_some();
    let start = start.unwrap_or(1);
    *index += 1;
    let mut items = Vec::new();
    while *index < events.len() {
        match &events[*index] {
            Event::End(TagEnd::List(_)) => {
                *index += 1;
                break;
            }
            Event::Start(Tag::Item) => {
                *index += 1;
                let mut task = None;
                let mut blocks = Vec::new();
                while *index < events.len() {
                    match &events[*index] {
                        Event::End(TagEnd::Item) => {
                            *index += 1;
                            break;
                        }
                        Event::TaskListMarker(checked) => {
                            task = Some(*checked);
                            *index += 1;
                        }
                        _ => {
                            if let Some(block) = parse_block(events, index) {
                                blocks.push(block);
                            }
                        }
                    }
                }
                if task.is_none() {
                    if let Some(Block::Paragraph(inlines)) = blocks.first_mut() {
                        if matches!(inlines.first(), Some(Inline::TaskListMarker(_))) {
                            if let Some(Inline::TaskListMarker(checked)) = inlines.first().cloned() {
                                task = Some(checked);
                            }
                            inlines.remove(0);
                        }
                    }
                }
                items.push(ListItem { task, blocks });
            }
            _ => *index += 1,
        }
    }
    Block::List {
        ordered,
        start,
        items,
    }
}

fn parse_table(
    events: &[Event<'static>],
    index: &mut usize,
    alignments: Vec<Alignment>,
) -> Block {
    *index += 1;
    let mut headers = Vec::new();
    let mut rows = Vec::new();
    while *index < events.len() {
        match &events[*index] {
            Event::End(TagEnd::Table) => {
                *index += 1;
                break;
            }
            Event::Start(Tag::TableHead) => {
                *index += 1;
                headers = parse_table_cells(events, index, &|end| matches!(end, TagEnd::TableHead));
            }
            Event::Start(Tag::TableRow) => {
                *index += 1;
                rows.push(parse_table_cells(events, index, &|end| {
                    matches!(end, TagEnd::TableRow)
                }));
            }
            _ => *index += 1,
        }
    }
    Block::Table {
        alignments,
        headers,
        rows,
    }
}

fn parse_table_cells(
    events: &[Event<'static>],
    index: &mut usize,
    stop: &dyn Fn(&TagEnd) -> bool,
) -> Vec<Vec<Inline>> {
    let mut cells = Vec::new();
    while *index < events.len() {
        if let Event::End(end) = &events[*index] {
            if stop(end) {
                *index += 1;
                break;
            }
            *index += 1;
            continue;
        }
        if matches!(&events[*index], Event::Start(Tag::TableCell)) {
            *index += 1;
            cells.push(parse_inlines_until(events, index, &|end| {
                matches!(end, TagEnd::TableCell)
            }));
        } else {
            *index += 1;
        }
    }
    cells
}

fn push_text(out: &mut Vec<Inline>, text: String, style: InlineStyle) {
    if text.is_empty() {
        return;
    }
    if let Some(Inline::Text {
        text: previous,
        style: previous_style,
    }) = out.last_mut()
    {
        if *previous_style == style {
            previous.push_str(&text);
            return;
        }
    }
    out.push(Inline::Text { text, style });
}

fn parse_inlines_until(
    events: &[Event<'static>],
    index: &mut usize,
    stop: &dyn Fn(&TagEnd) -> bool,
) -> Vec<Inline> {
    let mut out = Vec::new();
    let mut style = InlineStyle::default();
    let mut stack: Vec<InlineStyle> = Vec::new();
    while *index < events.len() {
        if let Event::End(end) = &events[*index] {
            if stop(end) {
                *index += 1;
                break;
            }
            match end {
                TagEnd::Emphasis
                | TagEnd::Strong
                | TagEnd::Strikethrough
                | TagEnd::Superscript
                | TagEnd::Subscript
                | TagEnd::Link => {
                    style = stack.pop().unwrap_or_default();
                }
                _ => {}
            }
            *index += 1;
            continue;
        }
        match &events[*index] {
            Event::Start(Tag::Emphasis) => {
                stack.push(style.clone());
                style.italic = true;
                *index += 1;
            }
            Event::Start(Tag::Strong) => {
                stack.push(style.clone());
                style.bold = true;
                *index += 1;
            }
            Event::Start(Tag::Strikethrough) => {
                stack.push(style.clone());
                style.strike = true;
                *index += 1;
            }
            Event::Start(Tag::Superscript) => {
                stack.push(style.clone());
                style.sup = true;
                *index += 1;
            }
            Event::Start(Tag::Subscript) => {
                stack.push(style.clone());
                style.sub = true;
                *index += 1;
            }
            Event::Start(Tag::Link { dest_url, .. }) => {
                stack.push(style.clone());
                style.link = Some(dest_url.to_string());
                *index += 1;
            }
            Event::Start(Tag::Image { dest_url, .. }) => {
                *index += 1;
                let alt_inlines = parse_inlines_until(events, index, &|end| {
                    matches!(end, TagEnd::Image)
                });
                out.push(Inline::Image {
                    alt: plain_inline_text(&alt_inlines),
                    src: dest_url.to_string(),
                });
            }
            Event::Text(text) => {
                push_text(&mut out, text.to_string(), style.clone());
                *index += 1;
            }
            Event::Code(code) => {
                let mut code_style = style.clone();
                code_style.code = true;
                push_text(&mut out, code.to_string(), code_style);
                *index += 1;
            }
            Event::InlineMath(math) | Event::DisplayMath(math) => {
                let mut math_style = style.clone();
                math_style.math = true;
                push_text(&mut out, math.to_string(), math_style);
                *index += 1;
            }
            Event::SoftBreak => {
                out.push(Inline::SoftBreak);
                *index += 1;
            }
            Event::HardBreak => {
                out.push(Inline::HardBreak);
                *index += 1;
            }
            Event::FootnoteReference(label) => {
                out.push(Inline::FootnoteRef(label.to_string()));
                *index += 1;
            }
            Event::TaskListMarker(checked) => {
                out.push(Inline::TaskListMarker(*checked));
                *index += 1;
            }
            Event::InlineHtml(html) => {
                let raw = html.to_string();
                let lower = raw.trim().to_ascii_lowercase();
                if lower == "<br>" || lower == "<br/>" || lower == "<br />" {
                    out.push(Inline::HardBreak);
                } else {
                    let images = extract_line_images(&raw);
                    if !images.is_empty() {
                        for image in images {
                            out.push(Inline::Image {
                                alt: image.alt,
                                src: image.src,
                            });
                        }
                    } else {
                        let text = strip_html_tags(&raw);
                        if !text.is_empty() {
                            push_text(&mut out, text, style.clone());
                        }
                    }
                }
                *index += 1;
            }
            _ => *index += 1,
        }
    }
    out
}

fn plain_inline_text(inlines: &[Inline]) -> String {
    let mut text = String::new();
    for inline in inlines {
        match inline {
            Inline::Text { text: value, .. } => text.push_str(value),
            Inline::SoftBreak | Inline::HardBreak => text.push(' '),
            Inline::Image { alt, .. } => text.push_str(alt),
            Inline::FootnoteRef(label) => {
                text.push('[');
                text.push_str(label);
                text.push(']');
            }
            Inline::TaskListMarker(checked) => {
                text.push_str(if *checked { "[x] " } else { "[ ] " });
            }
        }
    }
    text
}

struct LinkSpan {
    start: usize,
    end: usize,
    target: String,
}

fn has_bold_family(ctx: &egui::Context) -> bool {
    ctx.fonts(|fonts| {
        fonts
            .families()
            .iter()
            .any(|family| matches!(family, egui::FontFamily::Name(name) if name.as_ref() == "bold"))
    })
}

fn append_inline_run(
    job: &mut egui::text::LayoutJob,
    text: &str,
    style: &InlineStyle,
    base_size: f32,
    base_bold: bool,
    ink_all: bool,
    p: &ThemePalette,
    has_bold: bool,
) -> usize {
    if text.is_empty() {
        return 0;
    }
    let size = if style.sup || style.sub {
        (base_size * 0.78).max(9.0)
    } else if style.code || style.math {
        (base_size - 0.8).max(10.0)
    } else {
        base_size
    };
    let bold = style.bold || base_bold;
    let font_id = if style.code || style.math {
        egui::FontId::monospace(size)
    } else if bold && has_bold {
        egui::FontId::new(size, egui::FontFamily::Name("bold".into()))
    } else {
        egui::FontId::proportional(size)
    };
    let color = if style.code || style.math {
        p.primary_active
    } else if style.link.is_some() {
        p.primary
    } else if ink_all || bold {
        p.ink
    } else {
        p.body
    };
    let format = egui::TextFormat {
        font_id,
        color,
        background: if style.code || style.math {
            p.surface_card
        } else {
            egui::Color32::TRANSPARENT
        },
        italics: style.italic,
        underline: if style.link.is_some() {
            egui::Stroke::new(1.0_f32, p.primary)
        } else {
            egui::Stroke::NONE
        },
        strikethrough: if style.strike {
            egui::Stroke::new(1.0_f32, p.muted)
        } else {
            egui::Stroke::NONE
        },
        valign: if style.sup {
            egui::Align::TOP
        } else if style.sub {
            egui::Align::BOTTOM
        } else {
            egui::Align::BOTTOM
        },
        ..Default::default()
    };
    job.append(text, 0.0, format);
    text.chars().count()
}

fn build_inline_job(
    ctx: &egui::Context,
    p: &ThemePalette,
    inlines: &[Inline],
    base_size: f32,
    base_bold: bool,
    ink_all: bool,
) -> (egui::text::LayoutJob, Vec<LinkSpan>, Vec<LineImage>) {
    let has_bold = has_bold_family(ctx);
    let mut job = egui::text::LayoutJob::default();
    let mut links = Vec::new();
    let mut images = Vec::new();
    let mut chars = 0usize;
    for inline in inlines {
        match inline {
            Inline::Text { text, style } => {
                let added = if let Some(target) = &style.link {
                    let start = chars;
                    let count =
                        append_inline_run(&mut job, text, style, base_size, base_bold, ink_all, p, has_bold);
                    chars += count;
                    links.push(LinkSpan {
                        start,
                        end: chars,
                        target: target.clone(),
                    });
                    count
                } else {
                    let count =
                        append_inline_run(&mut job, text, style, base_size, base_bold, ink_all, p, has_bold);
                    chars += count;
                    count
                };
                let _ = added;
            }
            Inline::SoftBreak => {
                append_inline_run(
                    &mut job,
                    " ",
                    &InlineStyle::default(),
                    base_size,
                    base_bold,
                    ink_all,
                    p,
                    has_bold,
                );
                chars += 1;
            }
            Inline::HardBreak => {
                append_inline_run(
                    &mut job,
                    "\n",
                    &InlineStyle::default(),
                    base_size,
                    base_bold,
                    ink_all,
                    p,
                    has_bold,
                );
                chars += 1;
            }
            Inline::Image { alt, src } => {
                images.push(LineImage {
                    alt: alt.clone(),
                    src: src.clone(),
                });
            }
            Inline::FootnoteRef(label) => {
                let text = format!("[{label}]");
                let mut style = InlineStyle::default();
                style.sup = true;
                style.link = Some(format!("#fn-{label}"));
                let count =
                    append_inline_run(&mut job, &text, &style, base_size, base_bold, false, p, has_bold);
                chars += count;
            }
            Inline::TaskListMarker(_) => {}
        }
    }
    (job, links, images)
}

fn render_inlines(
    ctx: &egui::Context,
    ui: &mut egui::Ui,
    p: &ThemePalette,
    inlines: &[Inline],
    base_size: f32,
    base_bold: bool,
    ink_all: bool,
    media_cache: &mut Option<&mut MediaCache>,
) {
    let (mut job, links, images) = build_inline_job(ctx, p, inlines, base_size, base_bold, ink_all);
    job.wrap.max_width = ui.available_width().max(32.0);
    if !job.sections.is_empty() {
        let galley = ui.painter().layout_job(job);
        if galley.size().x > 0.0 {
            let (rect, _) = ui.allocate_exact_size(galley.size(), egui::Sense::hover());
            ui.painter().galley(rect.min, galley.clone(), p.body);
            render_link_overlays(ui, p, &galley, rect.min, &links, media_cache.as_deref());
        }
    }
    if !images.is_empty() {
        render_image_refs(ctx, ui, p, media_cache, &images, false);
    }
}

fn render_link_overlays(
    ui: &mut egui::Ui,
    p: &ThemePalette,
    galley: &egui::Galley,
    origin: egui::Pos2,
    links: &[LinkSpan],
    cache: Option<&MediaCache>,
) {
    if links.is_empty() {
        return;
    }
    let mut offset = 0usize;
    for (row_index, row) in galley.rows.iter().enumerate() {
        let end = offset + row.glyphs.len();
        for (link_index, link) in links.iter().enumerate() {
            let lo = link.start.max(offset);
            let hi = link.end.min(end);
            if lo >= hi {
                continue;
            }
            let rect = row.glyphs[lo - offset]
                .logical_rect()
                .union(row.glyphs[hi - offset - 1].logical_rect())
                .translate(origin.to_vec2());
            let id = ui.id().with(("md_link", link_index, row_index));
            let response = ui.interact(rect, id, egui::Sense::click());
            if response.hovered() {
                response.clone().on_hover_cursor(egui::CursorIcon::PointingHand);
                response
                    .clone()
                    .on_hover_text(link_tooltip(&link.target));
            }
            if response.clicked() {
                if !link.target.starts_with('#') {
                    open_link_target(&link.target, cache);
                }
            }
            if !is_web_target(&link.target) && !link.target.starts_with('#') {
                response.context_menu(|ui| {
                    apply_context_menu_style(ui, p);
                    let resolved = resolve_link_path(&link.target, cache);
                    let clean_path = resolved.as_str();
                    if ctx_menu_item(ui, p, "打开文件", None, true).clicked() {
                        let _ = open::that(clean_path);
                        ui.close_menu();
                    }
                    let raw_fname = std::path::Path::new(clean_path)
                        .file_name()
                        .and_then(|name| name.to_str())
                        .unwrap_or(clean_path);
                    let fname = clean_attachment_display_name(raw_fname);
                    if ctx_menu_item(ui, p, "下载（另存为）", None, true).clicked() {
                        if let Some(dest) = rfd::FileDialog::new()
                            .set_file_name(&fname)
                            .save_file()
                        {
                            let _ = std::fs::copy(clean_path, &dest);
                        }
                        ui.close_menu();
                    }
                    if ctx_menu_item(ui, p, "复制文件名", None, true).clicked() {
                        ui.ctx().copy_text(fname);
                        ui.close_menu();
                    }
                });
            }
        }
        offset += row.char_count_including_newline();
    }
}

fn is_web_target(target: &str) -> bool {
    let lower = target.trim().to_ascii_lowercase();
    lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("mailto:")
        || lower.starts_with("ftp://")
}

fn resolve_link_path(target: &str, cache: Option<&MediaCache>) -> String {
    let clean = target
        .strip_prefix("file:///")
        .or_else(|| target.strip_prefix("file://"))
        .unwrap_or(target);
    cache
        .map(|cache| cache.resolve_media(clean))
        .unwrap_or_else(|| clean.to_owned())
}

fn open_link_target(target: &str, cache: Option<&MediaCache>) {
    let resolved = resolve_link_path(target, cache);
    if let Err(error) = open::that(&resolved) {
        eprintln!("Could not open markdown link {resolved}: {error}");
    }
}

fn link_tooltip(target: &str) -> String {
    if is_web_target(target) {
        format!("打开链接\n{target}")
    } else {
        format!("打开文件\n{target}")
    }
}

fn heading_size(level: u8) -> f32 {
    match level {
        1 => 20.0,
        2 => 17.5,
        3 => 15.5,
        4 => 13.8,
        5 => 13.0,
        _ => 12.5,
    }
}

fn render_blocks(
    ctx: &egui::Context,
    ui: &mut egui::Ui,
    p: &ThemePalette,
    blocks: &[Block],
    media_cache: &mut Option<&mut MediaCache>,
    depth: usize,
    in_list: bool,
) {
    for (block_index, block) in blocks.iter().enumerate() {
        match block {
            Block::Paragraph(inlines) => {
                if inlines
                    .iter()
                    .all(|inline| plain_inline_text(std::slice::from_ref(inline)).trim().is_empty()
                        && !matches!(inline, Inline::Image { .. }))
                {
                    continue;
                }
                render_inlines(ctx, ui, p, inlines, 12.5, false, false, media_cache);
                ui.add_space(if in_list { 1.5 } else { 5.0 });
            }
            Block::Heading { level, inlines } => {
                ui.add_space(if *level <= 2 { 5.0 } else { 3.0 });
                render_inlines(
                    ctx,
                    ui,
                    p,
                    inlines,
                    heading_size(*level),
                    true,
                    true,
                    media_cache,
                );
                if *level <= 2 {
                    ui.add_space(2.0);
                } else {
                    ui.add_space(1.0);
                }
            }
            Block::CodeBlock { lang, code } => {
                egui::Frame::NONE
                    .fill(p.surface_card)
                    .stroke(egui::Stroke::new(1.0_f32, p.hairline_soft))
                    .corner_radius(egui::CornerRadius::same(RADIUS_MD))
                    .inner_margin(egui::Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        if !lang.trim().is_empty() {
                            ui.label(
                                egui::RichText::new(lang.trim())
                                    .size(TEXT_XS)
                                    .strong()
                                    .color(p.muted),
                            );
                            ui.add_space(2.0);
                        }
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(code.trim_end())
                                    .monospace()
                                    .size(TEXT_SM)
                                    .color(p.ink),
                            )
                            .wrap(),
                        );
                    });
                ui.add_space(5.0);
            }
            Block::BlockQuote(inner) => {
                let frame = egui::Frame::NONE
                    .fill(p.surface_card)
                    .corner_radius(egui::CornerRadius::same(RADIUS_SM))
                    .inner_margin(egui::Margin::symmetric(12, 6));
                let response = frame.show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.vertical(|ui| {
                        render_blocks(ctx, ui, p, inner, media_cache, depth, true);
                    });
                });
                let rect = response.response.rect;
                ui.painter().vline(
                    rect.left() + 1.5,
                    rect.y_range(),
                    egui::Stroke::new(3.0_f32, p.primary),
                );
                ui.add_space(4.0);
            }
            Block::List {
                ordered,
                start,
                items,
            } => {
                render_list(ctx, ui, p, *ordered, *start, items, media_cache, depth);
                if !in_list {
                    ui.add_space(3.0);
                }
            }
            Block::Table {
                alignments,
                headers,
                rows,
            } => {
                let _ = alignments;
                ui.push_id(("md_table", block_index), |ui| {
                    egui::Frame::NONE
                        .stroke(egui::Stroke::new(1.0_f32, p.hairline))
                        .corner_radius(egui::CornerRadius::same(RADIUS_MD))
                        .inner_margin(egui::Margin::symmetric(8, 6))
                        .show(ui, |ui| {
                            let available = ui.available_width();
                            let (widths, needs_scroll) =
                                table_column_widths(headers, rows, available);
                            if needs_scroll {
                                egui::ScrollArea::horizontal()
                                    .id_salt("md_table_scroll")
                                    .auto_shrink([false, true])
                                    .show(ui, |ui| {
                                        render_table_grid(
                                            ctx,
                                            ui,
                                            p,
                                            headers,
                                            rows,
                                            &widths,
                                            media_cache,
                                        );
                                    });
                            } else {
                                render_table_grid(
                                    ctx,
                                    ui,
                                    p,
                                    headers,
                                    rows,
                                    &widths,
                                    media_cache,
                                );
                            }
                        });
                });
                ui.add_space(5.0);
            }
            Block::Rule => {
                ui.add_space(3.0);
                ui.separator();
                ui.add_space(4.0);
            }
            Block::Html(html) => {
                render_html_block(ctx, ui, p, html, media_cache);
            }
            Block::FootnoteDefinition { label, blocks } => {
                ui.horizontal_top(|ui| {
                    ui.label(
                        egui::RichText::new(format!("[{label}]"))
                            .size(TEXT_XS)
                            .strong()
                            .color(p.primary),
                    );
                    ui.vertical(|ui| {
                        render_blocks(ctx, ui, p, blocks, media_cache, depth, true);
                    });
                });
                ui.add_space(2.0);
            }
        }
    }
}

const TABLE_GAP: f32 = 14.0;
const TABLE_MIN_COL: f32 = 56.0;

fn is_wide_char(ch: char) -> bool {
    let code = ch as u32;
    (0x1100..=0x115F).contains(&code)
        || (0x2E80..=0xA4CF).contains(&code)
        || (0xAC00..=0xD7A3).contains(&code)
        || (0xF900..=0xFAFF).contains(&code)
        || (0xFE30..=0xFE4F).contains(&code)
        || (0xFF00..=0xFF60).contains(&code)
        || (0xFFE0..=0xFFE6).contains(&code)
        || (0x1F300..=0x1FAFF).contains(&code)
        || (0x20000..=0x3FFFD).contains(&code)
}

fn estimate_inline_width(inlines: &[Inline]) -> f32 {
    let mut width = 18.0_f32;
    for inline in inlines {
        match inline {
            Inline::Text { text, style } => {
                for ch in text.chars() {
                    width += if ch.is_whitespace() {
                        4.0
                    } else if is_wide_char(ch) {
                        if style.code || style.math {
                            13.0
                        } else if style.bold {
                            14.0
                        } else {
                            13.0
                        }
                    } else if style.code || style.math {
                        7.5
                    } else {
                        7.0
                    };
                }
            }
            Inline::SoftBreak | Inline::HardBreak => width += 4.0,
            Inline::Image { .. } => width += 120.0,
            Inline::FootnoteRef(label) => width += 18.0 + label.chars().count() as f32 * 7.0,
            Inline::TaskListMarker(_) => width += 18.0,
        }
    }
    width
}

/// Compute GitHub-style auto table layout (`width: max-content`, capped by the
/// available container width). Columns follow content width instead of being
/// stretched apart across the whole panel; only over-wide tables are scaled down
/// to wrap, and tables with too many columns fall back to horizontal scrolling.
fn table_column_widths(
    headers: &[Vec<Inline>],
    rows: &[Vec<Vec<Inline>>],
    available: f32,
) -> (Vec<f32>, bool) {
    let columns = headers
        .len()
        .max(rows.iter().map(Vec::len).max().unwrap_or(0));
    if columns == 0 {
        return (Vec::new(), false);
    }
    let available = available.max(80.0);
    let gap_total = TABLE_GAP * columns.saturating_sub(1) as f32;
    let min_total = TABLE_MIN_COL * columns as f32 + gap_total;
    let needs_scroll = min_total > available + 0.5;
    let mut natural = vec![TABLE_MIN_COL; columns];
    for column in 0..columns {
        let mut width = TABLE_MIN_COL;
        if let Some(cell) = headers.get(column) {
            width = width.max(estimate_inline_width(cell));
        }
        for row in rows {
            if let Some(cell) = row.get(column) {
                width = width.max(estimate_inline_width(cell));
            }
        }
        natural[column] = width;
    }
    if needs_scroll {
        return (natural, true);
    }
    let usable = (available - gap_total).max(TABLE_MIN_COL * columns as f32);
    let mut widths: Vec<f32> = natural
        .iter()
        .map(|width| width.min(usable))
        .collect();
    let natural_sum: f32 = widths.iter().sum();
    if natural_sum > usable {
        widths = widths
            .iter()
            .map(|width| (width * usable / natural_sum).max(TABLE_MIN_COL))
            .collect();
    }
    let total: f32 = widths.iter().sum();
    if total > usable + 0.5 {
        let mut remaining = total - usable;
        for width in widths.iter_mut().rev() {
            let reducible = (*width - TABLE_MIN_COL).max(0.0);
            let take = reducible.min(remaining);
            *width -= take;
            remaining -= take;
            if remaining <= 0.0 {
                break;
            }
        }
    }
    (widths, needs_scroll)
}

fn render_table_grid(
    ctx: &egui::Context,
    ui: &mut egui::Ui,
    p: &ThemePalette,
    headers: &[Vec<Inline>],
    rows: &[Vec<Vec<Inline>>],
    widths: &[f32],
    media_cache: &mut Option<&mut MediaCache>,
) {
    egui::Grid::new("md_table_grid")
        .spacing([TABLE_GAP, 6.0])
        .show(ui, |ui| {
            if !headers.is_empty() {
                render_table_cells(ctx, ui, p, headers, widths, true, media_cache);
                ui.end_row();
            }
            for row in rows {
                render_table_cells(ctx, ui, p, row, widths, false, media_cache);
                ui.end_row();
            }
        });
}

fn render_table_cells(
    ctx: &egui::Context,
    ui: &mut egui::Ui,
    p: &ThemePalette,
    cells: &[Vec<Inline>],
    widths: &[f32],
    header: bool,
    media_cache: &mut Option<&mut MediaCache>,
) {
    for (column, width) in widths.iter().enumerate() {
        ui.allocate_ui_with_layout(
            egui::vec2(*width, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_width(*width);
                ui.set_max_width(*width);
                if let Some(cell) = cells.get(column) {
                    render_inlines(ctx, ui, p, cell, 12.5, header, header, media_cache);
                }
            },
        );
    }
}

fn render_list(
    ctx: &egui::Context,
    ui: &mut egui::Ui,
    p: &ThemePalette,
    ordered: bool,
    start: u64,
    items: &[ListItem],
    media_cache: &mut Option<&mut MediaCache>,
    depth: usize,
) {
    for (item_index, item) in items.iter().enumerate() {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.add_space(depth as f32 * 16.0);
            let (marker, marker_color) = if let Some(checked) = item.task {
                (
                    if checked { "☑" } else { "☐" }.to_owned(),
                    if checked { p.primary } else { p.muted },
                )
            } else if ordered {
                (
                    format!("{}.", start + item_index as u64),
                    p.primary,
                )
            } else {
                ("•".to_owned(), p.primary)
            };
            ui.add_sized(
                [20.0, 21.0],
                egui::Label::new(
                    egui::RichText::new(marker)
                        .size(if item.task.is_some() { 14.0 } else { 13.0 })
                        .strong()
                        .color(marker_color),
                ),
            );
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                render_blocks(ctx, ui, p, &item.blocks, media_cache, depth + 1, true);
            });
        });
        ui.add_space(2.0);
    }
}

fn render_html_block(
    ctx: &egui::Context,
    ui: &mut egui::Ui,
    p: &ThemePalette,
    html: &str,
    media_cache: &mut Option<&mut MediaCache>,
) {
    let lower = html.to_ascii_lowercase();
    let centered = lower.contains("align=\"center\"")
        || lower.contains("align='center'")
        || lower.contains("<center");
    for line in html.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let images = extract_line_images(trimmed);
        let visible = strip_html_tags(&strip_images_from_line(trimmed));
        if visible.trim().is_empty() && images.is_empty() {
            continue;
        }
        if centered {
            render_centered_markdown_line(ctx, ui, p, trimmed, media_cache);
        } else {
            if !visible.trim().is_empty() {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(visible.trim()).size(12.5).color(p.body),
                    )
                    .wrap(),
                );
            }
            if !images.is_empty() {
                render_image_refs(ctx, ui, p, media_cache, &images, false);
            }
        }
    }
    ui.add_space(3.0);
}

pub(crate) fn render_markdown_rich(
    ctx: &egui::Context,
    ui: &mut egui::Ui,
    p: &ThemePalette,
    markdown: &str,
    mut media_cache: Option<&mut MediaCache>,
) {
    let cleaned = crate::theme::strip_html_comments(markdown);
    let blocks = parse_document(&cleaned);
    render_blocks(ctx, ui, p, &blocks, &mut media_cache, 0, false);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(markdown: &str) -> Vec<Block> {
        parse_document(markdown)
    }

    #[test]
    fn parses_yaml_front_matter_as_metadata_not_body() {
        let blocks = parse("---\nid: J01\ntitle: Test\n---\n\n# Heading\n\nBody text.");
        assert_eq!(blocks.len(), 2);
        assert!(matches!(blocks[0], Block::Heading { level: 1, .. }));
        match &blocks[1] {
            Block::Paragraph(inlines) => {
                assert_eq!(plain_inline_text(inlines), "Body text.");
            }
            _ => panic!("expected body paragraph"),
        }
    }

    #[test]
    fn parses_gfm_table_with_header_and_rows() {
        let blocks = parse(
            "| 技术 | 原理 |\n|---|---|\n| 多周期再充电 | 时钟控制不同周期。 |\n| MSB | 中途提取最高位。 |",
        );
        assert_eq!(blocks.len(), 1);
        let Block::Table { headers, rows, .. } = &blocks[0] else {
            panic!("expected table");
        };
        assert_eq!(headers.len(), 2);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].len(), 2);
        assert_eq!(plain_inline_text(&rows[0][0]), "多周期再充电");
    }

    #[test]
    fn parses_nested_lists_task_items_code_and_strikethrough() {
        let blocks = parse(
            "- [x] done\n  - child\n- [ ] todo\n\n1. one\n2. two\n\n`code` ~~old~~ **bold** [link](https://example.com)",
        );
        let Block::List { items, .. } = &blocks[0] else {
            panic!("expected task list");
        };
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].task, Some(true));
        assert_eq!(items[1].task, Some(false));
        let Block::List { ordered, .. } = &blocks[1] else {
            panic!("expected ordered list");
        };
        assert!(*ordered);
        let Block::Paragraph(inlines) = &blocks[2] else {
            panic!("expected inline paragraph");
        };
        assert!(inlines.iter().any(|inline| matches!(
            inline,
            Inline::Text { style, .. } if style.code
        )));
        assert!(inlines.iter().any(|inline| matches!(
            inline,
            Inline::Text { style, .. } if style.strike
        )));
        assert!(inlines.iter().any(|inline| matches!(
            inline,
            Inline::Text { style, .. } if style.bold
        )));
        assert!(inlines.iter().any(|inline| matches!(
            inline,
            Inline::Text { style, .. } if style.link.as_deref() == Some("https://example.com")
        )));
    }

    #[test]
    fn renders_front_matter_table_and_formatted_paragraphs_without_raw_markdown() {
        let md = "---\nid: J01\ntitle: A test paper\ntags:\n- SPAD\n---\n\n# J01 — T. Takatsuka\n\n**主类**　被动成像　·　**类型**　芯片系统\n\n## 2. 核心技术\n\n| 技术或分析方法 | 工作原理 |\n|---|---|\n| 多周期再充电 | 用时钟控制不同计数周期。 |\n| MSB 读出 | 在曝光中途提取最高位信息。 |\n\n详见 [来源](https://doi.org/10.1109/JSSC.2024.3360150)。\n\n- [x] 已核对\n- [ ] 待核对\n\n```rust\nlet ok = true;\n```\n";
        let ctx = egui::Context::default();
        let p = ThemePalette::for_mode(false);
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(760.0, 900.0),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        render_markdown_rich(ctx, ui, &p, md, None);
                    });
                });
            },
        );
        let labels: Vec<String> = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                _ => None,
            })
            .collect();
        assert!(labels.iter().any(|label| label.contains("J01 — T. Takatsuka")));
        assert!(labels.iter().any(|label| label.contains("多周期再充电")));
        assert!(labels
            .iter()
            .any(|label| label.contains("用时钟控制不同计数周期。")));
        assert!(labels.iter().any(|label| label.contains("详见 来源")));
        assert!(labels.iter().any(|label| label.contains("已核对")));
        assert!(labels.iter().any(|label| label.contains("let ok = true;")));
        assert!(!labels.iter().any(|label| label.contains("id: J01")));
        assert!(!labels
            .iter()
            .any(|label| label.contains("| 技术或分析方法 |")));
    }

    #[test]
    fn table_column_widths_use_content_width_and_wrap_within_the_container() {
        let headers = vec![
            vec![Inline::Text {
                text: "技术或分析方法".into(),
                style: InlineStyle::default(),
            }],
            vec![Inline::Text {
                text: "工作原理".into(),
                style: InlineStyle::default(),
            }],
        ];
        let rows = vec![vec![
            vec![Inline::Text {
                text: "多周期再充电".into(),
                style: InlineStyle::default(),
            }],
            vec![Inline::Text {
                text: "在曝光中途提取最高位信息，支持阵列外扩展计数范围。".into(),
                style: InlineStyle::default(),
            }],
        ]];
        let (widths, needs_scroll) = table_column_widths(&headers, &rows, 620.0);
        assert!(!needs_scroll);
        assert_eq!(widths.len(), 2);
        let total: f32 = widths.iter().sum::<f32>() + TABLE_GAP;
        assert!(total <= 620.5, "widths={widths:?} total={total}");
        assert!(total >= 300.0, "content table should keep natural width: {widths:?}");
        assert!(widths[0] > 56.0, "first column should not be stuck at 56px: {widths:?}");
        assert!(widths[1] > widths[0], "long column should receive more width: {widths:?}");

        let many_headers: Vec<Vec<Inline>> = (0..20)
            .map(|index| {
                vec![Inline::Text {
                    text: format!("列 {index}"),
                    style: InlineStyle::default(),
                }]
            })
            .collect();
        let (_, scroll) = table_column_widths(&many_headers, &[], 620.0);
        assert!(scroll, "many columns should fall back to horizontal scrolling");
    }

}
