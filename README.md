<p align="center">
  <img src="assets/margin-icon.svg" alt="行间 MARGIN" width="104"/>
</p>

<h1 align="center">行间 · MARGIN</h1>

<p align="center">
  A focused Markdown reader in Rust, built on <a href="https://github.com/CleverCloud/mdr">mdr</a>.<br/>
  Native shell · system WebView · editorial reading surface.
</p>

<p align="center">
  <img src="docs/screenshots/light-overview.jpg" alt="行间阅读界面：左侧目录与正文" width="49%"/>
  <img src="docs/screenshots/dark-overview.jpg" alt="行间的深色主题" width="49%"/>
</p>

行间保留了 mdr 的 Rust + 系统 WebView 架构、文件监听、搜索、Mermaid 渲染和三种后端，重做了 web 后端的阅读界面，并补上了「网页图片链接直接渲染」这条对 AI 生成文档很常见的路径。

## 改动

- **左侧大标题导航**：只收录 H1–H3，滚动时自动高亮当前章节，支持标题筛选、点击平滑跳转和收起。
- **网页图片链接**：`![alt](https://…)` 继续内联下载；此外 `[image](https://…/shot.png)`、粘贴的图片裸链接也会被识别、下载并渲染。普通网页链接不会被误转成图片。
- **SVG 代码渲染**：```` ```svg ```` 或未标语言的 `<svg>…</svg>` 围栏会校验、转为矢量图嵌入页面，而不是显示源码。
- **内嵌图片**：本地相对路径、远程 URL、`data:` URI 都可用；独占段落的图片带放大预览。
- **阅读体验**：纸面 / 夜间两套主题、宋体长文排版、顶部阅读进度、专注模式、图片与 SVG 放大、代码复制、快捷键面板。
- **Web 后端优先**：`mdr file.md` 默认打开这套阅读界面；`gui` / `tui` 仍可用 `--features` 编译。

### 网页图片链接

AI 生成的文档经常把图片写成普通链接：`[image](https://…/shot.png)`，或者粘贴一个图片 URL。行间会检查独占段落的远程链接，只有响应确实是图片时才内联渲染；普通网页链接不会被误转。图标类链接（如 favicon）会以 32px 的源图标呈现，而不是撑满正文。

<p align="center">
  <img src="docs/screenshots/mcp-linked-image.jpg" alt="MCP 文档中由网页链接渲染出的架构图" width="88%"/>
</p>

## 运行

需要 Rust 1.95+（本项目在 1.98 上测试）。

```bash
cd mdr

# 打开演示文档
cargo run --release -- demo/reading.md

# 打开任意 Markdown
cargo run --release -- ../MCP.md

# 静态导出（单文件，无外部资源）
cargo run --release -- --backend web --export html ../MCP.md > /tmp/mcp.html
```

默认只编译 `webview-backend`。需要另外两个后端时：

```bash
cargo run --release --features egui-backend,tui-backend -- --backend gui demo/reading.md
```

## macOS 应用

`dist/行间.app` 是已打包的 macOS 应用（Apple Silicon）。直接打开会进入演示文档；也可以通过 Finder 的「打开方式」或：

```bash
# 打开应用（演示文档）
open dist/行间.app

# 用应用打开指定文档
open -a "$PWD/dist/行间.app" /path/to/note.md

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
src/backend/webview.rs   系统 WebView、页面组装、图片链接展开、原生菜单
src/core/svg_code.rs     SVG 围栏识别、校验与安全嵌入
assets/page.html         阅读页模板
assets/reader.css        排版与主题
assets/reader.js         目录、搜索、进度、图片、预览、复制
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
