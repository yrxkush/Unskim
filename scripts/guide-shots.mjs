import http from "node:http";
import fs from "node:fs";
import path from "node:path";
import { spawn, execFileSync } from "node:child_process";

const ROOT = path.resolve(import.meta.dirname, "..");
const BUILD_DIR = path.join(ROOT, "build");
const OUT_DIR = path.join(ROOT, "static", "guide");
const TMP_DIR = path.join(ROOT, "target", "guide-shots-tmp");
const BROWSER = "/Applications/Brave.app/Contents/MacOS/Brave Browser";
const CWEBP = "/opt/homebrew/bin/cwebp";

if (!fs.existsSync(BUILD_DIR)) {
  throw new Error("build/ not found. Run `npm run build` first.");
}
if (!fs.existsSync(BROWSER)) {
  throw new Error(`Headless browser not found at ${BROWSER}`);
}
if (!fs.existsSync(CWEBP)) {
  throw new Error(`cwebp not found at ${CWEBP}`);
}

fs.mkdirSync(OUT_DIR, { recursive: true });
fs.mkdirSync(TMP_DIR, { recursive: true });

const MIME = {
  ".html": "text/html; charset=utf-8",
  ".js": "application/javascript; charset=utf-8",
  ".mjs": "application/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".webp": "image/webp",
  ".woff2": "font/woff2",
  ".woff": "font/woff",
  ".ttf": "font/ttf",
  ".json": "application/json",
};

function startServer() {
  return new Promise((resolve) => {
    const server = http.createServer((req, res) => {
      const reqPath = (req.url || "/").split("?")[0];
      let filePath = path.join(BUILD_DIR, reqPath === "/" ? "index.html" : reqPath);
      if (!fs.existsSync(filePath) || fs.statSync(filePath).isDirectory()) {
        filePath = path.join(BUILD_DIR, "index.html");
      }
      res.writeHead(200, {
        "Content-Type": MIME[path.extname(filePath)] || "application/octet-stream",
      });
      fs.createReadStream(filePath).pipe(res);
    });
    server.listen(0, "127.0.0.1", () => {
      resolve({ server, port: server.address().port });
    });
  });
}

async function waitForWs(port) {
  for (let i = 0; i < 60; i++) {
    try {
      const list = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
      const target = list.find((t) => t.type === "page");
      if (target?.webSocketDebuggerUrl) return target.webSocketDebuggerUrl;
    } catch {}
    await new Promise((r) => setTimeout(r, 150));
  }
  throw new Error("Browser CDP did not become ready");
}

function makeCdp(wsUrl) {
  const ws = new WebSocket(wsUrl);
  let nextId = 1;
  const pending = new Map();
  ws.onmessage = (ev) => {
    const msg = JSON.parse(ev.data);
    if (msg.id && pending.has(msg.id)) {
      const { resolve, reject } = pending.get(msg.id);
      pending.delete(msg.id);
      if (msg.error) reject(new Error(msg.error.message));
      else resolve(msg.result);
    }
  };
  return new Promise((resolve, reject) => {
    ws.onopen = () =>
      resolve({
        send(method, params = {}) {
          const id = nextId++;
          return new Promise((res, rej) => {
            pending.set(id, { resolve: res, reject: rej });
            ws.send(JSON.stringify({ id, method, params }));
          });
        },
        close() {
          ws.close();
        },
      });
    ws.onerror = reject;
  });
}

