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

  /* ---------------------------------------------------------------- meta */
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
  }

  /* ------------------------------------------------------------- outline */
  var headings = [];
  var navLinks = {};

  function collectHeadings() {
    headings = $$(".content h1[id], .content h2[id], .content h3[id]");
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
    var query = ($("#outlineFilter") && $("#outlineFilter").value || "").trim();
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
    var marker = window.scrollY + 126;
    var current = null;
    for (var i = 0; i < headings.length; i++) {
      var top = headings[i].getBoundingClientRect().top + window.scrollY;
      if (top <= marker) current = headings[i];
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

  function scrollToId(id) {
    if (id === "top" || !id) {
      window.scrollTo({ top: 0, behavior: "smooth" });
      setActive("top");
      return;
    }
    var el = doc.getElementById(id);
    if (!el) return;
    el.scrollIntoView({ behavior: "smooth", block: "start" });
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
    var max = doc.documentElement.scrollHeight - window.innerHeight;
    var ratio = max > 0 ? Math.min(1, Math.max(0, window.scrollY / max)) : 0;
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

  function decorateMedia() {
    $$(".content .markdown-body img, .content > img").forEach(function (img) {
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

    $$(".content .svg-embed").forEach(function (figure) {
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

  function wrapTables() {
    $$(".content .markdown-body table").forEach(function (table) {
      if (table.parentElement && table.parentElement.classList.contains("table-wrap")) return;
      var wrap = doc.createElement("div");
      wrap.className = "table-wrap";
      table.parentNode.insertBefore(wrap, table);
      wrap.appendChild(table);
    });
  }

  /* --------------------------------------------------------------- code */
  function addCopyButtons() {
    var blocks = doc.querySelectorAll(".content pre");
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
    var walker = doc.createTreeWalker(
      doc.querySelector(".content"),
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
    scrollToId: scrollToId
  };

  function onContentChange(meta) {
    if (meta) updateMeta(meta);
    if (window.closeSearch) window.closeSearch();
    collectHeadings();
    wrapTables();
    decorateMedia();
    addCopyButtons();
    if (window.mdrHighlight) window.mdrHighlight();
    filterOutline(true);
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
      filter.addEventListener("input", function () { filterOutline(false); });
      filter.addEventListener("keydown", function (event) {
        if (event.key === "Escape") {
          event.preventDefault();
          filter.value = "";
          filterOutline(true);
          filter.blur();
        } else if (event.key === "Enter") {
          event.preventDefault();
          var first = visibleTocItems()[0];
          var link = first && first.querySelector("a");
          if (link) {
            scrollToId(link.getAttribute("href").slice(1));
            link.focus();
          }
        }
      });
    }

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
  function init() {
    collectHeadings();
    wrapTables();
    decorateMedia();
    addCopyButtons();
    filterOutline(true);
    wire();
    onScroll();
  }

  if (doc.readyState === "loading") doc.addEventListener("DOMContentLoaded", init);
  else init();
})();
