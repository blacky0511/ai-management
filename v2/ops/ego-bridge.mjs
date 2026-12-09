// Ego Lite live remote-view bridge (launched by v2-core via `ego-browser nodejs` stdin).
// Expects `BRIDGE_PORT` and `BRIDGE_TOKEN` constants prepended by v2-core.
const http = await import("node:http");

const IDLE_TIMEOUT_MS = 20 * 60 * 1000;
let lastActivityAt = Date.now();
let opChain = Promise.resolve();

const state = {
  spaceId: null,
  spaceName: "",
  ownership: "",
  task: null,
  page: null,
  targetId: "",
  url: "",
  title: "",
  frameSeq: 0,
  viewport: { width: 1280, height: 800, dpr: 1 },
};

function enqueue(fn) {
  const next = opChain.then(fn, fn);
  opChain = next.catch(() => {});
  return next;
}

function safeStr(v) {
  return typeof v === "string" ? v : v == null ? "" : String(v);
}

async function readPageMeta(page) {
  let url = "";
  let title = "";
  let viewport = { ...state.viewport };
  try {
    url = safeStr(await page.url());
  } catch (_) {}
  try {
    title = safeStr(await page.title());
  } catch (_) {}
  try {
    const vp = await page.evaluate(() => ({
      width: Math.max(320, Math.round(window.innerWidth || document.documentElement?.clientWidth || 1280)),
      height: Math.max(240, Math.round(window.innerHeight || document.documentElement?.clientHeight || 800)),
      dpr: Number(window.devicePixelRatio || 1) || 1,
    }));
    if (vp && vp.width && vp.height) {
      viewport = vp;
      state.viewport = vp;
    }
  } catch (_) {}
  if (url) state.url = url;
  if (title) state.title = title;
  return { url: state.url, title: state.title, viewport };
}

async function listSpacesSafe() {
  try {
    const raw = await listTaskSpaces();
    return Array.isArray(raw)
      ? raw.map((s) => {
          const recent = Array.isArray(s.recentTabTitles)
            ? s.recentTabTitles.map(safeStr).filter(Boolean)
            : [];
          const displayName = safeStr(s.name).trim() || recent[0] || `작업 공간 #${s.id}`;
          return {
            id: s.id,
            name: displayName,
            ownership: safeStr(s.ownership),
            recentTabTitles: recent,
          };
        })
      : [];
  } catch (_) {
    return [];
  }
}

async function listCurrentTabsSafe() {
  if (!state.task) return [];
  try {
    const raw = await state.task.tabs();
    return Array.isArray(raw)
      ? raw.map((t, idx) => ({
          index: idx,
          targetId: safeStr(t.targetId),
          title: safeStr(t.title),
          url: safeStr(t.url),
          active: Boolean(t.active),
          label: safeStr(t.label),
          openedBy: safeStr(t.openedBy),
        }))
      : [];
  } catch (_) {
    return [];
  }
}

