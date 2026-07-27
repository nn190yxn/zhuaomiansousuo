# 资料索引

资料索引是一款面向 Windows 10/11 x64 的本地桌面应用，用来检索和整理散落在多个目录中的资料文件。应用扫描用户主动添加的目录，在本机 SQLite 中建立元数据索引，并持续跟踪文件新增、修改、移动和删除。

## 核心能力

- 按主题、文件名、路径、来源、扩展名和时间快速搜索本地资料。
- 识别文件名中的版本标记，将同一资料的多个版本自动归组。
- 提供待整理建议，并支持主题重命名、合并和版本拆分。
- 支持 TXT、Markdown、PDF、图片及 Office 文档预览。
- 调用默认程序打开文件、在 Explorer 中定位文件、经确认后移入回收站。
- 自动恢复未完成扫描，监听索引目录变化，保留暂时离线来源的已有索引。
- 导出和恢复本机 JSON 备份，保存界面主题、排序和工作区偏好。

默认索引的扩展名包括 `doc`、`docx`、`xls`、`xlsx`、`ppt`、`pptx`、`pdf`、`rtf`、`txt`、`md`、`csv` 和 `json`。其他扩展名可在索引位置设置中添加。

## 数据与隐私

资料索引采用本机离线架构，源码中没有上传、遥测或云同步服务。

- 常规扫描只读取文件系统元数据，不读取文档正文。
- SQLite 保存文件名、绝对路径、来源、扩展名、大小、创建/修改时间、可用状态和归组关系。
- 文档正文只在用户主动预览时临时进入当前桌面预览会话内存，关闭或切换预览后释放。
- JSON 备份包含索引元数据、来源路径、人工归组规则、扩展名规则和界面偏好。
- JSON 备份不包含原始文件、正文、预览内容、扫描历史和扫描错误。
- “移入回收站”会操作原文件；主题重命名、合并和拆分只调整索引关系。

绝对路径和备份文件可能包含用户名、部门名或项目名，请按本机敏感数据管理。

## 技术架构

```text
React 19 + TypeScript
        |
        | Tauri invoke / events
        v
Rust commands -> services -> repositories -> SQLite + FTS5
        |
        +-> Windows Shell / Preview Handler / file watcher
```

- `src/app/`：应用外壳、导航、全局索引状态和扫描事件。
- `src/features/`：搜索、来源管理、资料整理、预览和设置界面。
- `src/domain/`：前端模型与 Tauri 命令契约。
- `src/lib/commandClient.ts`：类型化 IPC 调用边界。
- `src-tauri/src/commands/`：Tauri 命令入口。
- `src-tauri/src/services/`：扫描、监听、搜索、归组、预览、备份和文件操作。
- `src-tauri/src/repositories/`：SQLite 查询与事务。
- `src-tauri/migrations/`：数据库 schema、FTS5 和索引迁移。

SQLite 启用外键、WAL 模式和 busy timeout。桌面应用以单实例运行并保存窗口状态。

## 环境要求

- Node.js 22 与 Corepack
- pnpm 11.17.0
- Rust stable，最低 Rust 1.77.2
- Tauri 2 对应平台的系统依赖
- Windows 安装包构建需要 x64 MSVC toolchain 和 Microsoft C++ Build Tools

## 本地开发

```bash
corepack enable
pnpm install --frozen-lockfile

# 仅启动浏览器界面预览
pnpm dev

# 启动完整 Tauri 桌面应用
pnpm run tauri:dev
```

Vite 浏览器页面用于界面预览。目录选择、扫描、文件操作、备份和 Windows Preview Handler 依赖 Tauri 桌面运行时。

## 质量检查

```bash
pnpm test
pnpm typecheck
pnpm build

cd src-tauri
cargo fmt --all -- --check
cargo test --locked
cargo clippy --locked --features desktop-app --all-targets -- -D warnings
```

测试覆盖前端命令映射、搜索筛选、来源管理、主题整理、预览、回收站确认、主题偏好，以及 Rust 侧扫描恢复、增量更新、文件监听、FTS 查询、路径边界、预览限制和 SQLite 仓储行为。

## Windows 安装包

在 Windows x64 MSVC 构建环境运行：

```powershell
corepack enable
pnpm install --frozen-lockfile
pnpm test
pnpm typecheck
pnpm build
pnpm run tauri:build:windows
```

安装器输出目录：

```text
src-tauri\target\x86_64-pc-windows-msvc\release\bundle\nsis\
src-tauri\target\x86_64-pc-windows-msvc\release\bundle\msi\
```

仓库的 `Build Windows Installers` GitHub Actions 工作流支持手动触发，也会在 `main` 分支更新后构建。普通构建可下载保留 14 天的 `document-index-windows-installers-0.1.0` Artifact。

推送 `v*` 版本标签时，工作流会创建长期保留的 GitHub Release，并上传 NSIS `.exe`、WiX `.msi` 和 `checksums-sha256.txt`：

```bash
git tag v0.1.0
git push origin v0.1.0
```

下载页面：<https://github.com/nn190yxn/zhuaomiansousuo/releases>

安装行为：

- NSIS 按当前 Windows 用户安装，提供简体中文和英文语言选择。
- MSI 使用简体中文。
- 设备缺少 WebView2 时，安装器会联网下载 bootstrapper。
- 本机数据目录为 `%APPDATA%\com.document.index\`。
- SQLite 文件为 `%APPDATA%\com.document.index\document-index.sqlite3`。

当前构建使用 `--no-sign`，安装包未配置 Authenticode 代码签名。对外分发前应配置证书和可信时间戳。

## 预览边界

- TXT、Markdown、CSV、JSON 和 RTF 以文本方式预览。
- DOCX、XLSX 和 PPTX 提取文本分节，不保留完整排版、图表、公式或动画。
- DOC、XLS 和 PPT 使用 Windows 已注册的 Preview Handler，能力取决于 Office 或相关查看器。
- PDF 预览依赖 WebView2 的 PDF 支持。
- 图片需先添加对应扩展名规则后进入索引。

## Windows 实机验收

1. 在 Windows 10 x64 和 Windows 11 x64 验证 NSIS、MSI 安装与卸载。
2. 验证 DOC/XLS/PPT Preview Handler、PDF、Office Open XML 和图片预览。
3. 验证默认程序打开、Explorer 定位、批量移入回收站和恢复。
4. 验证本地盘、网络盘与可移动磁盘的监听、断开和恢复。
5. 验证 125%/150% 显示缩放和多显示器原生预览区域。
6. 导出并恢复备份，确认正文未进入 JSON、SQLite 和日志。
7. 记录安装器 SHA-256、应用版本、Windows 版本和 Preview Handler 版本。
