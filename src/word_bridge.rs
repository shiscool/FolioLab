use crate::models::Paper;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub(crate) const DEFAULT_WORDCRAFT_DIR: &str = r"E:\ArtCraft\WordCraft";

fn silent_command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CitationStyle {
    GbT7714,
    Apa,
    Ieee,
    Chicago,
    Mla,
    Harvard,
}

impl CitationStyle {
    pub const ALL: [Self; 6] = [
        Self::GbT7714,
        Self::Apa,
        Self::Ieee,
        Self::Chicago,
        Self::Mla,
        Self::Harvard,
    ];

    pub fn from_key(key: &str) -> Self {
        match key {
            "APA" => Self::Apa,
            "IEEE" => Self::Ieee,
            "Chicago" => Self::Chicago,
            "MLA" => Self::Mla,
            "Harvard" => Self::Harvard,
            _ => Self::GbT7714,
        }
    }

    pub fn to_key(self) -> &'static str {
        match self {
            Self::GbT7714 => "GB/T 7714",
            Self::Apa => "APA",
            Self::Ieee => "IEEE",
            Self::Chicago => "Chicago",
            Self::Mla => "MLA",
            Self::Harvard => "Harvard",
        }
    }

    pub fn wordcraft_name(self) -> &'static str {
        match self {
            Self::GbT7714 => "GB/T 7714",
            Self::Apa => "APA",
            Self::Ieee => "IEEE",
            Self::Chicago => "Chicago",
            Self::Mla => "MLA",
            Self::Harvard => "Harvard (Anglia)",
        }
    }

    pub fn display_label(self) -> &'static str {
        match self {
            Self::GbT7714 => "GB/T 7714",
            Self::Apa => "APA 7th",
            Self::Ieee => "IEEE",
            Self::Chicago => "Chicago",
            Self::Mla => "MLA",
            Self::Harvard => "Harvard",
        }
    }

    pub fn is_numerical(self) -> bool {
        matches!(self, Self::GbT7714 | Self::Ieee)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WordCraftPlacement {
    /// Insert before the existing bibliography heading (or at document end if none yet).
    BeforeBibliography,
    /// Find and replace a placeholder/marker in the paper body (e.g. `{{cite}}` or `[3]`).
    ReplaceMarker,
}

#[derive(Clone, Debug)]
pub(crate) struct WordCraftOptions {
    pub style: CitationStyle,
    pub placement: WordCraftPlacement,
    pub marker: String,
    pub superscript: bool,
    pub include_bibliography: bool,
    pub bib_title: String,
    pub open_if_not_running: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct CitationPlan {
    /// Merged in-text citation string, e.g. `[1]`, `[1, 2]`, or `(Zhang, 2025; Li, 2024)`.
    pub in_text: String,
    /// Complete mapping of every paper in this document after this insertion.
    pub updated_registry: HashMap<i64, usize>,
    /// Only the newly cited papers (in assigned number order) to append to the bibliography.
    pub newly_added: Vec<(Paper, usize)>,
}

#[derive(Clone, Debug)]
pub(crate) struct InsertResult {
    pub message: String,
    pub citation_text: String,
    pub doc_key: String,
    pub doc_name: String,
    pub paper_count: usize,
    pub updated_registry: HashMap<i64, usize>,
    pub reset_registry: bool,
}

/// Normalize a document path into a stable registry key.
pub(crate) fn normalize_doc_key(path: &Path) -> String {
    path.to_string_lossy().trim().to_ascii_lowercase()
}

fn first_author_surname(paper: &Paper) -> String {
    let first_author = paper.authors.split(';').next().unwrap_or("Unknown").trim();
    if first_author.is_empty() {
        return "Unknown".to_owned();
    }
    if let Some((last, _)) = first_author.split_once(',') {
        last.trim().to_owned()
    } else {
        first_author
            .split_whitespace()
            .last()
            .unwrap_or("Unknown")
            .to_owned()
    }
}

/// Pure, deterministic citation planner:
/// - Reuses existing reference numbers for already-cited papers.
/// - Assigns sequential numbers only to newly cited papers.
/// - Deduplicates repeated paper IDs in the same selection.
/// - Merges multiple papers into a single citation group like `[1, 2]`.
pub(crate) fn plan_citations(
    existing_registry: &HashMap<i64, usize>,
    papers: &[Paper],
    style: CitationStyle,
) -> CitationPlan {
    let mut updated = existing_registry.clone();
    let mut next_num = updated.values().copied().max().unwrap_or(0) + 1;
    let mut seen_in_group = HashSet::new();
    let mut group_items: Vec<(Paper, usize)> = Vec::new();
    let mut newly_added: Vec<(Paper, usize)> = Vec::new();

    for paper in papers {
        if !seen_in_group.insert(paper.id) {
            continue;
        }
        let num = if let Some(&existing_num) = updated.get(&paper.id) {
            existing_num
        } else {
            let assigned = next_num;
            next_num += 1;
            updated.insert(paper.id, assigned);
            newly_added.push((paper.clone(), assigned));
            assigned
        };
        group_items.push((paper.clone(), num));
    }

    let in_text = if group_items.is_empty() {
        String::new()
    } else if style.is_numerical() {
        let mut nums: Vec<usize> = group_items.iter().map(|(_, n)| *n).collect();
        nums.sort_unstable();
        let joined = nums
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        format!("[{joined}]")
    } else {
        let parts: Vec<String> = group_items
            .iter()
            .map(|(paper, _)| {
                let surname = first_author_surname(paper);
                let year = if paper.year.trim().is_empty() {
                    "n.d."
                } else {
                    paper.year.trim()
                };
                format!("{surname}, {year}")
            })
            .collect();
        format!("({})", parts.join("; "))
    };

    CitationPlan {
        in_text,
        updated_registry: updated,
        newly_added,
    }
}

mod format;
mod import;
#[cfg(test)]
mod tests;
use format::{citation_paste_html, format_bibliography_line};
pub(crate) use format::{
    endnote_enw_for, endnote_temp_citation, endnote_xml_for_papers, format_reference,
    word_sources_xml,
};
pub(crate) use import::parse_endnote_or_ris;

fn json_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 4);
    for ch in input.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out
}