function buildShim(theme, initialPanes = [1], initialFocused = 1) {
  return `
(() => {
  localStorage.setItem("guide-seen-v1", "1");
  localStorage.setItem("ui-prefs-v1", JSON.stringify({
    theme: ${JSON.stringify(theme)},
    surface: "solid",
    translucentArea: "sidebars",
    blurRadius: 20,
    bgOpacity: 85,
    listWidth: 280,
    drawerWidth: 290,
    drawerProjectsHeight: 180,
    drawerPinned: false,
    vimMode: false,
  }));

  const now = Math.floor(Date.now() / 1000);
  let cbId = 1;

  const docs = {
    1: {
      fileName: "roadmap.md",
      relPath: "docs/roadmap.md",
      source: "---\\ntitle: Release Roadmap\\nstatus: active\\n---\\n\\n# Release Roadmap\\n\\nSee [Architecture](architecture.md#overview) for core module notes.\\n\\n## Milestones\\n\\n- [x] Ship change timeline\\n- [ ] Review search index\\n- [ ] Publish v1.0 checklist\\n\\n> [!NOTE]\\n> All edits require explicit Save or Restore.\\n\\n## Performance Target\\n\\nLatency stays bounded by $T = O(n \\\\log n)$ per scan.\\n",
      html: '<h1><span class="heading-anchor" data-anchor="release-roadmap"></span>Release Roadmap</h1>'
        + '<p>See <a role="link" tabindex="0" class="internal-md-link" data-internal-kind="file" data-internal-target="architecture.md#overview">Architecture</a> for core module notes<sup class="footnote-ref"><a>1</a></sup>.</p>'
        + '<h2><span class="heading-anchor" data-anchor="milestones"></span>Milestones</h2>'
        + '<ul>'
        + '<li><input data-task-index="0" type="checkbox" checked=""> Ship change timeline</li>'
        + '<li><input data-task-index="1" type="checkbox"> Review search index</li>'
        + '<li><input data-task-index="2" type="checkbox"> Publish v1.0 checklist</li>'
        + '</ul>'
        + '<div class="markdown-alert markdown-alert-note"><p class="markdown-alert-title">Note</p><p>All edits require explicit Save or Restore.</p></div>'
        + '<h2><span class="heading-anchor" data-anchor="performance-target"></span>Performance Target</h2>'
        + '<p>Latency stays bounded by <span class="math-slot" data-math-display="inline">T = O(n \\\\log n)</span> per scan.</p>'
        + '<section class="footnotes"><ol><li><p>Measured against a 5,000-file demo workspace.</p></li></ol></section>',
      headings: [
        { level: 1, text: "Release Roadmap", slug: "release-roadmap" },
        { level: 2, text: "Milestones", slug: "milestones" },
        { level: 2, text: "Performance Target", slug: "performance-target" },
      ],
      frontMatter: "title: Release Roadmap\\nstatus: active",
      hasMath: true,
      wordCount: 54,
    },
    2: {
      fileName: "architecture.md",
      relPath: "docs/architecture.md",
      source: "# Architecture\\n\\n## Overview\\n\\nCore logic runs in Rust with SQLite WAL storage.\\n",
      html: '<h1><span class="heading-anchor" data-anchor="architecture"></span>Architecture</h1><h2><span class="heading-anchor" data-anchor="overview"></span>Overview</h2><p>Core logic runs in Rust with SQLite WAL storage.</p><table><thead><tr><th>Layer</th><th>Role</th></tr></thead><tbody><tr><td>Core</td><td>Parsing &amp; safety</td></tr><tr><td>UI</td><td>Calm reading inbox</td></tr></tbody></table>',
      headings: [
        { level: 1, text: "Architecture", slug: "architecture" },
        { level: 2, text: "Overview", slug: "overview" },
      ],
      frontMatter: null,
      hasMath: false,
      wordCount: 28,
    },
    3: {
      fileName: "checklist.md",
      relPath: "notes/checklist.md",
      source: "# Launch Checklist\\n\\n- [x] Verify sandbox\\n- [x] Test backups\\n- [ ] Final review\\n",
      html: '<h1><span class="heading-anchor" data-anchor="launch-checklist"></span>Launch Checklist</h1><ul><li><input data-task-index="0" type="checkbox" checked=""> Verify sandbox</li><li><input data-task-index="1" type="checkbox" checked=""> Test backups</li><li><input data-task-index="2" type="checkbox"> Final review</li></ul>',
      headings: [{ level: 1, text: "Launch Checklist", slug: "launch-checklist" }],
      frontMatter: null,
      hasMath: false,
      wordCount: 16,
    },
    4: {
      fileName: "notes.md",
      relPath: "notes/notes.md",
      source: "# Sprint Notes\\n\\nFocus mode keeps only the document on screen.\\n",
      html: '<h1><span class="heading-anchor" data-anchor="sprint-notes"></span>Sprint Notes</h1><p>Focus mode keeps only the document on screen.</p>',
      headings: [{ level: 1, text: "Sprint Notes", slug: "sprint-notes" }],
      frontMatter: null,
      hasMath: false,
      wordCount: 12,
    },
  };

  const files = [1, 2, 3, 4].map((id, i) => ({
    id, projectId: 1, projectName: "acme-app",
    relPath: docs[id].relPath, fileName: docs[id].fileName,
    size: 420 + i * 110, modifiedAt: now - i * 360,
    status: id === 1 ? "changed" : id === 2 ? "unread" : "read",
    missing: false,
    diffAdded: id === 1 ? 6 : 0,
    diffRemoved: id === 1 ? 2 : 0,
    previewText: docs[id].source.replace(/\\n/g, " ").slice(0, 120),
  }));

  const timeline = [
    {
      fileId: 1, projectId: 1, projectName: "acme-app",
      relPath: "docs/roadmap.md", fileName: "roadmap.md",
      modifiedAt: now - 120, status: "changed",
      diffAdded: 6, diffRemoved: 2, changeCount: 3,
      versions: [
        { id: 4, prevVersionId: 3, versionNumber: 4, createdAt: now - 120, source: "outside", addedLines: 2, removedLines: 1 },
        { id: 3, prevVersionId: 2, versionNumber: 3, createdAt: now - 540, source: "app", addedLines: 3, removedLines: 0 },
        { id: 2, prevVersionId: 1, versionNumber: 2, createdAt: now - 1100, source: "outside", addedLines: 1, removedLines: 1 },
      ],
    },
    {
      fileId: 2, projectId: 1, projectName: "acme-app",
      relPath: "docs/architecture.md", fileName: "architecture.md",
      modifiedAt: now - 2400, status: "unread",
      diffAdded: 4, diffRemoved: 0, changeCount: 1,
      versions: [
        { id: 10, prevVersionId: 9, versionNumber: 2, createdAt: now - 2400, source: "outside", addedLines: 4, removedLines: 0 },
      ],
    },
  ];

  const sampleDiff = {
    addedLines: 3, removedLines: 1, hunkCount: 1,
    lines: [
      { kind: "equal", oldLine: 1, newLine: 1, text: "# Release Roadmap", spans: [], hunkIndex: null },
      { kind: "delete", oldLine: 2, newLine: null, text: "- [ ] Ship change timeline", spans: [], hunkIndex: 0 },
      { kind: "insert", oldLine: null, newLine: 2, text: "- [x] Ship change timeline", spans: [], hunkIndex: 0 },
      { kind: "insert", oldLine: null, newLine: 3, text: "- [ ] Review search index", spans: [], hunkIndex: 0 },
      { kind: "insert", oldLine: null, newLine: 4, text: "- [ ] Publish v1.0 checklist", spans: [], hunkIndex: 0 },
    ],
    splitRows: [
      { left: { lineNo: 1, kind: "equal", text: "# Release Roadmap", spans: [], hunkIndex: null }, right: { lineNo: 1, kind: "equal", text: "# Release Roadmap", spans: [], hunkIndex: null }, hunkIndex: null },
      { left: { lineNo: 2, kind: "delete", text: "- [ ] Ship change timeline", spans: [], hunkIndex: 0 }, right: { lineNo: 2, kind: "insert", text: "- [x] Ship change timeline", spans: [], hunkIndex: 0 }, hunkIndex: 0 },
      { left: null, right: { lineNo: 3, kind: "insert", text: "- [ ] Review search index", spans: [], hunkIndex: 0 }, hunkIndex: 0 },
      { left: null, right: { lineNo: 4, kind: "insert", text: "- [ ] Publish v1.0 checklist", spans: [], hunkIndex: 0 }, hunkIndex: 0 },
    ],
  };

  const versions = [1, 2, 3, 4].map((n) => ({
    id: n, filePath: "docs/roadmap.md", versionNumber: n,
    hash: "demo-hash-" + n, byteLen: 260 + n * 48,
    source: n % 2 === 0 ? "outside" : "app",
    createdAt: now - (5 - n) * 480,
    pinnedReviewed: n === 1,
    addedLines: n === 1 ? 0 : 2,
    removedLines: n === 1 ? 0 : 1,
    isCurrent: n === 4,
  }));

  let settings = {
    sidebarWidth: 200, fontSize: 16, editorCommand: "default",
    autoHideSidebar: false, sidebarStyle: "classic", rowDensity: "comfortable",
    showPaneNavigator: true, sameTextSize: true, sortBy: "date",
    docFont: "serif", lineWidth: 72,
  };
  let savedPanes = {
    fileIds: ${JSON.stringify(initialPanes)},
    focusedFileId: ${JSON.stringify(initialFocused)},
    minimizedFileIds: [],
  };

  window.__TAURI_INTERNALS__ = {
    transformCallback() { return cbId++; },
    unregisterCallback() {},
    convertFileSrc(p) { return p; },
    async invoke(cmd, args = {}) {
      if (cmd.startsWith("plugin:event|")) return cmd === "plugin:event|listen" ? 1 : null;
      switch (cmd) {
        case "get_settings": return { ...settings };
        case "update_settings": settings = { ...settings, ...args.settings }; return { ...settings };
        case "get_appearance_capabilities": return { blurAvailable: true, reduceTransparency: false, cornerRadius: 0 };
        case "set_window_appearance": return { blurAvailable: true, reduceTransparency: false, cornerRadius: 0 };
        case "get_demo_state": return { exists: false, edited: false, projectId: null, fileId: null };
        case "has_claude_plans_folder": return false;
        case "get_history_status": return { enabled: true, healthy: true, errorMessage: null, totalVersions: 4, totalBytes: 1840 };
        case "list_projects": return [{ id: 1, name: "acme-app", initialScanCompleted: true, muted: false, unreadCount: 1, changedCount: 1, totalCount: 4 }];
        case "list_inbox": return files.slice(0, 2);
        case "list_changes_timeline": return timeline;
        case "list_all_files": return files;
        case "list_project_files": return files;
        case "take_pending_opens": return { fileIds: [], errors: [] };
        case "get_open_panes": return savedPanes;
        case "save_open_panes": savedPanes = args.panes; return savedPanes;
        case "mark_pane_visible_read": return null;
        case "list_comments": return [];
        case "get_file_source": {
          const d = docs[args.fileId] || docs[1];
          return { content: d.source, hash: "demo-hash-4", lineEnding: "lf", trailingNewline: true, byteLen: d.source.length, readOnly: false, readOnlyReason: null };
        }
        case "render_preview_markdown": {
          const d = docs[1];
          return { fileId: 901, fileName: d.fileName, mode: "markdown", html: d.html, plainText: "", byteLen: d.source.length, truncated: false, headings: d.headings, hasCodeBlocks: false, hasMermaid: false, hasMath: d.hasMath, frontMatter: d.frontMatter, localImages: [], blockedRemoteImages: 0, wordCount: d.wordCount };
        }
        case "list_file_versions": return { versions, fileMissing: false, historyHealthy: true, historyEnabled: true, errorMessage: null, likelyRenamed: false };
        case "get_compare_cards": {
          const ids = args.versionIds?.length ? args.versionIds : [1, 2, 3, 4];
          return {
            fileId: 1, fileName: "roadmap.md", fileMissing: false, diskHash: "demo-hash-4",
            cards: ids.map((id, rank) => ({
              version: versions.find((v) => v.id === id) || versions[0],
              colorSlot: rank % 5,
              baseVersionId: id > 1 ? id - 1 : null,
              addedLines: id === 1 ? 0 : 2, removedLines: id === 1 ? 0 : 1,
              hunkCount: id === 1 ? 0 : 1, totalRows: 4, loadedOffset: 0, hasMore: false,
              rows: [
                { lineNo: 1, kind: "equal", text: "# Release Roadmap", spans: [], introducedByVersionId: null, hunkIndex: null },
                { lineNo: 2, kind: "delete", text: "Draft target v" + Math.max(1, id - 1), spans: [], introducedByVersionId: id, hunkIndex: 0 },
                { lineNo: 2, kind: "insert", text: "Shipped target v" + id, spans: [], introducedByVersionId: id, hunkIndex: 0 },
                { lineNo: 3, kind: "insert", text: "Added benchmark v" + id, spans: [], introducedByVersionId: id, hunkIndex: 0 },
              ],
            })),
          };
        }
        case "open_indexed_file": {
          const d = docs[args.fileId] || docs[1];
          return {
            indexedFileId: args.fileId,
            diskHash: "demo-hash-4",
            document: {
              fileId: 100 + args.fileId, fileName: d.fileName, mode: "markdown",
              html: d.html, plainText: "", byteLen: d.source.length, truncated: false,
              headings: d.headings, hasCodeBlocks: false, hasMermaid: false,
              hasMath: d.hasMath, frontMatter: d.frontMatter,
              localImages: [], blockedRemoteImages: 0, wordCount: d.wordCount,
            },
            diff: args.fileId === 1 ? sampleDiff : null,
          };
        }
        default: return null;
      }
    },
  };
})();
`;
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function captureWebp(cdp, pageNum, theme) {
  const { data } = await cdp.send("Page.captureScreenshot", { format: "png" });
  const pngPath = path.join(TMP_DIR, `page-${String(pageNum).padStart(2, "0")}-${theme}.png`);
  const webpPath = path.join(OUT_DIR, `page-${String(pageNum).padStart(2, "0")}-${theme}.webp`);
  fs.writeFileSync(pngPath, Buffer.from(data, "base64"));
  execFileSync(CWEBP, ["-quiet", "-q", "78", "-resize", "1440", "0", pngPath, "-o", webpPath]);
  const kb = Math.round(fs.statSync(webpPath).size / 1024);
  if (kb > 200) {
    execFileSync(CWEBP, ["-quiet", "-q", "62", "-resize", "1280", "0", pngPath, "-o", webpPath]);
  }
  const finalKb = Math.round(fs.statSync(webpPath).size / 1024);
  console.log(`saved ${path.basename(webpPath)} (${finalKb} KB)`);
  if (finalKb > 200) {
    throw new Error(`${path.basename(webpPath)} exceeded 200 KB (${finalKb} KB)`);
  }
}

async function captureTheme(port, theme) {
  const chromePort = 9600 + Math.floor(Math.random() * 250);
  const userDataDir = path.join(TMP_DIR, `profile-${theme}`);
  fs.mkdirSync(userDataDir, { recursive: true });
  const browser = spawn(
    BROWSER,
    [
      "--headless=new",
      "--disable-gpu",
      "--no-first-run",
      "--no-default-browser-check",
      `--user-data-dir=${userDataDir}`,
      `--remote-debugging-port=${chromePort}`,
      "--window-size=1280,760",
      "about:blank",
    ],
    { stdio: "ignore" },
  );

  try {
    const cdp = await makeCdp(await waitForWs(chromePort));
    await cdp.send("Page.enable");
    await cdp.send("Runtime.enable");
    await cdp.send("Emulation.setDeviceMetricsOverride", {
      width: 1280,
      height: 760,
      deviceScaleFactor: 2,
      mobile: false,
    });
    await cdp.send("Page.addScriptToEvaluateOnNewDocument", { source: buildShim(theme) });
    await cdp.send("Page.navigate", { url: `http://127.0.0.1:${port}/` });
    await sleep(900);

    const evalJs = (expression) =>
      cdp.send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });

    // 1: What this app does (Classic 3-column reading view)
    await evalJs(`document.querySelector('button[aria-label="Show changes"]')?.click()`);
    await sleep(250);
    await captureWebp(cdp, 1, theme);

    // 2: Adding and importing folders (Settings > Folders)
    await evalJs(`document.querySelector('button[aria-label="Settings"]')?.click()`);
    await sleep(250);
    await evalJs(`[...document.querySelectorAll('.settings-window .rail-item')].find(b => b.textContent.trim() === 'Folders')?.click()`);
    await sleep(200);
    await captureWebp(cdp, 2, theme);
    await evalJs(`document.querySelector('.settings-window button[aria-label="Close settings"]')?.click()`);
    await sleep(200);

    // 3: Changes timeline (expanded branch + diff view)
    await evalJs(`document.querySelector('.timeline-root .tl-expand-btn')?.click()`);
    await evalJs(`document.querySelector('button[aria-label="Show changes"]')?.click()`);
    await sleep(300);
    await captureWebp(cdp, 3, theme);

    // 4: Comparing versions (4 cards, Select all/Clear)
    await evalJs(`document.querySelector('.timeline-root .tl-version')?.click()`);
    await sleep(450);
    await evalJs(`[...document.querySelectorAll('.compare-root button')].find(b => b.textContent.trim() === 'Select all')?.click()`);
    await sleep(300);
    await captureWebp(cdp, 4, theme);
    await evalJs(`[...document.querySelectorAll('.compare-root button')].find(b => b.textContent.trim() === 'Back')?.click()`);
    await sleep(250);

    // 5..10: reload with 4 open panes so split view, centering, navigator, combined drawer, editor, outline, and share are crisp and accurate.
    const cdp2 = await makeCdp(await waitForWs(chromePort));
    await cdp2.send("Page.enable");
    await cdp2.send("Runtime.enable");
    await cdp2.send("Emulation.setDeviceMetricsOverride", {
      width: 1280,
      height: 760,
      deviceScaleFactor: 2,
      mobile: false,
    });
    await cdp2.send("Page.addScriptToEvaluateOnNewDocument", {
      source: buildShim(theme, [1, 2, 3, 4], 2),
    });
    await cdp2.send("Page.navigate", { url: `http://127.0.0.1:${port}/` });
    await sleep(950);
    const evalJs2 = (expression) =>
      cdp2.send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });

    // Switch any diff panes to Read view first.
    await evalJs2(`document.querySelectorAll('button[aria-label="Show changes"].active').forEach(b => b.click())`);
    await sleep(300);

    // 5: Split view, centring, task view, navigator (4 panes, doc 2 centered)
    await captureWebp(cdp2, 5, theme);

    // 6: Sidebar styles and auto-hide (Combined drawer pinned over centered panes)
    await evalJs2(`document.querySelector('button[aria-label="Settings"]')?.click()`);
    await sleep(200);
    await evalJs2(`[...document.querySelectorAll('.settings-window .seg-opt')].find(b => b.textContent.trim() === 'Combined')?.click()`);
    await sleep(200);
    await evalJs2(`document.querySelector('.settings-window button[aria-label="Close settings"]')?.click()`);
    await sleep(400);
    await captureWebp(cdp2, 6, theme);

    // 7: Editing, checkboxes, Vim (maximized CodeMirror Editor pane on roadmap.md with preview)
    await evalJs2(`(() => { const btn = [...document.querySelectorAll('.pane-navigator .nav-chip')].find(b => b.textContent.includes('roadmap.md')); btn?.click(); })()`);
    await sleep(450);
    await evalJs2(`document.querySelector('.document-pane.focused button[aria-label="Maximize pane"]')?.click()`);
    await sleep(350);
    await evalJs2(`document.querySelector('.document-pane.focused button[aria-label="Show changes"].active')?.click()`);
    await evalJs2(`document.querySelector('.document-pane.focused button[aria-label="Edit"]')?.click()`);
    await sleep(450);
    await captureWebp(cdp2, 7, theme);
    await evalJs2(`document.querySelector('.document-pane.focused button[aria-label="Edit"]')?.click()`);
    await sleep(250);

    // 8: Outline, links, quick open, focus mode (Outline panel open on roadmap.md read view)
    await evalJs2(`document.querySelector('.document-pane.focused button[aria-label="Show changes"].active')?.click()`);
    await evalJs2(`document.querySelector('.document-pane.focused button[aria-label="Outline"]')?.click()`);
    await sleep(250);
    await captureWebp(cdp2, 8, theme);

    // 9: Export and print (clean read view with Share button, Properties, KaTeX, footnotes)
    await evalJs2(`document.querySelector('.document-pane.focused button[aria-label="Outline"]')?.click()`);
    await sleep(250);
    await captureWebp(cdp2, 9, theme);
    await evalJs2(`document.querySelector('.document-pane.focused button[aria-label="Restore pane"]')?.click()`);
    await sleep(350);

    // 10: Appearance and shortcuts (Settings > Appearance showing 5 themes + surface sliders)
    await evalJs2(`document.querySelector('button[aria-label="Settings"]')?.click()`);
    await sleep(250);
    await evalJs2(`[...document.querySelectorAll('.settings-window .rail-item')].find(b => b.textContent.trim() === 'Appearance')?.click()`);
    await sleep(200);
    await captureWebp(cdp2, 10, theme);

    cdp2.close();
    cdp.close();
  } finally {
    browser.kill("SIGTERM");
  }
}

const { server, port } = await startServer();
try {
  await captureTheme(port, "light");
  await captureTheme(port, "dark");
  console.log("Generated all 20 real UI guide WebP screenshots in static/guide/");
} finally {
  server.close();
  fs.rmSync(TMP_DIR, { recursive: true, force: true });
}
