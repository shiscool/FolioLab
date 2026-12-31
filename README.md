# FolioLab

**简体中文** · [English](README.en.md)

在同一个窗口里整理文献、精读 PDF、做批注，并从 AI 回答跳回原文核对。文库保存在本机，AI 和群组协作按需启用。

[![Release](https://img.shields.io/github/v/release/shiscool/FolioLab?color=00796b)](https://github.com/shiscool/FolioLab/releases/latest) [![CI](https://github.com/shiscool/FolioLab/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/shiscool/FolioLab/actions/workflows/ci.yml) [![MIT](https://img.shields.io/badge/license-MIT-blue)](LICENSE)

**[下载 Windows x64 版 · FolioLab.exe](https://github.com/shiscool/FolioLab/releases/latest/download/FolioLab.exe)** · [版本说明与校验文件](https://github.com/shiscool/FolioLab/releases/latest) · [反馈问题](https://github.com/shiscool/FolioLab/issues/new/choose)

## 读第一篇论文

1. 把 `FolioLab.exe` 放进你有写入权限的文件夹，双击运行。无需安装，请避开需要管理员权限的目录，方便后续更新。
2. 导入 PDF，双击文献打开。试试[示例论文](tests/fixtures/evidence-study.pdf)，按 `Ctrl+F` 搜索 `120 MHz`，用 `Enter` 或 `F3` 跳到下一处。
3. 按 `Ctrl+B` 收藏当前页。下次打开可恢复阅读位置、缩放、分屏和独立窗口。
4. 可选用兼容 OpenAI 接口的模型。在设置里填入服务地址、密钥和模型名。选中文字按 `Ctrl+Q` 提问，点击回答中的页码核对原文。

## 功能一览

| 场景 | 可以做什么 |
| --- | --- |
| 整理文献 | 拖放整理多级合集，自定义列表列宽、显示字段和阅读状态。按 DOI、arXiv ID 或标题，从 Semantic Scholar、DBLP、OpenAlex、Crossref 和 arXiv 单篇或批量补全元数据。 |
| 精读 PDF | 多标签连续阅读、大纲跳转、全文查找、个人书签、高亮、下划线、删除线、框选和便利贴。支持自定义快捷键与撤销重做。 |
| 保护编辑内容 | 切换文献保留草稿，补全时保护手填信息，永久删除前核对回收站选择。 |
| 使用 AI | 自定义提示词，按文献检索或清除本地历史。长文按页选取相关段落，总结可预览、另存 Markdown 或追加到笔记。AI 推荐的合集归类可逐项接受或退回。 |
| 个性化 | 中英界面、浅色与深色主题、主题色、动态背景和自定义壁纸。可设置关闭时最小化到托盘。 |

> 使用远程模型时，问题、相关段落和上下文会发送给你选择的服务。处理未发表材料前请确认共享权限。可以在 AI 设置中关闭后续历史保存。 [阅读工作区与 AI 原文核对](docs/reader-and-ai.md)

## 实验性功能

- **翻译**　Google 或自选 AI 翻译、划词翻译、左右或上下双语对照、同步滚动和批注。
- **社区与共读**　公开文库、个人主页、讨论、局域网共享和自建云端群组。参见[服务端部署](deploy/SERVER-DEPLOY.md)。
- **引文与写作**　交换 EndNote、RIS、BibTeX 和 CSV 数据，复制 EndNote 临时引用。预览 GB/T 7714 等格式，在 Word 或 WordCraft 中插入引文并维护参考文献表。

这些功能仍需更多真实场景验证，欢迎提交可复现的反馈。

## 从源码构建

在 Windows x64 安装 Git、Rust stable（MSVC）和 Visual Studio C++ 生成工具。用 PowerShell 运行以下命令。一键检查会准备 Clippy 与 PDFium，并运行桌面端和服务端检查。

```powershell
git clone https://github.com/shiscool/FolioLab.git
cd FolioLab
.\check.ps1
cargo +stable build --release --locked
```

生成文件位于 `target/release/FolioLab.exe`.

[贡献指南](CONTRIBUTING.md) · [行为准则](CODE_OF_CONDUCT.md) · [安全报告](SECURITY.md) · [无障碍反馈](ACCESSIBILITY.md) · [MIT](LICENSE)