pub(crate) fn wordcraft_cli_path(wordcraft_dir: &str) -> PathBuf {
    Path::new(wordcraft_dir).join("wordcraft-cli.exe")
}

pub(crate) fn wordcraft_gui_path(wordcraft_dir: &str) -> PathBuf {
    Path::new(wordcraft_dir).join("wordcraft.exe")
}

pub(crate) fn is_wordcraft_gui_running() -> bool {
    let Ok(output) = silent_command("tasklist")
        .args(["/FI", "IMAGENAME eq wordcraft.exe", "/NH"])
        .output()
    else {
        return false;
    };
    String::from_utf8_lossy(&output.stdout)
        .to_ascii_lowercase()
        .contains("wordcraft.exe")
}

pub(crate) fn open_in_wordcraft(wordcraft_dir: &str, target_docx: &Path) -> Result<String, String> {
    if !target_docx.exists() {
        return Err(format!("目标文档不存在：{}", target_docx.display()));
    }
    let gui = wordcraft_gui_path(wordcraft_dir);
    if !gui.exists() {
        return Err(format!("未找到 wordcraft.exe：{}", gui.display()));
    }
    silent_command(&gui)
        .arg(target_docx)
        .spawn()
        .map_err(|e| format!("无法打开 WordCraft：{e}"))?;
    Ok(format!(
        "已在 WordCraft 中打开 {}",
        target_docx
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("docx")
    ))
}

fn detect_existing_bib_heading(cli: &Path, target_docx: &Path, bib_title: &str) -> Option<String> {
    if !target_docx.exists() {
        return None;
    }
    let output = silent_command(cli)
        .arg("text")
        .arg(target_docx)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    for candidate in [bib_title, "参考文献", "References", "Bibliography"] {
        if !candidate.is_empty() && text.lines().any(|line| line.trim() == candidate) {
            return Some(candidate.to_owned());
        }
    }
    None
}

