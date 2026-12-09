<p align="center">
  <img src="assets/margin-icon.svg" alt="行间 MARGIN" width="104"/>
</p>

<h1 align="center">行间 · MARGIN</h1>

<p align="center">
  A focused Markdown reader in Rust, built on <a href="https://github.com/CleverCloud/mdr">mdr</a>.<br/>
  Native shell · system WebView · editorial reading surface.
</p>

<p align="center">
  <img src="docs/screenshots/light-demo.jpg" alt="行间阅读界面：左侧目录与正文" width="49%"/>
  <img src="docs/screenshots/dark-folder.jpg" alt="行间的深色主题与文件列表" width="49%"/>
</p>

行间保留了 mdr 的 Rust + 系统 WebView 架构、文件监听、搜索、Mermaid 渲染和三种后端，重做了 web 后端的阅读界面，并补上了文件夹浏览、异步图片加载和「网页图片链接直接渲染」这几条长文阅读里最常被需要的路径。

## 改动

- **打开文件夹 / 文件列表**：`mdr folder/` 直接扫描文件夹中的 Markdown，侧栏在「文件 / 目录」两个视图间切换；点击文件就地切换渲染，不需要重开窗口。文件按钮会调起系统文件夹选择器。
- **异步图片加载**：窗口先渲染 Markdown，远程图片交给 WebView 并行加载，并启用原生 `loading="lazy"`。慢网或长文档不会卡在图片下载上；加载中的图片有轻微占位底色。
- **左侧大标题导航**：只收录 H1–H3，滚动时自动高亮当前章节，支持标题筛选、点击平滑跳转和收起。
- **网页图片链接**：`![alt](https://…)` 正常异步加载；`[image](https://…/shot.png)`、粘贴的图片裸链接也会被识别为图片。若链接实际是普通网页或加载失败，会自动恢复成原来的链接。普通网页链接不会被误转成图片。
- **SVG 代码渲染**：```` ```svg ```` 或未标语言的 `<svg>…</svg>` 围栏会校验、转为矢量图嵌入页面，而不是显示源码。
- **内嵌图片**：本地相对路径、远程 URL、`data:` URI 都可用；独占段落的图片带放大预览。
- **阅读体验**：纸面 / 夜间两套主题、宋体长文排版、顶部阅读进度、专注模式、图片与 SVG 放大、代码复制、快捷键面板。
- **Web 后端优先**：`mdr file.md` 默认打开这套阅读界面；`gui` / `tui` 仍可用 `--features` 编译。

### 网页图片链接

AI 生成的文档经常把图片写成普通链接：`[image](https://…/shot.png)`，或者粘贴一个图片 URL。行间会把独占段落的远程链接先按图片加载，同时保留原链接作为失败回退；图标类链接（如 favicon）以 32px 的源图标呈现，而不是撑满正文。

<p align="center">
  <img src="docs/screenshots/mcp-linked-image.jpg" alt="MCP 文档中由网页链接渲染出的架构图" width="88%"/>
</p>

### 文件夹与文件列表

`mdr docs/` 会递归扫描 Markdown（跳过 `.git`、`target`、`node_modules` 等目录），默认显示文件列表。点击任意文件，页内替换正文、目录、文件高亮和窗口标题；文件夹按钮可换一个根目录。

<p align="center">
  <img src="docs/screenshots/folder-list.jpg" alt="行间的文件列表与文件夹切换" width="88%"/>
</p>

### 异步图片

窗口模式不再在 Rust 里同步下载远程图片，而是把 URL 交给 WebView；Markdown 先出现，图片随后按视口逐步加载。`--export html` 仍然内联所有图片，保持单文件离线可读。

<p align="center">
  <img src="docs/screenshots/async-images.jpg" alt="异步加载后的远程图片" width="88%"/>
</p>

## 运行

需要 Rust 1.95+（本项目在 1.98 上测试）。

```bash
cd mdr

# 打开演示文档
cargo run --release -- demo/reading.md

# 打开任意 Markdown
cargo run --release -- ../MCP.md

# 打开文件夹（显示文件列表）
cargo run --release -- ../

# 打开打包应用后再用文件夹按钮切换
open dist/行间.app

# 静态导出（单文件，远程图片全部内联，无外部资源）
cargo run --release -- --backend web --export html ../MCP.md > /tmp/mcp.html
```

不带参数运行（例如在资源管理器里双击 `mdr.exe`）会弹出文件选择框；取消对话框后，会打开随程序放置的 `demo/reading.md`（与 exe 同级，或 `target/<profile>` 往上两级的仓库根目录）；两者都不存在时安静退出。

默认只编译 `webview-backend`。需要另外两个后端时：

```bash
cargo run --release --features egui-backend,tui-backend -- --backend gui demo/reading.md
```

## macOS 应用

`dist/行间.app` 是已打包的 macOS 应用（Apple Silicon，版本 0.9.0）；可直接分发的是 `dist/行间-0.9.0-macos-arm64.zip`。直接打开会进入演示文档；也可以通过 Finder 的「打开方式」或：

```bash
# 打开应用（演示文档）
open dist/行间.app

# 用应用打开指定文档或文件夹
open -a "$PWD/dist/行间.app" /path/to/note.md
open -a "$PWD/dist/行间.app" /path/to/folder

# 重新打包
./scripts/package-macos.sh
```

## 快捷键

| 按键 | 操作 |
| --- | --- |
| `Ctrl/Cmd + F` | 在文档中查找 |
| `/` | 筛选左侧目录 |
| `Ctrl/Cmd + B` | 显示 / 收起目录 |
| `f` | 专注模式 |
| `t` | 切换浅色 / 深色 |
| `j` / `k`、`Space`、`g` / `G` | 滚动、翻页、回到开头 / 末尾 |
| `Ctrl/Cmd + +` / `-` / `0` | 缩放 |
| `?` | 快捷键面板 |
| `Esc` | 关闭搜索 / 帮助 / 图片预览 |

## 结构

```text
src/backend/webview.rs   系统 WebView、文件夹扫描、页面组装、图片加载、原生菜单
src/core/svg_code.rs     SVG 围栏识别、校验与安全嵌入
assets/page.html         阅读页模板
assets/reader.css        排版与主题
assets/reader.js         文件列表、目录、搜索、进度、图片、预览、复制
demo/reading.md          图文 + SVG + 代码 + 表格的演示文档
```

测试：

```bash
cargo test
```

## 上游与许可

本项目基于 [CleverCloud/mdr](https://github.com/CleverCloud/mdr)（MIT）改造，核心解析、Mermaid、图片下载、文件监听和安全过滤仍来自上游。原始设计文档见 [SPEC.md](SPEC.md)，变更记录见 [CHANGELOG.md](CHANGELOG.md)。

- 代码：MIT，见 [LICENSE](LICENSE)。
- 语法高亮：[highlight.js](https://highlightjs.org/)，BSD-3-Clause。
- 演示图片：Unsplash，图书馆书墙（`photo-1507842217343-583bb7270b66`）。