async function openOrAttachSpace(opts = {}) {
  const spaces = await listSpacesSafe();
  const reqId = opts.spaceId != null && opts.spaceId !== "" ? Number(opts.spaceId) : null;
  const reqHint = safeStr(opts.hint).trim().toLowerCase();
  const createName = safeStr(opts.createName).trim();

  let entry = null;
  if (createName) {
    entry = spaces.find((s) => s.name === createName) || null;
  } else if (reqId != null && Number.isFinite(reqId)) {
    entry = spaces.find((s) => Number(s.id) === reqId) || null;
  } else if (reqHint) {
    entry =
      spaces.find((s) => s.name.toLowerCase().includes(reqHint) || String(s.id) === reqHint) ||
      null;
  }

  if (!entry && !createName && state.spaceId != null) {
    entry = spaces.find((s) => Number(s.id) === Number(state.spaceId)) || null;
  }
  if (!entry && !createName && spaces.length > 0) {
    entry =
      spaces.find((s) => s.ownership === "agentDelegatedToUser") ||
      spaces[spaces.length - 1];
  }

  let task = null;
  if (!entry) {
    const name = createName || "지휘소 웹 에고라이트";
    task = await taskSpace(name);
    state.spaceId = task.spaceId;
    state.spaceName = name;
    state.ownership = safeStr(task.ownership || "agent");
  } else if (state.task && Number(state.spaceId) === Number(entry.id)) {
    task = state.task;
    state.spaceName = entry.name;
    state.ownership = entry.ownership;
  } else {
    if (entry.ownership === "user") {
      task = await claimTaskSpace(entry.id);
    } else if (entry.ownership === "agentDelegatedToUser") {
      task = await takeOverTaskSpace(entry.id);
    } else {
      task = await taskSpace(entry.id);
    }
    state.spaceId = task.spaceId;
    state.spaceName = entry.name;
    state.ownership = safeStr(task.ownership || entry.ownership);
  }
  state.task = task;

  const tabs = await task.tabs();
  const reqTarget = safeStr(opts.targetId).trim();
  let chosen = null;
  if (reqTarget) {
    chosen = tabs.find((t) => safeStr(t.targetId) === reqTarget) || null;
    if (chosen) {
      try {
        await task.cdp("Target.activateTarget", { targetId: reqTarget });
      } catch (_) {}
    }
  }
  if (!chosen && state.targetId) {
    chosen = tabs.find((t) => safeStr(t.targetId) === state.targetId) || null;
  }
  if (!chosen) {
    chosen = tabs.find((t) => t.active) || tabs[0] || null;
  }

  let page = null;
  if (!chosen) {
    page = await task.newPage();
  } else if (chosen.label) {
    page = task.page(chosen.label);
  } else {
    page = await task.adopt(chosen.page);
  }
  state.page = page;
  state.targetId = safeStr(chosen?.targetId || page.targetId || "");

  const reqUrl = safeStr(opts.url).trim();
  if (reqUrl && /^https?:\/\//i.test(reqUrl)) {
    await page.goto(reqUrl, { waitUntil: "domcontentloaded", timeout: 25000 }).catch(() => {});
  }

  const meta = await readPageMeta(page);
  const freshSpaces = await listSpacesSafe();
  const freshTabs = await listCurrentTabsSafe();
  return {
    ok: true,
    spaceId: state.spaceId,
    spaceName: state.spaceName,
    ownership: state.ownership,
    targetId: state.targetId,
    url: meta.url,
    title: meta.title,
    viewport: meta.viewport,
    spaces: freshSpaces,
    tabs: freshTabs,
  };
}

async function captureFrame(quality) {
  if (!state.page || !state.task) {
    await openOrAttachSpace({});
  }
  const page = state.page;
  const q = Math.min(92, Math.max(35, Number(quality) || 72));
  let buf = null;
  let contentType = "image/jpeg";
  try {
    const res = await page.cdp("Page.captureScreenshot", {
      format: "jpeg",
      quality: q,
    });
    if (res && typeof res.data === "string" && res.data.length > 0) {
      buf = Buffer.from(res.data, "base64");
    }
  } catch (_) {}

  if (!buf) {
    const fs = await import("node:fs/promises");
    const shotPath = await page.screenshot();
    buf = await fs.readFile(shotPath);
    contentType = "image/png";
  }
  state.frameSeq = (state.frameSeq + 1) % 100000;
  let meta = { url: state.url, title: state.title, viewport: state.viewport };
  if (!state.url || state.frameSeq % 4 === 1) {
    meta = await readPageMeta(page);
  }
  return { buf, contentType, meta };
}

async function dispatchFastClick(page, x, y, clickCount = 1) {
  try {
    await page.cdp("Input.dispatchMouseEvent", { type: "mouseMoved", x, y, button: "none", buttons: 0 });
    for (let c = 1; c <= clickCount; c += 1) {
      await page.cdp("Input.dispatchMouseEvent", { type: "mousePressed", x, y, button: "left", buttons: 1, clickCount: c });
      await page.cdp("Input.dispatchMouseEvent", { type: "mouseReleased", x, y, button: "left", buttons: 0, clickCount: c });
    }
    return;
  } catch (_) {}
  for (let c = 0; c < clickCount; c += 1) {
    await page.mouse.click(x, y);
  }
}