fn normalize_marker(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed.chars().all(|ch| ch.is_ascii_digit()) {
        format!("[{trimmed}]")
    } else {
        trimmed.to_owned()
    }
}

/// Insert a merged citation group (e.g. `[1]` or `[1, 2]`) into a `.docx` via `wordcraft-cli.exe`:
/// - Reuses reference numbers for already-cited papers.
/// - Applies true Word OOXML superscript (`<w:vertAlign w:val="superscript"/>`) or explicit non-superscript.
/// - Never overwrites existing body text or existing citation formatting.
/// - Appends only newly cited entries to the single bibliography section (zero duplicates).
pub(crate) fn insert_into_wordcraft(
    wordcraft_dir: &str,
    target_docx: &Path,
    papers: &[Paper],
    existing_registry: &HashMap<i64, usize>,
    opts: &WordCraftOptions,
) -> Result<InsertResult, String> {
    if papers.is_empty() {
        return Err("请先选择至少一篇文献。".to_owned());
    }
    if target_docx.as_os_str().is_empty() {
        return Err("请先在右侧选择目标 Word 文档（.docx）。".to_owned());
    }
    if let Some(parent) = target_docx.parent() {
        if !parent.as_os_str().is_empty() && !parent.exists() {
            return Err(format!("目标文件夹不存在：{}", parent.display()));
        }
    }
    let cli = wordcraft_cli_path(wordcraft_dir);
    if !cli.exists() {
        return Err(format!("未找到 wordcraft-cli.exe：{}", cli.display()));
    }

    let existing_file = target_docx.exists();
    let existing_bib = detect_existing_bib_heading(&cli, target_docx, &opts.bib_title);
    // If the document is brand new or had its bibliography cleared, reset numbering cleanly to 1.
    let reset_registry = !existing_file || existing_bib.is_none();
    let active_registry = if reset_registry {
        HashMap::new()
    } else {
        existing_registry.clone()
    };

    let plan = plan_citations(&active_registry, papers, opts.style);

    let temp_dir = std::env::temp_dir()
        .join("local_paper_vault_wordcraft")
        .join(std::process::id().to_string());
    fs::create_dir_all(&temp_dir).map_err(|e| e.to_string())?;
    let sources_path = temp_dir.join("sources.xml");
    let script_path = temp_dir.join("cite_script.json");

    fs::write(&sources_path, word_sources_xml(papers)).map_err(|e| e.to_string())?;

    let mut commands = Vec::new();
    commands.push(format!(
        r#"{{"command":"references.citationStyle","params":{{"style":"{}"}}}}"#,
        json_escape(opts.style.wordcraft_name())
    ));
    commands.push(format!(
        r#"{{"command":"references.sources","params":{{"import":"{}"}}}}"#,
        json_escape(&sources_path.to_string_lossy())
    ));

    // 1. Position caret accurately in the body without overwriting existing content.
    let marker = normalize_marker(&opts.marker);
    if existing_file {
        match opts.placement {
            WordCraftPlacement::ReplaceMarker if !marker.is_empty() => {
                commands.push(r#"{"command":"caret.docStart"}"#.to_owned());
                commands.push(format!(
                    r#"{{"command":"edit.find","params":{{"text":"{}","special":false}}}}"#,
                    json_escape(&marker)
                ));
            }
            _ => {
                if let Some(ref bib_heading) = existing_bib {
                    // Place on a clean line right before the bibliography heading.
                    commands.push(r#"{"command":"caret.docStart"}"#.to_owned());
                    commands.push(format!(
                        r#"{{"command":"edit.find","params":{{"text":"{}","special":false}}}}"#,
                        json_escape(bib_heading)
                    ));
                    commands.push(r#"{"command":"caret.left"}"#.to_owned());
                    commands.push(r#"{"command":"caret.home"}"#.to_owned());
                    commands.push(r#"{"command":"text.newParagraph"}"#.to_owned());
                    commands.push(r#"{"command":"caret.up"}"#.to_owned());
                    commands.push(r#"{"command":"para.normal"}"#.to_owned());
                } else {
                    commands.push(r#"{"command":"caret.docEnd"}"#.to_owned());
                    commands.push(r#"{"command":"text.insert","params":{"text":" "}}"#.to_owned());
                }
            }
        }
    }

    // 2. Insert merged citation group with explicit superscript or non-superscript HTML paste.
    let html = citation_paste_html(&plan.in_text, opts.superscript);
    commands.push(format!(
        r#"{{"command":"edit.paste","params":{{"html":"{}"}}}}"#,
        json_escape(&html)
    ));
    if opts.superscript {
        // Turn off superscript immediately so any following text remains normal.
        commands.push(r#"{"command":"format.superscript"}"#.to_owned());
    }

    // 3. Append ONLY newly assigned bibliography entries (never duplicates headings or entries).
    if opts.include_bibliography && !plan.newly_added.is_empty() {
        commands.push(r#"{"command":"caret.docEnd"}"#.to_owned());
        if existing_bib.is_none() {
            commands.push(r#"{"command":"text.newParagraph"}"#.to_owned());
            commands.push(r#"{"command":"para.heading1"}"#.to_owned());
            commands.push(format!(
                r#"{{"command":"text.insert","params":{{"text":"{}"}}}}"#,
                json_escape(&opts.bib_title)
            ));
        }
        for (paper, num) in &plan.newly_added {
            let line = format_bibliography_line(paper, *num, opts.style);
            commands.push(r#"{"command":"text.newParagraph"}"#.to_owned());
            commands.push(r#"{"command":"para.normal"}"#.to_owned());
            commands.push(format!(
                r#"{{"command":"text.insert","params":{{"text":"{}"}}}}"#,
                json_escape(&line)
            ));
        }
    }

    let file_field = if existing_file {
        format!(
            "\"file\":\"{}\",",
            json_escape(&target_docx.to_string_lossy())
        )
    } else {
        String::new()
    };
    let script_json = format!(
        "{{{file_field}\"commands\":[{}],\"save\":[\"{}\"]}}",
        commands.join(","),
        json_escape(&target_docx.to_string_lossy())
    );
    fs::write(&script_path, script_json).map_err(|e| e.to_string())?;

    let output = silent_command(&cli)
        .arg("run")
        .arg("--script")
        .arg(&script_path)
        .output()
        .map_err(|e| format!("无法启动 wordcraft-cli：{e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        return Err(format!(
            "写入目标文档失败（请检查文档是否被独占锁定）：{} {}",
            stderr.trim(),
            stdout.trim()
        ));
    }

    if opts.open_if_not_running && !is_wordcraft_gui_running() {
        let gui = wordcraft_gui_path(wordcraft_dir);
        if gui.exists() {
            let _ = silent_command(&gui).arg(target_docx).spawn();
        }
    }

    let doc_name = target_docx
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("docx")
        .to_owned();
    let message = format!(
        "已插入 {} 篇文献：{}（{}）",
        papers.len(),
        plan.in_text,
        doc_name
    );

    Ok(InsertResult {
        message,
        citation_text: plan.in_text,
        doc_key: normalize_doc_key(target_docx),
        doc_name,
        paper_count: papers.len(),
        updated_registry: plan.updated_registry,
        reset_registry,
    })
}

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MsWordInsertMode {
    MergedCitation,
    EndNoteTempCitation,
    FormattedReference,
}

pub(crate) struct MsWordOptions<'a> {
    pub style: CitationStyle,
    pub mode: MsWordInsertMode,
    pub superscript: bool,
    pub include_bibliography: bool,
    pub bib_title: &'a str,
}

/// Insert merged citation directly at the current cursor/selection in Microsoft Word via COM:
/// - Reuses an already-open target document instead of opening duplicates.
/// - Explicitly sets `Font.Superscript = 1` or `0` on the inserted citation range only.
/// - Appends only newly cited entries to the single bibliography at the end of the document.
pub(crate) fn insert_into_active_ms_word(
    papers: &[Paper],
    target_docx: Option<&Path>,
    existing_registry: &HashMap<i64, usize>,
    options: MsWordOptions<'_>,
) -> Result<InsertResult, String> {
    let MsWordOptions {
        style,
        mode,
        superscript,
        include_bibliography,
        bib_title,
    } = options;
    if papers.is_empty() {
        return Err("请先选择至少一篇文献。".to_owned());
    }
    let plan = plan_citations(existing_registry, papers, style);
    let temp_dir = std::env::temp_dir()
        .join("local_paper_vault_msword")
        .join(std::process::id().to_string());
    fs::create_dir_all(&temp_dir).map_err(|e| e.to_string())?;

    let insert_text = match mode {
        MsWordInsertMode::MergedCitation => plan.in_text.clone(),
        MsWordInsertMode::EndNoteTempCitation => papers
            .iter()
            .map(endnote_temp_citation)
            .collect::<Vec<_>>()
            .join(" "),
        MsWordInsertMode::FormattedReference => papers
            .iter()
            .map(|p| format_reference(p, style))
            .collect::<Vec<_>>()
            .join("\r\n"),
    };

    let cite_file = temp_dir.join("cite_text.txt");
    fs::write(&cite_file, &insert_text).map_err(|e| e.to_string())?;
    let cite_path_esc = cite_file.to_string_lossy().replace('\'', "''");

    let bib_lines: Vec<String> = if include_bibliography && mode == MsWordInsertMode::MergedCitation
    {
        plan.newly_added
            .iter()
            .map(|(paper, num)| format_bibliography_line(paper, *num, style))
            .collect()
    } else {
        Vec::new()
    };
    let bib_file = temp_dir.join("bib_lines.txt");
    fs::write(&bib_file, bib_lines.join("\n")).map_err(|e| e.to_string())?;
    let bib_path_esc = bib_file.to_string_lossy().replace('\'', "''");
    let bib_title_esc = bib_title.replace('\'', "''");

    let target_activate = if let Some(path) = target_docx.filter(|p| !p.as_os_str().is_empty()) {
        let p_esc = path.to_string_lossy().replace('\'', "''");
        format!(
            "$targetPath = '{p_esc}'\n\
             if (-not (Test-Path -LiteralPath $targetPath -PathType Leaf)) {{throw '目标文件不存在，请先在 Word 中打开或新建文档。'}}\n\
             $targetPath = (Get-Item -LiteralPath $targetPath).FullName\n\
             $matched = $null\n\
             foreach ($d in $word.Documents) {{ if ($d.FullName -ieq $targetPath -and -not $d.ReadOnly) {{ $matched = $d; break }} }}\n\
             if ($null -eq $matched) {{\n\
               if ((Get-Process WINWORD -ErrorAction SilentlyContinue) -and -not (Test-Path -LiteralPath (Join-Path $word.Path 'WINWORD.EXE'))) {{\n\
                 $matched = [Runtime.InteropServices.Marshal]::BindToMoniker($targetPath)\n\
                 $word = $matched.Application\n\
               }} else {{ $matched = $word.Documents.Open($targetPath) }}\n\
             }}\n\
             if ($matched.ReadOnly -or $matched.FullName -ine $targetPath) {{throw '选定文档为只读或不是当前可写目标，请检查 Word 与 WPS 的打开状态。'}}\n\
             $matched.Activate()\n\
             if ($word.ActiveDocument.FullName -ine $targetPath) {{throw '无法激活选定文档，未写入引用。'}}\n"
        )
    } else {
        String::new()
    };

    let super_val = if superscript && mode == MsWordInsertMode::MergedCitation {
        1
    } else {
        0
    };

    let ps_script = format!(
        "$ErrorActionPreference = 'Stop'\n\
         try {{ $word = [Runtime.InteropServices.Marshal]::GetActiveObject('Word.Application') }} catch {{\n\
           Write-Error 'NO_ACTIVE_WORD'; exit 2\n\
         }}\n\
         {target_activate}\
         $doc = $word.ActiveDocument\n\
         if ($doc.ReadOnly) {{throw '当前文档为只读，未写入引用。'}}\n\
         $sel = $word.Selection\n\
         $citeText = [System.IO.File]::ReadAllText('{cite_path_esc}', [System.Text.Encoding]::UTF8)\n\
         $rng = $sel.Range\n\
         if ($rng.Start -ne $rng.End) {{ Add-Type -AssemblyName System.Windows.Forms; if ([System.Windows.Forms.MessageBox]::Show('插入引文会替换 Word 中选中的正文。是否继续？','FolioLab','YesNo','Warning','Button2') -ne 'Yes') {{ throw '已取消，选区未修改。' }} }}\n\
         $rng.Text = $citeText\n\
         $rng.Font.Superscript = {super_val}\n\
         $rng.Collapse(0)\n\
         $rng.Select()\n\
         $sel.Font.Superscript = 0\n\
         $bibRaw = [System.IO.File]::ReadAllText('{bib_path_esc}', [System.Text.Encoding]::UTF8).Trim()\n\
         if ($bibRaw.Length -gt 0) {{\n\
           $fullText = $doc.Content.Text\n\
           $bibStart = $doc.Content.End - 1\n\
           $endRng = $doc.Content\n\
           $endRng.Collapse(0)\n\
           if (-not ($fullText -match [regex]::Escape('{bib_title_esc}'))) {{\n\
             $endRng.InsertAfter(\"`r{bib_title_esc}\")\n\
             $endRng.Collapse(0)\n\
           }}\n\
           foreach ($line in ($bibRaw -split \"`n\")) {{\n\
             $clean = $line.Trim()\n\
             if ($clean.Length -gt 0 -and -not ($fullText -match [regex]::Escape($clean))) {{\n\
               $endRng.InsertAfter(\"`r$clean\")\n\
               $endRng.Collapse(0)\n\
             }}\n\
           }}\n\
           $doc.Range($bibStart, $doc.Content.End).Font.Superscript = 0\n\
         }}\n\
         Write-Output $doc.Name\n"
    );

    let ps_path = temp_dir.join("insert_word.ps1");
    // Windows PowerShell 5 reads a BOM-less .ps1 in the ANSI code page, corrupting
    // Chinese titles, bibliography headings and non-ASCII document/temp paths.
    fs::write(
        &ps_path,
        format!("\u{feff}[Console]::OutputEncoding = [Text.Encoding]::UTF8\n{ps_script}"),
    )
    .map_err(|e| e.to_string())?;

    let output = silent_command("powershell")
        .args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
            &ps_path.to_string_lossy(),
        ])
        .output()
        .map_err(|e| format!("无法调用 PowerShell：{e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        if stderr.contains("NO_ACTIVE_WORD") || stderr.contains("GetActiveObject") {
            return Err("未检测到已打开的 Microsoft Word，请先打开 Word 文档后重试。".to_owned());
        }
        return Err(format!("Microsoft Word 插入失败：{}", stderr.trim()));
    }

    let doc_name = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    let doc_name = if doc_name.is_empty() {
        "Microsoft Word".to_owned()
    } else {
        doc_name
    };
    let doc_key = target_docx
        .filter(|p| !p.as_os_str().is_empty())
        .map(normalize_doc_key)
        .unwrap_or_else(|| format!("msword:{}", doc_name.to_ascii_lowercase()));

    Ok(InsertResult {
        message: format!(
            "已插入 {} 篇文献：{}（{}）",
            papers.len(),
            insert_text,
            doc_name
        ),
        citation_text: insert_text,
        doc_key,
        doc_name,
        paper_count: papers.len(),
        updated_registry: plan.updated_registry,
        reset_registry: false,
    })
}
