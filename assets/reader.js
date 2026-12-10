/* 行间 / MARGIN — page behaviour: outline, progress, media, search, shortcuts. */
(function () {
  "use strict";

  var page = window.__MDR_PAGE__ || {};
  var doc = document;
  var root = doc.documentElement;

  function $(selector, scope) { return (scope || doc).querySelector(selector); }
  function $$(selector, scope) { return Array.prototype.slice.call((scope || doc).querySelectorAll(selector)); }

  function toast(message) {
    var node = $("#toast");
    if (!node) return;
    node.textContent = message;
    node.classList.add("is-visible");
    window.clearTimeout(toast._timer);
    toast._timer = window.setTimeout(function () { node.classList.remove("is-visible"); }, 1600);
  }
  window.mdrNotify = toast;

  /* ---------------------------------------------------------------- meta */
  var tabs = {};
  var tabOrder = [];
  var activePath = "";
  var lastFolderSignature = null;
  var split = null;
  var pendingSplit = null;

  function metaPath(meta) {
    return (meta && (meta.filePath || meta.path)) || "";
  }

  function folderSignature(folder) {
    if (!folder) return "";
    var files = folder.files || [];
    var rels = [];
    for (var i = 0; i < files.length; i++) rels.push(files[i].rel);
    return folder.path + "\n" + folder.label + "\n" + rels.join("\n");
  }

  function updateFolderLabels(folder) {
    var name = $("#folderName");
    var path = $("#folderPath");
    if (!folder) {
      if (name) name.textContent = "";
      if (path) { path.textContent = ""; path.title = ""; }
      return;
    }
    if (name) name.textContent = folder.label;
    if (path) { path.textContent = folder.path; path.title = folder.path; }
  }

  function syncActiveFile(meta) {
    var path = metaPath(meta);
    $$(".file-link[data-file-path]").forEach(function (link) {
      var active = link.dataset.filePath === path;
      link.classList.toggle("is-active", active);
      if (active) link.setAttribute("aria-current", "page");
      else link.removeAttribute("aria-current");
    });
  }

  function updateMeta(meta) {
    if (!meta) return;
    page = meta;
    var file = $("#sidebarFile");
    var path = $("#sidebarPath");
    var crumb = $("#crumbFile");
    var readout = $("#topReadout");
    if (file) file.textContent = meta.fileName;
    if (crumb) crumb.textContent = meta.fileName;
    if (path) { path.textContent = meta.dir; path.title = meta.path; }
    if (readout) readout.textContent = meta.charsLabel + " · " + meta.readLabel;
    doc.title = meta.title + " · 行间";
    if (!split) {
      var mode = $(".crumb-mode");
      if (mode) mode.textContent = "阅读模式";
    }
    if (folderSignature(meta.folder) !== lastFolderSignature) {
      renderFileList(meta);
    } else {
      updateFolderLabels(meta.folder);
      syncActiveFile(meta);
    }
  }

  function activeContent() {
    return doc.querySelector(".content.is-active") || $(".content");
  }

  function activeTab() {
    return tabs[activePath] || null;
  }

  function isColumnMode() {
    var state = activeTab();
    return !split && doc.body.classList.contains("column-mode") && !!state && state.columns > 1;
  }

  function isSplitMode() {
    return !!split;
  }

  function splitPeer(path) {
    return !!split && (path === split.left || path === split.right);
  }

  function countToc(tocHtml) {
    var matches = (tocHtml || "").match(/<li class="toc-h/g);
    return matches ? matches.length : 0;
  }

  /* ------------------------------------------------------------- sidebar */
  var sidebarView = "outline";

  function post(message) {
    if (window.ipc && window.ipc.postMessage) {
      window.ipc.postMessage(message);
      return true;
    }
    toast("此操作只在行间窗口内可用");
    return false;
  }

  function setSidebarView(view) {
    if (view === "files" && !page.folder) view = "outline";
    sidebarView = view;
    $$(".sidebar-tab").forEach(function (tab) {
      var active = tab.dataset.view === view;
      tab.classList.toggle("is-active", active);
      tab.setAttribute("aria-selected", active ? "true" : "false");
    });
    $$(".sidebar-view").forEach(function (panel) {
      panel.classList.toggle("is-active", panel.dataset.view === view);
    });
    var input = $("#outlineFilter");
    if (input) {
      input.value = "";
      input.placeholder = view === "files" ? "筛选文件" : "筛选标题";
      input.setAttribute("aria-label", input.placeholder);
    }
    filterSidebar();
    updateOutlineCount();
    updateFileCount();
  }

  function renderFileList(meta) {
    var list = $("#fileList");
    var tab = $('.sidebar-tab[data-view="files"]');
    var empty = $("#fileEmpty");
    var folder = meta && meta.folder;
    if (!list) return;
    list.innerHTML = "";
    if (!folder) {
      if (tab) tab.hidden = true;
      if (empty) empty.hidden = true;
      if (sidebarView === "files") setSidebarView("outline");
      lastFolderSignature = "";
      return;
    }
    if (tab) tab.hidden = false;
    updateFolderLabels(folder);

    folder.files.forEach(function (file) {
      var li = doc.createElement("li");
      var link = doc.createElement("a");
      link.className = "file-link";
      link.href = "#";
      link.dataset.filePath = file.path;
      link.title = file.rel;
      if (file.path === metaPath(meta)) {
        link.classList.add("is-active");
        link.setAttribute("aria-current", "page");
      }
      var icon = doc.createElement("span");
      icon.className = "file-icon";
      icon.textContent = "MD";
      var copy = doc.createElement("span");
      copy.className = "file-copy";
      var fileName = doc.createElement("span");
      fileName.className = "file-name";
      fileName.textContent = file.name;
      copy.appendChild(fileName);
      if (file.dir && file.dir !== ".") {
        var fileDir = doc.createElement("span");
        fileDir.className = "file-dir";
        fileDir.textContent = file.dir;
        copy.appendChild(fileDir);
      }
      link.appendChild(icon);
      link.appendChild(copy);
      li.appendChild(link);
      list.appendChild(li);
    });
    if (empty) empty.hidden = folder.files.length !== 0;
    lastFolderSignature = folderSignature(folder);
    filterFiles();
    updateFileCount();
  }

  function visibleFileItems() {
    return $$("#fileList li").filter(function (li) { return !li.hidden; });
  }

  function updateFileCount() {
    var count = $("#fileCount");
    if (!count) return;
    var total = $$("#fileList li").length;
    var query = sidebarView === "files" && $("#outlineFilter")
      ? $("#outlineFilter").value.trim()
      : "";
    count.textContent = query ? String(visibleFileItems().length) + "/" + String(total) : String(total);
  }

  function filterFiles() {
    var empty = $("#fileEmpty");
    var input = $("#outlineFilter");
    if (!input) return;
    var query = sidebarView === "files" ? input.value.trim().toLowerCase() : "";
    var shown = 0;
    $$("#fileList li").forEach(function (li) {
      var link = li.querySelector("a");
      var text = (link && (link.title + " " + link.textContent) || "").toLowerCase();
      var match = !query || text.indexOf(query) !== -1;
      li.hidden = !match;
      if (match) shown++;
    });
    if (empty) empty.hidden = shown !== 0;
    updateFileCount();
  }

  function filterSidebar() {
    if (sidebarView === "files") filterFiles();
    else filterOutline();
  }

  /* ------------------------------------------------------------- outline */
  var headings = [];
  var navLinks = {};

  function collectHeadings() {
    var scope = activeContent();
    headings = scope ? $$("h1[id], h2[id], h3[id]", scope) : [];
    navLinks = {};
    $$("#tocList a").forEach(function (link) {
      var href = link.getAttribute("href") || "";
      if (href.charAt(0) === "#") navLinks[href.slice(1)] = link;
    });
    updateOutlineCount();
  }

  function visibleTocItems() {
    return $$("#tocList li").filter(function (li) { return !li.hidden; });
  }

  function updateOutlineCount() {
    var count = $("#outlineCount");
    if (!count) return;
    var total = $$("#tocList li").length;
    var query = sidebarView === "outline" && $("#outlineFilter")
      ? $("#outlineFilter").value.trim()
      : "";
    count.textContent = query ? String(visibleTocItems().length) + "/" + String(total) : String(total);
  }

  function setActive(id) {
    var top = $("#outlineTop");
    if (top) top.classList.toggle("active", id === "top");
    Object.keys(navLinks).forEach(function (key) {
      navLinks[key].classList.toggle("active", key === id);
      if (key === id) navLinks[key].setAttribute("aria-current", "location");
      else navLinks[key].removeAttribute("aria-current");
    });
    var active = navLinks[id];
    var nav = $(".outline");
    if (active && nav) {
      var linkRect = active.getBoundingClientRect();
      var navRect = nav.getBoundingClientRect();
      if (linkRect.top < navRect.top + 4 || linkRect.bottom > navRect.bottom - 4) {
        nav.scrollTop += linkRect.top - navRect.top - navRect.height / 2 + linkRect.height / 2;
      }
    }
  }

  function updateActiveHeading() {
    if (!headings.length) { setActive("top"); return; }
    var current = null;
    if (isColumnMode() || split) {
      current = headingAtReadingPosition();
      setActive(current ? current.id : "top");
      return;
    }
    var marker = window.scrollY + 126;
    for (var j = 0; j < headings.length; j++) {
      var top = headings[j].getBoundingClientRect().top + window.scrollY;
      if (top <= marker) current = headings[j];
      else break;
    }
    if (window.innerHeight + window.scrollY >= doc.documentElement.scrollHeight - 4) {
      current = headings[headings.length - 1];
    }
    if (window.scrollY < 36) {
      setActive("top");
      return;
    }
    setActive(current ? current.id : "top");
  }

  // The heading whose section holds the top-left of the reading surface: the
  // leftmost visible column in paged mode, the top of the focused pane in
  // comparison mode.
  function headingAtReadingPosition() {
    var scope = activeContent();
    if (!scope) return null;
    var best = null;
    if (split) {
      var paneTop = scope.getBoundingClientRect().top;
      var marker = scope.scrollTop + 96;
      for (var i = 0; i < headings.length; i++) {
        var y = headings[i].getBoundingClientRect().top - paneTop + scope.scrollTop;
        if (y <= marker) best = headings[i];
        else break;
      }
      return best;
    }
    var body = scope.querySelector(".doc-body") || scope;
    var style = window.getComputedStyle(body);
    var gap = parseFloat(style.columnGap) || 0;
    var count = (activeTab() && activeTab().columns) || 2;
    var inner = body.clientWidth;
    if (inner <= 0) return null;
    var columnWidth = (inner - gap * (count - 1)) / count;
    var step = columnWidth + gap;
    var bodyLeft = body.getBoundingClientRect().left;
    var readingX = scope.scrollLeft;
    var bestX = -1;
    for (var k = 0; k < headings.length; k++) {
      var rect = headings[k].getBoundingClientRect();
      var x = rect.left - bodyLeft;
      if (x <= readingX + step * 0.25 && x > bestX) {
        best = headings[k];
        bestX = x;
      }
    }
    return best;
  }

  function scrollToId(id) {
    if (id === "top" || !id) {
      if (isColumnMode()) {
        var scope = activeContent();
        if (scope) scope.scrollTo({ left: 0, behavior: "smooth" });
      } else {
        window.scrollTo({ top: 0, behavior: "smooth" });
      }
      setActive("top");
      return;
    }
    var el = doc.getElementById(id);
    if (!el) return;
    el.scrollIntoView({ behavior: "smooth", block: "start", inline: "start" });
    setActive(id);
  }

  function filterOutline(preserveActive) {
    var input = $("#outlineFilter");
    var empty = $("#outlineEmpty");
    if (!input) return;
    var query = input.value.trim().toLowerCase();
    var shown = 0;
    $$("#tocList li").forEach(function (li) {
      var link = li.querySelector("a");
      var text = (link && link.textContent || "").toLowerCase();
      var match = !query || text.indexOf(query) !== -1;
      li.hidden = !match;
      if (match) shown++;
    });
    if (empty) empty.hidden = shown !== 0;
    updateOutlineCount();
  }

  function focusOutline() {
    var input = $("#outlineFilter");
    if (!input) return;
    if (doc.body.classList.contains("toc-hidden")) toggleSidebar();
    input.focus();
    input.select();
  }

  /* ------------------------------------------------------------ progress */
  var progressQueued = false;

  function updateProgress() {
    var max;
    var position;
    if (split) {
      var focused = tabs[split.focus];
      max = focused ? focused.el.scrollHeight - focused.el.clientHeight : 0;
      position = focused ? focused.el.scrollTop : 0;
    } else if (isColumnMode()) {
      var scope = activeContent();
      max = scope ? scope.scrollWidth - scope.clientWidth : 0;
      position = scope ? scope.scrollLeft : 0;
    } else {
      max = doc.documentElement.scrollHeight - window.innerHeight;
      position = window.scrollY;
    }
    var ratio = max > 0 ? Math.min(1, Math.max(0, position / max)) : ((isColumnMode() || split) ? 1 : 0);
    var pct = Math.round(ratio * 100);
    root.style.setProperty("--progress", pct + "%");
    var fill = $("#progressFill");
    var label = $("#progressLabel");
    if (fill) fill.style.width = pct + "%";
    if (label) label.textContent = pct + "%";
    updateActiveHeading();
  }

  function onScroll() {
    if (progressQueued) return;
    progressQueued = true;
    window.requestAnimationFrame(function () {
      progressQueued = false;
      updateProgress();
    });
  }

  /* --------------------------------------------------------------- media */
  function isBlockImage(img) {
    if (img.closest(".link-icon")) return false;
    var p = img.closest("p");
    if (!p) return false;
    if (p.closest(".svg-embed, .mermaid-diagram, .media")) return false;
    if (p.querySelectorAll("img").length !== 1) return false;
    return p.textContent.replace(/\s/g, "") === "";
  }

  function addZoomButton(container, image) {
    var button = doc.createElement("button");
    button.type = "button";
    button.className = "media-expand";
    button.textContent = "查看大图";
    button.setAttribute("aria-label", "查看大图");
    button.addEventListener("click", function (event) {
      event.preventDefault();
      event.stopPropagation();
      openPreview(image);
    });
    container.appendChild(button);
  }

  function decorateMedia(scope) {
    scope = scope || activeContent() || doc;
    $$(".markdown-body img", scope).forEach(function (img) {
      if (img.closest(".media") || img.closest(".svg-embed")) return;
      if (isBlockImage(img) && !img.closest("a")) {
        var p = img.closest("p");
        var figure = doc.createElement("figure");
        figure.className = "media";
        while (p.firstChild) figure.appendChild(p.firstChild);
        p.parentNode.replaceChild(figure, p);
        addZoomButton(figure, img);
      }
    });

    $$(".svg-embed", scope).forEach(function (figure) {
      var head = figure.querySelector(".svg-embed-head");
      var image = figure.querySelector("img");
      if (!head || !image || head.querySelector(".embed-zoom")) return;
      var button = doc.createElement("button");
      button.type = "button";
      button.className = "embed-zoom";
      button.textContent = "放大";
      button.addEventListener("click", function (event) {
        event.preventDefault();
        openPreview(image);
      });
      head.appendChild(button);
    });
  }

  function wrapTables(scope) {
    scope = scope || activeContent() || doc;
    $$(".markdown-body table", scope).forEach(function (table) {
      if (table.parentElement && table.parentElement.classList.contains("table-wrap")) return;
      var wrap = doc.createElement("div");
      wrap.className = "table-wrap";
      table.parentNode.insertBefore(wrap, table);
      wrap.appendChild(table);
    });
  }

  /* --------------------------------------------------------------- images */
  function imageFallback(img) {
    if (!img || !img.parentNode) return;
    if (img.dataset.fallbackHref) {
      var href = img.dataset.fallbackHref;
      var text = img.dataset.fallbackText || href;
      var p = doc.createElement("p");
      var a = doc.createElement("a");
      a.href = href;
      a.textContent = text;
      a.target = "_blank";
      a.rel = "noreferrer";
      p.appendChild(a);
      var holder = img.closest("figure.media") || img.closest("p") || img;
      holder.replaceWith(p);
      return;
    }
    var missing = doc.createElement("span");
    missing.className = "image-missing";
    missing.textContent = "图片加载失败" + (img.alt ? " · " + img.alt : "");
    var target = img.closest("figure.media") || img.closest("p") || img;
    target.replaceWith(missing);
  }

  function bindImageStates(root) {
    root = root || activeContent() || doc;
    $$("img", root).forEach(function (img) {
      if (img.dataset.mdrBound === "1") return;
      img.dataset.mdrBound = "1";
      img.classList.add("is-loading");
      img.addEventListener("load", function () {
        img.classList.remove("is-loading");
        img.classList.add("is-loaded");
      }, { once: true });
      img.addEventListener("error", function () { imageFallback(img); }, { once: true });
      // A cached image can have finished before the listener was attached.
      if (img.complete) {
        if (img.naturalWidth > 0) {
          img.classList.remove("is-loading");
          img.classList.add("is-loaded");
        } else {
          imageFallback(img);
        }
      }
    });
  }

  /* --------------------------------------------------------------- code */
  function addCopyButtons(scope) {
    var blocks = (scope || activeContent() || doc).querySelectorAll("pre");
    for (var i = 0; i < blocks.length; i++) {
      var pre = blocks[i];
      if (pre.parentNode && pre.parentNode.classList && pre.parentNode.classList.contains("code-wrap")) continue;
      var wrap = doc.createElement("div");
      wrap.className = "code-wrap";
      pre.parentNode.insertBefore(wrap, pre);

      var head = doc.createElement("div");
      head.className = "code-head";
      var label = doc.createElement("span");
      label.className = "code-lang";
      var code = pre.querySelector("code");
      var language = "code";
      if (code) {
        var match = (code.className || "").match(/language-([A-Za-z0-9_+#.-]+)/);
        if (match) language = match[1];
        // comrak puts a newline after <code>; in a <pre> it becomes a blank
        // first line. Drop it before highlighting while the text is still one
        // node.
        if (code.textContent.charAt(0) === "\n") {
          code.textContent = code.textContent.slice(1);
        }
      }
      label.textContent = language;
      var button = doc.createElement("button");
      button.className = "copy-btn";
      button.type = "button";
      button.textContent = "复制";
      head.appendChild(label);
      head.appendChild(button);
      wrap.appendChild(head);
      wrap.appendChild(pre);
    }
  }
  window.addCopyButtons = addCopyButtons;

  document.addEventListener('click', function(e) {
      var copy = e.target.closest('.copy-btn');
      if (!copy) return;
      e.stopPropagation(); e.preventDefault();
      var pre = copy.closest('.code-wrap').querySelector('pre');
      if (!pre) return;
      var text = pre.innerText;
      var say = function(word) {
          copy.textContent = word;
          setTimeout(function() { copy.textContent = '复制'; }, 1200);
      };
      var done = function() { say('已复制'); };
      var failed = function() { say('复制失败'); };
      // A null-origin webview can expose navigator.clipboard and still reject
      // writeText. The selection path works there, so it is the fallback for
      // both an absent API and a refused promise.
      var fallback = function() {
          var area = document.createElement('textarea');
          area.value = text;
          area.setAttribute('readonly', '');
          area.style.position = 'absolute';
          area.style.left = '-9999px';
          document.body.appendChild(area);
          area.select();
          try {
              // `execCommand` reports a refusal by returning false rather than by
              // throwing, so saying "Copied" on anything but true would be a lie.
              if (document.execCommand('copy')) { done(); } else { failed(); }
          } catch (err) {
              failed();
          } finally {
              // Even after an exception: otherwise the textarea stays in the page.
              document.body.removeChild(area);
          }
      };
      if (navigator.clipboard && navigator.clipboard.writeText) {
          navigator.clipboard.writeText(text).then(done, fallback);
          return;
      }
      fallback();
  });

  /* ---------------------------------------------------------- previewing */
  var expandOverlay = $("#expand-overlay");
  var expandContent = $("#expand-content");
  var expandLabel = $("#expandLabel");

  function openPreview(el) {
    if (!expandOverlay || !expandContent) return;
    expandContent.innerHTML = "";
    var clone = el.cloneNode(true);
    clone.removeAttribute("style");
    clone.removeAttribute("id");
    expandContent.appendChild(clone);
    if (expandLabel) {
      var alt = el.getAttribute && el.getAttribute("alt");
      expandLabel.textContent = alt || (el.tagName.toLowerCase() === "svg" ? "SVG 预览" : "图片预览");
    }
    expandOverlay.classList.add("is-open");
    expandOverlay.setAttribute("aria-hidden", "false");
    doc.body.classList.add("overlay-open");
  }

  function closePreview() {
    if (!expandOverlay) return;
    expandOverlay.classList.remove("is-open");
    expandOverlay.setAttribute("aria-hidden", "true");
    expandContent.innerHTML = "";
    doc.body.classList.remove("overlay-open");
  }
  window.closePreview = closePreview;

  doc.addEventListener("click", function (event) {
    var close = event.target.closest(".expand-close");
    if (close) { closePreview(); return; }
    if (event.target === expandOverlay || event.target === expandContent) { closePreview(); return; }

    var mediaButton = event.target.closest(".media-expand, .embed-zoom");
    if (mediaButton) {
      var holder = mediaButton.closest(".media, .svg-embed");
      var media = holder && holder.querySelector("img, svg");
      if (media) { event.preventDefault(); openPreview(media); }
      return;
    }

    var image = event.target.closest(".content img, .content svg");
    if (!image) return;
    if (event.target.closest("a:not([href^='#'])") && !event.target.closest(".media-expand")) return;
    event.preventDefault();
    event.stopPropagation();
    openPreview(image);
  });

  doc.addEventListener("dblclick", function (event) {
    var image = event.target.closest(".content img, .content svg");
    if (image) { event.preventDefault(); openPreview(image); }
  });

  /* --------------------------------------------------------------- search */
  var matches = [];
  var currentIdx = -1;

  function clearHighlights() {
    doc.querySelectorAll("mark.search-highlight").forEach(function (mark) {
      var parent = mark.parentNode;
      parent.replaceChild(doc.createTextNode(mark.textContent), mark);
      parent.normalize();
    });
    matches = [];
    currentIdx = -1;
  }

  function highlightMatches(query) {
    clearHighlights();
    if (!query) { updateSearchInfo(); return; }
    var scope = activeContent();
    if (!scope) return;
    var walker = doc.createTreeWalker(
      scope,
      NodeFilter.SHOW_TEXT,
      {
        acceptNode: function (node) {
          return node.parentNode && node.parentNode.closest('.copy-btn')
            ? NodeFilter.FILTER_REJECT
            : NodeFilter.FILTER_ACCEPT;
        }
      },
      false
    );
    var textNodes = [];
    while (walker.nextNode()) textNodes.push(walker.currentNode);

    var queryLower = query.toLowerCase();
    for (var i = textNodes.length - 1; i >= 0; i--) {
      var node = textNodes[i];
      var text = node.textContent;
      var textLower = text.toLowerCase();
      var idx = textLower.lastIndexOf(queryLower);
      while (idx >= 0) {
        var range = doc.createRange();
        range.setStart(node, idx);
        range.setEnd(node, idx + query.length);
        var mark = doc.createElement("mark");
        mark.className = "search-highlight";
        range.surroundContents(mark);
        node = mark.previousSibling || node.parentNode.firstChild;
        idx = idx > 0 ? node.textContent.toLowerCase().lastIndexOf(queryLower, idx - 1) : -1;
      }
    }
    matches = doc.querySelectorAll("mark.search-highlight");
    if (matches.length > 0) { currentIdx = 0; goToCurrent(); }
    updateSearchInfo();
  }

  function goToCurrent() {
    doc.querySelectorAll("mark.search-highlight.current").forEach(function (mark) { mark.classList.remove("current"); });
    if (matches.length > 0 && currentIdx >= 0) {
      matches[currentIdx].classList.add("current");
      matches[currentIdx].scrollIntoView({ behavior: "smooth", block: "center" });
    }
  }

  function updateSearchInfo() {
    var info = $("#searchInfo");
    if (!info) return;
    info.textContent = matches.length === 0 ? "0/0" : (currentIdx + 1) + "/" + matches.length;
  }

  window.searchNav = function (dir) {
    if (matches.length === 0) return;
    currentIdx = (currentIdx + dir + matches.length) % matches.length;
    goToCurrent();
    updateSearchInfo();
  };

  window.closeSearch = function () {
    var bar = $("#searchBar");
    if (!bar) return;
    bar.style.display = "none";
    clearHighlights();
    updateSearchInfo();
  };

  doc.addEventListener("keydown", function (event) {
    if (event.key === "Enter" && doc.activeElement === $("#searchInput")) {
      event.preventDefault();
      if (event.shiftKey) window.searchNav(-1);
      else window.searchNav(1);
    }
  });

  var searchInput = $("#searchInput");
  if (searchInput) {
    searchInput.addEventListener("input", function () { highlightMatches(this.value); });
  }

  /* ----------------------------------------------------------- interactions */
  function toggleTheme() {
    var current = root.getAttribute("data-theme") ||
      ((window.matchMedia && window.matchMedia("(prefers-color-scheme: dark)").matches) ? "dark" : "light");
    root.setAttribute("data-theme", current === "dark" ? "light" : "dark");
  }

  function toggleFocus() {
    doc.body.classList.toggle("focus-mode");
    var button = $("#focusBtn");
    if (button) {
      button.setAttribute("aria-pressed", doc.body.classList.contains("focus-mode") ? "true" : "false");
      button.classList.toggle("is-active", doc.body.classList.contains("focus-mode"));
    }
    window.requestAnimationFrame(updateProgress);
  }

  function toggleSidebar() {
    doc.body.classList.toggle("toc-hidden");
    var expanded = !doc.body.classList.contains("toc-hidden");
    var toggle = $("#sidebarToggle");
    if (toggle) toggle.setAttribute("aria-expanded", expanded ? "true" : "false");
    window.requestAnimationFrame(updateProgress);
  }

  window.mdrUI = {
    toggleTheme: toggleTheme,
    toggleFocus: toggleFocus,
    toggleSidebar: toggleSidebar,
    focusOutline: focusOutline,
    closePreview: closePreview,
    scrollToId: scrollToId,
    pageColumns: pageColumns,
    scrollToTopEdge: scrollToTopEdge,
    scrollToBottomEdge: scrollToBottomEdge,
    scrollFocused: scrollFocused,
    isColumnMode: isColumnMode,
    isSplit: isSplitMode
  };

  /* ------------------------------------------------------------- tabs */
  function tabTitle(meta) {
    return (meta && meta.fileName) || "Markdown";
  }

  function renderTabBar() {
    var list = $("#tabList");
    if (!list) return;
    list.innerHTML = "";
    tabOrder.forEach(function (path) {
      var state = tabs[path];
      if (!state) return;
      var peer = splitPeer(path);
      var focused = split ? path === split.focus : path === activePath;
      var tab = doc.createElement("div");
      tab.className = "doc-tab" + (focused ? " is-active" : "") + (peer ? " is-split-peer" : "");
      tab.dataset.path = path;
      tab.setAttribute("role", "tab");
      tab.setAttribute("aria-selected", focused ? "true" : "false");
      tab.tabIndex = 0;
      tab.title = (state.meta && state.meta.path) || path;

      var dot = doc.createElement("span");
      dot.className = "doc-tab-dot";
      dot.setAttribute("aria-hidden", "true");
      var name = doc.createElement("span");
      name.className = "doc-tab-name";
      name.textContent = tabTitle(state.meta);
      tab.appendChild(dot);
      tab.appendChild(name);

      if (peer) {
        var compareBadge = doc.createElement("span");
        compareBadge.className = "doc-tab-cols doc-tab-compare";
        compareBadge.textContent = path === split.left ? "左" : "右";
        compareBadge.title = path === split.left ? "对比左侧" : "对比右侧";
        tab.appendChild(compareBadge);
      } else if (state.columns > 1) {
        var badge = doc.createElement("span");
        badge.className = "doc-tab-cols";
        badge.textContent = state.columns + "栏";
        tab.appendChild(badge);
      }

      var close = doc.createElement("button");
      close.type = "button";
      close.className = "doc-tab-close";
      close.textContent = "×";
      close.title = "关闭标签页";
      close.setAttribute("aria-label", "关闭 " + tabTitle(state.meta));
      close.addEventListener("click", function (event) {
        event.preventDefault();
        event.stopPropagation();
        closeTab(path);
      });
      tab.appendChild(close);

      tab.addEventListener("click", function () { activateTab(path); });
      tab.addEventListener("auxclick", function (event) {
        if (event.button === 1) { event.preventDefault(); closeTab(path); }
      });
      list.appendChild(tab);
      if (focused) {
        window.requestAnimationFrame(function () {
          if (tab.scrollIntoView) tab.scrollIntoView({ block: "nearest", inline: "nearest" });
        });
      }
    });
  }

  function decorateContent(scope) {
    wrapTables(scope);
    decorateMedia(scope);
    bindImageStates(scope);
    addCopyButtons(scope);
    if (window.mdrHighlight) window.mdrHighlight();
  }

  function warmImages(scope) {
    if (!scope) return;
    $$("img", scope).forEach(function (img) {
      try { img.loading = "eager"; } catch (err) { /* older engines */ }
    });
  }

  function saveScroll() {
    if (split) {
      var focused = tabs[split.focus];
      if (focused && focused.el) focused.scrollTop = focused.el.scrollTop;
      return;
    }
    var state = tabs[activePath];
    if (!state || !state.el) return;
    if (state.columns > 1) state.scrollLeft = state.el.scrollLeft;
    else state.scrollY = window.scrollY;
  }

  function restoreScroll() {
    if (split) {
      var focused = tabs[split.focus];
      if (!focused) return;
      window.requestAnimationFrame(function () {
        focused.el.scrollTop = focused.scrollTop || 0;
        onScroll();
      });
      return;
    }
    var state = tabs[activePath];
    if (!state || !state.el) return;
    window.requestAnimationFrame(function () {
      if (state.columns > 1) {
        window.scrollTo(0, 0);
        state.el.scrollLeft = state.scrollLeft || 0;
      } else {
        window.scrollTo(0, state.scrollY || 0);
      }
      onScroll();
    });
  }

  function applyColumnMode() {
    var state = activeTab();
    var on = !!state && state.columns > 1;
    doc.body.classList.toggle("column-mode", on);
    if (state) doc.body.dataset.cols = String(state.columns);
    else doc.body.removeAttribute("data-cols");
    if (on) {
      root.style.setProperty("--doc-cols", String(state.columns));
      warmImages(state.el);
    }
    var button = $("#columnsBtn");
    if (button) {
      button.classList.toggle("is-active", on);
      button.setAttribute("aria-pressed", on ? "true" : "false");
      button.title = state
        ? (on ? "分栏预览：" + state.columns + " 栏（点击切换）" : "分栏预览：单栏（点击切换）")
        : "分栏预览";
    }
    var badge = $("#columnsBadge");
    if (badge) {
      badge.hidden = !on;
      badge.textContent = state ? String(state.columns) : "";
    }
    window.requestAnimationFrame(onScroll);
  }

  function activateTab(path) {
    var state = tabs[path];
    if (!state) return;
    if (split) {
      if (splitPeer(path)) { focusSplitSide(path); return; }
      exitSplit(true);
    }
    if (activePath === path) { renderTabBar(); return; }
    saveScroll();
    var previous = tabs[activePath];
    if (previous && previous.el) {
      previous.el.classList.remove("is-active");
      previous.el.hidden = true;
    }
    activePath = path;
    state.el.hidden = false;
    state.el.classList.add("is-active");
    updateMeta(state.meta);
    var tocList = $("#tocList");
    if (tocList) tocList.innerHTML = state.toc;
    collectHeadings();
    applyColumnMode();
    restoreScroll();
    renderTabBar();
    updateOutlineCount();
    filterSidebar();
    if (!page.folder && sidebarView === "files") setSidebarView("outline");
    post(JSON.stringify({ cmd: "activate-tab", path: path }));
  }

  function addTab(payload) {
    var meta = payload.meta;
    var path = metaPath(meta);
    if (!path) return;
    var forSplit = !!pendingSplit && pendingSplit.right === path;
    if (split && payload.activate !== false && !forSplit) exitSplit(true);
    if (tabs[path]) {
      updateTab(payload);
      if (payload.columns) setColumns(payload.columns, path);
      activateTab(path);
      finishPendingSplit(path);
      return;
    }
    var state = {
      path: path,
      meta: meta,
      toc: payload.toc || "",
      tocCount: countToc(payload.toc),
      columns: payload.columns || 1,
      el: null,
      scrollY: 0,
      scrollLeft: 0,
      scrollTop: 0
    };
    var el = doc.createElement("article");
    el.className = "content";
    el.hidden = true;
    el.dataset.filePath = path;
    el.dataset.cols = String(state.columns);
    el.innerHTML = payload.content || "";
    el.addEventListener("scroll", onScroll, { passive: true });
    $("#content").parentNode.appendChild(el);
    state.el = el;
    decorateContent(el);
    tabs[path] = state;
    tabOrder.push(path);
    if (payload.activate === false) {
      renderTabBar();
    } else {
      activePath = activePath || "";
      activateTab(path);
    }
    if (state.columns > 1) warmImages(el);
    finishPendingSplit(path);
  }

  function finishPendingSplit(path) {
    if (!pendingSplit || pendingSplit.right !== path) return;
    if (!tabs[pendingSplit.left] || !tabs[pendingSplit.right]) return;
    var request = pendingSplit;
    pendingSplit = null;
    enterSplit(request.left, request.right, request.left);
  }

  function updateTab(payload) {
    var meta = payload.meta;
    var path = metaPath(meta);
    var state = tabs[path];
    if (!state) return;
    var active = path === activePath;
    if (active) saveScroll();
    var previousTop = state.el.scrollTop;
    state.meta = meta;
    if (payload.toc !== undefined) {
      state.toc = payload.toc;
      state.tocCount = countToc(payload.toc);
    }
    state.el.innerHTML = payload.content || "";
    decorateContent(state.el);
    if (split) {
      if (!active) state.scrollTop = previousTop;
      state.el.scrollTop = state.scrollTop || 0;
    }
    if (active) {
      if (split) {
        applySplitChrome();
      } else {
        updateMeta(meta);
        var tocList = $("#tocList");
        if (tocList) tocList.innerHTML = state.toc;
        collectHeadings();
        filterSidebar();
      }
      restoreScroll();
      onScroll();
      if (window.closeSearch) window.closeSearch();
    }
    renderTabBar();
  }

  function replaceActive(payload) {
    var state = activeTab();
    if (!state) { addTab(payload); return; }
    var meta = payload.meta;
    var newPath = metaPath(meta);
    if (!newPath) return;
    saveScroll();
    var oldPath = state.path;
    if (newPath !== oldPath) {
      delete tabs[oldPath];
      var index = tabOrder.indexOf(oldPath);
      if (index >= 0) tabOrder[index] = newPath;
      state.path = newPath;
      tabs[newPath] = state;
      activePath = newPath;
      state.el.dataset.filePath = newPath;
      if (split) {
        if (split.left === oldPath) split.left = newPath;
        if (split.right === oldPath) split.right = newPath;
        if (split.focus === oldPath) split.focus = newPath;
      }
    }
    state.meta = meta;
    state.toc = payload.toc || "";
    state.tocCount = countToc(payload.toc);
    state.el.innerHTML = payload.content || "";
    decorateContent(state.el);
    state.scrollY = 0;
    state.scrollLeft = 0;
    state.scrollTop = 0;
    if (split) {
      applySplitChrome();
      renderTabBar();
      state.el.scrollTop = 0;
      onScroll();
      if (window.closeSearch) window.closeSearch();
      return;
    }
    updateMeta(meta);
    var tocList = $("#tocList");
    if (tocList) tocList.innerHTML = state.toc;
    collectHeadings();
    applyColumnMode();
    if (state.columns > 1) {
      window.scrollTo(0, 0);
      state.el.scrollLeft = 0;
      warmImages(state.el);
    } else {
      window.scrollTo(0, 0);
    }
    renderTabBar();
    filterSidebar();
    onScroll();
    if (window.closeSearch) window.closeSearch();
  }

  function closeTab(path) {
    if (tabOrder.length <= 1) {
      toast("至少保留一个标签页");
      return;
    }
    var state = tabs[path];
    if (!state) return;
    if (split) exitSplit(true);
    var index = tabOrder.indexOf(path);
    var wasActive = path === activePath;
    delete tabs[path];
    tabOrder.splice(index, 1);
    if (state.el && state.el.parentNode) state.el.parentNode.removeChild(state.el);
    post(JSON.stringify({ cmd: "close-tab", path: path }));
    if (wasActive) {
      activePath = "";
      activateTab(tabOrder[Math.min(index, tabOrder.length - 1)]);
    } else {
      renderTabBar();
    }
  }

  function closeOtherTabs(path) {
    if (!tabs[path]) return;
    if (split) exitSplit(true);
    tabOrder.slice().forEach(function (other) {
      if (other === path) return;
      var state = tabs[other];
      if (state && state.el && state.el.parentNode) state.el.parentNode.removeChild(state.el);
      delete tabs[other];
      post(JSON.stringify({ cmd: "close-tab", path: other }));
    });
    tabOrder = [path];
    if (activePath !== path) {
      activePath = "";
      activateTab(path);
    } else {
      renderTabBar();
      onScroll();
    }
  }

  function setColumns(columns, path) {
    if (split) {
      toast("左右对比中不能分栏，先退出对比");
      return;
    }
    path = path || activePath;
    var state = tabs[path];
    if (!state) return;
    var next = Math.max(1, Math.min(3, Number(columns) || 1));
    var wasColumn = state.columns > 1 && path === activePath;
    if (path === activePath) {
      if (wasColumn) state.scrollLeft = state.el.scrollLeft;
      else state.scrollY = window.scrollY;
    }
    state.columns = next;
    state.el.dataset.cols = String(next);
    if (path === activePath) {
      applyColumnMode();
      if (next > 1) {
        window.scrollTo(0, 0);
        window.requestAnimationFrame(function () {
          state.el.scrollLeft = wasColumn ? (state.scrollLeft || 0) : 0;
        });
      } else {
        window.requestAnimationFrame(function () { window.scrollTo(0, state.scrollY || 0); });
      }
      if (window.closeSearch) window.closeSearch();
      toast(next === 1 ? "单栏阅读" : next + " 栏分页预览");
    }
    renderTabBar();
  }

  function cycleColumns() {
    var state = activeTab();
    if (!state) return;
    setColumns(state.columns >= 3 ? 1 : state.columns + 1);
  }

  function columnStep(scope) {
    var body = scope.querySelector(".doc-body") || scope;
    var style = window.getComputedStyle(body);
    var gap = parseFloat(style.columnGap) || 0;
    var count = (activeTab() && activeTab().columns) || 1;
    var inner = body.clientWidth;
    if (inner <= 0) return 0;
    var width = (inner - gap * (count - 1)) / count;
    return count * (width + gap);
  }

  function pageColumns(direction) {
    var state = activeTab();
    if (!state || state.columns < 2 || !isColumnMode()) return;
    var scope = state.el;
    var step = columnStep(scope);
    if (!step) return;
    var max = scope.scrollWidth - scope.clientWidth;
    var target = Math.max(0, Math.min(max, scope.scrollLeft + direction * step));
    scope.scrollTo({ left: target, behavior: "smooth" });
  }

  function scrollToTopEdge() {
    if (split) {
      var focused = tabs[split.focus];
      if (focused) focused.el.scrollTo({ top: 0, behavior: "smooth" });
      return;
    }
    if (isColumnMode()) {
      var scope = activeContent();
      if (scope) scope.scrollTo({ left: 0, behavior: "smooth" });
      return;
    }
    window.scrollTo(0, 0);
  }

  function scrollToBottomEdge() {
    if (split) {
      var focused = tabs[split.focus];
      if (focused) focused.el.scrollTo({ top: focused.el.scrollHeight, behavior: "smooth" });
      return;
    }
    if (isColumnMode()) {
      var scope = activeContent();
      if (scope) scope.scrollTo({ left: scope.scrollWidth, behavior: "smooth" });
      return;
    }
    window.scrollTo(0, doc.documentElement.scrollHeight);
  }

  function scrollFocused(delta) {
    if (!split) return false;
    var focused = tabs[split.focus];
    if (!focused) return false;
    focused.el.scrollBy(0, delta);
    return true;
  }

  /* -------------------------------------------------------- side-by-side */
  function applySplitChrome() {
    if (!split) return;
    var focused = tabs[split.focus];
    if (!focused) return;
    updateMeta(focused.meta);
    var tocList = $("#tocList");
    if (tocList) tocList.innerHTML = focused.toc;
    collectHeadings();
    updateOutlineCount();
    filterSidebar();
    var left = tabs[split.left];
    var right = tabs[split.right];
    var crumb = $("#crumbFile");
    var mode = $(".crumb-mode");
    if (crumb && left && right) {
      crumb.textContent = tabTitle(left.meta) + " ⇄ " + tabTitle(right.meta);
      crumb.title = tabTitle(left.meta) + " / " + tabTitle(right.meta);
    }
    if (mode) mode.textContent = "左右对比";
  }

  function enterSplit(leftPath, rightPath, focusPath) {
    if (leftPath === rightPath) {
      toast("同一文档无法左右对比");
      return;
    }
    if (!tabs[leftPath] || !tabs[rightPath]) return;
    saveScroll();
    if (split) exitSplit(true);
    var leftState = tabs[leftPath];
    var rightState = tabs[rightPath];
    // Carry the vertical position into each half: the panes scroll
    // independently, but they start where the reader left the document.
    if (leftState.columns <= 1) leftState.scrollTop = leftState.scrollY || 0;
    if (rightState.columns <= 1) rightState.scrollTop = rightState.scrollY || 0;
    split = {
      left: leftPath,
      right: rightPath,
      focus: focusPath === rightPath ? rightPath : leftPath
    };
    doc.body.classList.add("compare-mode");
    doc.body.classList.remove("column-mode");
    tabOrder.forEach(function (path) {
      var state = tabs[path];
      if (!state) return;
      var peer = path === leftPath || path === rightPath;
      state.el.classList.toggle("is-split", peer);
      state.el.classList.toggle("is-split-left", peer && path === leftPath);
      state.el.classList.toggle("is-split-right", peer && path === rightPath);
      state.el.classList.remove("is-active");
      state.el.hidden = !peer;
    });
    activePath = split.focus;
    tabs[split.focus].el.classList.add("is-active");

    var columnsBtn = $("#columnsBtn");
    if (columnsBtn) {
      columnsBtn.disabled = true;
      columnsBtn.setAttribute("aria-disabled", "true");
      columnsBtn.classList.remove("is-active");
    }
    var badge = $("#columnsBadge");
    if (badge) badge.hidden = true;
    var exit = $("#compareExit");
    if (exit) exit.hidden = false;

    applySplitChrome();
    renderTabBar();
    restoreScroll();
    updateProgress();
    post(JSON.stringify({ cmd: "activate-tab", path: split.focus }));
    toast("左右对比 · 点击任一侧切换阅读");
  }

  function focusSplitSide(path) {
    if (!split || !splitPeer(path) || split.focus === path) return;
    saveScroll();
    split.focus = path;
    activePath = path;
    tabOrder.forEach(function (other) {
      var state = tabs[other];
      if (!state) return;
      state.el.classList.toggle("is-active", other === path);
    });
    applySplitChrome();
    renderTabBar();
    restoreScroll();
    onScroll();
    post(JSON.stringify({ cmd: "activate-tab", path: path }));
  }

  function exitSplit(silent) {
    if (!split) return;
    var focus = split.focus;
    var state = tabs[focus];
    var focusedTop = state ? state.el.scrollTop : 0;
    split = null;
    pendingSplit = null;
    doc.body.classList.remove("compare-mode");
    tabOrder.forEach(function (path) {
      var other = tabs[path];
      if (!other) return;
      other.el.classList.remove("is-split", "is-split-left", "is-split-right", "is-active");
      other.el.hidden = true;
    });
    var columnsBtn = $("#columnsBtn");
    if (columnsBtn) {
      columnsBtn.disabled = false;
      columnsBtn.removeAttribute("aria-disabled");
    }
    var exit = $("#compareExit");
    if (exit) exit.hidden = true;
    if (!state) return;
    state.el.hidden = false;
    state.el.classList.add("is-active");
    activePath = focus;
    if (state.columns <= 1) state.scrollY = focusedTop;
    updateMeta(state.meta);
    var tocList = $("#tocList");
    if (tocList) tocList.innerHTML = state.toc;
    var mode = $(".crumb-mode");
    if (mode) mode.textContent = "阅读模式";
    collectHeadings();
    applyColumnMode();
    restoreScroll();
    updateProgress();
    renderTabBar();
    if (!silent) post(JSON.stringify({ cmd: "activate-tab", path: focus }));
  }

  function compareWith(path) {
    if (!activeTab()) return;
    if (path === activePath) {
      toast("同一文档无法左右对比");
      return;
    }
    if (split) exitSplit(true);
    var left = activePath;
    if (tabs[path]) {
      enterSplit(left, path, left);
      return;
    }
    pendingSplit = { left: left, right: path, at: Date.now() };
    post(JSON.stringify({ cmd: "open-file-tab", path: path }));
    window.setTimeout(function () {
      if (pendingSplit && pendingSplit.right === path && Date.now() - pendingSplit.at >= 2500) {
        pendingSplit = null;
      }
    }, 3000);
  }

  /* ------------------------------------------------------- context menu */
  var contextMenu = null;

  function closeContextMenu() {
    if (contextMenu && contextMenu.parentNode) contextMenu.parentNode.removeChild(contextMenu);
    contextMenu = null;
  }

  function showContextMenu(x, y, items) {
    closeContextMenu();
    var menu = doc.createElement("div");
    menu.className = "context-menu";
    menu.setAttribute("role", "menu");
    items.forEach(function (item) {
      if (item.separator) {
        var sep = doc.createElement("div");
        sep.className = "context-sep";
        menu.appendChild(sep);
        return;
      }
      var button = doc.createElement("button");
      button.type = "button";
      button.className = "context-item";
      button.setAttribute("role", "menuitem");
      if (item.disabled) button.disabled = true;
      var check = doc.createElement("span");
      check.className = "context-check";
      check.textContent = item.checked ? "●" : "";
      var label = doc.createElement("span");
      label.className = "context-label";
      label.textContent = item.label;
      button.appendChild(check);
      button.appendChild(label);
      if (item.hint) {
        var hint = doc.createElement("span");
        hint.className = "context-hint";
        hint.textContent = item.hint;
        button.appendChild(hint);
      }
      button.addEventListener("click", function (event) {
        event.stopPropagation();
        closeContextMenu();
        if (item.run) item.run();
      });
      menu.appendChild(button);
    });
    menu.style.left = "0px";
    menu.style.top = "0px";
    doc.body.appendChild(menu);
    contextMenu = menu;
    var rect = menu.getBoundingClientRect();
    menu.style.left = Math.max(10, Math.min(x, window.innerWidth - rect.width - 10)) + "px";
    menu.style.top = Math.max(10, Math.min(y, window.innerHeight - rect.height - 10)) + "px";
  }

  function openFile(path) {
    post(JSON.stringify({ cmd: "open-file", path: path }));
  }

  function openFileInTab(path) {
    post(JSON.stringify({ cmd: "open-file-tab", path: path }));
  }

  function openFileInColumns(path, columns) {
    if (split) exitSplit(true);
    if (path === activePath) {
      setColumns(columns, path);
      return;
    }
    post(JSON.stringify({ cmd: "open-file-columns", path: path, cols: columns }));
  }

  function fileMenuItems(path) {
    var state = tabs[path];
    var items = [
      { label: "打开", hint: "当前标签页", run: function () { openFile(path); } },
      { label: "在新标签页打开", hint: "Tab", run: function () { openFileInTab(path); } },
      {
        label: "与当前文档左右对比",
        hint: "对比",
        disabled: path === activePath || splitPeer(path),
        run: function () { compareWith(path); }
      },
      { separator: true },
      { label: "双栏预览", checked: !!state && state.columns === 2, run: function () { openFileInColumns(path, 2); } },
      { label: "三栏预览", checked: !!state && state.columns === 3, run: function () { openFileInColumns(path, 3); } }
    ];
    if (path === activePath && state && state.columns > 1) {
      items.push({ label: "单栏阅读", run: function () { setColumns(1, path); } });
    }
    return items;
  }

  function tabMenuItems(path) {
    var state = tabs[path];
    var items = [
      { label: "关闭标签页", disabled: tabOrder.length <= 1, run: function () { closeTab(path); } },
      { label: "关闭其他标签页", disabled: tabOrder.length <= 1, run: function () { closeOtherTabs(path); } },
      {
        label: "与当前标签页左右对比",
        hint: "对比",
        disabled: path === activePath || splitPeer(path),
        run: function () { compareWith(path); }
      }
    ];
    if (split) {
      items.push({ label: "退出左右对比", run: function () { exitSplit(); } });
    }
    items.push(
      { separator: true },
      { label: "单栏阅读", checked: !!state && state.columns === 1, disabled: !!split, run: function () { setColumns(1, path); } },
      { label: "双栏预览", checked: !!state && state.columns === 2, disabled: !!split, run: function () { setColumns(2, path); } },
      { label: "三栏预览", checked: !!state && state.columns === 3, disabled: !!split, run: function () { setColumns(3, path); } }
    );
    return items;
  }

  window.mdrTabs = {
    add: addTab,
    update: updateTab,
    replaceActive: replaceActive,
    activate: activateTab,
    remove: closeTab,
    setColumns: setColumns,
    compare: compareWith,
    exitSplit: exitSplit,
    activePath: function () { return activePath; },
    isSplit: isSplitMode
  };

  function onContentChange(meta) {
    if (meta) updateMeta(meta);
    if (window.closeSearch) window.closeSearch();
    var scope = activeContent();
    decorateContent(scope);
    collectHeadings();
    filterSidebar();
    onScroll();
    if (window.location.hash.length > 1) {
      var id = decodeURIComponent(window.location.hash.slice(1));
      var target = doc.getElementById(id);
      if (target) window.setTimeout(function () { target.scrollIntoView({ block: "start" }); }, 30);
    }
  }
  window.mdrOnContentChange = onContentChange;

  /* ---------------------------------------------------------------- wiring */
  function wire() {
    var themeBtn = $("#themeBtn");
    if (themeBtn) themeBtn.addEventListener("click", toggleTheme);

    var focusBtn = $("#focusBtn");
    if (focusBtn) focusBtn.addEventListener("click", toggleFocus);

    var searchBtn = $("#searchBtn");
    if (searchBtn) searchBtn.addEventListener("click", function () {
      if (window.mdrActions) window.mdrActions.openSearch();
    });

    var columnsBtn = $("#columnsBtn");
    if (columnsBtn) columnsBtn.addEventListener("click", cycleColumns);

    var compareExit = $("#compareExit");
    if (compareExit) compareExit.addEventListener("click", function () { exitSplit(); });

    doc.addEventListener("pointerdown", function (event) {
      if (!split) return;
      var pane = event.target.closest(".content.is-split");
      if (pane && pane.dataset.filePath) focusSplitSide(pane.dataset.filePath);
    }, true);

    doc.addEventListener("wheel", function (event) {
      if (!split) return;
      var pane = event.target.closest(".content.is-split");
      if (pane && pane.dataset.filePath && pane.dataset.filePath !== split.focus) {
        focusSplitSide(pane.dataset.filePath);
      }
    }, { passive: true });

    var helpBtn = $("#helpBtn");
    if (helpBtn) helpBtn.addEventListener("click", function () {
      if (window.mdrActions) window.mdrActions.toggleHelp();
    });

    var toggle = $("#sidebarToggle");
    if (toggle) toggle.addEventListener("click", toggleSidebar);
    var closeSidebar = $("#sidebarClose");
    if (closeSidebar) closeSidebar.addEventListener("click", function () {
      if (!doc.body.classList.contains("toc-hidden")) toggleSidebar();
    });
    var scrim = $("#sidebarScrim");
    if (scrim) scrim.addEventListener("click", function () {
      if (!doc.body.classList.contains("toc-hidden")) toggleSidebar();
    });

    var filter = $("#outlineFilter");
    if (filter) {
      filter.addEventListener("input", filterSidebar);
      filter.addEventListener("keydown", function (event) {
        if (event.key === "Escape") {
          event.preventDefault();
          filter.value = "";
          filterSidebar();
          filter.blur();
        } else if (event.key === "Enter") {
          event.preventDefault();
          if (sidebarView === "files") {
            var firstFile = visibleFileItems()[0];
            var fileLink = firstFile && firstFile.querySelector("a");
            if (fileLink) fileLink.click();
          } else {
            var first = visibleTocItems()[0];
            var link = first && first.querySelector("a");
            if (link) {
              scrollToId(link.getAttribute("href").slice(1));
              link.focus();
            }
          }
        }
      });
    }

    $$(".sidebar-tab").forEach(function (tab) {
      tab.addEventListener("click", function () { setSidebarView(tab.dataset.view); });
    });

    ["#openFolderBtn", "#openFolderTop"].forEach(function (selector) {
      var button = $(selector);
      if (button) button.addEventListener("click", function () {
        post("mdr:open-folder");
      });
    });

    doc.addEventListener("click", function (event) {
      var file = event.target.closest(".file-link[data-file-path]");
      if (!file) return;
      event.preventDefault();
      $$(".file-link").forEach(function (link) {
        link.classList.remove("is-active");
        link.removeAttribute("aria-current");
      });
      file.classList.add("is-active");
      file.setAttribute("aria-current", "page");
      post(JSON.stringify({ cmd: "open-file", path: file.dataset.filePath }));
    });

    doc.addEventListener("click", function (event) {
      var link = event.target.closest("a[href='#top']");
      if (link) { event.preventDefault(); scrollToId("top"); return; }
      link = event.target.closest(".outline a[href^='#']");
      if (!link) return;
      event.preventDefault();
      var href = link.getAttribute("href") || "#top";
      scrollToId(decodeURIComponent(href.slice(1)));
    });

    var expandClose = $("#expandClose");
    if (expandClose) expandClose.addEventListener("click", closePreview);

    var help = $("#shortcuts-overlay");
    if (help) {
      help.addEventListener("click", function (event) {
        if (event.target === help) {
          help.classList.remove("is-open");
          help.style.display = "none";
        }
      });
    }

    doc.addEventListener("keydown", function (event) {
      if (event.key === "Escape" && expandOverlay && expandOverlay.classList.contains("is-open")) {
        closePreview();
      }
    });

    doc.addEventListener("contextmenu", function (event) {
      var file = event.target.closest(".file-link[data-file-path]");
      if (file) {
        event.preventDefault();
        showContextMenu(event.clientX, event.clientY, fileMenuItems(file.dataset.filePath));
        return;
      }
      var tab = event.target.closest(".doc-tab");
      if (tab) {
        event.preventDefault();
        showContextMenu(event.clientX, event.clientY, tabMenuItems(tab.dataset.path));
      }
    });

    doc.addEventListener("pointerdown", function (event) {
      if (contextMenu && !contextMenu.contains(event.target)) closeContextMenu();
    }, true);
    doc.addEventListener("keydown", function (event) {
      if (event.key === "Escape") closeContextMenu();
    });
    window.addEventListener("scroll", closeContextMenu, { passive: true });
    window.addEventListener("resize", function () { closeContextMenu(); onScroll(); });

    var lastWheelAt = 0;
    doc.addEventListener("wheel", function (event) {
      if (!isColumnMode()) return;
      if (!event.target.closest(".content.is-active")) return;
      if (Math.abs(event.deltaY) <= Math.abs(event.deltaX)) return;
      event.preventDefault();
      var now = Date.now();
      if (now - lastWheelAt < 280) return;
      if (Math.abs(event.deltaY) < 4) return;
      lastWheelAt = now;
      pageColumns(event.deltaY > 0 ? 1 : -1);
    }, { passive: false });

    window.addEventListener("scroll", onScroll, { passive: true });
    window.addEventListener("resize", onScroll);
    if (window.innerWidth <= 1000) doc.body.classList.add("toc-hidden");
    updateProgress();

    if (window.location.hash.length > 1) {
      var initial = doc.getElementById(decodeURIComponent(window.location.hash.slice(1)));
      if (initial) window.setTimeout(function () { initial.scrollIntoView({ block: "start" }); }, 60);
    }
  }

  /* ----------------------------------------------------------------- init */
  function initTabs() {
    var path = metaPath(page) || "markdown";
    var el = $("#content");
    if (!el) return;
    el.classList.add("is-active");
    el.dataset.filePath = path;
    el.dataset.cols = "1";
    el.addEventListener("scroll", onScroll, { passive: true });
    var toc = $("#tocList") ? $("#tocList").innerHTML : "";
    tabs[path] = {
      path: path,
      meta: page,
      toc: toc,
      tocCount: countToc(toc),
      columns: 1,
      el: el,
      scrollY: window.scrollY || 0,
      scrollLeft: 0,
      scrollTop: 0
    };
    tabOrder = [path];
    activePath = path;
    if ($("#tabbar")) doc.body.classList.add("has-tabbar");
    renderTabBar();
  }

  function init() {
    initTabs();
    renderFileList(page);
    collectHeadings();
    setSidebarView(page.folder ? page.folder.defaultView : "outline");
    decorateContent($("#content"));
    wire();
    applyColumnMode();
    onScroll();
  }

  if (doc.readyState === "loading") doc.addEventListener("DOMContentLoaded", init);
  else init();
})();