async function performAction(body) {
  const type = safeStr(body.type).trim();
  if (type === "handoff") {
    if (state.task) {
      try {
        await state.task.handOff();
      } catch (_) {}
    }
    state.task = null;
    state.page = null;
    state.targetId = "";
    return { ok: true, handedOff: true, spaceId: state.spaceId };
  }

  if (!state.page || !state.task) {
    await openOrAttachSpace({ spaceId: body.spaceId, hint: body.hint });
  }
  const page = state.page;
  const task = state.task;

  if (type === "click") {
    const x = Math.max(0, Math.round(Number(body.x) || 0));
    const y = Math.max(0, Math.round(Number(body.y) || 0));
    await dispatchFastClick(page, x, y, 1);
  } else if (type === "dblclick") {
    const x = Math.max(0, Math.round(Number(body.x) || 0));
    const y = Math.max(0, Math.round(Number(body.y) || 0));
    await dispatchFastClick(page, x, y, 2);
  } else if (type === "wheel") {
    const x = Math.max(0, Math.round(Number(body.x) || 200));
    const y = Math.max(0, Math.round(Number(body.y) || 200));
    const deltaY = Math.max(-2400, Math.min(2400, Math.round(Number(body.deltaY) || 0)));
    try {
      await page.cdp("Input.dispatchMouseEvent", {
        type: "mouseWheel",
        x,
        y,
        deltaX: 0,
        deltaY,
      });
    } catch (_) {
      await page.mouse.move(x, y);
      await page.mouse.wheel(0, deltaY);
    }
  } else if (type === "type") {
    const text = safeStr(body.text);
    if (text) {
      await page.keyboard.insertText(text);
    }
  } else if (type === "key") {
    const key = safeStr(body.key).trim();
    if (key) {
      await page.keyboard.press(key);
    }
  } else if (type === "goto") {
    let url = safeStr(body.url).trim();
    if (url && !/^https?:\/\//i.test(url)) {
      url = `https://${url}`;
    }
    if (url) {
      await page.goto(url, { waitUntil: "domcontentloaded", timeout: 25000 }).catch(() => {});
    }
  } else if (type === "back") {
    await page.evaluate(() => window.history.back()).catch(() => {});
  } else if (type === "forward") {
    await page.evaluate(() => window.history.forward()).catch(() => {});
  } else if (type === "reload") {
    await page.reload({ waitUntil: "domcontentloaded", timeout: 25000 }).catch(() => {});
  } else if (type === "new_tab") {
    const newPage = await task.newPage();
    state.page = newPage;
    state.targetId = safeStr(newPage.targetId || "");
    const url = safeStr(body.url).trim();
    if (url && /^https?:\/\//i.test(url)) {
      await newPage.goto(url, { waitUntil: "domcontentloaded", timeout: 25000 }).catch(() => {});
    }
  } else if (type === "switch_tab") {
    return openOrAttachSpace({ spaceId: state.spaceId, targetId: body.targetId });
  } else {
    throw new Error(`unsupported action type: ${type}`);
  }

  const fastInteractive = type === "click" || type === "dblclick" || type === "wheel" || type === "type" || type === "key";
  const meta = fastInteractive
    ? { url: state.url, title: state.title, viewport: state.viewport }
    : await readPageMeta(state.page);
  const tabs = fastInteractive ? undefined : await listCurrentTabsSafe();
  return {
    ok: true,
    spaceId: state.spaceId,
    spaceName: state.spaceName,
    targetId: state.targetId,
    url: meta.url,
    title: meta.title,
    viewport: meta.viewport,
    ...(tabs ? { tabs } : {}),
  };
}

