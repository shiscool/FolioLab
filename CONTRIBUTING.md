# 参与 FolioLab 开发

**简体中文** · [English](CONTRIBUTING.en.md)

欢迎用中文或英文提交问题、翻译、文档和代码。先搜索[已有议题](https://github.com/shiscool/FolioLab/issues)，再[选择反馈类型](https://github.com/shiscool/FolioLab/issues/new/choose)。安全问题请[私密报告](https://github.com/shiscool/FolioLab/security/advisories/new)。参与前请阅读[行为准则](CODE_OF_CONDUCT.md)。

## 开始修改

1. 大功能、数据库变更和交互重设计请先开议题，说明使用场景。小修复可以直接提 PR。
2. Fork 仓库，克隆自己的副本，从最新的 `main` 创建分支，如 `git switch -c fix/reader-search`。一次 PR 解决一个问题。
3. 在 Windows x64 安装 [Rustup](https://rustup.rs/)、稳定版 MSVC 工具链、Visual Studio C++ 桌面开发组件和 Windows SDK。

## 提交前检查

在项目根目录打开 PowerShell，运行

```powershell
.\check.ps1
```

脚本检查 Rust 环境，安装 Clippy，优先使用 `runtime/windows-x64/pdfium.dll`。没有该文件时下载 CI 指定的 PDFium 并核对 SHA-256。脚本不会验证你已有的 DLL。它临时指定独立文库，结束后恢复环境变量。无需真实 AI 密钥。四项检查全部通过时退出码为 0。

已准备好 Clippy 与 PDFium 时，可单独运行出错的步骤。

```powershell
cargo +stable clippy --locked --all-targets
cargo +stable clippy --manifest-path server/Cargo.toml --locked --all-targets
cargo +stable test --locked -- --test-threads=2
cargo +stable test --manifest-path server/Cargo.toml --locked
```

## 提交 PR

- 按[界面规范](.agents/rules/egui-ui-alignment.md)复用现有控件。界面改动请检查中英文、深浅主题、窄窗口和键盘操作，附脱敏截图。
- 数据库变更请用文库副本验证升级，说明旧数据兼容、备份和恢复方法。修复缺陷时尽量补充回归测试。
- 不提交密钥、用户文库、私人 PDF、真实会话或编译产物。除非专门讨论发布，不修改版本号、更新源或发布工作流。
- 推送分支，向 `shiscool/FolioLab:main` 发起 PR。说明目的、验证结果和未验证项。纯文档变更可注明不适用。GitHub 将运行测试和 Clippy，首次贡献可能需维护者批准运行。收到反馈后继续推送到同一分支。
