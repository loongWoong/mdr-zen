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
- **多标签页**：文件列表右键「在新标签页打开」，右侧可同时保留多个文档；标签栏支持切换、关闭（中键也可关闭），每个标签各自记住滚动位置、目录和分栏状态。当前文档再次被打开时直接切到已有标签，不会重复。
- **分页分栏预览**：文件右键「双栏预览 / 三栏预览」，把一份文档按屏幕高度分页，后面的栏目接着前面的尾部排成并排多栏；滚轮、`Space` / `PgDn`、`j` / `k` 逐屏右移，一屏可以同时读完好几页。顶栏的栏数按钮在单栏 / 双栏 / 三栏之间循环。
- **左右对比**：文件右键「与当前文档左右对比」，两个文档并排渲染，各自独立滚动；点击任一侧即切换侧栏目录、阅读进度和窗口标题，顶部「退出对比」回到单文档阅读。标签页右键也能把任意两个已打开的标签组成对比；退出对比后两个文档仍留在标签栏里。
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

`dist/行间.app` 是已打包的 macOS 应用（Apple Silicon，版本 0.9.0）；可直接分发的是 `dist/行间-0.9.0-macos-arm64.zip`。

### 环境

- macOS 12+
- Xcode Command Line Tools：`xcode-select --install`
- Rust 1.95+
- 系统 WebKit（macOS 自带，无需安装）

### Cargo 编译 / 打包命令

在仓库根目录执行：

```bash
# 发布构建（与 scripts/package-macos.sh 使用的命令一致）
cargo build --release --locked \
  --no-default-features --features webview-backend

# 构建产物
./target/release/mdr demo/reading.md
./target/release/mdr .
```

生成的可执行文件位于：

```text
target/release/mdr
```

默认特性本身只有 `webview-backend`，所以 `cargo build --release` 也可以；显式写出 feature 可以避免以后默认特性变化时误编译其他后端。

安装到 `~/.cargo/bin`：

```bash
cargo install --path . --locked \
  --no-default-features --features webview-backend

mdr demo/reading.md
```

### 打包 .app / .zip

```bash
./scripts/package-macos.sh
```

脚本会调用上面的 Cargo 发布构建，然后生成：

```text
dist/行间.app
dist/行间-0.9.0-macos-arm64.zip
```

`dist/行间.app` 可直接双击；也可以从终端打开：

```bash
# 打开应用（演示文档）
open dist/行间.app

# 用应用打开指定文档或文件夹
open -a "$PWD/dist/行间.app" /path/to/note.md
open -a "$PWD/dist/行间.app" /path/to/folder
```

## Windows 打包与安装

Windows 版使用系统自带的 WebView2 渲染，不需要 GTK 或 Node.js。编译前需要：

- Windows 10/11 x64；
- Rust 1.95+ 和 MSVC 工具链（安装 Rust 时勾选「Desktop development with C++」，或在 Visual Studio Build Tools 里安装「使用 C++ 的桌面开发」）；
- WebView2 Runtime（Windows 11 自带；Windows 10 上若尚未安装，可运行 `winget install Microsoft.EdgeWebView2Runtime`）。

### 编译

在仓库根目录：

```powershell
cargo build --release
.\target\release\mdr.exe demo\reading.md
.\target\release\mdr.exe .\docs
```

需要与 CI 一样显式指定 Windows target 时：

```powershell
rustup target add x86_64-pc-windows-msvc
cargo build --release --target x86_64-pc-windows-msvc
.\target\x86_64-pc-windows-msvc\release\mdr.exe demo\reading.md
```

### 打包 zip

与发布工作流一致，把 `mdr.exe` 和 `LICENSE` 打成一个压缩包：

```powershell
$release = "target\release"   # 指定 target 时改成 target\x86_64-pc-windows-msvc\release
Copy-Item LICENSE $release -Force
Compress-Archive -Path "$release\mdr.exe", "$release\LICENSE" `
  -DestinationPath "mdr-x86_64-pc-windows-msvc.zip" -Force
```

解压后双击 `mdr.exe` 即可运行；把 `mdr.exe` 放在任意目录都能直接启动。项目不提供 MSI 安装程序，发布物就是这个 zip 便携包。

### 安装

**方式一：cargo install**（适合已经装好 Rust 的机器）

```powershell
cargo install --path . --locked
mdr demo\reading.md
```

可执行文件会装到 `%USERPROFILE%\.cargo\bin\mdr.exe`，这个目录通常已经在 `PATH` 中。升级时加 `--force`，卸载用：

```powershell
cargo install --path . --locked --force   # 重新安装 / 升级
cargo uninstall mdr                       # 卸载
```

**方式二：便携安装**（复制到用户目录并加入用户 PATH）

```powershell
$dest = Join-Path $env:LOCALAPPDATA "Programs\mdr"
New-Item -ItemType Directory -Force $dest | Out-Null
Copy-Item .\target\release\mdr.exe $dest -Force   # 指定 target 时改成 target\x86_64-pc-windows-msvc\release\mdr.exe
$userPath = [Environment]::GetEnvironmentVariable("Path", "User")
if ($userPath -notlike "*$dest*") {
  [Environment]::SetEnvironmentVariable("Path", "$userPath;$dest", "User")
}
```

重开一个终端后即可在任意目录运行：

```powershell
mdr demo\reading.md
```

可选：在开始菜单创建快捷方式：

```powershell
$shell = New-Object -ComObject WScript.Shell
$shortcut = $shell.CreateShortcut((Join-Path ([Environment]::GetFolderPath("Programs")) "行间.lnk"))
$shortcut.TargetPath = Join-Path $dest "mdr.exe"
$shortcut.Save()
```

卸载：

```powershell
Remove-Item (Join-Path $env:LOCALAPPDATA "Programs\mdr") -Recurse -Force
# 再从「用户环境变量 Path」中删除对应目录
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
assets/reader.js         文件列表、标签页、分栏分页、左右对比、目录、搜索、进度、图片、预览、复制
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
