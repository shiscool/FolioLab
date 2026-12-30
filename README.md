# FolioLab

> 科研文献阅读、管理与 AI 协作工作台。  
> An academic paper reader, library manager, and AI research workbench.

[![Release](https://img.shields.io/github/v/release/shiscool/FolioLab?color=orange)](https://github.com/shiscool/FolioLab/releases)
[![Platform](https://img.shields.io/badge/Platform-Windows%20x64-blue.svg)](#快速开始--quick-start)
[![License: MIT](https://img.shields.io/badge/License-MIT-green.svg)](./LICENSE)

---

## 核心功能 / Features

### 文献管理与阅读
- **多源一键 / 批量补全元数据**：基于 DOI、arXiv ID 或论文标题自动检索 Semantic Scholar、DBLP、OpenAlex、Crossref 与 arXiv，支持单篇或按全部文献 / 选中项 / 指定合集批量补全标题、作者、期刊/会议、年份、卷期页码、DOI 与摘要（默认跳过已完整文献，状态栏实时显示进度）。
- **树状嵌套合集**：支持多级「大合集 / 小合集」分类管理，支持拖拽自由重组层级结构。
- **可定制文献列表**：支持自由拖拽表格列宽与左右侧栏宽度、自定义显示/隐藏列，以及列表内一键切换阅读状态（待读 / 阅读中 / 已读）。
- **内置 PDF 精读与批注**：支持多标签连续滚动阅读、大纲跳转与流畅缩放，提供划词、高亮、下划线、删除线、框选与便利贴批注，并支持自定义快捷键、右键菜单与撤销/重做。
- **全文查找与个人书签**　在 PDF 阅读器按 `Ctrl+F` 搜索全文，按 `Ctrl+B` 收藏当前页。重启时恢复阅读位置、分屏和独立窗口。
- **文献编辑保护**　切换文献保留未提交草稿。联网补全保护手填信息，回收站在永久删除前再次核对所选文献。

### 自定义 AI 助手
- **零绑定自由接入**：兼容任意 OpenAI 格式 API，填入自己的 Base URL、API Key 与模型即可使用；Windows 下支持本地加密保存密钥。
- **全论文上下文对话**　文库与阅读器均支持基于 PDF 相关段落和元数据提问。在阅读器可用 `Ctrl+Q` 引用选中文字，再结合批注追问。
- **独立 AI Markdown 论文总结**：支持将「AI 总结全文」保存为独立 `.md` 文档，提供确认保存与撤销机制，并可在文献列表右侧一键打开 Markdown 预览与编辑窗口。
- **自定义提示词**：支持自定义「AI 总结全文」与「AI 对话」的系统提示词并自动保存。
- **AI 智能整理合集**：支持「智能二级树状 / 仅归入已有合集 / 指定树状合集」三种模式自动归类；整理后进入对应合集可逐篇点击 `✓` 接受或 `×` 退回（也支持一键全部接受），避免误改已有分类。
- **长文原文溯源**　按页分段读取并筛选原文。单击已核对的引用页码跳转至 PDF，临时高亮对应文字。预览总结后也可追加到笔记。
- **本地 AI 历史**　分文献保存和检索问答，支持关闭保存与清除历史。详见[阅读工作区与 AI 原文核对](docs/reader-and-ai.md)。

### 界面与个性化
- **无边框双主题界面**：一体化图标顶栏，内置「暖纸浅色」与高对比度「暖炭深色」双主题，支持中英双语切换。
- **动态背景与自定义壁纸**：内置「极光粒子」「静谧星尘」动态背景并支持导入本地图片壁纸，可分区域勾选生效范围（左侧导航栏 / 中间文献列表 / 右侧工作区）并调节背景强度。

---

## 实验性功能 / Experimental

> [!NOTE]
> 以下功能已完成基础实现，但**尚未经过充分的真实环境端到端测试**，欢迎体验并通过 Issue 反馈问题。

- **双语对照翻译**：支持 Google 翻译与自定义 AI 翻译、划词右侧即时译文，以及保留原论文分栏与段落排版的「左右 / 上下」双语分屏对照（支持双侧同步滚动与批注）。
- **云端 / 局域网群组共享与共读聊天室**：支持自建免域名、免备案的公网 `IP:Port` 多房间云端服务端（见 [deploy/SERVER-DEPLOY.md](./deploy/SERVER-DEPLOY.md)）与云端账号登录（跨设备自动恢复已建/已加群组、各群组独立用户名与解散群组），也保留局域网直连托管模式。
- **EndNote 互导与书目交换**：支持导入/导出 EndNote（`.enw` / `.xml`）、RIS、BibTeX 与 CSV，以及复制 EndNote 临时引用标记。
- **Word / WordCraft 参考文献插入**：支持 GB/T 7714 等引文格式预览与上标/非上标切换，可向 Microsoft Word 光标处或 WordCraft `.docx` 文档插入引文并自动维护文末参考文献表。

---

## 快速开始 / Quick Start

### 直接下载运行（Windows x64 推荐）
前往 **[Releases](https://github.com/shiscool/FolioLab/releases)** 下载 `FolioLab.exe`——免安装、免解压，双击即可使用。
不要存放在C盘或其他管理员目录下，避免更新失败

### 从源码编译
需要 Rust 工具链（推荐 1.80+）。如需内置 PDF 渲染支持，可将 [pdfium-binaries](https://github.com/bblanchon/pdfium-binaries) 中的 `pdfium.dll` 放置于 `runtime/windows-x64/pdfium.dll` 后再执行编译：

```bash
git clone https://github.com/shiscool/FolioLab.git
cd FolioLab
cargo test
cargo build --release
```

---

## 开源协议 / License

本项目基于 [MIT License](./LICENSE) 开源。