function readJsonBody(req) {
  return new Promise((resolve, reject) => {
    const chunks = [];
    let total = 0;
    req.on("data", (chunk) => {
      total += chunk.length;
      if (total > 2 * 1024 * 1024) {
        reject(new Error("request body too large"));
        return;
      }
      chunks.push(chunk);
    });
    req.on("end", () => {
      const raw = Buffer.concat(chunks).toString("utf8").trim();
      if (!raw) {
        resolve({});
        return;
      }
      try {
        resolve(JSON.parse(raw));
      } catch (err) {
        reject(err);
      }
    });
    req.on("error", reject);
  });
}

function sendJson(res, status, payload) {
  const body = Buffer.from(JSON.stringify(payload), "utf8");
  res.writeHead(status, {
    "Content-Type": "application/json; charset=utf-8",
    "Content-Length": body.length,
    "Cache-Control": "no-store",
  });
  res.end(body);
}

const server = http.createServer(async (req, res) => {
  lastActivityAt = Date.now();
  const tok = safeStr(req.headers["x-ego-bridge-token"]);
  if (tok !== BRIDGE_TOKEN) {
    sendJson(res, 401, { ok: false, error: "unauthorized" });
    return;
  }

  const parsed = new URL(req.url || "/", `http://127.0.0.1:${BRIDGE_PORT}`);
  const path = parsed.pathname;

  try {
    if (req.method === "GET" && path === "/health") {
      sendJson(res, 200, { ok: true, pid: process.pid, spaceId: state.spaceId });
      return;
    }

    if (req.method === "GET" && path === "/spaces") {
      const result = await enqueue(async () => {
        const spaces = await listSpacesSafe();
        const tabs = await listCurrentTabsSafe();
        return {
          ok: true,
          spaces,
          spaceId: state.spaceId,
          spaceName: state.spaceName,
          ownership: state.ownership,
          targetId: state.targetId,
          tabs,
          viewport: state.viewport,
        };
      });
      sendJson(res, 200, result);
      return;
    }

    if (req.method === "POST" && path === "/select") {
      const body = await readJsonBody(req);
      const result = await enqueue(() => openOrAttachSpace(body));
      sendJson(res, 200, result);
      return;
    }

    if (req.method === "GET" && path === "/frame") {
      const quality = parsed.searchParams.get("quality");
      const { buf, contentType, meta } = await enqueue(() => captureFrame(quality));
      res.writeHead(200, {
        "Content-Type": contentType,
        "Content-Length": buf.length,
        "Cache-Control": "no-store",
        "X-Ego-Space-Id": safeStr(state.spaceId),
        "X-Ego-Space-Name": encodeURIComponent(state.spaceName),
        "X-Ego-Target-Id": safeStr(state.targetId),
        "X-Ego-Url": encodeURIComponent(meta.url),
        "X-Ego-Title": encodeURIComponent(meta.title),
        "X-Ego-Viewport-W": String(meta.viewport.width || 1280),
        "X-Ego-Viewport-H": String(meta.viewport.height || 800),
      });
      res.end(buf);
      return;
    }

    if (req.method === "POST" && path === "/action") {
      const body = await readJsonBody(req);
      const result = await enqueue(() => performAction(body));
      sendJson(res, 200, result);
      return;
    }

    sendJson(res, 404, { ok: false, error: "not found" });
  } catch (err) {
    const msg = err && err.message ? String(err.message) : String(err);
    sendJson(res, 500, { ok: false, error: msg });
  }
});

process.on("uncaughtException", () => {});
process.on("unhandledRejection", () => {});

const idleTimer = setInterval(() => {
  if (Date.now() - lastActivityAt > IDLE_TIMEOUT_MS) {
    clearInterval(idleTimer);
    server.close(() => process.exit(0));
  }
}, 60_000);
idleTimer.unref?.();

await new Promise((resolve, reject) => {
  server.once("error", reject);
  server.listen(BRIDGE_PORT, "127.0.0.1", resolve);
});
console.log(`EGO_BRIDGE_READY:${BRIDGE_PORT}`);
// Keep process alive until server closes.
await new Promise((resolve) => server.once("close", resolve));
