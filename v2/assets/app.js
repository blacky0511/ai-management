(() => {
  const state = {
    view: "village",
    projectId: "",
    selectedRunId: "",
    token: localStorage.getItem("v2_api_token") || sessionStorage.getItem("v2_api_token") || "",
    dashboard: null,
  };

  // 화면 이어 보기용 저장소 (uiSnap 참고). 이 브라우저에만 남고 서버로는 가지 않는다.
  const UI_KEY = "v2_ui_state";
  const UI_VIEWS = ["village", "projects", "roster", "settings"];
  const ui = (() => {
    try {
      const v = JSON.parse(localStorage.getItem(UI_KEY) || "{}");
      return v && typeof v === "object" ? v : {};
    } catch (_) {
      return {};
    }
  })();
  if (!ui.drafts || typeof ui.drafts !== "object") ui.drafts = {};
  function uiSave() {
    try {
      localStorage.setItem(UI_KEY, JSON.stringify(ui));
    } catch (_) {}
  }
  const hqSyncChannel = typeof BroadcastChannel === "function" ? new BroadcastChannel("v2_hq_sync") : null;
  function notifyHqSync(reason) {
    const payload = { reason: String(reason || "update"), ts: Date.now() };
    try {
      if (hqSyncChannel) hqSyncChannel.postMessage(payload);
    } catch (_) {}
    try {
      localStorage.setItem("v2_hq_sync_ping", JSON.stringify(payload));
    } catch (_) {}
  }
  if (UI_VIEWS.includes(ui.view)) state.view = ui.view;
  let pendingDeepLinkJobId = "";
  try {
    const qJob = new URLSearchParams(window.location.search).get("job");
    if (qJob && qJob.trim()) {
      pendingDeepLinkJobId = qJob.trim();
      state.view = "village";
    }
  } catch (_) {}

  const els = {
    projectSelect: document.getElementById("projectSelect"),
    refreshBtn: document.getElementById("refreshBtn"),
    authBtn: document.getElementById("authBtn"),
    bellBtn: document.getElementById("bellBtn"),
    bellCount: document.getElementById("bellCount"),
    alertHost: document.getElementById("alertHost"),
    toastHost: document.getElementById("toastHost"),
    viewHost: document.getElementById("viewHost"),
    limitBox: document.getElementById("limitBox"),
    clockBox: document.getElementById("clockBox"),
    projectBar: document.getElementById("projectBar"),
    authDialog: document.getElementById("authDialog"),
    authForm: document.getElementById("authForm"),
    tokenForm: document.getElementById("tokenForm"),
    usernameInput: document.getElementById("usernameInput"),
    passwordInput: document.getElementById("passwordInput"),
    togglePwBtn: document.getElementById("togglePwBtn"),
    authError: document.getElementById("authError"),
    authSubtitle: document.getElementById("authSubtitle"),
    loginSubmitBtn: document.getElementById("loginSubmitBtn"),
    logoutBtn: document.getElementById("logoutBtn"),
    tokenInput: document.getElementById("tokenInput"),
    closeAuthBtn: document.getElementById("closeAuthBtn"),
    tabs: Array.from(document.querySelectorAll(".nav-tab")),
  };

  if ("serviceWorker" in navigator) {
    navigator.serviceWorker.register("/sw.js?v=20261210p15", { updateViaCache: "none" }).catch(() => {});
  }

  function esc(val) {
    return String(val ?? "")
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;");
  }

  function showToast(msg, isError = false) {
    if (!els.toastHost) return;
    els.toastHost.innerHTML = `<div class="toast ${isError ? "toast-err" : ""}" role="status">${esc(msg)}</div>`;
    // 앞선 안내의 지우기 예약이 새 안내를 일찍 지우지 않도록 예약을 새로 건다.
    clearTimeout(showToast.timer);
    showToast.timer = setTimeout(() => {
      if (els.toastHost) els.toastHost.innerHTML = "";
    }, 5000);
  }

  function badge(status) {
    const s = String(status || "unknown");
    if (["ready", "pass", "merged", "completed", "confirmed", "ready_for_human_merge", "accepted", "approved", "sent", "available", "active", "ok"].includes(s)) {
      return `<span class="badge badge-ok">✓ ${esc(s)}</span>`;
    }
    if (["blocked", "failed", "rejected", "contradicted", "stale", "error", "mismatch"].includes(s)) {
      return `<span class="badge badge-blocked">! ${esc(s)}</span>`;
    }
    if (["approval_pending", "ask_user", "pending_acceptance", "queued", "running", "disagree", "unobserved"].includes(s)) {
      return `<span class="badge badge-warn">▲ ${esc(s)}</span>`;
    }
    return `<span class="badge badge-info">• ${esc(s)}</span>`;
  }

  const PROVIDER_OPTIONS = [
    { id: "openai-codex", label: "openai-codex (Codex CLI · GPT)" },
    { id: "claude-cli", label: "claude-cli (Claude Code CLI)" },
    { id: "gemini-cli", label: "gemini-cli (Antigravity / Gemini Ultra)" },
    { id: "inferhub", label: "inferhub (DeepSeek / Kimi / Qwen)" },
  ];

  const PROVIDER_MODELS = {
    "openai-codex": [
      { id: "gpt-6.3-astra", label: "GPT-6.3 Astra (아스트라 6.3 · 최신 플래그십)" },
      { id: "gpt-6.2-sol", label: "GPT-6.2 Sol" },
      { id: "gpt-6.2-astra", label: "GPT-6.2 Astra (아스트라 6.2)" },
      { id: "gpt-6.1-sol", label: "GPT-6.1 Sol" },
      { id: "gpt-6.1-terra", label: "GPT-6.1 Terra" },
      { id: "gpt-6-sol", label: "GPT-6 Sol" },
      { id: "gpt-6-astra", label: "GPT-6 Astra (아스트라 6.0)" },
      { id: "gpt-6-luna", label: "GPT-6 Luna" },
      { id: "gpt-5.6-luna", label: "GPT-5.6 Luna" },
    ],
    "claude-cli": [
      { id: "claude-fable-5-2", label: "Claude Fable 5.2 (최신 초장기·최고성능)" },
      { id: "claude-fable-5-1[1m]", label: "Claude Fable 5.1 [1M] (장기·고난도)" },
      { id: "claude-fable-5-1", label: "Claude Fable 5.1" },
      { id: "claude-opus-5-5", label: "Claude Opus 5.5 (최신 플래그십)" },
      { id: "claude-sonnet-5-5", label: "Claude Sonnet 5.5 (최신 밸런스)" },
      { id: "claude-opus-4-6", label: "Claude Opus 4.6" },
      { id: "claude-sonnet-4-6", label: "Claude Sonnet 4.6" },
      { id: "claude-haiku-4-5", label: "Claude Haiku 4.5 (고속)" },
      { id: "fable", label: "fable (최신 Fable 별칭)" },
      { id: "opus", label: "opus (최신 Opus 별칭)" },
      { id: "sonnet", label: "sonnet (최신 Sonnet 별칭)" },
      { id: "haiku", label: "haiku (최신 Haiku 별칭)" },
    ],
    "gemini-cli": [
      { id: "gemini-4-neon", label: "Gemini 4 Neon (최신 플래그십 · 추론 강도 자동 조합)" },
      { id: "gemini-4-carbon", label: "Gemini 4 Carbon (밸런스 · 추론 강도 자동 조합)" },
      { id: "gemini-4-hydrogen", label: "Gemini 4 Hydrogen (고속 · 추론 강도 자동 조합)" },
      { id: "claude-opus-5-5", label: "Claude Opus 5.5 (AGY 경유)" },
      { id: "claude-sonnet-5-5", label: "Claude Sonnet 5.5 (AGY 경유)" },
    ],
    "inferhub": [
      { id: "combo/ds1017", label: "DeepSeek Max (combo/ds1017 · 추천)" },
      { id: "deepseek-v4.1-flash", label: "DeepSeek V4.1 Flash" },
      { id: "ali/deepseek-v4.1-flash-1017", label: "DeepSeek V4.1 Flash 1017" },
      { id: "ali/deepseek-v4-pro-0813", label: "DeepSeek V4 Pro 0813" },
      { id: "kimi-k3.1-pro", label: "Kimi K3.1 Pro" },
      { id: "combo/kimi-3-1-pro", label: "Kimi 3.1 Pro (combo)" },
      { id: "ali/kimi-k3", label: "Kimi K3" },
      { id: "ali/qwen4-max", label: "Qwen 4 Max" },
      { id: "ali/glm-5.3", label: "GLM 5.3" },
    ],
  };

  function providerOptionsHtml(selected, allowEmpty = false) {
    const opts = allowEmpty
      ? [`<option value="" ${!selected ? "selected" : ""}>직원 기본값 유지</option>`]
      : [];
    const known = PROVIDER_OPTIONS.some((p) => p.id === selected);
    for (const p of PROVIDER_OPTIONS) {
      opts.push(`<option value="${esc(p.id)}" ${p.id === selected ? "selected" : ""}>${esc(p.label)}</option>`);
    }
    if (selected && !known) {
      opts.push(`<option value="${esc(selected)}" selected>${esc(selected)}</option>`);
    }
    return opts.join("");
  }

  function modelOptionsHtml(providerId, selectedModel, allowEmpty = false) {
    const list = PROVIDER_MODELS[providerId] || [];
    const opts = allowEmpty
      ? [`<option value="" ${!selectedModel ? "selected" : ""}>직원 기본값 유지</option>`]
      : [];
    const known = list.some((m) => m.id === selectedModel);
    if (selectedModel && !known) {
      opts.push(`<option value="${esc(selectedModel)}" selected>${esc(selectedModel)} (현재 설정)</option>`);
    }
    for (const m of list) {
      const isSelected = selectedModel ? m.id === selectedModel : (!allowEmpty && opts.length === 0);
      opts.push(`<option value="${esc(m.id)}" ${isSelected ? "selected" : ""}>${esc(m.label)}</option>`);
    }
    opts.push(`<option value="__custom__">✏ 직접 입력...</option>`);
    return opts.join("");
  }

  function csvList(raw) {
    return String(raw || "")
      .split(",")
      .map((s) => s.trim())
      .filter(Boolean);
  }

  function showAuthError(msg) {
    if (!els.authError) return;
    if (!msg) {
      els.authError.textContent = "";
      els.authError.hidden = true;
    } else {
      els.authError.textContent = msg;
      els.authError.hidden = false;
    }
  }

  async function refreshAuthDialogState() {
    showAuthError("");
    if (els.tokenInput) els.tokenInput.value = state.token;
    try {
      const headers = {};
      if (state.token) headers["Authorization"] = `Bearer ${state.token}`;
      const res = await fetch("/api/v1/auth/status", { headers, credentials: "same-origin" });
      if (res.ok) {
        const info = await res.json();
        if (els.logoutBtn) els.logoutBtn.hidden = !info.authenticated || info.local_auto_auth;
        if (els.authSubtitle) {
          if (info.authenticated && info.username) {
            els.authSubtitle.textContent = info.local_auto_auth
              ? "현재 이 PC에서 자동 인증으로 접속 중입니다."
              : `현재 '${info.username}' 계정으로 로그인되어 있습니다.`;
          } else if (info.password_login_enabled === false) {
            els.authSubtitle.textContent = "서버에 어드민 비밀번호가 아직 설정되지 않았습니다. 아래 API 토큰 칸을 사용하거나 서버에 비밀번호를 설정하세요.";
          } else {
            els.authSubtitle.textContent = "어드민 아이디와 비밀번호를 입력하세요. 로그인하면 이 브라우저에서 30일간 유지됩니다.";
          }
        }
      }
    } catch (_) {}
  }

  function openAuthDialog() {
    refreshAuthDialogState();
    if (!els.authDialog.open) {
      els.authDialog.showModal();
    }
    if (els.usernameInput && !els.usernameInput.value) {
      els.usernameInput.focus();
    } else if (els.passwordInput) {
      els.passwordInput.focus();
    }
  }

  async function api(path, options = {}) {
    const headers = Object.assign({ "Content-Type": "application/json" }, options.headers || {});
    if (state.token) {
      headers["Authorization"] = `Bearer ${state.token}`;
    }
    const res = await fetch(path, Object.assign({ credentials: "same-origin", cache: "no-store" }, options, { headers }));
    if (res.status === 401) {
      openAuthDialog();
      throw new Error("로그인이 필요합니다 (401 Unauthorized)");
    }
    const data = await res.json();
    if (!res.ok) {
      throw new Error(data.error || `HTTP ${res.status}`);
    }
    return data;
  }

  function openRoutinesTab() {
    const tab = document.querySelector('.nav-tab[data-view="routines"]');
    if (tab) {
      tab.click();
    } else {
      switchView("routines");
    }
  }

  function stAutomationMeta(status, delayedMinutes) {
    switch (status) {
      case "done":
        return { cls: "is-done", mark: "✓", stat: "✓", label: "완료" };
      case "running":
        return { cls: "is-running", mark: "●", stat: "● 진행", label: "진행 중" };
      case "delayed":
        return {
          cls: "is-delayed",
          mark: "⚠",
          stat: delayedMinutes ? `⚠ ${delayedMinutes}분` : "⚠ 지연",
          label: delayedMinutes ? `지연 (${delayedMinutes}분)` : "지연",
        };
      case "failed":
        return { cls: "is-failed", mark: "✕", stat: "✕ 실패", label: "실패" };
      case "not_scheduled_today":
        return { cls: "is-tomorrow", mark: "·", stat: "내일부터", label: "내일부터" };
      default:
        return { cls: "is-pending", mark: "⏳", stat: "⏳ 대기", label: "대기" };
    }
  }

  function stAutomationAlertItems() {
    const board = typeof st === "object" && st ? st.todayAutomations : null;
    if (!board || !Array.isArray(board.items)) return [];
    return board.items.filter((i) => i && (i.status === "failed" || i.status === "delayed"));
  }

  function stElapsedMinutesOf(job) {
    if (!job) return 0;
    const raw = job.runCreatedAt || job.dispatchedAt || job.createdAt || "";
    const ms = typeof stUsToMs === "function" ? stUsToMs(raw) : 0;
    if (!ms) return 0;
    return Math.max(0, Math.floor((Date.now() - ms) / 60000));
  }

  function stLongRunningJobs() {
    const list = typeof st === "object" && st && Array.isArray(st.realJobs) ? st.realJobs : [];
    return list
      .filter((j) => j && j.status === "working" && !j.isMaster && !j.demo)
      .map((j) => ({ job: j, mins: stElapsedMinutesOf(j) }))
      .filter((x) => x.mins >= 60);
  }

  function renderAlerts(blockedRuns) {
    state.lastBlockedRuns = Array.isArray(blockedRuns) ? blockedRuns : [];
    const active = state.lastBlockedRuns.filter((r) => !(st && st.acked && r && r.task_id && st.acked.has(r.task_id)));
    const autoAlerts = stAutomationAlertItems();
    const longRuns = stLongRunningJobs();
    const banners = [];
    if (longRuns.length > 0) {
      const first = longRuns[0];
      const summary = longRuns
        .slice(0, 2)
        .map(({ job, mins }) => {
          const who = typeof stName === "function" && job.employeeId ? stName(job.employeeId) : job.employeeId || "워커";
          return `${esc(who)} · ${esc(job.title || job.projectName || job.id.slice(0, 8))} (${mins}분째)`;
        })
        .join(", ");
      const extra = longRuns.length > 2 ? ` 외 ${longRuns.length - 2}건` : "";
      banners.push(`<div class="alert-banner alert-banner-long" role="alert">
        <span><strong>1시간 초과 실행 중 (${longRuns.length}건)</strong> — ${summary}${extra} · 강제 중단 없이 계속 진행 중입니다</span>
        <button type="button" class="alert-banner-btn" data-alert-act="watch-job" data-job="${esc(first.job.id)}">지켜보기</button>
      </div>`);
    }
    if (active.length > 0) {
      banners.push(`<div class="alert-banner" role="alert">
        <strong>차단 경보 (${active.length}건)</strong> —
        ${active.map((r) => `${esc(r.id.slice(0, 8))} (${esc(r.employee_id)} · ${esc(r.policy_state)})`).join(", ")}
      </div>`);
    }
    if (autoAlerts.length > 0) {
      const summary = autoAlerts
        .slice(0, 3)
        .map((item) => {
          const kind = item.status === "failed" ? "실패" : item.delayed_minutes ? `${item.delayed_minutes}분 지연` : "지연";
          return `${esc(item.schedule_time)} ${esc(item.title)} (${kind})`;
        })
        .join(", ");
      const extra = autoAlerts.length > 3 ? ` 외 ${autoAlerts.length - 3}건` : "";
      banners.push(`<div class="alert-banner alert-banner-auto" role="alert">
        <span><strong>자동화 경보 (${autoAlerts.length}건)</strong> — ${summary}${extra}</span>
        <button type="button" class="alert-banner-btn" data-alert-act="open-routines">루틴 확인</button>
      </div>`);
    }
    els.alertHost.innerHTML = banners.join("");
  }

  if (els.alertHost) {
    els.alertHost.addEventListener("click", (e) => {
      if (e.target.closest('[data-alert-act="open-routines"]')) {
        openRoutinesTab();
        return;
      }
      const watchBtn = e.target.closest('[data-alert-act="watch-job"]');
      if (watchBtn && watchBtn.dataset.job && typeof stOpenJob === "function") {
        if (state.view !== "village") switchView("village");
        stOpenJob(watchBtn.dataset.job);
      }
    });
  }

  function switchView(nextView) {
    if (nextView !== "village") {
      uiSnap();
      stUnmount();
    }
    state.view = nextView;
    ui.view = nextView;
    uiSave();
    els.tabs.forEach((t) => t.setAttribute("aria-selected", String(t.dataset.view === nextView)));
    render();
  }

  // ---------- 프로젝트 (등록하기 · 관리하기) ----------
  // 지켜야 할 것·기억해야 할 것·하지 말아야 할 것은 직원(워커)에게 가는 프로젝트 지침서 한 장에 세 칸으로 적는다.
  // 엘빈 대화와 도면 작성에도 반영되도록 지켜야 할 것+기억해야 할 것은 목표의 '제약', 하지 말아야 할 것은 목표의 '금지'에 같이 넣는다.
  const PJ_SECTIONS = [
    { key: "keep", title: "지켜야 할 것", hint: "예: 기존 로그인 방식은 바꾸지 않는다" },
    { key: "remember", title: "기억해야 할 것", hint: "예: 운영 서버는 매일 새벽 3시에 재시작된다" },
    { key: "avoid", title: "하지 말아야 할 것", hint: "예: 결제 관련 파일은 건드리지 않는다" },
  ];
  const pj = { open: "", cache: {}, emps: [], owner: {}, nameOf: {} };

  function pjLines(text) {
    return String(text || "")
      .split(/\r?\n/)
      .map((s) => s.replace(/^\s*[-•*]\s*/, "").trim())
      .filter(Boolean);
  }

  // 지침서를 세 칸으로 나눈다. 칸 제목이 없는 옛 지침서는 통째로 '지켜야 할 것'에 넣는다(내용을 잃지 않게).
  function pjSplitGuide(text) {
    const out = { keep: "", remember: "", avoid: "" };
    const raw = String(text || "");
    if (!PJ_SECTIONS.some((s) => raw.includes(`## ${s.title}`))) {
      out.keep = raw.trim();
      return out;
    }
    let cur = "";
    raw.split(/\r?\n/).forEach((line) => {
      const head = PJ_SECTIONS.find((s) => line.trim() === `## ${s.title}`);
      if (head) {
        cur = head.key;
        return;
      }
      if (cur) out[cur] += (out[cur] ? "\n" : "") + line;
    });
    Object.keys(out).forEach((k) => (out[k] = out[k].trim()));
    return out;
  }

  function pjJoinGuide(parts) {
    return PJ_SECTIONS.filter((s) => String(parts[s.key] || "").trim())
      .map((s) => `## ${s.title}\n${String(parts[s.key]).trim()}`)
      .join("\n\n");
  }

  const TECH_TIER_META = {
    standard_new: { label: "표준 스택", full: "1단계 · 신규·표준 스택 (Rust/PG/React)", cls: "tier-std" },
    active_maintenance_migration: { label: "파이썬 유지", full: "2단계 · 현행 파이썬 유지·점진 이관", cls: "tier-py" },
    prohibited_legacy: { label: "레거시 전환", full: "3단계 · 신규 금지·표준 전환 대상", cls: "tier-leg" },
  };
  function techTierChipHtml(code) {
    const meta = TECH_TIER_META[code] || TECH_TIER_META.standard_new;
    return `<span class="pj-tier-chip ${meta.cls}" title="${esc(meta.full)}">${esc(meta.label)}</span>`;
  }

  function pjListHtml(projects, owner, nameOf, techTiers) {
    if (!projects.length) {
      return `<p class="card-meta">아직 등록된 프로젝트가 없습니다. 왼쪽에서 첫 프로젝트를 등록해 주세요.</p>`;
    }
    const tiers = techTiers || pj.techTiers || {};
    return projects.map((p) => {
      const own = owner[p.id];
      const tierCode = tiers[p.id] || ((p.id === "adspower-packet" || p.id === "adspower-global") ? "active_maintenance_migration" : "standard_new");
      return `<section class="pj-item" data-pj="${esc(p.id)}">
        <button class="pj-head" type="button" data-pj-toggle="${esc(p.id)}" aria-haspopup="dialog">
          <span class="pj-name-wrap"><span class="pj-name">${esc(p.name)}</span>${techTierChipHtml(tierCode)}</span>
          <span class="pj-owner">${own ? `담당 ${esc(nameOf[own] || own)}` : `<em>담당 없음</em>`}</span>
          <span class="pj-path" title="${esc(p.repository_root)}">${esc(p.repository_root)}</span>
          <span class="pj-caret" aria-hidden="true">›</span>
        </button>
      </section>`;
    }).join("");
  }

  function wireProjectModal(dlg) {
    if (!dlg || dlg.dataset.wired === "1") return;
    dlg.dataset.wired = "1";
    dlg.addEventListener("click", (e) => {
      if (e.target.closest("[data-pj-close]")) {
        closeTopLayerDialog(dlg);
      }
    });
    dlg.addEventListener("cancel", (e) => {
      if (!supportsTopLayerExit()) {
        e.preventDefault();
        closeTopLayerDialog(dlg);
      }
    });
    dlg.addEventListener("close", () => {
      dlg.returnValue = "";
      dlg.removeAttribute("data-closing");
      pj.open = "";
      ui.pjOpen = "";
      uiSave();
    });
    if (!("closedBy" in HTMLDialogElement.prototype)) {
      const outside = (e) => {
        const r = dlg.getBoundingClientRect();
        return e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom;
      };
      let pressedOutside = false;
      dlg.addEventListener("pointerdown", (e) => {
        pressedOutside = outside(e);
      });
      dlg.addEventListener("pointerup", (e) => {
        if (pressedOutside && outside(e)) {
          pressedOutside = false;
          closeTopLayerDialog(dlg);
        }
      });
    }
  }

  function pjArchivedHtml(archived) {
    if (!archived || !archived.length) return "";
    return `<details class="pj-archived-box" id="pjArchivedBox">
      <summary>삭제된 프로젝트 복구 <small>${archived.length}개</small></summary>
      <div class="pj-archived-list">
        ${archived.map((p) => `<div class="pj-archived-row">
          <div class="pj-archived-info">
            <span class="pj-name">${esc(p.name)}</span>
            <span class="pj-path" title="${esc(p.repository_root)}">${esc(p.repository_root)}</span>
          </div>
          <button class="btn btn-sm" type="button" data-pj-restore="${esc(p.id)}">복구</button>
        </div>`).join("")}
      </div>
    </details>`;
  }

  function wireProjectDeleteModal(dlg) {
    if (!dlg || dlg.dataset.wired === "1") return;
    dlg.dataset.wired = "1";
    dlg.addEventListener("click", (e) => {
      if (e.target.closest("[data-pj-del-cancel]")) {
        closeTopLayerDialog(dlg);
      }
    });
    dlg.addEventListener("cancel", (e) => {
      if (!supportsTopLayerExit()) {
        e.preventDefault();
        closeTopLayerDialog(dlg);
      }
    });
    dlg.addEventListener("close", () => {
      dlg.returnValue = "";
      dlg.removeAttribute("data-closing");
    });
  }

  function openProjectDeleteConfirm(projectId) {
    const dlg = document.getElementById("pjDeleteConfirmModal");
    if (!dlg) return;
    const cached = pj.cache[projectId] && pj.cache[projectId].project;
    const listed = ((state.dashboard && state.dashboard.projects) || []).find((x) => x.id === projectId);
    const p = cached || listed;
    if (!p) return;
    dlg.removeAttribute("data-closing");
    dlg.innerHTML = `
      <header class="st-modal-head pj-confirm-head">
        <div class="st-modal-title">
          <span class="st-chip st-chip-need">삭제 확인</span>
          <h1 id="pjDelConfirmTitle">「${esc(p.name)}」 프로젝트를 삭제할까요?</h1>
        </div>
        <button type="button" class="st-modal-x" data-pj-del-cancel aria-label="닫기" title="닫기 (Esc)">×</button>
      </header>
      <div class="st-modal-body">
        <p style="margin:0 0 0.6rem;">프로젝트 목록·병단 마을·텔레그램에서 즉시 숨겨지고, 배정된 담당 직원도 자동으로 해제됩니다.</p>
        <p class="card-meta" style="margin:0;">※ 내 PC의 실제 코드 폴더(<code>${esc(p.repository_root)}</code>)와 과거 작업 이력은 삭제되지 않으며, 아래 <b>삭제된 프로젝트 복구</b>에서 언제든 되살릴 수 있습니다.</p>
      </div>
      <footer class="st-modal-foot">
        <button class="btn btn-quiet" type="button" data-pj-del-cancel autofocus>취소</button>
        <button class="btn btn-danger" type="button" data-pj-del-confirm="${esc(projectId)}">삭제하기</button>
      </footer>`;
    if (!dlg.open) dlg.showModal();
  }

  async function renderProjects() {
    const dash = state.dashboard || (await api("/api/v1/dashboard"));
    const projects = dash.projects || [];
    const [emps, assignments, archived, orgOverview] = await Promise.all([
      api("/api/v1/employees").catch(() => []),
      api("/api/v1/assignments").catch(() => []),
      api("/api/v1/projects/archived").catch(() => []),
      api("/api/v1/organization/roster").catch(() => null),
    ]);
    const nameOf = {};
    (emps || []).forEach((e) => (nameOf[e.id] = stShortName(e)));
    const owner = {};
    (assignments || []).forEach((a) => {
      if (a.status === "active" && !a.task_id && !owner[a.project_id]) owner[a.project_id] = a.employee_id;
    });
    pj.emps = emps || [];
    pj.owner = owner;
    pj.nameOf = nameOf;
    pj.techTiers = (orgOverview && orgOverview.project_tech_tiers) || {};

    const existingList = document.getElementById("pjListHost");
    const existingModal = document.getElementById("pjModal");
    if (existingList && existingModal) {
      const countEl = document.getElementById("pjCount");
      if (countEl) countEl.textContent = `${projects.length}개`;
      existingList.innerHTML = pjListHtml(projects, owner, nameOf, pj.techTiers);
      const archHost = document.getElementById("pjArchivedHost");
      if (archHost) archHost.innerHTML = pjArchivedHtml(archived);
      if (pj.open && projects.some((p) => p.id === pj.open)) await pjOpen(pj.open, true);
      else if (pj.open && existingModal.open) closeTopLayerDialog(existingModal);
      return;
    }

    els.viewHost.innerHTML = `
      <div class="pj-page">
        <article class="card pj-new">
          <div class="row-header">
            <h2>새 작전 등록</h2>
          </div>
          <form id="pjCreateForm" class="pj-form">
            <div class="form-field">
              <label for="pjName">프로젝트명</label>
              <input id="pjName" name="name" required placeholder="예: 쿠팡 상품 수집기">
            </div>
            <div class="form-field">
              <label for="pjGoal">프로젝트 목표</label>
              <textarea id="pjGoal" name="objective" rows="2" required placeholder="이 프로젝트로 이루려는 것을 한두 문장으로"></textarea>
            </div>
            <div class="form-field">
              <label for="pjPath">경로</label>
              <input id="pjPath" name="repository_root" required placeholder="예: C:\\Users\\앤기브마케팅\\workspace\\내프로젝트">
              <small class="card-meta">이 PC에 있는 프로젝트 폴더 위치입니다. 기준 브랜치(main·master)는 폴더에서 알아서 읽습니다.</small>
            </div>
            <div class="btn-row"><button class="btn btn-brass" type="submit">등록하기</button></div>
          </form>
        </article>

        <article class="card pj-listcard">
          <div class="row-header">
            <h2>작전 기록 관리하기 <small id="pjCount">${projects.length}개</small></h2>
          </div>
          <p class="card-meta" style="margin:0 0 0.6rem;">프로젝트를 누르면 담당 대원과 목표·지침서를 바꿀 수 있습니다.</p>
          <div class="pj-list" id="pjListHost">${pjListHtml(projects, owner, nameOf, pj.techTiers)}</div>
          <div id="pjArchivedHost">${pjArchivedHtml(archived)}</div>
        </article>
      </div>
      <dialog class="st-modal pj-modal" id="pjModal" closedby="any" aria-labelledby="pjModalTitle"></dialog>
      <dialog class="st-modal pj-confirm-modal" id="pjDeleteConfirmModal" aria-labelledby="pjDelConfirmTitle"></dialog>`;
    wireProjectModal(document.getElementById("pjModal"));
    wireProjectDeleteModal(document.getElementById("pjDeleteConfirmModal"));
    if (pj.open && projects.some((p) => p.id === pj.open)) await pjOpen(pj.open, true);
  }

  async function pjOpen(projectId, preserveScroll = false) {
    const dlg = document.getElementById("pjModal");
    if (!dlg) return;
    const prevBody = dlg.querySelector(".st-modal-body");
    const prevScroll = preserveScroll && prevBody ? prevBody.scrollTop : 0;
    pj.open = projectId;
    ui.pjOpen = projectId;
    uiSave();

    const listProj = ((state.dashboard && state.dashboard.projects) || []).find((x) => x.id === projectId);
    const curOwnerPreview = pj.owner[projectId] || "";
    dlg.removeAttribute("data-closing");
    if (!preserveScroll || !dlg.open) {
      dlg.innerHTML = `
        <header class="st-modal-head">
          <div class="st-modal-title">
            <span class="st-chip st-chip-${curOwnerPreview ? "info" : "wait"}">${curOwnerPreview ? `담당: ${esc(pj.nameOf[curOwnerPreview] || curOwnerPreview)}` : "담당 없음"}</span>
            <h1 id="pjModalTitle">${esc(listProj ? listProj.name : "프로젝트 상세")}</h1>
            <p>${esc(listProj ? listProj.repository_root : "불러오는 중...")}</p>
          </div>
          <button type="button" class="st-modal-x" data-pj-close aria-label="닫기" title="닫기 (Esc)">×</button>
        </header>
        <div class="st-modal-body"><p class="card-meta">불러오는 중...</p></div>
        <footer class="st-modal-foot">
          <button class="btn btn-quiet" type="button" data-pj-close>닫기</button>
        </footer>`;
      if (!dlg.open) dlg.showModal();
    }

    try {
      const enc = encodeURIComponent(projectId);
      const [summary, worker] = await Promise.all([
        api(`/api/v1/projects/${enc}/summary`),
        api(`/api/v1/projects/${enc}/worker`),
      ]);
      if (pj.open !== projectId) return;
      const p = summary.project;
      const g = summary.active_goal || {};
      const guide = (worker.guide && worker.guide.guide_text) || "";
      const parts = pjSplitGuide(guide);
      // 화면에 없던 기존 금지 항목이 저장 때 사라지지 않게, 지침서에 칸이 없으면 목표의 금지 항목을 미리 보여 준다.
      if (!parts.avoid && (g.prohibited_scope || []).length) parts.avoid = g.prohibited_scope.join("\n");
      const max = worker.guide_max_chars || 4000;
      const allowed = (worker.settings && worker.settings.allowed_paths) || [];
      const curOwner = pj.owner[projectId] || "";
      const assignedCount = {};
      Object.values(pj.owner || {}).forEach((eid) => {
        if (eid) assignedCount[eid] = (assignedCount[eid] || 0) + 1;
      });
      const ownerEmp = pj.emps.find((e) => e.id === curOwner) || null;
      const selectableEmps = (pj.emps || []).filter(isSelectableActiveEmployee);
      const hasCurOwnerInSelectable = Boolean(curOwner && selectableEmps.some((e) => e.id === curOwner));
      const legacyCurOwnerOpt = curOwner && !hasCurOwnerInSelectable
        ? `<option value="${esc(curOwner)}" selected>${esc(ownerEmp ? ownerEmp.display_name : (pj.nameOf[curOwner] || curOwner))} (현재 비활성·유령 · 변경 권장)</option>`
        : "";
      const curTechTier =
        (pj.techTiers && pj.techTiers[projectId]) ||
        ((projectId === "adspower-packet" || projectId === "adspower-global") ? "active_maintenance_migration" : "standard_new");
      pj.cache[projectId] = { project: p, goal: g, guide, parts, ownerId: curOwner, techTier: curTechTier };

      dlg.innerHTML = `
        <header class="st-modal-head">
          <div class="st-modal-title">
            <span class="st-chip st-chip-${curOwner ? "info" : "wait"}">${curOwner ? `담당: ${esc(ownerEmp ? ownerEmp.display_name : (pj.nameOf[curOwner] || curOwner))}` : "담당 없음"}</span>
            ${techTierChipHtml(curTechTier)}
            <h1 id="pjModalTitle">${esc(p.name)}</h1>
            <p>${esc(p.repository_root)} · 기준 브랜치: ${esc(p.base_branch)}</p>
          </div>
          <button type="button" class="st-modal-x" data-pj-close aria-label="닫기" title="닫기 (Esc)">×</button>
        </header>
        <div class="st-modal-body">
          <form id="pjEditForm" class="pj-form pj-edit" data-pj-form="${esc(projectId)}">
            <div class="pj-owner-box">
              <div class="pj-owner-row">
                <label for="pjOwnerSelect">담당 직원</label>
                <select id="pjOwnerSelect" name="employee_id" autofocus>
                  <option value="" ${!curOwner ? "selected" : ""}>담당 없음 (미배정)</option>
                  ${legacyCurOwnerOpt}
                  ${selectableEmps.map((e) => {
                    const cnt = assignedCount[e.id] || 0;
                    const suffix = cnt ? ` · ${cnt}개 담당 중` : "";
                    return `<option value="${esc(e.id)}" ${curOwner === e.id ? "selected" : ""}>${esc(e.display_name)} — ${esc(stAiName(e.default_provider, e.default_model_id))}${suffix}</option>`;
                  }).join("")}
                </select>
              </div>
              <div class="pj-owner-row" style="margin-top:0.45rem;">
                <label for="pjTechTierSelect">기술 상태</label>
                <select id="pjTechTierSelect" name="tech_tier">
                  <option value="standard_new" ${curTechTier === "standard_new" ? "selected" : ""}>1단계 · 신규·표준 스택 (Rust / PostgreSQL / React)</option>
                  <option value="active_maintenance_migration" ${curTechTier === "active_maintenance_migration" ? "selected" : ""}>2단계 · 현행 파이썬 유지·점진 이관</option>
                  <option value="prohibited_legacy" ${curTechTier === "prohibited_legacy" ? "selected" : ""}>3단계 · 신규 금지·표준 전환 대상</option>
                </select>
              </div>
              <small class="card-meta">담당 직원과 3단계 기술 상태 꼬리표를 바꾸고 저장하세요. '담당 없음'을 고르면 배정이 해제됩니다.</small>
            </div>
            <div class="pj-grid">
              <div class="form-field">
                <label for="pjEditName">프로젝트명</label>
                <input id="pjEditName" name="name" value="${esc(p.name)}" required>
              </div>
              <div class="form-field">
                <label for="pjEditPath">경로</label>
                <input id="pjEditPath" name="repository_root" value="${esc(p.repository_root)}" required>
                <small class="card-meta">기준 브랜치: ${esc(p.base_branch)}${allowed.length ? ` · 직원이 고칠 수 있는 곳: ${esc(allowed.join(", "))}` : ""}</small>
              </div>
            </div>
            <div class="form-field">
              <label for="pjEditGoal">프로젝트 목표</label>
              <textarea id="pjEditGoal" name="objective" rows="2" required>${esc(g.objective || "")}</textarea>
            </div>
            ${PJ_SECTIONS.map((s) => `<div class="form-field">
              <label for="pjSec-${s.key}">${s.title} <small>한 줄에 하나씩</small></label>
              <textarea id="pjSec-${s.key}" name="${s.key}" rows="${s.key === "keep" ? 4 : 3}" placeholder="${esc(s.hint)}">${esc(parts[s.key])}</textarea>
            </div>`).join("")}
            <p class="card-meta pj-note">지켜야 할 것·기억해야 할 것·하지 말아야 할 것은 이 프로젝트 일을 맡는 직원과 엘빈의 도면 작성·대화에 매번 자동 전달됩니다. 세 칸 합쳐 ${max.toLocaleString()}자까지 · 지금 <b data-pj-count>${pjJoinGuide(parts).length.toLocaleString()}</b>자</p>
          </form>
        </div>
        <footer class="st-modal-foot pj-modal-foot">
          <button class="btn btn-danger pj-del-btn" type="button" data-pj-delete="${esc(projectId)}">프로젝트 삭제</button>
          <div class="pj-modal-foot-right">
            <button class="btn btn-brass" type="submit" form="pjEditForm">저장</button>
            <button class="btn btn-quiet" type="button" data-pj-close>닫기</button>
          </div>
        </footer>`;
      const nextBody = dlg.querySelector(".st-modal-body");
      if (nextBody) nextBody.scrollTop = prevScroll;
    } catch (err) {
      if (pj.open !== projectId) return;
      const bodyEl = dlg.querySelector(".st-modal-body");
      if (bodyEl) bodyEl.innerHTML = `<p class="card-meta">불러오지 못했습니다: ${esc(err.message)}</p>`;
    }
  }

  async function pjSave(form) {
    const projectId = form.dataset.pjForm;
    const before = pj.cache[projectId];
    if (!before) return;
    const fd = new FormData(form);
    const val = (k) => String(fd.get(k) || "").trim();
    const enc = encodeURIComponent(projectId);
    const done = [];

    const nextOwner = val("employee_id");
    if (nextOwner !== (before.ownerId || "")) {
      if (!nextOwner) {
        await api(`/api/v1/projects/${enc}/assignments/clear`, {
          method: "POST",
          body: "{}",
        });
        done.push("담당 직원 해제");
      } else {
        await api(`/api/v1/projects/${enc}/assignments`, {
          method: "POST",
          body: JSON.stringify({ employee_id: nextOwner, task_id: null, reviewer: "elvin", scope: ["**"] }),
        });
        done.push("담당 직원");
      }
    }

    const nextTechTier = val("tech_tier");
    if (nextTechTier && nextTechTier !== (before.techTier || "")) {
      const resTier = await api(`/api/v1/projects/${enc}/tech-tier`, {
        method: "PUT",
        body: JSON.stringify({ tier_code: nextTechTier }),
      });
      if (resTier && resTier.project_tech_tiers) pj.techTiers = resTier.project_tech_tiers;
      done.push("기술 상태");
    }

    if (val("name") !== before.project.name || val("repository_root") !== before.project.repository_root) {
      await api(`/api/v1/projects/${enc}/update`, {
        method: "POST",
        body: JSON.stringify({ name: val("name"), repository_root: val("repository_root"), actor: "ceo" }),
      });
      done.push("이름·경로");
    }

    const parts = { keep: val("keep"), remember: val("remember"), avoid: val("avoid") };
    const guide = pjJoinGuide(parts);
    if (guide !== pjJoinGuide(before.parts) || (!guide && before.guide)) {
      await api(`/api/v1/projects/${enc}/worker-guide`, {
        method: "POST",
        body: JSON.stringify({ guide_text: guide, actor: "ceo" }),
      });
      done.push("지침서");
    }

    // 목표·제약·금지는 새 목표 버전으로 남긴다(이전 버전은 그대로 보존).
    const g = before.goal || {};
    // 회의 자료는 짧아야 하니 제목 줄(#)은 빼고 30줄까지만 넘긴다. 전문은 지침서로 직원에게 간다.
    const constraints = pjLines(parts.keep).filter((s) => !s.startsWith("#")).concat(pjLines(parts.remember).map((s) => `기억: ${s}`)).slice(0, 30);
    const prohibited = pjLines(parts.avoid);
    const same = (a, b) => JSON.stringify(a || []) === JSON.stringify(b || []);
    const goalChanged = val("objective") !== (g.objective || "");
    const rulesChanged = (guide !== pjJoinGuide(before.parts)) && (!same(constraints, g.constraints) || !same(prohibited, g.prohibited_scope));
    if (goalChanged || rulesChanged) {
      await api(`/api/v1/projects/${enc}/goals/revise`, {
        method: "POST",
        body: JSON.stringify({
          change_type: "superseding",
          objective: val("objective"),
          constraints: rulesChanged && constraints.length ? constraints : null,
          prohibited_scope: rulesChanged && prohibited.length ? prohibited : null,
        }),
      });
      done.push(goalChanged ? "목표" : "회의용 규칙");
    }

    showToast(done.length ? `저장했습니다: ${done.join(", ")}` : "바뀐 내용이 없습니다.");
    if (done.length) notifyHqSync("project-save");
    state.dashboard = await api("/api/v1/dashboard");
    await renderProjects();
  }

  const rosterState = {
    emps: [],
    assignments: [],
    ownerOf: {},
    nameOf: {},
    orgOverview: null,
    subTab: "active", // "active" | "seats23" | "tech3" | "model-feedback"
    divTab: "div1", // "div1" | "div2" | "div3"
    tierTab: "standard_new", // "standard_new" | "active_maintenance_migration" | "prohibited_legacy"
    mfDays: "", // "" | "7" | "30"
    mfScorecard: null,
    mfProposals: [],
  };
  const ROSTER_AVAIL_KO = { available: "일할 수 있음", busy: "작업 중", paused: "쉬는 중" };
  let supportsDisplayTransitionCache;

  function canTransitionDisplay() {
    if (supportsDisplayTransitionCache !== undefined) return supportsDisplayTransitionCache;
    if (!window.CSS?.supports?.("transition-behavior", "allow-discrete") || !document.body) {
      return false;
    }
    const probe = document.createElement("div");
    probe.style.cssText = "transition: display 1s allow-discrete !important; display: block;";
    document.body.appendChild(probe);
    getComputedStyle(probe).display;
    probe.style.display = "none";
    supportsDisplayTransitionCache = getComputedStyle(probe).display === "block";
    probe.remove();
    return supportsDisplayTransitionCache;
  }

  function supportsTopLayerExit() {
    return Boolean(window.CSS?.supports?.("overlay", "auto") && canTransitionDisplay());
  }

  async function closeTopLayerDialog(dlg) {
    if (!dlg || !dlg.open) return;
    if (!supportsTopLayerExit()) {
      if (dlg.hasAttribute("data-closing")) return;
      dlg.setAttribute("data-closing", "");
      const animations = dlg.getAnimations ? dlg.getAnimations({ subtree: true }) : [];
      if (animations.length > 0) {
        await Promise.race([
          Promise.allSettled(animations.map((a) => a.finished)),
          new Promise((r) => setTimeout(r, 2000)),
        ]);
      }
      if (!dlg.hasAttribute("data-closing")) return;
      dlg.removeAttribute("data-closing");
    }
    if (dlg.open) dlg.close();
  }

  function rosterAvailChip(availability) {
    return availability === "available" ? "done" : availability === "busy" ? "need" : "wait";
  }

  const ST_ROLE_BY_ID = {
    elvin: "총괄 지휘",
    levi: "코드 검수·정예",
    hange: "시스템 설계·검수",
    sasha: "Rust 코어",
    armin: "Rust 패킷",
    jean: "Rust 이관",
    connie: "파이썬 유지",
    mikasa: "프론트엔드",
    bertholdt: "DB·PG",
    reiner: "브라우저·어사이드",
    eld: "QA·테스트",
    onyankopon: "배포·운영",
    marlo: "보안·감사",
    annie: "데이터 수집",
    moblit: "브랜드·디자인",
    petra: "UX 카피",
    ymir: "영상·쇼츠",
    hitch: "SNS·바이럴",
    eren: "광고·SEO",
    falco: "CRM·리텐션",
    zeke: "서비스 기획",
    pieck: "시장 리서치",
    pixis: "운영·루틴",
    miche: "정산·세무",
    historia: "고객·VOC",
    oluo: "지식·문서",
    kenny: "예비 대원",
    porco: "계정·스푸핑",
    yelena: "예비 대원",
    floch: "예비 대원",
    nile: "예비 대원",
  };

  function rosterDisplayName(e) {
    const id = String((e && e.id) || "").toLowerCase();
    const raw = String((e && e.display_name) || id);
    if (id === "elvin" && raw.includes("원탁 총괄")) return "엘빈 단장 (총괄 지휘)";
    if (id === "levi" && raw.includes("원탁 검수")) return "리바이 병장 (코드 검수·정예)";
    if (id === "hange" && raw.includes("원탁 중재")) return "한지 분대장 (시스템 설계·검수)";
    return raw;
  }

  function rosterCardsHtml(emps, projects, ownerOf) {
    return emps.map((e) => {
      const isCommander = e.id === "elvin";
      const mine = projects.filter((p) => ownerOf[p.id] === e.id);
      const roleShort = ST_ROLE_BY_ID[String(e.id || "").toLowerCase()] || "";
      return `<button type="button" class="emp-card ${isCommander ? "emp-lead" : ""}" data-roster-emp="${esc(e.id)}" aria-haspopup="dialog">
        ${stAvatar(e.id, 84, 63, "emp-avatar-hd")}
        <div class="emp-summary-info">
          <div class="emp-summary-title">
            ${isCommander ? `<span class="badge badge-warn">★ 총괄 오케스트레이터</span>` : ""}
            <span>${esc(rosterDisplayName(e))}</span>
            ${roleShort && !isCommander ? `<span class="org-seat-badge is-active">${esc(roleShort)}</span>` : ""}
          </div>
          <div class="emp-summary-line">쓰는 AI: ${esc(stAiName(e.default_provider, e.default_model_id))}</div>
          <div class="emp-summary-line">담당: ${esc(mine.map((p) => p.name).join(", ") || "역할 기반 대기")}</div>
          <div class="emp-summary-line">지금 하는 일 <b>${e.active_run_count}건</b> · 지금까지 ${e.total_run_count}건</div>
        </div>
        <div class="emp-summary-right">
          <span class="st-chip st-chip-${rosterAvailChip(e.availability)}">${esc(ROSTER_AVAIL_KO[e.availability] || e.availability)}</span>
          <span class="emp-chevron" aria-hidden="true">›</span>
        </div>
      </button>`;
    }).join("");
  }

  function rosterModalInnerHtml(e, projects, ownerOf) {
    const isCommander = e.id === "elvin";
    const roleShort = ST_ROLE_BY_ID[String(e.id || "").toLowerCase()] || "";
    const mine = projects.filter((p) => ownerOf[p.id] === e.id);
    const availText = ROSTER_AVAIL_KO[e.availability] || e.availability;
    return `
      <header class="st-modal-head roster-modal-head">
        ${stAvatar(e.id, 72, 54, "roster-modal-av")}
        <div class="st-modal-title">
          <div class="roster-modal-badges">
            <span class="st-chip st-chip-${rosterAvailChip(e.availability)}">${esc(availText)}</span>
            ${isCommander ? `<span class="badge badge-warn">★ 총괄 오케스트레이터</span>` : (roleShort ? `<span class="org-seat-badge is-active">${esc(roleShort)}</span>` : "")}
          </div>
          <h1 id="rosterEmpModalTitle">${esc(rosterDisplayName(e))}</h1>
          <p>쓰는 AI: ${esc(stAiName(e.default_provider, e.default_model_id))} · 지금 하는 일 ${e.active_run_count}건 · 지금까지 ${e.total_run_count}건</p>
        </div>
        <button type="button" class="st-modal-x" data-roster-close aria-label="닫기" title="닫기 (Esc)">×</button>
      </header>
      <div class="st-modal-body">
        <section class="emp-sec">
          <h2>${mine.length ? "담당 프로젝트" : "전담 역할"}</h2>
          <p class="emp-proj-now">${mine.length ? mine.map((p) => `<span class="st-chip st-chip-info">${esc(p.name)}</span>`).join(" ") : (isCommander ? "모든 프로젝트의 작업을 역할별 대원에게 자동 분배합니다." : `<span class="st-chip st-chip-info">${esc(roleShort || "전문 대원")}</span> 모든 프로젝트에서 이 역할 업무를 자동으로 맡습니다.`)}</p>
          ${mine.length ? `<p class="card-meta" style="margin:0;">담당 프로젝트 배정·변경은 <b>프로젝트</b> 탭에서 할 수 있습니다.</p>` : ""}
        </section>
        <section class="emp-sec">
          <h2>쓰는 AI · 상태</h2>
          <p class="card-meta" style="margin:0 0 0.55rem;">잘하는 일: ${esc((e.capabilities || []).join(", ") || "-")}</p>
          <form class="emp-update-form" data-emp-id="${esc(e.id)}">
            <div class="roster-form-grid">
              <div class="form-field">
                <label for="rosterEmpProvider">AI 회사</label>
                <select id="rosterEmpProvider" name="default_provider" class="js-provider-select" autofocus>${providerOptionsHtml(e.default_provider)}</select>
              </div>
              <div class="form-field">
                <label for="rosterEmpModel">AI 모델</label>
                <select id="rosterEmpModel" name="default_model_id" class="js-model-select">${modelOptionsHtml(e.default_provider, e.default_model_id)}</select>
                <input name="custom_model_id" class="custom-model-input" placeholder="직접 모델 ID 입력" style="display:none;">
              </div>
              <div class="form-field">
                <label for="rosterEmpReason">생각 깊이</label>
                <select id="rosterEmpReason" name="default_reasoning_effort">
                  <option value="max" ${e.default_reasoning_effort === "max" ? "selected" : ""}>최대 깊게</option>
                  <option value="xhigh" ${e.default_reasoning_effort === "xhigh" ? "selected" : ""}>아주 깊게</option>
                  <option value="high" ${e.default_reasoning_effort === "high" ? "selected" : ""}>깊게</option>
                  <option value="medium" ${e.default_reasoning_effort === "medium" ? "selected" : ""}>보통</option>
                  <option value="low" ${e.default_reasoning_effort === "low" ? "selected" : ""}>가볍게</option>
                  <option value="standard" ${e.default_reasoning_effort === "standard" ? "selected" : ""}>기본</option>
                </select>
              </div>
              <div class="form-field">
                <label for="rosterEmpAvail">상태</label>
                <select id="rosterEmpAvail" name="availability">
                  <option value="available" ${e.availability === "available" ? "selected" : ""}>일할 수 있음</option>
                  <option value="busy" ${e.availability === "busy" ? "selected" : ""}>작업 중</option>
                  <option value="paused" ${e.availability === "paused" ? "selected" : ""}>쉬는 중</option>
                </select>
              </div>
            </div>
            <div class="roster-form-actions">
              <button class="btn btn-brass" type="submit">변경 저장</button>
            </div>
          </form>
        </section>
      </div>
      <footer class="st-modal-foot">
        ${e.id !== "elvin" ? `<button type="button" class="btn btn-danger" data-emp-archive="${esc(e.id)}" style="margin-right:auto;">직원 숨기기(삭제)</button>` : ""}
        <button type="button" class="btn btn-quiet" data-roster-close>닫기</button>
      </footer>`;
  }

  function wireRosterModal(dlg) {
    if (!dlg || dlg.dataset.wired === "1") return;
    dlg.dataset.wired = "1";
    dlg.addEventListener("click", (e) => {
      if (e.target.closest("[data-roster-close]")) {
        closeTopLayerDialog(dlg);
      }
    });
    dlg.addEventListener("cancel", (e) => {
      if (!supportsTopLayerExit()) {
        e.preventDefault();
        closeTopLayerDialog(dlg);
      }
    });
    dlg.addEventListener("close", () => {
      dlg.returnValue = "";
      dlg.removeAttribute("data-closing");
      state.rosterOpen = "";
    });
    if (!("closedBy" in HTMLDialogElement.prototype)) {
      const outside = (e) => {
        const r = dlg.getBoundingClientRect();
        return e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom;
      };
      let pressedOutside = false;
      dlg.addEventListener("pointerdown", (e) => {
        pressedOutside = outside(e);
      });
      dlg.addEventListener("pointerup", (e) => {
        if (pressedOutside && outside(e)) {
          pressedOutside = false;
          closeTopLayerDialog(dlg);
        }
      });
    }
  }

  function openRosterEmpModal(empId, preserveScroll = false) {
    const dlg = document.getElementById("rosterEmpModal");
    if (!dlg) return;
    const emp = rosterState.emps.find((x) => x.id === empId);
    if (!emp) {
      if (dlg.open) closeTopLayerDialog(dlg);
      state.rosterOpen = "";
      return;
    }
    const projects = (state.dashboard && state.dashboard.projects) || [];
    const prevBody = dlg.querySelector(".st-modal-body");
    const prevScroll = preserveScroll && prevBody ? prevBody.scrollTop : 0;
    state.rosterOpen = emp.id;
    dlg.removeAttribute("data-closing");
    dlg.innerHTML = rosterModalInnerHtml(emp, projects, rosterState.ownerOf);
    if (!dlg.open) {
      dlg.showModal();
    }
    const nextBody = dlg.querySelector(".st-modal-body");
    if (nextBody) nextBody.scrollTop = prevScroll;
  }

  function rosterArchivedHtml(archived) {
    if (!archived || !archived.length) return "";
    return `<details class="pj-archived-box" id="rosterArchivedBox" style="margin-top:1rem;">
      <summary>숨긴 직원 복구 <small>${archived.length}명</small></summary>
      <div class="pj-archived-list">
        ${archived.map((e) => `<div class="pj-archived-row">
          <div class="pj-archived-info">
            <span class="pj-name">${esc(e.display_name)}</span>
            <span class="pj-path">${esc(stAiName(e.default_provider, e.default_model_id))}</span>
          </div>
          <button class="btn btn-sm" type="button" data-emp-restore="${esc(e.id)}">복구</button>
        </div>`).join("")}
      </div>
    </details>`;
  }

  function rosterSeats23Html(overview, emps) {
    if (!overview || !Array.isArray(overview.seats)) {
      return `<p class="card-meta">23자리 표준 편제 정보를 불러오지 못했습니다.</p>`;
    }
    const existingIds = new Set((emps || []).map((e) => e.id));
    const seededCount = overview.seats.filter((s) => existingIds.has(s.employee_id)).length;
    const divTabs = [
      { id: "div1", label: `1본부 개발 (${overview.division1_seats})` },
      { id: "div2", label: `2본부 디자인·마케팅 (${overview.division2_seats})` },
      { id: "div3", label: `3본부 기획·운영 (${overview.division3_seats})` },
    ];
    const activeDiv = rosterState.divTab || "div1";
    const visibleSeats = overview.seats.filter((s) => s.division_id === activeDiv);
    const byId = {};
    overview.seats.forEach((s) => { byId[s.employee_id] = s.character_name_ko || s.role_title_ko; });

    return `
      <div class="org-subbar">
        <div class="org-seg-tabs" role="tablist" aria-label="본부 선택">
          ${divTabs.map((d) => `<button type="button" role="tab" class="org-seg-btn${activeDiv === d.id ? " is-on" : ""}" data-roster-div="${d.id}" aria-selected="${activeDiv === d.id}">${esc(d.label)}</button>`).join("")}
        </div>
        <div class="org-subbar-meta">
          <span class="org-meta-pill">DB 반영 ${seededCount}/${overview.total_seats}자리</span>
          ${overview.python_maintenance_restored ? `<span class="org-meta-pill is-ok">파이썬 유지 1자리 복원</span>` : ""}
          ${overview.design_specialist_active ? `<span class="org-meta-pill is-ok">디자인 전담 활성</span>` : ""}
          <button type="button" class="btn btn-sm btn-brass" id="seedFinalRosterBtn">${seededCount >= overview.total_seats ? "23자리 동기화 확인" : "23자리 명부 DB 반영"}</button>
        </div>
      </div>
      <div class="org-seat-list">
        ${visibleSeats.map((s) => {
          const inDb = existingIds.has(s.employee_id);
          const isStandby = s.activation_status !== "active";
          const pairLabel = s.paired_with ? (byId[s.paired_with] || s.paired_with) : "";
          const charName = s.character_name_ko || s.employee_id;
          return `<div class="org-seat-row${isStandby ? " is-standby" : ""}">
            ${stAvatar(s.employee_id, 44, 33, "st-row-av")}
            <div class="org-seat-main">
              <div class="org-seat-top">
                <strong class="org-seat-title">${esc(charName)}</strong>
                <span class="org-seat-badge is-active">${esc(s.role_short_ko || s.role_title_ko)}</span>
                <span class="org-seat-badge ${isStandby ? "is-standby" : "is-db"}">${isStandby ? "대기" : (inDb ? "활성 · DB 등록" : "미등록")}</span>
                ${pairLabel ? `<span class="org-seat-pair">2인 1조 · ${esc(pairLabel)}</span>` : ""}
              </div>
              <p class="org-seat-desc"><b>${esc(s.role_title_ko)}</b> — ${esc(s.summary_ko)}</p>
            </div>
            <div class="org-seat-meta">
              <span class="org-seat-ai">${esc(stAiName(s.default_provider, s.default_model_id))}</span>
              <span class="org-seat-id">${esc(s.employee_id)}</span>
            </div>
          </div>`;
        }).join("")}
      </div>`;
  }

  function rosterTechTiersHtml(overview, projects) {
    if (!overview || !Array.isArray(overview.tech_stack_tiers)) {
      return `<p class="card-meta">3단계 기술 상태 지침을 불러오지 못했습니다.</p>`;
    }
    const activeTierCode = rosterState.tierTab || "standard_new";
    const tiers = overview.tech_stack_tiers;
    const selected = tiers.find((t) => t.code === activeTierCode) || tiers[0];
    const projTiers = overview.project_tech_tiers || {};
    const matchedProjects = (projects || []).filter((p) => {
      const code = projTiers[p.id] || ((p.id === "adspower-packet" || p.id === "adspower-global") ? "active_maintenance_migration" : "standard_new");
      return code === selected.code;
    });

    return `
      <div class="org-subbar">
        <div class="org-seg-tabs" role="tablist" aria-label="기술 상태 단계">
          ${tiers.map((t) => `<button type="button" role="tab" class="org-seg-btn${selected.code === t.code ? " is-on" : ""}" data-roster-tier="${esc(t.code)}" aria-selected="${selected.code === t.code}">${esc(t.label_ko)}</button>`).join("")}
        </div>
      </div>
      <div class="org-tier-panel">
        <p class="org-tier-policy">${esc(selected.policy_ko)}</p>
        <div class="org-tier-cols">
          <div class="org-tier-col">
            <h4>기준 기술 스택</h4>
            <ul>${(selected.stacks || []).map((x) => `<li>${esc(x)}</li>`).join("")}</ul>
          </div>
          <div class="org-tier-col">
            <h4>적용 예시</h4>
            <ul>${(selected.examples || []).map((x) => `<li>${esc(x)}</li>`).join("")}</ul>
          </div>
          <div class="org-tier-col">
            <h4>현재 분류된 프로젝트 (${matchedProjects.length}개)</h4>
            ${matchedProjects.length
              ? `<ul>${matchedProjects.map((p) => `<li><b>${esc(p.name)}</b> <small>(${esc(p.id)})</small></li>`).join("")}</ul>`
              : `<p class="card-meta">해당 단계로 분류된 프로젝트가 없습니다. '프로젝트' 탭에서 개별 변경할 수 있습니다.</p>`}
          </div>
        </div>
      </div>`;
  }

  function isOrgSeatId(id) {
    const norm = String(id || "").trim().toLowerCase();
    return !norm || norm === "unassigned-dev" || /^div\d+(?:[-_]|$)/.test(norm);
  }

  function isSelectableActiveEmployee(e) {
    if (!e || isOrgSeatId(e.id) || e.archived_at) return false;
    const avail = String(e.availability || "available").trim().toLowerCase();
    return !["unavailable", "paused", "inactive", "standby", "archived"].includes(avail);
  }

  const MF_TRIGGER_KO = {
    repeated_policy_refusal: "정책 거절 반복",
    high_weakening_or_revert: "약화·되돌림 과다",
    high_review_fail_rate: "검수 불합격 과다",
    low_score_and_verification: "점수·통과율 저하",
    repeated_quota_fallback: "한도 초과 우회 반복",
  };
  const MF_PROVIDER_KO = {
    "openai-codex": "코덱스",
    "claude-cli": "클로드",
    "gemini-cli": "제미나이",
    inferhub: "딥시크·키미",
    "omp-cli": "통합 실행기",
  };
  const MF_EFFORT_KO = {
    max: "최대 깊게",
    xhigh: "아주 깊게",
    high: "깊게",
    medium: "보통",
    standard: "기본",
    low: "가볍게",
    minimal: "최소",
    auto: "자동",
  };
  function mfModelLabel(prov, model, effort) {
    const p = MF_PROVIDER_KO[prov] || prov || "기타 AI";
    const e = effort ? ` · ${MF_EFFORT_KO[effort] || effort}` : "";
    return `${p} (${model || "-"}${e})`;
  }
  function mfGradeClass(grade) {
    if (grade === "우수") return "is-great";
    if (grade === "양호") return "is-good";
    if (grade === "주의") return "is-warn";
    if (grade === "교체 검토") return "is-alert";
    return "is-low";
  }

  function rosterModelFeedbackHtml() {
    const proposals = Array.isArray(rosterState.mfProposals) ? rosterState.mfProposals : [];
    const pending = proposals.filter((p) => p.status === "pending");
    const applied = proposals.filter((p) => p.status === "applied");
    const historyOther = proposals.filter((p) => p.status === "rejected" || p.status === "rolled_back");
    const sc = rosterState.mfScorecard || { total_runs: 0, rows: [], summary_ko: "" };
    const rows = Array.isArray(sc.rows) ? sc.rows : [];
    const curDays = rosterState.mfDays || "";

    const pendingHtml = pending.length
      ? `<div class="mf-proposal-list">${pending.map((p) => {
          const snap = p.metrics_snapshot || {};
          const passRate = typeof snap.verified_rate_pct === "number" ? `${snap.verified_rate_pct}%` : "-";
          const triggerKo = MF_TRIGGER_KO[p.trigger_reason_code] || "성능 저하 감지";
          return `<div class="mf-proposal-row">
            <div class="mf-proposal-head">
              <strong>${esc(p.employee_display_name || p.employee_id)}</strong>
              <span class="mf-badge is-alert">${esc(triggerKo)}</span>
            </div>
            <div class="mf-model-swap">
              <span class="mf-model-pill">${esc(mfModelLabel(p.current_provider, p.current_model_id, p.current_reasoning_effort))}</span>
              <span class="mf-swap-sep" aria-hidden="true">→</span>
              <span class="mf-model-pill is-target">${esc(mfModelLabel(p.proposed_provider, p.proposed_model_id, p.proposed_reasoning_effort))}</span>
            </div>
            <p class="mf-proposal-meta">최근 실행 ${esc(p.sample_count)}건 · 평균 ${esc(p.avg_score)}점 · 검증 통과율 ${esc(passRate)}</p>
            <p class="mf-proposal-reason">${esc(p.rationale_ko || "")}</p>
            <div class="mf-proposal-actions">
              <button type="button" class="btn btn-sm btn-brass" data-mf-approve-apply="${esc(p.id)}">승인 후 바로 교체</button>
              <button type="button" class="btn btn-sm btn-quiet" data-mf-reject="${esc(p.id)}">거절</button>
            </div>
          </div>`;
        }).join("")}</div>`
      : `<p class="mf-empty">현재 대표님 결재를 기다리는 모델 교체 제안이 없습니다. 위 버튼으로 최신 성적을 분석해 교체안을 찾을 수 있습니다.</p>`;

    const appliedHtml = applied.length
      ? `<div class="mf-applied-wrap">
          <h4>최근 반영된 교체 이력 (${applied.length}건)</h4>
          <div class="mf-applied-list">${applied.map((p) => {
            const dec = p.latest_decision || {};
            const prevLabel = dec.previous_model_id
              ? mfModelLabel(dec.previous_provider, dec.previous_model_id, dec.previous_reasoning_effort)
              : mfModelLabel(p.current_provider, p.current_model_id, p.current_reasoning_effort);
            const nextLabel = mfModelLabel(p.proposed_provider, p.proposed_model_id, p.proposed_reasoning_effort);
            return `<div class="mf-applied-row">
              <div class="mf-applied-info">
                <strong>${esc(p.employee_display_name || p.employee_id)}</strong>
                <span>${esc(prevLabel)} → ${esc(nextLabel)}</span>
              </div>
              <button type="button" class="btn btn-sm btn-quiet" data-mf-rollback="${esc(p.id)}">이전 모델로 되돌리기</button>
            </div>`;
          }).join("")}</div>
        </div>`
      : "";

    const historyHtml = historyOther.length
      ? `<details class="mf-history-details">
          <summary>지난 거절 · 되돌림 기록 보기 (${historyOther.length}건)</summary>
          <div class="mf-history-list">${historyOther.slice(0, 12).map((p) => {
            const stKo = p.status === "rolled_back" ? "되돌림 완료" : "거절됨";
            return `<div class="mf-history-item">
              <span><strong>${esc(p.employee_display_name || p.employee_id)}</strong> · ${esc(mfModelLabel(p.current_provider, p.current_model_id, ""))} → ${esc(mfModelLabel(p.proposed_provider, p.proposed_model_id, ""))}</span>
              <span class="mf-badge is-low">${esc(stKo)}</span>
            </div>`;
          }).join("")}</div>
        </details>`
      : "";

    const rowsHtml = rows.length
      ? `<div class="mf-table-wrap">
          <table class="mf-table">
            <thead>
              <tr>
                <th>대원</th>
                <th>실행 모델</th>
                <th>실행</th>
                <th>평균 점수</th>
                <th>검증 통과율</th>
                <th>상태</th>
              </tr>
            </thead>
            <tbody>
              ${rows.map((r) => `<tr>
                <td><strong>${esc(r.employee_display_name || r.employee_id)}</strong></td>
                <td>
                  <span class="mf-table-model">${esc(mfModelLabel(r.resolved_provider, r.resolved_model_id, r.resolved_reasoning_effort))}</span>
                  ${r.is_current_default ? `<span class="mf-cur-tag">현재 기본</span>` : ""}
                </td>
                <td>${esc(r.run_count)}건</td>
                <td><strong>${esc(r.avg_score)}점</strong></td>
                <td>${esc(r.verified_rate_pct)}%</td>
                <td><span class="mf-badge ${mfGradeClass(r.grade_ko)}">${esc(r.grade_ko)}</span></td>
              </tr>`).join("")}
            </tbody>
          </table>
        </div>`
      : `<p class="mf-empty">선택한 기간에 채점된 실행 기록이 아직 없습니다.</p>`;

    return `
      <div class="mf-wrap">
        <section class="mf-section">
          <div class="mf-section-head">
            <div>
              <h3>교체 제안 상신함</h3>
              <p class="card-meta">실행 성적 근거로 올라온 모델 교체안입니다. 대표님이 승인하기 전에는 어떤 대원의 모델도 바뀌지 않습니다.</p>
            </div>
            <button type="button" class="btn btn-sm btn-quiet" data-mf-analyze="1">지금 성적 분석해 교체안 찾기</button>
          </div>
          ${pendingHtml}
          ${appliedHtml}
          ${historyHtml}
        </section>
        <section class="mf-section">
          <div class="mf-section-head">
            <div>
              <h3>대원·모델별 실행 성적표</h3>
              <p class="card-meta">${esc(sc.summary_ko || "검증 통과·독립 검수·약화·되돌림 기록으로 100점 만점을 자동 계산합니다.")}</p>
            </div>
            <div class="mf-period-tabs" role="group" aria-label="성적표 기간 필터">
              <button type="button" class="mf-period-btn${curDays === "" ? " is-on" : ""}" data-mf-days="">전체</button>
              <button type="button" class="mf-period-btn${curDays === "7" ? " is-on" : ""}" data-mf-days="7">최근 7일</button>
              <button type="button" class="mf-period-btn${curDays === "30" ? " is-on" : ""}" data-mf-days="30">최근 30일</button>
            </div>
          </div>
          ${rowsHtml}
        </section>
      </div>`;
  }

  function rosterSubBodyHtml(emps, projects, ownerOf, archivedEmps, overview) {
    const tab = rosterState.subTab || "active";
    if (tab === "seats23") return rosterSeats23Html(overview, emps);
    if (tab === "tech3") return rosterTechTiersHtml(overview, projects);
    if (tab === "model-feedback") return rosterModelFeedbackHtml();
    const activeNamed = (emps || []).filter((e) => !isOrgSeatId(e.id));
    return `
      <div class="emp-grid" id="rosterEmpGrid">${rosterCardsHtml(activeNamed, projects, ownerOf)}</div>
      <div id="rosterArchivedWrap">${rosterArchivedHtml(archivedEmps)}</div>`;
  }

  async function renderRoster() {
    const daysQs = rosterState.mfDays ? `?days=${encodeURIComponent(rosterState.mfDays)}` : "";
    const [emps, assignments, archivedEmps, orgOverview, mfProposalsResp, mfScorecard] = await Promise.all([
      api("/api/v1/employees"),
      api("/api/v1/assignments"),
      api("/api/v1/employees/archived").catch(() => []),
      api("/api/v1/organization/roster").catch(() => null),
      api("/api/v1/evolve/model-proposals").catch(() => ({ proposals: [] })),
      rosterState.subTab === "model-feedback"
        ? api(`/api/v1/metrics/models${daysQs}`).catch(() => null)
        : Promise.resolve(rosterState.mfScorecard),
    ]);
    const projects = (state.dashboard && state.dashboard.projects) || [];
    // 프로젝트 하나의 담당은 한 명: 가장 최근에 맡긴 프로젝트 배정이 담당이다 (목록은 최신 순, 프로젝트·마을 화면과 같은 기준).
    const ownerOf = {};
    assignments.forEach((x) => {
      if (x.status === "active" && !x.task_id && !ownerOf[x.project_id]) ownerOf[x.project_id] = x.employee_id;
    });
    const nameOf = {};
    emps.forEach((e) => { nameOf[e.id] = stShortName(e); });

    rosterState.emps = emps;
    rosterState.assignments = assignments;
    rosterState.ownerOf = ownerOf;
    rosterState.nameOf = nameOf;
    rosterState.orgOverview = orgOverview;
    rosterState.mfProposals = (mfProposalsResp && mfProposalsResp.proposals) || [];
    if (mfScorecard) rosterState.mfScorecard = mfScorecard;

    const pendingMfCount = rosterState.mfProposals.filter((p) => p.status === "pending").length;
    const mfTabLabel = pendingMfCount > 0
      ? `모델 성적·교체 제안 <b class="mf-tab-badge">${pendingMfCount}</b>`
      : "모델 성적·교체 제안";

    const activeNamedCount = (emps || []).filter((e) => !isOrgSeatId(e.id)).length;
    const existingBody = document.getElementById("rosterSubBody");
    const existingModal = document.getElementById("rosterEmpModal");
    if (existingBody && existingModal) {
      const countEl = document.getElementById("rosterCount");
      if (countEl) countEl.textContent = `${activeNamedCount}명`;
      const tabActiveEl = document.querySelector('[data-roster-tab="active"]');
      if (tabActiveEl) tabActiveEl.textContent = `현역 병단 (${activeNamedCount}명)`;
      const tabMfEl = document.querySelector('[data-roster-tab="model-feedback"]');
      if (tabMfEl) tabMfEl.innerHTML = mfTabLabel;
      document.querySelectorAll("[data-roster-tab]").forEach((el) => {
        const on = el.dataset.rosterTab === (rosterState.subTab || "active");
        el.classList.toggle("is-on", on);
        el.setAttribute("aria-selected", String(on));
      });
      existingBody.innerHTML = rosterSubBodyHtml(emps, projects, ownerOf, archivedEmps, orgOverview);
      if (state.rosterOpen && existingModal.open) {
        openRosterEmpModal(state.rosterOpen, true);
      }
      return;
    }

    const activeTab = rosterState.subTab || "active";
    els.viewHost.innerHTML = `
        <article class="card roster-card">
          <div class="row-header" style="margin-bottom:0.3rem;">
            <h2>병단 명부 <small id="rosterCount">${activeNamedCount}명</small></h2>
            <div class="btn-row">
              <button class="btn btn-sm" type="button" id="newEmpBtn">＋ 새 직원 등록</button>
              <button class="btn btn-sm btn-brass" type="button" id="seedCouncilLeadsBtn">핵심 3인(총괄·검수) 등록</button>
            </div>
          </div>
          <p class="card-meta">대원을 누르면 쓰는 AI와 상태를 바꿀 수 있습니다. 23자리 표준 편제, 3단계 기술 지침, 모델 성적·교체 제안도 탭으로 바로 전환해 확인하세요.</p>
          <div class="org-top-tabs" role="tablist" aria-label="병단 명부 보기 전환">
            <button type="button" role="tab" class="org-top-tab${activeTab === "active" ? " is-on" : ""}" data-roster-tab="active" aria-selected="${activeTab === "active"}">현역 병단 (${activeNamedCount}명)</button>
            <button type="button" role="tab" class="org-top-tab${activeTab === "seats23" ? " is-on" : ""}" data-roster-tab="seats23" aria-selected="${activeTab === "seats23"}">23자리 표준 편제</button>
            <button type="button" role="tab" class="org-top-tab${activeTab === "tech3" ? " is-on" : ""}" data-roster-tab="tech3" aria-selected="${activeTab === "tech3"}">3단계 기술 지침</button>
            <button type="button" role="tab" class="org-top-tab${activeTab === "model-feedback" ? " is-on" : ""}" data-roster-tab="model-feedback" aria-selected="${activeTab === "model-feedback"}">${mfTabLabel}</button>
          </div>
          <div id="newEmpBox" class="new-emp-box" hidden>
            <h3>새 직원 등록</h3>
          <form id="createEmployeeForm">
            <div class="form-row">
              <div class="form-field"><label for="empId">직원 ID (영문) *</label><input id="empId" required placeholder="예: jean"></div>
              <div class="form-field"><label for="empName">표시 이름 *</label><input id="empName" required placeholder="예: 장 키르슈타인"></div>
            </div>
            <div class="form-row">
              <div class="form-field">
                <label for="empProvider">AI 회사</label>
                <select id="empProvider" class="js-provider-select">
                  ${providerOptionsHtml("openai-codex")}
                </select>
              </div>
              <div class="form-field">
                <label for="empModel">AI 모델 *</label>
                <select id="empModel" class="js-model-select">${modelOptionsHtml("openai-codex", "gpt-6.2-sol")}</select>
                <input id="empModelCustom" class="custom-model-input" placeholder="직접 모델 ID 입력" style="display:none;">
              </div>
              <div class="form-field">
                <label for="empReason">생각 깊이</label>
                <select id="empReason"><option value="max">최대 깊게</option><option value="xhigh">아주 깊게</option><option value="high" selected>깊게</option><option value="medium">보통</option><option value="low">가볍게</option><option value="standard">기본</option></select>
              </div>
            </div>
            <div class="form-field"><label for="empCaps">잘하는 일 (쉼표로 구분)</label><input id="empCaps" value="rust,backend,testing"></div>
            <button class="btn btn-brass" type="submit">직원 등록</button>
          </form>
          </div>
          <div id="rosterSubBody">${rosterSubBodyHtml(emps, projects, ownerOf, archivedEmps, orgOverview)}</div>
        </article>
        <dialog class="st-modal roster-emp-modal" id="rosterEmpModal" closedby="any" aria-labelledby="rosterEmpModalTitle"></dialog>
    `;
    const dlg = document.getElementById("rosterEmpModal");
    wireRosterModal(dlg);
    if (state.rosterOpen) {
      openRosterEmpModal(state.rosterOpen);
    }
  }

  // ---------- 설정 (모델 관리) ----------
  const SET_PROVIDER_KO = {
    "openai-codex": "코덱스 (ChatGPT 구독)",
    "claude-cli": "클로드 (Claude 구독)",
    "gemini-cli": "제미나이 (Google 구독)",
    inferhub: "딥시크·키미 (InferHub)",
  };
  const SET_LEADS = [
    { id: "elvin", role: "1인 총괄 · 도면을 정리하고 역할에 맞는 대원에게 바로 출격을 지시합니다" },
    { id: "levi", role: "코드 검수·정예 · 타사 사후 코드 검수와 고난도 구현을 맡습니다" },
    { id: "hange", role: "시스템 설계·검수 · 아키텍처 설계와 타사 사후 코드 검수를 맡습니다" },
  ];
  const SET_EFFORT = [
    ["auto", "자동 (상황별)"],
    ["max", "최대 깊게"],
    ["xhigh", "아주 깊게"],
    ["high", "깊게"],
    ["medium", "보통"],
    ["low", "가볍게"],
    ["standard", "기본"],
  ];

  function setReasonKo(msg) {
    const m = String(msg || "");
    if (!m || /ready|준비/.test(m)) return "";
    if (/base URL is not configured|api key|API key|not configured/i.test(m)) return "연결 설정(주소·키)이 이 서버에 없습니다.";
    if (/not found|not installed|cannot find/i.test(m)) return "이 PC에서 프로그램을 찾지 못했습니다.";
    if (/auth|login|401/i.test(m)) return "로그인이 필요합니다.";
    return m;
  }

  async function renderSettings() {
    const [settings, emps, pendingProposalsResp] = await Promise.all([
      api("/api/v1/settings"),
      api("/api/v1/employees").catch(() => []),
      api("/api/v1/evolve/model-proposals?status=pending").catch(() => ({ proposals: [] })),
    ]);
    const pendingMfCount = ((pendingProposalsResp && pendingProposalsResp.proposals) || []).length;
    const mfBannerHtml = pendingMfCount > 0
      ? `<article class="card set-card mf-settings-banner">
          <div class="mf-settings-row">
            <div>
              <strong>대기 중인 모델 교체 제안 ${pendingMfCount}건</strong>
              <p class="card-meta" style="margin:0.15rem 0 0;">실행 성적을 바탕으로 올라온 교체안이 있습니다. 병단 명부에서 근거를 보고 1클릭으로 승인하거나 되돌릴 수 있습니다.</p>
            </div>
            <button type="button" class="btn btn-sm btn-brass" id="settingsOpenModelFeedbackBtn">병단 명부에서 바로 확인하기</button>
          </div>
        </article>`
      : "";
    const status = (settings.provider_catalog || []).map((c) => {
      const ok = (c.readiness && c.readiness.status) === "ready";
      const why = ok ? "" : setReasonKo(c.readiness && c.readiness.message);
      return `<li class="set-ai ${ok ? "is-ok" : "is-off"}">
        <span class="set-ai-name">${esc(SET_PROVIDER_KO[c.provider_id] || c.label)}</span>
        <b>${ok ? "연결됨" : "연결 안 됨"}</b>
        ${why ? `<small>${esc(why)}</small>` : ""}
      </li>`;
    }).join("");

    const byId = {};
    (emps || []).forEach((e) => (byId[e.id] = e));
    const leads = SET_LEADS.map((l) => {
      const e = byId[l.id];
      if (!e) return `<div class="set-lead"><p class="card-meta">${esc(stName(l.id))}이(가) 병단 명부에 없습니다.</p></div>`;
      return `<form class="set-lead lead-model-form" data-emp-id="${esc(e.id)}">
        <div class="set-lead-who">${stAvatar(e.id, 56, 42, "st-row-av")}<div><strong>${esc(stShortName(e))}</strong><small>${esc(l.role)}</small></div></div>
        <div class="form-field"><label>AI</label>
          <select name="default_provider" class="js-provider-select">${providerOptionsHtml(e.default_provider)}</select></div>
        <div class="form-field"><label>모델</label>
          <select name="default_model_id" class="js-model-select">${modelOptionsHtml(e.default_provider, e.default_model_id)}</select>
          <input name="custom_model_id" class="custom-model-input" placeholder="모델 ID 직접 입력" style="display:none;"></div>
        <div class="form-field"><label>생각 깊이</label>
          <select name="default_reasoning_effort">${SET_EFFORT.map(([v, k]) => `<option value="${v}" ${e.default_reasoning_effort === v ? "selected" : ""}>${k}</option>`).join("")}</select></div>
        <div class="set-lead-save"><button class="btn btn-brass" type="submit">저장</button></div>
      </form>`;
    }).join("");

    els.viewHost.innerHTML = `
      <div class="set-page">
        ${mfBannerHtml}
        <article class="card set-card">
          <h2>귀환 보고 알림 · 소리 (PC · 앱 푸시)</h2>
          <p class="card-meta">진행 중이던 일이 <b>확인 대기</b>로 넘어오면 바로 알림과 딩동 소리로 알려 줍니다.</p>
          <div class="set-notify-box">
            <label class="set-notify-row">
              <input type="checkbox" id="setNotifyPush" ${v2Notify.pushEnabled() ? "checked" : ""}>
              <span><strong>앱 · PC 푸시 알림</strong> <small id="setNotifyPermNote">${esc(v2Notify.permLabel())}</small></span>
            </label>
            <label class="set-notify-row">
              <input type="checkbox" id="setNotifySound" ${v2Notify.soundEnabled() ? "checked" : ""}>
              <span><strong>알림 소리 (딩동 차임벨)</strong> <small>귀환 보고가 도착할 때 소리로 알려 줍니다</small></span>
            </label>
            <div class="set-notify-actions">
              <button type="button" class="btn btn-brass" id="setNotifyTestBtn">테스트 알림 + 소리 울려보기</button>
              <button type="button" class="btn btn-quiet" id="setNotifyPermBtn">브라우저 알림 권한 허용하기</button>
            </div>
          </div>
        </article>
        <article class="card set-card">
          <h2>총괄 · 핵심 검수 모델</h2>
          <p class="card-meta">엘빈이 1인 총괄로 도면을 잡아 역할 대원에게 바로 넘깁니다. 리바이·한지는 타 계열 사후 코드 독립 검수와 자기 역할 작업에 참여합니다. 다른 대원의 모델은 병단 명부에서 바꿉니다.</p>
          <div class="set-leads">${leads}</div>
        </article>
        <article class="card set-card">
          <h2>AI 통신 상태</h2>
          <p class="card-meta">이 서버에서 각 AI를 부를 수 있는지입니다. 연결 안 된 AI를 쓰는 대원은 일을 받으면 멈춥니다.</p>
          <ul class="set-ais">${status}</ul>
        </article>
      </div>`;
    const openMfBtn = document.getElementById("settingsOpenModelFeedbackBtn");
    if (openMfBtn) {
      openMfBtn.addEventListener("click", () => {
        rosterState.subTab = "model-feedback";
        switchView("roster");
      });
    }
    const pushChk = document.getElementById("setNotifyPush");
    const soundChk = document.getElementById("setNotifySound");
    const testBtn = document.getElementById("setNotifyTestBtn");
    const permBtn = document.getElementById("setNotifyPermBtn");
    const refreshPermNote = () => {
      const note = document.getElementById("setNotifyPermNote");
      if (note) note.textContent = v2Notify.permLabel();
      v2Notify.syncTopbarBtn();
    };
    if (pushChk) {
      pushChk.addEventListener("change", async () => {
        v2Notify.setPush(pushChk.checked);
        if (pushChk.checked) await v2Notify.requestPermission();
        refreshPermNote();
      });
    }
    if (soundChk) {
      soundChk.addEventListener("change", () => {
        v2Notify.setSound(soundChk.checked);
        if (soundChk.checked) v2Notify.playChime();
        refreshPermNote();
      });
    }
    if (permBtn) {
      permBtn.addEventListener("click", async () => {
        const perm = await v2Notify.requestPermission();
        refreshPermNote();
        showToast(perm === "granted" ? "알림 권한이 허용되었습니다!" : "브라우저 주소창 자물쇠에서 알림을 '허용'으로 바꿔 주세요.", perm !== "granted");
      });
    }
    if (testBtn) {
      testBtn.addEventListener("click", async () => {
        await v2Notify.test();
        refreshPermNote();
      });
    }
  }

  async function render() {
    try {
      const dash = await api("/api/v1/dashboard");
      state.dashboard = dash;
      const projects = dash.projects || [];
      if (!state.projectId && projects.length > 0) {
        state.projectId = projects[0].id;
      }
      els.projectSelect.innerHTML = projects.length
        ? projects.map((p) => `<option value="${esc(p.id)}" ${p.id === state.projectId ? "selected" : ""}>${esc(p.name)} (${esc(p.id)})</option>`).join("")
        : `<option value="">프로젝트 없음</option>`;

      renderAlerts(dash.blocked_runs || []);
      renderClock();
      // 프로젝트 고르기는 프로젝트 하나를 들여다보는 화면에서만 보인다.
      if (els.projectBar) els.projectBar.hidden = true;

      const mainEl = document.getElementById("appMain");
      if (mainEl) mainEl.classList.toggle("stage-mode", state.view === "village");
      if (mainEl) mainEl.classList.toggle("roster-mode", state.view === "roster");
      document.body.classList.toggle("stage-mode", state.view === "village");

      if (state.view === "village") await renderVillage();
      else if (state.view === "projects") await renderProjects();
      else if (state.view === "roster") await renderRoster();
      else if (state.view === "settings") await renderSettings();
    } catch (err) {
      els.viewHost.innerHTML = `<article class="card"><h2>오류</h2><p>${esc(err.message)}</p></article>`;
    }
  }

  els.tabs.forEach((tab) => {
    tab.addEventListener("click", () => switchView(tab.dataset.view));
  });
  const brandHomeBtn = document.getElementById("brandHomeBtn");
  if (brandHomeBtn) {
    brandHomeBtn.addEventListener("click", () => switchView("village"));
  }
  const syncMobileNavMetrics = () => {
    const topbar = document.querySelector(".topbar");
    if (topbar && topbar.offsetHeight > 0) {
      document.documentElement.style.setProperty("--topbar-h", `${Math.ceil(topbar.offsetHeight)}px`);
    }
    const navTabs = document.querySelector(".nav-tabs");
    if (!navTabs) return;
    if (window.getComputedStyle(navTabs).position === "fixed" && navTabs.offsetHeight > 0) {
      document.documentElement.style.setProperty("--mobile-nav-h", `${Math.ceil(navTabs.offsetHeight)}px`);
    }
  };
  const syncMobileHamburgerPanes = (activePane, railTab, approvalCount, autoCount, outCount) => {
    const wrap = document.getElementById("mobilePaneNav");
    if (!wrap) return;
    const currentKey =
      activePane === "rail" ? (railTab === "auto" ? "auto" : "threads") : activePane === "stage" ? "stage" : "chat";
    wrap.querySelectorAll(".mobile-pane-btn[data-mpane-nav]").forEach((btn) => {
      const key = btn.dataset.mpaneNav || "";
      const isOn = state.view === "village" && key === currentKey;
      btn.classList.toggle("is-on", isOn);
      btn.setAttribute("aria-current", isOn ? "page" : "false");
    });
    const setBadge = (key, val) => {
      const b = wrap.querySelector(`[data-mp-badge="${key}"]`);
      if (!b) return;
      const n = Number(val || 0);
      b.hidden = n <= 0;
      b.textContent = n > 0 ? String(n) : "";
    };
    setBadge("threads", approvalCount);
    setBadge("auto", autoCount);
    setBadge("stage", outCount);
  };
  const mobileMenuBtn = document.getElementById("mobileMenuBtn");
  if (mobileMenuBtn) {
    const mobileDrawerMq = window.matchMedia ? window.matchMedia("(max-width: 1080px)") : null;
    const isMobileDrawer = () => Boolean(mobileDrawerMq && mobileDrawerMq.matches);
    const syncMobileMenu = (collapsed) => {
      document.body.classList.toggle("mobile-nav-collapsed", collapsed);
      mobileMenuBtn.setAttribute("aria-expanded", String(!collapsed));
      requestAnimationFrame(syncMobileNavMetrics);
    };
    // 햄버거 메뉴가 보이는 화면(<=1080px, 폴드 펼침 포함)은 항상 닫힌 상태로 시작하고 햄버거를 누를 때만 연다.
    syncMobileMenu(true);
    mobileMenuBtn.addEventListener("click", (e) => {
      e.stopPropagation();
      syncMobileMenu(!document.body.classList.contains("mobile-nav-collapsed"));
    });
    // 메뉴 항목을 고르거나 바깥을 누르면 서랍 자동 닫힘
    els.tabs.forEach((tab) => {
      tab.addEventListener("click", () => {
        if (isMobileDrawer()) syncMobileMenu(true);
      });
    });
    const mobilePaneNav = document.getElementById("mobilePaneNav");
    if (mobilePaneNav) {
      mobilePaneNav.addEventListener("click", (e) => {
        const btn = e.target && e.target.closest ? e.target.closest(".mobile-pane-btn[data-mpane-nav]") : null;
        if (!btn) return;
        const mp = btn.dataset.mpaneNav || "chat";
        if (mp === "threads") {
          st.railTab = "threads";
          st.mobilePane = "rail";
        } else if (mp === "auto") {
          st.railTab = "auto";
          st.mobilePane = "rail";
        } else if (mp === "stage") {
          st.mobilePane = "stage";
        } else {
          st.mobilePane = "chat";
          st.chatHidden = false;
        }
        if (state.view !== "village") {
          switchView("village");
        } else {
          stRenderHud();
          stRenderPanel(true);
          stRenderChatDock(true);
          stLayout();
        }
        if (isMobileDrawer()) syncMobileMenu(true);
      });
    }
    document.addEventListener("click", (e) => {
      if (!isMobileDrawer() || document.body.classList.contains("mobile-nav-collapsed")) return;
      const nav = document.querySelector(".nav-tabs");
      if (nav && !nav.contains(e.target) && !mobileMenuBtn.contains(e.target)) {
        syncMobileMenu(true);
      }
    });
    if (mobileDrawerMq && mobileDrawerMq.addEventListener) {
      mobileDrawerMq.addEventListener("change", (ev) => {
        if (ev.matches) syncMobileMenu(true);
      });
    }
  }
  window.addEventListener("resize", syncMobileNavMetrics);
  if (document.fonts && document.fonts.ready) {
    document.fonts.ready.then(syncMobileNavMetrics).catch(() => {});
  }
  els.projectSelect.addEventListener("change", () => {
    state.projectId = els.projectSelect.value;
    state.selectedRunId = "";
    render();
  });
  setInterval(renderClock, 20000);
  els.refreshBtn.addEventListener("click", () => {
    render();
    loadLimits();
  });

  // ---------- 상단: AI 주간 한도 남은 양 ----------
  // 서버가 이 PC에 남은 사용량 기록을 읽어 준다 (로그인 정보는 읽지 않는다). 마지막으로 그 AI를 썼을 때의 값이다.
  const LIMIT_REFRESH_MS = 5 * 60 * 1000;
  let limitData = null;
  function limitWhen(sec) {
    const d = new Date(sec * 1000);
    const h = d.getHours();
    return `${d.getMonth() + 1}월 ${d.getDate()}일 (${"일월화수목금토"[d.getDay()]}) ${h < 12 ? "오전" : "오후"} ${h % 12 || 12}:${String(d.getMinutes()).padStart(2, "0")}`;
  }
  function limitAgo(sec) {
    const m = Math.max(0, Math.round((Date.now() / 1000 - sec) / 60));
    if (m < 2) return "방금";
    if (m < 60) return `${m}분 전`;
    if (m < 60 * 48) return `${Math.round(m / 60)}시간 전`;
    return `${Math.round(m / 1440)}일 전`;
  }
  function limitText(p) {
    if (!p.known) return `${p.name} 주간 한도: 알 수 없음. ${p.reason || ""}`;
    const parts = [`${p.name} ${p.weekly ? "주간 한도" : "한도"}가 ${p.remaining_percent}% 남았습니다 (${p.used_percent}% 사용).`];
    if (p.reset_passed) parts.push("다시 채워지는 시각이 지나서 가득 찬 것으로 봅니다.");
    else if (p.resets_at) parts.push(`${limitWhen(p.resets_at)}에 다시 채워집니다.`);
    if (p.observed_at) { const ago = limitAgo(p.observed_at); parts.push(ago === "방금" ? "방금 잰 값입니다." : `${ago}에 잰 값입니다.`); }
    return parts.join(" ");
  }
  function renderLimits() {
    if (!els.limitBox) return;
    const list = (limitData && limitData.providers) || [];
    els.limitBox.hidden = !list.length;
    els.limitBox.innerHTML = list
      .map((p, i) => {
        const level = !p.known ? "none" : p.remaining_percent <= 15 ? "low" : p.remaining_percent <= 40 ? "mid" : "ok";
        return `<button type="button" class="limit limit-${level}" data-limit="${i}" title="${esc(limitText(p))}">
          <span class="limit-name">${esc(p.name)}</span><b>${p.known ? `${p.remaining_percent}%` : "–"}</b>
          <i class="limit-bar" aria-hidden="true"><u style="width:${p.known ? p.remaining_percent : 0}%"></u></i>
        </button>`;
      })
      .join("");
  }
  async function loadLimits() {
    try {
      limitData = await api("/api/v1/limits");
    } catch (_) {
      return;
    }
    renderLimits();
  }
  if (els.limitBox) {
    els.limitBox.addEventListener("click", (e) => {
      const btn = e.target.closest("[data-limit]");
      const p = btn && limitData && limitData.providers[Number(btn.dataset.limit)];
      if (p) showToast(limitText(p));
    });
    loadLimits();
    setInterval(loadLimits, LIMIT_REFRESH_MS);
  }
  // ---------- 낮 / 밤(다크모드) 전환 ----------
  (() => {
    const meta = document.querySelector('meta[name="color-scheme"]');
    const btn = document.getElementById("themeToggleBtn");
    const mq = window.matchMedia ? window.matchMedia("(prefers-color-scheme: dark)") : null;
    const systemScheme = () => (mq && mq.matches ? "dark" : "light");
    const readStored = () => {
      try {
        const v = localStorage.getItem("color-scheme");
        return v === "light" || v === "dark" ? v : null;
      } catch (_) {
        return null;
      }
    };
    const applyScheme = (stored) => {
      if (meta) meta.content = stored || "light dark";
      const resolved = stored || systemScheme();
      if (btn) {
        btn.title = resolved === "dark" ? "낮(라이트모드)으로 전환" : "밤(다크모드)으로 전환";
      }
    };
    applyScheme(readStored());
    if (btn) {
      btn.addEventListener("click", () => {
        const current = readStored() || systemScheme();
        const target = current === "dark" ? "light" : "dark";
        const sys = systemScheme();
        if (target === sys) {
          try {
            localStorage.removeItem("color-scheme");
          } catch (_) {}
          applyScheme(null);
        } else {
          try {
            localStorage.setItem("color-scheme", target);
          } catch (_) {}
          applyScheme(target);
        }
        showToast(target === "dark" ? "밤 모드(다크모드)로 바꿨습니다." : "낮 모드(라이트모드)로 바꿨습니다.");
      });
    }
    window.addEventListener("storage", (e) => {
      if (e.key === "color-scheme") applyScheme(readStored());
    });
    if (mq && typeof mq.addEventListener === "function") {
      mq.addEventListener("change", () => applyScheme(readStored()));
    }
  })();

  // ---------- 확인 대기 알림 · 소리 (PC 데스크톱 + 모바일 PWA 푸시) ----------
  const v2Notify = (() => {
    const KEY_PUSH = "v2_approval_notify_push";
    const KEY_SOUND = "v2_approval_notify_sound";
    let audioCtx = null;
    let initialized = false;
    const prevStatus = new Map();
    const alertedIds = new Set();
    let autoInitialized = false;
    let autoDate = "";
    const prevAutoStatus = new Map();
    const alertedAutoKeys = new Set();

    function readBool(key, defVal) {
      try {
        const v = localStorage.getItem(key);
        if (v === null) return defVal;
        return v === "1";
      } catch (_) {
        return defVal;
      }
    }
    function writeBool(key, val) {
      try {
        localStorage.setItem(key, val ? "1" : "0");
      } catch (_) {}
    }
    function pushEnabled() {
      return readBool(KEY_PUSH, true);
    }
    function soundEnabled() {
      return readBool(KEY_SOUND, true);
    }
    function setPush(v) {
      writeBool(KEY_PUSH, Boolean(v));
      syncTopbarBtn();
    }
    function setSound(v) {
      writeBool(KEY_SOUND, Boolean(v));
      syncTopbarBtn();
    }
    function permLabel() {
      if (typeof Notification === "undefined") return "이 브라우저는 시스템 알림을 지원하지 않습니다";
      if (Notification.permission === "granted") return "권한 허용됨 (PC·앱 푸시 정상 작동)";
      if (Notification.permission === "denied") return "브라우저에서 차단됨 — 주소창 설정에서 허용해 주세요";
      return "아직 권한 미허용 — 켜거나 아래 버튼을 눌러 허용해 주세요";
    }
    function ensureAudio() {
      try {
        const Ctx = window.AudioContext || window.webkitAudioContext;
        if (!Ctx) return null;
        if (!audioCtx) audioCtx = new Ctx();
        if (audioCtx.state === "suspended") audioCtx.resume().catch(() => {});
        return audioCtx;
      } catch (_) {
        return null;
      }
    }
    function playChime() {
      const ctx = ensureAudio();
      if (!ctx) return;
      try {
        const now = ctx.currentTime;
        const notes = [
          { freq: 783.99, start: 0, dur: 0.18 },    // G5
          { freq: 1046.5, start: 0.14, dur: 0.32 }, // C6
        ];
        notes.forEach(({ freq, start, dur }) => {
          const osc = ctx.createOscillator();
          const gain = ctx.createGain();
          osc.type = "triangle";
          osc.frequency.setValueAtTime(freq, now + start);
          gain.gain.setValueAtTime(0.0001, now + start);
          gain.gain.exponentialRampToValueAtTime(0.24, now + start + 0.02);
          gain.gain.exponentialRampToValueAtTime(0.0001, now + start + dur);
          osc.connect(gain);
          gain.connect(ctx.destination);
          osc.start(now + start);
          osc.stop(now + start + dur + 0.02);
        });
      } catch (_) {}
    }
    let noiseBuf = null;
    function getNoiseBuf(ctx) {
      if (noiseBuf && noiseBuf.sampleRate === ctx.sampleRate) return noiseBuf;
      const len = Math.floor(ctx.sampleRate * 0.8);
      const buf = ctx.createBuffer(1, len, ctx.sampleRate);
      const data = buf.getChannelData(0);
      for (let i = 0; i < len; i += 1) data[i] = Math.random() * 2 - 1;
      noiseBuf = buf;
      return buf;
    }
    function playSalute() {
      if (!soundEnabled()) return;
      const ctx = ensureAudio();
      if (!ctx || ctx.state === "suspended") return;
      try {
        const now = ctx.currentTime;
        // 1) 묵직한 군화 탁! (저음 북/발구름)
        const kick = ctx.createOscillator();
        const kGain = ctx.createGain();
        kick.type = "sine";
        kick.frequency.setValueAtTime(145, now);
        kick.frequency.exponentialRampToValueAtTime(44, now + 0.12);
        kGain.gain.setValueAtTime(0.001, now);
        kGain.gain.linearRampToValueAtTime(0.2, now + 0.01);
        kGain.gain.exponentialRampToValueAtTime(0.0008, now + 0.16);
        kick.connect(kGain);
        kGain.connect(ctx.destination);
        kick.start(now);
        kick.stop(now + 0.18);
        // 2) 조사병단 5도 호른 화음 (짧고 절제된 울림)
        const lp = ctx.createBiquadFilter();
        lp.type = "lowpass";
        lp.frequency.setValueAtTime(1100, now);
        lp.connect(ctx.destination);
        [
          { f: 220, s: 0.06, d: 0.42, v: 0.055 }, // A3
          { f: 329.63, s: 0.09, d: 0.45, v: 0.055 }, // E4
          { f: 440, s: 0.16, d: 0.42, v: 0.048 }, // A4
        ].forEach(({ f, s, d, v }) => {
          const osc = ctx.createOscillator();
          const g = ctx.createGain();
          osc.type = "sawtooth";
          osc.frequency.setValueAtTime(f, now + s);
          g.gain.setValueAtTime(0.0001, now + s);
          g.gain.linearRampToValueAtTime(v, now + s + 0.04);
          g.gain.exponentialRampToValueAtTime(0.0001, now + s + d);
          osc.connect(g);
          g.connect(lp);
          osc.start(now + s);
          osc.stop(now + s + d + 0.02);
        });
      } catch (_) {}
    }
    function playFlare() {
      if (!soundEnabled()) return;
      const ctx = ensureAudio();
      if (!ctx || ctx.state === "suspended") return;
      try {
        const now = ctx.currentTime;
        // 발사 팡!
        const pop = ctx.createOscillator();
        const pg = ctx.createGain();
        pop.type = "triangle";
        pop.frequency.setValueAtTime(280, now);
        pop.frequency.exponentialRampToValueAtTime(75, now + 0.09);
        pg.gain.setValueAtTime(0.14, now);
        pg.gain.exponentialRampToValueAtTime(0.0008, now + 0.11);
        pop.connect(pg);
        pg.connect(ctx.destination);
        pop.start(now);
        pop.stop(now + 0.12);
        // 연기 솟구치는 쉬이익-
        const src = ctx.createBufferSource();
        src.buffer = getNoiseBuf(ctx);
        const bp = ctx.createBiquadFilter();
        bp.type = "bandpass";
        bp.frequency.setValueAtTime(700, now);
        bp.frequency.exponentialRampToValueAtTime(2200, now + 0.36);
        bp.Q.value = 1.6;
        const ng = ctx.createGain();
        ng.gain.setValueAtTime(0.001, now);
        ng.gain.linearRampToValueAtTime(0.06, now + 0.05);
        ng.gain.exponentialRampToValueAtTime(0.0008, now + 0.4);
        src.connect(bp);
        bp.connect(ng);
        ng.connect(ctx.destination);
        src.start(now);
        src.stop(now + 0.42);
      } catch (_) {}
    }
    function playLightning() {
      if (!soundEnabled()) return;
      const ctx = ensureAudio();
      if (!ctx || ctx.state === "suspended") return;
      try {
        const now = ctx.currentTime;
        const src = ctx.createBufferSource();
        src.buffer = getNoiseBuf(ctx);
        const lp = ctx.createBiquadFilter();
        lp.type = "lowpass";
        lp.frequency.setValueAtTime(1600, now);
        lp.frequency.exponentialRampToValueAtTime(140, now + 0.62);
        const g = ctx.createGain();
        g.gain.setValueAtTime(0.22, now);
        g.gain.exponentialRampToValueAtTime(0.001, now + 0.66);
        src.connect(lp);
        lp.connect(g);
        g.connect(ctx.destination);
        src.start(now);
        src.stop(now + 0.68);
      } catch (_) {}
    }
    let lastOdmAt = 0;
    function playOdmSlash(isSpin) {
      if (!soundEnabled()) return;
      const ctx = ensureAudio();
      if (!ctx || ctx.state === "suspended") return;
      const nowMs = performance.now();
      if (nowMs - lastOdmAt < 450) return;
      lastOdmAt = nowMs;
      try {
        const now = ctx.currentTime;
        // 입체기동 가스 치익 + 칼날 스윽
        const src = ctx.createBufferSource();
        src.buffer = getNoiseBuf(ctx);
        const hp = ctx.createBiquadFilter();
        hp.type = "highpass";
        hp.frequency.setValueAtTime(isSpin ? 2400 : 1900, now);
        const g = ctx.createGain();
        g.gain.setValueAtTime(0.001, now);
        g.gain.linearRampToValueAtTime(isSpin ? 0.08 : 0.05, now + 0.02);
        g.gain.exponentialRampToValueAtTime(0.0008, now + (isSpin ? 0.28 : 0.18));
        src.connect(hp);
        hp.connect(g);
        g.connect(ctx.destination);
        src.start(now);
        src.stop(now + 0.3);
        const shing = ctx.createOscillator();
        const sg = ctx.createGain();
        shing.type = "triangle";
        shing.frequency.setValueAtTime(isSpin ? 1760 : 1320, now);
        shing.frequency.exponentialRampToValueAtTime(isSpin ? 3520 : 2480, now + 0.12);
        sg.gain.setValueAtTime(0.0008, now);
        sg.gain.linearRampToValueAtTime(isSpin ? 0.055 : 0.032, now + 0.015);
        sg.gain.exponentialRampToValueAtTime(0.0005, now + (isSpin ? 0.2 : 0.13));
        shing.connect(sg);
        sg.connect(ctx.destination);
        shing.start(now);
        shing.stop(now + 0.22);
      } catch (_) {}
    }
    async function requestPermission() {
      if (typeof Notification === "undefined") return "unsupported";
      if (Notification.permission === "granted") return "granted";
      try {
        return await Notification.requestPermission();
      } catch (_) {
        return Notification.permission;
      }
    }
    async function showOsNotification(title, body, jobId) {
      if (typeof Notification === "undefined" || Notification.permission !== "granted") return false;
      const url = jobId ? `/?job=${encodeURIComponent(jobId)}` : "/";
      const opts = {
        body,
        icon: "/crest.svg",
        badge: "/crest.svg",
        tag: jobId ? `v2-approval-${jobId}` : "v2-approval-test",
        renotify: true,
        vibrate: [180, 80, 180],
        data: { url },
      };
      try {
        if ("serviceWorker" in navigator) {
          const reg = await navigator.serviceWorker.ready;
          if (reg && typeof reg.showNotification === "function") {
            await reg.showNotification(title, opts);
            return true;
          }
        }
      } catch (_) {}
      try {
        const n = new Notification(title, opts);
        n.onclick = () => {
          window.focus();
          if (jobId && typeof stOpenJob === "function") stOpenJob(jobId);
          n.close();
        };
        return true;
      } catch (_) {
        return false;
      }
    }
    function ringBell() {
      if (!els.bellBtn) return;
      els.bellBtn.classList.remove("is-ring");
      void els.bellBtn.offsetWidth;
      els.bellBtn.classList.add("is-ring");
      setTimeout(() => els.bellBtn && els.bellBtn.classList.remove("is-ring"), 2400);
    }
    function syncTopbarBtn() {
      const btn = document.getElementById("notifyBtn");
      if (!btn) return;
      const active = pushEnabled() || soundEnabled();
      const granted = typeof Notification !== "undefined" && Notification.permission === "granted";
      btn.classList.toggle("is-on", active);
      btn.setAttribute("aria-pressed", String(active));
      btn.title = active
        ? `확인 대기 알림·소리 켜짐 (${granted ? "푸시 허용됨" : "클릭 시 푸시 권한 요청"})`
        : "확인 대기 알림·소리 꺼짐 (클릭해서 켜기)";
    }
    function checkTransitions(jobs) {
      const list = (jobs || []).filter((j) => !(j && j.parentTaskId));
      const bucketOf = (j) => (typeof stBucket === "function" ? stBucket(j) : j && j.status);
      if (!initialized) {
        list.forEach((j) => prevStatus.set(j.id, bucketOf(j)));
        initialized = true;
        return;
      }
      const newlyWaiting = [];
      list.forEach((j) => {
        const cur = bucketOf(j);
        const prev = prevStatus.get(j.id);
        prevStatus.set(j.id, cur);
        if (cur === "working" || cur === "given") {
          alertedIds.delete(j.id);
        }
        if (cur === "approval" && prev !== "approval" && !alertedIds.has(j.id)) {
          alertedIds.add(j.id);
          newlyWaiting.push(j);
        }
      });
      if (!newlyWaiting.length) return;
      ringBell();
      if (soundEnabled()) playChime();
      const hasStuck = newlyWaiting.some((j) => (typeof stIsRealStuck === "function" ? stIsRealStuck(j) : Boolean(j.stuck)));
      if (typeof stFireFlare === "function") stFireFlare(hasStuck ? "black" : "red");
      const first = newlyWaiting[0];
      const who = first.employeeId ? stName(first.employeeId) : "대원";
      const title = newlyWaiting.length === 1
        ? `[확인 대기] ${first.projectName || "조사병단"}`
        : `[확인 대기 ${newlyWaiting.length}건 도착]`;
      const body = newlyWaiting.length === 1
        ? `${who} 보고 도착: ${stPlainTitle(first)} — 대표님 확인을 기다립니다.`
        : `${who} 외 ${newlyWaiting.length}건이 확인 대기로 넘어왔습니다.`;
      showToast(`${title} · ${body}`);
      if (pushEnabled()) {
        showOsNotification(title, body, first.id);
      }
    }
    function checkAutomations(board) {
      if (!board || !Array.isArray(board.items)) return;
      const dateKst = String(board.date_kst || "");
      if (dateKst && autoDate && autoDate !== dateKst) {
        prevAutoStatus.clear();
        alertedAutoKeys.clear();
        autoInitialized = false;
      }
      if (dateKst) autoDate = dateKst;
      if (!autoInitialized) {
        board.items.forEach((item) => {
          if (!item || !item.routine_id) return;
          prevAutoStatus.set(item.routine_id, item.status);
          if (item.status === "failed" || item.status === "delayed") {
            alertedAutoKeys.add(`${dateKst}|${item.routine_id}|${item.status}`);
          }
        });
        autoInitialized = true;
        return;
      }
      const newlyAlerted = [];
      board.items.forEach((item) => {
        if (!item || !item.routine_id) return;
        const cur = String(item.status || "pending");
        const prev = prevAutoStatus.get(item.routine_id);
        prevAutoStatus.set(item.routine_id, cur);
        if (cur === "done" || cur === "running" || cur === "pending" || cur === "not_scheduled_today") {
          return;
        }
        if (cur === "failed" || cur === "delayed") {
          const key = `${dateKst}|${item.routine_id}|${cur}`;
          if (prev !== cur && !alertedAutoKeys.has(key)) {
            alertedAutoKeys.add(key);
            newlyAlerted.push(item);
          }
        }
      });
      if (!newlyAlerted.length) return;
      ringBell();
      if (soundEnabled()) playChime();
      const first = newlyAlerted[0];
      const kindKo = first.status === "failed" ? "실패" : "지연";
      const title = newlyAlerted.length === 1
        ? `[자동화 ${kindKo}] ${first.schedule_time} ${first.title}`
        : `[자동화 경보 ${newlyAlerted.length}건]`;
      const body = newlyAlerted.length === 1
        ? first.status === "failed"
          ? (first.last_report_summary || "실행 중 오류가 발생했습니다. 루틴 탭에서 확인해 주세요.")
          : `예정 시각(${first.schedule_time})보다 ${first.delayed_minutes || 5}분 이상 지연되었습니다.`
        : `${first.schedule_time} ${first.title} 외 ${newlyAlerted.length - 1}건이 지연·실패 상태입니다.`;
      showToast(`${title} · ${body}`, true);
      if (pushEnabled()) {
        showOsNotification(title, body, "");
      }
    }
    async function test() {
      ensureAudio();
      if (soundEnabled()) playChime();
      ringBell();
      if (pushEnabled()) {
        const perm = await requestPermission();
        if (perm === "granted") {
          await showOsNotification("조사병단 V2 테스트 알림", "진행 중이던 일이 확인 대기로 넘어오면 이렇게 알림과 소리가 울립니다!", "");
          showToast("테스트 알림 + 소리를 보냈습니다!");
        } else {
          showToast("소리는 울렸습니다! 푸시 알림은 브라우저 알림 권한을 허용해 주세요.", true);
        }
      } else {
        showToast("테스트 소리를 울렸습니다!");
      }
    }
    window.addEventListener("pointerdown", () => ensureAudio(), { once: true, passive: true });
    return {
      pushEnabled,
      soundEnabled,
      setPush,
      setSound,
      permLabel,
      playChime,
      playSalute,
      playFlare,
      playLightning,
      playOdmSlash,
      requestPermission,
      checkTransitions,
      checkAutomations,
      syncTopbarBtn,
      test,
    };
  })();

  const notifyBtn = document.getElementById("notifyBtn");
  if (notifyBtn) {
    v2Notify.syncTopbarBtn();
    notifyBtn.addEventListener("click", async () => {
      const needsPerm =
        v2Notify.pushEnabled() &&
        typeof Notification !== "undefined" &&
        Notification.permission === "default";
      if (needsPerm) {
        v2Notify.playChime();
        const perm = await v2Notify.requestPermission();
        v2Notify.syncTopbarBtn();
        showToast(
          perm === "granted"
            ? "브라우저 알림 권한을 허용했습니다! (PC·앱 푸시 준비 완료)"
            : "브라우저 주소창 자물쇠에서 알림을 '허용'으로 바꿔 주세요.",
          perm !== "granted"
        );
        return;
      }
      const next = !(v2Notify.pushEnabled() || v2Notify.soundEnabled());
      v2Notify.setPush(next);
      v2Notify.setSound(next);
      if (next) {
        v2Notify.playChime();
        const perm = await v2Notify.requestPermission();
        v2Notify.syncTopbarBtn();
        showToast(
          perm === "granted"
            ? "확인 대기 알림 + 소리를 켰습니다! (PC·앱 푸시 준비 완료)"
            : "확인 대기 소리를 켰습니다! 푸시 알림은 브라우저 권한을 허용해 주세요."
        );
      } else {
        showToast("확인 대기 알림·소리를 껐습니다.");
      }
    });
  }

  // 다른 탭(프로젝트·명부·설정·사용법)을 보는 동안에도 12초마다 확인 대기 전환을 감시한다.
  setInterval(() => {
    if (state.view !== "village" && !st.demo) {
      stLoad().catch(() => {});
    }
  }, 12000);

  // 종: 확인 대기 목록을 연다 (다른 화면에 있으면 마을로 돌아와서 연다).
  if (els.bellBtn) {
    els.bellBtn.addEventListener("click", () => {
      st.tab = "approval";
      st.tabTouched = true;
      st.panelHidden = false;
      try {
        localStorage.setItem("v2_stage_panel_hidden", "0");
      } catch (_) {}
      if (state.view !== "village" || !st.mounted) {
        switchView("village");
      } else {
        stLayout();
        stRenderPanel(true);
      }
    });
  }
  els.authBtn.addEventListener("click", () => {
    openAuthDialog();
  });
  els.closeAuthBtn.addEventListener("click", () => els.authDialog.close());
  if (els.togglePwBtn && els.passwordInput) {
    els.togglePwBtn.addEventListener("click", () => {
      const showing = els.passwordInput.type === "text";
      els.passwordInput.type = showing ? "password" : "text";
      els.togglePwBtn.textContent = showing ? "보기" : "숨기기";
      els.togglePwBtn.setAttribute("aria-pressed", String(!showing));
    });
  }
  els.authForm.addEventListener("submit", async (e) => {
    e.preventDefault();
    showAuthError("");
    const username = els.usernameInput ? els.usernameInput.value.trim() : "";
    const password = els.passwordInput ? els.passwordInput.value : "";
    if (els.loginSubmitBtn) els.loginSubmitBtn.disabled = true;
    try {
      const res = await fetch("/api/v1/auth/login", {
        method: "POST",
        credentials: "same-origin",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ username, password }),
      });
      const data = await res.json().catch(() => ({}));
      if (!res.ok) {
        showAuthError(data.error || `로그인 실패 (HTTP ${res.status})`);
        return;
      }
      if (els.passwordInput) els.passwordInput.value = "";
      els.authDialog.close();
      showToast("로그인되었습니다.");
      render();
    } catch (err) {
      showAuthError(err && err.message ? err.message : "로그인 중 오류가 발생했습니다.");
    } finally {
      if (els.loginSubmitBtn) els.loginSubmitBtn.disabled = false;
    }
  });
  if (els.tokenForm) {
    els.tokenForm.addEventListener("submit", (e) => {
      e.preventDefault();
      state.token = els.tokenInput ? els.tokenInput.value.trim() : "";
      localStorage.setItem("v2_api_token", state.token);
      sessionStorage.setItem("v2_api_token", state.token);
      els.authDialog.close();
      render();
    });
  }
  if (els.logoutBtn) {
    els.logoutBtn.addEventListener("click", async () => {
      await fetch("/api/v1/auth/logout", { method: "POST", credentials: "same-origin" }).catch(() => {});
      state.token = "";
      localStorage.removeItem("v2_api_token");
      sessionStorage.removeItem("v2_api_token");
      if (els.passwordInput) els.passwordInput.value = "";
      showToast("로그아웃되었습니다.");
      openAuthDialog();
      render();
    });
  }

  els.viewHost.addEventListener("input", (e) => {
    if (e.target.id === "stReorderText") {
      stAutoSizeDockInput(e.target);
      const key = stDraftKey();
      if (key) {
        if (e.target.value.trim()) ui.drafts[key] = e.target.value;
        else delete ui.drafts[key];
        uiSave();
      }
      return;
    }
    const pjForm = e.target.closest && e.target.closest("form[data-pj-form]");
    if (pjForm) {
      const fd = new FormData(pjForm);
      const n = pjJoinGuide({ keep: fd.get("keep"), remember: fd.get("remember"), avoid: fd.get("avoid") }).length;
      const out = pjForm.querySelector("[data-pj-count]");
      if (out) out.textContent = n.toLocaleString();
      return;
    }
  });

  els.viewHost.addEventListener("change", (e) => {
    if (e.target.classList.contains("js-provider-select")) {
      const form = e.target.closest("form");
      if (!form) return;
      const modelSel = form.querySelector(".js-model-select");
      const customInput = form.querySelector(".custom-model-input");
      if (modelSel) {
        const allowEmpty = modelSel.dataset.allowEmpty === "1";
        const provider = e.target.value;
        const firstModel = !allowEmpty && PROVIDER_MODELS[provider]?.[0]?.id ? PROVIDER_MODELS[provider][0].id : "";
        const html = modelOptionsHtml(provider, firstModel, allowEmpty);
        modelSel.innerHTML = modelSel.dataset.short === "1" ? stShortModelOptions(html) : html;
      }
      if (customInput) {
        customInput.style.display = "none";
        customInput.value = "";
      }
      return;
    }
    if (e.target.classList.contains("js-model-select")) {
      const field = e.target.closest(".form-field, .st-ai-field");
      const customInput = field?.querySelector(".custom-model-input");
      if (customInput) {
        const isCustom = e.target.value === "__custom__";
        customInput.style.display = isCustom ? "block" : "none";
        if (isCustom) customInput.focus();
      }
    }
  });

  // 대원 창의 AI 고르기는 바꾸는 즉시 저장한다 (위 처리로 모델 목록이 먼저 바뀐 뒤).
  els.viewHost.addEventListener("change", (e) => {
    const form = e.target.closest && e.target.closest("form.emp-ai-form");
    if (form) stSaveAi(form);
  });
  els.viewHost.addEventListener("keydown", (e) => {
    if (e.key !== "Enter" || !e.target.classList || !e.target.classList.contains("custom-model-input")) return;
    const form = e.target.closest("form.emp-ai-form");
    if (!form) return;
    e.preventDefault();
    stSaveAi(form);
  });

  els.viewHost.addEventListener("click", async (e) => {
    const btn = e.target.closest("button");
    if (!btn) return;
    try {
      if (btn.dataset.pjToggle) {
        await pjOpen(btn.dataset.pjToggle);
        return;
      }
      if (btn.dataset.pjDelete) {
        openProjectDeleteConfirm(btn.dataset.pjDelete);
        return;
      }
      if (btn.dataset.pjDelConfirm) {
        const pid = btn.dataset.pjDelConfirm;
        btn.disabled = true;
        try {
          const archivedProj = await api(`/api/v1/projects/${encodeURIComponent(pid)}/archive`, {
            method: "POST",
            body: "{}",
          });
          const confirmDlg = document.getElementById("pjDeleteConfirmModal");
          const mainDlg = document.getElementById("pjModal");
          if (confirmDlg && confirmDlg.open) confirmDlg.close();
          if (mainDlg && mainDlg.open) mainDlg.close();
          pj.open = "";
          ui.pjOpen = "";
          uiSave();
          if (state.projectId === pid) state.projectId = "";
          showToast(`'${archivedProj.name}' 프로젝트를 삭제했습니다. 아래 '삭제된 프로젝트 복구'에서 되살릴 수 있습니다.`);
          notifyHqSync("project-archive");
          state.dashboard = await api("/api/v1/dashboard");
          await renderProjects();
        } finally {
          btn.disabled = false;
        }
        return;
      }
      if (btn.dataset.pjRestore) {
        const pid = btn.dataset.pjRestore;
        btn.disabled = true;
        try {
          const restored = await api(`/api/v1/projects/${encodeURIComponent(pid)}/restore`, {
            method: "POST",
            body: "{}",
          });
          showToast(`'${restored.name}' 프로젝트를 복구했습니다.`);
          notifyHqSync("project-restore");
          state.dashboard = await api("/api/v1/dashboard");
          await renderProjects();
        } finally {
          btn.disabled = false;
        }
        return;
      }
      if (btn.dataset.rosterEmp) {
        openRosterEmpModal(btn.dataset.rosterEmp);
        return;
      }
      if (btn.id === "newEmpBtn") {
        const box = document.getElementById("newEmpBox");
        if (box) {
          box.hidden = !box.hidden;
          if (!box.hidden) document.getElementById("empId").focus();
        }
        return;
      }
      if (btn.id === "seedCouncilLeadsBtn") {
        await api("/api/v1/employees/seed-council", { method: "POST", body: "{}" });
        showToast("핵심 3인(엘빈 총괄 · 리바이·한지 검수) 명부 등록 완료!");
        await renderRoster();
        return;
      }
      if (btn.id === "seedFinalRosterBtn") {
        btn.disabled = true;
        try {
          const seeded = await api("/api/v1/employees/seed-roster", { method: "POST", body: "{}" });
          showToast(`확정 23자리 편제 DB 반영 완료 (${Array.isArray(seeded) ? seeded.length : 23}자리)`);
          await renderRoster();
        } finally {
          btn.disabled = false;
        }
        return;
      }
      if (btn.dataset.rosterTab) {
        rosterState.subTab = btn.dataset.rosterTab;
        await renderRoster();
        return;
      }
      if (typeof btn.dataset.mfDays === "string") {
        rosterState.mfDays = btn.dataset.mfDays;
        await renderRoster();
        return;
      }
      if (btn.dataset.mfAnalyze) {
        btn.disabled = true;
        try {
          const daysNum = rosterState.mfDays ? Number(rosterState.mfDays) : null;
          const body = daysNum ? { days: daysNum, actor: "ceo" } : { actor: "ceo" };
          const res = await api("/api/v1/evolve/model-proposals", {
            method: "POST",
            body: JSON.stringify(body),
          });
          showToast((res && res.summary_ko) || "모델 성적 분석을 마쳤습니다.");
          await renderRoster();
        } finally {
          btn.disabled = false;
        }
        return;
      }
      if (btn.dataset.mfApproveApply) {
        const pid = btn.dataset.mfApproveApply;
        btn.disabled = true;
        try {
          const res = await api(`/api/v1/evolve/model-proposals/${encodeURIComponent(pid)}/approve-apply`, {
            method: "POST",
            body: JSON.stringify({ actor: "ceo" }),
          });
          showToast((res && res.note_ko) || "모델 교체를 승인하고 바로 반영했습니다.");
          await renderRoster();
        } finally {
          btn.disabled = false;
        }
        return;
      }
      if (btn.dataset.mfReject) {
        const pid = btn.dataset.mfReject;
        btn.disabled = true;
        try {
          await api(`/api/v1/evolve/model-proposals/${encodeURIComponent(pid)}/reject`, {
            method: "POST",
            body: JSON.stringify({ actor: "ceo" }),
          });
          showToast("모델 교체 제안을 거절했습니다.");
          await renderRoster();
        } finally {
          btn.disabled = false;
        }
        return;
      }
      if (btn.dataset.mfRollback) {
        const pid = btn.dataset.mfRollback;
        btn.disabled = true;
        try {
          const res = await api(`/api/v1/evolve/model-proposals/${encodeURIComponent(pid)}/rollback`, {
            method: "POST",
            body: JSON.stringify({ actor: "ceo" }),
          });
          showToast((res && res.note_ko) || "이전 기본 모델로 되돌렸습니다.");
          await renderRoster();
        } finally {
          btn.disabled = false;
        }
        return;
      }
      if (btn.dataset.rosterDiv) {
        rosterState.divTab = btn.dataset.rosterDiv;
        const bodyEl = document.getElementById("rosterSubBody");
        if (bodyEl) {
          bodyEl.innerHTML = rosterSeats23Html(rosterState.orgOverview, rosterState.emps);
        }
        return;
      }
      if (btn.dataset.rosterTier) {
        rosterState.tierTab = btn.dataset.rosterTier;
        const bodyEl = document.getElementById("rosterSubBody");
        if (bodyEl) {
          const projects = (state.dashboard && state.dashboard.projects) || [];
          bodyEl.innerHTML = rosterTechTiersHtml(rosterState.orgOverview, projects);
        }
        return;
      }
      if (btn.dataset.empArchive) {
        const empId = btn.dataset.empArchive;
        if (!window.confirm(`'${empId}' 직원을 명부에서 숨길까요?\n(과거 작업 기록은 그대로 남고, 아래 '숨긴 직원 복구'에서 언제든 되살릴 수 있습니다. 배정된 프로젝트 담당은 해제됩니다.)`)) {
          return;
        }
        btn.disabled = true;
        try {
          const archived = await api(`/api/v1/employees/${encodeURIComponent(empId)}/archive`, {
            method: "POST",
            body: "{}",
          });
          const modal = document.getElementById("rosterEmpModal");
          if (modal && modal.open) closeTopLayerDialog(modal);
          state.rosterOpen = "";
          showToast(`'${archived.display_name}' 직원을 숨겼습니다.`);
          await renderRoster();
        } finally {
          btn.disabled = false;
        }
        return;
      }
      if (btn.dataset.empRestore) {
        const empId = btn.dataset.empRestore;
        btn.disabled = true;
        try {
          const restored = await api(`/api/v1/employees/${encodeURIComponent(empId)}/restore`, {
            method: "POST",
            body: "{}",
          });
          showToast(`'${restored.display_name}' 직원을 복구했습니다.`);
          await renderRoster();
        } finally {
          btn.disabled = false;
        }
        return;
      }
    } catch (err) {
      showToast(err.message, true);
    }
  });

  els.viewHost.addEventListener("submit", async (e) => {
    e.preventDefault();
    const form = e.target;
    try {
      if (form.id === "pjCreateForm") {
        const fd = new FormData(form);
        const objective = String(fd.get("objective") || "").trim();
        const btn = form.querySelector('button[type="submit"]');
        if (btn) btn.disabled = true;
        try {
          const p = await api("/api/v1/projects", {
            method: "POST",
            body: JSON.stringify({
              name: String(fd.get("name") || "").trim(),
              objective,
              summary: objective,
              repository_root: String(fd.get("repository_root") || "").trim(),
            }),
          });
          showToast(`'${p.name}' 프로젝트를 등록했습니다. 아래에서 지켜야 할 것 등을 적어 주세요.`);
          notifyHqSync("project-create");
          pj.open = p.id;
          state.dashboard = await api("/api/v1/dashboard");
          await renderProjects();
        } finally {
          if (btn) btn.disabled = false;
        }
        return;
      }
      if (form.dataset.pjForm) {
        const btn = form.querySelector('button[type="submit"]')
          || (form.id ? document.querySelector(`button[type="submit"][form="${form.id}"]`) : null);
        if (btn) btn.disabled = true;
        try {
          await pjSave(form);
        } finally {
          if (btn) btn.disabled = false;
        }
        return;
      }
      if (form.id === "createEmployeeForm") {
        const rawModel = document.getElementById("empModel").value;
        const resolvedModel = rawModel === "__custom__"
          ? document.getElementById("empModelCustom").value.trim()
          : rawModel.trim();
        await api("/api/v1/employees", {
          method: "POST",
          body: JSON.stringify({
            employee_id: document.getElementById("empId").value.trim(),
            display_name: document.getElementById("empName").value.trim(),
            default_provider: document.getElementById("empProvider").value,
            default_model_id: resolvedModel,
            default_reasoning_effort: document.getElementById("empReason").value,
            capabilities: csvList(document.getElementById("empCaps").value),
            availability: "available",
          }),
        });
        showToast("새 직원 등록 완료!");
        await renderRoster();
        return;
      }
      if (form.classList.contains("emp-update-form")) {
        state.rosterOpen = form.dataset.empId;
        const empId = form.dataset.empId;
        const fd = new FormData(form);
        const selModel = String(fd.get("default_model_id") || "").trim();
        const customModel = String(fd.get("custom_model_id") || "").trim();
        const finalModel = selModel === "__custom__" ? customModel : selModel;
        if (!finalModel) {
          showToast("모델 ID를 입력해 주세요.", true);
          return;
        }
        const submitBtn = form.querySelector('button[type="submit"]');
        if (submitBtn) submitBtn.disabled = true;
        try {
          await api(`/api/v1/employees/${encodeURIComponent(empId)}/update`, {
            method: "POST",
            body: JSON.stringify({
              default_provider: fd.get("default_provider"),
              default_model_id: finalModel,
              default_reasoning_effort: fd.get("default_reasoning_effort"),
              availability: fd.get("availability"),
              actor: "operator",
            }),
          });
          showToast(`직원 ${empId} 모델(${fd.get("default_provider")} / ${finalModel}) 변경 완료!`);
          await renderRoster();
        } finally {
          if (submitBtn) submitBtn.disabled = false;
        }
        return;
      }
      if (form.classList.contains("lead-model-form")) {
        const empId = form.dataset.empId;
        const fd = new FormData(form);
        const selModel = String(fd.get("default_model_id") || "").trim();
        const finalModel = selModel === "__custom__" ? String(fd.get("custom_model_id") || "").trim() : selModel;
        if (!finalModel) {
          showToast("모델을 골라 주세요.", true);
          return;
        }
        await api(`/api/v1/employees/${encodeURIComponent(empId)}/update`, {
          method: "POST",
          body: JSON.stringify({
            default_provider: fd.get("default_provider"),
            default_model_id: finalModel,
            default_reasoning_effort: fd.get("default_reasoning_effort"),
            actor: "ceo",
          }),
        });
        showToast(`${stName(empId)}의 모델을 바꿨습니다. 다음 일부터 적용됩니다.`);
        await renderSettings();
        return;
      }
    } catch (err) {
      showToast(err.message, true);
    }
  });

  // =====================================================================
  // 병단 마을 · 벽외 전장 스테이지
  //   대기 = 마을(village), 작업 중 = 전장(battle).
  //   읽기 API와 작업 등록(POST tasks)만 사용한다. 실행(execute)은 호출하지 않는다.
  // =====================================================================
  const ST_POLL_MS = 3000;
  const ST_RUN_WORKING = ["queued", "running"];
  const ST_RUN_DONE = ["ready_for_human_merge", "merged", "completed", "reverted", "rejected"];
  const ST_ACK_KEY = "v2_stage_acked_jobs";
  // 마을 길 지도 (배경 bg-village.webp 조사병단 옛 고성 안뜰 기준, 단위 %). 0번이 성문 밖 원정 출정 길.
  const ST_NODES = [
    { x: 50.0, y: 12.5 }, // 0 성문 밖 출정 숲길 (성문 아치 통과 지점)
    { x: 50.0, y: 24.5 }, // 1 성문 입구 안뜰 돌길
    { x: 50.0, y: 36.5 }, // 2 안뜰 북쪽 중심 돌길 (성문과 원탁 사이 넓은 통로)
    { x: 50.0, y: 52.0, plaza: true }, // 3 중앙 원탁 중심
    { x: 36.5, y: 52.0 }, // 4 원탁 서쪽 돌길
    { x: 63.5, y: 52.0 }, // 5 원탁 동쪽 돌길
    { x: 50.0, y: 69.0 }, // 6 원탁 남쪽 안뜰 돌길
    { x: 37.5, y: 34.0 }, // 7 훈련장·성문 사이 북서 돌길
    { x: 66.0, y: 38.0 }, // 8 게시판·연구 천막 사이 북동 돌길
    { x: 45.5, y: 81.5 }, // 9 우물 동쪽 남쪽 안뜰
    { x: 25.5, y: 63.0 }, // 10 야외 식탁 북쪽 남서 마당
    { x: 55.5, y: 81.5 }, // 11 모닥불 서쪽 남쪽 안뜰
    { x: 74.5, y: 82.0 }, // 12 홍차 탁자 아래 남동 마당
    { x: 74.5, y: 53.0 }, // 13 연구 천막·홍차 탁자 사이 동쪽 돌길
    { x: 22.5, y: 49.0 }, // 14 훈련장·대장간 사이 서쪽 마당
    { x: 40.5, y: 42.5 }, // 15 원탁 북서 둘레 돌길
    { x: 59.5, y: 42.5 }, // 16 원탁 북동 둘레 돌길
    { x: 37.5, y: 67.5 }, // 17 원탁 남서·식탁 사이 돌길
    { x: 64.5, y: 67.5 }, // 18 원탁 남동·홍차 탁자 사이 돌길
    { x: 17.5, y: 85.0 }, // 19 식당 앞 서남 안뜰
    { x: 83.5, y: 82.5 }, // 20 숙소 가로등 앞 동남 안뜰
  ];
  // 대원마다 정해진 자기 자리. 평소에는 여기 머물고, 가끔 산책만 다녀온다. n = 가까운 길 지점.
  // 움직임 규칙(자기 자리·한두 걸음 옮기기·산책·마주치면 인사)은 agent-village 의 주민 움직임을 옮긴 것이다.
  //   https://github.com/kangCCCC/agent-village (MIT License, Copyright (c) 2026 강C)
  // 위아래 줄이 겹쳐 이름표를 가리지 않게 좌우로 엇갈려 놓았다.
  // 대원별 자리. 중앙 지휘석에는 1인 총괄(엘빈)만 앉고, 리바이·한지를 포함한 모든 대원은 안뜰 구역(성문·훈련장·연구 천막·식탁·홍차 탁자·우물·모닥불)에 배치되어 자유 산책·역할 출격한다.
  const ST_TABLE_CHAIRS = new Set(["elvin"]);
  const ST_NO_SLEEP = new Set(["elvin", "levi", "hange", "mikasa", "miche", "annie", "petra", "eld", "moblit", "marlo", "zeke", "yelena", "nile"]);
  const ST_SLEEPY = new Set(["sasha", "connie", "jean", "reiner", "pieck", "hitch", "kenny"]);
  const ST_CHAT_LINES = {
    levi: [
      "홍차 식기 전에 끝내라.",
      "먼지 한 톨도 남기지 마라.",
      "어이, 청소 덜 된 구석이 보이는데?",
      "후회하지 않을 쪽을 직접 골라라.",
      "창틀 먼지부터 닦아. 기본이 안 돼 있군.",
      "쓸데없는 말 줄이고 손부터 움직여.",
      "차 잎은 역시 향이 살아 있어야지.",
      "살아 돌아와라. 그게 네 임무다.",
      "빈틈투성이군. 칼날 점검 다시 해.",
      "청소는 전투만큼이나 철저해야 한다.",
    ],
    hange: [
      "새 거인 실험 기록 봤어?!",
      "오늘 실험 재료 상태가 아주 좋아!",
      "소니랑 빈이 보고 싶네… 흑흑!",
      "모르는 건 직접 알아내면 되잖아!",
      "잠깐! 기가 막힌 가설이 떠올랐어!",
      "거인은 빛이 없으면 왜 얌전해질까?",
      "이 데이터, 밤새서라도 분석해야겠어!",
      "신형 입체기동 개량안 구경할래?",
      "오오, 이 구조 진짜 경이롭지 않아?!",
      "탐구를 멈추면 조사병단이 아니지!",
    ],
    elvin: [
      "출정 준비 이상 없나.",
      "전원 위치에서 대기하라.",
      "무엇이 보이는가? 적이 누구라 생각하지?",
      "포기하지 않는 한, 아직 끝난 게 아니다.",
      "인류는 한 걸음씩 진실에 가까워지고 있다.",
      "이 한 수로 판세를 뒤집어야 한다.",
      "장거리 색적 진형, 간격 유지하라.",
      "병사들의 노고를 헛되이 하지 마라.",
      "승산은 계산 끝났다. 남은 건 결단뿐.",
      "벽 밖의 진실을 반드시 이 눈으로 본다.",
    ],
    mikasa: [
      "머플러가 따뜻해… 장비 점검 완료.",
      "언제든 출격할 준비는 돼 있어.",
      "이 세상은 잔혹해… 그래도 아름다워.",
      "싸우지 않으면 이길 수 없어.",
      "에렌, 무리하지 마. 내가 곁에 있어.",
      "칼날 상태 이상 무. 바로 벨 수 있어.",
      "소중한 사람은 내가 반드시 지켜.",
      "가스 잔량 충분해. 언제든 괜찮아.",
      "조금이라도 이상하면 바로 말해 줘.",
    ],
    eren: [
      "오늘 원정도 반드시 해낸다!",
      "성벽 너머로 나아가자!",
      "구축해 주겠어! 한 마리도 남김없이!",
      "싸워라! 이기지 않으면 살아남을 수 없어!",
      "이 세상에 태어났으니 자유를 찾겠어!",
      "멈추지 않아. 계속 앞으로 나아간다!",
      "가축처럼 벽 안에 갇혀 살 순 없어!",
      "아르민, 언젠가 꼭 바다를 보러 가자.",
      "가스도 칼날도 가득 찼어. 출격만 남았어!",
    ],
    armin: [
      "벽외 지도를 다시 대조해 봤어.",
      "이 경로가 훨씬 안전할 거야.",
      "불의 물, 얼음의 대지… 바다를 보고 싶어.",
      "무언가를 버릴 각오가 없으면 못 바꿔.",
      "잠깐, 이 조건이면 다른 해석도 가능해!",
      "힘이 약해도 머리를 쓰면 길은 열려.",
      "신호탄 색깔 규칙, 다시 정리해 뒀어.",
      "모두가 무사히 돌아올 작전을 짜야 해.",
      "대화할 수 있는 길도 끝까지 찾아봐야지.",
    ],
    sasha: [
      "장교님 창고에서 빌려온 고기예요… 헤헤!",
      "고기다!! 이 뼈다귀 고기 최고예요!",
      "방금 삶은 감자가 식으면 아깝잖아요!",
      "반으로 쪼개 드릴까요? (작은 쪽으로…)",
      "오늘 저녁 배급은 혹시 고기인가요?",
      "멀리서 발소리가 들려요! 제 귀는 정확해요.",
      "숲속 사냥감 냄새가 나는 것 같은데요?!",
      "배고프면 힘 못 써요! 일단 먹고 보죠!",
      "영토 되찾으면 소랑 양부터 키울 거예요!",
    ],
    connie: [
      "이 구역 순찰은 코니 님께 맡겨!",
      "내 입체기동 장치 손질 끝!",
      "나 방금 좀 멋있지 않았냐?!",
      "어려운 건 모르겠지만, 일단 나도 낀다!",
      "엄마한테 자랑스러운 병사가 돼야지.",
      "사샤 녀석, 또 창고 쪽 기웃거리네!",
      "기동성만큼은 나도 절대 안 밀린다고!",
      "야, 오늘 저녁 메뉴 뭔지 아는 사람?",
    ],
    jean: [
      "출정 명부 점검 이상 무!",
      "내 지휘 실력을 보여 주지!",
      "난 천재가 아니야. 그래서 더 냉정해야지.",
      "마르코… 네가 본 대로 제대로 해낼게.",
      "에렌 녀석, 또 혼자 튀어나가진 않겠지?",
      "눈 질끈 감고서라도 끝까지 책임진다.",
      "헌병단 갔으면 편했을 텐데… 뭐, 상관없어.",
      "신호탄 놓치지 마! 대열 흐트러지면 끝이야.",
      "불평은 끝나고 해. 지금은 임무부터다.",
    ],
    petra: [
      "따뜻한 홍차 한잔 드세요.",
      "리바이반 출격 준비 완료입니다.",
      "우리를 믿어 줘. 틀리지 않았어.",
      "병장님 찻잎, 새로 우려 두었어요.",
      "오르오, 또 혀 깨물기 전에 조심해!",
      "모두와 함께라면 원정도 두렵지 않아요.",
      "장비 끈은 출발 전에 한 번 더 확인해요.",
      "신병들도 금방 잘 적응할 거예요.",
    ],
    oluo: [
      "흥, 병장님처럼 홍차를— 컥!(혀 깨묾)",
      "신병 녀석들, 나를 본받으라고!",
      "거인 토벌 39마리! 이 경력 안 보이냐?",
      "리바이반 에이스한텐 껌이지— 앗!",
      "병장님 눈빛, 지금 완벽히 따라 했지?",
      "흥, 기어오르지 마라 신병. 기본부터 배워.",
      "말 위에서 떠들지 말라고? 난 베테랑— 컥!",
      "리바이반 이름에 먹칠할 순 없지.",
    ],
    eld: [
      "작전 구역 지형 확인해 뒀어.",
      "바람 방향이 아주 괜찮군.",
      "오르오, 입 다물고 경계나 서라.",
      "리바이반의 강점은 빈틈없는 연계다.",
      "퇴로와 합류 지점은 미리 외워 둬.",
      "흥분하면 시야가 좁아져. 침착하게 가자.",
      "장비 끝났으면 신호탄 수량도 확인해.",
      "병장님 부재 중에도 규율은 그대로다.",
    ],
    moblit: [
      "연구 일지 정리가 끝이 없군…",
      "스케치북 여분을 더 챙겨야겠어!",
      "분대장님! 그렇게 다가가면 정말 죽습니다!",
      "제발 실험체 앞에서 눈 좀 붙이세요…",
      "한지 분대장님, 안전거리! 안전거리요!",
      "오늘도 무사히 기록을 마쳐야 할 텐데…",
      "잉크가 또 동났네. 창고에서 받아 와야지.",
      "분대장님 곁을 지키는 게 제 임무니까요.",
    ],
    miche: [
      "…킁. 이상 냄새 없음. 평온하군.",
      "성문 바깥 동향 이상 무.",
      "포기했을 때야말로 진짜 패배하는 거다.",
      "싸우고 있는 동안엔 아직 끝난 게 아니야.",
      "…킁. 신병 냄새가 좀 섞여 있군.",
      "바람이 북쪽으로 바뀌었다. 시야 확보해.",
      "말수는 적어도 감각은 거짓말 안 해.",
      "성벽 밖 기척은 내가 제일 먼저 알아챈다.",
    ],
    ymir: [
      "오늘 날씨는 꽤 쓸만하네.",
      "방해하는 녀석은 안 봐준다.",
      "허리 꼿꼿이 펴고 네 인생을 살아.",
      "남 눈치 보며 사는 건 딱 질색이야.",
      "내게 제일 소중한 건 나지. 뭐, 예외 빼고.",
      "히스토리아, 무리하면 내가 가만 안 둬.",
      "착한 척하는 애들은 영 못 미덥단 말이지.",
      "살아남는 게 최고의 복수야. 기억해 둬.",
    ],
    historia: [
      "다들 무사히 돌아오면 좋겠어.",
      "꽃이 예쁘게 피었네!",
      "이제 난 내가 하고 싶은 대로 살 거야.",
      "누가 뭐래도 난 모두의 편이야!",
      "유미르, 무슨 일이 있어도 난 네 편이야.",
      "착한 아이 척은 끝났어. 당당히 해낼 거야.",
      "다친 대원은 없는지 천막 둘러봐야지.",
      "약한 사람도 웃을 수 있게 만들 거야.",
    ],
    annie: [
      "…내 구역 점검은 끝났어.",
      "소란스러운 건 질색이야.",
      "흐름에 휩쓸리는 건 싫지만… 어쩔 수 없지.",
      "대인 격투 자세가 다들 엉성하네.",
      "난 약한 인간이야. 괜한 기대는 마.",
      "쓸데없는 말 걸지 마. 쉬고 싶으니까.",
      "도넛… 아니, 아무것도 아니야.",
      "약속은 지켜야 해. 어떤 대가를 치르든.",
    ],
    reiner: [
      "무거운 보급품은 나한테 맡겨!",
      "든든하게 쉬어 두자고.",
      "동료가 쓰러지면 내가 업고서라도 돌아간다.",
      "결정하자. 여기서 우리가 해야 할 일을!",
      "병사로서 끝까지 책임을 다해야지.",
      "히스토리아… 아니, 크리스타, 결혼… 읍!",
      "베르톨트, 장비 끈 풀린 데 없지?",
      "기운 내! 큰형님이 버티고 있잖아.",
    ],
    bertholdt: [
      "보급 상자 수량 다 맞췄어…",
      "오늘 바람이 꽤 시원하네.",
      "라이너, 너무 무리하지 마…",
      "내 잠버릇으로 날씨 점칠 수 있대…",
      "누군가… 우리를 알아봐 줬으면 좋겠어.",
      "조용히 내 할 일부터 끝내 놓을게.",
      "큰 소리는 좀 부담스럽네… 차분히 하자.",
      "필요한 보급품 있으면 언제든 말해 줘.",
    ],
    pieck: [
      "오하이요~ 시장 동향부터 천천히 훑어볼까.",
      "오래 버티며 지켜보면 빈틈은 꼭 보이거든.",
      "잠깐만 엎드려 쉬어도 되지? 정보는 다 정리했어.",
      "경쟁사 움직임이 묘하게 바뀌었네… 흥미로워.",
      "급하게 쫓아가기보다 흐름을 읽는 게 먼저야.",
      "차력처럼 끈질기게 파고들면 답은 꼭 나와.",
    ],
    onyankopon: [
      "비행선 정비하듯 서버도 한 번씩 점검해야지!",
      "항로 이상 무! 언제든 이륙할 준비 됐습니다.",
      "새로운 기술은 쓸 줄 아는 사람이 많아져야 빛나지.",
      "터널이랑 백업까지 깔끔하게 돌아가고 있군.",
      "엔진 소리가 좋네. 오늘 운영도 순항이야!",
      "어려운 장비일수록 기본 원리부터 차근차근 보자고.",
    ],
    zeke: [
      "몇 수 앞을 내다보면 최적의 수가 보이지.",
      "감정은 빼고 구조와 로드맵부터 냉정하게 짜 보자.",
      "완벽한 계획이란 변수를 미리 품은 계획을 말하지.",
      "안경 좀 닦고… 다음 단계 명세서를 정리해 볼까.",
      "흥미로운 과제군. 판 전체를 다시 그려 보지.",
      "불필요한 낭비는 없애고 핵심만 정확히 찌른다.",
    ],
    pixis: [
      "허허, 오늘도 술 한 잔 전에 루틴부터 끝내세!",
      "성벽 안이 평온해야 바깥 원정도 힘이 나는 법이지.",
      "유연하게 생각하세나. 길은 언제나 하나가 아니야.",
      "정기 브리핑 시각이 다가오는군. 빠짐없이 챙기세.",
      "좋은 전략은 결국 사람을 편하게 만드는 것이지.",
      "허허, 젊은 친구들이 아주 활기차서 보기 좋구먼!",
    ],
    hitch: [
      "요즘 스레드랑 커뮤니티에서 이 얘기로 난리던데?",
      "아~ 굳이 힘들게 일해야 해? 요령껏 터뜨려야지!",
      "사람들 반응이 제일 빠른 시간대를 내가 딱 알거든.",
      "소문 퍼지는 속도는 내가 누구보다 빠르지!",
      "애니는 아직도 말수가 없네… 내가 대신 떠들어 줄게.",
      "트렌드 놓치면 손해야. 지금 바로 훅 뽑아 볼까?",
    ],
    marlo: [
      "규정 위반과 허점은 단 하나도 용납 못 합니다!",
      "보안 점검은 귀찮아도 매번 원칙대로 해야 합니다.",
      "비밀값이 로그에 새지 않았는지 끝까지 확인했습니다.",
      "올바른 기준을 지키는 게 결국 모두를 지키는 길입니다.",
      "바가지머리라고 놀리지 마세요! 단정해서 좋은 겁니다!",
      "감사 체크리스트, 1번부터 끝까지 다시 대조하겠습니다.",
    ],
    falco: [
      "제가 끝까지 책임지고 잘 전달해 드리겠습니다!",
      "작은 불만 하나도 놓치지 않고 꼼꼼히 챙겨 둘게요.",
      "한 번 온 분들이 다시 찾아오게 만드는 게 제 목표예요.",
      "아직 배울 게 많지만 성실함만큼은 자신 있습니다!",
      "어려운 일 있으면 저도 바로 달려가서 도울게요!",
      "오늘도 무사히 끝내서 다행이에요. 다음 것도 힘낼게요!",
    ],
    kenny: [
      "헤헤, 뭐에 취해서 사는지는 각자 나름이지.",
      "야 꼬맹이, 모자 각도 좀 보라고. 기가 막히지 않냐?",
      "재밌는 판이 벌어지면 언제든 날 불러라.",
      "이 바닥에선 눈치 빠른 놈이 끝까지 살아남는 법이야.",
      "예비 대원이라고 방심하면 큰코다친다, 헤헤.",
      "새 역할이 열리면 제일 폼 나는 걸로 하나 챙겨야지.",
    ],
    porco: [
      "흥, 라이너보단 내가 훨씬 빠르고 깔끔하게 끝내지.",
      "대기만 하긴 좀이 쑤시는데… 빨리 출격시켜 줘!",
      "내 돌파 속도 못 따라올 걸? 언제든 불러만 줘.",
      "턱 거인의 기동력이 어떤 건지 제대로 보여 주지.",
      "새 임무 생기면 제일 먼저 나한테 맡기라고!",
      "어이, 빈자리 나면 내가 바로 앞장선다.",
    ],
    yelena: [
      "위대한 계획의 조각들이 차분히 맞춰지고 있군요.",
      "조용히 지켜보고 있습니다. 때가 오면 움직이죠.",
      "세부 수치 하나까지 흐트러짐 없이 준비해 두었습니다.",
      "지크 님의 로드맵… 아니, 대표님의 비전이 훌륭하군요.",
      "필요한 순간이 오면 가장 정확한 자리에 서겠습니다.",
      "흥미로운 움직임이네요. 모두 기록해 두겠습니다.",
    ],
    floch: [
      "끝까지 해낼 각오가 없으면 시작도 하지 마라!",
      "우리가 지켜야 할 기준은 절대 타협하지 않는다.",
      "예비 전력도 언제든 실전에 투입될 수 있게 준비해 둬야지.",
      "약한 소리 할 시간 없다. 결과로 증명하는 거다!",
      "새 전선이 열리면 내가 앞장서서 밀어붙이겠다.",
      "전원 긴장 늦추지 마라. 언제든 출격이다!",
    ],
    nile: [
      "질서와 원칙이 서야 조직이 오래가는 법이지.",
      "가족들 생각해서라도 무리한 도박은 피해야 해.",
      "필요한 자리가 생기면 언제든 묵직하게 맡아 주지.",
      "조사병단 방식도 막상 같이 해 보니 나쁘지 않군.",
      "규율과 안전 점검, 예비 대원일 때도 소홀히 않겠다.",
      "차분하게 상황을 정리하면 못 풀 문제는 없어.",
    ],
  };
  const ST_DEPLOY_LINES = {
    sasha: ["고기 먹고 힘내서 출정합니다!!", "감자 힘으로 다녀오겠습니다!!", "사냥감 잡듯 깔끔히 끝내고 올게요!"],
    mikasa: ["내가 처리하겠어. 출정합니다!", "금방 끝내고 돌아올게.", "맡겨 줘. 빈틈없이 정리하겠어."],
    eren: ["한 마리도 남기지 않겠어! 출정!!", "지금 당장 구축하고 오겠어!!", "앞으로 나아간다! 출격!!"],
    armin: ["작전 경로대로 움직이겠습니다!", "계산대로 돌파하고 돌아올게요!", "최적 경로로 바로 다녀오겠습니다!"],
    levi: ["지체 없이 정리하고 오지.", "먼지 하나 없이 치우고 온다.", "홍차 식기 전에 끝내 주지."],
    hange: ["거인 연구… 아니 토벌하러 다녀올게!", "현장 데이터까지 싹 챙겨 올게!!", "좋아, 직접 확인해 보자고! 출격!"],
    jean: ["내 지휘를 똑똑히 봐 두라고! 출정!", "책임지고 끝내고 돌아온다!", "대열 맞춰! 지금 출격한다!"],
    connie: ["천재 코니 님 출격합니다!!", "기동력으로 쓸어버리고 올게!!", "내 활약, 기대해도 좋다고!!"],
    reiner: ["돌파구는 내가 연다! 출정!", "나만 믿어! 깔끔히 밀고 온다!", "임무 완수하고 돌아오겠다!"],
    bertholdt: ["최선을 다하고 오겠습니다!", "조용히, 확실하게 끝내고 올게…", "알겠어… 바로 출발할게."],
    annie: ["…빠르게 끝내고 올게.", "귀찮으니 한 번에 정리하지.", "…알았어. 다녀올게."],
    miche: ["냄새를 추적한다. 출정!", "…킁. 표적 확인. 나간다.", "포기란 없다. 다녀오지."],
    petra: ["리바이반, 다녀오겠습니다!", "믿고 맡겨 주세요! 출정합니다!", "무사히 완수하고 돌아올게요!"],
    oluo: ["내 활약을 기대하라고! 출정!", "베테랑의 품격을 보여 주지— 앗!", "금방 해치우고 온다! 출격!"],
    eld: ["작전대로 신속히 복귀하겠다.", "지형 파악 완료. 출정한다.", "빈틈없이 처리하고 돌아오지."],
    moblit: ["기록 도구 챙겨서 출정합니다!", "현장 안전부터 확인하고 올게요!", "빠짐없이 기록해 돌아오겠습니다!"],
    ymir: ["금방 해치우고 돌아오지!", "흥, 귀찮게 굴면 봐주지 않아.", "얼른 끝내고 돌아올게."],
    historia: ["모두를 위해 다녀오겠습니다!", "당당하게 해내고 돌아올게요!", "걱정 마세요! 다녀오겠습니다!"],
    pieck: ["정보부터 정확히 훑고 올게. 출격~", "차분하게 끝까지 추적해서 돌아올게!", "내 판단대로 움직여 볼게. 다녀올게!"],
    onyankopon: ["엔진 점화 완료! 바로 이륙합니다!", "현장 인프라까지 깔끔히 챙기고 돌아오지!", "순항 고도로 돌파하고 오겠습니다!"],
    zeke: ["계산대로 끝내고 오지. 출격한다.", "완벽한 수로 정리하고 돌아오겠다.", "판세를 뒤집고 돌아오지. 다녀온다."],
    pixis: ["허허, 노병의 솜씨를 한 번 보여 주세! 출격!", "깔끔히 매듭짓고 한잔하러 돌아오겠네!", "작전대로 유연하게 돌파하고 오지!"],
    hitch: ["어머, 나까지 출동이야? 금방 끝내고 올게!", "화끈하게 터뜨리고 돌아올 테니 기다려!", "귀찮지만 완벽하게 해치우고 올게~"],
    marlo: ["원칙대로 한 치의 오차 없이 완수하겠습니다!", "보안 허점은 전부 막고 돌아오겠습니다! 출정!", "정의롭게 깔끔히 처리하고 복귀하겠습니다!"],
    falco: ["저도 해낼 수 있습니다! 다녀오겠습니다!", "끝까지 포기하지 않고 완수해서 돌아올게요!", "믿고 맡겨 주셔서 감사합니다! 출격합니다!"],
    kenny: ["헤헤, 간만에 몸 좀 풀어 볼까! 출격이다!", "모자 꽉 눌러쓰고 싹 쓸고 오지!", "재밌겠는데? 금방 정리하고 돌아온다!"],
    porco: ["기다렸다고! 제일 빠르게 해치우고 온다!", "내 속도 똑똑히 봐 둬! 출격!!", "한 번에 물어뜯듯 깔끔히 끝내고 오지!"],
    yelena: ["계획대로 한 치의 오차 없이 수행하겠습니다.", "차분히 임무를 완수하고 복귀하겠습니다.", "준비된 시나리오대로 진행하죠. 출격합니다."],
    floch: ["반드시 완수하고 돌아온다! 출격!!", "타협 없이 끝장을 보고 복귀하겠다!", "우리가 해낼 차례다! 전진!!"],
    nile: ["원칙대로 침착하게 정리하고 돌아오지.", "안전하게 임무를 완수하고 복귀하겠다.", "질서 있게 마무리 짓고 돌아오겠다. 출격!"],
  };
  // 원탁 회의(엘빈·리바이·한지): 개시 선언은 작업당 1회만, 이후엔 캐릭터별 다채로운 회의 티키타카
  const ST_COUNCIL_OPEN_LINES = [
    (t) => `「${t}」 작전 회의를 개시한다.`,
    (t) => `「${t}」 검토에 들어간다. 집중하라.`,
    (t) => `「${t}」 브리핑을 시작하지.`,
    (t) => `「${t}」 전원, 의견을 모아라.`,
    (t) => `「${t}」 지금부터 작전을 짠다.`,
  ];
  const ST_COUNCIL_LINES = {
    elvin: [
      ["핵심 목표부터 좁히고 우선순위를 정한다.", "전략"],
      ["보이지 않는 변수가 남아 있다. 더 파고들어라.", "추적"],
      ["가장 큰 돌파구가 어디인지 냉정하게 보자.", "판단"],
      ["무엇을 얻고 무엇을 지킬지 선을 그어라.", "결단"],
      ["근거 없는 추측은 버려라. 사실만 올린다.", "검토"],
      ["대원 배치와 퇴로까지 계산에 넣어 두지.", "작전"],
      ["적의 다음 수까지 읽어야 승산이 생긴다.", "예측"],
      ["확신이 설 때까지 질문하는 걸 멈추지 마라.", "진실"],
      ["좋아, 윤곽이 잡혔다. 마지막 조건만 다듬자.", "정리"],
      ["대표님께 올릴 보고는 군더더기 없이 정리한다.", "보고"],
    ],
    levi: [
      ["실패 지점과 위험 요소부터 철저히 짚어라.", "위험"],
      ["지저분한 우회로는 빼. 깔끔하게 끝낸다.", "정리"],
      ["후회하지 않을 선택인지 한 번 더 따져 봐.", "선택"],
      ["헛수고할 시간 없다. 최단 경로로 쳐내자.", "효율"],
      ["예외 터지면 누가 수습할지부터 정해 둬.", "대비"],
      ["군더더기는 다 쳐내. 본질만 남기면 된다.", "핵심"],
      ["실전은 계획대로 안 흘러가. 퇴로부터 확보해.", "퇴로"],
      ["괜히 판 키우지 마. 확실한 범위만 건드려라.", "통제"],
      ["홍차 식기 전에 결론 내자. 뜸 들이지 마.", "신속"],
      ["네 판단을 믿어. 단, 빈틈은 용납 못 한다.", "검수"],
    ],
    hange: [
      ["좋은 돌파구가 떠올랐어! 검증 조건 넣고 가자.", "연구"],
      ["오, 이 구조 재밌는데? 반대로 접근해 볼까?", "발상"],
      ["모르는 건 직접 확인해 보면 돼! 가설 세우자.", "가설"],
      ["잠깐, 여기 숨은 단서가 하나 더 있는 것 같아!", "발견"],
      ["실패 케이스도 귀한 데이터야. 빠짐없이 적자.", "기록"],
      ["리바이 말도 맞지만, 이 방법도 시험해 봐야 해!", "실험"],
      ["전체 그림이 연결되기 시작했어! 조금만 더!", "통찰"],
      ["예상 밖 변수가 돌파구가 될 수도 있잖아?", "탐구"],
      ["테스트 기준만 딱 세워 두면 훨씬 안전할 거야!", "검증"],
      ["엘빈, 이 각도로 자르면 훨씬 깔끔히 풀릴걸?", "제안"],
    ],
  };
  const ST_BANTER_SKITS = [
    // 코니 ↔ 사샤
    { id: "connie-sasha-1", a: "connie", toA: "사샤", lineA: "야 사샤. 그 뼈다귀 고기 나도 한 입만.", b: "sasha", toB: "코니", lineB: "장교님 창고 특식이에요. 절대 안 돼요.", pop: "보급", dist: 145 },
    { id: "connie-sasha-2", a: "sasha", toA: "코니", lineA: "코니, 방금 삶은 감자 반 쪼개 드릴까요?", b: "connie", toB: "사샤", lineB: "야, 그게 어떻게 반이야! 꼬다리잖아!", pop: "감자", dist: 145 },
    { id: "connie-sasha-3", a: "connie", toA: "사샤", lineA: "사샤, 우리 둘이 104기 천재 콤비 맞지?", b: "sasha", toB: "코니", lineB: "그럼요! 배고픈 천재들이죠!", pop: "단짝", dist: 145 },
    // 오르오 ↔ 페트라
    { id: "oluo-petra-1", a: "oluo", toA: "", lineA: "흥, 병장님처럼 우아하게 홍차를— 컥!(혀 깨묾)", b: "petra", toB: "오르오", lineB: "오르오, 제발 병장님 흉내 좀 그만 내.", pop: "홍차", dist: 130 },
    { id: "oluo-petra-2", a: "oluo", toA: "페트라", lineA: "내 토벌 실적 39마리! 무시하지 말라고!", b: "petra", toB: "오르오", lineB: "혀 안 깨물고 말하는 게 먼저야, 오르오.", pop: "실수", dist: 130 },
    { id: "oluo-petra-3", a: "oluo", toA: "페트라", lineA: "병장님처럼 찻잔 위를 잡아야 품격이—", b: "petra", toB: "오르오", lineB: "뜨거우니까 그냥 손잡이 잡아!", pop: "홍차", dist: 130 },
    // 엘드 ↔ 오르오
    { id: "eld-oluo-1", a: "eld", toA: "오르오", lineA: "오르오, 허세 좀 그만 부리고 경계 서라.", b: "oluo", toB: "엘드", lineB: "흥, 베테랑의 여유를 모르는군— 컥!", pop: "경계", dist: 150 },
    // 베르톨트 ↔ 라이너
    { id: "bert-reiner-1", a: "bertholdt", toA: "라이너", lineA: "라이너, 보급 상자 이쪽에 두면 될까?", b: "reiner", toB: "베르톨트", lineB: "오, 완벽해. 나머진 내가 옮길게.", pop: "보급", dist: 130 },
    { id: "bert-reiner-2", a: "reiner", toA: "베르톨트", lineA: "어젯밤 잠버릇 보니까 오늘 날씨 맑겠네.", b: "bertholdt", toB: "라이너", lineB: "내 잠버릇으로 날씨 좀 그만 점쳐, 라이너…", pop: "예보", dist: 130 },
    { id: "bert-reiner-3", a: "bertholdt", toA: "라이너", lineA: "라이너, 무거운 건 나도 같이 들게.", b: "reiner", toB: "베르톨트", lineB: "괜찮아! 이런 건 큰형님이 한 번에 든다.", pop: "보급", dist: 130 },
    // 유미르 ↔ 히스토리아
    { id: "ymir-hist-1", a: "ymir", toA: "히스토리아", lineA: "히스토리아, 남 챙기느라 또 무리하지 마.", b: "historia", toB: "유미르", lineB: "이제 내 맘대로 살 거야. 걱정 마, 유미르.", pop: "다짐", dist: 145 },
    { id: "ymir-hist-2", a: "historia", toA: "유미르", lineA: "유미르, 무슨 일이 있어도 난 네 편이야.", b: "ymir", toB: "히스토리아", lineB: "흥… 그런 말 쉽게 하는 거 아니다, 바보야.", pop: "약속", dist: 145 },
    // 장 ↔ 미케 / 엘드
    { id: "jean-miche-1", a: "jean", toA: "미케", lineA: "미케 분대장님, 성문 밖 이상 없습니까?", b: "miche", toB: "장", lineB: "…킁. 바람 냄새 깨끗해. 이상 무.", pop: "감지", dist: 220 },
    { id: "jean-eld-1", a: "jean", toA: "엘드", lineA: "엘드 선배, 진형 간격 이 정도면 되겠죠?", b: "eld", toB: "장", lineB: "좋아, 장. 지휘 감각이 제법 늘었군.", pop: "지휘", dist: 150 },
    // 페트라 ↔ 애니 / 라이너 ↔ 애니
    { id: "petra-annie-1", a: "petra", toA: "애니", lineA: "애니, 따뜻한 홍차 한잔할래?", b: "annie", toB: "페트라", lineB: "…사양할게. 조용히 있는 게 편해.", pop: "휴식", dist: 130 },
    { id: "reiner-annie-1", a: "reiner", toA: "애니", lineA: "애니, 대인 격투 시범 한 번만 보여 줘.", b: "annie", toB: "라이너", lineB: "…귀찮아. 진심으로 맞으면 아프다고.", pop: "훈련", dist: 145 },
    // 사샤 ↔ 에렌 / 베르톨트 ↔ 미카사
    { id: "sasha-eren-1", a: "sasha", toA: "에렌", lineA: "에렌! 영토 되찾으면 진짜 고기 먹나요?", b: "eren", toB: "사샤", lineB: "당연하지! 실컷 먹게 해 줄게, 사샤!", pop: "약속", dist: 155 },
    { id: "bert-mikasa-1", a: "bertholdt", toA: "미카사", lineA: "미카사, 칼날 손질 벌써 다 끝났어?", b: "mikasa", toB: "베르톨트", lineB: "응. 언제든 출격할 수 있게 해 둬야 해.", pop: "점검", dist: 140 },
    // 총괄·정예 대원 평시 티키타카 (광장 인접·산책 교차 시 발동)
    { id: "hange-levi-1", a: "hange", toA: "리바이", lineA: "리바이! 새 거인 실험 얘기 좀 들어 봐!", b: "levi", toB: "한지", lineB: "안 들어. 그 손부터 씻고 와라, 망할 안경.", pop: "청소", dist: 260 },
    { id: "levi-elvin-1", a: "levi", toA: "엘빈", lineA: "엘빈, 다음 원정 보급 목록 확인했나?", b: "elvin", toB: "리바이", lineB: "물론이지, 리바이. 홍차도 넉넉히 챙겼다.", pop: "보급", dist: 255 },
    { id: "hange-elvin-1", a: "hange", toA: "엘빈", lineA: "엘빈! 벽 밖 지형에 재밌는 가설이 생겼어!", b: "elvin", toB: "한지", lineB: "흥미롭군, 한지. 설계안 정리해서 올려 줘.", pop: "가설", dist: 255 },
    { id: "elvin-levi-1", a: "elvin", toA: "리바이", lineA: "리바이, 대원들 사기는 어떤가?", b: "levi", toB: "엘빈", lineB: "청소 상태 빼고는 나쁘지 않아.", pop: "점검", dist: 255 },
    { id: "levi-hange-1", a: "levi", toA: "한지", lineA: "한지, 책상 위 서류 더미 좀 치워라.", b: "hange", toB: "리바이", lineB: "에이~ 이건 다 귀중한 연구 자료라고!", pop: "연구", dist: 260 },
    // 광장 건너 외치기(한지↔모블릿, 미카사↔에렌, 코니↔아르민)
    { id: "hange-moblit-1", a: "hange", toA: "모블릿", lineA: "모블릿! 방금 떠오른 거인 가설 적었어?", b: "moblit", toB: "한지", lineB: "분대장님, 양피지가 다 떨어졌습니다!", pop: "기록", dist: 430 },
    { id: "moblit-hange-1", a: "moblit", toA: "한지", lineA: "분대장님, 제발 식사 좀 하시고 연구하세요!", b: "hange", toB: "모블릿", lineB: "어? 어제 먹지 않았나? 괜찮아, 괜찮아!", pop: "걱정", dist: 430 },
    { id: "mikasa-eren-1", a: "mikasa", toA: "에렌", lineA: "에렌, 성문 바람 차가워. 무리하지 마.", b: "eren", toB: "미카사", lineB: "괜찮아 미카사. 난 문제없어!", pop: "점검", dist: 270 },
    { id: "eren-mikasa-1", a: "eren", toA: "미카사", lineA: "미카사, 오늘 원정엔 내가 앞장선다!", b: "mikasa", toB: "에렌", lineB: "그럼 난 바로 네 뒤를 지킬게, 에렌.", pop: "출정", dist: 270 },
    { id: "connie-armin-1", a: "connie", toA: "아르민", lineA: "아르민, 그 지도 거꾸로 든 거 아니냐?", b: "armin", toB: "코니", lineB: "아니야 코니, 북쪽을 위로 맞춘 거야…", pop: "지도", dist: 210 },
    // 단독 감성/정찰 한마디
    { id: "miche-solo-1", a: "miche", toA: "", lineA: "…킁. 바람 냄새 이상 무. 성벽 밖은 조용하군.", b: "", toB: "", lineB: "", pop: "감지", dist: 0 },
    { id: "armin-solo-1", a: "armin", toA: "", lineA: "저 바다 너머엔 정말 무엇이 기다리고 있을까…", b: "", toB: "", lineB: "", pop: "바다", dist: 0 },
    // 신규 합류 대원 티키타카
    { id: "hitch-annie-1", a: "hitch", toA: "애니", lineA: "애니! 요즘 밖에 어떤 게 유행인지 알아?", b: "annie", toB: "히치", lineB: "…안 궁금해, 히치. 시끄럽게 굴지 마.", pop: "수다", dist: 160 },
    { id: "hitch-marlo-1", a: "hitch", toA: "마를로", lineA: "마를로, 그 바가지머리 오늘따라 더 반듯한데?", b: "marlo", toB: "히치", lineB: "놀리지 마라 히치! 감사 보고서 쓸 시간이다!", pop: "감사", dist: 190 },
    { id: "pieck-porco-1", a: "pieck", toA: "포르코", lineA: "오하이요, 포코. 오늘도 기운 넘치네~", b: "porco", toB: "피크", lineB: "포코라고 부르지 말랬지! 그보다 새 임무 안 왔어?", pop: "정찰", dist: 210 },
    { id: "onyankopon-hange-1", a: "onyankopon", toA: "한지", lineA: "한지! 새 서버 엔진 구조 한 번 보실래요?", b: "hange", toB: "오냥코폰", lineB: "오!! 당장 보여 줘 오냥코폰! 눈이 번쩍 뜨이네!!", pop: "정비", dist: 380 },
    { id: "pixis-elvin-1", a: "pixis", toA: "엘빈", lineA: "엘빈 단장, 오늘 루틴 일정은 다 깔끔하더군.", b: "elvin", toB: "픽시스", lineB: "감사합니다 사령관님. 운영 안정에 큰 힘이 됩니다.", pop: "순시", dist: 300 },
    { id: "zeke-levi-1", a: "zeke", toA: "리바이", lineA: "리바이 병장, 이번 로드맵은 꽤 합리적이지 않나?", b: "levi", toB: "지크", lineB: "흥, 수염 난 놈 계획은 끝까지 지켜봐야 안다.", pop: "전략", dist: 340 },
    { id: "falco-reiner-1", a: "falco", toA: "라이너", lineA: "라이너 선배, 브라우저 자동화 저도 배워 보고 싶어요!", b: "reiner", toB: "팔코", lineB: "좋아 팔코. 차근차근 알려 줄 테니 무리하지 마.", pop: "전달", dist: 240 },
    { id: "kenny-levi-1", a: "kenny", toA: "리바이", lineA: "야 리바이! 아직도 키는 그대로냐, 헤헤!", b: "levi", toB: "케니", lineB: "…입 닥치고 모자나 벗어라, 케니.", pop: "도발", dist: 360 },
    { id: "zeke-yelena-1", a: "yelena", toA: "지크", lineA: "지크 님, 다음 단계 시나리오도 완벽히 정리했습니다.", b: "zeke", toB: "옐레나", lineB: "좋군, 옐레나. 하지만 최종 결정은 대표님 몫이야.", pop: "기획", dist: 240 },
    { id: "nile-elvin-1", a: "nile", toA: "엘빈", lineA: "엘빈, 병단 규모가 31명까지 커졌군. 제법 든든해.", b: "elvin", toB: "나일", lineB: "그래 나일. 이제 어떤 대형 작전도 감당할 수 있지.", pop: "원칙", dist: 320 },
  ];
  const ST_GUARD_SEND_LINES = {
    miche: ["성문 이상 무! 무사히 다녀와라!", "…킁. 전방 이상 없다. 출격하라!", "포기하지만 마라. 무사 귀환을 빈다."],
    jean: ["성문 개방! 등 뒤를 조심해라!", "신호탄 놓치지 마! 무사히 돌아와!", "대열 유지! 뒤는 우리가 지킨다!"],
    eld: ["성문 통과 확인! 신속히 복귀하라!", "지형 숙지했지? 무사히 다녀와라!"],
  };
  const ST_GUARD_WELCOME_LINES = [
    "무사 귀환 확인! 수고했다!",
    "돌아왔군! 다친 데는 없나?",
    "임무 수고했다! 성문 통과 확인!",
    "무사히 복귀했군. 잘 해냈다!",
  ];
  const ST_BRIEF_ORDER_LINES = [
    (t) => `「${t}」 출정을 명한다!`,
    (t) => `「${t}」 임무를 맡긴다. 전진하라!`,
    (t) => `「${t}」 현장을 제압하고 복귀하라!`,
    (t) => `「${t}」 작전 개시다. 부탁한다!`,
  ];
  const ST_REPORT_DONE_LINES = [
    (t) => `단장님, 「${t}」 완수했습니다!`,
    (t) => `단장님! 「${t}」 정리 마치고 복귀했습니다!`,
    (t) => `「${t}」 임무 완료 보고드립니다!`,
  ];
  const ST_REPORT_REPLY_LINES = [
    "수고했다. 자리에서 대표님 확인을 대기하라.",
    "잘 해냈다. 복귀해서 대표님 승인을 기다려라.",
    "훌륭하군. 자리로 돌아가 확인을 대기하라.",
  ];
  const ST_PATROL = new Set(["miche", "jean", "eren", "connie", "armin", "onyankopon", "marlo", "porco", "floch"]); // 순찰 당번만 가끔 1명씩 천천히 산책한다
  const ST_BENCH_SITTERS = new Set(); // 옛 고성 안뜰에는 독립 벤치가 없고 사선 식탁 벤치뿐이라 고정 착석 대원은 비워 둔다
  // 평소에는 기본 자세(a초)를 차분히 유지하고, 가끔 짧게(b초) 포인트 동작만 보여 주어 소품이 깜빡거리지 않게 한다.
  const ST_HABIT_SPEC = {
    sasha: { a: 5.4, b: 1.7, anim: "munch" },
    levi: { a: 8.5, b: 1.8, anim: "calm" },
    hange: { a: 6.8, b: 1.6, anim: "calm" },
    elvin: { a: 8.8, b: 2.3, anim: "calm" },
    mikasa: { a: 8.2, b: 2.0, anim: "calm" },
    armin: { a: 7.6, b: 1.9, anim: "calm" },
    eren: { a: 8.8, b: 2.0, anim: "calm" },
    jean: { a: 8.0, b: 1.8, anim: "calm" },
    petra: { a: 8.2, b: 2.0, anim: "calm" },
    oluo: { a: 9.0, b: 1.4, anim: "wince" },
    eld: { a: 8.4, b: 2.3, anim: "calm" },
    moblit: { a: 6.2, b: 1.8, anim: "scribble" },
    miche: { a: 8.6, b: 2.0, anim: "calm" },
    ymir: { a: 8.2, b: 1.8, anim: "calm" },
    historia: { a: 7.6, b: 2.1, anim: "calm" },
    annie: { a: 9.5, b: 1.7, anim: "calm" },
    reiner: { a: 8.2, b: 1.8, anim: "calm" },
    bertholdt: { a: 8.6, b: 1.8, anim: "calm" },
    connie: { a: 7.2, b: 2.1, anim: "calm" },
    pieck: { a: 8.8, b: 2.0, anim: "calm" },
    onyankopon: { a: 7.4, b: 1.9, anim: "calm" },
    zeke: { a: 8.6, b: 1.9, anim: "calm" },
    pixis: { a: 8.2, b: 2.2, anim: "calm" },
    hitch: { a: 7.0, b: 2.0, anim: "calm" },
    marlo: { a: 8.0, b: 1.8, anim: "calm" },
    falco: { a: 7.4, b: 2.0, anim: "calm" },
    kenny: { a: 8.5, b: 1.8, anim: "calm" },
    porco: { a: 7.2, b: 1.9, anim: "calm" },
    yelena: { a: 9.0, b: 1.8, anim: "calm" },
    floch: { a: 7.8, b: 1.8, anim: "calm" },
    nile: { a: 8.6, b: 1.9, anim: "calm" },
  };
  const ST_QUIRK_LABELS = {
    sasha: "보급",
    levi: "정리",
    hange: "연구",
    elvin: "작전",
    moblit: "디자인",
    miche: "정산",
    historia: "응대",
    mikasa: "화면",
    armin: "패킷",
    eren: "광고",
    jean: "이관",
    petra: "카피",
    oluo: "문서",
    eld: "검증",
    ymir: "영상",
    annie: "수집",
    reiner: "어사이드",
    bertholdt: "DB",
    connie: "파이썬",
    pieck: "정찰",
    onyankopon: "정비",
    zeke: "기획",
    pixis: "순시",
    hitch: "수다",
    marlo: "감사",
    falco: "전달",
    kenny: "대기",
    porco: "스푸핑",
    yelena: "관찰",
    floch: "경계",
    nile: "원칙",
  };
  const ST_WAR_FRONT = { x: 50.0, y: 61.5, n: 6 }; // 중앙 전략 원탁 정면 브리핑·보고 위치
  // 산책 길목을 막거나 건물·소품·탁자·화롯불에 겹치지 않는 구역별 출발 자리 (실제 자리는 stSolveHomes 가 벌려 잡는다)
  const ST_HOME_BY_ID = {
    // 북쪽 성문 · 게시판 구역 (5인: 운영·정산·검증·기획·보안)
    pixis: { x: 50.0, y: 30.0, n: 1 }, // 성문 정면 안뜰 사령관 자리 (운영·루틴)
    miche: { x: 42.5, y: 27.5, n: 1 }, // 성문 왼쪽 보초 (정산·세무)
    eld: { x: 57.5, y: 27.5, n: 1 }, // 성문 오른쪽·게시판 앞 보초 (QA·테스트)
    zeke: { x: 64.5, y: 38.5, n: 8 }, // 게시판 앞 전략 구역 (서비스 기획)
    marlo: { x: 37.5, y: 35.5, n: 7 }, // 북서쪽 성문·훈련장 사이 경계 (보안·감사)
    // 북서쪽 입체기동 훈련장 · 마구간·대장간 앞 구역 (5인)
    mikasa: { x: 25.5, y: 43.5, n: 14 }, // 입체기동 훈련장 표적 바로 앞 (프론트엔드)
    eren: { x: 32.5, y: 45.5, n: 7 }, // 입체기동 훈련장 표적 앞 (광고·SEO)
    annie: { x: 17.5, y: 42.5, n: 14 }, // 마구간·훈련장 사이 서쪽 마당 (데이터 수집)
    reiner: { x: 18.2, y: 55.0, n: 14 }, // 훈련장·대장간 사이 돌바닥 (브라우저·어사이드)
    bertholdt: { x: 28.5, y: 54.5, n: 4 }, // 훈련장 아래 안뜰 (DB·PG)
    // 북동쪽 연구 천막 · 숙소 앞 구역 (4인)
    hange: { x: 74.5, y: 45.5, n: 8 }, // 연구 천막 바로 앞 (시스템 설계·검수)
    moblit: { x: 81.5, y: 45.5, n: 8 }, // 연구 천막·숙소 사이 (브랜드·디자인)
    armin: { x: 67.5, y: 48.0, n: 16 }, // 연구 천막 왼쪽 분석 구역 (Rust 패킷)
    onyankopon: { x: 77.5, y: 57.5, n: 5 }, // 연구 천막 아래 숙소 앞 보급 통로 (배포·운영)
    // 남서쪽 야외 긴 식탁 · 식당 앞 구역 (5인)
    sasha: { x: 25.5, y: 66.0, n: 10 }, // 야외 긴 식탁 북쪽 (Rust 코어)
    connie: { x: 32.8, y: 65.5, n: 17 }, // 야외 긴 식탁 북동쪽 (파이썬 유지)
    jean: { x: 36.2, y: 74.0, n: 17 }, // 야외 긴 식탁 오른쪽 (Rust 이관)
    hitch: { x: 16.2, y: 77.0, n: 19 }, // 식당 문 앞·야외 식탁 왼쪽 (SNS·바이럴)
    ymir: { x: 24.5, y: 88.0, n: 10 }, // 야외 긴 식탁 앞쪽 돌바닥 (영상·쇼츠)
    // 남동쪽 홍차 탁자 · 숙소 앞 구역 (5인)
    levi: { x: 65.5, y: 63.0, n: 5 }, // 홍차 탁자 왼쪽 정예 구역 (코드 검수·정예)
    petra: { x: 68.0, y: 76.5, n: 18 }, // 홍차 탁자 남서쪽 (UX 카피)
    oluo: { x: 84.0, y: 66.5, n: 13 }, // 홍차 탁자·숙소 사이 (지식·문서)
    historia: { x: 77.5, y: 83.5, n: 12 }, // 홍차 탁자 남쪽 앞마당 (고객·VOC)
    pieck: { x: 84.0, y: 86.0, n: 20 }, // 동남쪽 숙소 가로등 앞 (시장 리서치)
    // 남쪽 우물 · 모닥불 · 중앙 안뜰 앞마당 (6인: CRM + 예비 대원 5인)
    falco: { x: 44.5, y: 74.5, n: 6 }, // 우물 오른쪽 중앙 남쪽 마당 (CRM·리텐션)
    yelena: { x: 37.5, y: 61.5, n: 4 }, // 원탁·대장간 사이 서쪽 통로 (예비 대원)
    nile: { x: 57.5, y: 74.5, n: 11 }, // 모닥불 북서쪽 안뜰 (예비 대원)
    kenny: { x: 47.5, y: 87.5, n: 9 }, // 우물·모닥불 사이 남쪽 마당 왼쪽 (예비 대원)
    porco: { x: 54.5, y: 87.5, n: 11 }, // 우물·모닥불 사이 남쪽 마당 오른쪽 (계정·스푸핑)
    floch: { x: 71.5, y: 88.0, n: 12 }, // 모닥불 오른쪽 남동 안뜰 (예비 대원)
  };
  // 위 목록에 없는 직원이 생기면 차례로 쓰는 빈자리
  const ST_HOMES = [
    { x: 44.0, y: 35.0, n: 2 },
    { x: 56.0, y: 35.0, n: 2 },
    { x: 37.5, y: 48.0, n: 4 },
    { x: 63.5, y: 48.0, n: 5 },
    { x: 39.5, y: 72.0, n: 17 },
    { x: 61.5, y: 72.0, n: 18 },
    { x: 19.0, y: 58.0, n: 14 },
    { x: 81.0, y: 54.5, n: 13 },
  ];
  const ST_GATE = ST_NODES[0];
  const ST_CHIEF = "elvin"; // 지시를 전하고 보고를 받는 총괄
  // 마을에 세우지 않는 직원: 시험용 미배정 직원 (대표 지시 2026-12-02). 원장과 상태창의 작업 기록에는 그대로 남는다.
  const ST_HIDDEN = new Set(["unassigned-dev"]);
  const ST_POST = { x: 50.0, y: 46.6, n: 2 }; // 총괄(엘빈)의 자리: 중앙 전략 원탁 상석 의자
  // 화면에 꼭 보여야 하는 범위(배경 그림 기준 %): 와이드 대광장 상단 성벽·출정 게이트 간판부터 하단 예비 대원 명찰(y=0~94%)까지 전부 보이게 하고, 전장은 거대수의 숲 구도를 유지한다.
  const ST_FOCUS = { x0: 0, x1: 100, y0: 0, y1: 94 };
  const ST_FOCUS_BATTLE = { x0: 15, x1: 85, y0: 20, y1: 97 };
  const ST_CELL = { w: 320, h: 240 };
  // 한 걸음 길이 (가로 1600 기준 단위). 이만큼 걸을 때마다 걷기 그림이 바뀐다. 산책 속도 36이면 약 0.45초에 한 걸음.
  const ST_STRIDE = 16;
  // 캐릭터 아틀라스 가로 칸 순서 (ops/build-cast-atlas.py 의 POSES 와 같아야 한다)
  const ST_POSES = ["idle", "idleB", "walkA", "walkB", "raise", "sleep", "cheer", "fly", "slash", "habit", "habitB", "relax", "salute"];
  // 새 그림(평상복 + 입체기동)이 준비된 대원. 아틀라스 줄 순서와 같다. ops/build-cast-atlas.py 가 갱신한다.
  // CAST-ATLAS:BEGIN (자동 생성 구간 — 직접 고치지 말 것)
  const ST_CAST = ["annie", "armin", "bertholdt", "connie", "eld", "elvin", "eren", "falco", "floch", "hange", "historia", "hitch", "jean", "kenny", "levi", "marlo", "miche", "mikasa", "moblit", "nile", "oluo", "onyankopon", "petra", "pieck", "pixis", "porco", "reiner", "sasha", "yelena", "ymir", "zeke"];
  const ST_CAST_POSES = {
    "annie": ["idle", "idleB", "walkA", "walkB", "raise", "sleep", "cheer", "fly", "slash", "habit", "habitB", "relax", "salute"],
    "armin": ["idle", "idleB", "walkA", "walkB", "raise", "sleep", "cheer", "fly", "slash", "habit", "habitB", "relax", "salute"],
    "bertholdt": ["idle", "idleB", "walkA", "walkB", "raise", "sleep", "cheer", "fly", "slash", "habit", "habitB", "relax", "salute"],
    "connie": ["idle", "idleB", "walkA", "walkB", "raise", "sleep", "cheer", "fly", "slash", "habit", "habitB", "relax", "salute"],
    "eld": ["idle", "idleB", "walkA", "walkB", "raise", "sleep", "cheer", "fly", "slash", "habit", "habitB", "relax", "salute"],
    "elvin": ["idle", "idleB", "walkA", "walkB", "raise", "sleep", "cheer", "fly", "slash", "habit", "habitB", "relax", "salute"],
    "eren": ["idle", "idleB", "walkA", "walkB", "raise", "sleep", "cheer", "fly", "slash", "habit", "habitB", "relax", "salute"],
    "falco": ["idle", "walkA", "walkB", "raise", "sleep", "cheer", "fly", "slash", "salute"],
    "floch": ["idle", "walkA", "walkB", "raise", "sleep", "cheer", "fly", "slash", "salute"],
    "hange": ["idle", "idleB", "walkA", "walkB", "raise", "sleep", "cheer", "fly", "slash", "habit", "habitB", "relax", "salute"],
    "historia": ["idle", "idleB", "walkA", "walkB", "raise", "sleep", "cheer", "fly", "slash", "habit", "habitB", "relax", "salute"],
    "hitch": ["idle", "walkA", "walkB", "raise", "sleep", "cheer", "fly", "slash", "salute"],
    "jean": ["idle", "idleB", "walkA", "walkB", "raise", "sleep", "cheer", "fly", "slash", "habit", "habitB", "relax", "salute"],
    "kenny": ["idle", "walkA", "walkB", "raise", "sleep", "cheer", "fly", "slash", "salute"],
    "levi": ["idle", "idleB", "walkA", "walkB", "raise", "sleep", "cheer", "fly", "slash", "habit", "habitB", "relax", "salute"],
    "marlo": ["idle", "walkA", "walkB", "raise", "sleep", "cheer", "fly", "slash", "salute"],
    "miche": ["idle", "idleB", "walkA", "walkB", "raise", "sleep", "cheer", "fly", "slash", "habit", "habitB", "relax", "salute"],
    "mikasa": ["idle", "idleB", "walkA", "walkB", "raise", "sleep", "cheer", "fly", "slash", "habit", "habitB", "relax", "salute"],
    "moblit": ["idle", "idleB", "walkA", "walkB", "raise", "sleep", "cheer", "fly", "slash", "habit", "habitB", "relax", "salute"],
    "nile": ["idle", "walkA", "walkB", "raise", "sleep", "cheer", "fly", "slash", "salute"],
    "oluo": ["idle", "idleB", "walkA", "walkB", "raise", "sleep", "cheer", "fly", "slash", "habit", "habitB", "relax", "salute"],
    "onyankopon": ["idle", "walkA", "walkB", "raise", "sleep", "cheer", "fly", "slash", "salute"],
    "petra": ["idle", "idleB", "walkA", "walkB", "raise", "sleep", "cheer", "fly", "slash", "habit", "habitB", "relax", "salute"],
    "pieck": ["idle", "walkA", "walkB", "raise", "sleep", "cheer", "fly", "slash", "salute"],
    "pixis": ["idle", "walkA", "walkB", "raise", "sleep", "cheer", "fly", "slash", "salute"],
    "porco": ["idle", "walkA", "walkB", "raise", "sleep", "cheer", "fly", "slash", "salute"],
    "reiner": ["idle", "idleB", "walkA", "walkB", "raise", "sleep", "cheer", "fly", "slash", "habit", "habitB", "relax", "salute"],
    "sasha": ["idle", "idleB", "walkA", "walkB", "raise", "sleep", "cheer", "fly", "slash", "habit", "habitB", "relax", "salute"],
    "yelena": ["idle", "walkA", "walkB", "raise", "sleep", "cheer", "fly", "slash", "salute"],
    "ymir": ["idle", "idleB", "walkA", "walkB", "raise", "sleep", "cheer", "fly", "slash", "habit", "habitB", "relax", "salute"],
    "zeke": ["idle", "walkA", "walkB", "raise", "sleep", "cheer", "fly", "slash", "salute"],
  };
  // CAST-ATLAS:END
  // 거인 그림 수(titans.webp 가로 칸 수). 0이면 임시 실루엣을 쓴다.
  // TITAN-ATLAS:BEGIN (자동 생성 구간 — 직접 고치지 말 것)
  const ST_TITAN_COUNT = 14;
  // TITAN-ATLAS:END
  // 운영체제의 "애니메이션 효과 줄이기"를 존중한다. 일반 모드에서는 마을과 전장의
  // 출정·귀환 연출을 유지하고, reduced-motion에서는 반복 이동과 장식 이벤트를 멈춘다.
  const ST_REDUCED = Boolean(window.matchMedia?.("(prefers-reduced-motion: reduce)")?.matches);
  const ST_DEMO_TITLES = [
    "상품 수집 파이프라인 회귀 테스트",
    "로그인 세션 만료 버그 수정",
    "순위 수집 워커 타임아웃 조정",
    "정산 리포트 화면 개선",
    "텔레그램 알림 문구 정리",
    "프로필 지문 엔진 점검",
  ];
  // 임시 거인: 실제 도트 그림이 준비되기 전까지 쓰는 어두운 실루엣.
  const ST_TITAN_SVG = `<svg viewBox="0 0 120 200" aria-hidden="true">
    <ellipse cx="60" cy="197" rx="46" ry="5" fill="rgba(0,0,0,0.35)"/>
    <path fill="#4a2b24" d="M40 118 h17 l-2 76 h-17 z M63 118 h17 l2 76 h-17 z"/>
    <path fill="#573329" d="M28 62 q32 -10 64 0 l-4 62 h-56 z"/>
    <path fill="#4a2b24" d="M28 62 q-14 4 -14 30 l-2 44 h14 l6 -44 z M92 62 q14 4 14 30 l2 44 h-14 l-6 -44 z"/>
    <rect x="51" y="46" width="18" height="16" fill="#4a2b24"/>
    <path fill="#613a2e" d="M38 12 q22 -14 44 0 v26 q-22 18 -44 0 z"/>
    <path fill="#2a1712" d="M35 16 q25 -22 50 0 v6 q-25 -12 -50 0 z"/>
    <rect x="45" y="24" width="9" height="4" rx="2" fill="#ffd27a"/><rect x="66" y="24" width="9" height="4" rx="2" fill="#ffd27a"/>
    <path fill="#1c0b09" d="M44 35 h32 v6 q-16 6 -32 0 z"/><rect x="46" y="35" width="28" height="2.5" fill="#e6d9c2"/>
  </svg>`;

  const st = {
    mounted: false,
    scene: "village",
    tab: "working",
    tabTouched: false,
    railTab: localStorage.getItem("v2_left_rail_tab") === "auto" ? "auto" : "threads",
    threadFilter: "all",
    activeThreadId: "",
    chatNewMode: false,
    chatMode: localStorage.getItem("v2_chat_mode") === "plan" ? "plan" : "exec",
    chatExpanded: localStorage.getItem("v2_chat_expanded") === "1",
    chatHidden: localStorage.getItem("v2_chat_hidden") === "1",
    chatExpandedFolds: new Set(),
    chatPanelByTurn: new Map(),
    chatSig: "",
    mobilePane: "chat",
    openJobId: "",
    openEmpId: "",
    descExpanded: new Set(),
    pendingSends: [],
    realJobs: [],
    jobs: [],
    employees: [],
    cast: [],
    projects: [],
    owner: {},
    actors: new Map(),
    titans: new Map(),
    acked: new Set(),
    files: [], // 의견에 붙이려고 고른 파일 (아직 올리지 않음)
    sending: false,
    briefed: new Set(), // 지시 전달이 끝난(또는 건너뛴) 작업
    reported: new Set(), // 총괄에게 보고가 끝난 작업
    briefQ: [], // 총괄이 지시하러 갈 대원 대기열
    errand: null, // 총괄이 지금 지시하러 가는 중인 건
    greeted: new Map(), // "대원|대원" → 마지막으로 인사한 시각
    lineBags: new Map(), // 대사 중복 방지 셔플 백
    councilAnnounced: new Set(), // 이미 개시 선언을 마친 원탁 회의 작업 ID
    councilAnnouncedTitles: new Map(), // 같은 제목 작업이 ID 교체(임시→정식)돼도 개시 선언 1회 보장
    councilJobId: "", // 현재 원탁 회의로 말풍선을 돌리는 중인 작업 ID
    nextIdleChat: 0, // 평시 대기 대원 랜덤 혼잣말 다음 시각
    nextRallyAt: 0, // 엘빈 단장 "심장을 바쳐라!" 전원 구령 다음 시각
    nextSoloSaluteAt: 0, // 대기 대원 랜덤 개인 경례 다음 시각
    rallyEndAt: 0, // 진행 중인 전원 경례 종료 시각
    elvinClickTimer: 0, // 엘빈 단일 클릭 vs 더블클릭(즉시 전원 경례) 구분 타이머
    todMode: localStorage.getItem("v2_stage_tod_mode") || "auto", // auto | day | dusk | night
    nextBirdsAt: 0,
    nextColossalAt: 0,
    lastFlareAt: 0,
    panelHidden: localStorage.getItem("v2_stage_panel_hidden") === "1", // 상태창을 접어 두었는지
    demo: new URLSearchParams(location.search).has("demo"),
    demoJobs: [],
    ackPending: new Map(), // taskId -> { acked: boolean, seq: number }
    ackSeq: 0,
    progressTrack: new Map(), // jobId -> { maxPct, stageKey, stageAt }
    nextProgressAt: 0,
    followId: "",
    clock: 0,
    raf: 0,
    timer: 0,
    last: 0,
    loading: false,
    listSig: "",
    root: null,
    dom: {},
  };
  try {
    st.acked = new Set(JSON.parse(localStorage.getItem(ST_ACK_KEY) || "[]"));
  } catch (_) {
    st.acked = new Set();
  }

  const stEnc = encodeURIComponent;
  const stRand = (a, b) => a + Math.random() * (b - a);
  const stClamp = (v, a, b) => Math.max(a, Math.min(b, v));
  const stEase = (t) => (t < 0.5 ? 2 * t * t : 1 - Math.pow(-2 * t + 2, 2) / 2);
  // 셔플 백: 풀 안의 모든 대사를 한 바퀴 다 쓰기 전까지 중복 없이 꺼내고, 다시 섞을 때도 직전 대사는 피한다.
  function stPickLine(bagKey, list) {
    if (!Array.isArray(list) || !list.length) return "";
    if (list.length === 1) return list[0];
    let bag = st.lineBags.get(bagKey);
    if (!bag || bag.len !== list.length || !bag.order.length) {
      const last = bag && bag.len === list.length ? bag.last : -1;
      const order = list.map((_, i) => i);
      for (let i = order.length - 1; i > 0; i -= 1) {
        const j = Math.floor(Math.random() * (i + 1));
        const tmp = order[i];
        order[i] = order[j];
        order[j] = tmp;
      }
      if (order[order.length - 1] === last) {
        const tmp = order[0];
        order[0] = order[order.length - 1];
        order[order.length - 1] = tmp;
      }
      bag = { order, last, len: list.length };
      st.lineBags.set(bagKey, bag);
    }
    const idx = bag.order.pop();
    bag.last = idx;
    return list[idx];
  }
  // 동적 후보 목록(대기 대원·조건부 만담 등)에서 길이가 바뀌어도 안전하게 중복을 피한다.
  function stPickUnique(bagKey, list, keyFn) {
    if (!Array.isArray(list) || !list.length) return null;
    if (list.length === 1) return list[0];
    let used = st.lineBags.get(bagKey);
    if (!(used instanceof Set)) {
      used = new Set();
      st.lineBags.set(bagKey, used);
    }
    let fresh = list.filter((item) => !used.has(keyFn(item)));
    if (!fresh.length) {
      const lastKey = st.lineBags.get(`${bagKey}:last`);
      used.clear();
      fresh = list.filter((item) => keyFn(item) !== lastKey);
      if (!fresh.length) fresh = list;
    }
    const picked = fresh[Math.floor(Math.random() * fresh.length)];
    const k = keyFn(picked);
    used.add(k);
    st.lineBags.set(`${bagKey}:last`, k);
    return picked;
  }
  // ---------- 자리 띄우기 (대원·이름표가 서로 가리지 않게) ----------
  // 대원 한 명이 화면에서 차지하는 크기(배경 그림 기준 %, 크기 배율 1일 때): 몸 가로 ±1.4 · 머리끝까지 9.4, 발밑 이름표 2줄 가로 ±2.4 · 세로 4.2.
  // 같은 줄(세로 차 rowY 미만)이면 이름표끼리 닿지 않게 가로 rowX 이상,
  // 앞뒤 줄(세로 차 colY 미만)이면 앞사람 몸이 뒷사람 이름표·얼굴을 덮지 않게 가로 colX 이상 떨어져야 한다.
  // 아래쪽(가까운 쪽) 대원일수록 크게 그리므로 간격도 stDepthScale 만큼 넓게 잡는다.
  const ST_GAP = { rowY: 4.5, rowX: 5.0, colY: 13.9, colX: 3.8 };
  // 잠깐 서 있는 자리(산책·수다 모임)는 조금 느슨하게 본다: 남의 얼굴과 이름은 가리지 않되 역할 줄은 잠깐 가려도 된다.
  const ST_GAP_LOOSE = { rowY: 3.4, rowX: 4.2, colY: 12.4, colX: 3.2 };
  // 마을에서 세로 위치에 따른 크기 배율 (위쪽 = 멀리 = 작게)
  const stDepthScale = (y) => 0.9 + ((y - 30) / 62) * 0.18;
  // 발을 디딜 수 없는 곳 [x0, x1, y0, y1] (배경 bg-village.webp 옛 고성 안뜰 기준 %, 발이 닿는 지점 기준)
  const ST_BLOCKS = [
    [0, 47.4, 0, 21.6], [52.6, 100, 0, 21.6], // 북쪽 낮은 성곽 담 · 성문 양쪽 화로 (아치 통로만 열려 있다)
    [0, 12.8, 19.0, 44.2], [11.5, 15.2, 30.0, 37.2], // 서북쪽 마구간 · 건초 더미
    [0, 12.6, 43.0, 68.5], // 서쪽 대장간 · 가스통 · 칼날 상자 · 모루
    [0, 13.0, 69.5, 100], // 서남쪽 병단 식당
    [87.5, 100, 19.5, 55.2], [84.8, 88.8, 28.5, 35.8], // 동북쪽 고성 숙소 · 덤불
    [86.8, 100, 62.5, 100], // 동남쪽 장교 숙소 · 가로등
    [20.6, 33.0, 24.8, 39.2], // 북서쪽 입체기동 훈련장 (나무 기둥 · 거인 목덜미 표적)
    [61.0, 67.2, 20.8, 31.2], // 북동쪽 나무 게시판
    [71.6, 83.4, 25.8, 41.2], // 북동쪽 연구 천막
    [19.2, 31.2, 67.8, 81.2], // 남서쪽 야외 긴 식탁과 벤치
    [71.8, 81.6, 62.2, 76.0], // 남동쪽 홍차 탁자와 의자
    [34.2, 42.2, 80.8, 91.8], // 남서쪽 돌 우물과 양동이
    [59.8, 69.2, 81.2, 92.2], // 남동쪽 모닥불과 장작
  ];
  const ST_TABLE_ZONE = { x: 50.0, y: 52.0, rx: 8.4, ry: 8.2 }; // 중앙 원탁과 의자 5개

  // 한 점을 디딜 수 있는 돌바닥 위로 옮긴다 (막힌 곳 안이면 가장 가까운 가장자리로).
  function stStandFix(p, b) {
    for (let pass = 0; pass < 3; pass += 1) {
      let hit = false;
      p.x = stClamp(p.x, b.x0, b.x1);
      p.y = stClamp(p.y, b.y0, b.y1);
      for (const [x0, x1, y0, y1] of ST_BLOCKS) {
        if (p.x <= x0 || p.x >= x1 || p.y <= y0 || p.y >= y1) continue;
        hit = true;
        let bestD = Infinity;
        let axis = "";
        let to = 0;
        const tryOut = (d, ax, v) => {
          if (d < bestD) {
            bestD = d;
            axis = ax;
            to = v;
          }
        };
        if (x0 > b.x0) tryOut((p.x - x0) * 16, "x", x0);
        if (x1 < b.x1) tryOut((x1 - p.x) * 16, "x", x1);
        if (y0 > b.y0) tryOut((p.y - y0) * 9, "y", y0);
        if (y1 < b.y1) tryOut((y1 - p.y) * 9, "y", y1);
        if (axis) p[axis] = to;
      }
      const tx = (p.x - ST_TABLE_ZONE.x) / ST_TABLE_ZONE.rx;
      const ty = (p.y - ST_TABLE_ZONE.y) / ST_TABLE_ZONE.ry;
      const td = Math.hypot(tx, ty);
      if (td < 1) {
        hit = true;
        p.x = ST_TABLE_ZONE.x + (td > 0.001 ? tx / td : 0) * ST_TABLE_ZONE.rx;
        p.y = ST_TABLE_ZONE.y + (td > 0.001 ? ty / td : 1) * ST_TABLE_ZONE.ry;
      }
      if (!hit) break;
    }
  }

  // 두 자리 p, q 가 서로 가리는 사이면 벌려야 할 양 { x, y } 를, 괜찮으면 null 을 준다.
  function stGapNeed(p, q, g) {
    const k = stDepthScale((p.y + q.y) / 2);
    const ax = Math.abs(p.x - q.x);
    const ay = Math.abs(p.y - q.y);
    if (ay < g.rowY * k) {
      if (ax >= g.rowX * k) return null;
      return { x: g.rowX * k - ax, y: (ax >= g.colX * k ? g.rowY : g.colY) * k - ay };
    }
    if (ay < g.colY * k) {
      if (ax >= g.colX * k) return null;
      return { x: g.colX * k - ax, y: g.colY * k - ay };
    }
    return null;
  }

  function stCountClash(pts, g) {
    let n = 0;
    for (let i = 0; i < pts.length; i += 1) {
      for (let j = i + 1; j < pts.length; j += 1) {
        const need = stGapNeed(pts[i], pts[j], g);
        if (need && Math.min(need.x, need.y) > 0.2) n += 1;
      }
    }
    return n;
  }

  // 정해 둔 자리(sx, sy)에서 시작해, 가리는 짝을 조금씩 밀어 벌린다. 같은 입력이면 항상 같은 결과가 나온다.
  function stRelaxSpots(pts, b, g) {
    let seed = 12345;
    const rnd = () => (seed = (seed * 1103515245 + 12345) & 0x7fffffff) / 0x7fffffff;
    pts.forEach((p) => {
      p.x = p.sx;
      p.y = p.sy;
      if (!p.fixed) stStandFix(p, b);
    });
    const rounds = 600;
    for (let it = 0; it < rounds; it += 1) {
      let moved = 0;
      for (let i = 0; i < pts.length; i += 1) {
        for (let j = i + 1; j < pts.length; j += 1) {
          const A = pts[i];
          const B = pts[j];
          if (A.fixed && B.fixed) continue;
          const dx = B.x - A.x;
          const dy = B.y - A.y;
          const need = stGapNeed(A, B, g);
          if (!need) continue;
          moved += 1;
          // 덜 움직여도 되는 쪽으로 민다. 벽에 막혀 제자리걸음하지 않게 가끔은 반대쪽으로도 민다.
          let useX = need.x * 16 <= need.y * 9;
          if (rnd() < 0.12) useX = !useX;
          const wa = A.fixed ? 0 : B.fixed ? 1 : 0.5;
          const wb = 1 - wa;
          if (useX) {
            const s = dx > 0 ? 1 : dx < 0 ? -1 : (i + j) % 2 ? 1 : -1;
            A.x -= s * need.x * wa * 0.55;
            B.x += s * need.x * wb * 0.55;
          } else {
            const s = dy > 0 ? 1 : dy < 0 ? -1 : (i + j) % 2 ? 1 : -1;
            A.y -= s * need.y * wa * 0.55;
            B.y += s * need.y * wb * 0.55;
          }
        }
      }
      const pull = it < rounds * 0.5 ? 0.015 : 0; // 앞 절반 동안은 원래 정해 둔 자리 쪽으로 살짝 끌어당긴다
      pts.forEach((p) => {
        if (p.fixed) return;
        p.x += (p.sx - p.x) * pull;
        p.y += (p.sy - p.y) * pull;
        stStandFix(p, b);
      });
      if (!moved) break;
    }
    return stCountClash(pts, g);
  }

  // 대원이 설 수 있는 범위. 화면이 좁아 그림 양옆이 잘리면 보이는 범위 안으로 좁힌다.
  function stHomeBounds() {
    const v = st.vis || { x0: 0, x1: 100 };
    return { x0: Math.max(14.5, v.x0 + 3.0), x1: Math.min(85.5, v.x1 - 3.0), y0: 23.5, y1: 88.2 };
  }

  // 자리에서 가장 가까운 길 지점 (성문 밖 0번과 원탁 한가운데 3번은 뺀다).
  function stHomeNode(x, y) {
    let best = 2;
    let bestD = Infinity;
    ST_NODES.forEach((n, i) => {
      if (i === 0 || i === 3) return;
      const d = Math.hypot((n.x - x) * 16, (n.y - y) * 9);
      if (d < bestD) {
        bestD = d;
        best = i;
      }
    });
    return best;
  }

  // 모든 대원의 자기 자리를 서로 가리지 않게 다시 잡는다. 대원이 늘거나 화면 폭이 바뀔 때 부른다.
  function stSolveHomes() {
    const b = stHomeBounds();
    if (b.x1 - b.x0 < 40) return; // 너무 좁은 화면에서는 건드리지 않는다
    const pts = [];
    st.actors.forEach((a) => {
      if (!a.home || !a.seed) return;
      const fixed = a.id === ST_CHIEF || ST_BENCH_SITTERS.has(a.id);
      pts.push({ a, sx: a.seed.x, sy: a.seed.y, x: a.seed.x, y: a.seed.y, fixed });
    });
    if (pts.length < 2) return;
    // 원탁 앞 브리핑·보고 자리는 비워 둔다.
    pts.push({ a: null, sx: ST_WAR_FRONT.x, sy: ST_WAR_FRONT.y, x: ST_WAR_FRONT.x, y: ST_WAR_FRONT.y, fixed: true });
    // 가장 넉넉한 간격부터 해 보고, 자리가 모자라면 앞뒤 줄 간격만 조금씩 줄인다.
    let best = null;
    for (const shrink of [1, 0.95, 0.9, 0.84]) {
      const left = stRelaxSpots(pts, b, { ...ST_GAP, colY: ST_GAP.colY * shrink });
      if (!best || left < best.left) best = { left, snap: pts.map((p) => ({ x: p.x, y: p.y })) };
      if (!left) break;
    }
    pts.forEach((p, i) => {
      const a = p.a;
      if (!a || p.fixed) return;
      const old = a.home;
      const atHome = a.loc === "village" && a.mode === "idle" && !a.trip && !a.hangout && !a.task && Math.hypot((a.x - old.x) * 16, (a.y - old.y) * 9) < 12;
      const x = Math.round(best.snap[i].x * 10) / 10;
      const y = Math.round(best.snap[i].y * 10) / 10;
      a.home = { x, y, n: stHomeNode(x, y), slot: old.slot };
      if (atHome) {
        a.x = x;
        a.y = y;
        a.at = a.home.n;
      }
    });
  }

  // 잠깐 서 있을 자리로 괜찮은지 본다. 다른 대원(지금 위치·가는 곳·자기 자리)을 가리면 0, 아니면 여유 거리.
  function stSpotClearance(x, y, skip) {
    const spot = { x, y };
    let room = 99;
    for (const o of st.actors.values()) {
      if (o.loc !== "village" || (skip && skip.has(o))) continue;
      const last = o.path && o.path.length ? o.path[o.path.length - 1] : null;
      const marks = [o, last, o.leaving ? null : o.home]; // 자리를 비운 대원도 곧 돌아오므로 그 자리는 비워 둔다
      for (const m of marks) {
        if (!m) continue;
        if (stGapNeed(spot, m, ST_GAP_LOOSE)) return 0;
        room = Math.min(room, Math.hypot((m.x - x) / 4, (m.y - y) / 12));
      }
    }
    return room;
  }

  function stActiveStrollers() {
    let n = 0;
    st.actors.forEach((o) => {
      if (o.loc === "village" && o.trip) n += 1;
    });
    return n;
  }

  function stVillageWalkers() {
    let n = 0;
    st.actors.forEach((o) => {
      if (o.loc === "village" && o.mode === "walk") n += 1;
    });
    return n;
  }

  // 산책 갈 곳: 돌바닥 아무 데나 여러 군데 찍어 보고, 누구도 가리지 않으면서 가장 한적한 곳을 고른다.
  function stPickFreeStroll(self) {
    const b = stHomeBounds();
    const skip = new Set([self]);
    let best = null;
    let bestRoom = 0;
    for (let k = 0; k < 40; k += 1) {
      const cand = { x: stRand(b.x0 + 3, b.x1 - 3), y: stRand(25, 86.5), n: 2 };
      stStandFix(cand, b);
      if (Math.hypot((cand.x - self.x) * 16, (cand.y - self.y) * 9) < 110) continue;
      if (Math.hypot((cand.x - ST_WAR_FRONT.x) * 16, (cand.y - ST_WAR_FRONT.y) * 9) < 70) continue; // 원탁 앞 보고 자리는 비워 둔다
      const room = stSpotClearance(cand.x, cand.y, skip);
      if (room > bestRoom) {
        bestRoom = room;
        best = cand;
      }
    }
    if (!best) return null;
    best.n = stHomeNode(best.x, best.y);
    return best;
  }

  function stAssignHome(a) {
    if (a.id === ST_CHIEF) {
      a.home = { x: ST_POST.x, y: ST_POST.y, n: ST_POST.n, slot: -1 };
      a.seed = { x: ST_POST.x, y: ST_POST.y };
      return;
    }
    const own = ST_HOME_BY_ID[String(a.id).toLowerCase()];
    if (own) {
      a.home = { x: own.x, y: own.y, n: own.n, slot: -1 };
      a.seed = { x: own.x, y: own.y };
      return;
    }
    const used = new Set();
    st.actors.forEach((o) => {
      if (o.home && o.home.slot >= 0) used.add(o.home.slot);
    });
    let slot = 0;
    while (used.has(slot)) slot += 1;
    const h = ST_HOMES[slot % ST_HOMES.length];
    const lap = Math.floor(slot / ST_HOMES.length); // 빈자리보다 직원이 많으면 조금씩 비켜 세운다
    a.home = { x: h.x + lap * 2.4, y: h.y + lap * 1.4, n: h.n, slot };
    a.seed = { x: a.home.x, y: a.home.y }; // 정해 둔 자리. 실제로 서는 자리(home)는 stSolveHomes 가 여기서부터 벌려 잡는다.
  }

  // 마주치면 인사: 쉬는 대원 둘이 가까워지면 서로 마주 보고 손을 든다 (같은 짝은 1분에 한 번).
  function stCanGreet(a) {
    // 지시·보고하러 가는 중(hurry)이거나 보고를 기다리는 중(expectT)·소모임 중(hangout)에는 인사하느라 멈추지 않는다.
    return a.loc === "village" && !a.leaving && !a.hurry && !a.job && !a.task && !a.flagJob && !a.stuckJob && !a.rest && !a.hangout && a.hold <= 0 && a.expectT <= 0 && a.greetT <= 0 && a.cheerT <= 0 && a.sayT <= 0 && a.saluteT <= 0 && a.saluteDelay <= 0;
  }

  function stTryGreet(a) {
    // 길 한복판에서 멈춰 서면 뒤따라오는 대원들이 겹쳐 쌓이므로, 걷는 도중에는 멈추지 않고 적당한 거리(62~88)에서 말풍선만 띄운다.
    if (a.trip && a.trip.phase === "go") return;
    for (const o of st.actors.values()) {
      if (o === a || !stCanGreet(o)) continue;
      const dist = Math.hypot((o.x - a.x) * 16, (o.y - a.y) * 9);
      if (dist < 62 || dist > 88) continue;
      const key = a.id < o.id ? `${a.id}|${o.id}` : `${o.id}|${a.id}`;
      if (st.clock - (st.greeted.get(key) || -1e9) < 75) continue;
      st.greeted.set(key, st.clock);
      if (a.mode !== "walk") a.face = o.x < a.x ? -1 : 1;
      if (o.mode !== "walk") o.face = a.x < o.x ? -1 : 1;
      if (Math.random() < 0.35) {
        const speaker = Math.random() < 0.5 ? a : o;
        const lines = ST_CHAT_LINES[speaker.id];
        if (lines && lines.length && speaker.sayT <= 0) {
          stSay(speaker, "", stPickLine(`chat:${speaker.id}`, lines), 2.5);
        }
      }
      return;
    }
  }

  // ---------- 길 찾기 ----------
  // 마을 돌바닥을 작은 칸으로 나눠, 건물·소품·탁자는 못 지나가고 서 있는 대원은 돌아가게 길을 잡는다.
  const ST_GRID = { x0: 13, y0: 20, gx: 1, gy: 1.5, cols: 75, rows: 47 };
  let stGridMask = null; // 건물·소품·탁자로 막힌 칸 (그림이 바뀌지 않는 한 그대로라 한 번만 만든다)
  function stGridStatic() {
    if (stGridMask) return stGridMask;
    const G = ST_GRID;
    const mask = new Uint8Array(G.cols * G.rows);
    for (let r = 0; r < G.rows; r += 1) {
      for (let c = 0; c < G.cols; c += 1) {
        const x = G.x0 + c * G.gx;
        const y = G.y0 + r * G.gy;
        let blocked = x < 13.5 || x > 86.5 || y > 88.8;
        for (const [x0, x1, y0, y1] of ST_BLOCKS) {
          if (x > x0 && x < x1 && y > y0 && y < y1) blocked = true;
        }
        if (Math.hypot((x - ST_TABLE_ZONE.x) / ST_TABLE_ZONE.rx, (y - ST_TABLE_ZONE.y) / ST_TABLE_ZONE.ry) < 1) blocked = true;
        mask[r * G.cols + c] = blocked ? 1 : 0;
      }
    }
    stGridMask = mask;
    return mask;
  }

  // from → dest 로 가는 길(지나갈 점들, 마지막이 dest). 길이 없으면 곧장 간다.
  function stPlanPath(self, from, dest) {
    const G = ST_GRID;
    const cols = G.cols;
    const total = cols * G.rows;
    const mask = stGridStatic();
    // 서 있는 대원 둘레는 비싸게 쳐서 돌아가게 한다: 발밑은 거의 못 지나가고, 바로 앞(그 대원을 가리는 곳)은 되도록 피한다.
    const cost = new Float32Array(total);
    st.actors.forEach((o) => {
      if (o === self || o.loc !== "village" || o.mode === "walk") return;
      const c0 = Math.max(0, Math.floor((o.x - 3 - G.x0) / G.gx));
      const c1 = Math.min(cols - 1, Math.ceil((o.x + 3 - G.x0) / G.gx));
      const r0 = Math.max(0, Math.floor((o.y - 2.4 - G.y0) / G.gy));
      const r1 = Math.min(G.rows - 1, Math.ceil((o.y + 12 - G.y0) / G.gy));
      for (let r = r0; r <= r1; r += 1) {
        for (let c = c0; c <= c1; c += 1) {
          const dx = Math.abs(G.x0 + c * G.gx - o.x);
          const dy = G.y0 + r * G.gy - o.y;
          if (dx < 3 && Math.abs(dy) < 2.4) cost[r * cols + c] += 30;
          else if (dx < 2.6 && dy >= 2.4 && dy < 9) cost[r * cols + c] += 3;
          else if (dx < 2.6 && dy >= 9 && dy < 12) cost[r * cols + c] += 1;
        }
      }
    });
    const cellOf = (p) => stClamp(Math.round((p.y - G.y0) / G.gy), 0, G.rows - 1) * cols + stClamp(Math.round((p.x - G.x0) / G.gx), 0, cols - 1);
    const start = cellOf(from);
    const goal = cellOf(dest);
    const end = { x: dest.x, y: dest.y, n: dest.n };
    if (start === goal) return [end];
    const goalC = goal % cols;
    const goalR = (goal - goalC) / cols;
    const dist = new Float32Array(total).fill(Infinity);
    const prev = new Int32Array(total).fill(-1);
    const done = new Uint8Array(total);
    const open = [start];
    dist[start] = 0;
    while (open.length) {
      let pick = 0;
      let pickF = Infinity;
      for (let k = 0; k < open.length; k += 1) {
        const i = open[k];
        const c = i % cols;
        const f = dist[i] + Math.hypot((c - goalC) * G.gx * 16, ((i - c) / cols - goalR) * G.gy * 9);
        if (f < pickF) {
          pickF = f;
          pick = k;
        }
      }
      const cur = open.splice(pick, 1)[0];
      if (cur === goal) break;
      if (done[cur]) continue;
      done[cur] = 1;
      const cc = cur % cols;
      const cr = (cur - cc) / cols;
      for (let dr = -1; dr <= 1; dr += 1) {
        for (let dc = -1; dc <= 1; dc += 1) {
          if (!dr && !dc) continue;
          const nc = cc + dc;
          const nr = cr + dr;
          if (nc < 0 || nc >= cols || nr < 0 || nr >= G.rows) continue;
          const ni = nr * cols + nc;
          if (done[ni] || (mask[ni] && ni !== goal)) continue;
          if (dr && dc && (mask[cr * cols + nc] || mask[nr * cols + cc])) continue; // 건물 모서리를 대각선으로 스치지 않는다
          const nd = dist[cur] + Math.hypot(dc * G.gx * 16, dr * G.gy * 9) * (1 + (ni === goal ? 0 : cost[ni]));
          if (nd < dist[ni]) {
            dist[ni] = nd;
            prev[ni] = cur;
            open.push(ni);
          }
        }
      }
    }
    if (prev[goal] < 0) return [end];
    const pts = [{ x: from.x, y: from.y }];
    const cells = [];
    for (let i = goal; i !== -1 && i !== start; i = prev[i]) cells.unshift(i);
    cells.forEach((i) => pts.push({ x: G.x0 + (i % cols) * G.gx, y: G.y0 + Math.floor(i / cols) * G.gy, n: dest.n }));
    pts[pts.length - 1] = end;
    // 칸마다 꺾지 않게, 막힘 없이 곧장 갈 수 있는 구간은 한 번에 잇는다.
    const clear = (p, q) => {
      const steps = Math.ceil(Math.hypot((q.x - p.x) * 16, (q.y - p.y) * 9) / 8);
      for (let k = 1; k < steps; k += 1) {
        const i = cellOf({ x: p.x + ((q.x - p.x) * k) / steps, y: p.y + ((q.y - p.y) * k) / steps });
        if (i !== start && i !== goal && (mask[i] || cost[i] >= 3)) return false;
      }
      return true;
    };
    const out = [];
    let at = 0;
    while (at < pts.length - 1) {
      let far = pts.length - 1;
      while (far > at + 1 && !clear(pts[at], pts[far])) far -= 1;
      out.push(pts[far]);
      at = far;
    }
    return out;
  }

  // 지금 위치에서 목적지까지 걸어갈 길을 잡는다. 건물·소품과 서 있는 대원을 돌아서 간다.
  function stWalkTo(a, dest) {
    // 성문 길은 한가운데에 서 있는 대원(픽시스)을 비켜 아치 안쪽 좌우로 붙어 지난다.
    const sideX = a.x < ST_NODES[1].x ? 48.6 : 51.4;
    const laneIn = { x: sideX, y: 25.5, n: 1 };
    const laneOut = { x: sideX, y: 20.5, n: 1 };
    let pts;
    if (dest.n === 0) {
      // 출정: 성문 안쪽 길목까지 간 다음 성문 아치를 곧장 빠져나간다.
      pts = a.y > laneIn.y + 2 || Math.abs(a.x - ST_NODES[1].x) > 4 ? stPlanPath(a, a, laneIn) : [];
      pts.push(laneOut, dest);
    } else if (a.y < 23.0) {
      // 귀환: 성문 아치를 곧장 들어온 다음 안뜰 길을 잡는다.
      pts = [laneOut, laneIn].concat(stPlanPath(a, laneIn, dest));
    } else {
      pts = stPlanPath(a, a, dest);
    }
    a.path = pts;
    a.walkSegT = 0;
    a.stallT = 0;
    a.stallX = a.x;
    a.stallY = a.y;
    a.parked = false;
    a.mode = "walk";
  }

  function stCastRow(empId) {
    const key = String(empId || "").toLowerCase();
    return ST_CAST.indexOf(key === "erwin" ? "elvin" : key);
  }

  function stAvatar(empId, h, w, cls) {
    const row = stCastRow(empId);
    if (row < 0) return `<img class="${cls}" src="${esc(stSprite(empId))}" alt="">`;
    const k = h / ST_CELL.h;
    const offX = -((ST_CELL.w * k - w) / 2);
    return `<span class="${cls} hd" style="width:${w}px;height:${h}px;background-size:${(ST_CELL.w * ST_POSES.length * k).toFixed(1)}px ${(ST_CELL.h * ST_CAST.length * k).toFixed(1)}px;background-position:${offX.toFixed(1)}px ${(-h * row).toFixed(1)}px"></span>`;
  }

  // 채팅창·말풍선용 얼굴 클로즈업 아바타 (전신 스프라이트의 머리/얼굴 영역만 동그랗게 크롭)
  function stFaceAvatar(empId, size, cls) {
    const s = Number(size) || 28;
    const row = stCastRow(empId);
    if (row < 0) {
      return `<img class="st-face-av ${cls}" src="${esc(stSprite(empId))}" alt="" style="width:${s}px;height:${s}px">`;
    }
    const fullH = s * 2.55;
    const k = fullH / ST_CELL.h;
    const cellW = ST_CELL.w * k;
    const offX = -((cellW - s) / 2);
    const offY = -(fullH * row + fullH * 0.055);
    return `<span class="st-face-av ${cls} hd" role="img" aria-label="${esc(stName(empId))}" style="width:${s}px;height:${s}px;background-size:${(ST_CELL.w * ST_POSES.length * k).toFixed(1)}px ${(ST_CELL.h * ST_CAST.length * k).toFixed(1)}px;background-position:${offX.toFixed(1)}px ${offY.toFixed(1)}px"></span>`;
  }

  function stShortName(emp) {
    if (emp && String(emp.id || "").toLowerCase() === "pixis") return "픽시스";
    return String((emp && (emp.display_name || emp.id)) || "대원").split(/[\s(]/)[0];
  }
  function stSprite() {
    return "/crest.svg"; // 아틀라스에 없는 대원은 조사병단 문장으로 표시
  }
  function stEmp(empId) {
    return st.employees.find((e) => e.id === empId) || null;
  }
  function stEmpProjects(empId, activeJob) {
    const projects = st.projects || [];
    const owner = st.owner || {};
    const ordered = [];
    const seen = new Set();
    if (activeJob && (activeJob.projectId || activeJob.projectName)) {
      const liveProj = activeJob.projectId ? projects.find((p) => p.id === activeJob.projectId) : null;
      const activeName = (liveProj && liveProj.name) || activeJob.projectName || "";
      if (activeName) {
        ordered.push(activeName);
        if (activeJob.projectId) seen.add(activeJob.projectId);
        seen.add(activeName);
      }
    }
    projects.forEach((p) => {
      if (owner[p.id] !== empId || !p.name) return;
      if (seen.has(p.id) || seen.has(p.name)) return;
      seen.add(p.id);
      seen.add(p.name);
      ordered.push(p.name);
    });
    const primary = ordered[0] || "";
    const extraCount = Math.max(0, ordered.length - 1);
    return {
      names: ordered,
      primary,
      extraCount,
      fullText: ordered.join(", "),
    };
  }
  function stTimeAgo(us) {
    const ms = Number(us) / 1000;
    if (!ms) return "";
    const s = (Date.now() - ms) / 1000;
    if (s < 60) return "방금";
    if (s < 3600) return `${Math.floor(s / 60)}분 전`;
    if (s < 86400) return `${Math.floor(s / 3600)}시간 전`;
    return `${Math.floor(s / 86400)}일 전`;
  }
  function stSaveAcked(changedTaskId, isAcked) {
    try {
      localStorage.setItem(ST_ACK_KEY, JSON.stringify(Array.from(st.acked).slice(-500)));
    } catch (_) {}
    if (changedTaskId && !st.demo) {
      const ackedBool = Boolean(isAcked);
      const seq = (st.ackSeq || 0) + 1;
      st.ackSeq = seq;
      if (st.ackPending) st.ackPending.set(changedTaskId, { acked: ackedBool, seq });
      return api("/api/v1/ui/acked-tasks", {
        method: "POST",
        body: JSON.stringify({ task_id: changedTaskId, acked: ackedBool }),
      })
        .catch(() => {})
        .finally(() => {
          if (st.ackPending) {
            const cur = st.ackPending.get(changedTaskId);
            if (cur && cur.seq === seq) st.ackPending.delete(changedTaskId);
          }
        });
    }
    return Promise.resolve();
  }

  function stIsChildJob(j) {
    return Boolean(j && j.parentTaskId);
  }

  // 코딩 전 단계 값(서버 autopilot.rs 의 STAGE_*) → 화면 문구.
  // 3인 회의가 실제로 열리는 것은 "council" 하나뿐이다([회의]를 붙인 일). 나머지는 엘빈 혼자 하는 단계다.
  const ST_PRE_STAGE_KO = {
    prepare: "엘빈이 준비 중",
    consult: "엘빈이 검토 중",
    advisory: "자문 받는 중",
    briefing: "엘빈이 작업 지시서 작성 중",
    council: "원탁 회의 중",
  };

  function stIsPreStage(stage) {
    return Object.prototype.hasOwnProperty.call(ST_PRE_STAGE_KO, String(stage || ""));
  }

  function stIsPreDeploy(j) {
    if (!j || j.stuck || j.status === "done" || j.isMaster) return false;
    return (
      j.autoStage === "submitting" ||
      stIsPreStage(j.autoStage) ||
      j.autoStage === "queued" ||
      j.autoStage === "waiting"
    );
  }

  function stIsBattleJob(j) {
    return !!(j && !j.isMaster && j.status === "working" && !stIsPreDeploy(j));
  }

  function stSnap5(pct) {
    return Math.max(0, Math.min(100, Math.floor(Number(pct || 0) / 5) * 5));
  }

  function stUsToMs(us) {
    const n = Number(us);
    if (!Number.isFinite(n) || n <= 0) return 0;
    return n > 1e14 ? n / 1000 : n;
  }

  // 구간별 5% 스텝업 진행률:
  // - 맡긴 일(given: 분류·접수·코딩 전 단계·대기): 0% ~ 100% (출격 직전 100%)
  // - 진행 중(working: 실제 대원 작업·검증·검수·합병): 출격 시 0%부터 새로 시작해 100%까지 상승
  function stComputeProgress5(j, nowMs) {
    if (!j) return 0;
    if (j.status === "done") return 100;
    const preDeploy = stIsPreDeploy(j);
    if (!preDeploy && j.status !== "working") return 0;
    if (j.demo) return stSnap5(j.progress);

    const now = nowMs || Date.now();
    const phase = preDeploy ? "given" : "working";
    let floor = 5;
    let ceil = 20;
    let stepSec = 10;
    let stageKey = "pre";
    let refMs = stUsToMs(j.createdAt);
    let maxCap = 95;

    if (preDeploy) {
      if (j.autoStage === "submitting") {
        floor = 5;
        ceil = 20;
        stepSec = 2;
        stageKey = "submitting";
        refMs = stUsToMs(j.createdAt) || now;
      } else if (j.autoStage === "queued") {
        floor = 20;
        ceil = 20;
        stepSec = 0;
        stageKey = "queued";
      } else if (j.autoStage === "waiting") {
        floor = 100;
        ceil = 100;
        stepSec = 0;
        stageKey = "waiting";
        maxCap = 100;
      } else {
        // 코딩 전 단계(준비·검토·자문·지시서·회의): 25% -> 95% (6초당 5%씩 부드럽게 상승)
        floor = 25;
        ceil = 95;
        stepSec = 6;
        stageKey = "pre";
        refMs = stUsToMs(j.createdAt);
      }
    } else if (j.autoStage === "merge" || j.hasMergeItem) {
      floor = 95;
      ceil = 95;
      stepSec = 0;
      stageKey = "merge";
    } else if (j.hasReview) {
      floor = 90;
      ceil = 90;
      stepSec = 0;
      stageKey = "review";
    } else if (j.hasArtifact) {
      floor = 80;
      ceil = 85;
      stepSec = 10;
      stageKey = "artifact";
      refMs = 0;
    } else if (j.hasToolExec) {
      floor = 75;
      ceil = 80;
      stepSec = 12;
      stageKey = "verify";
      refMs = 0;
    } else if (j.runState === "queued" || (!j.runId && j.autoStage === "work")) {
      floor = 5;
      ceil = 15;
      stepSec = 5;
      stageKey = "prep";
      refMs = stUsToMs(j.runCreatedAt) || stUsToMs(j.dispatchedAt);
    } else {
      floor = 15;
      ceil = 70;
      stepSec = 12;
      stageKey = "running";
      refMs = stUsToMs(j.runCreatedAt) || stUsToMs(j.dispatchedAt);
    }

    let rec = st.progressTrack.get(j.id);
    if (!rec || rec.phase !== phase) {
      // 맡긴 일(코딩 전 단계) -> 진행 중(대원 출격)으로 단계가 바뀌면 0%대부터 새로 시작한다.
      rec = { phase, maxPct: floor, stageKey, stageAt: refMs || now };
      st.progressTrack.set(j.id, rec);
    } else if (rec.stageKey !== stageKey) {
      rec.stageKey = stageKey;
      rec.stageAt = refMs || now;
    } else if (refMs && (!rec.stageAt || refMs < rec.stageAt)) {
      rec.stageAt = refMs;
    }

    let pct = floor;
    if (stepSec > 0 && ceil > floor) {
      const elapsedSec = Math.max(0, (now - (rec.stageAt || now)) / 1000);
      const steps = Math.floor(elapsedSec / stepSec);
      pct = Math.min(ceil, floor + steps * 5);
    }
    pct = stSnap5(pct);
    if (pct > rec.maxPct) rec.maxPct = pct;
    return Math.min(maxCap, Math.max(floor, rec.maxPct));
  }

  function stMakeJob(project, task, run, ownerId) {
    const isMaster = task.task_kind === "master";
    const job = {
      id: task.id,
      demo: false,
      projectId: project.id,
      projectName: project.name,
      title: task.title || "(제목 없음)",
      description: task.description || "",
      parentTaskId: task.parent_task_id || "",
      taskKind: task.task_kind || "standard",
      threadId: task.thread_id || "",
      isMaster,
      employeeId: isMaster ? ST_CHIEF : (run && run.employee_id) || ownerId || "",
      runId: run ? run.id : "",
      runState: run ? run.state : "",
      runCreatedAt: run ? run.created_at || "" : "",
      taskState: task.state,
      createdAt: task.created_at,
      status: isMaster && task.state === "active" ? "working" : "waiting",
      stuck: false,
      progress: isMaster ? 10 : 0,
      step: isMaster ? 2 : 0,
      stageLabel: isMaster ? "엘빈이 직원들에게 분담 지휘 중" : "출격 대기",
    };
    if (run && ST_RUN_WORKING.includes(run.state)) {
      job.status = "working";
      job.step = 2;
      job.progress = run.state === "queued" ? 25 : 30;
      job.stageLabel = run.state === "queued" ? "출격 준비" : "거인 대응 중";
    } else if (run && ST_RUN_DONE.includes(run.state)) {
      job.status = "done";
      job.step = 4;
      job.progress = 100;
      job.stageLabel =
        run.state === "ready_for_human_merge"
          ? "완료 · 병합 승인 대기"
          : run.state === "rejected"
            ? "합병 폐기됨"
            : run.state === "reverted"
              ? "되돌림 완료"
              : "완료";
    } else if (run) {
      job.stuck = true;
      job.step = 2;
      job.stageLabel = `막힘 · 실행 ${run.state}`;
    } else if (task.state === "blocked" || task.policy_state === "blocked") {
      job.stuck = true;
      job.step = 1;
      job.stageLabel = "막힘 · 시작 전에 멈춤";
    }
    return job;
  }

  // ---------- 자동 진행 (엘빈에게 맡긴 일: 엘빈 승인 → 직원에게 넘김 → 작업 → 검증·검수 → 자동 합병, D-032·D-034·D-046) ----------
  // 회의는 [회의]를 붙인 일에서만 열린다. 코딩 전 단계 값은 ST_PRE_STAGE_KO 참고.
  function stAutoStopKo(d) {
    const why = String((d && d.reason) || "").trim();
    const shortWhy = why ? (why.length > 160 ? `${why.slice(0, 159)}…` : why) : "";
    switch (d && d.stage) {
      case "preflight":
        return shortWhy || "작업 시작 전 환경 점검에서 멈췄습니다. (프로젝트 폴더가 Git 저장소인지 확인해 주세요.)";
      case "policy":
        return "승인이 필요한 일로 등록돼서 자동으로 돌리지 않았습니다.";
      case "prepare":
        return shortWhy
          ? `작업을 시작하기 전 준비 단계에서 멈췄습니다. (${shortWhy})`
          : "작업을 시작하기 전 준비 단계에서 멈췄습니다. 아직 작업은 시작되지 않았습니다.";
      case "consult":
        if (/402|payment|insufficient/i.test(why)) return "엘빈이 답을 정리하다가 멈췄습니다. 엘빈이 쓰는 AI가 결제 문제로 답하지 못했습니다.";
        if (/model .* is not rec/i.test(why)) return "엘빈이 답을 정리하던 중 AI 모델 조회가 일시적으로 흔들려 멈췄습니다. 다시 보내기 한 번이면 바로 복구됩니다.";
        return shortWhy ? `엘빈이 답을 정리하다가 멈췄습니다. (${shortWhy})` : "엘빈이 답을 정리하다가 멈췄습니다. 엘빈이 쓰는 AI가 제대로 답하지 못했습니다.";
      case "advisory":
        return shortWhy ? `자문을 받다가 멈췄습니다. (${shortWhy})` : "자문을 받다가 멈췄습니다. 아직 작업은 시작되지 않았습니다.";
      case "briefing":
        if (/402|payment|insufficient/i.test(why)) return "엘빈이 작업 지시서를 쓰다가 멈췄습니다. 엘빈이 쓰는 AI가 결제 문제로 답하지 못했습니다.";
        return shortWhy ? `엘빈이 작업 지시서를 쓰다가 멈췄습니다. (${shortWhy})` : "엘빈이 작업 지시서를 쓰다가 멈췄습니다. 아직 작업은 시작되지 않았습니다.";
      case "council": {
        if (/final decision is (ask_user|block)/.test(why)) return "원탁 회의 결과, 엘빈이 대표님 확인이 필요하다고 판단해 작업을 시작하지 않았습니다.";
        // stage_schema 2 이상이면 3인 회의에서 멈춘 것이다. 그 전에 쌓인 기록은 엘빈 혼자 하던 단계에서 멈춘 것도 "council"로 남아 있다.
        const sat = Number((d && d.stage_schema) || 0) >= 2;
        const where = sat ? "원탁 회의" : "코딩 전 단계";
        const ai = sat ? "회의에 쓰는 AI" : "이 단계에 쓰는 AI";
        if (/402|payment|insufficient/i.test(why)) return `${where}에서 멈췄습니다. ${ai} 하나가 결제 문제로 답하지 못했습니다.`;
        if (/model .* is not rec/i.test(why)) return `${where}에서 AI 모델 조회가 일시적으로 흔들려 멈췄습니다. 다시 보내기 한 번이면 바로 복구됩니다.`;
        return shortWhy ? `${where}에서 멈췄습니다. (${shortWhy})` : `${where}에서 멈췄습니다. ${ai}가 제대로 답하지 못했습니다.`;
      }
      case "dispatch":
        if (/no assigned employee/.test(why)) return "이 프로젝트에 담당 직원이 없어서 엘빈이 일을 넘기지 못했습니다. 프로젝트 탭에서 담당 직원을 정해 주세요.";
        if (/not in the roster/.test(why)) return "지정한 직원이 병단 명부에 없어서 일을 넘기지 못했습니다.";
        return shortWhy ? `엘빈이 직원에게 일을 넘기지 못했습니다. (${shortWhy})` : "엘빈이 직원에게 일을 넘기지 못했습니다.";
      case "work":
        if (/text-only/.test(why)) return "담당 직원의 AI가 글만 쓰는 AI라 파일을 고칠 수 없습니다. 병단 명부에서 담당을 Claude·Gemini 직원으로 바꿔 주세요.";
        if (/already has/.test(why)) return "이미 한 번 작업한 일이라 같은 일로는 다시 돌릴 수 없습니다. 아래 단추로 새로 맡겨 주세요.";
        if (/base branch|branch .* is not/.test(why)) return "프로젝트 폴더의 기준 브랜치를 찾지 못해 작업을 시작하지 못했습니다. 프로젝트 칸에서 경로를 확인해 주세요.";
        return shortWhy ? `직원 작업을 시작하지 못했습니다. (${shortWhy})` : "직원 작업을 시작하지 못했습니다.";
      case "restart":
        return "서버가 다시 켜지면서 진행 중이던 일이 멈췄습니다. 다시 보내 주세요.";
      case "cancelled":
        return "대표님이 작업을 취소했습니다. 원본 프로젝트 코드는 변경되지 않았습니다.";
      default:
        return shortWhy ? `자동 진행 중 멈췄습니다: ${shortWhy}` : "자동 진행 중 오류로 멈췄습니다.";
    }
  }

  const ST_MERGE_KO = {
    conflict: "먼저 합쳐진 다른 작업과 같은 부분을 고쳐서 자동으로 합치지 못했습니다. 아래 [충돌 자동 리베이스 · 재합병] 버튼으로 최신 코드 기준 자동 해결·재검증을 실행할 수 있습니다.",
    uncommitted_changes: "프로젝트 폴더에 아직 저장(커밋)하지 않은 변경이 같은 파일에 있어서 합치지 않았습니다. 그 변경을 커밋하거나 정리한 뒤 [합병하기]를 눌러 주세요.",
    branch_moved: "검증이 끝난 뒤 작업 내용이 바뀌어서 합치지 않았습니다. 다시 작업시켜 주세요.",
    auto_merge_off: "자동 합병이 꺼져 있어 대표님 승인을 기다립니다.",
    weakening: "원래 있던 테스트나 검사를 바꾼 부분이 있어서 자동으로 합치지 않았습니다. 아래 '합병 전에 확인할 것'을 보고, 괜찮으면 이유를 적고 합병해 주세요.",
    review_failed: "다른 AI가 검수했는데 통과하지 못해서 자동으로 합치지 않았습니다. 아래 검수 의견을 보고 합병하거나 새로 맡겨 주세요.",
    diff_guardrail: "바뀐 내용에 민감한 변경 흔적이 감지되었습니다. 아래 '참고 · 민감 영역 감지'에서 바뀐 내용을 확인해 주세요.",
    post_merge_gate_failed: "먼저 합쳐진 다른 작업과 합친 결과가 검증을 통과하지 못해서 합치지 않았습니다. 최신 코드 기준으로 다시 작업시켜 주세요.",
    other: "합병하지 못했습니다.",
  };

  // 합병 보류 종류 묶음 (서버 autopilot.rs 의 merge_problem_kind · merge_kind_needs_attention 과 같은 뜻).
  // - 주의: [합병하기]만 눌러서는 안 되는 것(다시 작업·수정하거나 사람이 내용을 먼저 봐야 한다). 묶음 보고에서 "확인 필요"로 센다.
  // - 묶음 합병 제외: 위에 해당하는 항목은 대표가 하나씩 직접 보고 처리한다.
  // - 다시 작업: 지금 브랜치를 그대로는 합칠 수 없어서 [합병하기]를 보여 주지 않는 것.
  const ST_MERGE_ATTENTION_KINDS = ["conflict", "branch_moved", "review_failed", "post_merge_gate_failed", "diff_guardrail"];
  const ST_MERGE_NO_BULK_KINDS = ST_MERGE_ATTENTION_KINDS.slice();
  const ST_MERGE_REDO_KINDS = ["conflict", "branch_moved", "post_merge_gate_failed"];
  // 최신 코드 위에서 직원이 자동으로 다시 맞추고 재검증·재합병할 수 있는 것.
  const ST_MERGE_REBASE_KINDS = ["conflict", "post_merge_gate_failed"];
  const ST_GUARD_KO = {
    secret_file: "비밀값이 들어갈 수 있는 파일",
    destructive_sql: "데이터를 지우는 SQL",
    scan_incomplete: "자동 검사가 일부를 읽지 못함",
    migration_file: "DB 마이그레이션 파일",
    payment_module: "결제·과금 코드",
    deploy_or_ci_config: "배포·CI 설정",
  };

  function stIsRealStuck(j) {
    if (!j) return false;
    if (j.merge && j.merge.status === "needs_ceo" && j.merge.kind === "auto_merge_off") return false;
    return Boolean(j.stuck || j.autoStop);
  }

  function stExtractDirtyHint(reason) {
    const m = String(reason || "").match(/touch the same files \(([^)]+)\)/);
    return m ? m[1].trim() : "";
  }

  function stApplyAutopilot(jobs, ap) {
    if (!ap) return;
    const running = {};
    (ap.running || []).forEach((r) => (running[r.task_id] = r));
    const queued = new Set(ap.queued || []);
    const last = {};
    const tierByTask = {};
    const lastTierByTask = {};
    const queuedEmpByTask = {};
    const roleReasonByTask = {};
    (ap.recent || []).forEach((r) => {
      last[r.task_id] = r;
      const rd = (r && r.detail) || {};
      const evEmp = String(rd.employee_id || rd.assign_to || "").trim();
      if (evEmp) queuedEmpByTask[r.task_id] = evEmp;
      const evReason = String(rd.role_reason || "").trim();
      if (evReason) roleReasonByTask[r.task_id] = evReason;
      // 서버가 과제별로 기억해 둔 회의 단계(마지막 이벤트에 단계가 안 실려 있어도 남는다).
      if (r.council_tier) lastTierByTask[r.task_id] = String(r.council_tier);
      if (rd.council_tier) {
        tierByTask[r.task_id] = {
          tier: String(rd.council_tier),
          number: Number(rd.council_tier_number || 0),
          label: String(rd.council_tier_label_ko || ""),
        };
      }
    });
    jobs.forEach((j) => {
      const r = running[j.id];
      const l = last[j.id];
      const d = (l && l.detail) || {};
      if (tierByTask[j.id]) {
        j.councilTier = tierByTask[j.id].tier;
        j.councilTierNumber = tierByTask[j.id].number;
        j.councilTierLabel = tierByTask[j.id].label;
      }
      j.lastCouncilTier = lastTierByTask[j.id] || (tierByTask[j.id] && tierByTask[j.id].tier) || "";
      if (roleReasonByTask[j.id]) j.roleReason = roleReasonByTask[j.id];
      const preRunEmp = (l && (d.employee_id || d.assign_to)) || queuedEmpByTask[j.id];
      if (preRunEmp && !j.runId) j.employeeId = preRunEmp;
      if (l && l.event_type === "autopilot_dispatched" && l.at) j.dispatchedAt = l.at;
      if (r) {
        if (r.employee_id) j.employeeId = r.employee_id;
        j.activeStage = r.stage;
        j.status = "working";
        j.stuck = false;
        if (stIsPreStage(r.stage)) {
          j.step = 1;
          j.stageLabel = ST_PRE_STAGE_KO[r.stage];
          j.autoStage = r.stage;
        } else if (r.stage === "waiting") {
          j.step = 2;
          j.stageLabel = j.lastCouncilTier === "tier3_full_council" ? "원탁 회의 완료 · 출격 대기" : "출격 대기";
          j.autoStage = "waiting";
        } else if (r.stage === "conflict_rebase") {
          j.step = 4;
          j.progress = 88;
          j.stageLabel = "충돌 자동 리베이스 · 재검증 중";
          j.autoStage = "conflict_rebase";
        } else if (r.stage === "merge") {
          j.step = 4;
          j.progress = 95;
          j.stageLabel = "합병 중";
          j.autoStage = "merge";
        } else if (!j.runId) {
          j.step = 2;
          j.stageLabel = "출격 준비";
          j.autoStage = "work";
        }
        return;
      }
      if (queued.has(j.id)) {
        j.status = "working";
        j.stageLabel = `${stName(ST_CHIEF)} 대기열에서 차례 기다리는 중`;
        j.autoStage = "queued";
        return;
      }
      if (!l) return;
      if (l && d.failure_reason) j.failureReason = String(d.failure_reason);
      if (l.event_type === "autopilot_master_dispatched" || l.event_type === "autopilot_master_progress" || l.event_type === "autopilot_master_aggregating" || l.event_type === "autopilot_master_retrying") {
        j.isMaster = true;
        j.employeeId = ST_CHIEF;
        j.status = "working";
        j.stuck = false;
        j.masterMeta = d;
        j.autoStage = l.event_type === "autopilot_master_aggregating" ? "merge" : "work";
        if (l.event_type === "autopilot_master_aggregating") {
          j.stageLabel = "엘빈이 결과 취합 중";
          j.progress = 95;
        } else if (l.event_type === "autopilot_master_retrying") {
          j.stageLabel = `오류 ${d.retried_count || 1}건 재시도 지휘 중`;
        } else if (typeof d.done_count === "number" && typeof d.total_count === "number") {
          j.stageLabel = `${d.total_count}명 지휘 중 (${d.done_count}/${d.total_count} 완료)`;
        } else {
          j.stageLabel = `${d.child_count || ""}명 병렬 지휘 중`;
        }
      } else if (l.event_type === "autopilot_conflict_rebase_started") {
        j.status = "working";
        j.stuck = false;
        j.step = 4;
        j.progress = 88;
        j.autoStage = "conflict_rebase";
        j.stageLabel = `충돌 자동 리베이스 중 (${d.attempt || 1}/${d.max_attempts || 2})`;
      } else if (l.event_type === "autopilot_stopped") {
        // 서버 재시작·취소 등으로 멈춘 작업은 run 상태가 잠시 남아 있더라도 더 이상 "진행 중"으로 묶어 두지 않는다.
        if (j.status === "working") j.status = "waiting";
        j.stuck = true;
        j.autoStop = d;
        j.cancelled = d.stage === "cancelled" || j.runState === "cancelled";
        j.superseded = d.stage === "restart_resumed" || d.stage === "superseded_retry";
        j.stageLabel = j.cancelled ? "취소됨" : "막힘";
      } else if (l.event_type === "autopilot_finished" && (d.master || d.final_state === "master_completed" || d.final_state === "master_partial_failed")) {
        j.isMaster = true;
        j.employeeId = ST_CHIEF;
        j.status = "done";
        j.masterCompleted = true;
        j.masterMeta = d;
        j.consultReport = String(d.report_ko || "");
        j.stuck = d.final_state === "master_partial_failed" || Number(d.failed_count || 0) > 0;
        if (Number(d.failed_count || 0) > 0) {
          j.stageLabel = `취합 완료 · ${d.succeeded_count || 0}성공 ${d.failed_count}오류`;
        } else if (Number(d.needs_merge_count || 0) > 0) {
          j.stageLabel = `취합 완료 · 합병 대기 ${d.needs_merge_count}건`;
        } else {
          j.stageLabel = `취합 완료 · ${d.total_count || d.succeeded_count || 0}건 완료`;
        }
      } else if (l.event_type === "autopilot_finished" && d.final_state === "consult_completed") {
        j.status = "done";
        j.stuck = false;
        j.consultCompleted = true;
        j.consultReport = String(d.report_ko || "");
        j.employeeId = d.employee_id || ST_CHIEF;
        j.stageLabel = "기획·보고 완료";
      } else if (l.event_type === "autopilot_finished" && d.final_state === "rerouted") {
        j.status = "done";
        j.stuck = false;
        j.rerouted = true;
        j.consultCompleted = true;
        j.consultReport = String(d.report_ko || "");
        j.stageLabel = d.rerouted_to_project_name
          ? `${d.rerouted_to_project_name}로 자율 인계됨`
          : "타 프로젝트로 자율 인계됨";
      } else if (l.event_type === "autopilot_finished" && d.merge) {
        if (j.runState === "rejected") {
          j.stuck = false;
          j.status = "done";
          j.merge = { status: "rejected" };
          j.stageLabel = "합병 폐기됨";
        } else if (j.runState === "reverted") {
          j.stuck = false;
          j.merge = { status: "reverted" };
          j.stageLabel = "되돌림 완료";
        } else if (j.runState === "merged") {
          j.stuck = false;
          j.merge = d.merge.status === "merged" ? d.merge : { status: "merged" };
          j.stageLabel = d.merge.conflict_rebased
            ? "완료 · 자동 리베이스 합병됨"
            : d.merge.status === "merged"
              ? "완료 · 자동 합병됨"
              : "완료 · 합병됨";
        } else {
          j.merge = d.merge;
          if (d.merge.status === "needs_ceo") {
            if (d.merge.kind === "auto_merge_off") {
              j.stuck = false;
              j.status = "done";
              j.stageLabel = "합병 확인 필요";
            } else {
              j.stuck = true;
              j.stageLabel = d.merge.kind === "conflict" ? "합병 충돌 · 해결 필요" : "합병 확인 필요";
            }
          } else if (d.merge.status === "merged") {
            j.stuck = false;
            j.stageLabel = d.merge.conflict_rebased ? "완료 · 자동 리베이스 합병됨" : "완료 · 자동 합병됨";
          }
        }
      }
    });
  }

  async function stLoad() {
    let dash;
    let projects;
    let employees;
    let assignments;
    let autopilot;
    let ackedResp;
    let per;
    let activeRunDetails = null;
    let todayAutomations = null;
    try {
      const snap = await api("/api/v1/stage");
      if (!snap || !snap.dashboard) throw new Error("invalid stage snapshot");
      dash = snap.dashboard;
      projects = dash.projects || [];
      employees = snap.employees || [];
      assignments = snap.assignments || [];
      autopilot = snap.autopilot || null;
      ackedResp = Array.isArray(snap.acked_task_ids) ? { task_ids: snap.acked_task_ids } : null;
      const tasksMap = snap.tasks_by_project || {};
      const runsMap = snap.runs_by_project || {};
      per = projects.map((p) => [tasksMap[p.id] || [], runsMap[p.id] || []]);
      activeRunDetails = snap.active_run_details && typeof snap.active_run_details === "object" ? snap.active_run_details : {};
      todayAutomations = snap.today_automations && typeof snap.today_automations === "object" ? snap.today_automations : null;
    } catch (_) {
      dash = await api("/api/v1/dashboard");
      projects = dash.projects || [];
      [employees, assignments, autopilot, ackedResp, todayAutomations, per] = await Promise.all([
        api("/api/v1/employees"),
        api("/api/v1/assignments").catch(() => []),
        api("/api/v1/autopilot").catch(() => null),
        api("/api/v1/ui/acked-tasks").catch(() => null),
        api("/api/v1/routines/today").catch(() => null),
        Promise.all(
          projects.map((p) =>
            Promise.all([
              api(`/api/v1/projects/${stEnc(p.id)}/tasks`),
              api(`/api/v1/projects/${stEnc(p.id)}/runs`),
            ]).catch(() => [[], []])
          )
        ),
      ]);
    }
    state.dashboard = dash;
    if (todayAutomations) {
      st.todayAutomations = todayAutomations;
    }
    if (ackedResp && Array.isArray(ackedResp.task_ids)) {
      let serverIds = ackedResp.task_ids;
      if (!st.ackedSyncedOnce) {
        st.ackedSyncedOnce = true;
        const serverSet = new Set(serverIds);
        const localOnly = Array.from(st.acked).filter((id) => id && !serverSet.has(id));
        if (localOnly.length) {
          try {
            const merged = await api("/api/v1/ui/acked-tasks", {
              method: "POST",
              body: JSON.stringify({ merge_task_ids: localOnly }),
            });
            if (merged && Array.isArray(merged.task_ids)) serverIds = merged.task_ids;
          } catch (_) {}
        }
      }
      const nextAcked = new Set(serverIds);
      if (st.ackPending && st.ackPending.size) {
        st.ackPending.forEach((entry, tid) => {
          if (entry && entry.acked) nextAcked.add(tid);
          else nextAcked.delete(tid);
        });
      }
      st.acked = nextAcked;
      try {
        localStorage.setItem(ST_ACK_KEY, JSON.stringify(Array.from(nextAcked).slice(-500)));
      } catch (_) {}
    }
    renderAlerts(dash.blocked_runs || []);
    const owner = {};
    (assignments || []).forEach((a) => {
      if (a.status === "active" && !a.task_id && !owner[a.project_id]) owner[a.project_id] = a.employee_id;
    });
    const jobs = [];
    projects.forEach((p, i) => {
      const [tasks, runs] = per[i];
      (tasks || []).forEach((t) => {
        const mine = (runs || []).filter((r) => r.task_id === t.id);
        const revMine = mine.slice().reverse();
        const run =
          revMine.find((r) => ST_RUN_WORKING.includes(r.state)) ||
          revMine.find((r) => ST_RUN_DONE.includes(r.state)) ||
          mine[mine.length - 1] ||
          null;
        jobs.push(stMakeJob(p, t, run, owner[p.id]));
      });
    });
    stApplyAutopilot(jobs, autopilot);
    // A requested reviewer can differ from the employee actually called.
    for (const j of jobs) {
      const detail = activeRunDetails?.[j.runId];
      if (detail?.active_reviewer_id && detail.run?.id === j.runId) {
        j.activeReviewerId = detail.active_reviewer_id;
      }
    }
    st.autopilot = autopilot;
    if (autopilot && typeof autopilot.auto_merge === "boolean") {
      st.autoMerge = autopilot.auto_merge;
    }
    if (autopilot && typeof autopilot.strict_review_gate === "boolean") {
      st.strictReviewGate = autopilot.strict_review_gate;
    }
    const applyRunDetail = (j, d) => {
      if (!d) return;
      if (d.run && d.run.created_at && !j.runCreatedAt) j.runCreatedAt = d.run.created_at;
      if (d.live_worktree && typeof d.live_worktree.changed_files_count === "number") {
        j.liveChangedCount = d.live_worktree.changed_files_count;
        j.liveChangedSample = Array.isArray(d.live_worktree.changed_files_sample)
          ? d.live_worktree.changed_files_sample
          : [];
      }
      if (d.merge_queue_item) j.hasMergeItem = true;
      if ((d.tool_executions || []).length) j.hasToolExec = true;
      if ((d.reviews || []).length || (d.independent_review && d.independent_review.reviewed)) {
        j.hasReview = true;
        j.step = 3;
        j.stageLabel = "검수 중";
      } else if ((d.artifacts || []).length) {
        j.hasArtifact = true;
        j.step = 3;
        j.stageLabel = "결과물 제출 · 검수 대기";
      } else if ((d.tool_executions || []).length) {
        j.step = 3;
        j.stageLabel = "검증 테스트 중";
      }
    };
    await Promise.all(
      jobs
        .filter((j) => j.status === "working" && j.runId)
        .map(async (j) => {
          try {
            const cached = activeRunDetails && activeRunDetails[j.runId];
            const d = cached || (await api(`/api/v1/runs/${stEnc(j.runId)}`));
            applyRunDetail(j, d);
          } catch (_) {}
        })
    );
    const nowMs = Date.now();
    jobs.forEach((j) => {
      if (j.status === "working" && !j.isMaster) {
        j.progress = stComputeProgress5(j, nowMs);
      } else if (!j.isMaster) {
        st.progressTrack.delete(j.id);
      }
    });
    stLinkMasterChildren(jobs);
    st.projects = projects;
    st.employees = (employees || []).filter((e) => !isOrgSeatId(e.id));
    // Keep the pixel-art village uncluttered and strictly exclude legacy ghost/hidden seats.
    st.cast = st.employees.filter((e) => !ST_HIDDEN.has(e.id) && !isOrgSeatId(e.id));
    st.owner = owner;
    st.realJobs = jobs;
    renderAlerts(state.lastBlockedRuns || []);
    v2Notify.checkTransitions(jobs);
    v2Notify.checkAutomations(st.todayAutomations);
    stSyncBellBadge();
  }

  function stSyncBellBadge() {
    if (!els.bellCount) return;
    const approvalCount = stCounts().approval;
    const autoAlertCount = stAutomationAlertItems().length;
    const totalCount = approvalCount + autoAlertCount;
    els.bellCount.textContent = totalCount > 99 ? "99+" : String(totalCount);
    els.bellCount.hidden = !totalCount;
  }

  // ---------- 캐릭터 ----------
  function stCreateActor(emp) {
    const el = document.createElement("button");
    el.type = "button";
    el.className = "actor";
    el.dataset.st = "actor";
    el.dataset.emp = emp.id;
    const castRow = ST_CAST.indexOf(String(emp.id).toLowerCase());
    const spriteHtml = castRow >= 0
      ? `<span class="actor-sprite hd" style="background-size:${ST_POSES.length * 100}% ${ST_CAST.length * 100}%"></span>`
      : `<img class="actor-sprite" src="${esc(stSprite(emp.id))}" alt="" draggable="false">`;
    el.innerHTML = `<span class="actor-mark"></span>${spriteHtml}<span class="actor-tag"></span><span class="bubble" hidden></span>`;
    const walkArt = castRow >= 0 ? ST_CAST_POSES[ST_CAST[castRow]] || [] : [];
    if (walkArt.includes("walkA") && walkArt.includes("walkB")) el.classList.add("has-walk");
    if (walkArt.includes("sleep")) el.classList.add("has-sleep"); // 조는 그림은 키가 작아 Zz 위치를 낮춘다
    el.style.setProperty("--phase", stRand(0, 6.2).toFixed(2)); // 대원마다 제자리 애니메이션 박자를 서로 어긋나게 시작한다
    const wire = document.createElement("i");
    wire.className = "wire";
    wire.hidden = true;
    return {
      id: emp.id,
      emp,
      el,
      wire,
      markEl: el.querySelector(".actor-mark"),
      tagEl: el.querySelector(".actor-tag"),
      spriteEl: el.querySelector(".actor-sprite"),
      castRow,
      poses: (castRow >= 0 && ST_CAST_POSES[ST_CAST[castRow]]) || [],
      pose: "",
      act: ST_TABLE_CHAIRS.has(emp.id) ? "specialty" : "calm",
      phaseOff: stRand(0, 12),
      blinkAt: stRand(1.2, 5.2),
      blinkEnd: 0,
      dblBlinkAt: 0,
      habit: ST_TABLE_CHAIRS.has(emp.id) || Math.random() < 0.65,
      cheerT: 0,
      saluteT: 0, // 심장을 바쳐라 경례 남은 시간
      saluteDelay: 0, // 엘빈 구령 뒤 경례까지 시차
      saluteDur: 0, // 시차 후 유지할 경례 시간
      saluteRally: false, // 엘빈 전원 구령 경례 여부
      saluteLine: "", // 경례 시차 후 띄울 대사
      saluteCrest: false, // 경례 시차 후 띄울 조사병단 문장 여부
      bubbleEl: el.querySelector(".bubble"),
      sayT: 0, // 말풍선 남은 시간
      hold: 0, // 제자리에 서 있을 남은 시간 (지시 듣기·보고)
      expectT: 0, // 보고하러 오는 대원을 기다리는 시간
      hurry: false, // 지시·보고하러 갈 때는 조금 빨리 걷는다
      task: null, // 마을 안 임무: 지시 대기(await-brief) / 보고(report)
      missionId: "", // 이번에 출격한 작업
      home: null, // 자기 자리
      trip: null, // 산책 중이면 { phase: "go" | "stay" | "back", t }
      nextStroll: 0, // 다음 산책을 생각해 볼 시각
      greetT: 0, // 인사하는 남은 시간
      at: 2,
      vel: 0,
      loc: "",
      mode: "idle",
      x: 50,
      y: 70,
      face: 1,
      tilt: 0,
      path: [],
      wait: stRand(0.5, 5),
      rest: false,
      leaving: false,
      pace: stRand(0.85, 1.2),
      theta: stRand(0, 6.28),
      orbit: stRand(0.75, 1.1),
      rad: stRand(0, 4),
      enter: 1,
      sx: 0,
      sy: 0,
      ret: 0,
      rx: 0,
      ry: 0,
      side: 1,
      job: null,
      flagJob: null,
      stuckJob: null,
      sig: "",
    };
  }

  function stPaintActor(a) {
    const name = stShortName(a.emp);
    const inBattle = a.loc === "battle" || a.loc === "returning";
    const isWorking = stIsBattleJob(a.job) || inBattle || a.leaving;
    const isApproval = !isWorking && !!(a.flagJob || a.stuckJob);
    const dotCls = isWorking ? "dot-work" : isApproval ? "dot-wait" : "dot-idle";
    const proj = stEmpProjects(a.id, a.job);
    const roleShort = ST_ROLE_BY_ID[String(a.id || "").toLowerCase()] || "";
    const subPrimary = roleShort || proj.primary;
    const subExtra = roleShort ? 0 : proj.extraCount;
    const sig = [
      name,
      subPrimary,
      subExtra,
      proj.fullText,
      a.loc,
      dotCls,
      a.job && a.job.id,
      a.job && Math.floor(a.job.progress),
      a.flagJob && a.flagJob.id,
      a.stuckJob && a.stuckJob.id,
    ].join("|");
    if (sig === a.sig) return;
    a.sig = sig;
    const dotHtml = `<i class="actor-dot ${dotCls}" aria-hidden="true"></i>`;
    const projSubHtml = subPrimary
      ? `<span class="actor-tag-sub"><span class="actor-proj">${esc(subPrimary)}</span>${subExtra ? `<span class="actor-proj-more">+${subExtra}</span>` : ""}</span>`
      : "";
    if (inBattle && a.job) {
      const pct = Math.floor(a.job.progress);
      a.tagEl.innerHTML = `<span class="actor-tag-main">${dotHtml}<b>${esc(name)}</b><i class="st-bar"><u style="width:${pct}%"></u></i><em>${pct}%</em></span>${projSubHtml}`;
    } else {
      a.tagEl.innerHTML = `<span class="actor-tag-main">${dotHtml}<b>${esc(name)}</b></span>${projSubHtml}`;
    }
    a.tagEl.classList.toggle("has-project", !!subPrimary);
    let mark = `<span class="mk mk-zz">Zz</span>`;
    // 이 표시를 누르면 상태창에 그 일의 내용이 열린다.
    if (!inBattle && a.flagJob) mark = `<span class="mk mk-done" title="눌러서 결과 보기">✓ 완료</span>`;
    else if (!inBattle && a.stuckJob) mark = `<span class="mk mk-stuck" title="눌러서 막힌 이유 보기">! 막힘</span>`;
    a.markEl.innerHTML = mark;
    a.el.classList.toggle("flagged", !inBattle && isApproval);
    a.el.classList.toggle("in-battle", inBattle);
    const roleAndProj = [roleShort, proj.fullText].filter(Boolean).join(" · ");
    const projSuffix = roleAndProj ? ` (${roleAndProj})` : "";
    const label = inBattle && a.job
      ? `${name}${projSuffix} 출격 중 ${Math.floor(a.job.progress)}%: ${a.job.title}`
      : isApproval
        ? `${name}${projSuffix} 확인 대기: ${(a.flagJob || a.stuckJob).title}`
        : a.id === ST_CHIEF
          ? `${name}${projSuffix} 대기 중 (더블클릭: 전원 심장을 바쳐라)`
          : `${name}${projSuffix} 대기 중`;
    a.el.setAttribute("aria-label", label);
    a.el.title = label;
  }

  function stChooseInPlaceAct(a, initial) {
    if (ST_TABLE_CHAIRS.has(a.id)) {
      a.rest = false;
      const r = Math.random();
      if (r < 0.58) {
        a.act = "specialty";
        a.habit = true;
        a.wait = stRand(8, 15);
        if (!initial && ST_QUIRK_LABELS[a.id] && Math.random() < 0.45) stVillagePop(a, ST_QUIRK_LABELS[a.id]);
      } else if (r < 0.82) {
        a.act = "relax";
        a.habit = false;
        a.wait = stRand(5.5, 10);
        if (!initial && Math.random() < 0.3) stVillagePop(a, "휴식");
      } else {
        a.act = "nod";
        a.habit = true;
        a.wait = stRand(5, 9);
      }
      return;
    }
    const sleepProb = ST_NO_SLEEP.has(a.id) ? 0 : ST_SLEEPY.has(a.id) ? 0.16 : 0.05;
    if (!a.rest && sleepProb > 0 && Math.random() < (initial ? sleepProb * 0.4 : sleepProb)) {
      a.rest = true;
      a.habit = false;
      a.act = "sleep";
      a.wait = stRand(12, 20);
      return;
    }
    a.rest = false;
    const pool = [
      ["specialty", a.id === "sasha" ? 56 : 42],
      ["calm", 16],
      ["relax", 12],
      ["scan", ST_PATROL.has(a.id) || a.id === "eld" || a.id === "annie" || a.id === "ymir" ? 16 : 8],
      ["hum", a.id === "sasha" || a.id === "historia" || a.id === "petra" || a.id === "connie" ? 13 : 6],
      ["nod", 10],
      ["stretch", !initial && !ST_BENCH_SITTERS.has(a.id) ? 8 : 0],
    ].filter((c) => c[1] > 0 && (c[0] === "specialty" || c[0] !== a.act));
    const total = pool.reduce((s, c) => s + c[1], 0);
    let pick = Math.random() * total;
    let chosen = "specialty";
    for (const [name, w] of pool) {
      pick -= w;
      if (pick <= 0) {
        chosen = name;
        break;
      }
    }
    a.act = chosen;
    a.habit = chosen === "specialty" || chosen === "hum" || chosen === "nod";
    if (chosen === "stretch") {
      a.wait = stRand(2.1, 2.7);
      if (!initial && Math.random() < 0.65) stVillagePop(a, "정비");
    } else if (chosen === "specialty") {
      a.wait = stRand(8, 15);
      if (!initial && ST_QUIRK_LABELS[a.id] && Math.random() < 0.5) stVillagePop(a, ST_QUIRK_LABELS[a.id]);
    } else if (chosen === "hum") {
      a.wait = stRand(5.5, 9.5);
      if (!initial && Math.random() < 0.65) stVillagePop(a, "흥얼");
    } else if (chosen === "relax") {
      a.wait = stRand(5, 9);
    } else if (chosen === "scan") {
      a.wait = stRand(5, 8.5);
    } else if (chosen === "nod") {
      a.wait = stRand(4.5, 8);
    } else {
      a.wait = stRand(5.5, 10);
    }
  }

  function stPlace(a, want) {
    a.leaving = false;
    a.path = [];
    if (want === "battle") {
      a.loc = "battle";
      a.missionId = a.job ? a.job.id : "";
      a.b = null;
      a.snapBattle = true;
      st.dom.battleLayer.appendChild(a.el);
      st.dom.battleLayer.appendChild(a.wire);
    } else {
      a.loc = "village";
      a.mode = "idle";
      a.x = a.home.x;
      a.y = a.home.y;
      a.at = a.home.n;
      a.trip = null;
      stChooseInPlaceAct(a, true);
      a.wait = stRand(4, 14);
      // 화면을 열면 2초 뒤부터 1~2명만 차분하게 돌길을 거닐도록 출발 시각을 넉넉히 펼친다.
      a.nextStroll = st.clock + 1.8 + ((Math.max(0, a.castRow) * 7) % 16) * 2.1 + stRand(0, 1.2);
      a.wire.hidden = true;
      stClearGhosts(a);
      st.dom.villageLayer.appendChild(a.el);
    }
  }

  function stVillagePop(a, text, force) {
    if (ST_REDUCED || st.catchup || !st.dom.villageLayer || a.loc !== "village") return;
    if (!force) {
      if (st.clock < (st.nextPopAt || 4)) return;
      st.nextPopAt = st.clock + stRand(12, 20);
    }
    const fx = document.createElement("i");
    fx.className = "v-pop";
    fx.style.left = `${a.x.toFixed(2)}%`;
    fx.style.top = `${(a.y - 11.8).toFixed(2)}%`;
    fx.textContent = text;
    st.dom.villageLayer.appendChild(fx);
    setTimeout(() => fx.remove(), 1850);
  }

  function stVillagePopCrest(a, force) {
    if (ST_REDUCED || st.catchup || !st.dom.villageLayer || a.loc !== "village") return;
    if (!force && st.clock < (st.nextPopAt || 4)) return;
    const fx = document.createElement("i");
    fx.className = "v-pop is-crest";
    fx.style.left = `${a.x.toFixed(2)}%`;
    fx.style.top = `${(a.y - 12.2).toFixed(2)}%`;
    fx.innerHTML = `<img src="/crest.svg" alt="" aria-hidden="true">`;
    st.dom.villageLayer.appendChild(fx);
    setTimeout(() => fx.remove(), 1850);
  }

  function stGateGuard() {
    for (const gid of ["miche", "jean", "eld"]) {
      const g = st.actors.get(gid);
      if (g && g.loc === "village" && !g.leaving && !g.job && !g.task && g.sayT <= 0 && g.y < 36) return g;
    }
    return null;
  }

  function stRoute(a, want) {
    if (want === "battle") {
      if (a.loc === "village" && !a.leaving) {
        if (stNeedsBrief(a)) {
          // 패키지 3 (②단계): 담당 대원이 중앙 전략 원탁 앞으로 달려와 엘빈 단장의 출정 명령을 받고 출발한다.
          if (!a.task || a.task.kind !== "summon-brief") {
            a.trip = null;
            a.rest = false;
            a.habit = false;
            a.hurry = true;
            a.sentOff = false;
            a.task = { kind: "summon-brief", jobId: a.job.id, phase: "go", t: 0 };
            stWalkTo(a, { x: ST_WAR_FRONT.x + stRand(-2.2, 2.2), y: ST_WAR_FRONT.y, n: ST_WAR_FRONT.n }, true);
          }
          return;
        }
        if (a.task) return; // 브리핑·보고를 마친 뒤에 출발한다
        a.trip = null;
        a.leaving = true;
        a.sentOff = false;
        a.rest = false;
        a.habit = false;
        a.hurry = false;
        stWalkTo(a, { x: ST_GATE.x, y: ST_GATE.y, n: 0 });
      }
    } else if (a.loc === "battle") {
      a.loc = "returning";
      a.ret = 0;
      a.rx = a.x;
      a.ry = a.y;
      a.wire.hidden = true;
    } else if (a.loc === "village" && a.leaving) {
      a.leaving = false;
      stWalkTo(a, a.home, true);
    }
  }

  function stClearGhosts(a) {
    if (!a.ghostPool) return;
    a.ghostPool.forEach((g) => g.remove());
    a.ghostPool = null;
    a.ghostIdx = 0;
  }

  function stEnterBattle(a) {
    a.loc = "battle";
    a.missionId = a.job ? a.job.id : "";
    a.leaving = false;
    a.b = null;
    a.hitStop = 0;
    a.ghostT = 0;
    a.pt = "";
    a.snapBattle = false;
    a.x = -6;
    a.y = stRand(28, 55);
    st.dom.battleLayer.appendChild(a.el);
    st.dom.battleLayer.appendChild(a.wire);
    stPaintActor(a);
    stFireFlare("green");
    if (st.followId === a.id) stSetScene("battle", true);
  }

  function stReturnHome(a) {
    a.loc = "village";
    a.x = ST_GATE.x;
    a.y = ST_GATE.y;
    a.tilt = 0;
    a.hitStop = 0;
    a.ghostT = 0;
    a.pt = "";
    stClearGhosts(a);
    a.at = 0;
    a.path = [];
    a.rest = false;
    a.sentOff = false;
    // 패키지 3 (③단계): 성문을 통과해 복귀할 때 성문 보초가 맞이하고, 원탁 정면으로 걸어가 완료 보고한다.
    const guard = stGateGuard();
    if (guard && guard !== a) {
      guard.face = a.x < guard.x ? -1 : 1;
      stSay(guard, stShortName(a.emp), stPickLine("guard:welcome", ST_GUARD_WELCOME_LINES), 2.3);
    }
    const mission = st.jobs.find((j) => j.id === a.missionId);
    const finished = mission && mission.status === "done" && !st.acked.has(mission.id) && !st.reported.has(mission.id);
    const chief = stChiefHome();
    if (finished && chief && chief !== a && !ST_REDUCED) {
      a.task = { kind: "report", jobId: mission.id, phase: "go", t: 0 };
      a.justBack = false;
      a.hurry = true;
      stWalkTo(a, { x: ST_WAR_FRONT.x + stRand(-1.8, 1.8), y: ST_WAR_FRONT.y, n: ST_WAR_FRONT.n }, true);
    } else {
      if (finished) st.reported.add(mission.id);
      a.justBack = true;
      stWalkTo(a, a.home, true);
    }
    a.wire.hidden = true;
    st.dom.villageLayer.appendChild(a.el);
    stPaintActor(a);
    if (st.followId === a.id) {
      st.followId = "";
      stSetScene("village", true);
    }
  }

  function stTickVillage(a, dt) {
    if (a.saluteDelay > 0) {
      a.saluteDelay -= dt;
      if (a.saluteDelay <= 0) {
        a.saluteDelay = 0;
        if (!a.leaving && !(a.flagJob || a.stuckJob)) {
          a.saluteT = Math.max(a.saluteT, a.saluteDur || 3.8);
          a.rest = false;
          if (a.saluteLine) {
            stSay(a, "", a.saluteLine, Math.min(3.5, a.saluteT));
          } else if (a.saluteCrest) {
            stVillagePopCrest(a, true);
          }
        }
        a.saluteLine = "";
        a.saluteCrest = false;
      }
    }
    if (a.saluteT > 0) {
      a.saluteT -= dt;
      if (a.saluteT <= 0) {
        a.saluteT = 0;
        a.saluteRally = false;
      } else if (!a.task && !a.leaving) {
        // 심장을 바쳐라 경례 중에는 걷기·잡동작을 잠시 멈추고 각 잡은 자세를 유지한다.
        a.rest = false;
        return;
      }
    }
    if (a.playPoseT > 0) {
      a.playPoseT -= dt;
      if (a.playPoseT <= 0) {
        a.playPoseT = 0;
        a.playPose = "";
      }
    }
    if (a.playHopT > 0) {
      a.playHopT = Math.max(0, a.playHopT - dt);
    }
    if (a.hangout && (a.task || a.job || a.leaving || a.flagJob || a.stuckJob || a.hurry || a.saluteT > 0)) {
      stLeaveHangout(a, false);
    }
    if (a.greetT > 0) {
      a.greetT -= dt; // 인사하는 동안은 걸음을 멈춘다
      return;
    }
    if (stCanGreet(a)) stTryGreet(a);
    if (a.task) stTickTask(a, dt);
    // 패키지 3 (③단계): 출격 대원이 성문 앞을 지날 때 보초가 배웅하고 녹색 신호탄을 올린다.
    if (a.leaving && !a.sentOff && a.y < 30.0 && Math.abs(a.x - ST_NODES[1].x) < 6) {
      a.sentOff = true;
      stFireFlare("green", 50);
      const guard = stGateGuard();
      if (guard && guard !== a) {
        guard.face = a.x < guard.x ? -1 : 1;
        const gLines = ST_GUARD_SEND_LINES[guard.id] || ST_GUARD_SEND_LINES.jean;
        stSay(guard, stShortName(a.emp), stPickLine(`guard:send:${guard.id}`, gLines), 2.4);
      }
    }
    if (a.mode === "walk") {
      const p = a.path[0];
      if (!p) {
        a.mode = "idle";
        a.wait = 1;
        return;
      }
      const px = (p.x - a.x) * 16;
      const py = (p.y - a.y) * 9;
      const d = Math.hypot(px, py);
      // 출발할 때 서서히 빨라지고, 마지막 지점 앞에서 서서히 느려진다.
      // 출정 85 · 지시/보고 58 · 산책이나 먼 길 36 · 자기 자리에서 한두 걸음 26
      const base = (a.leaving ? 85 : a.hurry ? 58 : a.trip || a.path.length > 1 || d > 80 ? 36 : 26) * a.pace;
      const lastStop = a.path.length === 1 && !a.leaving;
      const target = lastStop && d < 32 ? base * Math.max(0.35, d / 32) : base;
      a.vel += (target - a.vel) * Math.min(1, dt * 6);
      const step = Math.max(a.vel, 9) * dt;
      a.walkSegT = (a.walkSegT || 0) + dt;
      // 실제 이동량 감시: 정말로 걸음이 막혀 0.6초 동안 이동이 거의 없을 때만 제자리에서 그대로 멈춘다 (좌표 순간이동 없음).
      a.stallT = (a.stallT || 0) + dt;
      let stalled = false;
      if (a.stallT >= 0.6) {
        const moved = Math.hypot(a.x - (a.stallX ?? a.x), a.y - (a.stallY ?? a.y));
        if (a.walkSegT > 0.65 && moved < 0.25) stalled = true;
        a.stallT = 0;
        a.stallX = a.x;
        a.stallY = a.y;
      }
      const stopOnStall = !a.leaving && a.path.length === 1 && stalled;
      if (a.path.length > 1 && (d < 18 || stalled)) {
        a.at = p.n;
        a.walkSegT = 0;
        a.stallT = 0;
        a.stallX = a.x;
        a.stallY = a.y;
        a.path.shift();
      } else if (d <= step || stopOnStall) {
        if (d <= step) {
          a.x = p.x;
          a.y = p.y;
          a.parked = false;
        } else {
          // 막혀서 멈출 때도 p 좌표로 확 튀지 않고 지금 발이 닿아 있는 자리에서 자연스럽게 멈춘다.
          a.parked = true;
        }
        a.at = p.n;
        a.vel = 0;
        a.walkSegT = 0;
        a.stallT = 0;
        a.path.shift();
        if (!a.path.length) {
          if (a.leaving) {
            stEnterBattle(a);
            return;
          }
          a.mode = "idle";
          a.hurry = false;
          if (a.justBack && a.flagJob) a.cheerT = 2.8; // 일 끝내고 돌아와 자리 잡으면 만세
          a.justBack = false;
          a.rest = false;
          if (a.hangout && a.hangout.phase === "go") {
            a.hangout.phase = "here";
            a.face = a.hangout.cx < a.x ? -1 : 1;
            a.act = "nod";
            a.wait = stRand(3.0, 5.5);
          } else if (a.trip && a.trip.phase === "go") {
            a.trip.phase = "stay"; // 산책 간 곳에서 잠깐 머물며 제자리 행동을 한다
            a.trip.t = stRand(4.5, 7.5);
            stChooseInPlaceAct(a, true);
          } else if (a.trip) {
            a.trip = null; // 산책에서 돌아왔다
            a.nextStroll = st.clock + stRand(22, 42);
            stChooseInPlaceAct(a, false);
          } else {
            stChooseInPlaceAct(a, false);
          }
        }
      } else {
        a.x += ((px / d) * step) / 16;
        a.y += ((py / d) * step) / 9;
        a.stride = (a.stride || 0) + step; // 걸은 거리. 걷기 그림과 몸 들썩임을 이 거리에 맞춘다.
        // 거의 위아래로만 걸을 때는 좌우 방향을 뒤집지 않는다 (옆으로 살짝 밀릴 때 좌우로 깜빡이는 것 방지).
        if (Math.abs(px) > Math.max(4, Math.abs(py) * 0.3)) a.face = px < 0 ? -1 : 1;
      }
    } else {
      if (a.cheerT > 0) a.cheerT -= dt;
      if (a.expectT > 0) a.expectT -= dt;
      // 제자리에 서 있거나 앉아 있는 대원의 자연스러운 눈 깜빡임 (단발·2연속 깜빡임)
      if (a.dblBlinkAt > 0 && st.clock >= a.dblBlinkAt) {
        a.dblBlinkAt = 0;
        a.blinkEnd = st.clock + 0.15;
      } else if (st.clock >= a.blinkAt) {
        a.blinkEnd = st.clock + 0.17;
        a.dblBlinkAt = Math.random() < 0.28 ? st.clock + 0.28 : 0;
        a.blinkAt = st.clock + stRand(2.8, 6.4);
      }
      if (a.hold > 0) {
        // 지시를 듣거나 보고하는 중: 그 자리에 서 있는다.
        a.hold -= dt;
        a.rest = false;
        return;
      }
      if (a.task || a.expectT > 0) return;
      if (a.hangout) {
        // 옹기종기 소모임 중: 모임 중심을 바라보며 대화·놀기 애니메이션을 유지한다.
        if (a.hangout.phase === "here") {
          a.face = a.hangout.cx < a.x ? -1 : 1;
          a.rest = false;
        }
        return;
      }
      // 자기 자리에서 멀리 있으면 먼저 자리로 돌아간다 (지시·보고·출정에서 돌아온 뒤).
      if (!a.trip && !a.parked && Math.hypot((a.home.x - a.x) * 16, (a.home.y - a.y) * 9) > 45) {
        a.rest = false;
        stWalkTo(a, a.home, true);
        return;
      }
      if (a.flagJob || a.stuckJob) return; // 확인을 기다리는 동안은 제자리에 서 있는다
      if (a.trip) {
        // 순찰 간 곳에서 잠깐 머물다가 자기 자리로 돌아간다.
        if (a.trip.phase !== "stay") {
          a.trip = null;
        } else {
          a.trip.t -= dt;
          if (a.trip.t <= 0) {
            a.trip.phase = "back";
            stWalkTo(a, a.home, true);
          }
        }
        return;
      }
      const onChair = ST_TABLE_CHAIRS.has(a.id);
      if (!onChair && !a.rest && st.clock >= a.nextStroll) {
        // 전용 돌길 둘레로 1~2명만 한가롭게 산책하고, 벤치 대원(미카사·사샤)은 자기 벤치를 지킨다.
        const walkers = stVillageWalkers();
        const trips = stActiveStrollers();
        const chance = ST_BENCH_SITTERS.has(a.id) ? 0.08 : walkers < 1 ? 0.9 : 0.55;
        if (walkers < 2 && trips < 2 && Math.random() < chance) {
          const dest = stPickFreeStroll(a);
          if (dest) {
            a.habit = false;
            a.act = "calm";
            a.trip = { phase: "go", t: 0 };
            a.nextStroll = st.clock + stRand(32, 58);
            stWalkTo(a, dest, true);
            return;
          }
        }
        a.nextStroll = st.clock + stRand(8, 18);
      }
      a.wait -= dt;
      if (a.wait > 0) return;
      // 제자리에서 옆으로 걸어 나가는 미세 이동(walk)을 없애고, 다양한 제자리 애니메이션(특기 2프레임·기지개·휴식·두리번·콧노래·졸기 등)으로 전환한다.
      stChooseInPlaceAct(a, false);
      if (onChair && a.sayT <= 0 && Math.random() < 0.12) {
        const lines = ST_CHAT_LINES[a.id];
        if (lines && lines.length) stSay(a, "", stPickLine(`chat:${a.id}`, lines), 2.7);
      }
    }
  }

  // ---------- 지시 전달 · 보고 ----------
  // 흐름: 일이 생기면 총괄(엘빈)이 담당 대원에게 걸어가 말풍선으로 지시 → 대원 출정 →
  //       돌아온 대원이 총괄에게 걸어가 보고 → 대원 머리 위 "✓ 완료"를 대표가 눌러 내용을 보고 확인한다.

  function stChiefHome() {
    const c = st.actors.get(ST_CHIEF);
    return c && c.loc === "village" && !c.leaving ? c : null;
  }

  function stNeedsBrief(a) {
    if (ST_REDUCED || !a.job || st.briefed.has(a.job.id) || a.id === ST_CHIEF) return false;
    return !!stChiefHome();
  }

  function stPlainTitle(job) {
    return String(job.title || "").replace(/^\[시연\]\s*/, "");
  }

  function stSay(a, to, text, secs) {
    const me = stShortName(a.emp);
    const head = to && to !== me ? `${esc(me)} ▸ ${esc(to)}` : esc(me);
    a.bubbleEl.innerHTML = `<small>${head}</small><span>${esc(text)}</span>`;
    a.bubbleEl.hidden = false;
    a.sayT = secs;
    a.el.classList.add("speaking");
  }

  function stHush(a) {
    a.sayT = 0;
    a.bubbleEl.hidden = true;
    a.el.classList.remove("speaking");
  }

  // 상대 바로 옆(오는 쪽)에 가서 선다.
  function stWalkNear(a, target) {
    const side = a.x < target.x ? -1 : 1;
    a.hurry = true;
    a.rest = false;
    stWalkTo(a, { x: stClamp(target.x + side * 3.6, 6, 94), y: target.y + 0.4, n: target.at }, true);
  }

  function stEndReport(a, k) {
    st.reported.add(k.jobId);
    a.task = null;
    a.hold = 0;
    a.hurry = false;
    a.justBack = false;
    stWalkTo(a, a.home, true);
  }

  function stTickTask(a, dt) {
    const k = a.task;
    k.t += dt;
    const c = stChiefHome();
    if (k.kind === "summon-brief") {
      if (!a.job) {
        a.task = null;
        a.hold = 0;
        a.hurry = false;
        return;
      }
      if (!c || (k.phase === "go" && k.t > 9)) {
        st.briefed.add(a.job.id);
        a.task = null;
        a.hold = 0;
        a.hurry = false;
        stRoute(a, "battle");
        return;
      }
      if (k.phase === "go") {
        if (a.mode === "walk" && Math.hypot((ST_WAR_FRONT.x - a.x) * 16, (ST_WAR_FRONT.y - a.y) * 9) > 26) return;
        a.path = [];
        a.mode = "idle";
        a.vel = 0;
        a.hurry = false;
        k.phase = "talk";
        k.t = 0;
        c.hold = Math.max(c.hold, 2.1);
        c.saluteT = Math.max(c.saluteT, 1.9);
        c.saluteRally = false;
        a.saluteT = Math.max(a.saluteT, 2.0);
        a.saluteRally = false;
        const orderFn = stPickLine("brief:order", ST_BRIEF_ORDER_LINES);
        const deployList = ST_DEPLOY_LINES[a.id];
        const deployLine = Array.isArray(deployList) ? stPickLine(`deploy:${a.id}`, deployList) : deployList || "심장을 바쳐! 출정합니다!";
        stSay(c, stShortName(a.emp), orderFn(stPlainTitle(a.job)), 2.2);
        stSay(a, "", deployLine, 2.1);
        a.hold = 2.0;
      } else if (k.t >= 2.0) {
        st.briefed.add(a.job.id);
        a.task = null;
        a.hold = 0;
        stRoute(a, "battle");
      }
      return;
    }
    if (k.kind === "await-brief") {
      if (!a.job) {
        a.task = null;
        a.hold = 0;
      } else if (k.t > 18 || !c) {
        st.briefed.add(a.job.id);
        a.task = null;
        a.hold = 0;
        stRoute(a, "battle");
      }
      return;
    }
    const job = st.jobs.find((j) => j.id === k.jobId);
    if (!job || !c || st.acked.has(k.jobId) || (k.phase === "go" && k.t > 22)) {
      stEndReport(a, k);
      return;
    }
    if (k.phase === "go") {
      if (!st.errand) c.expectT = 0.6;
      if (a.mode === "walk" && Math.hypot((ST_WAR_FRONT.x - a.x) * 16, (ST_WAR_FRONT.y - a.y) * 9) > 32) return;
      a.path = [];
      a.mode = "idle";
      a.vel = 0;
      k.phase = "talk";
      k.t = 0;
      a.hurry = false;
      c.hold = Math.max(c.hold, 2.8);
      a.saluteT = Math.max(a.saluteT, 2.6);
      a.saluteRally = false;
      const doneFn = stPickLine("report:done", ST_REPORT_DONE_LINES);
      stSay(a, stShortName(c.emp), doneFn(stPlainTitle(job)), 2.8);
      stSay(c, stShortName(a.emp), stPickLine("report:reply", ST_REPORT_REPLY_LINES), 2.6);
      a.hold = 2.8;
    } else if (k.t >= 2.8) {
      stEndReport(a, k);
    }
  }

  function stTickChief(dt) {
    const c = stChiefHome();
    if (!c) {
      st.errand = null;
      return;
    }
    const e = st.errand;
    if (e) {
      e.t += dt;
      const w = st.actors.get(e.id);
      if (!w || w.loc !== "village" || !w.job || !w.task || w.task.kind !== "await-brief") {
        st.errand = null;
        c.hurry = false;
        return;
      }
      if (e.phase === "go") {
        if (c.mode === "walk" && e.t < 16) return;
        // 도착: 마주 보고 지시한다.
        e.phase = "talk";
        e.t = 0;
        c.path = [];
        c.mode = "idle";
        c.vel = 0;
        c.hurry = false;
        c.rest = false;
        c.face = w.x < c.x ? -1 : 1;
        w.face = c.x < w.x ? -1 : 1;
        c.hold = 2.8;
        stSay(c, stShortName(w.emp), stPlainTitle(w.job), 2.8);
      } else if (e.t >= 2.8) {
        st.briefed.add(w.job.id);
        w.task = null;
        w.hold = 0;
        const deployList = ST_DEPLOY_LINES[w.id];
        const deployLine = Array.isArray(deployList) ? stPickLine(`deploy:${w.id}`, deployList) : deployList || "출정합니다!";
        stSay(w, "", deployLine, 2.0);
        stRoute(w, "battle");
        st.errand = null;
        c.wait = 1.2;
      }
      return;
    }
    if (c.hold > 0) return; // 보고를 받는 중
    while (st.briefQ.length) {
      const w = st.actors.get(st.briefQ.shift());
      if (w && w.loc === "village" && w.job && w.task && w.task.kind === "await-brief") {
        st.errand = { id: w.id, phase: "go", t: 0 };
        c.path = []; // 하던 걸음을 멈추고 지금 자리에서 바로 대원에게 간다
        stWalkNear(c, w);
        return;
      }
    }
  }

  // ---------- 전장 연출 (B안: 입체기동 풀패키지) ----------
  // 대원: 짧은 공중 숨 고르기 → 3종 코스(급강하/올려베기/고속선회) 돌진 → 히트스톱 타격 → 숲 나무 갈고리 이탈 → (확률로 즉시 2연격 콤보).
  // 거인: 천천히 걸어 다니다가 가끔 대원에게 팔을 휘두르고(대원은 나무로 회피), 베이면 순간 경직 후 크게 휘청이며 증기를 뿜는다.

  // 배경 거대나무 숲(bg-battle.webp)의 기둥 앵커 좌표(%) — 이탈·선회 시 와이어를 쏘는 지점
  const ST_TREE_ANCHORS = [
    { x: 8, y: 20 },
    { x: 20, y: 16 },
    { x: 34, y: 18 },
    { x: 50, y: 15 },
    { x: 61, y: 19 },
    { x: 78, y: 16 },
    { x: 91, y: 20 },
  ];
  const ST_ATTACK_STYLES = ["dive", "uppercut", "swoop"];

  function stPickTreeAnchor(preferX, side) {
    const targetX = stClamp(preferX + side * stRand(6, 16), 6, 94);
    let best = ST_TREE_ANCHORS[0];
    let bestD = Infinity;
    for (let i = 0; i < ST_TREE_ANCHORS.length; i += 1) {
      const p = ST_TREE_ANCHORS[i];
      const d = Math.abs(p.x - targetX) + stRand(0, 5);
      if (d < bestD) {
        bestD = d;
        best = p;
      }
    }
    return { x: best.x + stRand(-1.2, 1.2), y: stClamp(best.y + stRand(-4, 7), 10, 34) };
  }

  function stPickAttackStyle(prev) {
    const pool = ST_ATTACK_STYLES.filter((s) => s !== prev);
    return pool[Math.floor(Math.random() * pool.length)] || "swoop";
  }

  // 거인 몸 위의 한 지점(%). k = 발끝에서부터의 높이 비율 (0.88 머리, 0.8 목덜미)
  function stTitanPoint(t, k) {
    return {
      x: t.x + t.leanX + Math.sin(t.leanRad) * t.h * k * 0.5625,
      y: t.y - t.lift - Math.cos(t.leanRad) * t.h * k,
    };
  }

  // 대원이 떠서 기다리거나 이탈해 도달하는 자리: 거인 머리 기준 옆·위/아래쪽
  function stHoverOffset(t, side, high, style) {
    const half = t.h * 0.19;
    const dx = side * (half + stRand(4.5, 11.5));
    if (style === "dive") return { dx, dy: stRand(-17, -10) };
    if (style === "uppercut") return { dx, dy: stRand(-2, 8) };
    return { dx, dy: high ? stRand(-14, -5) : stRand(-10, 4) };
  }

  function stBattlePhase(a, t, phase, T) {
    const b = a.b || (a.b = { side: Math.random() < 0.5 ? -1 : 1, off: { dx: 0, dy: 0 }, style: "swoop", comboLeft: 0 });
    const prevPhase = b.phase;
    b.phase = phase;
    b.t = 0;
    b.bob = 0;
    b.titanId = t.id;
    b.p0 = { x: a.x, y: a.y };
    b.cdy = 0;
    const head = stTitanPoint(t, 0.88);
    if (phase === "enter") {
      b.style = stPickAttackStyle("");
      b.off = stHoverOffset(t, b.side, true, b.style);
      b.T = 1.9;
      b.cdy = -9;
      b.anchor = stPickTreeAnchor(head.x + b.off.dx, b.side);
    } else if (phase === "hover") {
      // 비행 자체는 부드럽게 유지하고, 공중 대기 텀만 짧게(0.35~0.75초) 줄인다.
      b.T = T || stRand(0.35, 0.75);
      if (!b.anchor) b.anchor = stPickTreeAnchor(a.x, b.side);
    } else if (phase === "swing") {
      b.style = stPickAttackStyle(b.style);
      const isCombo = prevPhase === "retreat";
      b.T = isCombo ? stRand(0.48, 0.58) : stRand(0.52, 0.64);
      b.cdy = b.style === "dive" ? -9 : b.style === "uppercut" ? 13 : 9.5;
      b.anchor = null; // 돌진 중에는 거인 목덜미·어깨로 와이어를 팽팽히 건다
      const nape = stTitanPoint(t, 0.8);
      stOdmBurst(a, nape.x - a.x, nape.y - a.y, isCombo ? 3 : 2);
    } else if (phase === "retreat") {
      b.side = -b.side; // 거인을 지나쳐 반대편으로 부드럽게 솟구친다
      const isAce = a.id === "levi" || a.id === "mikasa";
      if (!b.comboLeft && Math.random() < (isAce ? 0.5 : 0.34)) {
        b.comboLeft = 1; // 34~50% 확률로 8자 선회하듯 유려하게 2연격 연결
      }
      const nextStyle = b.comboLeft > 0 ? stPickAttackStyle(b.style) : b.style;
      b.off = stHoverOffset(t, b.side, b.style !== "uppercut", nextStyle);
      b.T = b.comboLeft > 0 ? stRand(0.52, 0.64) : stRand(0.62, 0.78);
      b.cdy = b.style === "dive" ? 11 : b.style === "uppercut" ? -12 : -10;
      b.anchor = stPickTreeAnchor(head.x + b.off.dx, b.side);
      if (st.scene === "battle") {
        stFx("hook-spark", b.anchor.x, b.anchor.y, 340);
        stOdmBurst(a, head.x + b.off.dx - a.x, head.y + b.off.dy - a.y, 2);
      }
    } else if (phase === "dodge") {
      b.comboLeft = 0;
      b.off = { dx: b.side * (t.h * 0.19 + stRand(10, 15)), dy: stRand(-17, -9) };
      b.T = 0.54;
      b.cdy = -4;
      b.anchor = stPickTreeAnchor(a.x, b.side);
      if (st.scene === "battle") {
        stFx("hook-spark", b.anchor.x, b.anchor.y, 340);
        stOdmBurst(a, b.side * 10, -8, 3);
      }
    }
  }

  function stFx(cls, x, y, ms, vars, text) {
    if (ST_REDUCED || st.catchup || st.scene !== "battle" || !st.dom.battleLayer) return;
    const fx = document.createElement("i");
    fx.className = cls;
    fx.style.left = `${x.toFixed(2)}%`;
    fx.style.top = `${y.toFixed(2)}%`;
    if (vars) Object.keys(vars).forEach((k) => fx.style.setProperty(k, vars[k]));
    if (text) fx.textContent = text;
    st.dom.battleLayer.appendChild(fx);
    setTimeout(() => fx.remove(), ms);
  }

  function stSteam(x, y, n, spread) {
    if (st.scene !== "battle") return;
    for (let i = 0; i < n; i += 1) {
      stFx("steam", x + stRand(-spread, spread), y + stRand(-spread, spread * 0.6), 1400, {
        "--dx": `${stRand(-2.5, 2.5).toFixed(1)}cqw`,
        "--sz": `${stRand(3.5, 6.8).toFixed(1)}cqh`,
        "--dl": `${(i * 0.07).toFixed(2)}s`,
      });
    }
  }

  // 강제 레이아웃(offsetWidth) 없이 Web Animations API 합성 스레드에서만 흔든다
  function stStageShake(soft) {
    if (ST_REDUCED || !st.dom.world || typeof st.dom.world.animate !== "function") return;
    const frames = soft
      ? [
          { translate: "0 0" },
          { translate: "-2px 1.2px", offset: 0.3 },
          { translate: "1.8px -1px", offset: 0.65 },
          { translate: "0 0" },
        ]
      : [
          { translate: "0 0" },
          { translate: "-4px 2px", offset: 0.2 },
          { translate: "4px -3px", offset: 0.4 },
          { translate: "-3px 2px", offset: 0.65 },
          { translate: "2px -1px", offset: 0.85 },
          { translate: "0 0" },
        ];
    st.dom.world.animate(frames, { duration: soft ? 200 : 320, easing: "ease-out" });
  }

  function stTitanLightning(t) {
    if (ST_REDUCED || st.catchup || !st.dom.battleLayer) return;
    const x = stClamp(t.x, 12, 88);
    const bolt = document.createElement("div");
    bolt.className = "st-lightning";
    bolt.style.setProperty("--x", `${x.toFixed(1)}%`);
    bolt.style.setProperty("--h", `${stClamp(t.y, 60, 96).toFixed(1)}%`);
    bolt.innerHTML = `<svg viewBox="0 0 100 300" preserveAspectRatio="none" aria-hidden="true">
      <polyline points="54,0 38,68 62,112 34,185 58,225 46,300" fill="none" stroke="#fffbe0" stroke-width="7" stroke-linecap="round" stroke-linejoin="round"/>
      <polyline points="54,0 38,68 62,112 34,185 58,225 46,300" fill="none" stroke="#ffd447" stroke-width="14" stroke-linecap="round" stroke-linejoin="round" opacity="0.45"/>
      <polyline points="38,68 18,108" fill="none" stroke="#fff2a6" stroke-width="3.5" stroke-linecap="round"/>
      <polyline points="62,112 84,154" fill="none" stroke="#fff2a6" stroke-width="3.5" stroke-linecap="round"/>
    </svg>`;
    const flash = document.createElement("div");
    flash.className = "st-lightning-flash";
    flash.style.setProperty("--x", `${x.toFixed(1)}%`);
    st.dom.battleLayer.appendChild(flash);
    st.dom.battleLayer.appendChild(bolt);
    stSteam(x, t.y - t.h * 0.35, 7, 5.2);
    if (st.scene === "battle") {
      stStageShake();
      v2Notify.playLightning();
    }
    setTimeout(() => {
      bolt.remove();
      flash.remove();
    }, 700);
  }

  function stOdmGas(a, vx, vy) {
    if (ST_REDUCED || st.catchup || st.scene !== "battle" || !st.dom.battleLayer) return;
    const len = Math.max(1, Math.hypot(vx, vy));
    const dx = (-vx / len) * stRand(1.6, 3.2);
    const dy = (-vy / len) * stRand(1.3, 2.7);
    stFx("st-gas", a.x - (vx / len) * 1.1, a.y - 3.6 - (vy / len) * 0.6, 580, {
      "--dx": `${dx.toFixed(2)}cqw`,
      "--dy": `${dy.toFixed(2)}cqh`,
      "--sz": `${stRand(2.0, 3.5).toFixed(1)}cqh`,
    });
  }

  // 급가속·방향 전환 순간 압축 가스를 한 번에 터뜨린다
  function stOdmBurst(a, vx, vy, count) {
    if (ST_REDUCED || st.catchup || st.scene !== "battle" || !st.dom.battleLayer) return;
    const len = Math.max(1, Math.hypot(vx, vy));
    const ux = -vx / len;
    const uy = -vy / len;
    const n = count || 3;
    for (let i = 0; i < n; i += 1) {
      const spreadX = stRand(-1.2, 1.2);
      const spreadY = stRand(-1.0, 1.0);
      stFx("st-gas is-burst", a.x + ux * 1.0 + stRand(-0.6, 0.6), a.y - 3.6 + uy * 0.6 + stRand(-0.5, 0.5), 480, {
        "--dx": `${(ux * stRand(2.2, 4.2) + spreadX).toFixed(2)}cqw`,
        "--dy": `${(uy * stRand(1.8, 3.4) + spreadY).toFixed(2)}cqh`,
        "--sz": `${stRand(2.6, 4.6).toFixed(1)}cqh`,
      });
    }
  }

  // 고속 입체기동 중 대원 뒤에 남는 만화풍 잔상(3칸 재사용 풀 — 매번 DOM 생성/삭제 없음)
  function stAfterimage(a) {
    if (ST_REDUCED || st.catchup || st.scene !== "battle" || !st.dom.battleLayer) return;
    const isHd = a.castRow >= 0;
    if (!a.ghostPool) {
      a.ghostPool = [];
      a.ghostIdx = 0;
      for (let i = 0; i < 3; i += 1) {
        const g = document.createElement("span");
        g.className = isHd ? "st-ghost hd" : "st-ghost";
        if (isHd) {
          g.style.backgroundSize = `${ST_POSES.length * 100}% ${ST_CAST.length * 100}%`;
        } else if (a.spriteEl && a.spriteEl.src) {
          const img = document.createElement("img");
          img.src = a.spriteEl.src;
          img.alt = "";
          g.appendChild(img);
        }
        st.dom.battleLayer.appendChild(g);
        a.ghostPool.push(g);
      }
    }
    const g = a.ghostPool[a.ghostIdx % a.ghostPool.length];
    a.ghostIdx += 1;
    const s = isHd ? 0.85 : 0.75;
    const flip = a.pf || a.face || 1;
    const tilt = Math.round(a.tilt || 0);
    g.style.transform = `translate3d(${((a.x / 100) * st.W).toFixed(2)}px, ${((a.y / 100) * st.H).toFixed(2)}px, 0) translate(-50%, -100%) scale(${s.toFixed(3)}) scaleX(${flip}) rotate(${tilt}deg)`;
    if (isHd) {
      g.style.backgroundPosition = a.spriteEl.style.backgroundPosition;
    }
    if (typeof g.animate === "function") {
      g.animate([{ opacity: 0.3 }, { opacity: 0 }], { duration: 280, easing: "ease-out", fill: "forwards" });
    }
  }

  // 대원의 칼이 목덜미를 지나갔다
  function stHit(t, side, attackerId, style, isComboFinish) {
    const isAce = attackerId === "levi" || attackerId === "mikasa";
    t.flinch = isAce ? 1.3 : isComboFinish ? 1.2 : 1.08;
    t.flinchSide = side;
    t.hitStop = 0; // 끊김 없이 부드럽게 베고 지나가도록 정지 경직 제거
    const p = stTitanPoint(t, 0.8);
    if (st.scene === "battle") {
      const arcBase = style === "dive" ? 38 : style === "uppercut" ? -34 : 16;
      stFx("arc-slash", p.x, p.y, 300, {
        "--rot": `${(side * arcBase + stRand(-10, 10)).toFixed(0)}deg`,
        "--sx": String(side),
      });
      stFx("slash", p.x, p.y, 320, { "--rot": `${(-side * stRand(18, 44)).toFixed(0)}deg` });
      const sparkN = isAce ? 4 : 3;
      for (let i = 0; i < sparkN; i += 1) {
        const ang = stRand(0, Math.PI * 2);
        const dist = stRand(3.2, 7.2);
        stFx("hit-spark", p.x, p.y, 300, {
          "--dx": `${(Math.cos(ang) * dist).toFixed(2)}cqw`,
          "--dy": `${(Math.sin(ang) * dist * 0.85).toFixed(2)}cqh`,
          "--rot": `${((ang * 180) / Math.PI).toFixed(0)}deg`,
        });
      }
      if (isAce) {
        // 리바이 · 미카사 전용 초고속 회전 베기(스핀 슬래시)
        stFx("spin-slash", p.x, p.y, 440);
        stSteam(p.x, p.y, 3, 2.5);
        stStageShake(false);
      } else {
        stSteam(p.x, p.y, 2, 1.9);
        if (isComboFinish) stStageShake(true);
      }
      v2Notify.playOdmSlash(isAce);
    }
    t.el.classList.add("hit");
    setTimeout(() => t.el.classList.remove("hit"), 160);
  }

  // 거인이 팔을 휘두른 순간: 대원이 근처에 떠 있으면 급히 피한다
  function stTitanStrike(t) {
    const a = t.attacker;
    const s = t.atkSide;
    if (a && a.loc === "battle" && a.b && a.b.phase === "hover") {
      stFx("swipe", a.x - s * 1.5, a.y - 3.5, 420, { "--side": String(s) });
      stFx("fx-pop", a.x, a.y - 10, 700, null, "!");
      stBattlePhase(a, t, "dodge");
    } else {
      const hand = stTitanPoint(t, 0.62);
      stFx("swipe", hand.x + s * t.h * 0.2, hand.y, 420, { "--side": String(s) });
    }
  }

  function stTickTitan(t, dt) {
    if (t.hitStop > 0) {
      t.hitStop = Math.max(0, t.hitStop - dt);
      return;
    }
    const attacking = t.atk >= 0;
    if (!attacking && t.state === "walk") {
      const dx = t.tx - t.x;
      const stepLen = t.speed * dt;
      if (Math.abs(dx) <= stepLen) {
        t.x = t.tx;
        t.state = "idle";
        t.wait = stRand(1.5, 4.5);
      } else {
        t.dir = dx < 0 ? -1 : 1;
        t.x += t.dir * stepLen;
      }
      t.step += dt * 2.7;
    } else if (!attacking) {
      t.wait -= dt;
      if (t.wait <= 0) {
        t.tx = stClamp(t.hx + stRand(-5, 5), 20, 84);
        t.speed = stRand(1.2, 2);
        t.state = "walk";
      }
      t.step += dt * 0.9;
    }
    const walking = t.state === "walk" && !attacking;
    // 걸을 때는 한 발씩 딛듯 기우뚱하며 살짝 들썩이고, 서 있을 때는 숨쉬듯 천천히 흔들린다.
    let lean = walking ? Math.sin(t.step) * 2.4 + t.dir * 1.4 : Math.sin(t.step) * 0.7;
    const liftWant = walking ? Math.abs(Math.sin(t.step)) * 0.9 : 0;
    t.lift += (liftWant - t.lift) * Math.min(1, dt * 8);
    t.breath = 1 + Math.sin(t.step * 1.3) * 0.006;
    let shift = 0;
    if (attacking) {
      // 뒤로 젖혔다가(준비) → 대원 쪽으로 확 숙이며 휘두르고 → 천천히 돌아온다
      t.atk += dt;
      const p = t.atk / 1.0;
      const s = t.atkSide;
      if (p < 0.4) {
        lean += -s * 5 * stEase(p / 0.4);
      } else if (p < 0.58) {
        const q = (p - 0.4) / 0.18;
        lean += s * (-5 + 17 * q);
        shift = s * 1.8 * q;
      } else {
        const q = stEase(Math.min(1, (p - 0.58) / 0.42));
        lean += s * 12 * (1 - q);
        shift = s * 1.8 * (1 - q);
      }
      if (!t.atkDone && p >= 0.5) {
        t.atkDone = true;
        stTitanStrike(t);
      }
      if (p >= 1) {
        t.atk = -1;
        t.nextAtk = stRand(4.2, 7.5);
      }
    } else {
      t.nextAtk -= dt;
      if (t.nextAtk <= 0) {
        const a = t.attacker;
        if (a && a.loc === "battle" && a.b && a.b.phase === "hover" && a.b.T - a.b.t > 0.18) {
          t.atk = 0;
          t.atkDone = false;
          t.atkSide = a.x < t.x ? -1 : 1;
        } else {
          t.nextAtk = 0.25;
        }
      }
    }
    if (t.flinch > 0) {
      t.flinch = Math.max(0, t.flinch - dt * 2.6);
      const f2 = t.flinch * t.flinch;
      lean += -t.flinchSide * 8.5 * f2;
      shift += -t.flinchSide * 1.3 * f2;
    }
    t.leanRad += ((lean * Math.PI) / 180 - t.leanRad) * Math.min(1, dt * 15);
    t.leanX += (shift - t.leanX) * Math.min(1, dt * 15);
  }

  function stTickBattle(a, dt) {
    const t = a.job ? st.titans.get(a.job.id) : null;
    if (!t || t.dying) {
      // 상대할 거인이 없으면 제자리에서 떠 있는다.
      if (a.snapBattle) {
        a.x = stRand(30, 70);
        a.y = stRand(30, 46);
        a.snapBattle = false;
      }
      a.b = null;
      a.hitStop = 0;
      a.el.classList.remove("is-slashing");
      a.tilt += (0 - a.tilt) * Math.min(1, dt * 6);
      if (!a.wire.hidden) a.wire.hidden = true;
      return;
    }
    t.attacker = a;
    if (!a.b || a.b.titanId !== t.id) {
      if (a.snapBattle) {
        // 화면을 처음 열었을 때: 날아오는 과정 없이 바로 대기 자리에
        a.snapBattle = false;
        stBattlePhase(a, t, "hover");
        a.b.off = stHoverOffset(t, a.b.side, false, a.b.style);
        const h0 = stTitanPoint(t, 0.88);
        a.x = h0.x + a.b.off.dx;
        a.y = h0.y + a.b.off.dy;
      } else {
        stBattlePhase(a, t, "enter");
      }
    }
    const b = a.b;
    b.t += dt;
    const head = stTitanPoint(t, 0.88);
    let nx;
    let ny;
    let done = false;
    if (b.phase === "hover") {
      b.bob += dt;
      nx = head.x + b.off.dx + Math.sin(b.bob * 1.45) * 0.45;
      ny = head.y + b.off.dy + Math.sin(b.bob * 2.15) * 0.85;
      done = b.t >= b.T;
    } else {
      const tt = Math.min(1, b.t / b.T);
      // 부드러운 가감속 곡선: 접근은 매끄럽게 가속하고, 이탈·회피는 탄력 있게 서서히 감속한다
      const u =
        b.phase === "swing"
          ? 0.18 * tt + 0.82 * tt * tt
          : b.phase === "enter"
            ? stEase(tt)
            : 1 - (1 - tt) * (1 - tt) * (1 - tt);
      let target;
      if (b.phase === "swing") {
        const nape = stTitanPoint(t, 0.8);
        target = { x: nape.x + b.side * 1.4, y: nape.y };
      } else {
        target = { x: head.x + b.off.dx, y: head.y + b.off.dy };
      }
      const cx = (b.p0.x + target.x) / 2;
      const cy = (b.p0.y + target.y) / 2 + b.cdy;
      const k = 1 - u;
      nx = k * k * b.p0.x + 2 * k * u * cx + u * u * target.x;
      ny = k * k * b.p0.y + 2 * k * u * cy + u * u * target.y;
      done = tt >= 1;
    }
    ny = stClamp(ny, 29, 88);
    // 왼쪽 위 표지판·날짜·주요 업무 상자 밑으로 들어가지 않게 한다.
    nx = stClamp(nx, ny < 47 ? 27 : 15, 86);
    const vx = (nx - a.x) * 16;
    const vy = (ny - a.y) * 9;
    const speed = Math.hypot(vx, vy) / Math.max(dt, 0.001);
    if (b.phase === "hover") a.face = t.x + t.leanX < nx ? -1 : 1; // 거인을 바라본다
    else if (Math.abs(vx) > 0.02) a.face = vx < 0 ? -1 : 1;
    // 기울기 = 내려가는 각도(양수면 머리가 아래로). 급격히 꺾이지 않게 부드럽게 따라간다.
    const want = speed > 11 ? stClamp((Math.atan2(vy, Math.abs(vx)) * 180) / Math.PI, -36, 36) * 0.88 : 0;
    a.tilt += (want - a.tilt) * Math.min(1, dt * 8.5);
    a.x = nx;
    a.y = ny;
    if (b.phase !== "hover" && speed > 18) {
      a.gasT = (a.gasT || 0) - dt;
      if (a.gasT <= 0) {
        a.gasT = 0.11;
        stOdmGas(a, vx, vy);
      }
      // 고속 돌진·이탈·회피 중 부드러운 잔상 생성 (재사용 풀)
      const ghostActive =
        (b.phase === "swing" && b.t > b.T * 0.25) ||
        (b.phase === "retreat" && b.t < b.T * 0.45) ||
        b.phase === "dodge";
      if (ghostActive && speed > 22) {
        a.ghostT = (a.ghostT || 0) - dt;
        if (a.ghostT <= 0) {
          const busyScale = st.titans.size >= 4 ? 1.5 : 1;
          a.ghostT = 0.095 * busyScale;
          stAfterimage(a);
        }
      }
    }
    if (done) {
      if (b.phase === "hover") {
        stBattlePhase(a, t, "swing");
      } else if (b.phase === "swing") {
        const isComboFinish = !!b.inCombo;
        b.inCombo = false;
        stHit(t, b.side, a.id, b.style, isComboFinish);
        // 멈칫거림 없이 베고 그대로 반대편 나무로 유려하게 솟구친다
        stBattlePhase(a, t, "retreat");
      } else if (b.phase === "retreat" && b.comboLeft > 0) {
        // 2연격 콤보: 부드럽게 방향을 틀어 8자 선회로 재돌입
        b.comboLeft -= 1;
        b.inCombo = true;
        stBattlePhase(a, t, "swing");
      } else {
        stBattlePhase(a, t, "hover", b.phase === "dodge" ? stRand(0.28, 0.48) : 0);
      }
    }
    if (!(b.phase === "enter" && b.t < b.T * 0.35)) {
      // 돌진 시에는 거인 목덜미에, 이탈·대기·회피 시에는 숲 속 거대 나무 줄기에 와이어를 건다
      const targetPt = b.phase === "swing" ? stTitanPoint(t, 0.8) : b.anchor || stTitanPoint(t, 0.8);
      const ax = a.x;
      const ay = a.y - 3.5;
      const dxp = ((targetPt.x - ax) / 100) * st.W;
      const dyp = ((targetPt.y - ay) / 100) * st.H;
      if (a.wire.hidden) a.wire.hidden = false;
      a.wire.classList.toggle("is-taut", b.phase === "swing" || b.phase === "dodge");
      // 와이어는 길이 100px 짜리 선을 늘이고 돌려서 그린다(배치 계산 없음).
      a.wire.style.transform = `translate3d(${((ax / 100) * st.W).toFixed(1)}px, ${((ay / 100) * st.H).toFixed(1)}px, 0) rotate(${Math.atan2(dyp, dxp).toFixed(3)}rad) scaleX(${(Math.hypot(dxp, dyp) / 100).toFixed(3)})`;
    } else if (!a.wire.hidden) {
      a.wire.hidden = true;
    }
  }

  function stTickReturn(a, dt) {
    a.ret = Math.min(1, a.ret + dt / 1.9);
    const e = stEase(a.ret);
    a.x = a.rx + (108 - a.rx) * e;
    a.y = a.ry + (10 - a.ry) * e;
    a.face = 1;
    a.tilt = -14;
    if (a.ret >= 1) stReturnHome(a);
  }

  // 지금 상황에 맞는 자세. 그 자세 그림이 없는 대원은 서 있는 모습(또는 비행)으로 대신한다.
  function stPickPose(a) {
    const has = (p) => a.poses.includes(p);
    if (a.loc !== "village") {
      const b = a.b;
      const slashing = b && ((b.phase === "swing" && b.t > b.T * 0.6) || (b.phase === "retreat" && b.t < b.T * 0.22));
      if (slashing && has("slash")) return "slash";
      return has("fly") ? "fly" : "idle";
    }
    // 손 드는 자세는 오직 확인 대기(flagJob / stuckJob) 상태일 때만 한다 (대표 요청 2026-12-03).
    if ((a.flagJob || a.stuckJob) && has("raise")) return "raise";
    if (a.saluteT > 0 && has("salute")) return "salute";
    if (a.mode === "walk") {
      // 걷기 그림 두 장을 한 걸음(ST_STRIDE)마다 번갈아 보여 준다.
      // 시간이 아니라 걸은 거리에 맞추므로 천천히 걸으면 발도 천천히, 빨리 걸으면 빨리 바뀌어 발이 미끄러져 보이지 않는다.
      if (has("walkA") && has("walkB")) return Math.floor((a.stride || 0) / ST_STRIDE) % 2 ? "walkA" : "walkB";
      return "idle";
    }
    if ((a.rest || a.act === "sleep") && has("sleep")) return "sleep";
    const blinking = st.clock < (a.blinkEnd || 0);
    const spec = ST_HABIT_SPEC[a.id] || { a: 1.8, b: 1.4, anim: "calm" };
    const cycle = spec.a + spec.b;
    const inFrameB = ((st.clock + (a.phaseOff || 0)) % cycle) >= spec.a;
    const nearSeat = ST_TABLE_CHAIRS.has(a.id) && a.home && Math.hypot((a.home.x - a.x) * 16, (a.home.y - a.y) * 9) < 18;
    if (nearSeat) {
      if (a.act === "relax" && has("relax")) return "relax";
      if (a.act === "specialty" && inFrameB && has("habitB")) return "habitB";
      if (blinking && has("idleB")) return "idleB";
      return has("habit") ? "habit" : "idle";
    }
    if (a.hold > 0) {
      return blinking && has("idleB") ? "idleB" : "idle";
    }
    if (a.playPose && a.playPoseT > 0 && a.playPose !== "raise" && has(a.playPose)) return a.playPose;
    if (a.act === "stretch" && has("cheer")) return "cheer";
    if (a.act === "relax" && has("relax")) return "relax";
    if (a.act === "specialty" || a.act === "hum") {
      if (inFrameB && has("habitB")) return "habitB";
      if (has("habit")) return "habit";
    }
    if (a.act === "nod") {
      const nodSlot = ((st.clock + (a.phaseOff || 0)) % 3.4);
      if (nodSlot > 2.4 && has("habitB")) return "habitB";
      if (blinking && has("idleB")) return "idleB";
      return has("habit") ? "habit" : "idle";
    }
    if (a.act === "scan") {
      const scanSlot = ((st.clock + (a.phaseOff || 0)) % 4.2);
      if (scanSlot > 2.8 && has("habit")) return "habit";
      if ((blinking || (scanSlot > 1.3 && scanSlot < 1.65)) && has("idleB")) return "idleB";
      return "idle";
    }
    if (blinking && has("idleB")) return "idleB";
    return "idle";
  }

  function stSetPose(a, pose) {
    if (a.pose === pose) return;
    a.pose = pose;
    const rows = ST_CAST.length;
    a.spriteEl.style.backgroundPosition = `${(ST_POSES.indexOf(pose) / (ST_POSES.length - 1)) * 100}% ${rows > 1 ? (a.castRow / (rows - 1)) * 100 : 0}%`;
  }

  // 위치는 left/top 이 아니라 transform 으로 옮긴다. 배치 계산·다시 그리기 없이
  // 합성 단계에서만 움직여서 끊기지 않고, 픽셀 사이 위치도 부드럽게 표현된다.
  // 나머지 속성은 값이 바뀔 때만 쓴다.
  function stApply(a) {
    const inVillage = a.loc === "village";
    // 전장에서는 거인이 커 보이도록 대원을 작게 그린다 (대표 피드백: 전장 캐릭터가 너무 크다).
    const s = inVillage ? stDepthScale(a.y) : a.castRow >= 0 ? 0.85 : 0.75;
    const el = a.el;
    const tf = `translate3d(${((a.x / 100) * st.W).toFixed(2)}px, ${((a.y / 100) * st.H).toFixed(2)}px, 0) translate(-50%, -100%) scale(${s.toFixed(3)})`;
    if (tf !== a.pt) {
      a.pt = tf;
      el.style.transform = tf;
    }
    // 전장에서는 대원과 이름표가 거인·거인 이름표에 가리지 않게 항상 앞에 둔다.
    const z = (inVillage ? 0 : 3000) + (a.sayT > 0 ? 6000 : 0) + Math.round(a.y * 10); // 말하는 대원은 맨 앞
    if (z !== a.pz) {
      a.pz = z;
      el.style.zIndex = String(z);
    }
    let flip = a.face;
    if (a.castRow >= 0) {
      const pose = stPickPose(a);
      stSetPose(a, pose);
      // 옆모습 그림(걷기·비행·베기)만 가는 방향으로 뒤집는다. 정면 그림은 모두 그대로 둔다.
      if (pose !== "walkA" && pose !== "walkB" && pose !== "fly" && pose !== "slash") flip = 1;
    }
    if (flip !== a.pf) {
      a.pf = flip;
      el.style.setProperty("--f", String(flip));
    }
    const cheering = inVillage && ((!!(a.flagJob || a.stuckJob) && a.cheerT > 0) || (!!a.hangout && a.playPose === "cheer" && a.playPoseT > 0));
    if (cheering !== a.pc) {
      a.pc = cheering;
      el.classList.toggle("cheering", cheering);
    }
    const saluting = inVillage && a.saluteT > 0 && !(a.flagJob || a.stuckJob);
    if (saluting !== a.psal) {
      a.psal = saluting;
      el.classList.toggle("saluting", saluting);
    }
    const rallySalute = saluting && !!a.saluteRally;
    if (rallySalute !== a.pral) {
      a.pral = rallySalute;
      el.classList.toggle("salute-rally", rallySalute);
    }
    const inPlaceActive = inVillage && (a.mode === "idle" || saluting) && !(a.flagJob || a.stuckJob) && a.greetT <= 0;
    const spec = ST_HABIT_SPEC[a.id];
    const actKey = !inPlaceActive
      ? ""
      : saluting
        ? "salute"
        : a.rest || a.act === "sleep"
          ? "sleep"
          : a.hold > 0
            ? "calm"
            : a.act === "specialty"
              ? (spec && spec.anim) || "calm"
              : a.act || "calm";
    if (actKey !== a.pact) {
      a.pact = actKey;
      if (actKey) el.dataset.act = actKey;
      else delete el.dataset.act;
    }
    const inHabit = inPlaceActive && (a.pose === "habit" || a.pose === "habitB");
    if (inHabit !== a.ph) {
      a.ph = inHabit;
      el.classList.toggle("in-habit", inHabit);
    }
    const r = inVillage ? 0 : Math.round(a.tilt);
    if (r !== a.pr) {
      a.pr = r;
      el.style.setProperty("--r", `${r}deg`);
    }
    const o = inVillage ? Math.round(stClamp((a.y - ST_GATE.y + 0.6) / 5, 0, 1) * 20) / 20 : 1;
    if (o !== a.po) {
      a.po = o;
      el.style.opacity = String(o);
    }
    const walking = inVillage && a.mode === "walk" && a.greetT <= 0 && !saluting;
    const greeting = inVillage && (a.greetT > 0 || (a.playHopT || 0) > 0);
    if (greeting !== a.pg) {
      a.pg = greeting;
      el.classList.toggle("greeting", greeting);
    }
    if (walking !== a.pw) {
      a.pw = walking;
      el.classList.toggle("walking", walking);
    }
    // 걸음마다 몸이 살짝 오르내린다: 발이 땅에 닿는 순간(그림이 바뀔 때) 가장 낮고, 한 걸음 중간에 가장 높다.
    const bob = walking && a.castRow >= 0 ? Math.round(Math.sin((((a.stride || 0) / ST_STRIDE) % 1) * Math.PI) * 8) : 0;
    if (bob !== (a.pbob || 0)) {
      a.pbob = bob;
      a.spriteEl.style.translate = bob ? `0 ${(-bob * 0.05).toFixed(2)}cqh` : "";
    }
    const resting = inVillage && a.mode === "idle" && !saluting && (a.rest || a.act === "sleep");
    if (resting !== a.prs) {
      a.prs = resting;
      el.classList.toggle("resting", resting);
    }
  }

  function stApplyTitan(t) {
    const tf = `translate3d(${(((t.x + t.leanX) / 100) * st.W).toFixed(2)}px, ${((t.y / 100) * st.H).toFixed(2)}px, 0) translate(-50%, -100%)`;
    if (tf !== t.pt) {
      t.pt = tf;
      t.el.style.transform = tf;
    }
    // 몸통: 발끝을 축으로 기울고(걷기·공격·움찔), 걸음마다 살짝 들썩이고, 숨쉬듯 늘었다 줄어든다.
    const btf = `translateY(${(-(t.lift / 100) * st.H).toFixed(2)}px) rotate(${(t.leanRad * 57.2958).toFixed(2)}deg) scaleY(${t.breath.toFixed(4)})`;
    if (btf !== t.pbt) {
      t.pbt = btf;
      t.bodyEl.style.transform = btf;
    }
  }

  // ---------- 거인 (작업 1건 = 거인 1마리) ----------
  function stCreateTitan(job) {
    const saved = (ui.titans || {})[job.id]; // 페이지를 다시 읽어도 같은 거인이 같은 자리에 있게
    const used = new Set(Array.from(st.titans.values()).map((t) => t.slot));
    let slot = 0;
    while (used.has(slot)) slot += 1;
    if (saved && Number.isInteger(saved.slot) && !used.has(saved.slot)) slot = saved.slot;
    const col = slot % 4;
    const row = Math.floor(slot / 4) % 2;
    const el = document.createElement("div");
    el.className = "titan";
    // 그림이 있으면 거인 그림(자리마다 다른 생김새), 없으면 임시 실루엣.
    // 생김새는 무작위. 지금 전장에 나와 있는 것과 바로 앞에 나왔던 것은 되도록 피한다.
    const taken = new Set([st.lastLook]);
    st.titans.forEach((o) => {
      if (!o.dying) taken.add(o.look);
    });
    let looks = [];
    for (let i = 0; i < ST_TITAN_COUNT; i += 1) if (!taken.has(i)) looks.push(i);
    if (!looks.length) for (let i = 0; i < ST_TITAN_COUNT; i += 1) looks.push(i);
    const pick = saved && Number.isInteger(saved.look) && saved.look < ST_TITAN_COUNT ? saved.look : looks.length ? looks[Math.floor(Math.random() * looks.length)] : 0;
    st.lastLook = pick;
    const body = ST_TITAN_COUNT > 0
      ? `<div class="titan-body" style="background-size:${ST_TITAN_COUNT * 100}% 100%;background-position:${ST_TITAN_COUNT > 1 ? (pick / (ST_TITAN_COUNT - 1)) * 100 : 0}% 0"></div>`
      : ST_TITAN_SVG;
    el.innerHTML = `<button type="button" class="titan-label" data-st="open" data-job="${esc(job.id)}"></button>${body}`;
    const t = {
      id: job.id,
      job,
      slot,
      el,
      labelEl: el.querySelector(".titan-label"),
      look: pick,
      bodyEl: el.querySelector(".titan-body") || el.querySelector("svg"),
      hx: 32 + col * 15.5 + row * 7.5, // 이 거인이 맴도는 자리 (확대된 화면 안쪽)
      y: 90 - row * 15 - (col % 2) * 2.5,
      h: (row ? 40 : 52) * stRand(0.5, 1), // 거인마다 키가 다르다: 기준 크기의 0.5~1배 무작위
      x: 0,
      tx: 0,
      state: "idle",
      wait: stRand(0.3, 2.5),
      speed: 1.6,
      dir: 1,
      step: stRand(0, 6.28),
      lift: 0,
      breath: 1,
      leanRad: 0,
      leanX: 0,
      atk: -1,
      atkDone: false,
      atkSide: 1,
      nextAtk: stRand(3, 6),
      flinch: 0,
      flinchSide: 1,
      attacker: null,
      dying: false,
      sig: "",
    };
    t.x = t.hx;
    t.tx = t.hx;
    if (saved) {
      if (Number.isFinite(saved.h)) t.h = saved.h;
      if (Number.isFinite(saved.x)) t.x = t.tx = saved.x;
    }
    el.style.setProperty("--h", String(t.h));
    el.style.zIndex = String(Math.round(t.y * 10) - 5);
    stApplyTitan(t);
    st.dom.battleLayer.appendChild(el);
    return t;
  }

  function stPaintTitan(t) {
    const pct = Math.floor(t.job.progress);
    const sig = `${t.job.title}|${pct}`;
    if (sig === t.sig) return;
    t.sig = sig;
    t.labelEl.innerHTML = `<b>${esc(t.job.projectName)}</b><span>${esc(t.job.title)}</span><i class="st-bar st-bar-hp"><u style="width:${100 - pct}%"></u></i>`;
    t.labelEl.title = `${t.job.projectName} · ${t.job.title} (${pct}%)`;
  }

  function stKillTitan(t) {
    t.dying = true;
    t.attacker = null;
    t.el.classList.add("dying");
    // 쓰러지며 온몸에서 증기가 솟는다
    [0.85, 0.65, 0.45, 0.25].forEach((k) => {
      const p = stTitanPoint(t, k);
      stSteam(p.x, p.y, 2, 3.5);
    });
    setTimeout(() => {
      t.el.remove();
      if (st.titans.get(t.id) === t) st.titans.delete(t.id);
    }, 1700);
  }

  // ---------- 데이터 → 화면 동기화 ----------
  function stSync(initial, settle = false) {
    st.courtyard?.sync(st.cast, st.jobs, initial || settle, st.acked);
    st.raid?.sync(st.cast, st.realJobs, st.acked, initial || settle);
    const byEmp = {};
    st.jobs.forEach((j) => {
      if (!j.employeeId) return;
      (byEmp[j.employeeId] = byEmp[j.employeeId] || []).push(j);
    });
    const battleJobs = st.jobs.filter((j) => stIsBattleJob(j));
    battleJobs.forEach((j) => {
      let t = st.titans.get(j.id);
      if (!t || t.dying) {
        t = stCreateTitan(j);
        st.titans.set(j.id, t);
        if (!initial && !settle) stTitanLightning(t);
      }
      t.job = j;
      stPaintTitan(t);
    });
    st.titans.forEach((t, id) => {
      if (!t.dying && !battleJobs.some((j) => j.id === id)) stKillTitan(t);
    });
    // 화면을 처음 열었거나 다른 창에서 오래 비웠다 돌아온 경우 이미 전장에 출정 중인 일은 뒤늦은 출격 연출 대신 바로 배치한다.
    if (initial || settle || ST_REDUCED) {
      battleJobs.forEach((j) => st.briefed.add(j.id));
      if (settle) {
        st.briefQ = [];
        if (st.errand) {
          const targetActor = st.actors.get(st.errand.id);
          if (!targetActor || !targetActor.job || st.briefed.has(targetActor.job.id)) {
            st.errand = null;
          }
        }
      }
    }
    // 새로 온 대원을 먼저 모두 세운 다음, 서로 가리지 않게 자리를 한 번에 다시 잡는다.
    let castGrew = false;
    st.cast.forEach((emp) => {
      if (st.actors.has(emp.id)) return;
      const fresh = stCreateActor(emp);
      stAssignHome(fresh);
      st.actors.set(emp.id, fresh);
      castGrew = true;
    });
    if (castGrew) stSolveHomes();
    st.cast.forEach((emp) => {
      const a = st.actors.get(emp.id);
      a.emp = emp;
      const list = byEmp[emp.id] || [];
      // 출정 확정된(코딩 전 단계가 끝난) 작업을 우선 잡고, 그 전에는 마을에서 평소처럼 대기한다.
      a.job = list.find((j) => stIsBattleJob(j)) || list.find((j) => !stIsChildJob(j) && stBucket(j) === "working") || null;
      a.flagJob = list.find((j) => !stIsChildJob(j) && stBucket(j) === "approval" && !j.stuck) || null;
      a.stuckJob = list.find((j) => !stIsChildJob(j) && stBucket(j) === "approval" && j.stuck) || null;
      const want = stIsBattleJob(a.job) ? "battle" : "village";
      if (a.task && (a.task.kind === "await-brief" || a.task.kind === "summon-brief") && want !== "battle") {
        a.task = null;
        a.hold = 0;
      }
      if (initial || ST_REDUCED || !a.loc) {
        stPlace(a, want);
      } else if (settle) {
        const needsSnap =
          (want === "battle" &&
            (a.loc !== "battle" ||
              a.leaving ||
              (a.task && (a.task.kind === "summon-brief" || a.task.kind === "await-brief")))) ||
          (want === "village" && (a.loc !== "village" || a.leaving));
        if (needsSnap) {
          a.task = null;
          a.hold = 0;
          a.hurry = false;
          stHush(a);
          stPlace(a, want);
        }
      } else if (want === "battle" && a.loc === "village" && st.scene === "battle" && !a.task) {
        stDeployNow(a);
      } else {
        stRoute(a, want);
      }
      stPaintActor(a);
      stApply(a);
    });
    // 완료 건 중 대원이 돌아와 보고할 수 없는 것(처음부터 완료였던 일 등)은 보고가 끝난 것으로 친다.
    st.jobs.forEach((j) => {
      if (j.status !== "done" || st.reported.has(j.id)) return;
      const a = st.actors.get(j.employeeId);
      const onTheWay = a && a.missionId === j.id && (a.loc === "battle" || a.loc === "returning" || (a.task && a.task.kind === "report"));
      if (!onTheWay) st.reported.add(j.id);
    });
    st.dom.battleEmpty.hidden = battleJobs.length > 0;
  }

  // 부모 마스터 주문서에 자식 직원 작업들을 연결하고 실시간 진행률·합병 대기 수를 계산한다.
  function stLinkMasterChildren(jobs) {
    const byId = new Map();
    const childrenByParent = new Map();
    jobs.forEach((j) => {
      byId.set(j.id, j);
      if (j.parentTaskId) {
        if (!childrenByParent.has(j.parentTaskId)) childrenByParent.set(j.parentTaskId, []);
        childrenByParent.get(j.parentTaskId).push(j);
      }
    });
    jobs.forEach((j) => {
      if (!j.isMaster) return;
      const all = (childrenByParent.get(j.id) || []).slice().sort((a, b) => Number(a.createdAt || 0) - Number(b.createdAt || 0));
      const active = [];
      const superseded = [];
      all.forEach((c) => {
        if (c.rerouted || c.superseded) superseded.push(c);
        else active.push(c);
      });
      j.childJobs = active;
      j.supersededChildJobs = superseded;
      const totalCount = active.length;
      if (!totalCount) return;
      let doneCount = 0;
      let succeededCount = 0;
      let failedCount = 0;
      let needsMergeCount = 0;
      let pctSum = 0;
      active.forEach((c) => {
        const isTerminal = c.status === "done" || c.stuck || c.cancelled;
        if (isTerminal) {
          doneCount += 1;
          pctSum += 100;
          const mergeKind = (c.merge && c.merge.kind) || "";
          const mergeHeld = ST_MERGE_ATTENTION_KINDS.includes(mergeKind) || mergeKind === "weakening_blocked";
          const isReadyMergeClean = c.runState === "ready_for_human_merge" && !mergeHeld;
          const hasErr = Boolean(
            !isReadyMergeClean &&
            (
              (c.stuck && !c.cancelled && !(c.merge && c.merge.status === "needs_ceo" && mergeKind === "auto_merge_off")) ||
              (c.merge && c.merge.status === "needs_ceo" && mergeHeld)
            )
          );
          if (hasErr) {
            failedCount += 1;
          } else if (!c.cancelled && c.runState !== "reverted") {
            succeededCount += 1;
            if (c.runState === "ready_for_human_merge") needsMergeCount += 1;
          }
        } else {
          pctSum += Math.max(10, Math.min(90, Number(c.progress || 15)));
        }
      });
      // 서버 master-view 캐시가 있으면 백엔드 계산값을 단일 진실 공급원(SSOT)으로 우선 반영
      const cachedMaster = st.masterViewCache && st.masterViewCache.get(j.id);
      if (cachedMaster && typeof cachedMaster.total_count === "number" && cachedMaster.total_count === totalCount) {
        doneCount = Number(cachedMaster.done_count || doneCount);
        succeededCount = Number(cachedMaster.succeeded_count ?? succeededCount);
        failedCount = Number(cachedMaster.failed_count ?? failedCount);
        needsMergeCount = Number(cachedMaster.needs_merge_count ?? needsMergeCount);
      }
      j.masterLive = { totalCount, doneCount, succeededCount, failedCount, needsMergeCount };
      if (j.status === "working") {
        const isAgg = j.autoStage === "merge";
        j.progress = isAgg ? 95 : Math.max(10, Math.min(90, stSnap5(pctSum / totalCount)));
        if (!isAgg) {
          j.stageLabel = `${totalCount}명 지휘 중 (${doneCount}/${totalCount} 완료)`;
        }
      } else if (j.masterCompleted) {
        j.stuck = failedCount > 0;
      }
    });
  }

  // ---------- 상태 분류 ----------
  // 대표 지시 2026-12-03: 맡긴 일 · 진행 중 · 확인 대기 · 완료 순서로 흘러간다.
  // 맡긴 일(given): 엘빈에게 맡겼고 아직 시작하지 않은 일.
  // 진행 중(working): 대원이 지금 하고 있는 일.
  // 확인 대기(approval): 대원이 일을 끝냈거나(결과 확인) 막혀서(결정 필요) 대표가 확인할 일.
  // 완료(done): 대표가 확인을 끝낸 일.
  const ST_DONE_LIMIT = 30; // 완료 목록은 최근 30건만 보여 준다
  function stBucket(j) {
    if (stIsPreDeploy(j)) return "given";
    if (j.status === "working") return "working";
    if (j.runState === "reverted" || j.runState === "rejected") return "done";
    // 자동 합병이 끝난 일도 대표님이 보고를 읽고 '확인 완료'를 누르기 전까지는 확인 대기에 남겨 둔다.
    if ((j.merge && j.merge.status === "merged") || j.runState === "merged") {
      return st.acked.has(j.id) ? "done" : "approval";
    }
    if (j.status === "done" || j.stuck) return st.acked.has(j.id) ? "done" : "approval";
    return "given";
  }

  function stCounts() {
    const c = { waiting: 0, working: 0, done: 0, given: 0, approval: 0, active: 0, closed: 0 };
    const rooms = stBuildThreads();
    rooms.forEach((r) => {
      if (r.bucket === "approval") c.approval += 1;
      else if (r.bucket === "working") c.active += 1;
      else if (r.bucket === "given") c.given += 1;
      else c.closed += 1;
    });
    st.jobs.forEach((j) => {
      if (stIsChildJob(j)) return;
      c[j.status] += 1;
    });
    c.out = st.raid?.count ?? new Set(st.jobs.filter((j) => stIsBattleJob(j) && st.actors.has(j.employeeId)).map((j) => j.employeeId)).size;
    return c;
  }

  function stReadShowProjects() {
    if (st.showProjects === undefined) {
      try {
        st.showProjects = localStorage.getItem("v2_stage_show_projects") !== "0";
      } catch (_) {
        st.showProjects = true;
      }
    }
    return st.showProjects;
  }

  function stApplyShowProjects() {
    const on = stReadShowProjects();
    if (st.root) st.root.classList.toggle("hide-proj-tags", !on);
  }

  function stRenderHud() {
    const c = stCounts();
    const total = st.cast.length;
    const showProj = stReadShowProjects();
    const autoMergeOn = st.autoMerge !== false;
    const strictGateOn = st.strictReviewGate !== false;
    stApplyShowProjects();
    const egoOpen = Boolean(typeof stEgoViewer !== "undefined" && stEgoViewer.open);
    const showYard = st.courtyard?.ready && st.scene === "village" && !egoOpen;
    st.dom.stage.classList.toggle("has-yard", !!showYard);
    if (st.scene === "battle" && !egoOpen) st.raid?.prepare();
    st.dom.stage.classList.toggle("has-raid", !!st.raid?.ready && st.scene === "battle" && !egoOpen);
    const aq = (st.autopilot && st.autopilot.aside_queue) || null;
    const aqActive = aq && aq.active ? aq.active : null;
    const aqWait = aq ? Number(aq.waiting_count || 0) : 0;
    const aqBusy = Boolean(aqActive || aqWait > 0);
    const aqOpen = Boolean(st.asideBoardOpen);
    const aqLabel = aqActive
      ? (aqWait > 0 ? `어사이드 <b>1실행 · ${aqWait}대기</b>` : `어사이드 <b>실행 중</b>`)
      : `어사이드 <b>여유</b>`;
    const aqRowsHtml = () => {
      const activeHtml = aqActive
        ? `<div class="st-aq-row is-active"><span class="st-aq-tag">실행 중</span><b>${esc(stName(aqActive.employee_id || ST_CHIEF))}</b><span>${esc(aqActive.stage || "work")}</span><small>${esc(String(aqActive.task_id || "").slice(0, 8))}</small></div>`
        : `<div class="st-aq-empty">지금 실행 중인 어사이드 작업이 없습니다.</div>`;
      const waitList = aq && Array.isArray(aq.waiting) ? aq.waiting : [];
      const waitHtml = waitList.length
        ? waitList.map((w, idx) => `<div class="st-aq-row"><span class="st-aq-tag is-wait">대기 ${idx + 1}</span><b>${esc(stName(w.employee_id || ST_CHIEF))}</b><span>${esc(w.stage || "work")}</span><small>${esc(String(w.task_id || "").slice(0, 8))}</small></div>`).join("")
        : "";
      return `<div class="st-aq-pop" role="region" aria-label="어사이드 순차 대기줄 상태">
        <div class="st-aq-head">
          <strong>어사이드 순차 대기줄</strong>
          <button type="button" class="st-aq-open" data-st="ego-stage-toggle">${egoOpen ? "마을로 돌아가기" : "브라우저 보기"}</button>
          <button type="button" class="st-aq-x" data-st="aside-queue-toggle" aria-label="닫기">×</button>
        </div>
        <div class="st-aq-body">${activeHtml}${waitHtml}</div>
      </div>`;
    };
    const switchHtml = `
      <button type="button" class="st-pill st-pill-automerge" data-st="auto-merge-toggle" aria-pressed="${autoMergeOn}" title="검증 통과 시 자동 합병 · 충돌 시 AI 자동 리베이스 켜기/끄기">자동 합병 <b>${autoMergeOn ? "ON" : "OFF"}</b></button>
      <button type="button" class="st-pill st-pill-reviewgate" data-st="review-gate-toggle" aria-pressed="${strictGateOn}" title="다른 모델 강제 교차 검수·테스트 약화 차단 켜기/끄기 (OFF: 테스트 통과 시 바로 합병)">강제 검수 <b>${strictGateOn ? "ON" : "OFF"}</b></button>
      <button type="button" class="st-pill st-pill-proj" data-st="proj-toggle" aria-pressed="${showProj}" title="캐릭터 이름 아래 역할명 표시 켜기/끄기">역할명 <b>${showProj ? "ON" : "OFF"}</b></button>
      <span class="st-aq-wrap">
        <button type="button" class="st-pill st-pill-aside${aqBusy ? " is-busy" : ""}" data-st="aside-queue-toggle" aria-expanded="${aqOpen}" title="어사이드 브라우저 순차 대기줄 실시간 전광판 (차단 없음)">${aqLabel}</button>
        ${aqOpen ? aqRowsHtml() : ""}
      </span>
      <span class="st-switch-tabs" role="tablist" aria-label="무대 전환">
        <button type="button" class="st-pill" role="tab" data-st="ego-stage-toggle" aria-selected="${egoOpen}" title="브라우저 화면으로 전환 (다시 누르면 마을로 복귀)">브라우저</button>
        <button type="button" class="st-pill" role="tab" data-st="scene" data-scene="village" aria-selected="${!egoOpen && st.scene === "village"}">마을 <b>${st.courtyard?.ready ? total : total - c.out}</b></button>
        <button type="button" class="st-pill" role="tab" data-st="scene" data-scene="battle" aria-selected="${!egoOpen && st.scene === "battle"}">전장 · 거인 사냥 <b>${c.out}</b></button>
      </span>`;
    // Keep the controls attached across stage polls, including between pointer down and up.
    if (switchHtml !== st.dom.switchHtml) {
      const restoreRoleFocus = document.activeElement === st.dom.sw.querySelector(".st-pill-proj");
      st.dom.sw.innerHTML = switchHtml;
      st.dom.switchHtml = switchHtml;
      if (restoreRoleFocus) st.dom.sw.querySelector(".st-pill-proj").focus({ preventScroll: true });
    }
    const autoAlerts = stAutomationAlertItems();
    const totalBadge = c.approval + autoAlerts.length;
    st.dom.hud.innerHTML = `
      <span class="st-pill st-pill-static">AI 직원 <b>${c.out}</b> / ${total} 출격</span>
      <button type="button" class="st-pill" data-st="tab" data-tab="given">맡긴 일 <b>${c.given}</b></button>
      <button type="button" class="st-pill" data-st="tab" data-tab="working">진행 중 <b>${c.active}</b></button>
      <button type="button" class="st-pill ${totalBadge ? "is-hot" : ""}" data-st="tab" data-tab="approval">확인 대기 <b>${totalBadge}</b></button>
      <button type="button" class="st-pill" data-st="tab" data-tab="done">완료 <b>${c.closed}</b></button>
      <button type="button" class="st-pill st-pill-order" data-st="order" title="일은 엘빈에게 시키면 알맞은 대원에게 나눠 줍니다 (단축키: Ctrl+K)">＋ ${esc(stName(ST_CHIEF))}에게 일 시키기 <kbd class="st-kbd-hint">Ctrl+K</kbd></button>
      ${st.demo ? `<button type="button" class="st-pill st-pill-demo" data-st="demo">시연: 일 시키기</button>` : ""}`;
    st.dom.panelTab.innerHTML = `‹ 상태창${totalBadge ? `<i class="st-dot">확인 대기 ${totalBadge}</i>` : ""}`;
    stSyncBellBadge();
    if (st.dom.mobileBar) {
      const board = st.todayAutomations;
      const autoAlertCount = board ? Number(board.alert_count || 0) : autoAlerts.length;
      const mp = st.mobilePane || "chat";
      const mBtn = (id, label, badge) =>
        `<button type="button" class="st-mp-tab${mp === id ? " is-on" : ""}" data-st="mobile-pane" data-mpane="${id}" aria-selected="${mp === id}">${label}${badge ? ` <b>${badge}</b>` : ""}</button>`;
      st.dom.mobileBar.innerHTML = `
        <nav class="st-mp-tabs" role="tablist" aria-label="모바일 화면 전환">
          ${mBtn("threads", "대화방", c.approval || "")}
          ${mBtn("auto", "자동화", autoAlertCount || "")}
          ${mBtn("stage", "마을", c.out ? `${c.out}` : "")}
          ${mBtn("chat", "엘빈 채팅", "")}
        </nav>`;
      syncMobileHamburgerPanes(mp, st.railTab || "threads", c.approval || 0, autoAlertCount || 0, c.out || 0);
    }
    stRenderRosterDock(false);
    renderClock();
  }

  function stRenderRosterDock(force) {
    // A안: '오늘의 자동화 체크판'은 왼쪽 통합 레일의 [자동화] 탭으로 통합되어 마을 시야를 넓게 유지한다.
    const dock = st.dom && st.dom.rosterDock;
    if (dock) {
      dock.hidden = true;
      dock.innerHTML = "";
    }
    if (force && st.railTab === "auto") {
      stRenderPanel(true);
    }
  }

  function stEffectiveTod(hour) {
    if (st.todMode === "day" || st.todMode === "dusk" || st.todMode === "night") return st.todMode;
    if (hour >= 17 && hour <= 19) return "dusk";
    if (hour >= 20 || hour < 6) return "night";
    return "day";
  }

  function stApplyTod(hour) {
    if (!st.dom || !st.dom.stage) return;
    const h = typeof hour === "number" ? hour : new Date().getHours();
    const tod = stEffectiveTod(h);
    if (st.dom.stage.dataset.tod !== tod) st.dom.stage.dataset.tod = tod;
  }

  // 위쪽 막대의 날짜·시각 (모든 화면 공통). 클릭하면 낮 · 노을 · 야경 · 자동 조명을 순환한다.
  let clockSig = "";
  function renderClock() {
    if (!els.clockBox) return;
    const now = new Date();
    const hour = now.getHours();
    const day = ["일", "월", "화", "수", "목", "금", "토"][now.getDay()];
    const clock = `${hour < 12 ? "오전" : "오후"} ${hour % 12 || 12}:${String(now.getMinutes()).padStart(2, "0")}`;
    const tod = stEffectiveTod(hour);
    const iconColor = tod === "dusk" ? "#ff9252" : tod === "night" ? "#a8c8ff" : "currentColor";
    const icon = tod === "night"
      ? `<svg viewBox="0 0 16 16" aria-hidden="true" style="color:${iconColor}"><path d="M11.5 10.8A5.5 5.5 0 0 1 6 2.2a6 6 0 1 0 7.6 7.4 5.4 5.4 0 0 1-2.1 1.2z" fill="currentColor"/></svg>`
      : `<svg viewBox="0 0 16 16" aria-hidden="true" style="color:${iconColor}"><circle cx="8" cy="8" r="3.2" fill="currentColor"/><path d="M8 1v2M8 13v2M1 8h2M13 8h2M3 3l1.4 1.4M11.6 11.6L13 13M3 13l1.4-1.4M11.6 4.4L13 3" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></svg>`;
    const html = `${icon}<b>${now.getMonth() + 1}월 ${now.getDate()}일 (${day}) · ${clock}</b>`;
    if (html !== clockSig) {
      clockSig = html;
      els.clockBox.innerHTML = html;
      els.clockBox.hidden = false;
      els.clockBox.title = "클릭해서 마을 조명 전환 (자동 → 노을 → 야경 → 낮)";
      els.clockBox.setAttribute("role", "button");
      els.clockBox.setAttribute("tabindex", "0");
    }
    stApplyTod(hour);
  }

  if (els.clockBox) {
    const cycleTod = () => {
      const order = ["auto", "dusk", "night", "day"];
      const idx = order.indexOf(st.todMode);
      st.todMode = order[(idx + 1) % order.length];
      try {
        localStorage.setItem("v2_stage_tod_mode", st.todMode);
      } catch (_) {}
      clockSig = "";
      renderClock();
      const labels = {
        auto: "마을 조명: 실제 시각 자동",
        dusk: "마을 조명: 붉은 황혼 (노을)",
        night: "마을 조명: 등불 야경 (밤)",
        day: "마을 조명: 맑은 낮",
      };
      showToast(labels[st.todMode]);
    };
    els.clockBox.addEventListener("click", cycleTod);
    els.clockBox.addEventListener("keydown", (e) => {
      if (e.key === "Enter" || e.key === " ") {
        e.preventDefault();
        cycleTod();
      }
    });
  }

  // 전장을 보고 있을 때 출정하는 대원은 마을 길을 걷지 않고 바로 전장에 나타난다 (거인만 서 있는 시간이 없게).
  function stDeployNow(a) {
    if (a.job) st.briefed.add(a.job.id);
    a.trip = null;
    a.leaving = false;
    stPlace(a, "battle");
    stApply(a);
  }

  function stSetScene(scene, keepFollow) {
    st.scene = scene;
    if (scene === "battle") {
      st.actors.forEach((a) => {
        if (stIsBattleJob(a.job) && a.loc === "village" && !a.task) stDeployNow(a);
      });
    }
    if (!keepFollow) st.followId = "";
    st.dom.village.classList.toggle("is-on", scene === "village");
    st.dom.battle.classList.toggle("is-on", scene === "battle");
    stLayout();
    if (scene === "battle") {
      st.titans.forEach((t) => {
        if (!t.dying) stApplyTitan(t);
      });
    }
    st.actors.forEach((a) => {
      if ((scene === "village") === (a.loc === "village")) stApply(a);
    });
    stRenderHud();
  }

  // ---------- 상태창 ----------
  function stRowsFor(tab) {
    const rows = st.jobs.filter((j) => !stIsChildJob(j) && stBucket(j) === tab);
    const ts = (j) => Number(j.createdAt) || 0;
    if (tab === "working") rows.sort((a, b) => Number(b.status === "working") - Number(a.status === "working") || b.progress - a.progress || ts(b) - ts(a));
    else rows.sort((a, b) => ts(b) - ts(a));
    return rows;
  }

  // 한 줄 상태 설명 (목록 오른쪽 · 모달 머리 공용)
  function stStateText(j) {
    if (j.isMaster) {
      if (j.status === "working") return j.stageLabel || "엘빈 지휘 중";
      const ackedM = st.acked.has(j.id);
      if (j.cancelled) return "취소됨";
      const ls = j.masterLive || {};
      const errN = Number(ls.failedCount ?? (j.masterMeta && j.masterMeta.failed_count) ?? 0);
      const okN = Number(ls.succeededCount ?? (j.masterMeta && j.masterMeta.succeeded_count) ?? 0);
      const mergeN = Number(ls.needsMergeCount ?? (j.masterMeta && j.masterMeta.needs_merge_count) ?? 0);
      const totN = Number(ls.totalCount ?? (j.masterMeta && j.masterMeta.total_count) ?? 0);
      if (errN > 0) return ackedM ? `취합 · ${okN}성공 ${errN}오류` : `취합 · ${okN}성공 ${errN}오류`;
      if (mergeN > 0) return ackedM ? `완료 · 합병 대기 ${mergeN}건` : `엘빈 취합 · 합병 ${mergeN}건`;
      return ackedM ? `취합 완료 (${totN || okN}건)` : `엘빈 취합 · ${totN || okN}건 완료`;
    }
    if (j.status === "working") return j.autoStage && j.autoStage !== "work" ? j.stageLabel : "진행 중";
    const acked = st.acked.has(j.id);
    if (j.consultCompleted) return acked ? "보고 완료" : "기획·보고 확인 필요";
    if (j.runState === "rejected") return "합병 폐기됨";
    if (j.runState === "reverted") return "되돌림 완료";
    if (j.merge && j.merge.status === "merged") {
      if (acked) return j.stageLabel === "완료 · 합병됨" ? "완료 · 합병됨" : "완료 · 자동 합병됨";
      return "자동 합병 · 확인 필요";
    }
    if (j.merge && j.merge.status === "needs_ceo") return acked ? "확인함 · 합병 안 됨" : "합병 확인 필요";
    if (j.autoStage === "queued") return "차례 기다리는 중";
    if (j.status === "done") {
      if (j.runState === "merged") return acked ? "완료 · 합병됨" : "합병됨 · 확인 필요";
      if (acked) return "완료";
      return j.runState === "ready_for_human_merge" ? "병합 승인 필요" : "결과 확인 필요";
    }
    if (j.cancelled || j.runState === "cancelled") return "취소됨";
    if (j.stuck) return acked ? "중단 · 확인함" : "막힘 · 결정 필요";
    return "시작 전";
  }

  function stStateKind(j) {
    if (j.status === "working") return "work";
    if (j.status === "done") return st.acked.has(j.id) ? "done" : "need";
    if (j.stuck) return st.acked.has(j.id) ? "closed" : "stuck";
    return "wait";
  }

  function stRowSide(j) {
    if (j.status === "working" || stIsPreDeploy(j)) {
      const pct = Math.floor(j.progress);
      return `<i class="st-bar"><u style="width:${pct}%"></u></i><em class="st-pct">${pct}%</em>`;
    }
    return `<span class="st-chip st-chip-${stStateKind(j)}">${esc(stStateText(j))}</span>`;
  }

  function stFormatElapsedKo(startUs, nowMs) {
    const startMs = stUsToMs(startUs);
    if (!startMs) return "";
    const sec = Math.max(0, Math.floor(((nowMs || Date.now()) - startMs) / 1000));
    if (sec < 60) return `${sec}초 경과`;
    const min = Math.floor(sec / 60);
    const rem = sec % 60;
    if (min < 60) return rem >= 5 ? `${min}분 ${rem}초 경과` : `${min}분 경과`;
    const hr = Math.floor(min / 60);
    const remMin = min % 60;
    return remMin ? `${hr}시간 ${remMin}분 경과` : `${hr}시간 경과`;
  }

  function stRowMetaText(j, nowMs) {
    if (j.isMaster) {
      const ls = j.masterLive || {};
      const tot = Number(ls.totalCount || (j.childJobs && j.childJobs.length) || (j.masterMeta && j.masterMeta.total_count) || 0);
      const done = Number(ls.doneCount || (j.masterMeta && j.masterMeta.done_count) || 0);
      const names = (j.childJobs || [])
        .map((c) => {
          const ce = stEmp(c.employeeId);
          return ce ? stShortName(ce) : "";
        })
        .filter(Boolean);
      const uniqueNames = Array.from(new Set(names));
      const teamLabel = uniqueNames.length ? uniqueNames.slice(0, 3).join("·") + (uniqueNames.length > 3 ? ` 외 ${uniqueNames.length - 3}` : "") : `${tot}명`;
      if (j.status === "working") {
        const elapsed = stFormatElapsedKo(j.createdAt, nowMs) || stTimeAgo(j.createdAt);
        return `엘빈 총괄 · ${teamLabel} (${done}/${tot || "?"} 완료) · ${elapsed}`;
      }
      return `엘빈 취합 · ${teamLabel} (${tot}건) · ${stTimeAgo(j.createdAt)}`;
    }
    const emp = stEmp(j.employeeId);
    if (stIsPreDeploy(j)) {
      const elapsed = stFormatElapsedKo(j.createdAt, nowMs) || stTimeAgo(j.createdAt);
      return `${j.stageLabel || "접수 중"} · ${j.projectName} · ${elapsed}`;
    }
    const who = emp ? stShortName(emp) : "담당 미정";
    if (j.status === "working") {
      const elapsed =
        stFormatElapsedKo(j.runCreatedAt || j.dispatchedAt || j.createdAt, nowMs) ||
        stTimeAgo(j.createdAt);
      const filePart =
        typeof j.liveChangedCount === "number"
          ? j.liveChangedCount > 0
            ? `수정 파일 ${j.liveChangedCount}개`
            : "코드 분석 중"
          : j.stageLabel || "작업 중";
      return `${who} · ${j.projectName} · ${filePart} · ${elapsed}`;
    }
    return `${who} · ${j.projectName} · ${stTimeAgo(j.createdAt)}`;
  }

  function stRowHtml(j) {
    const meta = stRowMetaText(j, Date.now());
    const showQuickCancel =
      !j.demo &&
      !j.cancelled &&
      j.runState !== "cancelled" &&
      (j.pending || stBucket(j) === "given");
    return `<li class="st-row-item${showQuickCancel ? " has-cancel" : ""}"><button type="button" class="st-row is-${stStateKind(j)}" data-st="open" data-job="${esc(j.id)}" title="눌러서 내용 보기">
      ${stAvatar(j.employeeId || ST_CHIEF, 34, 25, "st-row-av")}
      <span class="st-row-main"><b class="st-row-title">${esc(stPlainTitle(j))}</b><small class="st-row-meta">${esc(meta)}</small></span>
      <span class="st-row-side">${stRowSide(j)}</span>
    </button>${showQuickCancel ? `<button type="button" class="st-row-cancel" data-st="cancel-task" data-job="${esc(j.id)}" title="이 맡긴 일 취소" aria-label="이 맡긴 일 취소">취소</button>` : ""}</li>`;
  }

  function stCompactAge(ts) {
    const n = Number(ts);
    const ms = Number.isFinite(n) && n > 0
      ? (n > 1e14 ? n / 1000 : n > 1e11 ? n : n * 1000)
      : Date.parse(String(ts || ""));
    if (!ms || Number.isNaN(ms)) return "";
    const diff = Math.max(0, Date.now() - ms);
    const min = Math.floor(diff / 60000);
    if (min < 1) return "방금";
    if (min < 60) return `${min}m`;
    const hr = Math.floor(min / 60);
    if (hr < 24) return `${hr}h`;
    const day = Math.floor(hr / 24);
    return `${day}d`;
  }

  function stIsGenericFollowupTitle(t) {
    const s = String(t || "").trim();
    if (!s || s.length < 3) return true;
    return /^(?:방금\s*(?:제안해\s*준|말한)|추천\s*(?:방향|안)대로|그대로\s*(?:진행|해\s*줘)|진행해\s*줘|확인했어|오류.*재시도|다시\s*시켜|응\s|네\s|좋아|\[대표님|\[이전)/.test(s) ||
      /^실패가\s*0건인\s*걸\s*확인했어/.test(s);
  }

  function stPickCleanRoomTitle(turns) {
    for (const t of turns) {
      const pt = stCleanSummaryInline(stPlainTitle(t));
      if (pt && !stIsGenericFollowupTitle(pt)) return stClipSummary(pt, 46);
    }
    for (const t of turns) {
      const desc = String(t.description || "");
      const mCtx = desc.match(/이전 대화 맥락(?:\s*·\s*|\()「([^」]+)」/);
      if (mCtx) {
        const cand = stCleanSummaryInline(mCtx[1]);
        if (cand && !stIsGenericFollowupTitle(cand)) return stClipSummary(cand, 46);
      }
      const mReq = desc.match(/(?:^|\n)-\s*직전 요청 핵심:\s*([^\r\n]+)/);
      if (mReq) {
        const cand = stCleanSummaryInline(mReq[1]);
        if (cand && !stIsGenericFollowupTitle(cand)) return stClipSummary(cand, 46);
      }
      const core = stCleanSummaryInline(stExtractCorePromptClean(desc, ""));
      if (core && !stIsGenericFollowupTitle(core)) return stClipSummary(core, 46);
    }
    const first = turns[0];
    return stClipSummary(stCleanSummaryInline(first ? stPlainTitle(first) : "새 대화"), 46);
  }

  function stBuildThreads() {
    const topJobs = (st.jobs || [])
      .filter((j) => j && !stIsChildJob(j))
      .slice()
      .sort((a, b) => Number(a.createdAt || 0) - Number(b.createdAt || 0));
    const groups = new Map();
    const idToKey = new Map();
    topJobs.forEach((j) => {
      let key = (j.threadId && String(j.threadId).trim()) || "";
      if (!key) {
        const origin = st.sentOriginByTaskId && st.sentOriginByTaskId.get(j.id);
        if (origin && origin.threadId) key = origin.threadId;
        else if (origin && origin.fromJobId && idToKey.has(origin.fromJobId)) key = idToKey.get(origin.fromJobId);
      }
      if (!key && !j.demo) {
        const th = stBuildJobThread(j);
        if (th && th.rootId) key = th.rootId;
      }
      if (!key) key = j.id;
      idToKey.set(j.id, key);
      if (!groups.has(key)) groups.set(key, []);
      groups.get(key).push(j);
    });

    const rooms = [];
    groups.forEach((turns, key) => {
      turns.sort((a, b) => Number(a.createdAt || 0) - Number(b.createdAt || 0));
      const latest = turns[turns.length - 1];
      const root = turns[0];
      const buckets = turns.map(stBucket);
      let bucket = "done";
      if (buckets.includes("working")) bucket = "working";
      else if (buckets.includes("given")) bucket = "given";
      else if (buckets.includes("approval")) bucket = "approval";
      const projSet = [];
      turns.forEach((t) => {
        if (t.isMaster && Array.isArray(t.childJobs) && t.childJobs.length) {
          t.childJobs.forEach((c) => {
            if (c.projectName && !projSet.includes(c.projectName)) projSet.push(c.projectName);
          });
        } else if (t.projectName && t.projectName !== "엘빈 자동 분류" && !projSet.includes(t.projectName)) {
          projSet.push(t.projectName);
        }
      });
      const updatedAt = latest.createdAt || root.createdAt;
      rooms.push({
        id: key,
        title: stPickCleanRoomTitle(turns),
        turns,
        root,
        latest,
        bucket,
        projectNames: projSet,
        updatedAt,
        turnCount: turns.length,
        hasUnread: bucket === "approval",
      });
    });

    const rank = { working: 0, given: 1, approval: 2, done: 3 };
    rooms.sort((a, b) => {
      const ra = a.bucket === "done" ? 1 : 0;
      const rb = b.bucket === "done" ? 1 : 0;
      if (ra !== rb) return ra - rb;
      const dt = Number(b.updatedAt || 0) - Number(a.updatedAt || 0);
      if (dt !== 0) return dt;
      return (rank[a.bucket] ?? 9) - (rank[b.bucket] ?? 9);
    });
    return rooms;
  }

  function stRenderAutomationRailHtml() {
    const board = st.todayAutomations;
    const items = board && Array.isArray(board.items) ? board.items : [];
    const doneCount = board ? Number(board.done_count || 0) : 0;
    const totalCount = board ? Number(board.total || 0) : 0;
    const alertCount = board ? Number(board.alert_count || 0) : 0;
    const dateKst = board && board.date_kst ? String(board.date_kst) : "";
    const rowsHtml = items.map((item) => {
      const m = stAutomationMeta(item.status, item.delayed_minutes);
      const tipParts = [
        `${item.order}. ${item.schedule_time} ${item.title}`,
        `상태: ${m.label}`,
        item.employee_name ? `담당: ${item.employee_name}` : "",
        item.project_name ? `대상: ${item.project_name}` : "",
        item.last_report_summary ? `요약: ${item.last_report_summary}` : "",
      ].filter(Boolean);
      return `<li><button type="button" class="st-auto-row ${m.cls}" data-st="open-routines" title="${esc(tipParts.join(" · "))}">
        <span class="st-auto-num">${Number(item.order || 0)}.</span>
        <span class="st-auto-time">${esc(item.schedule_time)}</span>
        <span class="st-auto-title">${esc(item.title)}</span>
        <span class="st-auto-stat" aria-label="${esc(m.label)}">${esc(m.stat)}</span>
      </button></li>`;
    });
    const listBody = !board
      ? `<p class="st-auto-empty">오늘 자동화 현황을 불러오는 중입니다…</p>`
      : items.length
        ? `<ol class="st-rd-list st-auto-list st-rail-auto-list">${rowsHtml.join("")}</ol>`
        : `<div class="st-auto-empty"><p>오늘 예정된 자동화가 없습니다.</p><button type="button" class="st-auto-link" data-st="open-routines">루틴 등록하기</button></div>`;
    return `<div class="st-rail-auto-wrap">
      <div class="st-rail-auto-summary">
        <span>오늘 <b>${doneCount}</b>/${totalCount} 완료</span>
        ${alertCount ? `<span class="st-auto-alert-pill">경보 ${alertCount}</span>` : `<span class="st-rail-auto-ok">정상</span>`}
      </div>
      ${listBody}
      <div class="st-auto-foot">
        <span class="st-auto-date">${dateKst ? `${esc(dateKst)} KST` : "KST 기준"}</span>
        <button type="button" class="st-auto-link" data-st="open-routines">루틴 관리</button>
      </div>
    </div>`;
  }

  function stRenderPanel(force) {
    if (!st.dom || !st.dom.panel) return;
    const rooms = stBuildThreads();
    st.threadRooms = rooms;
    const autoAlerts = stAutomationAlertItems();
    const autoBoard = st.todayAutomations;
    const autoDone = autoBoard ? Number(autoBoard.done_count || 0) : 0;
    const autoTotal = autoBoard ? Number(autoBoard.total || 0) : 0;

    const cnt = {
      given: rooms.filter((r) => r.bucket === "given").length,
      working: rooms.filter((r) => r.bucket === "working").length,
      approval: rooms.filter((r) => r.bucket === "approval").length,
      done: rooms.filter((r) => r.bucket === "done").length,
    };
    if (!st.tabTouched) {
      st.threadFilter = cnt.approval ? "approval" : cnt.working ? "working" : cnt.given ? "given" : "done";
      st.tab = st.threadFilter;
    }
    const filter = ["given", "working", "approval", "done"].includes(st.threadFilter) ? st.threadFilter : "approval";
    const filtered = rooms.filter((r) => r.bucket === filter);
    const visibleRooms = filter === "done" ? filtered.slice(0, ST_DONE_LIMIT) : filtered.slice(0, 60);

    // 초기 진입 시 열린 방이 없고 새 대화 모드가 아니면 현재 탭의 첫 방(없으면 전체 첫 방) 자동 선택
    if (!st.chatNewMode) {
      const stillExists = st.activeThreadId && rooms.some((r) => r.id === st.activeThreadId);
      if (!stillExists) {
        const pick = visibleRooms[0] || rooms[0] || null;
        if (pick) st.activeThreadId = pick.id;
      }
    }

    const sig = JSON.stringify([
      st.railTab,
      filter,
      st.activeThreadId,
      st.chatNewMode,
      cnt,
      autoDone,
      autoTotal,
      autoAlerts.length,
      visibleRooms.map((r) => [r.id, r.title, r.bucket, r.turnCount, r.updatedAt, r.latest && r.latest.stageLabel, r.latest && Math.floor(r.latest.progress || 0)]),
    ]);
    if (!force && sig === st.listSig) {
      stPatchProgress();
      stRenderChatDock(false);
      return;
    }
    st.listSig = sig;

    const railTabBtn = (id, label, badgeHtml) =>
      `<button type="button" class="st-rail-tab" role="tab" data-st="rail-tab" data-rtab="${id}" aria-selected="${st.railTab === id}"><span>${label}</span>${badgeHtml}</button>`;

    const filterBtn = (id, label, n, hot) =>
      `<button type="button" class="st-th-filter${filter === id ? " is-on" : ""}" data-st="thread-filter" data-tf="${id}"><span>${label}</span><b class="${hot && n ? "is-hot" : ""}">${n}</b></button>`;

    const threadRowHtml = (r) => {
      const isSel = !st.chatNewMode && st.activeThreadId === r.id;
      const dotCls =
        r.bucket === "working" || r.bucket === "given"
          ? "is-work"
          : r.bucket === "approval"
            ? (stIsRealStuck(r.latest) ? "is-stuck" : "is-need")
            : "is-done";
      const projTxt = r.projectNames.length
        ? (r.projectNames.length > 2 ? `${r.projectNames[0]} 외 ${r.projectNames.length - 1}` : r.projectNames.join(" · "))
        : (r.latest.projectName || "총괄");
      const progressTag =
        r.bucket === "working"
          ? ` · 진행 중 ${Math.floor(r.latest.progress || 0)}%`
          : r.bucket === "given"
            ? " · 준비 중"
            : "";
      const age = stCompactAge(r.updatedAt);
      return `<li><button type="button" class="st-thread-nav-item${isSel ? " is-active" : ""} ${dotCls}" data-st="open-thread" data-thread="${esc(r.id)}" title="${esc(r.title)}">
        <span class="st-tn-top">
          <i class="st-tn-dot ${dotCls}" aria-hidden="true"></i>
          <b class="st-tn-title">${esc(r.title)}</b>
          <time class="st-tn-age">${esc(age)}</time>
        </span>
        <span class="st-tn-sub">${esc(projTxt)}${esc(progressTag)}</span>
      </button></li>`;
    };

    const emptyMsg = {
      given: "맡겨 두고 아직 시작하지 않은 대화가 없습니다.",
      working: "지금 진행 중인 대화가 없습니다.",
      approval: "지금 확인할 대화가 없습니다.",
      done: "확인을 끝낸 대화가 아직 없습니다.",
    }[filter];

    const threadsBodyHtml = `
      <div class="st-th-filters" role="tablist" aria-label="작업 상태">
        ${filterBtn("given", "맡긴 일", cnt.given, false)}
        ${filterBtn("working", "진행 중", cnt.working, false)}
        ${filterBtn("approval", "확인 대기", cnt.approval, true)}
        ${filterBtn("done", "완료", cnt.done, false)}
      </div>
      ${
        autoAlerts.length && filter !== "done"
          ? `<button type="button" class="st-rail-alert-banner" data-st="rail-tab" data-rtab="auto">자동화 경보 ${autoAlerts.length}건 확인 필요</button>`
          : ""
      }
      <ul class="st-thread-nav-list">
        ${
          visibleRooms.length
            ? visibleRooms.map(threadRowHtml).join("")
            : `<li class="st-empty-row">${emptyMsg}</li>`
        }
      </ul>`;

    const threadBadge = cnt.approval ? `<b class="st-rail-badge is-hot">${cnt.approval}</b>` : cnt.working ? `<b class="st-rail-badge is-work">${cnt.working}</b>` : "";
    const autoBadge = autoAlerts.length
      ? `<b class="st-rail-badge is-hot">${autoAlerts.length}</b>`
      : autoTotal > 0
        ? `<b class="st-rail-badge">${autoDone}/${autoTotal}</b>`
        : "";

    st.dom.panel.innerHTML = `
      <div class="st-panel-in st-rail-in">
        <div class="st-rail-tabs" role="tablist" aria-label="왼쪽 메뉴 전환">
          ${railTabBtn("threads", "대화방", threadBadge)}
          ${railTabBtn("auto", "자동화", autoBadge)}
        </div>
        <div class="st-rail-body">
          ${st.railTab === "auto" ? stRenderAutomationRailHtml() : threadsBodyHtml}
        </div>
      </div>`;

    stRenderChatDock(false);
  }

  function stChatSummaryFromMarkdown(md) {
    const clean = String(md || "")
      .replace(/\[\[V2_NEXT_CHOICES:[\s\S]*?\]\]/g, "")
      .replace(/\[\[V2_CHOICES_START\]\][\s\S]*?(?:\[\[V2_CHOICES_END\]\]|$)/g, "")
      .replace(/\r\n/g, "\n")
      .trim();
    if (!clean) return { leads: [], highlights: [] };

    const leads = [];
    let inCode = false;
    let leadDone = false;
    let curHeading = "";
    let warnLine = "";
    const warnReasons = [];
    let recLine = "";
    let recPriority = 0;
    const recReasons = [];
    let explicitCore = "";
    const coreReasons = [];
    let activeReasonTarget = "";
    const factCandidates = [];
    let tableHeaderSeen = false;

    const countCodeTokens = (text) => {
      const m = String(text || "").match(
        /\b[a-z][a-z0-9]*(?:_[a-z0-9]+)+\b|\b[A-Za-z_][A-Za-z0-9_]*\([^)]*\)|[A-Z][a-zA-Z0-9]+\/[A-Z][a-zA-Z0-9]+|::|\b[0-9a-f]{7,12}\b/g
      );
      return m ? m.length : 0;
    };

    const humanizeLine = (text) =>
      String(text || "")
        .replace(
          /^(?:비추천\s*[—–\-/:·]\s*이 방식은 문제가 있습니다\s*[—–\-/:·]?\s*|비추천\s*[—–\-/:·]\s*|주의\s*[—–\-/:·]\s*|경고\s*[—–\-/:·]\s*|핵심\s*[—–\-/:·]\s*|추천\s*결론\s*(?:1줄)?\s*[—–\-/:·]\s*|가장 빠른 방법\s*\(추천\)\s*[—–\-/:·]\s*|추천\s*[—–\-/:·]\s*|이유\s*[—–\-/:·]\s*)/,
          ""
        )
        .replace(/\(\s*추천\s*\)\s*[:·-]?\s*/g, "")
        .replace(/\(\s*[0-9a-f]{7,12}(?:\s*[·,]\s*[0-9a-f]{7,12})*\s*\)/gi, "")
        .replace(/\s+/g, " ")
        .trim();

    const softenJargon = (text) => {
      let s = humanizeLine(text);
      if (countCodeTokens(s) >= 2) {
        s = s
          .replace(/\b[a-z][a-z0-9]*(?:_[a-z0-9]+)+\([^)]*\)\s*/g, "")
          .replace(/[A-Z][a-zA-Z0-9]+(?:\/[A-Z][a-zA-Z0-9]+)+/g, "단계별 상태 기록")
          .replace(/\b[a-z0-9_-]+\.(?:js|rs|py|ts)\s+(?=스크립트|파일)/gi, "")
          .replace(/\b[a-z0-9_-]+\.(?:js|rs|py|ts)\b/gi, "관련 파일")
          .replace(/\s+/g, " ")
          .trim();
      }
      return s;
    };

    const pushReason = (arr, raw, maxItems = 4) => {
      if (arr.length >= maxItems) return;
      const cleaned = softenJargon(raw);
      if (!cleaned || cleaned.length < 8) return;
      const key = cleaned.slice(0, 24);
      if (arr.some((x) => x.slice(0, 24) === key)) return;
      arr.push(cleaned);
    };

    const cleanTableRow = (ln) => {
      const cells = ln
        .replace(/^\|/, "")
        .replace(/\|$/, "")
        .split("|")
        .map((c) =>
          stCleanSummaryInline(
            c.replace(/<br\s*\/?>/gi, " · ").replace(/(?:^|\s)[•·]\s+/g, " · ")
          )
            .replace(/(?:·\s*){2,}/g, "· ")
            .replace(/^(?:·\s*)+/, "")
        )
        .filter(Boolean);
      if (cells.length < 2) return null;
      if (cells.every((c) => /^[-:\s]+$/.test(c))) return null;
      if (!tableHeaderSeen) {
        tableHeaderSeen = true;
        return null;
      }
      const cleanCells =
        cells.length >= 3 && /^\d+$/.test(cells[0]) ? cells.slice(1) : cells;
      return {
        cells: cleanCells,
        joined: `${cleanCells[0]}: ${cleanCells.slice(1).join(" — ")}`,
      };
    };

    const scoreFact = (text, heading, isTable) => {
      const codeCnt = countCodeTokens(text);
      let score = 0;
      if (/충돌|치명적|오판|버그|실패|미반영|누락|차단|장애|위험|빈틈|결함/.test(text)) score += 6;
      if (/폭발 반경|Blast Radius|영향 범위|당장|실발송|운영 서버/.test(text)) score += 5;
      if (/\d+\s*(?:개|건|곳|회|%|초|분|가지)/.test(text)) score += 3;
      if (/점검|실측|판정|원인|요약|비교|결론|폭발/.test(heading)) score += 2;
      if (!isTable) score += 3;
      if (codeCnt >= 2) score -= codeCnt * 5;
      else if (codeCnt === 1) score -= 2;
      if (/선택지 버튼|터미널|붙여 넣어|커밋\s*대상|검수 대상 커밋/.test(text)) score -= 4;
      return score;
    };

    let captureWhyWarnBlock = false;

    for (const rawLine of clean.split("\n")) {
      const indent = (rawLine.match(/^(\s*)/) || ["", ""])[1].length;
      const ln = rawLine.trim();
      if (ln.startsWith("```")) {
        inCode = !inCode;
        continue;
      }
      if (inCode || !ln) {
        tableHeaderSeen = false;
        if (!ln) captureWhyWarnBlock = false;
        continue;
      }
      if (/^[-*_]{3,}$/.test(ln)) {
        tableHeaderSeen = false;
        activeReasonTarget = "";
        captureWhyWarnBlock = false;
        if (leads.length >= 1) leadDone = true;
        continue;
      }
      const hm = ln.match(/^#{1,4}\s+(.+)$/);
      if (hm) {
        tableHeaderSeen = false;
        activeReasonTarget = "";
        captureWhyWarnBlock = false;
        curHeading = stCleanSummaryInline(hm[1]);
        if (/오늘의 1분 원리|작업 결과 캡처/.test(curHeading)) break;
        if (/쉬운 비유|쉬운 요약|핵심 요약|결론/.test(curHeading) && leads.length === 0) {
          continue;
        }
        if (leads.length >= 1) leadDone = true;
        continue;
      }
      if (stTryParseStandaloneImageLine(ln)) continue;

      const isSubBullet = indent >= 2 && /^(?:[-*•]|\d+[.)])\s+/.test(ln);
      const rawPlain = stCleanSummaryInline(
        ln.replace(/<br\s*\/?>/gi, " · ").replace(/^(?:[-*•>]|\d+[.)])\s*/, "")
      ).replace(/^\*+\s*/, "");

      // Collect nested sub-bullet reasons immediately following a matched warn/core/rec line.
      if (isSubBullet && activeReasonTarget && rawPlain) {
        if (activeReasonTarget === "warn") pushReason(warnReasons, rawPlain, 4);
        else if (activeReasonTarget === "rec") pushReason(recReasons, rawPlain, 4);
        else if (activeReasonTarget === "core") pushReason(coreReasons, rawPlain, 3);
        continue;
      }
      if (captureWhyWarnBlock && /^\d+[.)]\s+|^[-*•]\s+/.test(ln) && rawPlain) {
        pushReason(warnReasons, rawPlain, 4);
        continue;
      }
      if (!isSubBullet) {
        activeReasonTarget = "";
      }

      // Recognize explicit plain-Korean CEO summary bullets (- 주의:, - 핵심:, - 추천:) anywhere in intro.
      if (!leadDone && /^[-*•]\s*/.test(ln) && /^(?:주의|비추천|경고|핵심|추천)\s*[—–\-:]/.test(rawPlain)) {
        if (/^(?:주의|비추천|경고)/.test(rawPlain) && !warnLine) {
          warnLine = humanizeLine(rawPlain);
          activeReasonTarget = "warn";
          continue;
        }
        if (/^핵심/.test(rawPlain) && !explicitCore) {
          explicitCore = humanizeLine(rawPlain);
          activeReasonTarget = "core";
          continue;
        }
        if (/^추천/.test(rawPlain) && recPriority < 3) {
          recLine = humanizeLine(rawPlain);
          recPriority = 3;
          activeReasonTarget = "rec";
          continue;
        }
      }

      if (!leadDone) {
        if (ln.startsWith("|")) {
          leadDone = true;
        } else {
          if (!rawPlain) continue;
          if (/^사전 안내:/.test(rawPlain) && leads.length >= 1) continue;
          leads.push(rawPlain);
          continue;
        }
      }

      // Capture "왜 위험한가요?" / "비추천 이유" block into warnReasons.
      if (/^왜\s*(?:위험|비추천|문제|안\s*되)|비추천\s*(?:하는\s*)?이유/.test(rawPlain)) {
        captureWhyWarnBlock = true;
        continue;
      }

      // After lead section: extract plain-Korean decision points & their expandable reasons.
      let candidate = "";
      let isTable = false;
      if (ln.startsWith("|")) {
        const row = cleanTableRow(ln);
        isTable = true;
        if (!row) continue;
        // Pull pros/cons only from the primary recommended row (never from "비추천" or secondary rows).
        const lastCell = row.cells[row.cells.length - 1] || "";
        const hasRecTableAlready = recReasons.some((x) => x.startsWith("장점:") || x.startsWith("유의점:"));
        if (/추천/.test(lastCell) && !/비추천/.test(lastCell) && !hasRecTableAlready && row.cells.length >= 3) {
          const pros = row.cells[1] ? `장점: ${row.cells[1]}` : "";
          const cons = row.cells[2] && row.cells.length >= 4 ? `유의점: ${row.cells[2]}` : "";
          if (pros) pushReason(recReasons, pros, 4);
          if (cons) pushReason(recReasons, cons, 4);
        }
        candidate = row.joined;
      } else {
        tableHeaderSeen = false;
        candidate = rawPlain;
      }
      if (!candidate || candidate.length < 8) continue;
      if (/^(?:참고|통과 기준|대안 대비 트레이드오프|검수 대상 커밋):/.test(candidate)) continue;

      const leadJoined = leads.join(" ");
      if (leadJoined.includes(candidate.slice(0, 28))) continue;

      if (
        !isTable &&
        /^(?:비추천|주의|경고|문제 있음|치명적)|이 방식은 문제가/.test(candidate)
      ) {
        if (!warnLine) {
          warnLine = humanizeLine(candidate);
          activeReasonTarget = "warn";
        } else if (warnReasons.length < 4 && /^비추천\s*[②③23]/.test(candidate)) {
          pushReason(warnReasons, candidate, 4);
          activeReasonTarget = "warn";
        }
        continue;
      }

      if (
        !isTable &&
        (/^(?:추천 결론|추천 이유)/.test(candidate) ||
          /지금 바로 하실 일|추천|다음 단계|선택표/.test(curHeading) ||
          /^(?:가장 빠른 방법|추천)\s*[:(]|\(추천\)/.test(candidate))
      ) {
        const isStrongRec = /^(?:추천 결론|가장 빠른 방법\s*\(추천\))|\(추천\)/.test(candidate);
        const prio = isStrongRec ? 2 : 1;
        const cleanedRec = softenJargon(
          candidate.replace(/\(\s*추천\s*\)\s*[:·-]\s*/g, " — ")
        );
        if (prio > recPriority) {
          // If the strong recommendation has 2+ sentences (headline + reason), split headline and put reason inside `>`!
          const sentSplit = cleanedRec.match(/^([^.!?]+[.!?])\s+(.+)$/);
          if (sentSplit && sentSplit[1].length >= 16 && sentSplit[2].length >= 14) {
            recLine = sentSplit[1].trim();
            pushReason(recReasons, sentSplit[2], 4);
          } else {
            recLine = cleanedRec;
          }
          recPriority = prio;
          activeReasonTarget = "rec";
        } else if (recReasons.length < 3 && /지금 바로 하실 일/.test(curHeading)) {
          pushReason(recReasons, cleanedRec, 4);
        }
        continue;
      }

      const sc = scoreFact(candidate, curHeading, isTable);
      if (sc >= 5 && factCandidates.length < 18) {
        const cleanedFact = humanizeLine(
          candidate.replace(/^(?:영향 범위\s*·\s*Blast Radius[^:]*:|문제 위치\s*\(5층 지도\):)\s*/i, "")
        );
        factCandidates.push({ text: cleanedFact, score: sc });
      }
    }

    const highlights = [];
    const seen = new Set();
    const pushHl = (tag, text, warn, reasons = []) => {
      const t = String(text || "").trim();
      if (!t) return;
      const key = t.slice(0, 24);
      if (seen.has(key)) return;
      seen.add(key);
      highlights.push({
        tag,
        text: t,
        warn: Boolean(warn),
        reasons: Array.isArray(reasons) ? reasons.filter(Boolean) : [],
      });
    };

    if (explicitCore) {
      pushHl("핵심", explicitCore, false, coreReasons);
    } else {
      factCandidates.sort((a, b) => b.score - a.score);
      const maxFacts = warnLine && recLine ? 1 : warnLine || recLine ? 1 : 2;
      for (const fc of factCandidates) {
        if (highlights.filter((h) => h.tag === "핵심").length >= maxFacts) {
          break;
        }
        pushHl("핵심", fc.text, false, []);
      }
    }
    if (recLine && highlights.length < 3) pushHl("추천", recLine, false, recReasons);
    if (warnLine && highlights.length < 3) pushHl("주의", warnLine, true, warnReasons);
    if (highlights.length < 2 && factCandidates.length) {
      for (const fc of factCandidates) {
        if (highlights.length >= 2) break;
        pushHl("핵심", fc.text, false, []);
      }
    }

    return { leads, highlights };
  }

  function stStripLeadingIntroSection(md) {
    const clean = String(md || "")
      .replace(/\[\[V2_NEXT_CHOICES:[\s\S]*?\]\]/g, "")
      .replace(/\[\[V2_CHOICES_START\]\][\s\S]*?(?:\[\[V2_CHOICES_END\]\]|$)/g, "")
      .replace(/\r\n/g, "\n")
      .trim();
    if (!clean) return "";
    const lines = clean.split("\n");
    let i = 0;
    let sawLeadText = false;
    let inCode = false;
    while (i < lines.length) {
      const ln = lines[i].trim();
      if (ln.startsWith("```")) {
        inCode = !inCode;
        break;
      }
      if (!ln) {
        i += 1;
        continue;
      }
      if (/^[-*_]{3,}$/.test(ln)) {
        if (sawLeadText) {
          i += 1;
          break;
        }
        i += 1;
        continue;
      }
      const hm = ln.match(/^#{1,4}\s+(.+)$/);
      if (hm) {
        const headingText = stCleanSummaryInline(hm[1]);
        if (!sawLeadText && /쉬운 비유|쉬운 요약|핵심 요약|결론/.test(headingText)) {
          i += 1;
          continue;
        }
        if (sawLeadText) break;
        break;
      }
      if (ln.startsWith("|")) break;
      sawLeadText = true;
      i += 1;
    }
    while (i < lines.length && !lines[i].trim()) i += 1;
    return lines.slice(i).join("\n").trim();
  }

  function stRenderChatSummaryHtml(md, fallbackLead) {
    const sum = stChatSummaryFromMarkdown(md);
    const leadLines = sum.leads.length ? sum.leads : fallbackLead ? [fallbackLead] : [];
    const hlHtml = sum.highlights.length
      ? `<ul class="st-cb-bullets st-cb-highlights">${sum.highlights
          .map((h) => {
            const cls = h.warn ? ' class="is-warn"' : "";
            const tagHtml = `<b class="st-cb-hl-tag${h.warn ? " is-warn" : ""}">${esc(h.tag)}</b>`;
            if (Array.isArray(h.reasons) && h.reasons.length) {
              const reasonItems = h.reasons.map((r) => `<li>${esc(r)}</li>`).join("");
              const whyLabel = h.warn ? "비추천 이유" : h.tag === "추천" ? "추천 이유" : "자세히";
              return `<li${cls}><details class="st-cb-hl-fold"><summary>${tagHtml}<span class="st-cb-hl-txt">${esc(h.text)}</span><span class="st-cb-hl-why">${whyLabel}</span></summary><ul class="st-cb-hl-reasons">${reasonItems}</ul></details></li>`;
            }
            return `<li${cls}>${tagHtml}${esc(h.text)}</li>`;
          })
          .join("")}</ul>`
      : "";
    return leadLines.map((l) => `<p class="st-cb-lead">${esc(l)}</p>`).join("") + hlHtml;
  }

  function stChatFriendlyTextFromMarkdown(md) {
    return stChatSummaryFromMarkdown(md).leads.join("\n");
  }

  function stSyncMasterCountsFromView(j, view) {
    if (!j || !view) return;
    const totalCount = Number(view.total_count ?? (Array.isArray(view.children) ? view.children.length : 0));
    const doneCount = Number(view.done_count ?? 0);
    const succeededCount = Number(view.succeeded_count ?? 0);
    const failedCount = Number(view.failed_count ?? 0);
    const needsMergeCount = Number(view.needs_merge_count ?? 0);
    j.masterLive = { totalCount, doneCount, succeededCount, failedCount, needsMergeCount };
    j.masterMeta = Object.assign({}, j.masterMeta || {}, {
      total_count: totalCount,
      done_count: doneCount,
      succeeded_count: succeededCount,
      failed_count: failedCount,
      needs_merge_count: needsMergeCount,
    });
    if (j.masterCompleted) {
      j.stuck = failedCount > 0;
    }
  }

  function stRunCacheNeedsRefresh(t, cached) {
    if (!t || !t.runId) return false;
    if (!cached) return true;
    const cachedState = (cached.run && cached.run.state) || "";
    const liveState = t.runState || "";
    if (liveState && cachedState && liveState !== cachedState) return true;
    if (ST_RUN_WORKING.includes(cachedState) && t.status !== "working") return true;
    const cachedMq = (cached.merge_queue_item && cached.merge_queue_item.status) || "";
    const liveMq = (t.merge && t.merge.status) || "";
    if (liveMq && cachedMq && liveMq !== cachedMq) return true;
    if (
      t.status !== "working" &&
      cached.receipt &&
      String(cached.receipt.line1_what || "").includes("작업 진행 중")
    ) {
      return true;
    }
    return false;
  }

  function stMasterViewIsTerminal(cached) {
    if (!cached) return false;
    if (typeof cached.is_terminal === "boolean") return cached.is_terminal;
    const stName = String(cached.state || "").trim().toLowerCase();
    if (["completed", "partial_failed", "failed", "cancelled", "done", "needs_merge"].includes(stName)) {
      return true;
    }
    const total = Number(cached.total_count ?? 0);
    const running = Number(cached.running_count ?? 0);
    return total > 0 && running === 0 && !cached.aggregating;
  }

  function stMasterCacheNeedsRefresh(t, cached) {
    if (!t || !t.isMaster) return false;
    if (!cached) return true;
    const cachedTerminal = stMasterViewIsTerminal(cached);
    if (cachedTerminal !== Boolean(t.masterCompleted)) return true;
    if (t.status !== "working" && !cachedTerminal) return true;
    return false;
  }

  function stHydrateCooldownReady(key, minGapMs = 3000) {
    if (!st.chatHydrateAt) st.chatHydrateAt = new Map();
    const last = Number(st.chatHydrateAt.get(key) || 0);
    return Date.now() - last >= minGapMs;
  }

  async function stHydrateChatThread(room) {
    if (!room || !Array.isArray(room.turns) || !room.turns.length) return;
    if (!st.masterViewCache) st.masterViewCache = new Map();
    if (!st.threadRunCache) st.threadRunCache = new Map();
    if (!st.chatHydrating) st.chatHydrating = new Set();
    if (!st.chatHydrateAt) st.chatHydrateAt = new Map();
    let changed = false;
    const targets = room.turns.slice(-3); // 최근 3턴 상세 데이터 백그라운드 동기화
    await Promise.all(
      targets.map(async (t) => {
        if (!t || t.demo || t.pending) return;
        const mKey = `m:${t.id}`;
        const rKey = t.runId ? `r:${t.runId}` : "";
        if (
          t.isMaster &&
          stMasterCacheNeedsRefresh(t, st.masterViewCache.get(t.id)) &&
          !st.chatHydrating.has(mKey) &&
          stHydrateCooldownReady(mKey, 3000)
        ) {
          st.chatHydrating.add(mKey);
          st.chatHydrateAt.set(mKey, Date.now());
          try {
            const prevView = st.masterViewCache.get(t.id);
            const prevSig = prevView
              ? `${prevView.state || ""}:${prevView.done_count || 0}:${prevView.succeeded_count || 0}:${prevView.failed_count || 0}:${prevView.needs_merge_count || 0}:${(prevView.report_ko || "").length}`
              : "";
            const view = await api(`/api/v1/tasks/${stEnc(t.id)}/master`);
            if (view) {
              st.masterViewCache.set(t.id, view);
              stSyncMasterCountsFromView(t, view);
              const nextSig = `${view.state || ""}:${view.done_count || 0}:${view.succeeded_count || 0}:${view.failed_count || 0}:${view.needs_merge_count || 0}:${(view.report_ko || "").length}`;
              if (nextSig !== prevSig) changed = true;
            }
          } catch (_) {
          } finally {
            st.chatHydrating.delete(mKey);
          }
        } else if (
          t.runId &&
          stRunCacheNeedsRefresh(t, st.threadRunCache.get(t.runId)) &&
          !st.chatHydrating.has(rKey) &&
          stHydrateCooldownReady(rKey, 3000)
        ) {
          st.chatHydrating.add(rKey);
          st.chatHydrateAt.set(rKey, Date.now());
          try {
            const prevRun = st.threadRunCache.get(t.runId);
            const prevSig = prevRun
              ? `${prevRun.run ? prevRun.run.state : ""}:${prevRun.merge_queue_item ? prevRun.merge_queue_item.status : ""}:${prevRun.independent_review && prevRun.independent_review.latest ? prevRun.independent_review.latest.status : ""}:${prevRun.check_weakenings && Array.isArray(prevRun.check_weakenings.findings) ? prevRun.check_weakenings.findings.length : 0}:${(prevRun.worker_summary || "").length}:${Array.isArray(prevRun.artifacts) ? prevRun.artifacts.length : 0}`
              : "";
            const d = await api(`/api/v1/runs/${stEnc(t.runId)}`);
            if (d) {
              st.threadRunCache.set(t.runId, d);
              const nextSig = `${d.run ? d.run.state : ""}:${d.merge_queue_item ? d.merge_queue_item.status : ""}:${d.independent_review && d.independent_review.latest ? d.independent_review.latest.status : ""}:${d.check_weakenings && Array.isArray(d.check_weakenings.findings) ? d.check_weakenings.findings.length : 0}:${(d.worker_summary || "").length}:${Array.isArray(d.artifacts) ? d.artifacts.length : 0}`;
              if (nextSig !== prevSig) changed = true;
            }
          } catch (_) {
          } finally {
            st.chatHydrating.delete(rKey);
          }
        }
      })
    );
    if (changed && st.activeThreadId === room.id) {
      stRenderPanel(false);
      stRenderChatDock(false);
    }
  }

  const ST_STUDY_CONCEPT_CATALOG = [
    { re: /git\s*stash|임시\s*보관/i, label: "git stash", hint: "임시 보관함" },
    { re: /merge\s*conflict|합병\s*충돌|충돌|rebase|리베이스/i, label: "Merge Conflict", hint: "코드 합병 충돌" },
    { re: /cache|캐시|sw\.js|service\s*worker/i, label: "Cache Invalidation", hint: "캐시 갱신" },
    { re: /worktree|워크트리|격리/i, label: "Git Worktree", hint: "독립 작업 공간" },
    { re: /webhook|웹훅|telegram|텔레그램|알림/i, label: "Webhook · Polling", hint: "실시간 알림 통신" },
    { re: /idempotency|멱등|중복\s*(?:실행|생성|요청)/i, label: "Idempotency", hint: "중복 실행 방지" },
    { re: /mutex|lock|락|동시성|병렬/i, label: "Mutex · Concurrency", hint: "동시 작업 잠금" },
    { re: /tls|http2|ja3|지문|패킷|packet|proxy|프록시/i, label: "TLS/HTTP2 Fingerprint", hint: "브라우저 지문 위장" },
    { re: /oauth|cookie|쿠키|세션|session|로그인|인증|토큰/i, label: "Session & Auth", hint: "로그인 세션 유지" },
    { re: /scheduler|스케줄러|cron|루틴|자동화|daemon/i, label: "Scheduler · Cron", hint: "예약 자동 실행" },
    { re: /sqlite|database|db|마이그레이션|백필|backfill|테이블/i, label: "DB Migration", hint: "장부 구조 변경" },
    { re: /ssot|단일\s*진실|불일치|동기화/i, label: "SSOT", hint: "단일 기준 통일" },
    { re: /moa|원탁|오케스트레이션|라우팅|분배|에이전트/i, label: "Orchestration", hint: "AI 업무 분배 설계" },
    { re: /guard|차단기|circuit|kill\s*switch|안전\s*장치|weakening/i, label: "Guardrail · Circuit Breaker", hint: "안전 차단 장치" },
    { re: /cargo\s*test|pytest|테스트|검증|회귀|clippy/i, label: "Verification Gate", hint: "자동 검증 관문" },
    { re: /api|엔드포인트|endpoint|http|404|500/i, label: "REST API", hint: "화면-서버 통신 창구" },
    { re: /css|레이아웃|모달|ui|반응형|다크모드/i, label: "UI Layout & State", hint: "화면 구조·상태 설계" },
    { re: /blast\s*radius|폭발\s*반경|영향\s*범위/i, label: "Blast Radius", hint: "수정 영향 범위" },
    { re: /rust|python|이식|포팅|리팩터/i, label: "System Porting", hint: "언어·구조 이식" },
  ];

  function stExtractStudyTopics(turn, cachedRun, cachedMaster) {
    const out = [];
    const seen = new Set();
    const pushTopic = (label, hint) => {
      const cleanLabel = String(label || "").replace(/[`*_~]/g, "").trim();
      const cleanHint = String(hint || "").replace(/[`*_~]/g, "").trim();
      if (!cleanLabel || cleanLabel.length < 2) return;
      const key = cleanLabel.toLowerCase();
      if (seen.has(key)) return;
      seen.add(key);
      out.push({
        label: stClipSummary(cleanLabel, 24),
        hint: stClipSummary(cleanHint, 18),
      });
    };

    const corpusParts = [
      turn.title || "",
      turn.consultReport || "",
      (cachedMaster && cachedMaster.report_ko) || "",
      (cachedRun && cachedRun.receipt && `${cachedRun.receipt.line1_what || ""} ${cachedRun.receipt.line2_verified || ""}`) || "",
      (cachedRun && cachedRun.failure_reason) || "",
    ];
    const corpus = corpusParts.join("\n");

    // 1) 보고서 '오늘의 1분 원리'에서 명시된 핵심 개념 최우선 추출
    const mConcept = corpus.match(/오늘의 핵심 개념[^:\n]*:\s*\*?\*?`?([^`=\n(]{2,42})`?\s*(?:=|\()([^)\n]{2,36})/);
    if (mConcept) {
      pushTopic(mConcept[1], mConcept[2]);
    }

    // 2) 실제 작업 맥락에 등장한 실전 CTO 개념 매칭
    for (const item of ST_STUDY_CONCEPT_CATALOG) {
      if (out.length >= 3) break;
      if (item.re.test(corpus)) {
        pushTopic(item.label, item.hint);
      }
    }

    // 3) 3개 미만이면 이번 작업 유형에 맞는 실전 기본 개념으로 보완
    const fallbacks = turn.isMaster
      ? [
          ["Orchestration", "병렬 업무 분배"],
          ["Blast Radius", "수정 영향 범위"],
          ["Verification Gate", "자동 검증 관문"],
        ]
      : turn.consultCompleted
        ? [
            ["5-Layer Stack", "5층 시스템 지도"],
            ["Trade-off", "선택지 장단점 판단"],
            ["SSOT", "단일 기준 설계"],
          ]
        : [
            ["5-Layer Stack", "5층 시스템 지도"],
            ["Verification Gate", "자동 검증 관문"],
            ["Blast Radius", "수정 영향 범위"],
          ];
    for (const [lbl, hnt] of fallbacks) {
      if (out.length >= 3) break;
      pushTopic(lbl, hnt);
    }
    return out.slice(0, 3);
  }

  function stCleanUserBubblePrompt(turn) {
    let raw = stExtractCorePromptClean(turn.description, stPlainTitle(turn)) || stPlainTitle(turn);
    // 옛날 데이터에 마크다운 표·file:/// 링크 덩어리가 딸려온 경우 깔끔하게 정리
    raw = raw
      .replace(/\[([^\]]+)\]\(file:\/\/\/[^)]+\)/g, "$1")
      .replace(/file:\/\/\/\S+/g, "")
      .replace(/^\|[^\n]*\|\s*$/gm, "")
      .replace(/\n{3,}/g, "\n\n")
      .trim();
    if (!raw || raw.length < 2) {
      raw = stPlainTitle(turn) || "요청 전달";
    }
    return raw;
  }

  // ---------- 엘빈 실시간 SSE 스트리밍 (agy stream-json -> 채팅 말풍선) ----------
  const stLiveStreams = new Map();

  function stCleanLiveStreamPreview(raw) {
    let txt = String(raw || "");
    const tagIdx = txt.indexOf("[[V2_NEXT_CHOICES:");
    if (tagIdx !== -1) txt = txt.slice(0, tagIdx);
    return txt.trimEnd();
  }

  function stGetLiveStreamEntry(turn) {
    if (!turn) return null;
    const keys = [];
    if (turn.id) keys.push(turn.id);
    if (turn.dispatchKey) keys.push(turn.dispatchKey);
    for (const k of keys) {
      const e = stLiveStreams.get(k);
      if (e) {
        if (e.linkedTaskId && stLiveStreams.has(e.linkedTaskId)) {
          return stLiveStreams.get(e.linkedTaskId);
        }
        return e;
      }
    }
    return null;
  }

  function stFormatLogClock(atMs) {
    try {
      const d = atMs ? new Date(Number(atMs)) : new Date();
      const hh = String(d.getHours()).padStart(2, "0");
      const mm = String(d.getMinutes()).padStart(2, "0");
      const ss = String(d.getSeconds()).padStart(2, "0");
      return `${hh}:${mm}:${ss}`;
    } catch (_) {
      return "";
    }
  }

  function stRenderLiveTraceHtml(logs) {
    if (!Array.isArray(logs) || !logs.length) return "";
    return logs
      .map((item) => `<li><time>${esc(item.time || "")}</time><span>${esc(item.text || "")}</span></li>`)
      .join("");
  }

  function stPatchLiveStreamDom(key, entry) {
    const dock = st.dom && st.dom.chatDock;
    if (!dock || !entry) return;
    const msgEl = dock.querySelector("#stChatMessages");
    if (!msgEl) return;
    const targetKeys = [String(key || "")];
    for (const [k, v] of stLiveStreams.entries()) {
      if (v && v.linkedTaskId === key && k !== key) {
        targetKeys.push(k);
      }
    }
    const wasNearBottom = msgEl.scrollHeight - msgEl.scrollTop - msgEl.clientHeight < 110;
    const preview = entry.text ? stCleanLiveStreamPreview(entry.text) : "";
    const html = preview
      ? `<div class="st-md">${stMarkdownHtml(preview, { withJump: false })}</div>${entry.done ? "" : '<span class="st-live-cursor" aria-hidden="true">▍</span>'}`
      : "";
    const logHtml = stRenderLiveTraceHtml(entry.logs);
    for (const tk of targetKeys) {
      const safeKey = String(tk).replace(/"/g, '\\"');
      if (entry.statusText) {
        msgEl.querySelectorAll(`[data-live-status="${safeKey}"]`).forEach((el) => {
          el.textContent = `실시간 진행 보기 · ${entry.statusText}`;
        });
      }
      if (entry.text) {
        msgEl.querySelectorAll(`[data-live-stream="${safeKey}"]`).forEach((el) => {
          el.hidden = !html;
          el.innerHTML = html;
        });
      }
      if (logHtml) {
        msgEl.querySelectorAll(`[data-live-log="${safeKey}"]`).forEach((el) => {
          el.hidden = false;
          el.innerHTML = logHtml;
          el.scrollTop = el.scrollHeight;
        });
      }
      if (entry.longRunning) {
        msgEl.querySelectorAll(`[data-live-long="${safeKey}"]`).forEach((el) => {
          el.hidden = false;
        });
      }
    }
    if (wasNearBottom) {
      msgEl.scrollTop = msgEl.scrollHeight;
    }
  }

  function stSubscribeLiveStream(streamKey) {
    const key = String(streamKey || "").trim();
    if (!key) return;
    let entry = stLiveStreams.get(key);
    if (entry && (entry.active || entry.done)) return;
    entry = entry || {
      key,
      text: "",
      statusText: "",
      logs: [],
      longRunning: false,
      linkedTaskId: "",
      lastSeq: 0,
      active: false,
      done: false,
      controller: null,
    };
    entry.active = true;
    const controller = new AbortController();
    entry.controller = controller;
    stLiveStreams.set(key, entry);

    const headers = { Accept: "text/event-stream" };
    if (state.token) {
      headers["Authorization"] = `Bearer ${state.token}`;
    }
    const url = `/api/v1/elvin/stream/${stEnc(key)}?after=${entry.lastSeq || 0}`;
    void (async () => {
      try {
        const res = await fetch(url, {
          method: "GET",
          credentials: "same-origin",
          cache: "no-store",
          headers,
          signal: controller.signal,
        });
        if (!res.ok || !res.body) {
          entry.active = false;
          return;
        }
        const reader = res.body.getReader();
        const decoder = new TextDecoder("utf-8");
        let buf = "";
        let curEvent = "message";
        let dataLines = [];
        const flushFrame = () => {
          if (!dataLines.length) {
            curEvent = "message";
            return;
          }
          const rawData = dataLines.join("\n");
          dataLines = [];
          const evKind = curEvent;
          curEvent = "message";
          let ev = null;
          try {
            ev = JSON.parse(rawData);
          } catch (_) {
            return;
          }
          if (ev && typeof ev.seq === "number" && ev.seq > entry.lastSeq) {
            entry.lastSeq = ev.seq;
          }
          const kind = (ev && ev.kind) || evKind;
          if (kind === "status" || kind === "tool") {
            if (ev && ev.stage === "long_running") {
              entry.longRunning = true;
            }
            if (ev && ev.text) {
              entry.statusText = String(ev.text);
              stPatchLiveStreamDom(key, entry);
            }
          } else if (kind === "log") {
            if (ev && ev.text) {
              if (!Array.isArray(entry.logs)) entry.logs = [];
              entry.logs.push({
                time: stFormatLogClock(ev.at_ms),
                text: String(ev.text),
              });
              if (entry.logs.length > 40) {
                entry.logs.splice(0, entry.logs.length - 40);
              }
              stPatchLiveStreamDom(key, entry);
            }
          } else if (kind === "delta") {
            if (ev && ev.text) {
              entry.text += String(ev.text);
              if (!entry.statusText || entry.statusText.includes("준비")) {
                entry.statusText = "실시간 답변 작성 중...";
              }
              stPatchLiveStreamDom(key, entry);
            }
          } else if (kind === "linked_task" && ev && ev.linked_task_id) {
            entry.linkedTaskId = String(ev.linked_task_id);
            if (ev.text) entry.statusText = String(ev.text);
            stSubscribeLiveStream(entry.linkedTaskId);
            stPatchLiveStreamDom(key, entry);
          } else if (kind === "done" || kind === "error") {
            entry.done = true;
            entry.active = false;
            if (!entry.linkedTaskId) {
              if (kind === "done" && !entry.text && ev && ev.text) {
                entry.text = String(ev.text);
              }
              stPatchLiveStreamDom(key, entry);
            }
          }
        };
        while (true) {
          const { value, done } = await reader.read();
          if (done) break;
          buf += decoder.decode(value, { stream: true });
          const lines = buf.split(/\r?\n/);
          buf = lines.pop() || "";
          for (const line of lines) {
            if (line === "") {
              flushFrame();
            } else if (line.startsWith(":")) {
              // keepalive comment
            } else if (line.startsWith("event:")) {
              curEvent = line.slice(6).trim();
            } else if (line.startsWith("data:")) {
              dataLines.push(line.slice(5).trimStart());
            }
          }
        }
        flushFrame();
      } catch (_) {
        // Network sleep or abort; polling fallback remains active.
      } finally {
        entry.active = false;
        if (stLiveStreams.size > 48) {
          for (const [k, v] of stLiveStreams.entries()) {
            if (v.done && k !== key) {
              stLiveStreams.delete(k);
              if (stLiveStreams.size <= 32) break;
            }
          }
        }
      }
    })();
  }

  function stRenderChatTurnHtml(turn, isLatestTurn) {
    const userPrompt = stCleanUserBubblePrompt(turn);
    const isLongPrompt = userPrompt.length > 220 || userPrompt.split("\n").length > 5;
    const shortPrompt = isLongPrompt ? stClipSummary(userPrompt.replace(/\s+/g, " "), 190) : userPrompt;
    const timeTxt = stCompactAge(turn.createdAt);
    const isWorking = turn.status === "working" || stIsPreDeploy(turn) || turn.pending;
    const cachedMaster = turn.isMaster && st.masterViewCache ? st.masterViewCache.get(turn.id) : null;
    const cachedRun = turn.runId && st.threadRunCache ? st.threadRunCache.get(turn.runId) : null;
    const acked = st.acked.has(turn.id);
    const foldKey = `turn:${turn.id}`;
    const isFoldOpen = st.chatExpandedFolds && st.chatExpandedFolds.has(foldKey);

    // 1) 대표님 말풍선 (오른쪽)
    const userBubbleHtml = `
      <div class="st-cb-row is-ceo">
        <div class="st-cb-bubble is-ceo">
          ${
            isLongPrompt
              ? `<div class="st-cb-text">${esc(shortPrompt)}</div>
                 <details class="st-cb-user-more"><summary>원문 전체 보기</summary><div class="st-cb-text st-cb-user-full">${esc(userPrompt)}</div></details>`
              : `<div class="st-cb-text">${esc(userPrompt)}</div>`
          }
          ${timeTxt ? `<span class="st-cb-time">${esc(timeTxt)}</span>` : ""}
        </div>
      </div>`;

    // 2) 분배 점선 칩 (가운데 1줄 — 동물의 숲 스타일)
    let dividerChipHtml = "";
    if (turn.isMaster) {
      const childList =
        (cachedMaster && Array.isArray(cachedMaster.children) && cachedMaster.children) ||
        (Array.isArray(turn.childJobs) && turn.childJobs) ||
        [];
      if (childList.length) {
        const whoList = childList
          .map((c) => {
            const eid = String(c.employee_id || c.employeeId || "").toLowerCase();
            const nm = stName(eid) || c.employee_name || eid || "직원";
            const role = ST_ROLE_BY_ID[eid] || "";
            const label = role && eid !== ST_CHIEF ? `${nm}·${role}` : nm;
            const pn = c.project_name || c.projectName || "";
            const reason = String(c.role_reason || c.roleReason || "").trim();
            const base = pn ? `${label}(${pn})` : label;
            return reason ? `${base} — ${reason}` : base;
          })
          .join(", ");
        const tip = childList
          .map((c) => String(c.role_reason || c.roleReason || "").trim())
          .filter(Boolean)
          .join(" / ");
        const tipAttr = tip ? ` title="${esc(tip)}"` : "";
        dividerChipHtml = `<div class="st-cb-divider"><span${tipAttr}>팀원에게 일을 나눠줬어요: ${esc(whoList)}</span></div>`;
      }
    } else if (!turn.consultCompleted && turn.employeeId && turn.employeeId !== ST_CHIEF) {
      const eid = String(turn.employeeId || "").toLowerCase();
      const nm = stName(eid);
      const role = ST_ROLE_BY_ID[eid] || "";
      const label = role ? `${nm}·${role}` : nm;
      const pn = turn.projectName && turn.projectName !== "엘빈 자동 분류" ? `(${turn.projectName})` : "";
      const reason = String(turn.roleReason || "").trim();
      const tipAttr = reason ? ` title="${esc(reason)}"` : "";
      const reasonTxt = reason ? ` — ${reason}` : "";
      dividerChipHtml = `<div class="st-cb-divider"><span${tipAttr}>${esc(label)}${esc(pn)}${esc(reasonTxt)}에게 맡겼어요</span></div>`;
    }

    // 3) 진행 중일 때만 보이는 실시간 '>' 토글 + 실시간 SSE 스트리밍·워커 활동 추적 + 1시간 초과 경고
    if (isWorking) {
      const liveKey = turn.pending && turn.dispatchKey ? turn.dispatchKey : turn.id;
      const shouldStreamLive = Boolean(turn.pending && turn.dispatchKey) || !turn.isMaster;
      if (shouldStreamLive && liveKey && !turn.demo) {
        stSubscribeLiveStream(liveKey);
      }
      const liveEntry = stGetLiveStreamEntry(turn);
      const effectiveStreamKey = (liveEntry && liveEntry.key) || liveKey || "";
      const pct = Math.floor(turn.progress || 0);
      const elapsedMins = stElapsedMinutesOf(turn);
      const isLongRunning = Boolean((liveEntry && liveEntry.longRunning) || elapsedMins >= 60);
      const elapsedText =
        (typeof stFormatElapsedKo === "function" &&
          stFormatElapsedKo(turn.runCreatedAt || turn.dispatchedAt || turn.createdAt, Date.now())) ||
        (elapsedMins > 0 ? `${elapsedMins}분 경과` : "");
      let liveLabel = (liveEntry && liveEntry.statusText) || turn.stageLabel || "진행 중";
      const changedFilesMeta =
        typeof turn.liveChangedCount === "number" && turn.liveChangedCount > 0
          ? `<p class="st-cb-live-files">수정 중인 파일 ${turn.liveChangedCount}개${
              Array.isArray(turn.liveChangedSample) && turn.liveChangedSample.length
                ? `: ${esc(turn.liveChangedSample.slice(0, 4).join(", "))}${turn.liveChangedCount > 4 ? ` 외 ${turn.liveChangedCount - 4}개` : ""}`
                : ""
            }</p>`
          : "";
      const liveLogHtml = stRenderLiveTraceHtml(liveEntry && liveEntry.logs);
      let liveDetailHtml = `${elapsedText ? `<p class="st-cb-live-meta">경과 시간: ${esc(elapsedText)}${isLongRunning ? " (1시간 초과 · 강제 중단 없음)" : ""}</p>` : ""}${changedFilesMeta}<p class="st-hint">${esc(stLeadText(turn, null))}</p><ul class="st-cb-live-trace" data-live-log="${esc(effectiveStreamKey)}"${liveLogHtml ? "" : " hidden"}>${liveLogHtml}</ul>`;
      const livePreview = liveEntry && liveEntry.text ? stCleanLiveStreamPreview(liveEntry.text) : "";
      const liveStreamHtml = livePreview
        ? `<div class="st-md">${stMarkdownHtml(livePreview, { withJump: false })}</div>${liveEntry && liveEntry.done ? "" : '<span class="st-live-cursor" aria-hidden="true">▍</span>'}`
        : "";
      if (turn.isMaster) {
        const children = (cachedMaster && cachedMaster.children) || turn.childJobs || [];
        if (children.length) {
          const brief = children
            .map((c) => {
              const eid = c.employee_id || c.employeeId || "";
              const nm = stName(eid) || eid;
              const stLabel = c.status === "working" || c.status === "running"
                ? `${Math.floor(c.progress || 40)}%`
                : c.status === "done" || c.status === "merged" || c.status === "ready_to_merge" || c.status === "completed"
                  ? "완료"
                  : c.stuck || c.has_error
                    ? "오류"
                    : "대기";
              return `${nm} ${stLabel}`;
            })
            .join(" · ");
          liveLabel = `진행 중 · ${brief}`;
          liveDetailHtml = `<ul class="st-cb-live-list">${children
            .map((c) => {
              const eid = c.employee_id || c.employeeId || "";
              const nm = stName(eid) || eid;
              const pn = c.project_name || c.projectName || "";
              return `<li><b>${esc(nm)}</b>${pn ? ` <small>(${esc(pn)})</small>` : ""} — ${esc(c.stageLabel || c.status || "작업 중")}</li>`;
            })
            .join("")}</ul>`;
        }
      }
      const progToggleHtml = `
        <div class="st-cb-row is-elvin">
          <div class="st-cb-bubble is-elvin is-working">
            <div class="st-cb-sender">
              ${stFaceAvatar(ST_CHIEF, 24, "st-cb-av")}
              <b>${esc(stName(ST_CHIEF))}</b>
              <span class="st-cb-role">총괄</span>
              <span class="st-cb-long-pill" data-live-long="${esc(effectiveStreamKey)}"${isLongRunning ? "" : " hidden"} title="1시간 넘게 실행 중입니다. > 를 눌러 진행 기록을 보고 이상하면 취소하세요.">1시간 초과${elapsedMins >= 60 ? ` · ${elapsedMins}분째` : ""}</span>
              <span class="st-cb-live-pill">진행 중 ${pct}%</span>
            </div>
            <div class="st-cb-body st-cb-live-stream" data-live-stream="${esc(effectiveStreamKey)}"${liveStreamHtml ? "" : " hidden"}>${liveStreamHtml}</div>
            <details class="st-chat-fold is-live" data-fold-key="${esc(foldKey)}"${isFoldOpen ? " open" : ""}>
              <summary data-live-status="${esc(effectiveStreamKey)}">실시간 진행 보기 · ${esc(liveLabel)}</summary>
              <div class="st-chat-fold-body">
                <div class="st-progress"><i class="st-bar"><u style="width:${pct}%"></u></i><strong>${pct}%</strong></div>
                ${liveDetailHtml}
              </div>
            </details>
            ${
              !turn.demo
                ? `<div class="st-cb-acts"><button type="button" class="btn btn-quiet btn-xs" data-st="cancel-task" data-job="${esc(turn.id)}">작업 취소</button></div>`
                : ""
            }
          </div>
        </div>`;
      return `${userBubbleHtml}${dividerChipHtml}${progToggleHtml}`;
    }

    // 4) 완료 / 확인 대기 / 막힘 — 엘빈의 짧은 한글 대화체 말풍선 (3~5줄) + 상세는 '>' 기본 접힘!
    let summaryHtml = "";
    let detailLabel = "상세 보고서 · 실행 기록 보기";
    let detailBodyHtml = "";
    const actBtns = [];

    let consultRestMd = "";
    let tailCaptureImages = [];
    let isMergeHoldCard = false;
    if (turn.isMaster) {
      const view = cachedMaster;
      const children = (view && Array.isArray(view.children) ? view.children : turn.childJobs || []);
      const okN = Number((view && view.succeeded_count) ?? (turn.masterLive && turn.masterLive.succeededCount) ?? 0);
      const errN = Number((view && view.failed_count) ?? (turn.masterLive && turn.masterLive.failedCount) ?? 0);
      const mergeN = Number((view && view.needs_merge_count) ?? (turn.masterLive && turn.masterLive.needsMergeCount) ?? 0);
      const totN = Number((view && view.total_count) ?? children.length ?? 0);
      let leadLine = "";
      if (errN === 0 && mergeN === 0) {
        leadLine = `팀원 ${totN}명 작업과 합병까지 모두 깔끔하게 끝났어요.`;
      } else if (errN === 0) {
        leadLine = `팀원 ${totN}명 모두 통과했어요! 합병 대기 ${mergeN}건을 바로 반영할 수 있어요.`;
      } else {
        leadLine = `취합 끝났어요. 총 ${totN}건 중 ${okN}건 성공${mergeN ? `(합병 대기 ${mergeN}건)` : ""}, ${errN}건은 확인이 필요해요.`;
      }
      const childBullets = children
        .map((c) => {
          const eid = c.employee_id || c.employeeId || "";
          const nm = stName(eid) || c.employee_name || eid;
          const pn = c.project_name || c.projectName || "";
          const stMeta = view
            ? stMasterStatusMeta(c)
            : c.stuck
              ? { badge: "오류", cls: "stuck" }
              : c.runState === "ready_for_human_merge"
                ? { badge: "합병 대기", cls: "need" }
                : { badge: "완료", cls: "done" };
          const oneLine =
            (c.failure_reason && String(c.failure_reason).split("\n")[0]) ||
            c.title ||
            "";
          return `<li><b>${esc(nm)}${pn ? ` (${esc(pn)})` : ""}</b> <span class="st-cb-mini-badge is-${stMeta.cls}">${esc(stMeta.badge)}</span> ${esc(stCleanSummaryInline(oneLine))}</li>`;
        })
        .join("");
      const masterReportMd = (view && view.report_ko) || turn.consultReport || "";
      const masterImgSources = [masterReportMd];
      if (view && Array.isArray(view.children)) {
        view.children.forEach((c) => {
          if (c && c.consult_report) masterImgSources.push(c.consult_report);
          if (c && c.worker_summary) masterImgSources.push(c.worker_summary);
          if (c && c.failure_reason) masterImgSources.push(c.failure_reason);
        });
      }
      tailCaptureImages = stExtractMarkdownImages(masterImgSources.join("\n"));
      if (masterReportMd && masterReportMd.trim()) {
        const parsedMaster = stParseConsultReportAndChoices(masterReportMd);
        const masterSumHtml = stRenderChatSummaryHtml(parsedMaster.markdown, leadLine);
        summaryHtml = `${masterSumHtml}${childBullets ? `<ul class="st-cb-bullets">${childBullets}</ul>` : ""}`;
      } else {
        summaryHtml = `<p class="st-cb-lead">${esc(leadLine)}</p>${childBullets ? `<ul class="st-cb-bullets">${childBullets}</ul>` : ""}`;
      }
      detailLabel = `상세 보고서 · 직원별 내역 보기 (${totN}건)`;
      detailBodyHtml = view
        ? `<div class="st-master-host" id="stMasterHost-${esc(turn.id)}">${stRenderMasterViewHtml(turn, view)}</div>`
        : `<p class="st-hint">직원별 상세 보고를 불러오는 중입니다...</p>`;

      if (view) {
        const mergeableClean = (view.children || []).filter(
          (c) =>
            c.status === "ready_to_merge" &&
            c.merge_queue_id &&
            !c.weakening_approval_blocked &&
            !ST_MERGE_NO_BULK_KINDS.includes(c.merge_problem_kind || "")
        );
        if (mergeableClean.length >= 1) {
          actBtns.push(
            `<button type="button" class="btn btn-brass btn-xs" data-st="master-bulk-merge" data-master="${esc(turn.id)}">${mergeableClean.length > 1 ? `성공 ${mergeableClean.length}건 합병` : "성공 1건 합병"}</button>`
          );
        }
        if (errN > 0 && Number(view.running_count || 0) === 0) {
          actBtns.push(
            `<button type="button" class="btn btn-quiet btn-xs" data-st="master-retry-all" data-master="${esc(turn.id)}">오류 ${errN}건만 다시 시키기</button>`
          );
        }
      }
    } else if (turn.consultCompleted && !turn.runId) {
      const parsed = stParseConsultReportAndChoices(turn.consultReport || "");
      summaryHtml = stRenderChatSummaryHtml(
        parsed.markdown,
        "보고서 정리를 마쳤어요. 아래 토글을 열면 전체 표와 세부 내용을 보실 수 있어요."
      );
      consultRestMd = stStripLeadingIntroSection(parsed.markdown);
      tailCaptureImages = stExtractMarkdownImages(parsed.markdown);
      detailLabel = "전체 보고서 펼쳐 보기";
      detailBodyHtml = `<div class="st-md">${stMarkdownHtml(consultRestMd || parsed.markdown || "보고 내용이 비어 있습니다.", { withJump: false })}</div>`;
    } else if (stIsRealStuck(turn)) {
      const fd = stExtractFailureDetail(turn, cachedRun, {});
      const holdByMerge = Boolean(turn.merge && turn.merge.status === "needs_ceo");
      const holdByReviewOrGate = Boolean(
        turn.runState === "ready_for_human_merge" &&
          cachedRun &&
          ((cachedRun.independent_review &&
            cachedRun.independent_review.latest &&
            cachedRun.independent_review.latest.status !== "pass") ||
            (cachedRun.check_weakenings &&
              Array.isArray(cachedRun.check_weakenings.findings) &&
              cachedRun.check_weakenings.findings.length > 0))
      );
      isMergeHoldCard = Boolean(!turn.isMaster && (holdByMerge || holdByReviewOrGate));
      if (isMergeHoldCard) {
        summaryHtml = stBuildMergeHoldQuickHtml(turn, cachedRun, fd);
      } else {
        const head = stCleanSummaryInline(fd.headline) || "작업 중 확인이 필요합니다.";
        const sub = fd.workerSummary ? stCleanSummaryInline(fd.workerSummary) : "";
        summaryHtml = `<p class="st-cb-lead is-warn">${esc(head)}</p>${sub && sub !== head ? `<p class="st-cb-sub">${esc(sub)}</p>` : ""}`;
      }
      const runArts = cachedRun && Array.isArray(cachedRun.artifacts) ? cachedRun.artifacts : [];
      const lastRunArt = runArts.length ? runArts[runArts.length - 1] : null;
      const runPayload = lastRunArt ? stParse(lastRunArt.fixture_payload_json) : null;
      const stuckImgSources = [
        cachedRun && cachedRun.worker_summary,
        runPayload && runPayload.summary,
        cachedRun && cachedRun.failure_reason,
        turn.failureReason,
        turn.autoStop && turn.autoStop.reason,
        turn.consultReport,
      ].filter(Boolean);
      if (stuckImgSources.length) {
        tailCaptureImages = stExtractMarkdownImages(stuckImgSources.join("\n"));
      }
      detailLabel = isMergeHoldCard ? "상세 근거 · 바뀐 파일" : "오류 원인 · 실행 로그 · 원탁 기록 보기";
      detailBodyHtml = stBuildSingleTurnFoldHtml(turn, cachedRun, { compactMergeHold: isMergeHoldCard });
    } else {
      const rcpt = cachedRun && cachedRun.receipt ? cachedRun.receipt : null;
      if (rcpt && (rcpt.line1_what || rcpt.line2_verified)) {
        const w1 = String(rcpt.line1_what || "").replace(/^①\s*무엇을 바꿨나:\s*/, "");
        const w2 = String(rcpt.line2_verified || "").replace(/^②\s*어떻게 확인했나:\s*/, "");
        const fileCntMatch = w1.match(/바뀐 파일 (\d+)개/);
        const friendlyLine1 = fileCntMatch
          ? `요청하신 수정 작업을 마쳤어요 (관련 파일 ${fileCntMatch[1]}개 반영).`
          : stCleanSummaryInline(w1);
        const isWaitMerge = turn.runState === "ready_for_human_merge";
        const friendlyLine2 = w2
          ? `${stCleanSummaryInline(w2)}${isWaitMerge ? " · 지금 바로 합병하실 수 있어요." : ""}`
          : (isWaitMerge ? "자동 검증을 마치고 합병 대기 중이에요." : "작업과 확인을 마쳤어요.");
        summaryHtml = `<p class="st-cb-lead">${esc(friendlyLine1)}</p><p class="st-cb-sub">${esc(friendlyLine2)}</p>`;
      } else {
        summaryHtml = `<p class="st-cb-lead">${esc(stLeadText(turn, null))}</p>`;
      }
      const runArts = cachedRun && Array.isArray(cachedRun.artifacts) ? cachedRun.artifacts : [];
      const lastRunArt = runArts.length ? runArts[runArts.length - 1] : null;
      const runPayload = lastRunArt ? stParse(lastRunArt.fixture_payload_json) : null;
      const runImgSources = [
        cachedRun && cachedRun.worker_summary,
        runPayload && runPayload.summary,
        cachedRun && cachedRun.failure_reason,
        turn.consultReport,
      ].filter(Boolean);
      if (runImgSources.length) {
        tailCaptureImages = stExtractMarkdownImages(runImgSources.join("\n"));
      }
      detailLabel = "바뀐 파일 · 검증 · 지휘 기록 보기";
      detailBodyHtml = stBuildSingleTurnFoldHtml(turn, cachedRun);
    }

    // 단일 작업 액션 버튼 (합병 / 지적 수정 / 충돌 해결 / 되돌리기 등)
    if (!turn.isMaster) {
      const singleActs = stAutoActions(turn, cachedRun);
      if (singleActs) actBtns.push(singleActs);
    }
    // 확인 대기 시 마지막 턴에는 확인 완료 버튼 (합병 선택 3버튼이 이미 뜬 보류 카드는 상단 '방 확인 완료'로 충분하므로 중복 생략)
    if (isLatestTurn && !acked && stBucket(turn) === "approval" && !isMergeHoldCard) {
      actBtns.push(
        `<button type="button" class="btn btn-brass btn-xs" data-st="ack" data-job="${esc(turn.id)}">확인 완료</button>`
      );
    }
    // 엘빈이 안티그래비티 전달용 작업 지시서·프롬프트를 작성한 경우 스크롤 없이 바로 복사할 수 있게 버튼 노출
    const handoffSrc = turn.consultReport || (cachedMaster && cachedMaster.report_ko) || "";
    const handoffPrompts = stExtractAntigravityHandoffs(handoffSrc);
    handoffPrompts.forEach((hp) => {
      const copyKey = stRegisterLocalExecCmd(hp.text);
      actBtns.push(
        `<button type="button" class="btn btn-brass btn-xs" data-st="copy-text" data-cmd-key="${esc(copyKey)}" data-toast="${esc(hp.toast)}" title="안티그래비티 채팅창에 바로 붙여넣을 수 있게 지시서 전문을 복사합니다">${esc(hp.label)}</button>`
      );
    });
    // 엘빈이 어사이드·브라우저 화면을 띄워 두었다고 보고한 경우, 지휘소 중앙 무대 어사이드 화면으로 바로 연결
    if (stCanUseEgoLite()) {
      const egoBlob = `${turn.consultReport || ""}\n${summaryHtml || ""}`;
      if (/어사이드|aside|에고라이트|ego-browser|ego\s*lite/i.test(egoBlob)) {
        const egoUrl = stExtractFirstHttpUrl(turn.consultReport || "");
        actBtns.push(
          `<button type="button" class="btn btn-secondary btn-xs" data-st="open-ego-focus" data-url="${esc(egoUrl)}" title="지휘소 중앙 무대에서 서버 PC 어사이드 브라우저를 바로 보고 조작합니다">어사이드 바로 보기</button>`
        );
      }
    }

    // 최신 기획·조사 보고서는 본문(1·2·3번 조사 내용 포함)을 채팅창에 자연스럽게 바로 펼쳐 보여 주고,
    // 이전 턴이나 코드 실행 건은 필요할 때 펼쳐 볼 수 있게 기본 접힘으로 유지한다.
    const isConsultTurn = Boolean(turn.consultCompleted && !turn.runId);
    const hasConsultRest = Boolean(isConsultTurn && consultRestMd);
    const defaultOpenDetail = Boolean(isLatestTurn && hasConsultRest);
    const storedPanel = (st.chatPanelByTurn && st.chatPanelByTurn.get(turn.id)) || "";
    const activePanel =
      storedPanel === "collapsed"
        ? ""
        : storedPanel || (defaultOpenDetail ? "detail" : "");
    const inlineConsultBodyHtml =
      isConsultTurn && hasConsultRest && activePanel === "detail"
        ? `<div class="st-cb-full-flow st-md" id="stChatFoldBody-${esc(turn.id)}">${stRenderPlainChatBodyHtml(consultRestMd)}</div>`
        : "";
    // 종합 보고서·접힌 보고서·도입부/접이식 안에 가려진 캡처 사진은 상세 탭을 열지 않아도 말풍선 끝에 바로 표시한다.
    let visibleTailCaptureImages = tailCaptureImages;
    if (isConsultTurn && inlineConsultBodyHtml && tailCaptureImages.length > 0) {
      const visibleInlineHtml = inlineConsultBodyHtml.replace(
        /<details class="st-tech-drawer">[\s\S]*?<\/details>/g,
        ""
      );
      visibleTailCaptureImages = tailCaptureImages.filter((img) => {
        const safeUrl = esc(img.url);
        return (
          !visibleInlineHtml.includes(`data-att-src="${safeUrl}"`) &&
          !visibleInlineHtml.includes(`src="${safeUrl}"`)
        );
      });
    }
    const tailCapturesHtml = visibleTailCaptureImages.length > 0
      ? stRenderCaptureGalleryHtml(visibleTailCaptureImages, "작업 결과 캡처")
      : "";
    const detailTabLabel = turn.isMaster
      ? `상세 보고서 (${Number((cachedMaster && cachedMaster.total_count) ?? (turn.childJobs && turn.childJobs.length) ?? 0)}건)`
      : isConsultTurn
        ? activePanel === "detail"
          ? "요약만 접기"
          : "전체 보고서"
        : "상세 · 바뀐 파일";
    const showStudyTab = !turn.demo && !turn.pending;
    let studyPanelBodyHtml = "";
    if (showStudyTab && activePanel === "study") {
      const topics = stExtractStudyTopics(turn, cachedRun, cachedMaster);
      const topicBtns = topics
        .map(
          (tp, idx) =>
            `<button type="button" class="st-cb-topic-chip" data-st="study-topic" data-job="${esc(turn.id)}" data-topic="${esc(tp.label)}" data-hint="${esc(tp.hint)}" title="클릭하면 빠른 AI가 30초 만에 설명해 줍니다"><b>${idx + 1}</b><span>${esc(tp.label)}</span>${tp.hint ? `<em>${esc(tp.hint)}</em>` : ""}</button>`
        )
        .join("");
      studyPanelBodyHtml = `
        <div class="st-cb-study-panel">
          <div class="st-cb-study-head">
            <span>이번 작업 공부 포인트 3가지 <small>(클릭 시 고속 답변)</small></span>
            <button type="button" class="st-cb-rederive-link" data-st="study-rederive" data-job="${esc(turn.id)}">역질문 훈련</button>
          </div>
          <div class="st-cb-topic-list">${topicBtns}</div>
        </div>`;
    }

    const showDetailBtn = !isConsultTurn || hasConsultRest;
    const panelTabsHtml = `
      <div class="st-cb-panel-tabs" role="tablist" aria-label="보고서 및 공부 전환">
        ${
          showDetailBtn
            ? `<button type="button" role="tab" class="st-cb-ptab is-detail${activePanel === "detail" ? " is-on" : ""}" data-st="chat-turn-panel" data-job="${esc(turn.id)}" data-panel="detail" data-default-open="${defaultOpenDetail ? "1" : "0"}" aria-selected="${activePanel === "detail"}">${esc(detailTabLabel)} <i>${activePanel === "detail" ? "▴" : "▾"}</i></button>`
            : ""
        }
        ${
          showStudyTab
            ? `<button type="button" role="tab" class="st-cb-ptab is-study${activePanel === "study" ? " is-on" : ""}" data-st="chat-turn-panel" data-job="${esc(turn.id)}" data-panel="study" data-default-open="${defaultOpenDetail ? "1" : "0"}" aria-selected="${activePanel === "study"}">공부 3가지 <i>${activePanel === "study" ? "▴" : "▾"}</i></button>`
            : ""
        }
      </div>
      ${
        activePanel === "detail" && !inlineConsultBodyHtml
          ? `<div class="st-cb-panel-body is-detail" id="stChatFoldBody-${esc(turn.id)}">${detailBodyHtml}</div>`
          : ""
      }
      ${
        activePanel === "study"
          ? `<div class="st-cb-panel-body is-study">${studyPanelBodyHtml}</div>`
          : ""
      }`;

    const senderProj =
      !turn.isMaster && turn.projectName && turn.projectName !== "엘빈 자동 분류"
        ? `총괄 · ${turn.projectName}`
        : "총괄";
    const councilTierChip = (() => {
      if (!turn.councilTier) return "";
      const t = turn.councilTier;
      const cls = t === "tier3_full_council" ? "is-t3" : t === "tier2_advisory" ? "is-t2" : "is-t1";
      const lbl = t === "tier3_full_council" ? "3단계 정식 회의" : t === "tier2_advisory" ? "2단계 경량 자문" : "1단계 직행";
      return `<span class="st-cb-tier ${cls}" title="${esc(turn.councilTierLabel || lbl)}">${esc(lbl)}</span>`;
    })();
    const statusChip = stBucket(turn) === "approval"
      ? `<span class="st-cb-stat is-${stIsRealStuck(turn) ? "stuck" : "need"}">${esc(stStateText(turn))}</span>`
      : acked
        ? `<span class="st-cb-stat is-done">확인 완료</span>`
        : "";

    const actsBarHtml = actBtns.length
      ? `<div class="st-cb-acts${isMergeHoldCard ? " is-merge-top" : ""}">${actBtns.join("")}</div>`
      : "";
    const elvinBubbleHtml = `
      <div class="st-cb-row is-elvin">
        <div class="st-cb-bubble is-elvin">
          <div class="st-cb-sender">
            ${stFaceAvatar(ST_CHIEF, 24, "st-cb-av")}
            <b>${esc(stName(ST_CHIEF))}</b>
            <span class="st-cb-role">${esc(senderProj)}</span>
            ${councilTierChip}
            ${statusChip}
          </div>
          <div class="st-cb-body">${summaryHtml}${inlineConsultBodyHtml}${tailCapturesHtml}</div>
          ${isMergeHoldCard ? `${actsBarHtml}${panelTabsHtml}` : `${panelTabsHtml}${actsBarHtml}`}
          <div id="stStudyDrawer-${esc(turn.id)}" class="st-study-drawer" hidden></div>
        </div>
      </div>`;

    return `${userBubbleHtml}${dividerChipHtml}${elvinBubbleHtml}`;
  }

  function stCompactSentences(text, maxSentences, maxChars) {
    const clean = String(text || "").replace(/\s+/g, " ").trim();
    if (!clean) return "";
    const limS = maxSentences || 2;
    const limC = maxChars || 190;
    const parts = clean.split(/(?<=[.!?。]|다\.|요\.)\s+/).filter(Boolean);
    let out = parts.slice(0, limS).join(" ");
    if (!out) out = clean;
    if (out.length > limC) out = `${out.slice(0, limC - 1).trimEnd()}…`;
    return out;
  }

  function stShortenVerifyCommand(cmd) {
    const raw = String(cmd || "").trim();
    if (!raw) return { label: "검증 명령", raw: "" };
    if (/compile\(open\(/i.test(raw) || /syntax verified/i.test(raw)) {
      return { label: "문법 자동 검사 (Python · JSON · JS)", raw };
    }
    const firstLine = raw.split(/\r?\n/)[0].trim();
    if (raw.length <= 92 && !raw.includes("\n")) {
      return { label: firstLine, raw: "" };
    }
    const short = firstLine.length > 86 ? `${firstLine.slice(0, 85)}…` : `${firstLine} …`;
    return { label: short, raw };
  }

  function stFindingHasRawCode(text) {
    const s = String(text || "");
    if (!s.trim()) return false;
    return (
      /\b[A-Za-z_][A-Za-z0-9_]*\.[A-Za-z_][A-Za-z0-9_]*\s*\(/.test(s) ||
      /\b[a-z]+_[a-z0-9_]+\s*\(/.test(s) ||
      /\b(?:if\s+not\s+|return\s+(?:True|False|None)\b|def\s+[a-z_]|env\[["'])/i.test(s) ||
      /\b[A-Z][A-Z0-9]{1,}_[A-Z0-9_]{2,}\b/.test(s) ||
      /[a-z]+_[a-z0-9_]{3,}/.test(s)
    );
  }

  function stBuildMergeHoldQuickHtml(turn, detail, fd) {
    const m = turn.merge && turn.merge.status === "needs_ceo" ? turn.merge : null;
    const kind = (m && m.kind) || "";
    const cw = (detail && detail.check_weakenings) || {};
    const ir = (detail && detail.independent_review) || {};
    const dg = (detail && detail.diff_guardrails) || {};
    const rev = ir.latest || null;
    const findings = (rev && Array.isArray(rev.findings) && rev.findings) || [];
    const blocking = findings.filter((f) => f && f.severity === "blocking");
    const advisoryCount = findings.length - blocking.length;
    const weak = Array.isArray(cw.findings) ? cw.findings : [];
    const guard = Array.isArray(dg.findings) ? dg.findings : [];
    const showGuard = guard.length > 0;
    const arts = (detail && Array.isArray(detail.artifacts) && detail.artifacts) || [];
    const lastArt = arts.length ? arts[arts.length - 1] : null;
    const payload = lastArt ? stParse(lastArt.fixture_payload_json) : null;
    const files = (payload && Array.isArray(payload.changed_files) && payload.changed_files) || [];
    const rcptLines = (detail && detail.receipt && Array.isArray(detail.receipt.lines) && detail.receipt.lines) || [];
    const zeroTests = rcptLines.some((l) => /실행된\s*(?:자동\s*)?테스트가?\s*0개/.test(String(l || "")));

    const chips = [];
    if (blocking.length) chips.push(`<span class="st-mh-chip is-block">막는 지적 ${blocking.length}건</span>`);
    if (weak.length) chips.push(`<span class="st-mh-chip is-warn">테스트 변경 ${weak.length}곳</span>`);
    if (showGuard) chips.push(`<span class="st-mh-chip is-block">위험 흔적 ${guard.length}곳</span>`);
    if (kind === "conflict") chips.push(`<span class="st-mh-chip is-block">합병 충돌</span>`);
    else if (kind === "stale") chips.push(`<span class="st-mh-chip is-warn">최신 코드 변경됨</span>`);
    if (zeroTests) chips.push(`<span class="st-mh-chip is-warn">자동 테스트 0건</span>`);
    if (files.length) chips.push(`<span class="st-mh-chip">바뀐 파일 ${files.length}개</span>`);

    // 1) 무엇을 바꿨고 왜 막혔는지 — summary_ko 전문을 자르지 않고 그대로 보여 준다.
    const summaryText =
      (rev && rev.status !== "pass" && rev.summary_ko && rev.summary_ko.trim()) ||
      (showGuard && dg.summary_ko && dg.summary_ko.trim()) ||
      ((fd && fd.headline) || "합병 전 대표님 확인이 필요합니다.");
    const ceoRequestText =
      rev && rev.status !== "pass" && rev.ceo_request_ko && rev.ceo_request_ko.trim()
        ? rev.ceo_request_ko.trim()
        : "";
    const weakSummaryText =
      rev && rev.weakening_summary_ko && rev.weakening_summary_ko.trim()
        ? rev.weakening_summary_ko.trim()
        : "";

    // 2) 막는 지적은 '자연어로 쓰인 설명'은 자르지 않고 그대로 보여 주고,
    //    과거 DB에 코드 조각 그대로 저장된 항목은 기계 치환으로 망가뜨리지 않고 접이식 기술 상세로 분리한다.
    const plainIssueItems = [];
    const rawCodeBlocking = [];
    blocking.forEach((f) => {
      const txt = String(f.problem_ko || "").trim();
      if (!txt) return;
      if (stFindingHasRawCode(txt)) {
        rawCodeBlocking.push(f);
      } else {
        plainIssueItems.push(
          `<li class="st-mh-item"><span class="st-mh-tag is-block">꼭 고칠 것</span><span class="st-mh-txt">${esc(txt)}</span></li>`
        );
      }
    });
    weak.forEach((w) => {
      const txt = ST_WEAK_KO[w.kind] || "원래 있던 테스트나 검사가 바뀌었습니다.";
      plainIssueItems.push(
        `<li class="st-mh-item"><span class="st-mh-tag is-warn">테스트 변경</span><span class="st-mh-txt">${esc(txt)}</span></li>`
      );
    });
    if (showGuard) {
      guard.forEach((g) => {
        const txt = g.explanation_ko && !stFindingHasRawCode(g.explanation_ko)
          ? String(g.explanation_ko).trim()
          : (ST_GUARD_KO[g.kind] || "되돌리기 어려운 위험 변경이 감지되었습니다.");
        plainIssueItems.push(
          `<li class="st-mh-item"><span class="st-mh-tag is-block">위험 흔적</span><span class="st-mh-txt">${esc(txt)}</span></li>`
        );
      });
    }

    const rawCodeFoldHtml = rawCodeBlocking.length
      ? `<details class="st-mh-tech-fold">
          <summary>코드 기준 세부 지적 ${rawCodeBlocking.length}건 보기 (개발자 원문)</summary>
          <ul class="st-mh-tech-list">${rawCodeBlocking
            .map((f) => `<li>${esc(f.problem_ko || "")}${f.path ? ` <code class="st-mh-file">${esc(f.path)}</code>` : ""}</li>`)
            .join("")}</ul>
        </details>`
      : "";

    const moreHint = advisoryCount > 0
      ? `<p class="st-mh-more">추가 참고 의견 ${advisoryCount}건과 바뀐 파일·검증 기록은 아래 <b>상세 근거 · 바뀐 파일</b>에서 볼 수 있습니다.</p>`
      : "";

    const noteInputs = [];
    const waitingMerge = turn.runState === "ready_for_human_merge" || Boolean(m);
    if (cw.approval_blocked && !cw.acknowledgement && waitingMerge) {
      const saved = (st.ackNotes && st.ackNotes[turn.id]) || "";
      noteInputs.push(`<div class="st-mh-note"><label for="stAckNote">그대로 합병할 때만 입력 · 테스트 변경 괜찮은 이유</label><input type="text" id="stAckNote" data-job="${esc(turn.id)}" value="${esc(saved)}" placeholder="예: 새 스펙에 맞춘 정상 테스트 갱신입니다."></div>`);
    }
    if (!detail && turn.runId) {
      return `<div class="st-mh-quick"><p class="st-mh-lead">${esc(summaryText)}</p><p class="st-mh-more">검수 세부 내역을 불러오는 중입니다…</p></div>`;
    }
    return `<div class="st-mh-quick">
      ${chips.length ? `<div class="st-mh-chips">${chips.join("")}</div>` : ""}
      <div class="st-mh-brief">
        <div class="st-mh-kicker">무엇을 고쳤고 왜 막혔나</div>
        <p class="st-mh-lead">${esc(summaryText)}</p>
      </div>
      ${
        ceoRequestText && ceoRequestText !== summaryText
          ? `<div class="st-mh-ask"><div class="st-mh-kicker">대표님 판단 포인트</div><p>${esc(ceoRequestText)}</p></div>`
          : ""
      }
      ${
        weakSummaryText
          ? `<div class="st-mh-ask is-warn"><div class="st-mh-kicker">기존 테스트가 바뀐 이유</div><p>${esc(weakSummaryText)}</p></div>`
          : ""
      }
      ${plainIssueItems.length ? `<ul class="st-mh-list">${plainIssueItems.join("")}</ul>` : ""}
      ${rawCodeFoldHtml}
      ${moreHint}
      ${noteInputs.join("")}
    </div>`;
  }

  function stBuildSingleTurnFoldHtml(turn, detail, opts) {
    if (!detail) {
      return `<p class="st-hint">세부 실행 기록을 불러오는 중입니다...</p>`;
    }
    const compactMergeHold = Boolean(opts && opts.compactMergeHold);
    const parts = [];
    if (detail.receipt && !compactMergeHold) {
      parts.push(stReceiptHtml(detail));
    }
    const gate = stGateHtml(turn, detail, { omitNoteInputs: compactMergeHold });
    if (gate) parts.push(gate);
    const arts = Array.isArray(detail.artifacts) ? detail.artifacts : [];
    const lastArt = arts.length ? arts[arts.length - 1] : null;
    const payload = lastArt ? stParse(lastArt.fixture_payload_json) : null;
    const files = (payload && Array.isArray(payload.changed_files) && payload.changed_files) || [];
    if (files.length) {
      const filePills = `<p class="st-file-list">${files.map((f) => `<code>${esc(f)}</code>`).join(" ")}</p>`;
      if (files.length > 6) {
        parts.push(stFold(`바뀐 파일 (${files.length}개)`, filePills));
      } else {
        parts.push(`<div class="st-fold-block"><h4>바뀐 파일 (${files.length}개)</h4>${filePills}</div>`);
      }
    }
    const checks = (payload && Array.isArray(payload.verification_checks) && payload.verification_checks) || [];
    if (checks.length) {
      const checkRows = checks.map((ck) => {
        const shortCmd = stShortenVerifyCommand(ck.command || "");
        const statusTxt = ck.passed ? "통과" : `실패 (${esc(ck.exit_code)})`;
        const rawFold = shortCmd.raw
          ? `<details class="st-verify-fold"><summary>명령 원문 보기</summary><pre class="st-verify-raw">${esc(shortCmd.raw)}</pre></details>`
          : "";
        return `<li><b>${statusTxt}</b> — <code>${esc(shortCmd.label)}</code>${rawFold}</li>`;
      });
      parts.push(`<div class="st-fold-block"><h4>검증 결과</h4><ul class="st-list">${checkRows.join("")}</ul></div>`);
    }
    if (detail.failure_reason) {
      parts.push(`<div class="st-err-box"><div class="st-err-box-head">오류 원문</div><pre class="st-err-log">${esc(String(detail.failure_reason).slice(0, 1200))}</pre></div>`);
    }
    if (payload && payload.summary) {
      parts.push(stFold("작업자 메모", `<div class="st-md">${stMarkdownHtml(payload.summary, { withJump: false })}</div>`));
    }
    return parts.join("") || `<p class="st-hint">추가 세부 기록이 없습니다.</p>`;
  }

  function stRenderChatDock(force) {
    const dock = st.dom && st.dom.chatDock;
    if (!dock) return;
    const rooms = st.threadRooms || stBuildThreads();
    const room = !st.chatNewMode && st.activeThreadId
      ? rooms.find((r) => r.id === st.activeThreadId) || null
      : null;
    const latest = room ? room.latest : null;
    const chiefEmp = stEmp(ST_CHIEF);

    if (st.root) {
      st.root.classList.toggle("is-chat-expanded", Boolean(st.chatExpanded));
      st.root.classList.toggle("is-chat-hidden", Boolean(st.chatHidden));
      st.root.dataset.mobilePane = st.mobilePane || "chat";
    }
    if (st.dom.chatReopenBtn) {
      st.dom.chatReopenBtn.hidden = !st.chatHidden;
    }

    const headStatus = !room
      ? { cls: "is-idle", label: "대기 중" }
      : room.bucket === "working" || room.bucket === "given"
        ? { cls: "is-work", label: "작업 진행 중" }
        : room.bucket === "approval"
          ? { cls: "is-need", label: "확인 대기" }
          : { cls: "is-done", label: "완료" };

    // 채팅창 뼈대가 아직 없거나(최초 마운트) force일 때 기본 구조 생성 — 입력창 포커스/타이핑 중엔 절대 덮어쓰지 않음!
    const existingInput = dock.querySelector("#stReorderText");
    const existingForm = dock.querySelector("#stReorderForm");
    const isInputFocused = Boolean(existingInput && document.activeElement === existingInput);
    const isToolsOpen = Boolean(existingForm && existingForm.classList.contains("is-tools-open"));
    const sameRoomAndMode = Boolean(
      existingForm &&
        (existingForm.dataset.thread || "") === (room ? room.id : "") &&
        (dock.dataset.composerMode || "") === String(st.chatMode || "exec")
    );
    const isTyping = Boolean(
      existingInput && (existingInput.value.trim() || ((isInputFocused || isToolsOpen) && sameRoomAndMode))
    );
    const composerKey = `${room ? room.id : "__new__"}|${latest ? `${latest.id}:${latest.status}:${latest.stuck}:${latest.isMaster ? (latest.masterLive && latest.masterLive.failedCount) || 0 : 0}` : ""}|${st.chatMode}`;
    const msgSig = JSON.stringify([
      room ? room.id : "__new__",
      st.chatExpanded,
      st.chatHidden,
      room ? room.turns.map((t) => {
        const mv = t.isMaster && st.masterViewCache ? st.masterViewCache.get(t.id) : null;
        const rv = t.runId && st.threadRunCache ? st.threadRunCache.get(t.runId) : null;
        return [
          t.id,
          t.status,
          t.stuck,
          st.acked.has(t.id),
          Math.floor(t.progress || 0),
          t.stageLabel,
          t.consultCompleted,
          mv ? `${mv.succeeded_count}:${mv.failed_count}:${mv.needs_merge_count}:${mv.done_count}:${(mv.report_ko || "").length}` : "",
          rv
            ? `${rv.run ? rv.run.state : ""}:${rv.merge_queue_item ? rv.merge_queue_item.status : ""}:${rv.receipt ? rv.receipt.line1_what : ""}:${(rv.worker_summary || "").length}:${Array.isArray(rv.artifacts) ? rv.artifacts.length : 0}:${(rv.failure_reason || "").length}`
            : "",
        ];
      }) : [],
      st.chatExpandedFolds ? Array.from(st.chatExpandedFolds) : [],
      st.chatPanelByTurn ? Array.from(st.chatPanelByTurn.entries()) : [],
    ]);

    const needScaffold = !dock.querySelector("#stChatMessages");
    if (!force && !needScaffold && msgSig === st.chatSig && dock.dataset.composerKey === composerKey) {
      return;
    }
    st.chatSig = msgSig;

    // 1) 뼈대 생성 (최초 1회)
    if (needScaffold) {
      dock.innerHTML = `
        <header class="st-cd-head" id="stChatHead"></header>
        <div class="st-cd-subbar" id="stChatSubbar" hidden></div>
        <div class="st-cd-msg-wrap">
          <div class="st-cd-messages" id="stChatMessages" aria-live="polite"></div>
          <div class="st-cd-scroll-jumps" id="stChatScrollJumps" aria-label="대화 스크롤 빠른 이동">
            <button type="button" class="st-cd-jump-btn" data-st="chat-scroll-top" title="대화 맨 위로" aria-label="대화 맨 위로" hidden><svg viewBox="0 0 20 20" aria-hidden="true"><path d="M5.2 4.8h9.6" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"/><path d="M5.2 13 10 8.2l4.8 4.8" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"/></svg></button>
            <button type="button" class="st-cd-jump-btn" data-st="chat-scroll-bottom" title="대화 맨 아래로" aria-label="대화 맨 아래로" hidden><svg viewBox="0 0 20 20" aria-hidden="true"><path d="M5.2 7 10 11.8l4.8-4.8" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"/><path d="M5.2 15.2h9.6" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"/></svg></button>
          </div>
        </div>
        <div class="st-cd-composer" id="stChatComposer"></div>`;
      stBindChatScrollJumps(dock);
    }

    // 2) 헤더 업데이트
    const headEl = dock.querySelector("#stChatHead");
    if (headEl) {
      headEl.innerHTML = `
        <div class="st-cd-who">
          ${stFaceAvatar(ST_CHIEF, 34, "st-cd-av")}
          <div class="st-cd-who-txt">
            <strong>${esc(stName(ST_CHIEF))} <small>총괄 · 업무 분배</small></strong>
            <span class="st-cd-status ${headStatus.cls}"><i></i>${esc(headStatus.label)}</span>
          </div>
        </div>
        <div class="st-cd-controls">
          ${chiefEmp ? stAiForm(chiefEmp) : ""}
          <button type="button" class="st-cd-icon-btn" data-st="chat-expand" title="${st.chatExpanded ? "원래 크기로" : "채팅창 크게 보기"}" aria-label="채팅창 크기 전환">${st.chatExpanded ? "❐" : "□"}</button>
          <button type="button" class="st-cd-icon-btn" data-st="chat-hide" title="채팅창 접기" aria-label="채팅창 접기">×</button>
        </div>`;
    }

    // 3) 방 서브 헤더 (현재 열린 방 제목 + 빠른 확인/취소)
    const subEl = dock.querySelector("#stChatSubbar");
    if (subEl) {
      if (room) {
        const projBadges = room.projectNames.slice(0, 3).map((p) => `<span class="st-cd-proj">${esc(p)}</span>`).join("");
        const subAct =
          room.bucket === "approval" && latest
            ? `<button type="button" class="btn btn-brass btn-xs" data-st="ack-thread" data-thread="${esc(room.id)}">방 확인 완료</button>`
            : "";
        subEl.hidden = false;
        subEl.innerHTML = `
          <div class="st-cd-room-meta">
            <b class="st-cd-room-title" title="${esc(room.title)}">${esc(room.title)}</b>
            ${projBadges}
          </div>
          <div class="st-cd-room-acts">${subAct}</div>`;
      } else {
        subEl.hidden = true;
        subEl.innerHTML = "";
      }
    }

    // 4) 메시지 타임라인 업데이트
    const msgEl = dock.querySelector("#stChatMessages");
    if (msgEl) {
      const prevRoomId = msgEl.dataset.roomId || "";
      const wasNearBottom = msgEl.scrollHeight - msgEl.scrollTop - msgEl.clientHeight < 90;
      const prevScrollTop = msgEl.scrollTop;
      if (!room) {
        msgEl.innerHTML = `
          <div class="st-cb-row is-elvin">
            <div class="st-cb-bubble is-elvin">
              <div class="st-cb-sender">
                ${stFaceAvatar(ST_CHIEF, 24, "st-cb-av")}
                <b>${esc(stName(ST_CHIEF))}</b>
                <span class="st-cb-role">총괄</span>
              </div>
              <div class="st-cb-body">
                <p class="st-cb-lead">대표님, 어떤 일을 맡기실까요?</p>
                <p class="st-cb-sub">기획·점검부터 여러 프로젝트 동시 작업까지 여기서 편하게 말씀해 주세요. 제가 팀원에게 나눠 맡기고 끝나면 취합해서 바로 보고드릴게요.</p>
              </div>
            </div>
          </div>`;
      } else {
        msgEl.innerHTML = room.turns
          .map((t, idx) => stRenderChatTurnHtml(t, idx === room.turns.length - 1))
          .join("");
        // 열려 있던 인라인 공부방 복원
        room.turns.forEach((t) => {
          if (st.studyOpen && st.studyOpen.has(t.id)) {
            stRenderStudyDrawer(t.id);
          }
        });
        stHydrateAtts(msgEl);
      }
      msgEl.dataset.roomId = room ? room.id : "__new__";
      if (prevRoomId !== msgEl.dataset.roomId) {
        const latestElvinRows = msgEl.querySelectorAll(".st-cb-row.is-elvin");
        const lastElvinRow = latestElvinRows.length ? latestElvinRows[latestElvinRows.length - 1] : null;
        if (lastElvinRow && lastElvinRow.querySelector(".st-cb-full-flow")) {
          msgEl.scrollTop = Math.max(0, lastElvinRow.offsetTop - 10);
        } else {
          msgEl.scrollTop = msgEl.scrollHeight;
        }
      } else if (wasNearBottom) {
        msgEl.scrollTop = msgEl.scrollHeight;
      } else {
        msgEl.scrollTop = prevScrollTop;
      }
      stSyncChatScrollJumps(dock, prevRoomId !== msgEl.dataset.roomId);
    }

    // 5) 하단 입력창 업데이트 (타이핑·포커스 중이면 DOM 유지!)
    const compEl = dock.querySelector("#stChatComposer");
    if (compEl && (!isTyping || needScaffold) && (needScaffold || dock.dataset.composerKey !== composerKey || force)) {
      const draftVal = existingInput ? existingInput.value : "";
      const prevSelStart = isInputFocused && existingInput ? existingInput.selectionStart : null;
      const prevSelEnd = isInputFocused && existingInput ? existingInput.selectionEnd : null;
      dock.dataset.composerKey = composerKey;
      dock.dataset.composerMode = String(st.chatMode || "exec");
      let chipsHtml = "";
      let masterRetryBar = "";
      if (latest && !latest.pending) {
        if (latest.isMaster) {
          const mv = st.masterViewCache && st.masterViewCache.get(latest.id);
          const parsedM = stParseConsultReportAndChoices((mv && mv.report_ko) || latest.consultReport || "");
          if (parsedM.choices.length) chipsHtml = stRenderConsultChipsHtml(parsedM.choices, latest.id);
          const errN = Number((mv && mv.failed_count) ?? (latest.masterLive && latest.masterLive.failedCount) ?? 0);
          const okN = Number((mv && mv.succeeded_count) ?? (latest.masterLive && latest.masterLive.succeededCount) ?? 0);
          void errN;
          void okN;
        } else if (latest.consultCompleted && !latest.runId) {
          const parsedC = stParseConsultReportAndChoices(latest.consultReport || "");
          if (parsedC.choices.length) chipsHtml = stRenderConsultChipsHtml(parsedC.choices, latest.id);
        } else {
          const wb = stComputeElvinBrief(latest, null, {});
          if (wb && wb.chips && wb.chips.length) chipsHtml = stRenderConsultChipsHtml(wb.chips, latest.id);
        }
      }
      const modeIsPlan = st.chatMode === "plan";
      const isCompactMobile = Boolean(window.matchMedia && window.matchMedia("(max-width: 920px)").matches);
      const ph = isCompactMobile
        ? (modeIsPlan ? "기획·점검만 물어보기..." : "엘빈에게 말하기...")
        : room
          ? (modeIsPlan ? "엘빈에게 점검·기획만 물어보기 (파일 수정 없음) · Enter 전송" : "엘빈에게 이어서 말하기 (Enter 전송, Shift+Enter 줄바꿈)")
          : (modeIsPlan ? "기획·점검·질문 내용을 적어 주세요 (파일 수정 없음) · Enter 전송" : "엘빈에게 일 시키기... (Enter 전송, Shift+Enter 줄바꿈)");
      compEl.innerHTML = `
        ${chipsHtml ? `<div id="stModalConsultChips" class="st-quick-chips st-cd-chips">${chipsHtml}</div>` : ""}
        ${masterRetryBar}
        <form class="st-cd-form${isToolsOpen && sameRoomAndMode ? " is-tools-open" : ""}" id="stReorderForm" data-chat-dock="1" data-thread="${esc(room ? room.id : "")}" data-from-job="${esc(latest ? latest.id : "")}" data-project="${esc(latest && latest.projectId ? latest.projectId : "__auto__")}">
          <input type="file" id="stAttachInput" multiple accept="image/*,.pdf,.txt,.md,.json,.csv,.log,.html,.css,.js,.ts,.py,.rs" hidden>
          <div class="st-attach-list" id="stAttachList"></div>
          <div class="st-cd-input-row">
            <button type="button" class="st-cd-plus-btn" data-st="toggle-chat-tools" aria-expanded="${isToolsOpen && sameRoomAndMode ? "true" : "false"}" aria-label="첨부·어사이드·모드 열기" title="첨부·어사이드·실행모드·새 대화">${isToolsOpen && sameRoomAndMode ? "×" : "+"}</button>
            <textarea id="stReorderText" name="text" class="st-dock-input st-cd-input" rows="2" enterkeyhint="enter" placeholder="${esc(ph)}">${esc(draftVal)}</textarea>
            <button type="submit" class="btn btn-brass btn-sm st-cd-send-inline">보내기</button>
          </div>
          <div class="st-cd-footbar">
            <button type="button" class="st-cd-tool-btn" data-st="attach-pick" title="스크린샷·파일 첨부">📎 첨부</button>
            ${stCanUseEgoLite() ? `<button type="button" class="st-cd-tool-btn" data-st="open-ego" title="서버 PC 어사이드 브라우저 실시간 열기 (저장된 로그인·비밀번호 유지 · 입력창에 주소가 있으면 그 주소로 이동)">어사이드</button>` : ""}
            <div class="st-cd-mode-seg" role="group" aria-label="실행 방식 선택">
              <button type="button" class="st-cd-mode-btn${!modeIsPlan ? " is-on" : ""}" data-st="chat-mode" data-mode="exec" title="엘빈이 분류해 실제 작업까지 진행합니다">바로 실행</button>
              <button type="button" class="st-cd-mode-btn${modeIsPlan ? " is-on" : ""}" data-st="chat-mode" data-mode="plan" title="파일 수정 없이 점검·기획·보고만 받습니다">기획 먼저</button>
            </div>
            <div class="st-cd-foot-right">
              <button type="button" class="st-cd-tool-btn" data-st="new-thread" title="현재 대화를 비우고 새 대화 시작">새 대화</button>
              <button type="submit" class="btn btn-brass btn-sm st-cd-send">보내기</button>
            </div>
          </div>
        </form>`;
      const renderedBox = compEl.querySelector("#stReorderText");
      if (renderedBox && window.matchMedia && window.matchMedia("(max-width: 920px)").matches) {
        renderedBox.setAttribute("rows", "1");
        stAutoSizeDockInput(renderedBox);
      }
      if (renderedBox && isInputFocused) {
        renderedBox.focus({ preventScroll: true });
        if (typeof prevSelStart === "number" && typeof prevSelEnd === "number") {
          try {
            renderedBox.setSelectionRange(prevSelStart, prevSelEnd);
          } catch (_) {}
        }
      }
      stRenderAttach();
    }

    if (room) {
      void stHydrateChatThread(room);
      if (latest && stCanAutoSuggestElvin(latest)) {
        void stEnsureElvinSuggestions(latest, null, {}, false);
      }
    }
  }

  function stSyncChatScrollJumps(dock, resetDir) {
    if (!dock) return;
    const msgEl = dock.querySelector("#stChatMessages");
    const topBtn = dock.querySelector('[data-st="chat-scroll-top"]');
    const botBtn = dock.querySelector('[data-st="chat-scroll-bottom"]');
    if (!msgEl || !topBtn || !botBtn) return;
    if (resetDir) {
      msgEl.dataset.scrollDir = "";
      msgEl.dataset.lastScrollTop = String(msgEl.scrollTop);
    }
    const maxScroll = msgEl.scrollHeight - msgEl.clientHeight;
    if (maxScroll < 80) {
      topBtn.hidden = true;
      botBtn.hidden = true;
      return;
    }
    const curTop = msgEl.scrollTop;
    const distBottom = maxScroll - curTop;
    const dir = msgEl.dataset.scrollDir || "";
    const showTop = dir === "up" && curTop > 80;
    const showBottom = (dir === "down" && distBottom > 80) || (curTop <= 40 && distBottom > 120);
    topBtn.hidden = !showTop;
    botBtn.hidden = !showBottom;
  }

  function stBindChatScrollJumps(dock) {
    if (!dock) return;
    const msgEl = dock.querySelector("#stChatMessages");
    if (!msgEl || msgEl.dataset.scrollJumpBound === "1") return;
    msgEl.dataset.scrollJumpBound = "1";
    msgEl.dataset.lastScrollTop = String(msgEl.scrollTop);
    msgEl.addEventListener(
      "wheel",
      (ev) => {
        if (ev.deltaY < -2) msgEl.dataset.scrollDir = "up";
        else if (ev.deltaY > 2) msgEl.dataset.scrollDir = "down";
        stSyncChatScrollJumps(dock, false);
      },
      { passive: true }
    );
    msgEl.addEventListener(
      "scroll",
      () => {
        const curTop = msgEl.scrollTop;
        const prevTop = Number(msgEl.dataset.lastScrollTop || 0);
        const delta = curTop - prevTop;
        if (delta < -3) msgEl.dataset.scrollDir = "up";
        else if (delta > 3) msgEl.dataset.scrollDir = "down";
        msgEl.dataset.lastScrollTop = String(curTop);
        stSyncChatScrollJumps(dock, false);
      },
      { passive: true }
    );
  }

  function stOpenThread(threadId) {
    st.chatNewMode = false;
    st.activeThreadId = threadId;
    st.chatHidden = false;
    st.mobilePane = "chat";
    try {
      localStorage.setItem("v2_chat_hidden", "0");
    } catch (_) {}
    stRenderPanel(true);
    stRenderChatDock(true);
  }

  function stStartNewThread(focusInput = true) {
    st.chatNewMode = true;
    st.activeThreadId = "";
    st.chatHidden = false;
    st.mobilePane = "chat";
    try {
      localStorage.setItem("v2_chat_hidden", "0");
    } catch (_) {}
    stRenderPanel(true);
    stRenderChatDock(true);
    if (focusInput) {
      const box = st.dom.chatDock && st.dom.chatDock.querySelector("#stReorderText");
      if (box) box.focus();
    }
  }

  function stPatchProgress() {
    const nowMs = Date.now();
    st.jobs.forEach((j) => {
      if (j.status !== "working" && !stIsPreDeploy(j)) return;
      const pct = Math.floor(j.progress);
      const row = st.dom.panel.querySelector(`.st-row[data-job="${CSS.escape(j.id)}"]`);
      if (row) {
        const bar = row.querySelector(".st-bar u");
        const txt = row.querySelector(".st-pct");
        const metaEl = row.querySelector(".st-row-meta");
        if (bar) bar.style.width = `${pct}%`;
        if (txt) txt.textContent = `${pct}%`;
        if (metaEl) metaEl.textContent = stRowMetaText(j, nowMs);
      }
      if (st.openJobId === j.id && st.dom.modal && st.dom.modal.open) {
        const bar = st.dom.modal.querySelector(".st-progress u");
        const txt = st.dom.modal.querySelector(".st-progress strong");
        if (bar) bar.style.width = `${pct}%`;
        if (txt) txt.textContent = `${pct}%`;
      }
    });
  }

  // ---------- 풀어 쓴 말 (기록의 기호·코드를 사람이 읽는 문장으로) ----------
  const ST_PROVIDER_KO = { "gemini-cli": "Gemini", "claude-cli": "Claude", "openai-codex": "Codex(GPT)", "omp-cli": "OMP", inferhub: "DeepSeek 계열", fixture: "시험용 모형" };
  const ST_ERROR_KO = {
    timeout: "정해진 시간 안에 답하지 못했습니다",
    missing_configuration: "연결 설정이 빠져 있어 시작하지 못했습니다",
    unconfirmed_model_id: "모델 이름이 확인되지 않아 시작하지 못했습니다",
    authentication_failed: "로그인(인증)에 실패했습니다",
    permission_denied: "권한이 없어 거절당했습니다",
    endpoint_error: "AI 서버에서 오류를 돌려받았습니다",
    model_not_found: "지정한 모델을 찾지 못했습니다",
    network_failed: "네트워크 연결에 실패했습니다",
    provider_error: "AI 서비스 쪽 오류로 답을 받지 못했습니다",
    invalid_response: "형식에 맞지 않는 답을 내놓았습니다",
    tool_unavailable: "필요한 도구를 쓸 수 없었습니다",
  };
  const ST_RUN_STATE_KO = {
    failed: "작업이 실패로 끝났습니다.",
    blocked: "규칙에 걸려 작업이 멈췄습니다.",
    cancelled: "작업이 취소됐습니다.",
    rejected: "검수에서 반려됐습니다.",
    stale: "오래 응답이 없어 멈춘 것으로 처리됐습니다.",
  };
  const ST_DECISION_SAY = { proceed: "그대로 진행", revise: "고쳐서 진행", ask_user: "대표님 확인 필요", reject: "반려", block: "중단", stop: "중단", hold: "보류" };
  const ST_VERDICT_SAY = { pass: "통과시켰습니다", fail: "불합격으로 처리했습니다", reject: "반려했습니다", rejected: "반려했습니다" };
  const ST_MERGE_SAY = {
    queued: "병합 대기열에 올라 있습니다. 대표님이 승인하면 실제로 반영됩니다.",
    approved: "대표님이 승인했습니다. 실제 반영(병합 기록)만 남았습니다.",
    approved_for_human_merge: "대표님이 승인했습니다. 실제 반영(병합 기록)만 남았습니다.",
    merged: "실제 반영(병합)까지 끝났습니다.",
    reverted: "되돌리기(git revert)로 새 되돌림 커밋을 만들어 취소됐습니다.",
    rejected: "병합이 반려됐습니다.",
  };
  const ST_LEVEL_KO = { critical: "매우 높음", high: "높음", medium: "보통", low: "낮음" };
  const ST_KEY_KO = {
    summary: "요약",
    changed_files: "바뀐 파일",
    verification_checks: "확인 테스트",
    command: "실행한 명령",
    exit_code: "종료 코드",
    passed: "통과했는지",
    base_commit: "기준 커밋",
    preserved_commit: "보존된 커밋",
    patch_hash: "변경 내용 지문",
    output_hash: "출력 지문",
    worktree_path: "작업 폴더",
    worktree_id: "작업 폴더 번호",
    execution_mode: "실행 방식",
    intended_branch: "작업 브랜치",
    base_branch: "기준 브랜치",
    actual_worktree_created: "별도 작업 폴더를 만들었는지",
    test_command: "테스트 명령",
    test_exit_code: "테스트 종료 코드",
  };
  const ST_IMG_RE = /\.(png|jpe?g|gif|webp|bmp|avif)([?#][^\s]*)?$/i;

  // 받침에 따라 조사를 고른다: stJosa("엘빈", "이", "가") → "엘빈이", stJosa("리바이", "이", "가") → "리바이가"
  function stJosa(word, withFinal, withoutFinal) {
    const s = String(word || "");
    const code = s.charCodeAt(s.length - 1);
    if (!(code >= 0xac00 && code <= 0xd7a3)) return s + withoutFinal;
    return s + ((code - 0xac00) % 28 ? withFinal : withoutFinal);
  }
  const ST_DISPLAY_NAMES = {
    elvin: "엘빈",
    levi: "리바이",
    hange: "한지",
    pieck: "피크",
    onyankopon: "오냥코폰",
    zeke: "지크",
    pixis: "픽시스",
    hitch: "히치",
    marlo: "마를로",
    falco: "팔코",
    kenny: "케니",
    porco: "포르코",
    yelena: "옐레나",
    floch: "플록",
    nile: "나일",
  };
  function stName(empId) {
    const emp = stEmp(empId);
    return emp ? stShortName(emp) : ST_DISPLAY_NAMES[empId] || String(empId || "담당자");
  }
  function stReviewer(id) {
    return stEmp(id) ? stShortName(stEmp(id)) : `자동 검수(${id})`;
  }
  function stAiName(provider, model) {
    if (!provider && !model) return "";
    return [ST_PROVIDER_KO[provider] || provider, model].filter(Boolean).join(" · ");
  }
  function stParse(text) {
    try {
      return JSON.parse(text || "{}") || {};
    } catch (_) {
      return {};
    }
  }

  // 글 속의 주소는 누를 수 있게, 그림 주소·마크다운 이미지는 그림으로 바로 보여 준다.
  function stRich(text) {
    const tokens = [];
    const stash = (html) => {
      const id = `\u0000RICHTOK${tokens.length}\u0000`;
      tokens.push(html);
      return id;
    };
    let s = String(text ?? "");
    s = stReplaceMdLinksOrImages(s, (full, isImg, label, target) => {
      if (isImg) {
        const imgUrl = stIsRenderableImageUrl(target, true);
        if (imgUrl) return stash(stRenderImageFigureHtml(label, imgUrl, "is-inline"));
        return full;
      }
      const imgUrl = stIsRenderableImageUrl(target, false);
      if (imgUrl) return stash(stRenderImageFigureHtml(label, imgUrl, "is-inline"));
      const attPath = stNormalizeAttachmentUrl(target);
      if (attPath && ST_ATT_PATH_RE.test(attPath) && !attPath.includes("..")) {
        return stash(`<a href="${esc(attPath)}" target="_blank" rel="noopener" data-att="1">${esc(label)}</a>`);
      }
      if (/^https?:\/\/[^/\s]+/i.test(target.trim())) {
        return stash(`<a href="${esc(target.trim())}" target="_blank" rel="noopener noreferrer">${esc(label)}</a>`);
      }
      return full;
    });
    const re = /(data:image\/[a-z0-9.+-]+;base64,[A-Za-z0-9+/=]+|\/api\/v1\/attachments\/[0-9a-f]{32}\/[^\s<>"'`\]\u0000]+|https?:\/\/[^\s<>"'`\]\u0000]+)/gi;
    let out = "";
    let last = 0;
    let m;
    while ((m = re.exec(s))) {
      out += esc(s.slice(last, m.index));
      let full = m[0];
      let trail = "";
      if (!full.startsWith("data:image/")) {
        while (/[.,);:\]!?'"”’]$/.test(full)) {
          const ch = full.slice(-1);
          if (ch === ")" && (full.match(/\(/g) || []).length >= (full.match(/\)/g) || []).length) break;
          trail = ch + trail;
          full = full.slice(0, -1);
        }
      }
      const imgUrl = stIsRenderableImageUrl(full, false);
      if (imgUrl) {
        out += stRenderImageFigureHtml("", imgUrl, "is-inline") + esc(trail);
      } else {
        const attPath = stNormalizeAttachmentUrl(full);
        if (attPath && ST_ATT_PATH_RE.test(attPath) && !attPath.includes("..")) {
          out += `<a href="${esc(attPath)}" target="_blank" rel="noopener" data-att="1">${esc(attPath.split("/").pop() || attPath)}</a>${esc(trail)}`;
        } else if (/^https?:\/\/[^/\s]+/i.test(full)) {
          out += `<a href="${esc(full)}" target="_blank" rel="noopener noreferrer">${esc(full)}</a>${esc(trail)}`;
        } else {
          out += esc(m[0]);
        }
      }
      last = m.index + m[0].length;
    }
    const merged = out + esc(s.slice(last));
    return merged.replace(/\u0000RICHTOK(\d+)\u0000/g, (_, idx) => tokens[Number(idx)] || "");
  }

  // 어떤 모양의 자료든 읽을 수 있게 풀어서 보여 준다 (글·목록·표·그림).
  function stDataHtml(v) {
    if (v === null || v === undefined || v === "") return `<span class="st-muted">없음</span>`;
    if (typeof v === "boolean") return v ? "예" : "아니오";
    if (typeof v === "number") return esc(v);
    if (typeof v === "string") return `<span class="st-pre">${stRich(v)}</span>`;
    if (Array.isArray(v)) {
      if (!v.length) return `<span class="st-muted">없음</span>`;
      return `<ul class="st-list">${v.map((x) => `<li>${stDataHtml(x)}</li>`).join("")}</ul>`;
    }
    return `<dl class="st-kv">${Object.keys(v).map((k) => `<dt>${esc(ST_KEY_KO[k] || k)}</dt><dd>${stDataHtml(v[k])}</dd>`).join("")}</dl>`;
  }

  function stFold(title, body, open) {
    return `<details class="st-fold"${open ? " open" : ""}><summary>${title}</summary><div class="st-fold-body">${body}</div></details>`;
  }
  function stListSec(title, items, map) {
    const list = (items || []).filter((x) => x !== null && x !== undefined && x !== "");
    if (!list.length) return "";
    return `<h4>${esc(title)} <i>${list.length}</i></h4><ul class="st-list">${list.map((x) => `<li>${map ? map(x) : stRich(typeof x === "string" ? x : JSON.stringify(x))}</li>`).join("")}</ul>`;
  }

  // 회의 의견·최종 계획 한 건을 풀어 쓴다. (옛 형식 verdict/plan_steps 와 새 형식 decision/scope.include 둘 다 받는다)
  function stPlanHtml(o) {
    const scope = o.scope || {};
    const include = Array.isArray(scope) ? scope : scope.include;
    const exclude = Array.isArray(scope) ? [] : scope.exclude;
    const risk = (r) => {
      if (typeof r === "string") return stRich(r);
      const level = ST_LEVEL_KO[r.severity];
      return `${level ? `<i class="st-sev st-sev-${esc(r.severity)}">위험도 ${level}</i> ` : ""}${stRich(r.statement || r.code || r.id || JSON.stringify(r))}`;
    };
    const accept = (a) => (typeof a === "string" ? stRich(a) : stRich(a.condition || JSON.stringify(a)));
    const conflict = (c) => (typeof c === "string" ? stRich(c) : `${c.field ? `<b>${esc(c.field)}</b> — ` : ""}${stRich(c.summary || JSON.stringify(c))}`);
    return (
      (o.short_rationale ? `<p class="st-pre">${stRich(o.short_rationale)}</p>` : "") +
      stListSec("진행 순서", o.plan_steps) +
      stListSec("손대는 범위", include) +
      stListSec("손대지 않는 범위", exclude) +
      stListSec("대상 파일", o.target_files) +
      stListSec("걱정되는 점", o.risks, risk) +
      stListSec("이렇게 되면 완료로 본다", o.acceptance || o.acceptance_checks, accept) +
      stListSec("의견이 갈린 부분", o.conflicts, conflict) +
      stListSec("전제로 삼은 것", o.assumptions) +
      stListSec("아직 확실하지 않은 것", o.uncertainty) +
      stListSec("대표 승인이 필요한 경우", o.approval_triggers) ||
      `<p class="st-muted">적힌 내용이 없습니다.</p>`
    );
  }

  // 원탁 회의가 왜 멈췄는지 한 문장으로.
  function stBlockReason(fin) {
    if (!fin || !fin.error_type) return "";
    const actor = fin.blocked_actor || fin.actor || "";
    const tries = fin.provider_attempts || [];
    const at = tries.find((a) => a.actor === actor) || tries[0] || {};
    let why = ST_ERROR_KO[fin.error_type] || `오류(${fin.error_type})로 답하지 못했습니다`;
    if (fin.error_type === "timeout" && at.timeout_seconds) why = `${at.timeout_seconds}초 안에 답하지 못했습니다`;
    const ai = stAiName(at.provider_id, at.requested_model_id);
    return `원탁 회의에서 ${stJosa(stName(actor), "이", "가")} ${why}${ai ? ` (사용한 AI: ${ai})` : ""}. 그래서 회의가 끝나지 못했고, 작업은 아직 시작되지 않았습니다.`;
  }

  // 지금 이 일이 어떤 상태인지 대표가 읽을 한두 문장. x = 불러온 상세 자료(없으면 목록 정보만으로 쓴다).
  function stLeadText(j, x) {
    const emp = stEmp(j.employeeId);
    const whoGa = emp ? stJosa(stShortName(emp), "이", "가") : "담당 대원이";
    if (j.demo) {
      if (j.status === "working") return `시연용 가상 작업입니다. ${whoGa} 전장에서 일하는 모습을 보여 주는 중입니다 (약 ${Math.floor(j.progress)}%).`;
      return `시연용 가상 작업입니다. ${whoGa} 일을 마치고 돌아온 것으로 표시했습니다. 실제 실행 기록은 없습니다.`;
    }
    const rev = x && x.review;
    const revSay = rev ? ` ${stJosa(stReviewer(rev.reviewer), "이", "가")} 검수해서 ${ST_VERDICT_SAY[rev.verdict] || `"${rev.verdict}"로 판정했습니다`}.` : "";
    const chief = stName(ST_CHIEF);
    if (j.pending) {
      return `${stJosa(chief, "이", "가")} 방금 보내신 요청을 분류해 알맞은 프로젝트와 담당 대원에게 접수하는 중입니다. 원치 않으시면 아래 [작업 취소]로 바로 취소할 수 있습니다.`;
    }
    if (j.autoStage === "queued") return `${stJosa(chief, "이", "가")} 다른 일을 먼저 처리하고 있어서, 이 일은 차례를 기다리는 중입니다.`;
    if (j.autoStage === "prepare") return `${stJosa(chief, "이", "가")} 일을 잡고 시작 준비(사전 점검·작업 도면)를 하고 있습니다. 준비가 끝나면 회의 없이 바로 담당 대원에게 일을 넘깁니다. [회의]를 붙인 일만 원탁 회의를 먼저 엽니다.`;
    if (j.autoStage === "consult") return `${stJosa(chief, "이", "가")} 프로젝트를 읽기 전용으로 살펴보며 혼자 답을 정리하고 있습니다. 회의는 열리지 않고, 프로젝트 파일도 수정하지 않습니다.`;
    if (j.autoStage === "advisory") return `[자문]을 붙인 일이라 ${stJosa(chief, "이", "가")} 리바이·한지의 의견을 받아 정리하고 있습니다. 정식 회의는 아니며, 자문이 끝나면(실패해도) 담당 대원에게 일을 넘깁니다.`;
    if (j.autoStage === "briefing") return `${stJosa(chief, "이", "가")} 관련 코드를 먼저 살펴보고 담당 대원에게 줄 작업 지시서를 쓰고 있습니다. 다 쓰면 바로 일을 넘깁니다.`;
    if (j.autoStage === "council") return `원탁 회의 중입니다. 엘빈과 리바이가 서로의 의견을 모르는 채로 각자 판단하고 있고, 의견이 다르면 한지가 함께 봅니다. 회의가 끝나면 ${stJosa(chief, "이", "가")} 담당 대원에게 일을 넘깁니다.`;
    if (j.autoStage === "waiting") {
      const perEmp = Number((st.autopilot && st.autopilot.per_employee) || 0);
      const passed = j.lastCouncilTier === "tier3_full_council" ? "회의를 통과했습니다. " : "";
      return `${passed}${whoGa} 다른 일을 하고 있어서 자리가 나면 바로 시작합니다${perEmp > 0 ? ` (대원 한 명당 동시에 ${perEmp}건까지)` : ""}.`;
    }
    if (j.autoStage === "conflict_rebase") return `${whoGa} 최신 코드와 겹친 충돌을 자동으로 리베이스하고 테스트를 다시 검증하는 중입니다.`;
    if (j.autoStage === "merge") return `${whoGa} 작업을 끝냈고 검증을 통과했습니다. 지금 프로젝트에 합치는 중입니다.`;
    if (j.consultCompleted) {
      const viaCouncil = j.councilTier === "tier3_full_council" ? "원탁 회의를 거쳐 " : "";
      return `${stJosa(chief, "이", "가")} ${viaCouncil}요청하신 기획·체크리스트·질문 내용을 정리해 보고했습니다. (프로젝트 파일은 수정하지 않았습니다.)`;
    }
    if (j.runState === "reverted") return `${whoGa} 작업을 합쳤다가 대표님 요청으로 되돌렸습니다 (새 되돌림 커밋 생성).`;
    if (j.merge && j.merge.status === "merged") {
      return j.merge.conflict_rebased
        ? `${whoGa} 충돌을 최신 코드 기준으로 자동 리베이스·재검증하고 프로젝트에 합쳤습니다.${revSay}`
        : `${whoGa} 작업을 끝냈고, 검증을 통과해서 프로젝트에 합쳤습니다.${revSay}`;
    }
    if (j.merge && j.merge.status === "needs_ceo") {
      const dirtyFiles = j.merge.kind === "uncommitted_changes" ? stExtractDirtyHint(j.merge.reason) : "";
      const baseSay = ST_MERGE_KO[j.merge.kind] || ST_MERGE_KO.other;
      return dirtyFiles
        ? `${whoGa} 작업을 끝냈고 검증도 통과했지만, 프로젝트 폴더의 미커밋 파일(${dirtyFiles})과 겹쳐 합치지 않았습니다. 해당 파일을 커밋하거나 정리한 뒤 [합병하기]를 눌러 주세요.`
        : `${whoGa} 작업을 끝냈고 검증도 통과했지만, ${baseSay}`;
    }
    if (j.autoStop) return stAutoStopKo(j.autoStop);
    if (j.status === "working") {
      return `${whoGa} 지금 작업하고 있습니다 (${j.stageLabel} · 약 ${Math.floor(j.progress)}%).${revSay}`;
    }
    if (j.status === "done") {
      if (j.runState === "ready_for_human_merge") return `${whoGa} 작업을 마쳤습니다.${revSay}`;
      if (j.runState === "merged") return `${whoGa} 작업을 마치고 실제 반영(병합)까지 끝냈습니다.${revSay}`;
      return `${whoGa} 작업을 마쳤습니다.${revSay}`;
    }
    if (j.stuck && j.runId) {
      const fd = stExtractFailureDetail(j, x && x.detail, x);
      return `${whoGa} 작업하다가 막혔습니다 — ${fd.headline}`;
    }
    if (j.stuck) {
      const fd = stExtractFailureDetail(j, x && x.detail, x);
      return fd.headline || "작업을 시작하기 전 단계에서 멈췄습니다. 아직 작업은 시작되지 않았습니다.";
    }
    return "지시가 접수됐습니다. 아직 작업은 시작되지 않았습니다.";
  }

  // ---------- 첨부 파일 (캡쳐 사진 · 문서) ----------
  const ST_ATT_MAX = 25 * 1024 * 1024; // 서버 attachments.rs 의 한도와 같다
  const ST_ATT_IMG = /\.(png|jpe?g|gif|webp|bmp|avif)$/i;
  // 지시문에 적히는 첨부 한 줄: "- 이름 : /api/v1/attachments/<id>/<이름> (PC 저장 위치: 경로)"
  const ST_ATT_LINE = /^[-*•]\s+(.+?)\s+:\s+((?:https?:\/\/(?:127\.0\.0\.1|localhost|\[::1\])(?::\d+)?)?\/api\/v1\/attachments\/[0-9a-f]{32}\/.+?)(?:\s+\(PC 저장 위치: (.*)\))?$/i;

  function stSizeText(n) {
    if (n >= 1048576) return `${(n / 1048576).toFixed(1)}MB`;
    return `${Math.max(1, Math.round(n / 1024))}KB`;
  }

  function stAddFiles(list) {
    Array.from(list || []).forEach((file) => {
      if (!file || !file.size) return;
      if (file.size > ST_ATT_MAX) {
        showToast(`"${file.name}"은 너무 큽니다 (최대 25MB).`, true);
        return;
      }
      let name = file.name || "file";
      // 캡쳐를 붙여 넣으면 이름이 전부 image.png 라서 시각을 붙여 구분한다.
      if (/^image\.(png|jpe?g)$/i.test(name)) {
        const d = new Date();
        const two = (v) => String(v).padStart(2, "0");
        name = `캡쳐-${two(d.getHours())}${two(d.getMinutes())}${two(d.getSeconds())}-${st.files.length + 1}.${name.split(".").pop()}`;
      }
      st.files.push({ file, name, preview: ST_ATT_IMG.test(name) ? URL.createObjectURL(file) : "" });
    });
    stRenderAttach();
  }

  function stClearFiles() {
    st.files.forEach((f) => f.preview && URL.revokeObjectURL(f.preview));
    st.files = [];
  }

  function stRenderAttach() {
    const host = document.getElementById("stAttachList");
    if (!host) return;
    host.innerHTML = st.files
      .map((f, i) => `<span class="st-att ${f.preview ? "st-att-img" : ""}">
        ${f.preview ? `<img src="${esc(f.preview)}" alt="">` : `<i class="st-att-doc" aria-hidden="true"></i>`}
        <span class="st-att-name">${esc(f.name)}<small>${stSizeText(f.file.size)}</small></span>
        <button type="button" class="st-att-del" data-st="attach-del" data-i="${i}" aria-label="${esc(f.name)} 빼기" title="빼기">×</button>
      </span>`)
      .join("");
  }

  async function stUpload(f) {
    const headers = { "Content-Type": f.file.type || "application/octet-stream" };
    if (state.token) headers.Authorization = `Bearer ${state.token}`;
    const res = await fetch(`/api/v1/attachments?name=${encodeURIComponent(f.name)}`, { method: "POST", headers, body: f.file });
    const data = await res.json().catch(() => ({}));
    if (!res.ok) throw new Error(data.error || `"${f.name}" 첨부에 실패했습니다 (HTTP ${res.status})`);
    return data;
  }

  // 지시문에서 첨부 줄을 골라내 글과 첨부를 따로 보여 준다: 그림은 그림으로, 그 밖의 파일은 누르는 이름표로.
  function stDescSummaryText(raw) {
    const clean = String(raw || "").trim();
    if (!clean) return "";
    const nonEmpty = clean
      .split("\n")
      .map((l) => l.trim())
      .filter((l) => l && !/^\[.+\]$/.test(l));
    const joined = nonEmpty.slice(0, 3).join("\n");
    if (joined.length <= 210 && nonEmpty.length <= 3) return joined;
    return joined.slice(0, 200).trimEnd() + "…";
  }

  function stDescHtml(desc, opt) {
    const o = opt || {};
    const atts = [];
    const lines = [];
    String(desc || "").split("\n").forEach((line) => {
      const m = ST_ATT_LINE.exec(line.trim());
      if (m) {
        const rawAttUrl = (m[2] || "").trim();
        const normUrl = stIsRenderableImageUrl(rawAttUrl, false) || stNormalizeAttachmentUrl(rawAttUrl) || rawAttUrl;
        atts.push({ name: m[1], url: normUrl });
      } else if (
        !/^\[첨부 \d+개\]$/.test(line.trim()) &&
        !/^\[이전 작업 ID:\s*[0-9a-f-]+\]$/i.test(line.trim())
      ) {
        lines.push(line);
      }
    });
    const text = lines.join("\n").trim();
    const isAttPic = (a) => ST_ATT_IMG.test(a.name) || Boolean(stIsRenderableImageUrl(a.url, false));
    const pics = atts.filter(isAttPic);
    const docs = atts.filter((a) => !isAttPic(a));

    let textHtml = "";
    if (text) {
      const splitIdx = text.indexOf("\n[대표님 원문]");
      const hasOriginalSplit = splitIdx > 0;
      const lineCount = text.split("\n").length;
      const isLong = o.collapsible && (hasOriginalSplit || text.length > 230 || lineCount > 5);
      if (isLong) {
        const key = String(o.jobId || "desc");
        const expanded = st.descExpanded && st.descExpanded.has(key);
        const summaryPart = hasOriginalSplit
          ? text.slice(0, splitIdx).trim()
          : stDescSummaryText(text);
        const origPart = hasOriginalSplit ? text.slice(splitIdx).trim() : text;
        const chevDown = `<svg class="st-more-chev" viewBox="0 0 16 16" aria-hidden="true"><path d="M3.5 5.8 8 10.3l4.5-4.5" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>`;
        const label = expanded
          ? (hasOriginalSplit ? "원문 접기" : "전문 접기")
          : (hasOriginalSplit ? "대표님 원문 더보기" : "지시 내용 더보기");
        textHtml = `
          <div class="st-desc-wrap${expanded ? " is-open" : ""}">
            <div class="st-desc-summary">
              <div class="st-desc-summary-head">핵심 요약</div>
              <div class="st-text">${stRich(summaryPart)}</div>
            </div>
            ${
              expanded
                ? `<div class="st-desc-full"><div class="st-text">${stRich(origPart)}</div></div>`
                : ""
            }
            <button type="button" class="st-more-btn" data-st="desc-toggle" data-desc-key="${esc(key)}" aria-expanded="${expanded ? "true" : "false"}">
              <span>${label}</span>${chevDown}
            </button>
          </div>`;
      } else {
        textHtml = `<div class="st-text">${stRich(text)}</div>`;
      }
    }

    return (
      textHtml +
      (pics.length ? `<div class="st-pics">${pics.map((a) => `<a class="st-fig" href="${esc(a.url)}" target="_blank" rel="noopener" data-att="1" title="${esc(a.name)} — 눌러서 크게 보기"><img data-att-src="${esc(a.url)}" alt="${esc(a.name)}"></a>`).join("")}</div>` : "") +
      (docs.length ? `<div class="st-docs">${docs.map((a) => `<a class="st-att" href="${esc(a.url)}" target="_blank" rel="noopener" data-att="1"><i class="st-att-doc" aria-hidden="true"></i><span class="st-att-name">${esc(a.name)}</span></a>`).join("")}</div>` : "")
    );
  }

  // 첨부 그림을 불러온다. 인증 토큰을 쓰는 접속이면 토큰을 붙여 받아서 보여 준다.
  async function stAttBlobUrl(url) {
    const headers = state.token ? { Authorization: `Bearer ${state.token}` } : {};
    const res = await fetch(url, { headers, credentials: "same-origin" });
    if (!res.ok) throw new Error(`HTTP ${res.status}`);
    return URL.createObjectURL(await res.blob());
  }
  function stHydrateAtts(root) {
    if (!root) return;
    root.querySelectorAll("img[data-att-src]").forEach((img) => {
      const url = img.dataset.attSrc;
      img.removeAttribute("data-att-src");
      const markBroken = () => {
        img.alt = "그림을 불러오지 못했습니다 (눌러서 열기)";
        const fig = img.closest(".st-fig");
        if (fig) fig.classList.add("is-broken");
      };
      img.addEventListener("error", markBroken, { once: true });
      if (!state.token) img.src = url;
      else stAttBlobUrl(url).then((u) => { img.src = u; }).catch(markBroken);
    });
  }

  // 내 의견 적기 · 엘빈에게 일 시키기 공용 입력칸. projectId 가 정해져 있으면(이어지는 의견) 프로젝트를 묻지 않는다.
  function stOpinionForm(opt) {
    const autoOpt = opt.allowAutoClassify
      ? `<option value="__auto__" ${opt.projectId === "__auto__" ? "selected" : ""}>자동 분류 (말로 프로젝트 구분)</option>`
      : "";
    const opts = autoOpt + st.projects
      .map((p) => `<option value="${esc(p.id)}" ${p.id === opt.projectId ? "selected" : ""}>${esc(p.name)}</option>`)
      .join("");
    const project = opt.pickProject
      ? `<label class="sr-only" for="stReorderProject">프로젝트</label><select id="stReorderProject" name="project_id" title="어느 프로젝트의 일인지">${opts}</select>`
      : `<input type="hidden" name="project_id" value="${esc(opt.projectId)}">`;
    // 대원에게 직접 맡기는 칸이면 그 대원 id 를 같이 보낸다. 회의 없이 그 대원에게 바로 넘어가고([회의]를 붙였을 때만 회의), 보고는 엘빈이 한다.
    const assign = opt.assignTo ? `<input type="hidden" name="assign_to" value="${esc(opt.assignTo)}">` : "";
    const directOn = Boolean(opt.allowDirectChief && st.chiefDirect);
    const directChief = opt.allowDirectChief
      ? `<label class="st-direct-check" for="stChiefDirectCheck">
          <input type="checkbox" id="stChiefDirectCheck" name="assign_to" value="${esc(opt.allowDirectChief)}" ${directOn ? "checked" : ""}>
          <span><strong>${esc(stName(opt.allowDirectChief))}이 직접 하기</strong> <small>체크하면 텔레그램처럼 바로 대답하고, 일이면 ${esc(stName(opt.allowDirectChief))}이 단독 착수합니다</small></span>
        </label>`
      : "";
    const chatBox = opt.allowDirectChief
      ? `<div class="st-elvin-chat" id="stElvinChat" ${directOn ? "" : "hidden"}>
          <div class="st-elvin-chat-bar">
            <span class="st-elvin-chat-title"><i class="st-elvin-chat-dot" aria-hidden="true"></i>엘빈 직통 대화 <small>텔레그램과 대화 기록 연동</small></span>
            <button type="button" class="st-elvin-chat-sync" data-st="elvin-chat-refresh" title="텔레그램·웹 최신 대화 새로고침">↻ 새로고침</button>
          </div>
          <div class="st-elvin-chat-log" id="stElvinChatLog" role="log" aria-live="polite" aria-relevant="additions"></div>
        </div>`
      : "";
    const defaultHint = opt.assignTo
      ? `보내면 회의 없이 ${esc(stName(opt.assignTo))}에게 바로 맡기고, 끝나면 ${esc(stName(ST_CHIEF))}이 보고합니다. 캡쳐는 Ctrl+V, 파일은 끌어다 놓아도 됩니다 (하나에 25MB까지 · Enter 전송 · Shift+Enter 줄바꿈).`
      : "캡쳐는 이 칸에서 Ctrl+V 로 바로 붙일 수 있고, 파일을 끌어다 놓아도 됩니다 (하나에 25MB까지). Enter로 바로 보내고, Shift+Enter로 줄을 바꿉니다.";
    const directHint = "텔레그램 자연어와 같은 직통방입니다. 질문은 바로 대답하고, 작업 요청은 엘빈이 단독으로 바로 착수합니다. (Enter 전송 · Shift+Enter 줄바꿈)";
    const directPlaceholder = "엘빈에게 바로 물어보거나 시킬 일을 적어 주세요. (Enter 전송 · Shift+Enter 줄바꿈)";
    if (opt.docked) {
      const hiddenProj = !opt.pickProject && opt.projectId
        ? `<input type="hidden" name="project_id" value="${esc(opt.projectId)}">`
        : "";
      return `<form id="stReorderForm" class="st-form st-form-docked">${assign}${hiddenProj}
        <div class="st-attach" id="stAttachList"></div>
        <div class="st-dock-row">
          <button type="button" class="btn btn-quiet st-dock-clip" data-st="attach-pick" aria-label="사진·파일 붙이기" title="사진·파일 붙이기 (Ctrl+V · 드래그앤드롭 · 최대 25MB)"><svg viewBox="0 0 20 20" aria-hidden="true"><path d="M14.5 9.2 9 14.7a3 3 0 0 1-4.2-4.2l6.3-6.3a2 2 0 0 1 2.8 2.8l-6.2 6.2a1 1 0 0 1-1.4-1.4L11.8 6.3" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg></button>
          <input type="file" id="stAttachInput" multiple hidden>
          <label class="sr-only" for="stReorderText">${esc(opt.label)}</label>
          <textarea id="stReorderText" name="text" rows="1" class="st-dock-input" data-default-placeholder="${esc(opt.placeholder)}" placeholder="${esc(opt.placeholder)}"></textarea>
          <button type="submit" class="btn btn-brass st-dock-send" data-default-submit="${esc(opt.submit)}">${esc(opt.submit)}</button>
        </div>
        <div class="st-clarify-box" id="stAutoClarify" role="status" hidden></div>
      </form>`;
    }
    return `<form id="stReorderForm" class="st-form">${assign}
      ${chatBox}
      <label class="sr-only" for="stReorderText">${esc(opt.label)}</label>
      <textarea id="stReorderText" name="text" rows="${directOn ? 2 : 4}" class="${directOn ? "st-chat-input" : ""}" data-default-placeholder="${esc(opt.placeholder)}" placeholder="${esc(directOn ? directPlaceholder : opt.placeholder)}"></textarea>
      <div class="st-attach" id="stAttachList"></div>
      ${directChief}
      <div class="st-form-row">
        <button type="button" class="btn btn-quiet" data-st="attach-pick"><svg viewBox="0 0 20 20" aria-hidden="true"><path d="M14.5 9.2 9 14.7a3 3 0 0 1-4.2-4.2l6.3-6.3a2 2 0 0 1 2.8 2.8l-6.2 6.2a1 1 0 0 1-1.4-1.4L11.8 6.3" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>사진·파일 붙이기</button>
        <input type="file" id="stAttachInput" multiple hidden>
        ${project}
        <button type="submit" class="btn btn-brass" data-default-submit="${esc(opt.submit)}">${esc(directOn ? `${stName(opt.allowDirectChief)}에게 말하기` : opt.submit)}</button>
      </div>
      <div class="st-clarify-box" id="stAutoClarify" role="status" hidden></div>
      <p class="st-hint" id="stReorderHint" data-default-hint="${esc(defaultHint)}">${directOn ? directHint : defaultHint}</p>
    </form>`;
  }

  function stElvinChatTime(raw) {
    const n = Number(raw);
    if (!Number.isFinite(n) || n <= 0) return "";
    const ms = n > 1e14 ? Math.floor(n / 1000) : n;
    const d = new Date(ms);
    if (Number.isNaN(d.getTime())) return "";
    const now = new Date();
    const sameDay = d.getFullYear() === now.getFullYear() && d.getMonth() === now.getMonth() && d.getDate() === now.getDate();
    const hm = d.toLocaleTimeString("ko-KR", { hour: "numeric", minute: "2-digit" });
    return sameDay ? hm : `${d.getMonth() + 1}/${d.getDate()} ${hm}`;
  }

  function stRenderElvinChat(scrollBottom) {
    const log = document.getElementById("stElvinChatLog");
    if (!log) return;
    const list = Array.isArray(st.elvinChatMessages) ? st.elvinChatMessages : [];
    const pending = st.elvinChatPending || null;
    if (!list.length && !pending) {
      log.innerHTML = `<div class="st-elvin-chat-empty">
        ${st.elvinChatLoading ? "최근 대화를 불러오는 중입니다..." : "궁금한 점을 편하게 물어보세요. 실제 수정이나 작업을 말씀하시면 엘빈이 바로 답장하고 단독 착수합니다."}
      </div>`;
      return;
    }
    const items = list.map((m) => {
      const isCeo = m.role === "ceo";
      const srcLabel = m.source === "telegram" ? "텔레그램" : "웹";
      const timeLabel = stElvinChatTime(m.created_at);
      const taskBtn = !isCeo && m.linked_task_id
        ? `<button type="button" class="st-chat-task-link" data-st="open" data-job="${esc(m.linked_task_id)}">작업 상세 보기</button>`
        : "";
      const egoBtn = !isCeo && stCanUseEgoLite() && /어사이드|aside|에고라이트|ego-browser|ego\s*lite/i.test(m.body_text || "")
        ? `<button type="button" class="st-chat-task-link" data-st="open-ego-focus" data-url="${esc(stExtractFirstHttpUrl(m.body_text || ""))}" title="지휘소 중앙 무대에서 서버 PC 어사이드 브라우저를 바로 보고 조작합니다">어사이드 바로 보기</button>`
        : "";
      const handoffBtns = !isCeo
        ? stExtractAntigravityHandoffs(m.body_text || "")
            .map((hp) => {
              const copyKey = stRegisterLocalExecCmd(hp.text);
              return `<button type="button" class="st-chat-task-link" data-st="copy-text" data-cmd-key="${esc(copyKey)}" data-toast="${esc(hp.toast)}" title="안티그래비티 채팅창에 바로 붙여넣을 수 있게 지시서 전문을 복사합니다">${esc(hp.label)}</button>`;
            })
            .join("")
        : "";
      return `<div class="st-chat-row ${isCeo ? "is-ceo" : "is-elvin"}">
        <div class="st-chat-bubble">
          <div class="st-chat-body">${stDescHtml(m.body_text || "")}</div>
          ${taskBtn}${handoffBtns}${egoBtn}
          <div class="st-chat-meta"><span class="st-chat-src ${m.source === "telegram" ? "is-tg" : ""}">${srcLabel}</span>${timeLabel ? `<span>${esc(timeLabel)}</span>` : ""}</div>
        </div>
      </div>`;
    });
    if (pending) {
      items.push(`<div class="st-chat-row is-ceo">
        <div class="st-chat-bubble">
          <div class="st-chat-body">${stDescHtml(pending.text || "")}</div>
          <div class="st-chat-meta"><span class="st-chat-src">웹</span><span>방금</span></div>
        </div>
      </div>`);
      items.push(`<div class="st-chat-row is-elvin is-thinking">
        <div class="st-chat-bubble">
          <div class="st-chat-typing"><span></span><span></span><span></span><em>엘빈이 답변을 정리하고 있습니다...</em></div>
        </div>
      </div>`);
    }
    const nearBottom = log.scrollHeight - log.scrollTop - log.clientHeight < 64;
    log.innerHTML = items.join("");
    stHydrateAtts(log);
    if (scrollBottom || nearBottom) {
      log.scrollTop = log.scrollHeight;
    }
  }

  async function stLoadElvinChat(silent) {
    if (st.demo) {
      st.elvinChatMessages = [];
      stRenderElvinChat(false);
      return;
    }
    if (!silent) {
      st.elvinChatLoading = true;
      stRenderElvinChat(false);
    }
    try {
      const data = await api("/api/v1/elvin/chat?limit=40");
      const next = Array.isArray(data && data.messages) ? data.messages : [];
      const prevLast = st.elvinChatMessages && st.elvinChatMessages.length ? st.elvinChatMessages[st.elvinChatMessages.length - 1].id : "";
      const nextLast = next.length ? next[next.length - 1].id : "";
      st.elvinChatMessages = next;
      st.elvinChatLoading = false;
      stRenderElvinChat(!silent || prevLast !== nextLast);
    } catch (err) {
      st.elvinChatLoading = false;
      if (!silent) showToast(`엘빈 대화를 불러오지 못했습니다: ${err.message}`, true);
      stRenderElvinChat(false);
    }
  }

  function stApplyDirectChatUi(form, checked) {
    if (!form) return;
    const chatBox = form.querySelector("#stElvinChat");
    if (chatBox) chatBox.hidden = !checked;
    const box = form.querySelector("#stReorderText");
    if (box) {
      box.classList.toggle("st-chat-input", checked);
      box.rows = checked ? 2 : 4;
      box.placeholder = checked
        ? "엘빈에게 바로 물어보거나 시킬 일을 적어 주세요. (Enter 전송 · Shift+Enter 줄바꿈)"
        : (box.dataset.defaultPlaceholder || "시킬 일을 적어 주세요. 첫 줄이 제목이 됩니다.");
    }
    const submitBtn = form.querySelector('button[type="submit"]');
    if (submitBtn) {
      const def = submitBtn.dataset.defaultSubmit || `${stName(ST_CHIEF)}에게 보내기`;
      submitBtn.textContent = checked ? `${stName(ST_CHIEF)}에게 말하기` : def;
    }
    const hint = form.querySelector("#stReorderHint");
    if (hint) {
      hint.textContent = checked
        ? "텔레그램 자연어와 같은 직통방입니다. 질문은 바로 대답하고, 작업 요청은 엘빈이 단독으로 바로 착수합니다. (Enter 전송 · Shift+Enter 줄바꿈)"
        : (hint.dataset.defaultHint || "");
    }
  }

  // ---------- 가운데 창 (일 내용 · 대원 정보) ----------
  function stModalSig(j) {
    if (j && j.isMaster) {
      const ls = j.masterLive || {};
      const childSig = (j.childJobs || []).map((c) => `${c.id}:${c.status}:${c.runState}:${c.stuck ? 1 : 0}`).join(",");
      return [j.id, j.status, j.stuck, st.acked.has(j.id), j.stageLabel, ls.doneCount, ls.needsMergeCount, ls.failedCount, childSig].join("|");
    }
    return [j.id, j.status, j.stuck, st.acked.has(j.id), j.runId, j.runState, j.step].join("|");
  }

  function stCloseModal() {
    const m = st.dom.modal;
    if (m && m.open) m.close();
    st.openJobId = "";
    st.openEmpId = "";
    stClearFiles();
  }

  // 대원 창의 AI 고르기: AI 종류 · 모델 · 생각 깊이. 바꾸는 즉시 저장되고 다음 일부터 적용된다.
  // AI 이름은 짧게: 회사 이름만 (대표 지시 2026-12-03 "CLAUDE, GPT, GEMINI, DEEPSEEK 이런 식으로").
  const ST_AI_KINDS = [
    ["claude-cli", "CLAUDE"],
    ["openai-codex", "GPT"],
    ["gemini-cli", "GEMINI"],
    ["inferhub", "DEEPSEEK"],
  ];
  function stAiKindOptions(selected) {
    const list = ST_AI_KINDS.slice();
    if (selected && !list.some(([v]) => v === selected)) list.push([selected, selected]);
    return list.map(([v, k]) => `<option value="${esc(v)}" ${v === selected ? "selected" : ""}>${esc(k)}</option>`).join("");
  }
  // 모델 이름의 괄호 설명("(최신 플래그십 · …)")을 떼어 짧게 보인다.
  function stShortModelOptions(html) {
    return html.replace(/(<option[^>]*>)([^<]*?)\s*\([^<]*\)(<\/option>)/g, (m, a, label, c) => (label.trim() ? `${a}${label.trim()}${c}` : m));
  }

  function stModelShortLabel(provider, modelId) {
    const list = PROVIDER_MODELS[provider] || [];
    const hit = list.find((m) => m.id === modelId);
    const raw = hit ? hit.label : String(modelId || "");
    return raw.replace(/\s*\([^)]*\)/g, "").trim() || String(modelId || "");
  }

  function stEffortLabel(effort) {
    if (effort === "auto") return "자동";
    const hit = SET_EFFORT.find(([v]) => v === effort);
    return hit ? hit[1] : String(effort || "보통");
  }

  function stAiForm(emp) {
    const chipLabel = `${stModelShortLabel(emp.default_provider, emp.default_model_id)} · ${stEffortLabel(emp.default_reasoning_effort)}`;
    return `<details class="st-ai-pop" id="stAiPop">
      <summary class="st-ai-chip" title="AI 모델 · 생각 깊이 변경">
        <span class="st-ai-chip-dot" aria-hidden="true"></span>
        <span class="st-ai-chip-label">${esc(chipLabel)}</span>
        <span class="st-ai-chip-caret" aria-hidden="true">▾</span>
      </summary>
      <form class="st-ai-pop-panel emp-ai-form" data-emp-id="${esc(emp.id)}" onsubmit="return false">
        <div class="st-ai-pop-head">
          <span>AI 모델 설정</span>
          <button type="button" class="st-ai-pop-done" data-st="ai-pop-close">완료 ✓</button>
        </div>
        <div class="st-ai-pop-grid">
          <label class="st-ai-field"><span>AI</span>
            <select name="default_provider" class="js-provider-select">${stAiKindOptions(emp.default_provider)}</select></label>
          <label class="st-ai-field"><span>생각 깊이</span>
            <select name="default_reasoning_effort">${SET_EFFORT.map(([v, k]) => `<option value="${v}" ${emp.default_reasoning_effort === v ? "selected" : ""}>${k}</option>`).join("")}</select></label>
        </div>
        <label class="st-ai-field"><span>모델</span>
          <select name="default_model_id" class="js-model-select" data-short="1">${stShortModelOptions(modelOptionsHtml(emp.default_provider, emp.default_model_id))}</select>
          <input name="custom_model_id" class="custom-model-input" placeholder="모델 이름을 적고 Enter" style="display:none;"></label>
      </form>
    </details>`;
  }

  async function stSaveAi(form) {
    const empId = form.dataset.empId;
    const fd = new FormData(form);
    const sel = String(fd.get("default_model_id") || "").trim();
    const model = sel === "__custom__" ? String(fd.get("custom_model_id") || "").trim() : sel;
    if (!model) return; // 직접 입력을 고른 뒤 아직 이름을 안 적었으면 기다린다
    try {
      const prov = String(fd.get("default_provider") || "");
      const eff = String(fd.get("default_reasoning_effort") || "");
      const saved = await api(`/api/v1/employees/${encodeURIComponent(empId)}/update`, {
        method: "POST",
        body: JSON.stringify({
          default_provider: prov,
          default_model_id: model,
          default_reasoning_effort: eff,
          actor: "ceo",
        }),
      });
      const emp = stEmp(empId);
      if (emp && saved) Object.assign(emp, saved);
      const chipText = form.closest(".st-ai-pop")?.querySelector(".st-ai-chip-label");
      if (chipText) chipText.textContent = `${stModelShortLabel(prov, model)} · ${stEffortLabel(eff)}`;
      showToast(`${stName(empId)}: ${stAiName(prov, model) || model} · 생각 깊이 ${stEffortLabel(eff)}로 바꿨습니다.`);
    } catch (err) {
      showToast(err.message, true);
    }
  }

  // 자동 진행이 멈추거나 합병 대기·합병 완료인 일에 나오는 단추 (D-033·D-034·D-037).
  function stAutoActions(j, detail) {
    if (j.demo) return "";
    const chief = esc(stName(ST_CHIEF));
    const out = [];
    const m = j.merge && j.merge.status === "needs_ceo" ? j.merge : null;
    const bucket = stBucket(j);
    const runDetail = detail || (j.runId && st.threadRunCache && st.threadRunCache.get(j.runId)) || null;
    const rev = runDetail && runDetail.independent_review ? runDetail.independent_review.latest : null;
    const blockingCount = rev && Array.isArray(rev.findings)
      ? rev.findings.filter((f) => f && f.severity === "blocking").length
      : 0;
    const weakCount = runDetail && runDetail.check_weakenings && Array.isArray(runDetail.check_weakenings.findings)
      ? runDetail.check_weakenings.findings.length
      : 0;
    const canFixReview = Boolean(
      m &&
        j.runId &&
        !ST_MERGE_REBASE_KINDS.includes(m.kind) &&
        (m.kind === "review_failed" || m.kind === "weakening" || blockingCount > 0 || weakCount > 0)
    );
    const hasRebase = Boolean(m && ST_MERGE_REBASE_KINDS.includes(m.kind) && j.runId && j.runState === "ready_for_human_merge");
    const hasReject = Boolean(j.runId && j.runState !== "merged" && j.runState !== "reverted" && j.runState !== "rejected" && (j.runState === "ready_for_human_merge" || m));
    const canCancel =
      !j.demo &&
      !j.cancelled &&
      !hasReject &&
      j.runState !== "cancelled" &&
      j.runState !== "merged" &&
      j.runState !== "reverted" &&
      (!j.merge || j.merge.status !== "merged") &&
      (j.status === "working" || j.autoStage === "queued" || bucket === "given" || bucket === "working" || bucket === "approval");
    if (canCancel) {
      out.push(`<button type="button" class="btn btn-danger" data-st="cancel-task" data-job="${esc(j.id)}">작업 취소</button>`);
    }
    if (hasRebase) {
      const rebaseLabel = m.kind === "conflict" ? "충돌 자동 리베이스 · 재합병" : "최신 코드 기준 자동 재작업 · 재합병";
      out.push(`<button type="button" class="btn btn-brass" data-st="resolve-conflict" data-job="${esc(j.id)}" data-run="${esc(j.runId)}">${rebaseLabel}</button>`);
    } else if (canFixReview) {
      const fixLabel =
        weakCount > 0 && blockingCount > 0
          ? `테스트 복구 · 지적 ${blockingCount}건 바로 고치기 (추천)`
          : weakCount > 0
            ? "테스트 원복 · 다시 고치기 (추천)"
            : blockingCount > 0
              ? `지적 ${blockingCount}건만 바로 고치기 (추천)`
              : "지적 사항 바로 고치기 (추천)";
      out.push(`<button type="button" class="btn btn-brass" data-st="fix-review" data-job="${esc(j.id)}" data-run="${esc(j.runId)}">${fixLabel}</button>`);
    }
    if ((m && !ST_MERGE_REDO_KINDS.includes(m.kind)) || (!m && j.runId && j.runState === "ready_for_human_merge")) {
      const mergeCls = hasRebase || canFixReview ? "btn-quiet" : "btn-brass";
      const mergeLabel = hasRebase || canFixReview ? "그대로 합병하기" : "합병하기";
      out.push(`<button type="button" class="btn ${mergeCls}" data-st="merge-retry" data-job="${esc(j.id)}" data-run="${esc(j.runId)}">${mergeLabel}</button>`);
    }
    if (hasReject) {
      out.push(`<button type="button" class="btn btn-danger-quiet" data-st="merge-reject" data-job="${esc(j.id)}" data-run="${esc(j.runId)}">이번 수정 폐기</button>`);
    }
    if (canFixReview) {
      out.push(`<button type="button" class="btn btn-quiet" data-st="explain-merge" data-job="${esc(j.id)}" title="엘빈이 영문 코드 없이 CTO 눈높이로 왜 문제인지·안 고치면 어떤 일이 생기는지 쉽게 설명해 줍니다">쉬운 말로 더 자세히 설명</button>`);
    }
    if (j.runId && j.runState === "merged") {
      out.push(`<button type="button" class="btn btn-danger" data-st="revert" data-job="${esc(j.id)}" data-run="${esc(j.runId)}">되돌리기</button>`);
    }
    if ((m && !canFixReview && !hasRebase) || (j.autoStop && j.runId)) {
      const highlightRedo = Boolean(j.autoStop || (m && ST_MERGE_REDO_KINDS.includes(m.kind)));
      out.push(`<button type="button" class="btn ${highlightRedo ? "btn-brass" : ""}" data-st="redo" data-job="${esc(j.id)}">${chief}에게 새로 맡기기</button>`);
    } else if (j.autoStop) {
      out.push(`<button type="button" class="btn btn-brass" data-st="resend" data-job="${esc(j.id)}">${chief}에게 다시 보내기</button>`);
    }
    return out.join("");
  }

  // D-036 다른 AI 검수 결과
  const ST_IR_SAY = {
    pass: "통과했습니다",
    fail: "통과하지 못했습니다",
    needs_human: "사람이 직접 봐야 한다고 했습니다",
    unavailable: "검수를 하지 못했습니다 (AI 호출 실패 등). 사람이 직접 봐야 합니다",
    started: "검수가 끝나지 않았습니다",
  };
  // D-031 원래 있던 테스트·검사를 바꾼 종류
  const ST_WEAK_KO = {
    test_file_deleted: "테스트 파일을 지웠습니다",
    test_cases_removed: "테스트 항목 일부를 지웠습니다",
    test_file_renamed: "테스트 파일 이름이나 위치를 바꿨습니다 (테스트가 안 돌 수 있음)",
    test_skip_marker_added: "원래 있던 테스트를 건너뛰게 표시했습니다",
    assertions_changed: "테스트의 기대값(확인하는 내용)을 바꾸거나 지웠습니다",
    test_data_changed: "테스트용 자료 파일을 바꿨습니다",
    check_suppression_added: "원래 있던 코드를 검사에서 빼도록 표시했습니다",
    check_config_changed: "테스트·검사 설정 파일을 바꿨습니다",
    verification_target_changed: "검증할 때 돌리는 파일을 바꿨습니다",
    scan_incomplete: "자동 검사가 일부를 읽지 못했습니다. 사람이 직접 봐야 합니다",
  };
  const ST_WEAK_JUDGE_KO = { acceptable: "괜찮아 보인다", not_acceptable: "괜찮지 않다", unclear: "판단하기 어렵다" };

  // 합병 전에 확인할 것: 다른 AI의 검수 의견, 원래 있던 테스트·검사를 바꾼 부분, 그리고 참고용 변경분 민감 영역 감지(D-045/D-047).
  // 약화 확인(acknowledge)은 사람만 할 수 있어서, 이유를 적는 칸을 여기 둔다.
  function stGateHtml(j, detail, opts) {
    const omitNoteInputs = Boolean(opts && opts.omitNoteInputs);
    const cw = detail.check_weakenings || {};
    const ir = detail.independent_review || {};
    const dg = detail.diff_guardrails || {};
    const weak = cw.findings || [];
    const guard = dg.findings || [];
    const rev = ir.latest || null;
    const showRev = rev && rev.status !== "pass";
    const waitingMerge = j.runState === "ready_for_human_merge" || (j.merge && j.merge.status === "needs_ceo");
    const showGuard = guard.length > 0;
    if (!weak.length && !showRev && !(rev && rev.weakening_summary_ko) && !showGuard) return "";
    const parts = [];
    if (showGuard) {
      parts.push(`<p><b>참고 · 바뀐 내용 민감 영역 ${guard.length}곳 감지</b></p>`);
      if (dg.summary_ko) parts.push(`<p class="st-say">${esc(dg.summary_ko)}</p>`);
      parts.push(`<ul class="st-list">${guard.map((g) => `<li><b>${esc(ST_GUARD_KO[g.kind] || g.kind)}</b>${g.path ? ` — <code>${esc(g.path)}</code>` : ""}${g.explanation_ko ? `<br>${esc(g.explanation_ko)}` : ""}</li>`).join("")}</ul>`);
      parts.push(stFold("자동 검사가 남긴 원문 (영어)", `<ul class="st-list">${guard.map((g) => `<li><code>${esc(g.kind)}</code> ${esc(g.path || "")} — ${esc(g.detail || "")}${(g.evidence || []).length ? `<br><code>${esc((g.evidence || []).join(", ").slice(0, 400))}</code>` : ""}</li>`).join("")}</ul>`));
    }
    if (rev && (showRev || rev.weakening_summary_ko)) {
      const who = [stName(rev.reviewer) || rev.reviewer, stAiName(rev.reviewer_provider, rev.reviewer_model)].filter(Boolean).join(" · ");
      parts.push(`<p><b>다른 AI 검수</b> — ${esc(ST_IR_SAY[rev.status] || rev.status)}${who ? ` <i>(${esc(who)})</i>` : ""}</p>`);
      if (rev.summary_ko) parts.push(`<p class="st-say">${esc(rev.summary_ko)}</p>`);
      const fs = rev.findings || [];
      if (fs.length) {
        parts.push(`<ul class="st-list">${fs.map((f) => `<li>${f.severity === "blocking" ? "<b>꼭 고칠 것</b>" : "참고"} — ${esc(f.problem_ko || "")}${f.path ? ` <code>${esc(f.path)}</code>` : ""}</li>`).join("")}</ul>`);
      }
      if (rev.weakening_summary_ko) {
        const judge = ST_WEAK_JUDGE_KO[rev.weakening_judgement];
        parts.push(`<p><b>테스트를 바꾼 부분에 대한 검수 AI의 설명</b>${judge ? ` — ${esc(judge)}` : ""}</p><p class="st-say">${esc(rev.weakening_summary_ko)}</p>`);
      }
      if (rev.failure_reason) parts.push(`<p class="st-fine">검수가 멈춘 이유(원문): ${esc(String(rev.failure_reason).slice(0, 300))}</p>`);
    }
    if (weak.length) {
      parts.push(`<p><b>원래 있던 테스트·검사를 바꾼 부분 ${weak.length}곳</b></p>`);
      parts.push(`<ul class="st-list">${weak.map((w) => `<li>${esc(ST_WEAK_KO[w.kind] || w.kind)}${w.path ? ` — <code>${esc(w.path)}</code>` : ""}</li>`).join("")}</ul>`);
      parts.push(stFold("자동 검사가 남긴 원문 (영어)", `<ul class="st-list">${weak.map((w) => `<li><code>${esc(w.kind)}</code> ${esc(w.path || "")} — ${esc(w.detail || "")}${(w.evidence || []).length ? `<br><code>${esc((w.evidence || []).join(", ").slice(0, 400))}</code>` : ""}</li>`).join("")}</ul>`));
      if (cw.acknowledgement) {
        parts.push(`<p class="st-fine">확인함: ${esc(cw.acknowledgement.actor)} — ${esc(cw.acknowledgement.note || "")}</p>`);
      } else if (cw.approval_blocked && !omitNoteInputs && (j.runState === "ready_for_human_merge" || (j.merge && j.merge.status === "needs_ceo"))) {
        const saved = (st.ackNotes && st.ackNotes[j.id]) || "";
        parts.push(`<div class="st-form"><label for="stAckNote">괜찮다고 본 이유 <small>(합병하려면 꼭 적어 주세요. 기록에 남습니다)</small></label>
          <textarea id="stAckNote" data-job="${esc(j.id)}" placeholder="예: 지운 테스트는 새로 만든 테스트가 같은 내용을 확인합니다.">${esc(saved)}</textarea></div>`);
      }
    }
    return `<div class="st-gate"><h4>합병 전에 확인할 것</h4>${parts.join("")}</div>`;
  }

  // D-037 3줄 한글 영수증 (워커의 말이 아니라 코어가 가진 증거로만 만든 3줄)
  function stReceiptHtml(detail) {
    const rcpt = detail && detail.receipt;
    if (!rcpt || !Array.isArray(rcpt.lines) || !rcpt.lines.length) return "";
    return `<div class="st-receipt"><h4>핵심 요약 3줄 <small>코어 증거 기준</small></h4><ul class="st-receipt-lines">${rcpt.lines.map((line) => `<li>${esc(line)}</li>`).join("")}</ul></div>`;
  }

  function stDetectTargetProjectFromText(text, currentProjectId) {
    const src = String(text || "");
    if (!src.trim()) return "";
    const candidates = (st.projects || []).filter((p) => p && p.id && p.id !== currentProjectId && p.name && p.name !== "V2 Core Demo");
    for (const p of candidates) {
      if (p.name.length >= 2 && src.includes(p.name)) return p.name;
      const folder = String(p.repository_root || "").split(/[\\/]/).pop() || "";
      if (folder.length >= 4 && folder.toLowerCase() !== "workspace" && src.toLowerCase().includes(folder.toLowerCase())) {
        return p.name;
      }
      if (p.id.length >= 4 && !/^[0-9a-f-]{32,}$/i.test(p.id) && src.toLowerCase().includes(p.id.toLowerCase())) {
        return p.name;
      }
    }
    const knownArchived = [
      ["네이버웹사이트", /네이버\s*웹사이트|andgivemarketing_website|naver-website/i],
      ["네이버키트", /네이버\s*키트|naver-kit/i],
      ["플레이스 트래픽", /플레이스\s*트래픽|naver-place-picture/i],
      ["네이버쇼핑", /네이버\s*쇼핑|naver_shopping_traffic/i],
      ["해비실", /해비실|adspower-global/i],
      ["국비실", /국비실|adspower[_-]packet/i],
    ];
    const curProj = (st.projects || []).find((p) => p && p.id === currentProjectId);
    const curName = curProj ? curProj.name : "";
    for (const [label, rx] of knownArchived) {
      if (label !== curName && rx.test(src)) return label;
    }
    return "";
  }

  function stBuildStuckRecommendationChips(j, detail, x) {
    const stopReason = String((j.autoStop && j.autoStop.reason) || "");
    const failReason = String(j.failureReason || "");
    const artSummary = String(
      (detail &&
        Array.isArray(detail.artifacts) &&
        detail.artifacts.length &&
        stParse(detail.artifacts[detail.artifacts.length - 1].fixture_payload_json)?.summary) ||
        ""
    );
    const evSummary = String(
      (detail &&
        Array.isArray(detail.events) &&
        detail.events
          .filter((e) => e && e.event_type === "worker_summary_recorded")
          .map((e) => stParse(e.payload_json)?.summary)
          .filter(Boolean)
          .pop()) ||
        ""
    );
    const finRisks = String(
      (x &&
        x.fin &&
        Array.isArray(x.fin.risks) &&
        x.fin.risks.map((r) => r && r.statement).filter(Boolean).join(" ")) ||
        ""
    );
    const combined = [stopReason, failReason, evSummary, artSummary, finRisks].filter(Boolean).join("\n");

    // 1) AI가 직접 [[V2_NEXT_CHOICES:...]]를 남긴 경우(예: 착수 전 확인 질문) 우선 표시
    if (/\[\[V2_NEXT_CHOICES:/.test(combined)) {
      const parsed = stParseConsultReportAndChoices(combined);
      if (parsed.choices && parsed.choices.length) return parsed.choices;
    }

    // 2) 저장소·프로젝트 불일치 / 보관 상태 때문에 멈춘 경우 (실제 저장소 불일치 문구 또는 타 프로젝트 감지 시에만!)
    const targetName = stDetectTargetProjectFromText(combined, j.projectId);
    const hasExplicitMismatchCue =
      /다른 프로젝트|다른 저장소|과제가 아닙니다|저장소 불일치|저장소가 다르|현재 작업실에 없|이 저장소에 없|보관 상태|archived|wrong repo/i.test(
        combined
      );
    const isRepoMismatch =
      hasExplicitMismatchCue ||
      Boolean(
        targetName &&
          (/worker produced no file changes/i.test(combined) || /저장소|워크트리|대상 코드|대상 파일/i.test(combined))
      );
    if (isRepoMismatch) {
      if (targetName) {
        return [
          [`${targetName}로 옮겨 진행 (추천)`, `이 작업은 현재 프로젝트가 아니라 ${targetName} 저장소 과제야. 보관 상태라면 먼저 해제하고 ${targetName} 프로젝트로 넘겨서 바로 진행해 줘.`],
          ["보관·폴더 상태 먼저 점검", `${targetName} 프로젝트가 보관 중인지, 폴더·검증 설정이 바로 실행 가능한지 먼저 확인해서 보고해 줘.`],
          ["다른 대안 2가지 제안", "이 막힘을 해결할 가장 빠른 방법 2가지를 장단점과 함께 제안해 줘."],
        ];
      }
      return [
        ["맞는 프로젝트로 옮겨 진행 (추천)", "현재 프로젝트 저장소에 대상 파일이 없어 막혔어. 실제 코드가 있는 프로젝트로 옮겨서 바로 이어서 진행해 줘."],
        ["대상 폴더·프로젝트 먼저 확인", "수정할 파일이 실제로 어느 프로젝트 폴더에 있는지 먼저 확인해서 보고해 줘."],
        ["다른 대안 2가지 제안", "이 막힘을 해결할 다른 대안 2가지를 장단점과 함께 제안해 줘."],
      ];
    }

    // 2-1) 이미 해결됨 / 수정 불필요로 0건 종료된 경우
    if (
      /worker produced no file changes/i.test(combined) &&
      /이미 맞춰져|이미 해결|이미 수정|이미 정상|고장 난 곳|수정할 필요|수정이 필요한 코드 오류|0개 파일 수정|already fixed|no changes needed/i.test(
        combined
      )
    ) {
      return [
        ["자동 검증만 다시 돌려 확인 (추천)", "이미 수정된 상태라면 코드 변경 없이 최신 상태에서 자동 검증(빌드·테스트)만 돌려 합격 여부를 최종 확인해 줘."],
        ["추가로 수정할 내용 지시하기", "현재 코드는 정상인 것 확인했어. 이어서 아래 내용을 추가로 수정해 줘: "],
        ["다른 대안 2가지 제안", "이 작업에서 추가로 점검하거나 개선할 점 2가지를 장단점과 함께 제안해 줘."],
      ];
    }

    // 3) 시간 초과
    if (/timeout|timed out|시간 초과/i.test(combined)) {
      return [
        ["1단계 핵심만 나눠 재시도 (추천)", "한 번에 범위가 커서 시간이 초과됐어. 가장 핵심인 1단계만 먼저 끝내고 보고해 줘."],
        ["그대로 다시 시도", "일시적인 지연이었을 수 있으니 같은 내용으로 한 번 더 진행해 줘."],
        ["2~3단계로 먼저 쪼개기", "코드 수정하지 말고 이 작업을 빠르게 끝낼 수 있게 2~3단계로 먼저 쪼개서 제안해 줘."],
      ];
    }

    // 4) 자동 검증(테스트·빌드) 실패
    if (/verification|cargo test|clippy|pytest|vitest|compile|exit\s*[1-9]|테스트|빌드 실패/i.test(combined)) {
      return [
        ["실패 테스트 고쳐 재시도 (추천)", "자동 검증(테스트·빌드) 실패 원인을 정확히 확인해서, 기존 테스트를 약화시키지 말고 코드 오류를 고쳐 다시 통과시켜 줘."],
        ["실패 이유 3줄 쉽게 설명", "왜 테스트·빌드가 실패했는지 비개발자 눈높이로 핵심 원인만 3줄로 설명해 줘."],
        ["핵심만 줄여서 재시도", "테스트가 깨지는 부가 변경은 빼고 안전하게 통과하는 핵심 수정부터 먼저 반영해 줘."],
      ];
    }

    // 5) 모델 한도·환경 설정·외부 로그인 막힘
    if (/quota|429|한도|검증 명령|담당 직원|missing_configuration|오류횟수|로그인|인증/i.test(combined)) {
      return [
        ["막힌 원인 해결 후 재시도 (추천)", "막힌 설정·환경·계정 원인을 먼저 점검하고 해결한 뒤 이 작업을 다시 진행해 줘."],
        ["다른 AI 모델로 재시도", "현재 모델 한도·오류 때문에 막혔으니 사용 가능한 다른 AI 모델로 바꿔서 다시 진행해 줘."],
        ["수정 없이 점검만 먼저", "바로 실행하지 말고 지금 막힌 원인과 필요한 준비 사항만 체크리스트로 정리해 줘."],
      ];
    }

    // 6) 파일 변경 0건 (직원이 질문/메모를 남기고 종료)
    if (/worker produced no file changes/i.test(combined)) {
      return [
        ["직원 메모 반영해 바로 진행 (추천)", "직원이 남긴 메모·질문을 확인했어. 이 방향으로 바로 코드 수정 진행해 줘: "],
        ["결정할 점만 3줄 요약", "직원이 파일을 수정하지 않고 멈춘 핵심 이유와 내가 결정해야 할 항목만 3줄로 정리해 줘."],
        ["다른 대안 2가지 제안", "이 방식이 막혔으니 다른 대안 2가지를 장단점과 함께 제안해 줘."],
      ];
    }

    // 7) 일반 막힘 기본 추천
    return [
      ["원인 해결 후 재시도 (추천)", "막힌 원인을 먼저 점검하고 해결한 뒤 다시 진행해 줘."],
      ["범위 줄여서 재시도", "한 번에 바꾸지 말고 가장 핵심 부분부터 작게 나눠서 다시 해 줘: "],
      ["다른 대안 2가지 제안", "이 방식이 막혔으니 다른 대안 2가지를 장단점과 함께 제안해 줘."],
    ];
  }

  // ③ 엘빈의 요청 · 컨펌할 내용: 대표님이 무엇을 결정하고 ④번에 무엇을 적으면 좋을지 정리한다.
  function stExtractFailureDetail(j, detail, x) {
    const rawDetailReason = String((detail && detail.failure_reason) || "").trim();
    const rawJobReason = String((j && j.failureReason) || "").trim();
    const rawStopReason = String((j && j.autoStop && j.autoStop.reason) || "").trim();
    const fullReason = rawDetailReason || rawJobReason || rawStopReason;

    const arts = detail && Array.isArray(detail.artifacts) ? detail.artifacts : [];
    const lastArt = arts[arts.length - 1] || null;
    const payload = lastArt ? stParse(lastArt.fixture_payload_json) : null;
    const checks = payload && Array.isArray(payload.verification_checks) ? payload.verification_checks : [];
    const failedCheck = checks.find((c) => c && !c.passed) || null;

    let headline = "";
    let logTitle = "";
    let logBody = "";

    if (/timeout|timed out/i.test(fullReason)) {
      headline = "작업 제한 시간을 초과해 멈췄습니다. 범위가 큰 작업은 단계를 나눠서 맡기시면 훨씬 잘 통과합니다.";
      if (fullReason) {
        logTitle = "상세 오류";
        logBody = fullReason;
      }
    } else if (/worker verification gate failed:/i.test(fullReason) || failedCheck) {
      const cmd = (failedCheck && failedCheck.command) || fullReason.replace(/^.*?worker verification gate failed:\s*/i, "").trim();
      const exitCode = failedCheck && failedCheck.exit_code != null ? ` (종료 코드 ${failedCheck.exit_code})` : "";
      headline = `자동 검증 테스트를 통과하지 못해 멈췄습니다 — ${cmd}${exitCode}`;
      if (failedCheck && failedCheck.output_tail) {
        logTitle = "실패한 테스트 · 컴파일 로그";
        logBody = String(failedCheck.output_tail).trim();
      } else if (fullReason) {
        logTitle = "실패 원인 기록";
        logBody = fullReason;
      }
    } else if (/worker produced no file changes inside worktree/i.test(fullReason)) {
      headline = "직원이 파일을 수정하지 못한 채 작업을 멈췄습니다.";
      const memoMatch = fullReason.match(/직원 메모\/질문:\s*([\s\S]+)\)?$/);
      const memo = memoMatch ? memoMatch[1].replace(/\)\s*$/, "").trim() : "";
      if (memo) {
        logTitle = "직원이 남긴 메모 · 멈춘 이유";
        logBody = memo;
      } else {
        logTitle = "상세 원인";
        logBody = fullReason;
      }
    } else if (j.autoStop) {
      headline = stAutoStopKo(j.autoStop);
      if (fullReason && fullReason.length > 90) {
        logTitle = "상세 오류 기록";
        logBody = fullReason;
      }
    } else if (j.merge && j.merge.status === "needs_ceo") {
      // 작업은 끝났고 합병만 보류된 일: 왜 보류됐는지를 그대로 말해 준다.
      const dirtyFiles = j.merge.kind === "uncommitted_changes" ? stExtractDirtyHint(j.merge.reason) : "";
      headline = dirtyFiles
        ? `프로젝트 폴더의 미커밋 파일(${dirtyFiles})과 겹쳐 합치지 않았습니다. 해당 파일을 커밋하거나 정리한 뒤 [합병하기]를 눌러 주세요.`
        : ST_MERGE_KO[j.merge.kind] || ST_MERGE_KO.other;
      const mergeReason = String(j.merge.reason || "").trim();
      if (mergeReason) {
        logTitle = "합병이 보류된 이유 (원문)";
        logBody = mergeReason;
      }
    } else if (fullReason) {
      headline = fullReason.length > 160 ? `${fullReason.slice(0, 159)}…` : fullReason;
      if (fullReason.length > 160) {
        logTitle = "전체 오류 기록";
        logBody = fullReason;
      }
    } else {
      headline = (x && stBlockReason(x.fin)) || ST_RUN_STATE_KO[j.runState] || "진행 중 문제가 생겨 멈췄습니다.";
    }

    return { headline, logTitle, logBody };
  }

  function stCanAutoSuggestElvin(j) {
    if (!j || j.demo || j.pending || j.isMaster || j.consultCompleted) return false;
    if (j.cancelled || j.superseded) return false;
    if (j.status === "working" || stIsPreStage(j.autoStage) || ["queued", "waiting", "merge", "conflict_rebase"].includes(j.autoStage)) {
      return false;
    }
    return Boolean(j.runId || j.autoStop || j.stuck || j.status === "done");
  }

  function stComputeElvinBrief(j, detail, x) {
    const chief = esc(stName(ST_CHIEF));
    const cw = (detail && detail.check_weakenings) || {};
    const dg = (detail && detail.diff_guardrails) || {};
    const ir = (detail && detail.independent_review && detail.independent_review.latest) || null;
    const es =
      (detail && detail.elvin_suggestions) ||
      (st.elvinSuggestionsCache && st.elvinSuggestionsCache.get(j.id)) ||
      null;
    const weak = cw.findings || [];
    const gateHtml = detail ? stGateHtml(j, detail) : "";
    const revertErr = st.revertError && st.revertError[j.id]
      ? `<div class="st-gate"><h4>되돌리기 멈춤</h4><p>${esc(st.revertError[j.id])}</p></div>`
      : "";
    const m = j.merge && j.merge.status === "needs_ceo" ? j.merge : null;
    const isMergeWait = Boolean(m) || (j.runId && j.runState === "ready_for_human_merge");

    let tag = "안내";
    let tone = "info";
    let ask = "";
    let options = [];
    let chips = [];
    let errLogHtml = "";

    if (j.demo) {
      tag = "시연용";
      tone = "info";
      ask = "시연용 가상 작업이라 별도 컨펌이 필요하지 않습니다.";
      options = ["실제 일을 맡기시려면 5번 칸에 원하시는 지시를 적어 보내 주세요."];
      chips = [
        ["실제 작업 맡기기", "이 예시처럼 실제 프로젝트에 적용해 줘: "],
        ["조건 바꿔서 시키기", "아래 조건으로 새로 작업해 줘: "],
        ["계획부터 먼저 받기", "바로 수정하지 말고 먼저 작업 계획만 정리해서 보고해 줘."],
      ];
    } else if (isMergeWait) {
      if (m && ["conflict", "branch_moved"].includes(m.kind)) {
        tag = m.kind === "conflict" ? "충돌 · 자동 리베이스 가능" : "재작업 요청";
        tone = "warn";
        ask = m.kind === "conflict"
          ? "작업하는 사이 기준 코드(main)가 먼저 바뀌어 충돌이 났습니다. 직원이 최신 코드 기준으로 충돌을 자동 리베이스하고 테스트를 다시 통과시켜 합병할 수 있습니다."
          : "작업하는 사이 기준 코드가 바뀌어 자동 합병이 막혔습니다. 최신 코드 기준으로 다시 작업해야 합니다.";
        options = m.kind === "conflict"
          ? [
              "아래 <b>[충돌 자동 리베이스 · 재합병]</b> 버튼을 누르면 직원이 최신 코드 위로 충돌을 풀고 테스트를 다시 통과시켜 합병합니다.",
              "조건을 바꿔서 다시 시키려면 5번 칸에 적어 보내 주세요.",
            ]
          : [
              `조건 변경 없이 다시 하려면 아래 <b>[${chief}에게 새로 맡기기]</b> 버튼을 눌러 주세요.`,
              "추가로 고치고 싶은 부분이 있으면 5번 칸에 함께 적어 보내 주세요.",
            ];
        chips = [
          ["최신 코드로 다시 작업", "최신 코드 기준으로 충돌 없이 다시 작업해 줘."],
          ["조건 추가해 재작업", "최신 코드 기준으로 다시 작업해 줘. 추가 조건: "],
          ["원인·해결안만 먼저", "지금은 바로 고치지 말고 충돌 원인과 해결안만 먼저 정리해 줘."],
        ];
      } else if (m && m.kind === "post_merge_gate_failed") {
        tag = "합병 보류 · 합친 결과 검증 실패";
        tone = "warn";
        ask = "이 작업만 놓고 보면 검증을 통과했지만, 먼저 합쳐진 다른 작업과 합친 결과는 검증을 통과하지 못해서 합치지 않았습니다.";
        options = [
          "아래 <b>[최신 코드 기준 자동 재작업 · 재합병]</b> 버튼을 누르면 직원이 최신 코드 위에서 다시 맞추고 검증을 통과시켜 합병합니다.",
          `조건을 바꿔서 다시 시키려면 5번 칸에 적어 보내거나 <b>[${chief}에게 새로 맡기기]</b>를 눌러 주세요.`,
        ];
        chips = [
          ["최신 코드로 다시 작업", "최신 코드 기준으로 다시 작업해서 전체 검증을 통과시켜 줘."],
          ["실패 원인 먼저 보고", "지금은 고치지 말고, 합친 결과가 왜 검증에 실패했는지 원인만 먼저 정리해 줘."],
          ["조건 추가해 재작업", "최신 코드 기준으로 다시 작업해 줘. 추가 조건: "],
        ];
      } else if (m && m.kind === "uncommitted_changes") {
        const dirtyFiles = stExtractDirtyHint(m.reason);
        tag = "합병 보류 · 폴더 미커밋 파일 겹침";
        tone = "warn";
        ask = dirtyFiles
          ? `프로젝트 폴더에 커밋되지 않은 파일(${dirtyFiles})과 이번 작업이 겹쳐 안전을 위해 합병을 멈췄습니다.`
          : "프로젝트 폴더에 아직 커밋하지 않은 변경이 같은 파일에 있어 안전을 위해 합병을 멈췄습니다.";
        options = [
          "프로젝트 폴더의 미커밋 파일을 먼저 커밋하거나 정리한 뒤 아래 <b>[합병하기]</b> 버튼을 눌러 주세요.",
          "미커밋 파일이 덮어쓰이면 안 되므로 V2 코어는 강제로 덮어쓰지 않습니다.",
        ];
        chips = [
          ["미커밋 파일 정리 방법 안내", "지금 합병을 막고 있는 미커밋 파일들을 안전하게 커밋하거나 정리하는 방법을 쉽게 알려 줘."],
          ["충돌 없는 다른 파일만 분리", "미커밋 파일과 겹치지 않게 수정 범위를 나눠서 다시 진행해 줘."],
          ["한 번 더 검수해 줘", "반영하기 전에 빠진 예외나 위험한 부분이 없는지 한 번 더 검수해 줘."],
        ];
      } else if (cw.approval_blocked || weak.length > 0) {
        tag = "컨펌 필요 · 테스트 변경 감지";
        tone = "warn";
        ask = `기존 테스트·검사 ${weak.length}곳이 바뀌어 자동 합병을 멈춰 두었습니다. 의도한 변경인지 대표님 확인이 필요합니다.`;
        options = [
          "의도한 변경이라면 아래 확인 칸에 이유를 적고 <b>[합병하기]</b>를 눌러 주세요.",
          "기존 테스트를 유지해야 한다면 5번 칸에 테스트 복구 지시를 적어 보내 주세요.",
        ];
        chips = [
          ["테스트 원복 후 재작업", "기존 테스트를 지우거나 약하게 만들지 말고 원래대로 유지한 채 다시 수정해 줘."],
          ["변경 이유 쉽게 설명", "바꾼 테스트가 왜 꼭 바뀌어야 하는지 쉬운 말로 다시 설명해 줘."],
          ["다른 방식으로 수정", "테스트를 건드리지 않는 다른 구현 방식으로 다시 작업해 줘: "],
        ];
      } else if (ir && ir.status !== "pass") {
        tag = "컨펌 필요 · 검수 확인";
        tone = "warn";
        ask = `다른 AI 독립 검수에서 "${ST_IR_SAY[ir.status] || ir.status}" 판정이 나왔습니다. 아래 지적을 보고 그대로 합칠지, 고쳐서 다시 할지 결정해 주세요.`;
        options = [
          "지적된 내용을 고쳐야 하면 5번 칸에 수정 요청을 적어 보내 주세요.",
          "직접 보시기에 문제없다면 아래 <b>[합병하기]</b>를 눌러 바로 반영할 수 있습니다.",
        ];
        chips = [
          ["지적사항 전부 수정", "검수에서 지적된 문제를 전부 고쳐서 다시 올려 줘."],
          ["일부만 수정 요청", "이번 작업에서 아래 부분만 고쳐서 다시 올려 줘: "],
          ["핵심 위험 재점검", "수정 없이 다른 관점에서 핵심 위험만 다시 점검해서 보고해 줘."],
        ];
      } else if (m && m.kind === "other") {
        tag = "합병 보류 · 확인 필요";
        tone = "warn";
        ask = "작업은 끝났지만 프로젝트에 합치지 못했습니다. 아래 멈춘 이유를 보고 다시 합병하거나 새로 맡겨 주세요.";
        options = [
          "일시적인 문제였다면 아래 <b>[합병하기]</b> 버튼으로 다시 시도해 주세요.",
          `같은 문제로 다시 멈추면 <b>[${chief}에게 새로 맡기기]</b>를 누르거나 5번 칸에 지시를 적어 보내 주세요.`,
        ];
        chips = [
          ["멈춘 원인 쉽게 설명", "합병이 왜 멈췄는지 원인과 해결 방법을 쉬운 말로 정리해 줘."],
          ["최신 코드로 다시 작업", "최신 코드 기준으로 다시 작업해 줘."],
          ["한 번 더 검수해 줘", "반영하기 전에 빠진 예외나 위험한 부분이 없는지 한 번 더 검수해 줘."],
        ];
      } else {
        tag = "컨펌 요청 · 반영 대기";
        tone = "need";
        ask = !ir
          ? "작업과 확인 테스트가 끝났습니다. 다른 AI 독립 검수 기록은 없어 대표님 확인 후 실제 프로젝트에 반영할 차례입니다."
          : "작업·테스트·검수가 모두 통과했습니다. 실제 프로젝트에 반영(합병)해도 될까요?";
        options = [
          "이대로 반영해도 좋으면 아래 <b>[합병하기]</b> 버튼을 눌러 주세요.",
          "수정하거나 추가로 바꿀 점이 있으면 5번 칸에 적어 보내 주세요.",
        ];
        chips = [
          ["반영 후 다음 작업", "이번 결과는 좋아. 이대로 반영하고 이어서 다음 작업도 진행해 줘: "],
          ["이 부분만 수정해 줘", "방금 작업 결과에서 아래 부분만 수정해서 다시 올려 줘: "],
          ["한 번 더 검수해 줘", "반영하기 전에 빠진 예외나 위험한 부분이 없는지 한 번 더 꼼꼼히 검수해 줘."],
        ];
      }
    } else if (j.runState === "reverted") {
      tag = "되돌림 완료";
      tone = "info";
      ask = "이전 반영을 되돌려 두었습니다. 방향을 바꿔서 다시 작업할지, 이대로 종료할지 알려 주세요.";
      options = [
        "다시 시키려면 5번 칸에 보완할 조건을 적어 보내 주세요.",
        "더 할 일이 없다면 아래 <b>[확인 완료]</b>를 눌러 마무리하세요.",
      ];
      chips = [
        ["조건 보완해 재작업", "되돌린 작업을 아래 조건을 보완해서 다시 진행해 줘: "],
        ["범위 줄여서 다시", "한 번에 다 바꾸지 말고 가장 안전한 핵심 1가지만 먼저 다시 해 줘."],
        ["원인·대안 먼저 보고", "왜 문제가 생겼는지 원인과 대안만 먼저 정리해서 보고해 줘."],
      ];
    } else if (j.consultCompleted) {
      tag = "기획 · 보고 완료";
      tone = "ok";
      ask = "엘빈이 요청하신 내용을 확인해 정리했습니다. 파일은 수정하지 않았으니 아래 추천 선택지(입력창에서 Tab 순환)나 의견 칸으로 다음 방향을 알려 주세요.";
      options = [
        "입력창에서 <b>Tab</b> 키를 눌러 추천 선택지(1 → 2 → 3 → 1)를 순환하거나 클릭해서 바로 고를 수 있습니다.",
        "내용 확인만 끝나면 아래 <b>[확인 완료]</b>를 눌러 확인 대기에서 내려 주세요.",
      ];
      chips = stParseConsultReportAndChoices(j.consultReport || "").choices;
    } else if ((j.merge && j.merge.status === "merged") || j.runState === "merged" || j.status === "done") {
      tag = "완료 보고 · 확인 대기";
      tone = "ok";
      ask = "요청하신 작업이 완료되어 반영까지 끝났습니다. 결과를 확인하신 뒤 마무리하거나 후속 지시를 내려 주세요.";
      options = [
        "결과가 만족스러우면 아래 <b>[확인 완료]</b>를 눌러 확인 대기에서 내려 주세요.",
        "추가 수정이나 다음 단계 작업이 필요하면 5번 칸에 적어 보내 주세요.",
        "반영을 취소해야 하면 아래 <b>[되돌리기]</b>로 안전하게 원복할 수 있습니다.",
      ];
      chips = [
        ["이어서 다음 작업", "완료된 결과에서 이어서 다음 작업도 진행해 줘: "],
        ["불편한 점 수정 요청", "확인해 보니 아래 부분이 아쉬워. 이렇게 고쳐 줘: "],
        ["놓친 예외·위험 재점검", "방금 반영된 부분에 놓친 예외나 부작용이 없는지 한 번 더 점검해 줘."],
      ];
    } else if (j.stuck || j.autoStop) {
      tag = "막힘 · 대표님 판단 필요";
      tone = "warn";
      const fd = stExtractFailureDetail(j, detail, x);
      ask = `진행이 멈춘 이유: ${fd.headline}`;
      if (fd.logBody && !detail) {
        errLogHtml = `<div class="st-err-box"><div class="st-err-box-head">${esc(fd.logTitle || "상세 실패 로그")}</div><pre class="st-err-log">${esc(fd.logBody)}</pre></div>`;
      }
      options = [
        `일시적인 오류라면 아래 재시도 버튼(<b>[${chief}에게 다시 보내기]</b> 또는 <b>[새로 맡기기]</b>)을 눌러 주세요.`,
        "입력창에서 <b>Tab</b> 키를 눌러 추천 문구(1 → 2 → 3 → 1)를 순환하거나 새 방향을 적어 보내 주세요.",
      ];
      chips = [];
    } else if (j.status === "working" || stIsPreStage(j.autoStage) || ["queued", "waiting", "merge"].includes(j.autoStage)) {
      tag = "진행 중";
      tone = "info";
      ask = "지금 자동으로 진행 중이라 당장 승인하실 내용은 없습니다. 끝나면 컨펌할 내용을 정리해서 올려 드리겠습니다.";
      options = [
        "진행 방향을 바꾸거나 빠뜨린 조건이 있을 때만 5번 칸에 추가 의견을 적어 주세요.",
      ];
      chips = [
        ["추가 조건 반영해 줘", "진행 중인 작업에 이 조건도 꼭 반영해 줘: "],
        ["중간 결과 먼저 보고", "다 끝내기 전에 중간 진행 상황과 바꿀 방향을 먼저 요약해 줘."],
        ["방향 바꿔서 진행", "지금 방향 말고 아래 방향으로 바꿔서 진행해 줘: "],
      ];
    } else {
      tag = "시작 대기";
      tone = "info";
      ask = "지시가 접수되어 차례를 기다리고 있습니다. 빠뜨린 참고 자료나 조건이 있으면 지금 5번 칸에 덧붙여 주세요.";
      options = [
        "별도 추가 사항이 없다면 기다려 주시면 자동으로 작업이 시작됩니다.",
      ];
      chips = [
        ["참고사항 추가하기", "아까 시킨 일에 참고사항을 추가할게: "],
        ["계획부터 먼저 컨펌", "바로 코드 고치지 말고 먼저 작업 계획을 내 컨펌받고 진행해 줘."],
        ["우선순위 높여 진행", "이 작업을 가장 먼저 처리해서 결과 보고해 줘."],
      ];
    }

    let hasAiReplies = false;
    let aiSourceLabel = "";
    const applyAiPayload = (payloadObj, sourceLabel) => {
      if (!payloadObj) return false;
      let applied = false;
      if (typeof payloadObj.ceo_request_ko === "string" && payloadObj.ceo_request_ko.trim()) {
        ask = payloadObj.ceo_request_ko.trim();
        applied = true;
      }
      if (Array.isArray(payloadObj.suggested_replies) && payloadObj.suggested_replies.length) {
        const aiChips = payloadObj.suggested_replies
          .filter((r) => r && typeof r.label === "string" && typeof (r.text || r.prompt) === "string" && r.label.trim() && String(r.text || r.prompt).trim())
          .slice(0, 3)
          .map((r) => [r.label.trim(), String(r.text || r.prompt).trim()]);
        if (aiChips.length) {
          applied = true;
          const seen = new Set(aiChips.map(([l]) => l));
          const merged = aiChips.slice();
          for (const fb of chips) {
            if (merged.length >= 3) break;
            if (!seen.has(fb[0])) {
              merged.push(fb);
              seen.add(fb[0]);
            }
          }
          chips = merged;
        }
      }
      if (applied) {
        hasAiReplies = true;
        aiSourceLabel = sourceLabel;
      }
      return applied;
    };

    if (!j.demo) {
      const usedElvin = applyAiPayload(es, "엘빈 맞춤 추천");
      if (!usedElvin) {
        applyAiPayload(ir, "실제 작업 내용 기반");
      }
    }
    if (!hasAiReplies && !chips.length && stIsRealStuck(j)) {
      chips = stBuildStuckRecommendationChips(j, detail, x);
    }

    return {
      tag,
      tone,
      ask,
      options,
      chips,
      errLogHtml,
      revertErr,
      gateHtml,
      hasAiReplies,
      aiSourceLabel,
      canRefresh: stCanAutoSuggestElvin(j),
      loadingSuggestions: Boolean(st.elvinSuggestionsLoading && st.elvinSuggestionsLoading.has(j.id)),
    };
  }

  function stElvinBriefHtml(j, detail, x, opts = {}) {
    const b = stComputeElvinBrief(j, detail, x);
    const showInlineChips = Boolean(opts && opts.inlineChips);
    const chipHtml = showInlineChips && b.chips.length
      ? `<div class="st-quick-row">${b.chips.slice(0, 4).map(([label, fill, kind], idx) => {
          const isStudy = kind === "study";
          const hasSaved = isStudy && j && st.studyCache && (st.studyCache.get(j.id) || []).length > 0;
          const lblText = isStudy && hasSaved ? "원리 3분 공부 열기" : label;
          return `<button type="button" class="st-quick-chip${isStudy ? " st-quick-chip-study" : ""}" data-st="${isStudy ? "toggle-study" : "quick-opinion"}" data-key="${idx + 1}" data-fill="${esc(fill)}"><kbd class="st-chip-key">${idx + 1}</kbd><span>${esc(lblText)}</span></button>`;
        }).join("")}</div>`
      : "";
    const srcBadge = b.loadingSuggestions
      ? `<span class="st-elvin-src is-loading">엘빈 맞춤 추천 정리 중...</span>`
      : b.hasAiReplies
        ? `<span class="st-elvin-src">${esc(b.aiSourceLabel || "엘빈 맞춤 추천")}</span>`
        : "";
    const refreshBtn = b.canRefresh && !b.loadingSuggestions
      ? `<button type="button" class="st-elvin-refresh" data-st="refresh-elvin-suggestions" data-job="${esc(j.id)}" title="엘빈이 실제 작업 내용을 다시 보고 맞춤 추천 멘트 3개를 새로 만듭니다">다시 추천</button>`
      : "";

    return `<div class="st-elvin-brief st-elvin-${b.tone}">
      <div class="st-elvin-head"><span class="st-elvin-tag">${esc(b.tag)}</span>${srcBadge}${refreshBtn}</div>
      <p class="st-elvin-ask">${esc(b.ask)}</p>
      ${b.errLogHtml}${b.revertErr}${b.gateHtml}
      ${b.options.length ? `<ul class="st-elvin-opts">${b.options.map((o) => `<li>${o}</li>`).join("")}</ul>` : ""}
      ${chipHtml}
    </div>`;
  }

  async function stEnsureElvinSuggestions(j, detailObj, x, forceRefresh = false) {
    if (!j || !stCanAutoSuggestElvin(j)) return;
    if (!st.elvinSuggestionsCache) st.elvinSuggestionsCache = new Map();
    if (!st.elvinSuggestionsLoading) st.elvinSuggestionsLoading = new Set();
    if (!st.elvinSuggestionsAttempted) st.elvinSuggestionsAttempted = new Set();
    if (st.elvinSuggestionsLoading.has(j.id)) return;
    if (!forceRefresh && (st.elvinSuggestionsCache.has(j.id) || st.elvinSuggestionsAttempted.has(j.id))) return;

    st.elvinSuggestionsLoading.add(j.id);
    st.elvinSuggestionsAttempted.add(j.id);
    const redraw = (curDetail) => {
      if (st.openJobId !== j.id) return;
      const elvinHost = document.getElementById("stModalElvin");
      if (elvinHost) elvinHost.innerHTML = stElvinBriefHtml(j, curDetail, x);
      const chipHost = document.getElementById("stModalConsultChips");
      if (chipHost && !j.isMaster && !j.consultCompleted) {
        const nextBrief = stComputeElvinBrief(j, curDetail, x);
        if (nextBrief.chips.length) chipHost.innerHTML = stRenderConsultChipsHtml(nextBrief.chips, j.id);
      }
    };
    redraw(detailObj);
    try {
      const res = await api(`/api/v1/tasks/${stEnc(j.id)}/elvin-suggestions`, {
        method: "POST",
        body: JSON.stringify({ refresh: Boolean(forceRefresh) }),
      });
      if (res && res.suggestions) {
        st.elvinSuggestionsCache.set(j.id, res.suggestions);
        if (detailObj) detailObj.elvin_suggestions = res.suggestions;
        if (forceRefresh) showToast("엘빈이 실제 작업 내용 기준으로 맞춤 추천 멘트를 새로 정리했습니다.");
      } else if (forceRefresh) {
        showToast("지금은 기본 추천 멘트를 유지했습니다. 잠시 후 다시 시도해 주세요.");
      }
    } catch (err) {
      if (forceRefresh) showToast(err.message || "맞춤 추천 멘트를 만들지 못했습니다.", true);
    } finally {
      st.elvinSuggestionsLoading.delete(j.id);
      redraw(detailObj);
    }
  }

  // ② 원탁 회의 · 의사결정 (엘빈 · 리바이 · 한지) 렌더링 도우미
  function stDecisionMeta(raw) {
    const k = String(raw || "").toLowerCase();
    const label = ST_DECISION_SAY[k] || raw || "미정";
    if (k === "proceed") return { label, tone: "ok" };
    if (k === "revise") return { label, tone: "warn" };
    if (k === "ask_user") return { label, tone: "need" };
    if (k === "block" || k === "stop" || k === "reject") return { label, tone: "stop" };
    return { label, tone: "info" };
  }

  function stCouncilActorInfo(actor) {
    const raw = String(actor || "").toLowerCase();
    if (raw === "elvin") return { empId: "elvin", name: stName("elvin"), role: "1차 판단", shortRole: "1차", order: 1 };
    if (raw === "levi") return { empId: "levi", name: stName("levi"), role: "독립 검토", shortRole: "독립 검토", order: 2 };
    if (raw === "hange") return { empId: "hange", name: stName("hange"), role: "중재 의견", shortRole: "중재", order: 3 };
    if (raw === "elvin_final") return { empId: "elvin", name: stName("elvin"), role: "최종 결정", shortRole: "최종", order: 4 };
    const base = raw.replace(/_final$/, "");
    return { empId: base || ST_CHIEF, name: stName(base || actor), role: /_final$/.test(raw) ? "최종 결정" : "참여 의견", shortRole: "의견", order: 5 };
  }

  function stCouncilModelLabel(body, attempt) {
    const prov = (body && body.provider_id) || (attempt && attempt.provider_id) || "";
    const mod = (body && body.requested_model_id) || (attempt && attempt.requested_model_id) || "";
    if (!prov && !mod) return "";
    const shortMod = mod ? stModelShortLabel(prov, mod) : "";
    const provKo = ST_PROVIDER_KO[prov] || prov;
    if (shortMod && provKo && shortMod.toLowerCase() !== provKo.toLowerCase()) return `${provKo} · ${shortMod}`;
    return shortMod || provKo;
  }

  function stHumanizeCouncilText(raw) {
    return String(raw || "")
      .replace(/\bproposal_a\b/gi, "첫 번째 의견")
      .replace(/\bproposal_b\b/gi, "두 번째 의견");
  }

  function stCouncilPreviewHtml(body) {
    const scope = (body && body.scope) || {};
    const include = Array.isArray(scope) ? scope : (scope.include || []);
    const exclude = Array.isArray(scope) ? [] : (scope.exclude || []);
    const steps = (body && body.plan_steps) || [];
    const risks = (body && body.risks) || [];
    const conflicts = (body && body.conflicts) || [];
    const acc = (body && (body.acceptance || body.acceptance_checks)) || [];
    const parts = [];

    const summaryText = body && (body.short_rationale || body.ceo_summary_ko);
    if (summaryText) {
      parts.push(
        `<div class="st-council-ceo-box"><div class="st-council-ceo-head">대표님용 쉬운 요약</div><p class="st-council-say">${stRich(stHumanizeCouncilText(summaryText))}</p></div>`
      );
    } else {
      // 구버전 기록(short_rationale 없음)일 때만 기존 불릿 요약을 폴백으로 표시
      const pts = [];
      const mainList = include.length ? include : steps;
      if (mainList.length) {
        const head = stHumanizeCouncilText(mainList[0] || "");
        const extra = mainList.length > 1 ? ` <span class="st-council-more">외 ${mainList.length - 1}건</span>` : "";
        pts.push(`<li><b>핵심 방향</b> ${stRich(head)}${extra}</li>`);
      }
      if (conflicts.length) {
        const c0 = conflicts[0];
        const cText = stHumanizeCouncilText(
          typeof c0 === "string" ? c0 : (c0 && (c0.summary || c0.statement || c0.field)) || ""
        );
        if (cText) {
          const extra = conflicts.length > 1 ? ` <span class="st-council-more">외 ${conflicts.length - 1}건</span>` : "";
          pts.push(`<li><b>갈린 쟁점</b> ${stRich(cText)}${extra}</li>`);
        }
      }
      if (risks.length) {
        const sevRank = { critical: 4, high: 3, medium: 2, low: 1 };
        const topRisk = risks.slice().sort((a, b) => (sevRank[b && b.severity] || 0) - (sevRank[a && a.severity] || 0))[0];
        const rText = stHumanizeCouncilText(
          typeof topRisk === "string" ? topRisk : (topRisk && (topRisk.statement || topRisk.code || topRisk.id)) || ""
        );
        const rSev = typeof topRisk === "object" && topRisk && ST_LEVEL_KO[topRisk.severity]
          ? `<i class="st-sev st-sev-${esc(topRisk.severity)}">위험도 ${ST_LEVEL_KO[topRisk.severity]}</i> `
          : "";
        if (rText) {
          const extra = risks.length > 1 ? ` <span class="st-council-more">외 ${risks.length - 1}건</span>` : "";
          pts.push(`<li><b>주요 위험</b> ${rSev}${stRich(rText)}${extra}</li>`);
        }
      } else if (exclude.length) {
        const extra = exclude.length > 1 ? ` <span class="st-council-more">외 ${exclude.length - 1}건</span>` : "";
        pts.push(`<li><b>제외 범위</b> ${stRich(stHumanizeCouncilText(exclude[0]))}${extra}</li>`);
      }
      if (pts.length) parts.push(`<ul class="st-council-pts">${pts.join("")}</ul>`);
    }

    const counts = [];
    if (include.length) counts.push(`범위 ${include.length}`);
    if (exclude.length) counts.push(`제외 ${exclude.length}`);
    if (risks.length) counts.push(`위험 ${risks.length}`);
    if (conflicts.length) counts.push(`쟁점 ${conflicts.length}`);
    if (acc.length) counts.push(`완료 기준 ${acc.length}`);
    const foldMeta = counts.length ? ` <i>${counts.join(" · ")}</i>` : "";
    parts.push(stFold(`개발 상세 · 전체 의견 보기${foldMeta}`, stPlanHtml(body || {})));
    return parts.join("");
  }

  function stCouncilPendingHtml(j) {
    if (j.demo) {
      return { note: "시연용", html: `<p class="st-hint">시연용 가상 작업이라 실제 원탁 회의 기록이 없습니다.</p>` };
    }
    if (j.pending) {
      return {
        note: "접수·분류 중",
        html: `<div class="st-council-empty"><p>${esc(stJosa(stName(ST_CHIEF), "이", "가"))} 요청을 읽고 담당 프로젝트와 전문 대원을 배정 중입니다. 접수가 끝나면 엘빈의 판단과 진행 기록이 자동으로 채워집니다.</p></div>`,
      };
    }
    if (j.autoStage === "council") {
      const flow = `
        <ol class="st-council-flow" aria-label="원탁 회의 진행 순서">
          <li class="st-cflow-step is-active"><b>${esc(stName("elvin"))}</b><span>독립 검토 중</span></li>
          <li class="st-cflow-arrow" aria-hidden="true">→</li>
          <li class="st-cflow-step is-active"><b>${esc(stName("levi"))}</b><span>독립 검토 중</span></li>
          <li class="st-cflow-arrow" aria-hidden="true">→</li>
          <li class="st-cflow-step is-pending"><b>${esc(stName("hange"))}</b><span>불일치 시 중재</span></li>
        </ol>`;
      return {
        note: "회의 중",
        html: `<div class="st-council-summary st-council-tone-info">${flow}<p class="st-council-lead">원탁 회의가 진행 중입니다. ${esc(stName("elvin"))}과 ${esc(stName("levi"))}가 서로의 의견을 보지 않고 각자 판단하며, 의견이 갈리면 ${esc(stName("hange"))}가 중재합니다.</p></div>`,
      };
    }
    const solo = stSoloStagePendingHtml(j);
    if (solo) return solo;
    return { note: "불러오는 중", html: `<p class="st-hint">엘빈의 판단·회의 기록을 불러오는 중입니다...</p>` };
  }

  // 회의가 아닌 코딩 전 단계(엘빈 혼자 하는 준비·검토·자문·지시서)에서 ②칸에 보여 줄 안내.
  function stSoloStagePendingHtml(j) {
    const elvin = esc(stJosa(stName("elvin"), "이", "가"));
    const box = (note, text) => ({ note, html: `<div class="st-council-empty"><p>${text}</p></div>` });
    if (j.autoStage === "prepare") {
      return box("준비 중", `${elvin} 일을 잡고 시작 준비(사전 점검·작업 도면)를 마친 뒤 바로 담당 직원에게 넘기고 있습니다.`);
    }
    if (j.autoStage === "consult") {
      return box("엘빈 검토 중", `${elvin} 프로젝트를 읽기 전용으로 살펴보며 혼자 답을 정리하고 있습니다.`);
    }
    if (j.autoStage === "advisory") {
      return box("자문 중", `[자문]을 붙인 일이라 ${esc(stName("levi"))}·${esc(stName("hange"))}의 의견을 받아 ${elvin} 정리하고 있습니다. 정식 회의는 아니며, 자문이 실패해도 작업은 그대로 시작됩니다.`);
    }
    if (j.autoStage === "briefing") {
      return box("작업 지시서 작성 중", `${elvin} 관련 코드를 먼저 살펴보고 담당 직원에게 줄 작업 지시서를 쓰고 있습니다. 이 일에는 회의가 열리지 않습니다.`);
    }
    return null;
  }

  function stSplitBriefingForCeo(rawText) {
    const src = String(rawText || "").trim();
    if (!src) return { ceoKo: "", techPrompt: "" };
    const m = src.match(/\[\[V2_CEO_SUMMARY_START\]\]([\s\S]*?)\[\[V2_CEO_SUMMARY_END\]\]/);
    if (m) {
      const ceoKo = m[1].trim();
      const techPrompt = src.replace(m[0], "").trim();
      return { ceoKo, techPrompt };
    }
    const koChars = (src.match(/[가-힣]/g) || []).length;
    const latinChars = (src.match(/[A-Za-z]/g) || []).length;
    const looksTechnicalOrLong = src.length > 260 || latinChars > koChars || /^#\s*Execution Prompt/i.test(src);
    if (looksTechnicalOrLong) {
      return { ceoKo: "", techPrompt: src };
    }
    return { ceoKo: src, techPrompt: "" };
  }

  function stCouncilSectionHtml(j, session) {
    if (j.demo) return stCouncilPendingHtml(j);
    if (!session) {
      if (j.autoStage === "council") return stCouncilPendingHtml(j);
      const soloPending = stSoloStagePendingHtml(j);
      if (soloPending) return soloPending;
      if (j.autoStage === "queued" || (!j.runId && !j.stuck && j.status !== "done")) {
        return {
          note: "시작 전",
          html: `<div class="st-council-empty"><p>아직 시작 전입니다. ${esc(stJosa(stName("elvin"), "이", "가"))} 일을 잡으면 도면을 정리해 바로 담당 직원에게 맡깁니다.</p></div>`,
        };
      }
      return {
        note: "기록 없음",
        html: `<div class="st-council-empty"><p>이 작업에는 저장된 지휘 판단 기록이 없습니다.</p></div>`,
      };
    }

    const fin = stParse(session.final_decision_json);
    const plan = fin.packet || fin.opinion || null;
    const decision = fin.decision || fin.verdict || (plan && (plan.decision || plan.verdict)) || "";
    const dMeta = stDecisionMeta(decision);
    const attempts = Array.isArray(session.attempts) ? session.attempts : [];
    const findAttempt = (actor) => attempts.find((a) => a && a.actor === actor) || null;

    // 엘빈 단독 실행 / 단독 작업 지시서 모드
    if (session.mode === "elvin_solo" || fin.mode === "elvin_solo") {
      const hasBriefing = Boolean(fin.briefing && String(fin.briefing).trim());
      if (hasBriefing) {
        const split = stSplitBriefingForCeo(fin.briefing);
        const emp = stEmp(j.employeeId);
        const empName = emp ? stShortName(emp) : "담당 직원";
        const ceoBlock = split.ceoKo
          ? `<div class="st-council-ceo-box"><div class="st-council-ceo-head">대표님용 쉬운 요약</div><div class="st-council-say">${stRich(split.ceoKo)}</div></div>`
          : `<p class="st-council-lead">${esc(stJosa(stName("elvin"), "이", "가"))} 관련 코드를 먼저 점검한 뒤, <b>${esc(empName)}</b> AI가 바로 실행할 수 있도록 작업 지시서를 작성해 전달했습니다.</p>`;
        const techFold = split.techPrompt
          ? stFold("직원 AI에게 넘긴 상세 프롬프트 보기 <i>개발자용 원문</i>", `<div class="st-council-say">${stRich(split.techPrompt)}</div>`)
          : "";
        return {
          note: `${stName("elvin")} 실행 지시 요약`,
          html: `<div class="st-council-summary st-council-tone-${dMeta.tone}">
            <div class="st-council-solo-head">
              ${stAvatar("elvin", 34, 26, "st-council-av")}
              <div><b>${esc(stName("elvin"))} 판단 요약</b><span class="st-crole">사전 코드 점검 완료 · ${esc(empName)}에게 전달</span></div>
              <span class="st-cbadge st-cbadge-${dMeta.tone}">${esc(dMeta.label)}</span>
            </div>
            ${ceoBlock}
            ${techFold}
          </div>`,
        };
      }
      // 원장에 영어로 남는 기본 사유 문장(옛 문장 포함)은 아래 한국어 안내와 같은 말이라 다시 보여 주지 않는다.
      const stockRationale = /^(CEO requested Elvin solo execution directly without Levi\/Hange council\.|Elvin approved this task alone and handed it straight to the assigned employee)/.test(String(fin.rationale || "").trim());
      const rationale = fin.rationale && !stockRationale ? `<p class="st-council-say">${stRich(fin.rationale)}</p>` : "";
      return {
        note: `${stName("elvin")} 단독 결정`,
        html: `<div class="st-council-summary st-council-tone-${dMeta.tone}">
          <div class="st-council-solo-head">
            ${stAvatar("elvin", 34, 26, "st-council-av")}
            <div><b>${esc(stName("elvin"))} 단독 결정</b><span class="st-crole">1인 총괄 직행</span></div>
            <span class="st-cbadge st-cbadge-${dMeta.tone}">${esc(dMeta.label)}</span>
          </div>
          <p class="st-council-lead">이 일은 ${esc(stJosa(stName("elvin"), "이", "가"))} 1인 총괄로 승인해 담당 전문 직원에게 바로 맡겼습니다.</p>
          ${rationale}
        </div>`,
      };
    }

    const allOps = (session.opinions || [])
      .map((o) => ({ actor: String(o.actor || "").toLowerCase(), rawActor: o.actor, info: stCouncilActorInfo(o.actor), body: stParse(o.opinion_json) }))
      .sort((a, b) => a.info.order - b.info.order);
    const byActor = {};
    allOps.forEach((o) => { byActor[o.actor] = o; });
    const hangeCalled = Boolean(session.hange_called || byActor.hange);

    const buildOpCard = (info, body, actorKey, isFinalOverride) => {
      const dm = stDecisionMeta(body.decision || body.verdict);
      const conf = ST_LEVEL_KO[body.confidence] ? `확신 ${ST_LEVEL_KO[body.confidence]}` : "";
      const ai = stCouncilModelLabel(body, findAttempt(actorKey));
      const isFinal = Boolean(isFinalOverride || actorKey === "elvin_final");
      return `<article class="st-council-card${isFinal ? " is-final" : ""}">
        <header class="st-council-card-head">
          ${stAvatar(info.empId, 34, 26, "st-council-av")}
          <div class="st-council-who">
            <strong>${esc(info.name)}</strong>
            <span class="st-crole">${esc(info.role)}</span>
          </div>
          <div class="st-council-badges">
            <span class="st-cbadge st-cbadge-${dm.tone}">${esc(dm.label)}</span>
            ${conf ? `<span class="st-cmeta">${esc(conf)}</span>` : ""}
            ${ai ? `<span class="st-cmeta st-cmodel">${esc(ai)}</span>` : ""}
          </div>
        </header>
        <div class="st-council-card-body">${stCouncilPreviewHtml(body)}</div>
      </article>`;
    };

    const buildErrCard = (actorKey) => {
      const info = stCouncilActorInfo(actorKey);
      const at = (fin.provider_attempts || []).find((a) => a.actor === actorKey) || findAttempt(actorKey);
      const ai = stCouncilModelLabel(null, at);
      return `<article class="st-council-card is-error">
        <header class="st-council-card-head">
          ${stAvatar(info.empId, 34, 26, "st-council-av")}
          <div class="st-council-who">
            <strong>${esc(info.name)}</strong>
            <span class="st-crole">${esc(info.role)}</span>
          </div>
          <div class="st-council-badges">
            <span class="st-cbadge st-cbadge-stop">응답 멈춤</span>
            ${ai ? `<span class="st-cmeta st-cmodel">${esc(ai)}</span>` : ""}
          </div>
        </header>
        <div class="st-council-card-body"><p class="st-council-say">${esc(stBlockReason(fin))}</p></div>
      </article>`;
    };

    // 1) 단계별 탭 목록 구성 (각 단계를 누르면 아래 1개 카드가 전환됨 · 기본값은 엘빈 최종)
    const steps = [];
    const elvinOp = byActor.elvin;
    const leviOp = byActor.levi;
    const hangeOp = byActor.hange;
    const finalOp = byActor.elvin_final;
    const blockedActor = String(fin.blocked_actor || "").toLowerCase();

    if (elvinOp) {
      const m = stDecisionMeta(elvinOp.body.decision || elvinOp.body.verdict);
      steps.push({ key: "elvin", title: stName("elvin"), badge: m.label, tone: m.tone, cardHtml: buildOpCard(elvinOp.info, elvinOp.body, "elvin", false) });
    } else if (fin.error_type && blockedActor === "elvin") {
      steps.push({ key: "elvin", title: stName("elvin"), badge: "응답 멈춤", tone: "stop", cardHtml: buildErrCard("elvin") });
    }

    if (leviOp) {
      const m = stDecisionMeta(leviOp.body.decision || leviOp.body.verdict);
      steps.push({ key: "levi", title: stName("levi"), badge: m.label, tone: m.tone, cardHtml: buildOpCard(leviOp.info, leviOp.body, "levi", false) });
    } else if (fin.error_type && blockedActor === "levi") {
      steps.push({ key: "levi", title: stName("levi"), badge: "응답 멈춤", tone: "stop", cardHtml: buildErrCard("levi") });
    }

    if (hangeCalled || blockedActor === "hange") {
      if (hangeOp) {
        const m = stDecisionMeta(hangeOp.body.decision || hangeOp.body.verdict);
        steps.push({ key: "hange", title: `${stName("hange")} 중재`, badge: m.label, tone: m.tone, cardHtml: buildOpCard(hangeOp.info, hangeOp.body, "hange", false) });
      } else if (fin.error_type && blockedActor === "hange") {
        steps.push({ key: "hange", title: `${stName("hange")} 중재`, badge: "응답 멈춤", tone: "stop", cardHtml: buildErrCard("hange") });
      }
    }

    // 추가 비표준 참여자가 있으면 중간에 포함
    allOps.forEach((o) => {
      if (!["elvin", "levi", "hange", "elvin_final"].includes(o.actor)) {
        const m = stDecisionMeta(o.body.decision || o.body.verdict);
        steps.push({ key: o.actor, title: o.info.name, badge: m.label, tone: m.tone, cardHtml: buildOpCard(o.info, o.body, o.actor, false) });
      }
    });

    if (finalOp) {
      const m = stDecisionMeta(finalOp.body.decision || finalOp.body.verdict);
      steps.push({ key: "elvin_final", title: `${stName("elvin")} 최종`, badge: m.label, tone: m.tone, cardHtml: buildOpCard(finalOp.info, finalOp.body, "elvin_final", true) });
    } else if (fin.error_type && blockedActor === "elvin_final") {
      steps.push({ key: "elvin_final", title: `${stName("elvin")} 최종`, badge: "응답 멈춤", tone: "stop", cardHtml: buildErrCard("elvin_final") });
    } else if (!fin.error_type && decision && (plan || (elvinOp && leviOp))) {
      const finalBody = plan || (elvinOp && elvinOp.body) || {};
      const finalInfo = { empId: ST_CHIEF, name: stName(fin.actor || ST_CHIEF), role: hangeCalled ? "최종 결정" : "최종 합의", order: 4 };
      const finalTitle = hangeCalled ? `${stName("elvin")} 최종` : `${stName("elvin")} 최종`;
      steps.push({ key: "elvin_final", title: finalTitle, badge: dMeta.label, tone: dMeta.tone, cardHtml: buildOpCard(finalInfo, finalBody, "elvin", true) });
    }

    // 기본 선택 단계: 엘빈 최종(elvin_final) 우선, 없으면 마지막 단계(오류 시 멈춘 단계)
    const defaultKey = steps.some((s) => s.key === "elvin_final")
      ? "elvin_final"
      : (steps.length ? steps[steps.length - 1].key : "");

    const flowTabsHtml = steps.length
      ? `<div class="st-council-flow" role="tablist" aria-label="원탁 회의 의사결정 단계">${steps.map((s, idx) => {
          const sel = s.key === defaultKey;
          const tabId = `stCtab-${s.key}`;
          const arrow = idx > 0 ? `<span class="st-cflow-arrow" aria-hidden="true">→</span>` : "";
          return `${arrow}<button type="button" role="tab" id="${esc(tabId)}" class="st-cflow-step st-cflow-${s.tone}" data-st="council-tab" data-step="${esc(s.key)}" aria-selected="${sel}" tabindex="${sel ? "0" : "-1"}"><b>${esc(s.title)}</b><span>${esc(s.badge)}</span></button>`;
        }).join("")}</div>`
      : "";

    // 2) 상단 한 줄 결론
    let note = "엘빈 · 리바이 · 한지";
    let sumTone = dMeta.tone;
    let leadHtml = "";
    if (fin.error_type) {
      note = "회의 멈춤";
      sumTone = "stop";
      leadHtml = `<p class="st-council-lead">${esc(stBlockReason(fin))}</p>` +
        (fin.reason ? `<p class="st-fine">기록된 오류 원문: ${esc(String(fin.reason).slice(0, 320))}</p>` : "");
    } else if (decision) {
      const sure = plan && ST_LEVEL_KO[plan.confidence] ? ` (확신도: ${ST_LEVEL_KO[plan.confidence]})` : "";
      if (hangeCalled) {
        note = `${stName("hange")} 중재 · ${dMeta.label}`;
        leadHtml = `<p class="st-council-lead">${esc(stName("elvin"))}과 ${esc(stName("levi"))}의 의견이 갈려 ${esc(stJosa(stName("hange"), "이", "가"))} 중재했고, ${esc(stJosa(stName(fin.actor || ST_CHIEF), "이", "가"))} 최종적으로 <b>${esc(dMeta.label)}</b>으로 결정했습니다.${esc(sure)}</p>`;
      } else if (elvinOp && leviOp) {
        note = `엘빈 · 리바이 합의`;
        leadHtml = `<p class="st-council-lead">${esc(stName("elvin"))}과 ${esc(stName("levi"))}가 독립적으로 검토해 의견이 일치했고, <b>${esc(dMeta.label)}</b>으로 확정했습니다.${esc(sure)}</p>`;
      } else {
        note = `최종 · ${dMeta.label}`;
        leadHtml = `<p class="st-council-lead">회의에서 ${esc(stName(fin.actor || ST_CHIEF))}의 결정은 <b>${esc(dMeta.label)}</b>이었습니다.${esc(sure)}</p>`;
      }
    } else {
      note = "회의 기록";
      sumTone = "info";
      leadHtml = `<p class="st-council-lead">저장된 원탁 회의 의견을 아래에서 확인할 수 있습니다.</p>`;
    }

    const tipHtml = steps.length > 1
      ? `<p class="st-council-tip">위 단계 버튼을 누르면 해당 참여자의 의견으로 바뀝니다.</p>`
      : "";

    const summaryHtml = `<div class="st-council-summary st-council-tone-${sumTone}">
      ${flowTabsHtml}
      ${leadHtml}
      ${tipHtml}
    </div>`;

    // 3) 선택된 1개 의견 카드만 표시 (나머지는 hidden="until-found"로 숨겨 전환·Ctrl+F 모두 지원)
    const panelsHtml = steps.length
      ? `<div class="st-council-panels">${steps.map((s) => {
          const sel = s.key === defaultKey;
          const tabId = `stCtab-${s.key}`;
          return `<div class="st-council-panel" role="tabpanel" aria-labelledby="${esc(tabId)}" data-step="${esc(s.key)}"${sel ? "" : ` hidden="until-found"`}>${s.cardHtml}</div>`;
        }).join("")}</div>`
      : "";

    const serialized = JSON.stringify(allOps.map((o) => o.body)) + (plan ? JSON.stringify(plan) : "");
    const engNote = /[A-Za-z]{8,}\s+[A-Za-z]{4,}/.test(serialized)
      ? `<p class="st-fine">일부 회의 원문에 AI가 작성한 영어가 섞여 있을 수 있습니다.</p>`
      : "";

    return {
      note,
      html: `${summaryHtml}${panelsHtml}${engNote}`,
    };
  }

  function stSelectCouncilTab(tabEl, focusTab) {
    if (!tabEl) return;
    const host = tabEl.closest("#stModalCouncil");
    if (!host) return;
    const step = tabEl.dataset.step;
    if (!step) return;
    host.querySelectorAll('[role="tab"][data-st="council-tab"]').forEach((btn) => {
      const active = btn.dataset.step === step;
      btn.setAttribute("aria-selected", String(active));
      btn.tabIndex = active ? 0 : -1;
    });
    host.querySelectorAll('.st-council-panel[role="tabpanel"]').forEach((panel) => {
      if (panel.dataset.step === step) {
        panel.hidden = false;
      } else {
        panel.hidden = "until-found";
      }
    });
    if (focusTab) tabEl.focus();
    try {
      tabEl.scrollIntoView({ block: "nearest", inline: "nearest", container: "nearest" });
    } catch (_) {
      tabEl.scrollIntoView({ block: "nearest", inline: "nearest" });
    }
  }

  const ST_STUDY_CHIP_LABEL = "원리 3분 공부하기";
  const ST_STUDY_CHIP_PROMPT =
    "[코드 수정 없이 공부 전용] 방금 작업의 ① 데이터·코드 중간 흐름(어디서 들어와 어디서 바뀌었는지)을 12살한테 설명하듯 단계별로 보여주고, ② 비개발자 대표로서 꼭 알아야 할 핵심 개발 개념 1개만 뽑아 설명한 뒤, ③ 내가 진짜 이해했는지 30초 확인 질문 1개만 내줘.";

  // 보고서 본문에서 [[V2_NEXT_CHOICES:...]] 태그를 분리하고, 구버전 보고서는 본문의 선택지/행동 항목을 자동 추출한다.
  function stParseConsultReportAndChoices(raw) {
    let text = String(raw || "").replace(/\r\n/g, "\n");
    let choices = [];
    const tagRe = /\[\[V2_NEXT_CHOICES:(\[[\s\S]*?\])\]\]/g;
    text = text.replace(tagRe, (_, jsonStr) => {
      try {
        const arr = JSON.parse(jsonStr);
        if (Array.isArray(arr)) {
          choices = arr
            .map((item) => {
              if (typeof item === "string" && item.trim()) {
                const s = item.trim();
                return [s.slice(0, 44), s];
              }
              if (item && typeof item.label === "string" && typeof item.prompt === "string") {
                return [item.label.trim().slice(0, 44), item.prompt.trim()];
              }
              return null;
            })
            .filter((pair) => pair && pair[0] && pair[1])
            .slice(0, 4);
        }
      } catch (_) {}
      return "";
    }).trim();

    if (!choices.length && text) {
      // Fallback for existing reports: extract real choices from the action/choice section at the bottom.
      const lines = text.split("\n");
      let startIdx = -1;
      for (let i = lines.length - 1; i >= 0; i--) {
        if (/^(#{1,4}\s+)?.*(지금 바로 하실 일|5초 선택표|선택표|어떻게 할까요|다음 할 일|결정해 주세요)/.test(lines[i].trim())) {
          startIdx = i;
          break;
        }
      }
      const tail = startIdx >= 0 ? lines.slice(startIdx) : lines.slice(-24);
      const seen = new Set();
      const pushChoice = (label, prompt) => {
        const cleanLabel = String(label || "")
          .replace(/\[([^\]]+)\]\((?:file|https?):\/\/[^)]+\)/g, "$1")
          .replace(/[`*_~]/g, "")
          .replace(/^\d+[.)]\s*/, "")
          .replace(/\s+/g, " ")
          .trim();
        if (!cleanLabel || cleanLabel.length < 2 || seen.has(cleanLabel)) return;
        seen.add(cleanLabel);
        const shortLabel = cleanLabel.length > 34 ? `${cleanLabel.slice(0, 33)}…` : cleanLabel;
        const cleanPrompt = String(prompt || "")
          .replace(/\[([^\]]+)\]\((?:file|https?):\/\/[^)]+\)/g, "$1")
          .replace(/[`*_~]/g, "")
          .replace(/\s+/g, " ")
          .trim();
        choices.push([shortLabel, cleanPrompt || `${cleanLabel} 방향으로 진행해 줘.`]);
      };

      for (const ln of tail) {
        const t = ln.trim();
        // Bullet with bold choice: - **그대로 두기 (추천)**: 설명...
        const bm = t.match(/^[-*•]\s+\*\*([^*]{2,48})\*\*\s*[:：\-—]?\s*(.*)$/);
        if (bm) {
          const head = bm[1].trim();
          const rest = (bm[2] || "").trim();
          const prompt = /그대로|유지|보류|취소|안\s*해도|승인하지/.test(head)
            ? `${head}로 할게. 추가 작업 없이 이대로 마무리해 줘.`
            : rest
              ? `${head}로 진행해 줘. (${rest.slice(0, 120)})`
              : `${head}로 진행해 줘.`;
          pushChoice(head, prompt);
          if (choices.length >= 3) break;
          continue;
        }
        // Table option row: | **1번 (추천)** | 내용 | ...
        if (t.startsWith("|") && !/^\|\s*[-:]+/.test(t) && !/선택지\s*\|/.test(t)) {
          const cols = t.replace(/^\|/, "").replace(/\|$/, "").split("|").map((c) => c.trim());
          if (cols.length >= 2 && /(\d+번|[A-C]안|추천)/.test(cols[0])) {
            const head = cols[0].replace(/[`*]/g, "").trim();
            const desc = cols[1].replace(/[`*]/g, "").replace(/<br\s*\/?>/gi, " ").trim();
            pushChoice(head, `${head}으로 진행해 줘. (${desc.slice(0, 120)})`);
            if (choices.length >= 3) break;
          }
        }
      }
      if (choices.length > 0 && choices.length < 3) {
        pushChoice("좀 더 쉽게 설명해 줘", "방금 보고 내용 중 헷갈리는 부분을 비개발자 눈높이로 더 쉽게 설명해 줘.");
      }
    }

    if (!choices.length) {
      choices = [
        ["추천안대로 진행해 줘", "방금 제안해 준 추천 방향 그대로 진행해 줘."],
        ["다른 대안도 비교해 줘", "다른 대안 2가지를 장단점 표로 비교해서 보여 줘."],
      ];
    }
    // Return up to 3 clean context-specific choices (원리 설명은 보고서 본문 '오늘의 1분 원리'에 자동 포함).
    const trimmedChoices = choices
      .filter(([lbl]) => !String(lbl || "").includes("원리 3분 공부"))
      .slice(0, 3);
    return { markdown: text, choices: trimmedChoices };
  }

  function stRenderConsultChipsHtml(choices, jobId) {
    const hasSaved = Boolean(jobId && st.studyCache && (st.studyCache.get(jobId) || []).length > 0);
    return (choices || [])
      .slice(0, 4)
      .map(([lbl, fill, kind], idx) => {
        const isStudy = kind === "study";
        const text = isStudy && hasSaved ? "원리 3분 공부 열기" : lbl;
        return `<button type="button" class="st-quick-chip${isStudy ? " st-quick-chip-study" : ""}" data-st="${isStudy ? "toggle-study" : "quick-opinion"}" data-key="${idx + 1}" data-fill="${esc(fill)}"><kbd class="st-chip-key">${idx + 1}</kbd><span>${esc(text)}</span></button>`;
      })
      .join("");
  }

  function stAutoSizeDockInput(box) {
    if (!box || !box.classList.contains("st-dock-input")) return;
    const compact = window.matchMedia && window.matchMedia("(max-width: 1080px)").matches;
    const minH = compact ? 38 : 40;
    const maxH = compact ? 112 : 124;
    box.style.height = `${minH}px`;
    const next = Math.max(minH, Math.min(maxH, box.scrollHeight));
    box.style.height = `${next}px`;
  }

  function stExpandComposerIfCollapsed() {
    const body = document.getElementById("stComposerBody");
    const btn = document.querySelector('button[data-st="toggle-composer"]');
    if (body && body.hidden) {
      body.hidden = false;
      if (btn) {
        btn.setAttribute("aria-expanded", "true");
        btn.textContent = "입력창 접기";
      }
    }
  }

  function stEnsureStudyState() {
    if (!st.studyCache) st.studyCache = new Map();
    if (!st.studyOpen) st.studyOpen = new Set();
    if (!st.studyLoading) st.studyLoading = new Set();
  }

  function stFindStudyDrawerEl(jobId) {
    return (
      (jobId && document.getElementById(`stStudyDrawer-${jobId}`)) ||
      document.getElementById("stStudyDrawer")
    );
  }

  function stRenderStudyDrawer(jobId) {
    stEnsureStudyState();
    const drawer = stFindStudyDrawerEl(jobId);
    if (!drawer) return;
    const isChatDrawer = drawer.id === `stStudyDrawer-${jobId}`;
    if (!isChatDrawer && st.openJobId !== jobId) return;
    const isOpen = st.studyOpen.has(jobId);
    drawer.hidden = !isOpen;
    if (!isOpen) return;
    const msgs = st.studyCache.get(jobId) || [];
    const loading = st.studyLoading.has(jobId);
    const msgsHtml = msgs.length
      ? msgs
          .map((m) =>
            m.role === "ceo"
              ? `<div class="st-study-msg st-study-msg-ceo"><span class="st-study-role">대표님</span><p>${esc(m.body_text)}</p></div>`
              : `<div class="st-study-msg st-study-msg-elvin st-md">${stMarkdownHtml(m.body_text)}</div>`
          )
          .join("")
      : loading
        ? `<p class="st-study-loading">엘빈이 이 작업의 중간 과정 흐름과 핵심 개념을 3분 공부용으로 정리하고 있습니다... (약 10~20초)</p>`
        : `<p class="st-hint">공부 노트를 불러오는 중입니다...</p>`;
    const loadingMore = loading && msgs.length
      ? `<p class="st-study-loading">엘빈이 1:1 직통으로 답변 중... (약 5~10초)</p>`
      : "";
    drawer.innerHTML = `
      <header class="st-study-head">
        <div>
          <strong>원리 3분 공부방</strong>
          <span class="st-study-sub">엘빈 1:1 직통 · 코드 수정 없음</span>
        </div>
        <div class="st-study-head-actions">
          <button type="button" class="st-study-rederive" data-st="study-rederive" data-job="${esc(jobId)}" ${loading ? "disabled" : ""} title="설명을 듣기 전에 대표님이 직접 설계 문제를 풀어보는 1:1 역질문 훈련">역질문 훈련</button>
          <button type="button" class="st-study-close" data-st="close-study" data-job="${esc(jobId)}" aria-label="공부방 접기">접기</button>
        </div>
      </header>
      <div class="st-study-body">${msgsHtml}${loadingMore}</div>
      <form class="st-study-form" id="stStudyForm" data-job="${esc(jobId)}">
        <input type="text" id="stStudyInput" name="question" placeholder="30초 질문에 답하거나 궁금한 단어에 '왜?'를 물어보세요 (엘빈 1:1 답변)..." autocomplete="off" ${loading ? "disabled" : ""}>
        <button type="submit" class="btn btn-brass st-study-send" ${loading ? "disabled" : ""}>${loading ? "생각 중..." : "물어보기"}</button>
      </form>`;
    const studyBtn = document.querySelector(`button[data-st="toggle-study"][data-job="${CSS.escape(jobId)}"] span`) ||
      (st.dom.modal && st.dom.modal.querySelector('button[data-st="toggle-study"] span'));
    if (studyBtn && msgs.length > 0) studyBtn.textContent = "원리 3분 공부 접기";
  }

  async function stToggleInlineStudy(jobId) {
    stEnsureStudyState();
    if (!jobId) return;
    if (st.studyOpen.has(jobId)) {
      st.studyOpen.delete(jobId);
      stRenderStudyDrawer(jobId);
      const studyBtn = document.querySelector(`button[data-st="toggle-study"][data-job="${CSS.escape(jobId)}"] span`) ||
        (st.dom.modal && st.dom.modal.querySelector('button[data-st="toggle-study"] span'));
      if (studyBtn) {
        const hasSaved = (st.studyCache.get(jobId) || []).length > 0;
        studyBtn.textContent = hasSaved ? "원리 3분 공부 열기" : ST_STUDY_CHIP_LABEL;
      }
      return;
    }
    st.studyOpen.add(jobId);
    const cached = st.studyCache.get(jobId) || [];
    if (cached.length > 0) {
      stRenderStudyDrawer(jobId);
      const drawer = stFindStudyDrawerEl(jobId);
      if (drawer) drawer.scrollIntoView({ behavior: "smooth", block: "nearest" });
      return;
    }
    st.studyLoading.add(jobId);
    stRenderStudyDrawer(jobId);
    const drawer = stFindStudyDrawerEl(jobId);
    if (drawer) drawer.scrollIntoView({ behavior: "smooth", block: "nearest" });
    try {
      const res = await api(`/api/v1/tasks/${stEnc(jobId)}/study`, {
        method: "POST",
        body: JSON.stringify({}),
      });
      if (res && Array.isArray(res.messages)) {
        st.studyCache.set(jobId, res.messages);
      }
    } catch (err) {
      showToast(`3분 공부 노트를 불러오지 못했습니다: ${err.message}`, true);
      st.studyOpen.delete(jobId);
    } finally {
      st.studyLoading.delete(jobId);
      stRenderStudyDrawer(jobId);
      const drawerEl = stFindStudyDrawerEl(jobId);
      const input = drawerEl ? drawerEl.querySelector("#stStudyInput") : document.getElementById("stStudyInput");
      if (input && st.studyOpen.has(jobId)) input.focus();
    }
  }

  async function stSendInlineStudyQuestion(jobId, question) {
    stEnsureStudyState();
    const q = String(question || "").trim();
    if (!jobId || !q || st.studyLoading.has(jobId)) return;
    st.studyOpen.add(jobId);
    const prev = (st.studyCache.get(jobId) || []).slice();
    prev.push({ id: `tmp-${Date.now()}`, task_id: jobId, role: "ceo", body_text: q });
    st.studyCache.set(jobId, prev);
    st.studyLoading.add(jobId);
    stRenderStudyDrawer(jobId);
    const drawer = stFindStudyDrawerEl(jobId);
    if (drawer) drawer.scrollIntoView({ behavior: "smooth", block: "nearest" });
    try {
      const res = await api(`/api/v1/tasks/${stEnc(jobId)}/study`, {
        method: "POST",
        body: JSON.stringify({ question: q }),
      });
      if (res && Array.isArray(res.messages)) {
        st.studyCache.set(jobId, res.messages);
      }
    } catch (err) {
      showToast(`꼬리 질문 응답 실패: ${err.message}`, true);
    } finally {
      st.studyLoading.delete(jobId);
      stRenderStudyDrawer(jobId);
      const drawerEl = stFindStudyDrawerEl(jobId);
      const input = drawerEl ? drawerEl.querySelector("#stStudyInput") : document.getElementById("stStudyInput");
      if (input && st.studyOpen.has(jobId)) input.focus();
    }
  }

  function stFormatFileLinkBadge(label, rawUrl) {
    const rawHref = String(rawUrl || "").trim();
    const hashIdx = rawHref.indexOf("#");
    const basePart = hashIdx >= 0 ? rawHref.slice(0, hashIdx) : rawHref;
    const anchor = hashIdx >= 0 ? rawHref.slice(hashIdx + 1) : "";
    let cleanPath = basePart.replace(/^file:\/\/\/?/i, "");
    try {
      cleanPath = decodeURIComponent(cleanPath);
    } catch (_) {}
    if (/^\/[A-Za-z]:\//.test(cleanPath)) cleanPath = cleanPath.slice(1);
    const fullCopyPath = anchor ? `${cleanPath}#${anchor}` : cleanPath;
    const baseName = cleanPath.split(/[\\/]/).pop() || cleanPath;
    let display = String(label || "").trim() || baseName;
    if (anchor && !display.includes(anchor) && /^L\d+/.test(anchor)) {
      display = `${display}:${anchor}`;
    }
    return `<button type="button" class="st-md-file" data-st="copy-path" data-path="${esc(fullCopyPath)}" title="${esc(fullCopyPath)} (클릭하여 경로 복사)">${esc(display)}</button>`;
  }

  const ST_ATT_PATH_RE = /^\/api\/v1\/attachments\/[0-9a-f]{32}\/[^\s<>"'`\]]+$/i;

  function stNormalizeAttachmentUrl(rawUrl) {
    const s = String(rawUrl || "").trim();
    if (!s) return "";
    if (s.startsWith("/api/v1/attachments/")) return s;
    const m = s.match(/^https?:\/\/([^/\s]+)(\/api\/v1\/attachments\/.+)$/i);
    if (!m) return "";
    const hostPort = m[1];
    const path = m[2];
    const host = hostPort.startsWith("[")
      ? hostPort.slice(1).split("]")[0].toLowerCase()
      : hostPort.split(":")[0].toLowerCase();
    const sameOrigin =
      typeof location !== "undefined" && location && location.origin
        ? s.toLowerCase().startsWith(`${location.origin.toLowerCase()}/api/v1/attachments/`)
        : false;
    if (sameOrigin || host === "127.0.0.1" || host === "localhost" || host === "::1") {
      return path;
    }
    return "";
  }

  function stStripOptionalMdTitle(raw) {
    const s = String(raw || "").trim();
    if (s.length >= 3) {
      const last = s.slice(-1);
      if (last === '"' || last === "'") {
        const openIdx = s.lastIndexOf(last, s.length - 2);
        if (openIdx > 0 && /\s/.test(s[openIdx - 1])) {
          return s.slice(0, openIdx).trimEnd();
        }
      }
    }
    return s;
  }

  function stReplaceMdLinksOrImages(text, replacer) {
    const s = String(text || "");
    let out = "";
    let i = 0;
    let last = 0;
    while (i < s.length) {
      const isImg = s[i] === "!" && s[i + 1] === "[";
      const isLink = s[i] === "[";
      if (isImg || isLink) {
        const labelStart = isImg ? i + 2 : i + 1;
        const labelEnd = s.indexOf("]", labelStart);
        if (labelEnd !== -1 && s[labelEnd + 1] === "(") {
          const urlStart = labelEnd + 2;
          let depth = 1;
          let j = urlStart;
          while (j < s.length && s[j] !== "\n") {
            if (s[j] === "(") depth += 1;
            else if (s[j] === ")") {
              depth -= 1;
              if (depth === 0) break;
            }
            j += 1;
          }
          if (depth === 0) {
            const full = s.slice(i, j + 1);
            const label = s.slice(labelStart, labelEnd);
            const target = s.slice(urlStart, j);
            const rep = replacer(full, isImg, label, target);
            if (rep !== null && rep !== undefined && rep !== full) {
              out += s.slice(last, i) + rep;
              last = j + 1;
            }
            i = j + 1;
            continue;
          }
        }
      }
      i += 1;
    }
    return out + s.slice(last);
  }

  function stIsRenderableImageUrl(rawUrl, fromImageSyntax) {
    let url = String(rawUrl || "").trim();
    if (!url) return "";
    let wasAngle = false;
    if (url.startsWith("<") && url.endsWith(">") && url.length >= 2) {
      url = url.slice(1, -1).trim();
      wasAngle = true;
    }
    if (fromImageSyntax && !wasAngle) {
      url = stStripOptionalMdTitle(url);
      if (url.startsWith("<") && url.endsWith(">") && url.length >= 2) {
        url = url.slice(1, -1).trim();
        wasAngle = true;
      }
    }
    if (!fromImageSyntax && !wasAngle) {
      while (/[.,);:\]!?'"”’]$/.test(url)) {
        const ch = url.slice(-1);
        if (ch === ")" && (url.match(/\(/g) || []).length >= (url.match(/\)/g) || []).length) break;
        url = url.slice(0, -1);
      }
    }
    if (!url) return "";
    if (url.includes(" ")) {
      const isAttLike = url.startsWith("/api/v1/attachments/") || Boolean(stNormalizeAttachmentUrl(url));
      if (wasAngle || (isAttLike && ST_IMG_RE.test(url))) {
        url = url.replace(/ /g, "%20");
      } else if (fromImageSyntax) {
        const wsIdx = url.search(/\s/);
        if (wsIdx > 0) url = url.slice(0, wsIdx);
      } else {
        return "";
      }
    }
    if (!url || /[\s<>"']/.test(url)) return "";
    const attPath = stNormalizeAttachmentUrl(url);
    if (attPath) {
      if (ST_ATT_PATH_RE.test(attPath) && !attPath.includes("..") && !attPath.includes("\\")) {
        return ST_IMG_RE.test(attPath) || ST_ATT_IMG.test(attPath.split(/[?#]/)[0]) ? attPath : "";
      }
      return "";
    }
    if (/^data:image\/(?:png|jpe?g|gif|webp|bmp|avif);base64,[A-Za-z0-9+/=]+$/i.test(url)) {
      return url;
    }
    if (/^https?:\/\/[^/\s]+/i.test(url)) {
      return fromImageSyntax || ST_IMG_RE.test(url) ? url : "";
    }
    return "";
  }

  function stRenderImageFigureHtml(rawAlt, url, extraClass = "") {
    const cleanAlt = String(rawAlt || "").replace(/[\r\n]+/g, " ").trim().slice(0, 80);
    const alt = cleanAlt || "작업 결과 캡처";
    const capHtml = cleanAlt && cleanAlt !== "첨부 그림"
      ? `<figcaption class="st-fig-cap">${esc(cleanAlt)}</figcaption>`
      : "";
    const cls = `st-fig st-md-fig${extraClass ? ` ${extraClass}` : ""}`;
    if (url.startsWith("/api/v1/attachments/")) {
      return `<figure class="${cls}"><a class="st-fig-link" href="${esc(url)}" target="_blank" rel="noopener" data-att="1" title="${esc(alt)} — 눌러서 크게 보기"><img data-att-src="${esc(url)}" alt="${esc(alt)}" loading="lazy"></a>${capHtml}</figure>`;
    }
    if (url.startsWith("data:image/")) {
      return `<figure class="${cls}"><img src="${esc(url)}" alt="${esc(alt)}">${capHtml}</figure>`;
    }
    return `<figure class="${cls}"><a class="st-fig-link" href="${esc(url)}" target="_blank" rel="noopener noreferrer" title="${esc(alt)} — 새 창에서 크게 보기"><img src="${esc(url)}" alt="${esc(alt)}" loading="lazy"></a>${capHtml}</figure>`;
  }

  function stTryParseStandaloneImageLine(trimLine) {
    const t = String(trimLine || "").trim();
    if (!t) return null;
    // 1) V2 attachment line `- name.png : /api/v1/attachments/<32hex>/name.png (PC 저장 위치: ...)`
    const attM = ST_ATT_LINE.exec(t);
    if (attM) {
      const url = stIsRenderableImageUrl(attM[2], false);
      if (url) return { alt: (attM[1] || "").trim(), url };
    }
    // 2) Standalone or bulleted Markdown image `![alt](url)` / `- ![alt](url)` (supports balanced parens & `<...>`)
    const unbullet = t.replace(/^[-*•]\s+/, "");
    if (unbullet.startsWith("![")) {
      let matched = null;
      const rem = stReplaceMdLinksOrImages(unbullet, (full, isImg, label, target) => {
        if (!isImg || matched) return full;
        const url = stIsRenderableImageUrl(target, true);
        if (!url) return full;
        matched = { alt: (label || "").trim(), url };
        return "";
      });
      if (matched && !rem.trim()) return matched;
    }
    // 3) Standalone bare attachment/image URL on its own line
    if (!/\s/.test(unbullet)) {
      const bareUrl = stIsRenderableImageUrl(unbullet, false);
      if (bareUrl) return { alt: "", url: bareUrl };
    }
    return null;
  }

  function stExtractMarkdownImages(rawMd) {
    const src = String(rawMd || "");
    if (!src.trim()) return [];
    const out = [];
    const seen = new Set();
    let inCode = false;
    const pushImg = (alt, url) => {
      if (!url || seen.has(url) || out.length >= 12) return;
      seen.add(url);
      out.push({ alt: String(alt || "").trim(), url });
    };
    for (const line of src.split("\n")) {
      const t = line.trim();
      if (t.startsWith("```")) {
        inCode = !inCode;
        continue;
      }
      if (inCode || !t) continue;
      // 1) ![alt](url) and [label](url) with balanced parentheses & `<...>` support
      stReplaceMdLinksOrImages(line, (full, isImg, label, target) => {
        const u = stIsRenderableImageUrl(target, isImg);
        if (u) pushImg(label, u);
        return full;
      });
      // 2) V2 attachment line `- name.png : /api/v1/attachments/<32hex>/name.png`
      const attM = ST_ATT_LINE.exec(t);
      if (attM) {
        const u = stIsRenderableImageUrl(attM[2], false);
        if (u) pushImg(attM[1], u);
      }
      // 3) Bare attachment paths, localhost attachment URLs, bare https image URLs, and data:image URLs
      const bareRe = /(?:https?:\/\/|\/api\/v1\/attachments\/|data:image\/)[^\s<>"'`\]]+/gi;
      let m;
      while ((m = bareRe.exec(line))) {
        const u = stIsRenderableImageUrl(m[0], false);
        if (u) pushImg("", u);
      }
    }
    return out;
  }

  function stRenderCaptureGalleryHtml(images, heading = "작업 결과 캡처") {
    if (!Array.isArray(images) || !images.length) return "";
    return `<div class="st-cb-captures"><div class="st-cb-captures-head">${esc(heading)} (${images.length}장)</div><div class="st-pics st-cb-pics">${images
      .map((img) => stRenderImageFigureHtml(img.alt, img.url))
      .join("")}</div></div>`;
  }

  // 대표님용 마크다운 보고서 렌더러 (XSS-safe: 먼저 esc 후 제한된 마크다운 문법만 변환)
  function stMdInline(line) {
    const tokens = [];
    const stash = (html) => {
      const id = `\u0000MDTOK${tokens.length}\u0000`;
      tokens.push(html);
      return id;
    };
    let raw = String(line || "");
    // 0 & 1) Markdown images `![alt](url)` and links `[label](url)` with balanced parentheses & `<...>` support
    raw = stReplaceMdLinksOrImages(raw, (full, isImg, label, target) => {
      if (isImg) {
        const url = stIsRenderableImageUrl(target, true);
        if (!url) return full;
        return stash(stRenderImageFigureHtml(label, url, "is-inline"));
      }
      const trimmedTarget = target.trim();
      if (/^file:\/\//i.test(trimmedTarget)) {
        return stash(stFormatFileLinkBadge(label, trimmedTarget));
      }
      const imgUrl = stIsRenderableImageUrl(trimmedTarget, false);
      if (imgUrl) {
        return stash(stRenderImageFigureHtml(label, imgUrl, "is-inline"));
      }
      const attPath = stNormalizeAttachmentUrl(trimmedTarget);
      if (attPath && ST_ATT_PATH_RE.test(attPath) && !attPath.includes("..")) {
        return stash(
          `<a class="st-md-link" href="${esc(attPath)}" target="_blank" rel="noopener" data-att="1">${esc(label)}</a>`
        );
      }
      if (/^https?:\/\/[^/\s]+/i.test(trimmedTarget)) {
        return stash(
          `<a class="st-md-link" href="${esc(trimmedTarget)}" target="_blank" rel="noopener noreferrer">${esc(label)}</a>`
        );
      }
      return full;
    });
    // 2) Inline code `...`
    raw = raw.replace(/`([^`]+)`/g, (_, code) => stash(`<code class="st-md-ic">${esc(code)}</code>`));
    // 2.5) Bare http(s) URLs -> inline capture figure if image/local attachment image, otherwise clickable link
    raw = raw.replace(/(https?:\/\/[^\s<>"'`\u0000]+)/g, (match) => {
      let url = match;
      let trail = "";
      while (/[.,);:\]!?'"”’]$/.test(url)) {
        const ch = url.slice(-1);
        if (ch === ")" && (url.match(/\(/g) || []).length >= (url.match(/\)/g) || []).length) {
          break;
        }
        trail = ch + trail;
        url = url.slice(0, -1);
      }
      if (!/^https?:\/\/[^/\s]+/i.test(url)) return match;
      const imgUrl = stIsRenderableImageUrl(url, false);
      if (imgUrl) {
        return `${stash(stRenderImageFigureHtml("", imgUrl, "is-inline"))}${trail}`;
      }
      const attPath = stNormalizeAttachmentUrl(url);
      if (attPath && ST_ATT_PATH_RE.test(attPath) && !attPath.includes("..")) {
        const name = attPath.split("/").pop() || attPath;
        return `${stash(`<a class="st-md-link" href="${esc(attPath)}" target="_blank" rel="noopener" data-att="1">${esc(name)}</a>`)}${trail}`;
      }
      return `${stash(`<a class="st-md-link" href="${esc(url)}" target="_blank" rel="noopener noreferrer">${esc(url)}</a>`)}${trail}`;
    });
    // 2.6) Bare /api/v1/attachments/<32hex>/<name> paths -> inline capture image or attachment link
    raw = raw.replace(/\/api\/v1\/attachments\/[0-9a-f]{32}\/[^\s<>"'`\]\u0000]+/gi, (match) => {
      let url = match;
      let trail = "";
      while (/[.,);:\]!?'"”’]$/.test(url)) {
        const ch = url.slice(-1);
        if (ch === ")" && (url.match(/\(/g) || []).length >= (url.match(/\)/g) || []).length) {
          break;
        }
        trail = ch + trail;
        url = url.slice(0, -1);
      }
      const imgUrl = stIsRenderableImageUrl(url, false);
      if (imgUrl) return `${stash(stRenderImageFigureHtml("", imgUrl, "is-inline"))}${trail}`;
      const name = url.split("/").pop() || url;
      return `${stash(`<a class="st-md-link" href="${esc(url)}" target="_blank" rel="noopener" data-att="1">${esc(name)}</a>`)}${trail}`;
    });
    // 3) Explicit <br> line breaks inside tables/paragraphs
    raw = raw.replace(/<br\s*\/?>/gi, () => stash("<br>"));
    let s = esc(raw);
    s = s.replace(/\*\*([^*]+)\*\*/g, "<strong>$1</strong>");
    s = s.replace(/(^|[^*])\*([^*\n]+)\*(?!\*)/g, "$1<em>$2</em>");
    s = s.replace(/\u0000MDTOK(\d+)\u0000/g, (_, idx) => tokens[Number(idx)] || "");
    return s;
  }

  // 채팅 본문에서 파일 줄번호·코드 기호 괄호 뭉치를 문장 밖 접이식 근거함으로 분리해,
  // ──────────────────────────────────────────────────────────────
  // 1-Click Local Command Runner (V2 Server Execution Plane)
  // ──────────────────────────────────────────────────────────────
  function stRegisterLocalExecCmd(rawCmd) {
    if (!st.localExecCmds) st.localExecCmds = new Map();
    if (!st.localExecState) st.localExecState = new Map();
    const s = String(rawCmd || "");
    let h = 2166136261;
    for (let idx = 0; idx < s.length; idx += 1) {
      h ^= s.charCodeAt(idx);
      h = Math.imul(h, 16777619);
    }
    const key = "cmd_" + (h >>> 0).toString(36) + "_" + s.length;
    st.localExecCmds.set(key, s);
    return key;
  }

  function stCopyTextToClipboard(text, btn, okToast) {
    const val = String(text || "");
    if (!val) return;
    const flashBtn = () => {
      if (btn) {
        if (!btn.dataset.origLabel) btn.dataset.origLabel = btn.textContent || "복사";
        btn.textContent = "복사됨 ✓";
        clearTimeout(btn._copyResetTimer);
        btn._copyResetTimer = setTimeout(() => {
          btn.textContent = btn.dataset.origLabel || "복사";
        }, 1800);
      }
      showToast(okToast || "클립보드에 복사했습니다.");
    };
    const fallbackCopy = () => {
      try {
        const ta = document.createElement("textarea");
        ta.value = val;
        ta.setAttribute("readonly", "");
        ta.style.position = "fixed";
        ta.style.top = "-9999px";
        ta.style.opacity = "0";
        document.body.appendChild(ta);
        ta.select();
        const ok = document.execCommand("copy");
        document.body.removeChild(ta);
        if (ok) {
          flashBtn();
        } else {
          showToast("클립보드 복사에 실패했습니다.", true);
        }
      } catch (_) {
        showToast("클립보드 복사에 실패했습니다.", true);
      }
    };
    if (navigator.clipboard && navigator.clipboard.writeText) {
      navigator.clipboard.writeText(val).then(flashBtn, fallbackCopy);
    } else {
      fallbackCopy();
    }
  }

  function stIsAntigravityHandoffBlock(codeText, headingHint) {
    const body = String(codeText || "").trim();
    if (!body) return false;
    const hint = String(headingHint || "");
    if (/안티그래비티|antigravity|전달용|그대로\s*복붙|작업\s*지시서|전달\s*프롬프트/i.test(hint)) {
      return true;
    }
    return /^\s*\[작업\s*목표|^\s*저장소\s*:|안티그래비티\s*전달/im.test(body);
  }

  function stExtractAntigravityHandoffs(rawText) {
    const src = String(rawText || "");
    if (!src.trim()) return [];
    const lines = src.split("\n");
    const found = [];
    let recentHint = "";
    let i = 0;
    while (i < lines.length) {
      const trim = lines[i].trim();
      if (trim.startsWith("```")) {
        const fenceLang = trim.slice(3).trim().split(/\s+/)[0].toLowerCase();
        const codeLines = [];
        i += 1;
        while (i < lines.length && !lines[i].trim().startsWith("```")) {
          codeLines.push(lines[i]);
          i += 1;
        }
        if (i < lines.length) i += 1;
        const codeText = codeLines.join("\n").trim();
        const isShellLang = /^(powershell|ps1|pwsh|cmd|bat|sh|bash|shell)$/.test(fenceLang);
        if (codeText && !isShellLang && stIsAntigravityHandoffBlock(codeText, recentHint)) {
          const roundMatch =
            recentHint.match(/(\d+)\s*차/) || codeText.slice(0, 120).match(/(\d+)\s*차/);
          found.push({
            text: codeText,
            round: roundMatch ? `${roundMatch[1]}차` : "",
          });
        }
        recentHint = "";
        continue;
      }
      if (trim) {
        recentHint = trim;
      }
      i += 1;
    }
    if (!found.length) {
      // 코드블록(```) 없이 일반 문단으로 '안티그래비티 전달용 ...' 아래에 지시서를 적은 경우도 지원
      const m = src.match(/(?:^|\n)#{1,4}\s*[^\n]*(?:안티그래비티[^\n]*(?:전달|지시서|프롬프트|복붙))[^\n]*\n([\s\S]+?)(?=\n#{1,3}\s|\n---+\s*\n|$)/i);
      if (m && m[1] && m[1].trim().length >= 40) {
        found.push({ text: m[1].trim(), round: "" });
      }
    }
    return found.slice(0, 4).map((item, idx) => {
      const label =
        found.length === 1
          ? "안티그래비티 지시서 복사"
          : item.round
            ? `지시서 ${item.round} 복사`
            : `안티그래비티 지시서 ${idx + 1} 복사`;
      const toast =
        found.length === 1
          ? "안티그래비티 전달용 지시서를 복사했습니다."
          : `${label.replace(/\s*복사$/, "")}를 복사했습니다.`;
      return { text: item.text, label, toast };
    });
  }

  function stRenderLocalExecOutputHtml(cmdKey) {
    const info = st.localExecState && st.localExecState.get(cmdKey);
    if (!info) return "";
    if (info.running) {
      const secs = ((Number(info.durationMs) || 0) / 1000).toFixed(0);
      const liveLog = info.output
        ? `<pre class="st-local-out-pre">${esc(info.output)}</pre>`
        : "";
      return (
        `<div class="st-local-out-head is-running">` +
          `<span>서버 PC에서 직접 실행 중... (${esc(secs)}초 경과)</span>` +
          `<span class="st-local-out-acts">` +
            (info.jobId
              ? `<button type="button" class="btn btn-secondary btn-xs" data-st="kill-local-cmd" data-cmd-key="${esc(cmdKey)}">중지</button>`
              : "") +
          `</span>` +
        `</div>` +
        liveLog
      );
    }
    if (info.error) {
      return (
        `<div class="st-local-out-head is-err">` +
          `<span>실행 불가</span>` +
          `<span class="st-local-out-acts">` +
            `<button type="button" class="btn btn-brass btn-xs" data-st="send-local-out" data-cmd-key="${esc(cmdKey)}">오류 엘빈에게 보내기</button>` +
          `</span>` +
        `</div>` +
        `<pre class="st-local-out-pre is-err">${esc(info.error)}</pre>`
      );
    }
    const secs = ((Number(info.durationMs) || 0) / 1000).toFixed(1);
    const statusText = info.cancelled
      ? `중지됨 (${secs}초)`
      : info.timedOut
        ? `시간 초과 (exit ${info.exitCode} · ${secs}초)`
        : info.ok
          ? `실행 완료 (exit 0 · ${secs}초)`
          : `오류 종료 (exit ${info.exitCode} · ${secs}초)`;
    return (
      `<div class="st-local-out-head ${info.ok ? "is-ok" : "is-err"}">` +
        `<span>${esc(statusText)}</span>` +
        `<span class="st-local-out-acts">` +
          `<button type="button" class="btn btn-secondary btn-xs" data-st="copy-local-out" data-cmd-key="${esc(cmdKey)}">결과 복사</button>` +
          `<button type="button" class="btn btn-brass btn-xs" data-st="send-local-out" data-cmd-key="${esc(cmdKey)}">결과 엘빈에게 보내기</button>` +
        `</span>` +
      `</div>` +
      `<pre class="st-local-out-pre">${esc(info.output || "(출력 없음)")}</pre>`
    );
  }

  function stPatchLocalExecDom(cmdKey) {
    const outEl = document.getElementById(`stLocalExecOut-${cmdKey}`);
    if (outEl) {
      outEl.innerHTML = stRenderLocalExecOutputHtml(cmdKey);
      const pre = outEl.querySelector(".st-local-out-pre");
      if (pre) pre.scrollTop = pre.scrollHeight;
    }
    const info = st.localExecState && st.localExecState.get(cmdKey);
    const isRunning = Boolean(info && info.running);
    document.querySelectorAll(`[data-st="run-local-cmd"][data-cmd-key="${cmdKey}"]`).forEach((btn) => {
      btn.disabled = isRunning;
      btn.textContent = isRunning ? "실행 중..." : "바로 실행";
    });
  }

  async function stKillLocalExecCmd(cmdKey) {
    const info = st.localExecState && st.localExecState.get(cmdKey);
    if (!info || !info.jobId) return;
    try {
      await api(`/api/v1/local/exec/kill?id=${encodeURIComponent(info.jobId)}`, { method: "POST" });
      stToast("실행 중지 요청을 보냈습니다.", "ok");
    } catch (err) {
      stToast((err && err.message) || "중지 요청 실패", "err");
    }
  }

  async function stRunLocalExecCmd(cmdKey) {
    const command = st.localExecCmds && st.localExecCmds.get(cmdKey);
    if (!command) return;
    if (!st.localExecState) st.localExecState = new Map();
    const prev = st.localExecState.get(cmdKey);
    if (prev && prev.running) return;
    const form = document.getElementById("stReorderForm");
    const projId = form && form.dataset.project && form.dataset.project !== "__auto__" ? form.dataset.project : "";
    st.localExecState.set(cmdKey, { running: true, jobId: "", durationMs: 0, output: "" });
    stPatchLocalExecDom(cmdKey);
    try {
      const startData = await api("/api/v1/local/exec", {
        method: "POST",
        body: JSON.stringify({
          command,
          project_id: projId || undefined,
          timeout_sec: 300,
          async: true,
        }),
      });
      const jobId = startData && startData.job_id ? String(startData.job_id) : "";
      if (!jobId) {
        st.localExecState.set(cmdKey, {
          running: false,
          ok: Boolean(startData && startData.ok),
          exitCode: startData && typeof startData.exit_code === "number" ? startData.exit_code : 1,
          timedOut: Boolean(startData && startData.timed_out),
          durationMs: Number((startData && startData.duration_ms) || 0),
          output: String((startData && startData.output) || "(출력 없음)"),
          error: "",
        });
        stPatchLocalExecDom(cmdKey);
        return;
      }
      st.localExecState.set(cmdKey, { running: true, jobId, durationMs: 0, output: "" });
      stPatchLocalExecDom(cmdKey);

      // Cloudflare 100초 타임아웃에 절대 걸리지 않도록 1.2초 간격으로 짧은 상태 조회만 수행
      let consecutiveErrs = 0;
      while (true) {
        await new Promise((r) => setTimeout(r, 1200));
        try {
          const poll = await api(`/api/v1/local/exec/status?id=${encodeURIComponent(jobId)}`);
          consecutiveErrs = 0;
          if (poll && poll.status === "running") {
            st.localExecState.set(cmdKey, {
              running: true,
              jobId,
              durationMs: Number(poll.duration_ms || 0),
              output: String(poll.output || ""),
            });
            stPatchLocalExecDom(cmdKey);
            continue;
          }
          st.localExecState.set(cmdKey, {
            running: false,
            jobId,
            ok: Boolean(poll && poll.ok),
            exitCode: poll && typeof poll.exit_code === "number" ? poll.exit_code : 1,
            timedOut: Boolean(poll && poll.timed_out),
            cancelled: Boolean(poll && poll.cancelled),
            durationMs: Number((poll && poll.duration_ms) || 0),
            output: String((poll && poll.output) || "(출력 없음)"),
            error: "",
          });
          stToast(
            poll && poll.cancelled
              ? "실행을 중지했습니다."
              : poll && poll.ok
                ? "명령 실행이 끝났습니다."
                : "명령이 오류로 종료되었습니다. 결과를 확인해 주세요.",
            poll && poll.ok ? "ok" : "err"
          );
          break;
        } catch (pollErr) {
          consecutiveErrs += 1;
          if (consecutiveErrs >= 5) {
            throw pollErr;
          }
        }
      }
    } catch (err) {
      const msg = (err && err.message) ? String(err.message) : "실행 요청 실패";
      st.localExecState.set(cmdKey, {
        running: false,
        ok: false,
        exitCode: 1,
        output: "",
        error: msg,
      });
      stToast(msg, "err");
    }
    stPatchLocalExecDom(cmdKey);
  }

  function stSendLocalExecOutputToElvin(cmdKey) {
    const info = st.localExecState && st.localExecState.get(cmdKey);
    if (!info || info.running) return;
    const box = document.getElementById("stReorderText");
    const form = document.getElementById("stReorderForm");
    if (!box || !form) {
      stToast("채팅 입력창을 찾지 못했습니다.", "err");
      return;
    }
    const rawOut = String(info.output || info.error || "(출력 없음)").trim();
    const clipped = rawOut.length > 3200 ? `${rawOut.slice(0, 3200)}\n... (생략)` : rawOut;
    const statusLabel = info.ok ? `성공 (exit 0)` : `종료 (exit ${info.exitCode})`;
    box.value = `방금 지휘소 1클릭 로컬 실행 결과입니다 (${statusLabel}). 이 결과를 바탕으로 바로 분석·다음 조치 알려 줘.\n\n\`\`\`text\n${clipped}\n\`\`\``;
    box.focus();
    if (typeof form.requestSubmit === "function") {
      form.requestSubmit();
    } else {
      form.dispatchEvent(new Event("submit", { cancelable: true, bubbles: true }));
    }
    stToast("실행 결과를 엘빈에게 보냈습니다.", "ok");
  }

  // 비개발자 대표님이 기존 대화도 쉬운 한국어 문장 흐름 그대로 읽을 수 있게 정리한다.
  function stRenderPlainChatBodyHtml(rawMd) {
    const src = String(rawMd || "");
    if (!src.trim()) return "";
    const lines = src.split("\n");
    const mainLines = [];
    const devLines = [];
    const techRefs = [];
    const seenRefs = new Set();
    let inCode = false;
    let inDevSection = false;

    const pushRef = (rawToken) => {
      const cleaned = String(rawToken || "")
        .replace(/`/g, "")
        .replace(/\s+/g, " ")
        .trim();
      if (!cleaned || cleaned.length > 140) return;
      if (seenRefs.has(cleaned)) return;
      seenRefs.add(cleaned);
      techRefs.push(cleaned);
    };

    const isTechParenContent = (inner) => {
      const s = String(inner || "").trim();
      if (!s || s.length > 240) return false;
      // §FILEREF_N§ 플레이스홀더나 파일 경로·줄번호·코드 백틱·영어 식별자만 들어 있는 괄호만 추출 (한국어 설명 괄호는 보존)
      const withoutPlaceholders = s.replace(/§FILEREF_\d+§/g, "").trim();
      if (/§FILEREF_\d+§/.test(s)) {
        const rest = withoutPlaceholders.replace(/[,·/&\s]|일부|등|및/g, "");
        if (!rest || /^[A-Za-z0-9_.:/*`-]+$/.test(rest)) return true;
      }
      if (/(?:[A-Za-z0-9_.-]+\.(?:rs|js|ts|tsx|py|ps1|css|html|md|json|toml|sql|exe|sh)):L\d+/i.test(s)) {
        return true;
      }
      if (/^`[^`]+`(?:\s*[,·/]\s*`[^`]+`)*(?:\s*일부)?$/.test(s)) {
        const stripped = s.replace(/`|일부|[,·/\s]/g, "");
        return /^[A-Za-z0-9_.:/*-]+$/.test(stripped) && /[A-Za-z_/.:]/.test(stripped);
      }
      if (/^[A-Za-z0-9_.:/*,\s-]+$/.test(s) && (/[_/.:]/.test(s) || /^[a-z][a-zA-Z0-9_]{2,}$/.test(s))) {
        return true;
      }
      return false;
    };

    for (let i = 0; i < lines.length; i += 1) {
      const line = lines[i];
      const trim = line.trim();
      if (trim.startsWith("```")) {
        inCode = !inCode;
        (inDevSection ? devLines : mainLines).push(line);
        continue;
      }
      if (!inCode && /^#{1,4}\s*(?:참고\s*[:·-]?\s*)?(?:개발자용|기술\s*근거|코드\s*근거|확인\s*위치|근거\s*파일)/i.test(trim)) {
        inDevSection = true;
        devLines.push(line);
        continue;
      }
      if (
        inDevSection &&
        !inCode &&
        /^#{1,4}\s+(?:지금 바로 하실 일|오늘의 1분 원리|작업 결과 캡처|출력 화면 캡처|.*(?:캡처|스크린샷|출력\s*화면|증빙\s*사진|결과\s*사진|첨부\s*이미지))/i.test(trim)
      ) {
        inDevSection = false;
      }
      if (inDevSection && !inCode && stTryParseStandaloneImageLine(trim)) {
        mainLines.push(line);
        continue;
      }
      if (inDevSection || inCode) {
        (inDevSection ? devLines : mainLines).push(line);
        continue;
      }

      // -1) 캡처 사진 마크다운(![alt](url)), 이미지 링크, V2 첨부 줄은 괄호 필터링에서 원문 그대로 보호한다.
      const imgHolders = [];
      let cleaned = line;
      if (stTryParseStandaloneImageLine(trim)) {
        mainLines.push(line);
        continue;
      }
      cleaned = stReplaceMdLinksOrImages(cleaned, (full, isImg, _label, target) => {
        if (!stIsRenderableImageUrl(target, isImg)) return full;
        const tok = `§MDIMG_${imgHolders.length}§`;
        imgHolders.push(full);
        return tok;
      });

      // 0) [label](file:///...) 마크다운 파일 링크를 먼저 플레이스홀더로 치환 (중첩 괄호 문제 해결)
      let fileIdx = 0;
      cleaned = cleaned.replace(/\[([^\]]+)\]\(file:\/\/\/[^)\s]+\)/gi, (_, label) => {
        pushRef(label);
        const tok = `§FILEREF_${fileIdx}§`;
        fileIdx += 1;
        return tok;
      });

      // 1) 괄호로 묶인 파일:줄번호·코드 식별자 덩어리 분리 (조사 받침에 영향 없음)
      cleaned = cleaned.replace(/\s*\(([^()\n]{1,240})\)/g, (full, inner) => {
        if (!isTechParenContent(inner)) return full;
        if (!/§FILEREF_\d+§/.test(inner)) pushRef(inner);
        return "";
      });

      // 2) 문장 중간에 단독으로 남은 파일 링크/줄번호 백틱을 자연스러운 한글 표현으로 치환
      cleaned = cleaned.replace(/§FILEREF_\d+§/g, "해당 코드");
      cleaned = cleaned.replace(
        /`([A-Za-z0-9_./-]+\.(?:rs|js|ts|tsx|py|ps1|css|html|md|json|toml|sql):L\d+(?:-L?\d+)?)`/gi,
        (_, ref) => {
          pushRef(ref);
          return "해당 코드";
        }
      );

      // 연속 공백만 정리 (들여쓰기·마크다운 기호는 유지)
      cleaned = cleaned.replace(/([가-힣])\s{2,}/g, "$1 ").replace(/\s+([.,!?])/g, "$1");
      if (imgHolders.length) {
        cleaned = cleaned.replace(/§MDIMG_(\d+)§/g, (_, idx) => imgHolders[Number(idx)] || "");
      }
      mainLines.push(cleaned);
    }

    const bodyHtml = stMarkdownHtml(mainLines.join("\n"), { withJump: false });
    const devMd = devLines.join("\n").trim();
    if (!techRefs.length && !devMd) {
      return bodyHtml;
    }
    const refsHtml = techRefs.length
      ? `<div class="st-tech-ref-list">${techRefs.map((r) => `<code class="st-tech-ref-item">${esc(r)}</code>`).join("")}</div>`
      : "";
    const devHtml = devMd ? `<div class="st-tech-dev-md">${stMarkdownHtml(devMd, { withJump: false })}</div>` : "";
    const countLabel = techRefs.length ? ` (${techRefs.length}건)` : "";
    return `${bodyHtml}<details class="st-tech-drawer"><summary>개발자용 코드·파일 근거 보기${countLabel}</summary>${refsHtml}${devHtml}</details>`;
  }

  function stMarkdownHtml(raw, opts = {}) {
    const src = stParseConsultReportAndChoices(raw).markdown;
    if (!src) return `<p class="st-hint">보고 내용이 비어 있습니다.</p>`;
    const lines = src.split("\n");
    const out = [];
    const jumpItems = [];
    const withJump = Boolean(opts && opts.withJump);
    let i = 0;
    let lastNonEmptyLine = "";
    while (i < lines.length) {
      const line = lines[i];
      const trim = line.trim();
      if (!trim) {
        i += 1;
        continue;
      }
      // 1) Fenced code block ```
      if (trim.startsWith("```")) {
        const fenceLang = trim.slice(3).trim().split(/\s+/)[0].toLowerCase();
        const headingHint = lastNonEmptyLine;
        lastNonEmptyLine = "";
        const codeLines = [];
        i += 1;
        while (i < lines.length && !lines[i].trim().startsWith("```")) {
          codeLines.push(lines[i]);
          i += 1;
        }
        if (i < lines.length) i += 1;
        const codeText = codeLines.join("\n");
        const isShellLang = /^(powershell|ps1|pwsh|cmd|bat|sh|bash|shell)$/.test(fenceLang);
        const looksRunnablePs =
          !fenceLang &&
          /^(?:Push-Location|Set-Location|cd\s+|&\s+["']?[A-Za-z]:\\|\.[\\/]|cargo\s+|python(?:\.exe)?\s+|node(?:\.exe)?\s+|\$env:)/im.test(
            codeText.trim()
          );
        if ((isShellLang || looksRunnablePs) && codeText.trim()) {
          const cmdKey = stRegisterLocalExecCmd(codeText);
          const hasRedacted = codeText.includes("[REDACTED]");
          const label = /^(cmd|bat)$/.test(fenceLang)
            ? "CMD 명령"
            : /^(sh|bash|shell)$/.test(fenceLang)
              ? "Shell 명령"
              : "PowerShell 명령";
          const stInfo = st.localExecState && st.localExecState.get(cmdKey);
          const isRunning = Boolean(stInfo && stInfo.running);
          const runBtnText = isRunning ? "실행 중..." : "바로 실행";
          const outHtml = stRenderLocalExecOutputHtml(cmdKey);
          out.push(
            `<div class="st-local-cmd-block" data-cmd-key="${esc(cmdKey)}">` +
              `<div class="st-local-cmd-bar">` +
                `<span class="st-local-cmd-lang">${esc(label)}${hasRedacted ? `<em class="st-local-cmd-warn"> · 가림([REDACTED]) 포함</em>` : ""}</span>` +
                `<span class="st-local-cmd-acts">` +
                  `<button type="button" class="btn btn-secondary btn-xs" data-st="copy-local-cmd" data-cmd-key="${esc(cmdKey)}">복사</button>` +
                  `<button type="button" class="btn btn-brass btn-xs" data-st="run-local-cmd" data-cmd-key="${esc(cmdKey)}"${isRunning ? " disabled" : ""} title="AI 모델을 거치지 않고 대표님 PC의 V2 서버가 이 명령을 직접 실행합니다">${esc(runBtnText)}</button>` +
                `</span>` +
              `</div>` +
              `<pre class="st-md-code st-local-cmd-pre"><code>${esc(codeText)}</code></pre>` +
              `<div class="st-local-exec-out" id="stLocalExecOut-${esc(cmdKey)}">${outHtml}</div>` +
            `</div>`
          );
        } else if (codeText.trim()) {
          const copyKey = stRegisterLocalExecCmd(codeText.trim());
          const isHandoff = stIsAntigravityHandoffBlock(codeText, headingHint);
          const label = isHandoff
            ? "안티그래비티 전달용 지시서"
            : fenceLang && fenceLang !== "text" && fenceLang !== "txt"
              ? fenceLang.toUpperCase()
              : "텍스트 · 프롬프트";
          const btnCls = isHandoff ? "btn btn-brass btn-xs" : "btn btn-secondary btn-xs";
          const btnText = isHandoff ? "지시서 복사" : "복사";
          const toastMsg = isHandoff
            ? "안티그래비티 전달용 지시서를 복사했습니다."
            : "내용을 복사했습니다.";
          out.push(
            `<div class="st-local-cmd-block" data-cmd-key="${esc(copyKey)}">` +
              `<div class="st-local-cmd-bar">` +
                `<span class="st-local-cmd-lang">${esc(label)}</span>` +
                `<span class="st-local-cmd-acts">` +
                  `<button type="button" class="${btnCls}" data-st="copy-text" data-cmd-key="${esc(copyKey)}" data-toast="${esc(toastMsg)}">${esc(btnText)}</button>` +
                `</span>` +
              `</div>` +
              `<pre class="st-md-code st-local-cmd-pre"><code>${esc(codeText)}</code></pre>` +
            `</div>`
          );
        } else {
          out.push(`<pre class="st-md-code"><code>${esc(codeText)}</code></pre>`);
        }
        continue;
      }
      lastNonEmptyLine = trim;
      // 2) Horizontal rule ---
      if (/^[-*_]{3,}$/.test(trim)) {
        out.push(`<hr class="st-md-hr">`);
        i += 1;
        continue;
      }
      // 3) Headings #, ##, ###
      const hm = trim.match(/^(#{1,4})\s+(.+)$/);
      if (hm) {
        const lvl = Math.min(4, hm[1].length);
        let idAttr = "";
        if (withJump && lvl <= 3 && jumpItems.length < 8) {
          const secId = `stMdSec-${jumpItems.length + 1}`;
          const plain = hm[2]
            .replace(/\[([^\]]+)\]\([^)]+\)/g, "$1")
            .replace(/[`*_~]/g, "")
            .replace(/\s+/g, " ")
            .trim();
          if (plain) {
            const label = plain.length > 22 ? `${plain.slice(0, 21)}…` : plain;
            jumpItems.push({ id: secId, label, full: plain });
            idAttr = ` id="${secId}"`;
          }
        }
        out.push(`<h${lvl + 1}${idAttr} class="st-md-h st-md-h${lvl}">${stMdInline(hm[2])}</h${lvl + 1}>`);
        i += 1;
        continue;
      }
      // 4) Markdown table — 채팅·보고서에서는 좁은 표 대신 자연스러운 문단형 설명으로 풀어 가독성을 높인다.
      if (
        trim.includes("|") &&
        i + 1 < lines.length &&
        /^\s*\|?[\s:-]+\|[\s|:-]*$/.test(lines[i + 1].trim())
      ) {
        const splitCells = (row) =>
          row
            .trim()
            .replace(/^\|/, "")
            .replace(/\|$/, "")
            .split("|")
            .map((c) => c.trim());
        const headers = splitCells(line);
        i += 2;
        const bodyRows = [];
        while (i < lines.length && lines[i].trim().includes("|")) {
          bodyRows.push(splitCells(lines[i]));
          i += 1;
        }
        if (opts && opts.proseTables === false) {
          const th = headers.map((h) => `<th>${stMdInline(h)}</th>`).join("");
          const tb = bodyRows
            .map((r) => `<tr>${headers.map((_, ci) => `<td>${stMdInline(r[ci] || "")}</td>`).join("")}</tr>`)
            .join("");
          out.push(`<div class="st-md-table-wrap"><table class="st-md-table"><thead><tr>${th}</tr></thead><tbody>${tb}</tbody></table></div>`);
        } else {
          const itemsHtml = bodyRows
            .map((r) => {
              const first = (r[0] || "").trim();
              const rest = [];
              for (let ci = 1; ci < headers.length; ci += 1) {
                const val = (r[ci] || "").trim();
                if (!val) continue;
                const key = (headers[ci] || "").replace(/^\*+|\*+$/g, "").trim();
                rest.push({ key, val });
              }
              if (!first && !rest.length) return "";
              if (rest.length === 1) {
                const item = rest[0];
                const prefix = first ? `<strong>${stMdInline(first)}</strong>` : "";
                const keyPart = item.key && !/^(내용|설명|요약|값)$/.test(item.key)
                  ? `<span class="st-md-prose-key">${stMdInline(item.key)}</span> `
                  : "";
                return `<p class="st-md-prose-row">${prefix}${prefix ? " — " : ""}${keyPart}${stMdInline(item.val)}</p>`;
              }
              const headHtml = first
                ? `<p class="st-md-prose-head"><strong>${stMdInline(first)}</strong></p>`
                : "";
              const linesHtml = rest
                .map(({ key, val }) => {
                  const keyHtml = key ? `<span class="st-md-prose-key">${stMdInline(key)}</span> ` : "";
                  return `<p class="st-md-prose-line">${keyHtml}${stMdInline(val)}</p>`;
                })
                .join("");
              return `<div class="st-md-prose-item">${headHtml}${linesHtml}</div>`;
            })
            .filter(Boolean)
            .join("");
          if (itemsHtml) {
            out.push(`<div class="st-md-prose-table">${itemsHtml}</div>`);
          }
        }
        continue;
      }
      // 5) Blockquote >
      if (trim.startsWith(">")) {
        const q = [];
        while (i < lines.length && lines[i].trim().startsWith(">")) {
          q.push(stMdInline(lines[i].trim().replace(/^>\s?/, "")));
          i += 1;
        }
        out.push(`<blockquote class="st-md-quote">${q.join("<br>")}</blockquote>`);
        continue;
      }
      // 5.5) Standalone capture image block(s): must run BEFORE unordered-list check so V2 `- name.png : /api/v1/attachments/...` & `- ![alt](url)` render as galleries instead of raw `<li>` items.
      if (stTryParseStandaloneImageLine(trim)) {
        const figs = [];
        while (i < lines.length) {
          const parsedImg = stTryParseStandaloneImageLine(lines[i].trim());
          if (!parsedImg) break;
          figs.push(stRenderImageFigureHtml(parsedImg.alt, parsedImg.url));
          i += 1;
        }
        out.push(`<div class="st-pics st-md-pics">${figs.join("")}</div>`);
        continue;
      }
      // 6) Unordered list
      if (/^[-*•]\s+/.test(trim)) {
        const items = [];
        while (
          i < lines.length &&
          /^[-*•]\s+/.test(lines[i].trim()) &&
          !stTryParseStandaloneImageLine(lines[i].trim())
        ) {
          items.push(`<li>${stMdInline(lines[i].trim().replace(/^[-*•]\s+/, ""))}</li>`);
          i += 1;
        }
        out.push(`<ul class="st-md-ul">${items.join("")}</ul>`);
        continue;
      }
      // 7) Ordered list (preserve starting number so 2./3./4. after sub-bullets never reset to 1.)
      if (/^\d+\.\s+/.test(trim)) {
        const startNum = Number((trim.match(/^(\d+)\.\s+/) || [])[1] || 1);
        const startAttr = startNum > 1 ? ` start="${startNum}"` : "";
        const items = [];
        while (i < lines.length && /^\d+\.\s+/.test(lines[i].trim())) {
          items.push(`<li>${stMdInline(lines[i].trim().replace(/^\d+\.\s+/, ""))}</li>`);
          i += 1;
        }
        out.push(`<ol class="st-md-ol"${startAttr}>${items.join("")}</ol>`);
        continue;
      }
      // 8) Paragraph
      const para = [];
      while (
        i < lines.length &&
        lines[i].trim() &&
        !lines[i].trim().startsWith("```") &&
        !/^(#{1,4})\s+/.test(lines[i].trim()) &&
        !/^[-*_]{3,}$/.test(lines[i].trim()) &&
        !lines[i].trim().startsWith(">") &&
        !/^[-*•]\s+/.test(lines[i].trim()) &&
        !/^\d+\.\s+/.test(lines[i].trim()) &&
        !stTryParseStandaloneImageLine(lines[i].trim())
      ) {
        para.push(stMdInline(lines[i].trim()));
        i += 1;
      }
      out.push(`<p class="st-md-p">${para.join("<br>")}</p>`);
    }
    if (withJump && jumpItems.length >= 3) {
      const chips = jumpItems
        .map((item) => `<button type="button" class="st-md-jump-btn" data-st="md-jump" data-target="${esc(item.id)}" title="${esc(item.full)}">${esc(item.label)}</button>`)
        .join("");
      return `<nav class="st-md-jump" aria-label="보고서 섹션 바로 이동"><span class="st-md-jump-label">바로 이동</span>${chips}</nav>${out.join("")}`;
    }
    return out.join("");
  }

  function stBuildLegacyConsultMd(fin) {
    if (!fin || typeof fin !== "object") return "";
    const pkt = fin.packet || fin;
    const parts = [];
    if (pkt.short_rationale) {
      parts.push(`### 쉬운 요약\n${String(pkt.short_rationale).trim()}`);
    }
    const inc = (pkt.scope && Array.isArray(pkt.scope.include) ? pkt.scope.include : pkt.proposed_scope) || [];
    if (inc.length) {
      parts.push(`### 핵심 항목 · 체크리스트\n${inc.map((s, idx) => `${idx + 1}. ${String(s).trim()}`).join("\n")}`);
    }
    const risks = Array.isArray(pkt.risks) ? pkt.risks : [];
    if (risks.length) {
      parts.push(`### 주의할 점\n${risks.map((r) => `- ${String((r && r.statement) || r).trim()}`).join("\n")}`);
    }
    return parts.join("\n\n");
  }

  // ---------- 연속 티키타카 대화 실타래 (1차 ~ 현재 회차 요약 + 전체 회차 요약 펼치기) ----------
  function stExtractCorePromptClean(desc, fallbackTitle) {
    const src = String(desc || "").trim();
    if (!src) return String(fallbackTitle || "").trim();
    // 반드시 [이전 대화 맥락]·[첨부] 등 후행 맥락 블록을 먼저 잘라낸 뒤 [대표님 답변·추가 지시]/[대표님 원문]을 찾는다.
    // 그렇지 않으면 이전 대화 맥락 속에 인용된 직전 "[대표님 답변·추가 지시]"가 lastIndexOf에 잡혀 방금 보낸 말이 사라진다.
    let active = src;
    for (const sm of [
      "[이전 대화 맥락",
      "[이전 작업 ID:",
      "[원래 지시 내용]",
      "[직전 보고·질문 내용]",
      "[직전 보고·질문 핵심]",
      "[직전 멈춤·회의 질문]",
      "[실시간 프로젝트 ",
      "[첨부 ",
    ]) {
      const pos = active.indexOf(sm);
      if (pos > 0) active = active.slice(0, pos);
    }
    let picked = active;
    for (const mk of ["[대표님 답변·추가 지시]", "[대표님 원문]"]) {
      const idx = active.lastIndexOf(mk);
      if (idx !== -1) {
        picked = active.slice(idx + mk.length).trim();
        break;
      }
    }
    const cleaned = picked
      .replace(/^\[(?:기획·상담·체크리스트 전용|재시작 자동 이어받기|타 프로젝트 자율 인계|다시 맡김)[^\]]*\]\s*/g, "")
      .replace(/^\[「[^\]]+」 건에 대한 대표 의견\]\s*/, "")
      .trim();
    return cleaned || String(fallbackTitle || "").trim();
  }

  function stCleanSummaryInline(raw) {
    return String(raw || "")
      .replace(/\[\[V2_CHOICES_START\]\][\s\S]*?(?:\[\[V2_CHOICES_END\]\]|$)/g, "")
      .replace(/\[\[V2_CEO_SUMMARY_(?:START|END)\]\]/g, "")
      .replace(/!\[[^\]]*\]\([^)]+\)/g, "")
      .replace(/\(\s*\[[^\]]+\]\((?:file:\/\/\/|https?:\/\/)[^)]+\)\s*\)/g, "")
      .replace(/\[([^\]]+)\]\([^)]+\)/g, "$1")
      .replace(/\(\s*https?:\/\/[^\s)]+\s*\)/g, "")
      .replace(/file:\/\/\/[^\s)]+/g, "")
      .replace(/https?:\/\/(?:www\.)?([^/\s?#]+)[^\s)]*/g, "$1 링크")
      .replace(/\*\*|__|~~|`+/g, "")
      .replace(/\*([^*\n]+)\*/g, "$1")
      .replace(/\s+/g, " ")
      .trim();
  }

  function stClipSummary(text, maxLen) {
    const s = String(text || "").trim();
    if (!s || s.length <= maxLen) return s;
    return `${s.slice(0, maxLen - 1).replace(/[\s,·:—\-]+$/, "")}…`;
  }

  function stIsSideMemoryOrRoutineTitle(titleText) {
    return /^(?:기억 저장|루틴 등록)\s*:/.test(String(titleText || "").trim());
  }

  function stBuildJobThread(targetJob) {
    if (!targetJob || targetJob.demo) return { chain: targetJob ? [targetJob] : [], currentIndex: 0, rootId: targetJob ? targetJob.id : "" };
    const all = (st.jobs || [])
      .filter((x) => x && !x.demo)
      .slice()
      .sort((a, b) => Number(a.createdAt || 0) - Number(b.createdAt || 0));
    const byId = new Map();
    const coreById = new Map();
    const plainById = new Map();
    all.forEach((x) => {
      const pt = stCleanSummaryInline(stPlainTitle(x));
      byId.set(x.id, x);
      plainById.set(x.id, pt);
      coreById.set(x.id, stExtractCorePromptClean(x.description, pt));
    });

    const findParent = (job) => {
      if (!job) return null;
      const origin = st.sentOriginByTaskId && st.sentOriginByTaskId.get(job.id);
      if (origin && origin.fromJobId && byId.has(origin.fromJobId) && origin.fromJobId !== job.id) {
        return byId.get(origin.fromJobId);
      }
      const dFull = String(job.description || "");
      if (!dFull) return null;
      const d = dFull.split("[원래 지시 내용]")[0];
      const jCat = Number(job.createdAt || 0);

      const mFull =
        d.match(/\[이전 작업 ID:\s*([0-9a-f-]{20,64})\]/i) ||
        d.match(/(?:이전 작업|직전 작업|원본 과제)\s*\((?:ID:\s*)?([0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12})/i);
      if (mFull && byId.has(mFull[1]) && mFull[1] !== job.id) {
        return byId.get(mFull[1]);
      }

      const mPref = d.match(/(?:이전 작업|직전 작업|원본 과제)[\s(]+([0-9a-f]{8})\b/i);
      if (mPref) {
        const pref = mPref[1].toLowerCase();
        const cands = all.filter((x) => x.id !== job.id && x.id.toLowerCase().startsWith(pref) && Number(x.createdAt || 0) < jCat);
        if (cands.length) return cands[cands.length - 1];
      }

      const mCtx =
        d.match(/이전 대화 맥락(?:\s*·\s*|\()「([^」]+)」/) ||
        d.match(/\[「([^」]+)」 건에 대한 대표 의견\]/);
      const targetTitle = mCtx ? stCleanSummaryInline(mCtx[1]) : "";
      if (targetTitle && targetTitle !== "[대표님 답변·추가 지시]") {
        const exact = all.filter(
          (x) =>
            x.id !== job.id &&
            Number(x.createdAt || 0) < jCat &&
            (plainById.get(x.id) === targetTitle || stCleanSummaryInline(x.title) === targetTitle)
        );
        const sameProj = exact.filter((x) => x.projectId === job.projectId);
        if (sameProj.length) return sameProj[sameProj.length - 1];
        if (exact.length) return exact[exact.length - 1];
      }

      const mPrevReq = d.match(/-\s*직전 요청 핵심:\s*(.+)/);
      const prevSnippet = mPrevReq ? mPrevReq[1].trim().slice(0, 36) : "";
      if (prevSnippet && prevSnippet.length >= 6) {
        let byCore = all.filter(
          (x) => x.id !== job.id && Number(x.createdAt || 0) < jCat && (coreById.get(x.id) || "").startsWith(prevSnippet)
        );
        if (!stIsSideMemoryOrRoutineTitle(targetTitle)) {
          const nonSide = byCore.filter((x) => !stIsSideMemoryOrRoutineTitle(plainById.get(x.id)));
          if (nonSide.length) byCore = nonSide;
        }
        const sameProj = byCore.filter((x) => x.projectId === job.projectId);
        if (sameProj.length) return sameProj[sameProj.length - 1];
        if (byCore.length) return byCore[byCore.length - 1];
      }

      if (targetTitle && targetTitle !== "[대표님 답변·추가 지시]" && targetTitle.length >= 8) {
        const pref20 = targetTitle.slice(0, 20);
        const prefM = all.filter((x) => {
          if (x.id === job.id || Number(x.createdAt || 0) >= jCat) return false;
          const xp = plainById.get(x.id) || "";
          return xp.startsWith(pref20) || (xp.length >= 12 && targetTitle.startsWith(xp.slice(0, 20)));
        });
        const sameP2 = prefM.filter((x) => x.projectId === job.projectId);
        if (sameP2.length) return sameP2[sameP2.length - 1];
        if (prefM.length) return prefM[prefM.length - 1];
      }
      return null;
    };

    const parentOf = new Map();
    const childrenOf = new Map();
    all.forEach((x) => {
      const p = findParent(x);
      if (p && p.id !== x.id) {
        parentOf.set(x.id, p);
        if (!childrenOf.has(p.id)) childrenOf.set(p.id, []);
        childrenOf.get(p.id).push(x);
      }
    });

    const ancestors = [targetJob];
    const seen = new Set([targetJob.id]);
    let cur = targetJob;
    while (true) {
      const p = parentOf.get(cur.id) || findParent(cur);
      if (!p || seen.has(p.id)) break;
      seen.add(p.id);
      ancestors.push(p);
      cur = p;
    }
    ancestors.reverse();

    let tail = targetJob;
    while (true) {
      const kids = childrenOf.get(tail.id) || [];
      if (!kids.length) break;
      const mainKids = kids.filter((k) => !stIsSideMemoryOrRoutineTitle(plainById.get(k.id)));
      const pickPool = mainKids.length ? mainKids : kids;
      const nextKid = pickPool[pickPool.length - 1];
      if (!nextKid || seen.has(nextKid.id)) break;
      seen.add(nextKid.id);
      ancestors.push(nextKid);
      tail = nextKid;
    }

    const currentIndex = Math.max(0, ancestors.findIndex((x) => x.id === targetJob.id));
    const rootId = ancestors[0] ? ancestors[0].id : targetJob.id;
    return { chain: ancestors, currentIndex, rootId };
  }

  function stSplitKoreanSentences(text) {
    const src = String(text || "").trim();
    if (!src) return [];
    const parts = src.split(/(?<![0-9]\.)(?<=[.!?])\s+(?=[가-힣A-Z"'‘“①②③\[(]|[0-9]+[^.)])/);
    return parts.map((p) => p.trim()).filter(Boolean);
  }

  function stSoftenWorkerDirective(sentence) {
    return String(sentence || "")
      .replace(/^(?:이전|직전)\s*(?:대화\s*맥락|작업)(?:\([^)]*\))?(?:에서|의\s*후속\s*(?:지시|조사\s*요청)(?:로|이다\.?)?)\s*/g, "")
      .replace(/^대표님이\s+/g, "")
      .replace(/(?:(?:정리해|분석해|점검해|확인해|파악해|검토해|작성해|조사하여|조회하여|정리|분석|점검)[·,\s]+)?보고(?:하세요|하라|한다|할 것)\.?$/g, " 요청")
      .replace(/(?:딥리서치|서칭·분석|분석)하라\.?$/g, " 분석 요청")
      .replace(/(?:구현·수정 및 검증하세요|이어서 진행하고 결과를 보고하세요|수행하세요)\.?$/g, " 진행 요청")
      .replace(/통과시키세요\.?$/g, " 수정·재검증 요청")
      .replace(/제시한다\.?$/g, " 제시 요청")
      .replace(/영구 기억으로 저장한다\.?$/g, "영구 기억 저장")
      .replace(/기억으로 저장한다\.?$/g, "기억 저장")
      .replace(/정기 루틴을 등록한다\.?$/g, "정기 루틴 등록")
      .replace(/\s+/g, " ")
      .trim();
  }

  function stSummarizeRequestForThread(turnJob) {
    const plainTitle = stCleanSummaryInline(stPlainTitle(turnJob));
    const desc = String(turnJob.description || "");
    const hasRawMarker = desc.includes("[대표님 원문]");
    let pre = hasRawMarker ? desc.split("[대표님 원문]")[0].trim() : "";
    pre = pre
      .replace(/^\[(?:기획·상담·체크리스트 전용|재시작 자동 이어받기|타 프로젝트 자율 인계|다시 맡김)[^\]]*\]\s*/g, "")
      .replace(/\((?:ID:\s*)?[0-9a-f-]{8,64},\s*['"「]([^'"」]+)['"」]\)/gi, "(「$1」)")
      .replace(/\((?:ID:\s*)?[0-9a-f-]{8,64}\)/gi, "")
      .replace(/코드나 (?:파일|데이터)[을를] (?:절대 )?수정하지 말고[, ]*(?:원탁 회의로 )?/g, "")
      .replace(/코드나 데이터는 절대 수정하지 마세요\.?/g, "")
      .replace(/대표님 눈높이의 쉬운 한국어로 (?:질문 답변·체크리스트·단계별 실행 계획·위험 요소를 )?/g, "")
      .trim();
    const preClean = stCleanSummaryInline(pre);
    const preSents = stSplitKoreanSentences(preClean)
      .filter(
        (s) =>
          !/오배정하지 말고|컨텍스트에 없다면|중복 생성하지 말고|기존 테스트를 약화시키지 말고|절대 수정하지 마세요/.test(s) &&
          !/후속\s*(?:심층\s*)?(?:조사|분석|점검)?\s*요청이다\.?$/.test(s)
      )
      .map(stSoftenWorkerDirective)
      .filter(Boolean);

    const coreRaw = stExtractCorePromptClean(desc, plainTitle);
    const coreClean = stCleanSummaryInline(coreRaw);

    const isGenericTitle =
      !plainTitle ||
      plainTitle.startsWith("[대표님") ||
      /^[0-9]+$/.test(plainTitle) ||
      /^[^\s]+ 링크$/.test(plainTitle) ||
      Boolean(turnJob.pending);

    const reqShortBase = isGenericTitle ? preSents[0] || coreClean || plainTitle : plainTitle;
    const reqShort = stClipSummary(reqShortBase, 70);

    let reqExpanded = plainTitle;
    if (isGenericTitle) {
      reqExpanded = stClipSummary(preSents.slice(0, 2).join(" ") || coreClean || plainTitle, 155);
    } else if (preSents.length) {
      const detail = preSents[0];
      if (detail && detail !== plainTitle && detail.length > plainTitle.length + 10) {
        reqExpanded = stClipSummary(detail, 155);
      } else if (preSents[1]) {
        reqExpanded = stClipSummary(`${plainTitle} — ${preSents[1]}`, 155);
      }
    } else if (
      coreClean &&
      coreClean !== plainTitle &&
      coreClean.length >= 10 &&
      !/^[0-9]+$/.test(coreClean) &&
      !/링크$/.test(coreClean)
    ) {
      reqExpanded = stClipSummary(`${plainTitle} — ${coreClean}`, 155);
    }

    return { reqShort: reqShort || "요청 확인 중", reqExpanded: reqExpanded || reqShort || "요청 확인 중" };
  }

  function stSummarizeConsultMarkdown(markdown, actorName) {
    const src = String(markdown || "")
      .replace(/\[\[V2_CHOICES_START\]\][\s\S]*?(?:\[\[V2_CHOICES_END\]\]|$)/g, "")
      .trim();
    if (!src) {
      return { short: `${actorName} 보고 완료`, expanded: `${actorName} 보고 완료` };
    }
    const topLines = [];
    let headingCount = 0;
    let inCode = false;
    for (const rawLine of src.split("\n")) {
      const ln = rawLine.trim();
      if (ln.startsWith("```")) {
        inCode = !inCode;
        continue;
      }
      if (inCode || !ln) continue;
      if (/^[-*_]{3,}$/.test(ln) || ln.startsWith("|")) {
        if (topLines.length) break;
        continue;
      }
      if (ln.startsWith("#")) {
        headingCount += 1;
        if (/쉬운 비유|쉬운 요약|핵심 요약|결론 요약/.test(ln)) continue;
        if (topLines.length || headingCount >= 2) break;
        continue;
      }
      const cleaned = stCleanSummaryInline(ln.replace(/^(?:[-*•>]|\d+[.)])\s*/, ""));
      if (cleaned) topLines.push(cleaned);
      if (topLines.length >= 6) break;
    }

    const sents = [];
    topLines.forEach((ln) => {
      stSplitKoreanSentences(ln).forEach((s) => {
        if (!s) return;
        if (/^지금 대표님 질문의 핵심은 .+입니다\.?$/.test(s)) return;
        if (/^군더더기 빼고 .+보고드립니다\.?$/.test(s)) return;
        if (/(?:비유하면|정리하면|요약하면) (?:이렇습니다|다음과 같습니다)\.?$/.test(s)) return;
        sents.push(s);
      });
    });

    if (!sents.length) {
      const fb = stClipSummary(stCleanSummaryInline(src), 84) || `${actorName} 보고 완료`;
      return { short: fb, expanded: fb };
    }

    const stripLead = (s, stripConj) => {
      let out = String(s || "")
        .replace(/^(?:결론부터 말씀드리면|결론적으로 말씀드리면|결론적으로|핵심부터 말씀드리면|요약하면)[, ]*/g, "")
        .replace(/^지금까지 나눈 모든 대화 기록을 (?:전부 )?열어 확인해 보니[, ]*/g, "")
        .trim();
      if (stripConj) {
        out = out.replace(/^(?:하지만|다만|그러나|그런데|그래서|따라서|참고로|또한|아울러|특히|그리고|더 반가운 사실은)[, ]+/g, "").trim();
      }
      return out;
    };

    let bestIdx = 0;
    let bestScore = -999;
    sents.forEach((s, idx) => {
      let sc = idx === 0 ? 2 : 0;
      if (/결론부터|결론적으로|추천|정답입니다|압축됩니다|가능합니다|저장했습니다|등록했습니다|완료했습니다|파악했습니다|찾아냈습니다|갈아 끼웠습니다|뿐입니다|비추천|문제가 있습니다|아닙니다/.test(s)) {
        sc += 10;
      }
      if (/똑같습니다|곡괭이 장수|포장마차가 아니라|붕어빵/.test(s)) {
        sc -= 6;
      }
      if (sc > bestScore) {
        bestScore = sc;
        bestIdx = idx;
      }
    });

    const short = stClipSummary(stripLead(sents[bestIdx], true), 84) || `${actorName} 보고 완료`;
    const nonMetaphor = sents.filter((s) => !/똑같습니다|곡괭이 장수|포장마차가 아니라/.test(s));
    const pool = nonMetaphor.length ? nonMetaphor : sents;
    const picked = [];
    for (let i = 0; i < pool.length && picked.length < 2; i += 1) {
      picked.push(stripLead(pool[i], picked.length === 0));
    }
    const bestClean = stripLead(sents[bestIdx], false);
    if (bestClean && !picked.some((p) => p.includes(bestClean.slice(0, 18)))) {
      if (picked.length >= 2) picked[picked.length - 1] = stripLead(sents[bestIdx], picked.length === 1);
      else picked.push(stripLead(sents[bestIdx], picked.length === 0));
    }
    const expanded = stClipSummary(picked.join(" "), 220) || short;
    return { short, expanded };
  }

  function stSummarizeThreadTurn(turnJob) {
    const { reqShort, reqExpanded } = stSummarizeRequestForThread(turnJob);
    const emp = stEmp(turnJob.employeeId);
    const actorName = emp ? stShortName(emp) : stName(ST_CHIEF);
    const cachedDetail = st.threadRunCache && turnJob.runId ? st.threadRunCache.get(turnJob.runId) : null;

    let replyShort = "";
    let replyExpanded = "";
    let replyTone = "info";

    if (turnJob.consultCompleted && turnJob.consultReport) {
      const parsed = stParseConsultReportAndChoices(turnJob.consultReport);
      const repSum = stSummarizeConsultMarkdown(parsed.markdown, actorName);
      replyShort = repSum.short;
      replyExpanded = repSum.expanded;
      replyTone = "ok";
    } else if (stIsRealStuck(turnJob)) {
      const fd = stExtractFailureDetail(turnJob, cachedDetail, {});
      const head = stCleanSummaryInline(fd.headline) || "작업 중 확인이 필요합니다";
      replyShort = `막힘 — ${stClipSummary(head, 74)}`;
      const workerLine = fd.workerSummary ? stSplitKoreanSentences(stCleanSummaryInline(fd.workerSummary))[0] || "" : "";
      replyExpanded =
        workerLine && workerLine !== head && !head.includes(workerLine.slice(0, 16))
          ? stClipSummary(`막힘 — ${head} (${workerLine})`, 210)
          : stClipSummary(`막힘 — ${head}`, 210);
      replyTone = "warn";
    } else if (turnJob.status === "done") {
      replyTone = "ok";
      const rcpt = cachedDetail && cachedDetail.receipt ? cachedDetail.receipt : null;
      const w1 = rcpt && rcpt.line1_what ? stCleanSummaryInline(String(rcpt.line1_what).replace(/^①\s*무엇을 바꿨나:\s*/, "")) : "";
      const w2 = rcpt && rcpt.line2_verified ? stCleanSummaryInline(String(rcpt.line2_verified).replace(/^②\s*어떻게 확인했나:\s*/, "")) : "";
      replyShort = w1 ? stClipSummary(w1, 84) : `${actorName} 작업 및 자동 검증 완료`;
      replyExpanded = w1
        ? stClipSummary(w2 ? `${w1} (검증: ${w2})` : w1, 215)
        : stClipSummary(stCleanSummaryInline(stLeadText(turnJob, null)) || `${actorName} 작업 및 자동 검증 완료`, 215);
    } else {
      replyTone = "info";
      const pct = Math.floor(turnJob.progress || 0);
      const stage = stCleanSummaryInline(turnJob.stageLabel || "진행 중");
      replyShort = `${stage} (${pct}%)`;
      const leadClean = stCleanSummaryInline(stLeadText(turnJob, null));
      replyExpanded = leadClean ? stClipSummary(`${leadClean} (${stage} · ${pct}%)`, 180) : replyShort;
    }

    return {
      reqShort,
      reqExpanded,
      actorId: turnJob.employeeId || ST_CHIEF,
      actorName,
      timeAgo: stTimeAgo(turnJob.createdAt),
      replyShort,
      replyExpanded,
      replyTone,
    };
  }

  async function stHydrateThreadRuns(chain) {
    if (!Array.isArray(chain) || !chain.length) return;
    if (!st.threadRunCache) st.threadRunCache = new Map();
    const missing = chain.filter((t) => t && t.runId && stRunCacheNeedsRefresh(t, st.threadRunCache.get(t.runId)));
    if (!missing.length) return;
    await Promise.all(
      missing.map(async (t) => {
        try {
          const d = await api(`/api/v1/runs/${stEnc(t.runId)}`);
          if (d) st.threadRunCache.set(t.runId, d);
        } catch (_) {}
      })
    );
    const host = document.getElementById("stThreadHost");
    const curJob = st.openJobId ? st.jobs.find((x) => x.id === st.openJobId) : null;
    if (host && curJob) {
      const nextThread = stBuildJobThread(curJob);
      if (nextThread.chain.length >= 2) {
        host.innerHTML = stRenderThreadInnerHtml(curJob, nextThread);
      }
    }
  }

  function stRenderThreadInnerHtml(curJob, threadInfo) {
    const { chain, currentIndex, rootId } = threadInfo;
    if (!chain || chain.length < 2) return "";
    if (!st.threadExpandedRoots) st.threadExpandedRoots = new Set();
    const isExpanded = st.threadExpandedRoots.has(rootId);
    const digests = chain.map((t, idx) => ({ job: t, idx, sum: stSummarizeThreadTurn(t) }));

    const renderCompactTurn = (d, badgeSuffix = "") => {
      const isCur = d.job.id === curJob.id;
      return `<li class="st-th-sum-item${isCur ? " is-current" : ""}">
        <button type="button" class="st-th-row" data-st="${isCur ? "toggle-thread-full" : "thread-jump"}" data-root="${esc(rootId)}" data-job="${esc(d.job.id)}" title="${isCur ? "현재 보고 있는 회차 (누르면 전체 회차 요약 펼침)" : "누르면 이 회차 보고서 카드로 이동"}">
          <span class="st-th-turn-badge">${d.idx + 1}차${badgeSuffix}${isCur ? " · 현재" : ""}</span>
          <span class="st-th-pair">
            <span class="st-th-line is-req"><b class="st-th-tag is-req">내 요청 요약</b><span class="st-th-txt">${esc(d.sum.reqShort)}</span></span>
            <span class="st-th-line is-rep is-${d.sum.replyTone}"><b class="st-th-tag is-rep">${esc(d.sum.actorName)} 답변 요약</b><span class="st-th-txt">${esc(d.sum.replyShort)}</span></span>
          </span>
        </button>
      </li>`;
    };

    const renderExpandedTurn = (d) => {
      const isCur = d.job.id === curJob.id;
      return `<li class="st-th-sum-item is-expanded-item${isCur ? " is-current" : ""}">
        <div class="st-th-exp-card">
          <div class="st-th-turn-head">
            <span class="st-th-turn-badge">${d.idx + 1}차${isCur ? " · 현재 열람 중" : ""}</span>
            <span class="st-th-turn-time">${esc(d.sum.timeAgo)}</span>
            ${
              isCur
                ? ""
                : `<button type="button" class="st-th-open-card" data-st="thread-jump" data-job="${esc(d.job.id)}">이 회차 보고서 열기</button>`
            }
          </div>
          <div class="st-th-pair is-expanded">
            <div class="st-th-line is-req"><b class="st-th-tag is-req">내 요청 요약</b><span class="st-th-txt">${esc(d.sum.reqExpanded)}</span></div>
            <div class="st-th-line is-rep is-${d.sum.replyTone}"><b class="st-th-tag is-rep">${esc(d.sum.actorName)} 답변 요약</b><span class="st-th-txt">${esc(d.sum.replyExpanded)}</span></div>
          </div>
        </div>
      </li>`;
    };

    let listItemsHtml = "";
    if (isExpanded) {
      listItemsHtml = digests.map(renderExpandedTurn).join("");
    } else if (digests.length <= 4) {
      listItemsHtml = digests.map((d) => renderCompactTurn(d, "")).join("");
    } else {
      const keepSet = new Set([0, currentIndex, digests.length - 2, digests.length - 1]);
      const sortedKeep = Array.from(keepSet)
        .filter((i) => i >= 0 && i < digests.length)
        .sort((a, b) => a - b);
      const chunks = [];
      let prevIdx = -1;
      for (const k of sortedKeep) {
        if (prevIdx !== -1 && k - prevIdx > 1) {
          const gapStart = prevIdx + 1;
          const gapEnd = k - 1;
          const gapCount = gapEnd - gapStart + 1;
          const gapLabel = gapStart === gapEnd ? `${gapStart + 1}차 경과` : `${gapStart + 1}~${gapEnd + 1}차 경과`;
          chunks.push(`<li class="st-th-sum-item is-mid">
            <button type="button" class="st-th-mid-btn" data-st="toggle-thread-full" data-root="${esc(rootId)}">
              <span class="st-th-turn-badge">${gapLabel}</span>
              <span class="st-th-sum-mid">중간 대화 ${gapCount}건 생략됨 <i>(눌러서 전체 ${digests.length}회 요약 펼치기)</i></span>
            </button>
          </li>`);
        }
        const suffix = k === 0 ? " 시작" : k === digests.length - 1 ? " 최신" : "";
        chunks.push(renderCompactTurn(digests[k], suffix));
        prevIdx = k;
      }
      listItemsHtml = chunks.join("");
    }

    return `<section class="st-thread-box${isExpanded ? " is-expanded" : ""}" aria-label="연속 대화 핵심 요약">
      <div class="st-thread-head">
        <div class="st-thread-title">
          <span class="st-thread-pill">연속 대화 ${chain.length}회 중 ${currentIndex + 1}차</span>
          <strong>${isExpanded ? `전체 ${chain.length}회 요청 · 답변 핵심 요약` : "지금까지의 대화 흐름 요약"}</strong>
        </div>
        <button type="button" class="st-thread-toggle" data-st="toggle-thread-full" data-root="${esc(rootId)}" aria-expanded="${isExpanded}">
          ${isExpanded ? "간단히 접기 ▴" : `전체 회차 요약 펼치기 (${chain.length}건) ▾`}
        </button>
      </div>
      <ul class="st-th-sum-list${isExpanded ? " is-expanded" : ""}">${listItemsHtml}</ul>
    </section>`;
  }

  function stRenderModal() {
    const m = st.dom.modal;
    if (!m) return;
    stClearFiles();
    const closeBtn = `<button type="button" class="st-modal-x" data-st="back" aria-label="닫기" title="닫기 (Esc)">×</button>`;
    const sec = (n, title, note, body) =>
      `<section class="st-box" data-sec="${n}"><h3><b>${n}</b>${title}${note ? `<small>${note}</small>` : ""}</h3>${body}</section>`;
    if (st.openEmpId) {
      const emp = stEmp(st.openEmpId);
      if (!emp) {
        stCloseModal();
        return;
      }
      const name = stShortName(emp);
      const isChief = emp.id === ST_CHIEF;
      const mine = st.jobs.filter((j) => j.employeeId === emp.id).sort((a, b) => Number(b.createdAt) - Number(a.createdAt));
      const projIds = Object.keys(st.owner).filter((pid) => st.owner[pid] === emp.id);
      const projNames = st.projects.filter((p) => projIds.includes(p.id)).map((p) => p.name);
      const now = mine.find((j) => j.status === "working");
      let lead = now
        ? `${stJosa(name, "은", "는")} 지금 전장에서 「${stPlainTitle(now)}」 일을 하고 있습니다.`
        : `${stJosa(name, "은", "는")} 지금 마을에서 쉬고 있습니다.`;
      if (isChief) lead = `${stJosa(name, "은", "는")} 대표님의 지시를 받아 대원들에게 일을 나눠 주고, 끝나면 대표님께 보고합니다.`;
      st.modalSig = `emp|${emp.id}|${projNames.join(",")}|${mine.map(stModalSig).join(",")}`;
      const jobsHtml = `<ul class="st-rows st-rows-inline">${mine.length ? mine.map(stRowHtml).join("") : `<li class="st-empty-row">아직 맡은 일이 없습니다.</li>`}</ul>`;
      const order = isChief
        ? sec(1, `${esc(name)}에게 물어보기 · 일 시키기`, "자동 분류 · 최대 5건 동시 병렬", stOpinionForm({
            projectId: "__auto__",
            pickProject: true,
            allowAutoClassify: true,
            label: "물어보기 또는 시킬 일",
            placeholder: "예) 쿠팡트래픽 테스트 체크리스트 짜줘 / 멀티테넌트 설계해 줘 / 해비실 로그인 고쳐줘\n(질문·기획은 엘빈이 정리해 보고하고, 코드 수정은 역할별 전문 직원에게 자동 분배합니다)",
            submit: `${name}에게 보내기`,
          }))
        : "";
      m.innerHTML = `
        <header class="st-modal-head st-modal-head-emp">
          <div class="st-modal-title"><span class="st-chip st-chip-info">${isChief ? "총괄" : "대원 정보"}</span><h2>${esc(emp.display_name)}</h2>
            <p>${projNames.length ? `담당 프로젝트: ${esc(projNames.join(", "))}` : (isChief ? "전 프로젝트 총괄 오케스트레이터" : `전담 역할: ${esc(ST_ROLE_BY_ID[String(emp.id || "").toLowerCase()] || "전문 대원")} (전 프로젝트 자동 분배)`)}</p></div>
          ${stAiForm(emp)}
          ${closeBtn}
        </header>
        <div class="st-modal-body">
          <div class="st-emp">${stAvatar(emp.id, 96, 72, "st-emp-av")}<p class="st-lead">${esc(lead)}</p></div>
          ${order}
          ${sec(isChief ? 2 : 1, "맡은 일", `${mine.length}건`, jobsHtml)}
          ${isChief ? "" : sec(2, `${esc(name)}에게 일 요청하기`, `보고는 ${esc(stName(ST_CHIEF))}이 합니다`, stOpinionForm({
            projectId: projIds[0] || state.projectId || (st.projects[0] && st.projects[0].id) || "",
            pickProject: true,
            assignTo: emp.id,
            label: "요청할 일",
            placeholder: `${name}에게 맡길 일을 적어 주세요. 첫 줄이 제목이 됩니다.`,
            submit: `${name}에게 요청하기`,
          }))}
        </div>`;
      stRestoreDraft();
      if (isChief && st.lastAutoClarify) {
        stRenderAutoClarifyBox(m.querySelector("#stAutoClarify"));
      }
      if (!m.open) m.showModal();
      if (isChief && st.chiefDirect) stLoadElvinChat(false);
      return;
    }
    const j = st.jobs.find((x) => x.id === st.openJobId);
    if (!j) {
      stCloseModal();
      return;
    }
    const emp = stEmp(j.employeeId);
    const pct = Math.floor(j.progress);
    const acked = st.acked.has(j.id);
    const kind = stStateKind(j);
    const bucketKo = { given: "맡긴 일", working: "진행 중", approval: "확인 대기", done: "완료" }[stBucket(j)];
    const state2 = stStateText(j);
    let ackBtn = "";
    if (j.status === "done") ackBtn = acked ? "확인 취소 (확인 대기로 되돌리기)" : "확인 완료";
    else if (j.stuck) ackBtn = acked ? "확인 취소 (확인 대기로 되돌리기)" : "확인함 · 완료로 내리기";
    st.modalSig = stModalSig(j);
    const councilInit = stCouncilPendingHtml(j);
    const did = `
      <p class="st-lead st-lead-${kind}" id="stModalLead">${esc(stLeadText(j, null))}</p>
      ${j.status === "working" ? `<div class="st-progress"><i class="st-bar st-bar-big"><u style="width:${pct}%"></u></i><strong>${pct}%</strong></div>` : ""}
      <div id="stModalExtra">${j.demo ? "" : j.pending ? `<p class="st-hint">분류·접수가 끝나는 대로 상세 진행 기록이 자동으로 연결됩니다.</p>` : `<p class="st-hint">자세한 내용을 불러오는 중입니다...</p>`}</div>`;
    const isMasterCard = Boolean(j.isMaster);
    const isConsultCard = Boolean(!isMasterCard && j.consultCompleted && !j.runId);
    const parsedMaster = isMasterCard
      ? stParseConsultReportAndChoices(j.consultReport || "")
      : { markdown: "", choices: [] };
    const parsedConsult = isConsultCard
      ? stParseConsultReportAndChoices(j.consultReport || "")
      : { markdown: "", choices: [] };
    const workerBrief = !isMasterCard && !isConsultCard ? stComputeElvinBrief(j, null, {}) : null;
    const composerChoices = isMasterCard
      ? parsedMaster.choices
      : isConsultCard
        ? parsedConsult.choices
        : (workerBrief && workerBrief.chips) || [];
    const composerQuickChips = composerChoices.length ? stRenderConsultChipsHtml(composerChoices, j.id) : "";
    const threadInfo = stBuildJobThread(j);
    const hasThread = !isMasterCard && threadInfo.chain.length >= 2;
    const threadBoxHtml = hasThread
      ? `<div id="stThreadHost" data-sec="thread">${stRenderThreadInnerHtml(j, threadInfo)}</div>`
      : `<div id="stThreadHost" data-sec="thread" hidden></div>`;
    const masterLive = (j.masterLive || {});
    const masterFailedN = Number(masterLive.failedCount ?? (j.masterMeta && j.masterMeta.failed_count) ?? 0);
    const masterOkN = Number(masterLive.succeededCount ?? (j.masterMeta && j.masterMeta.succeeded_count) ?? 0);
    const modalBodyHtml = isMasterCard
      ? `<div id="stMasterHost" class="st-master-host">${stBuildMasterInitialHtml(j, parsedMaster)}</div>`
      : isConsultCard
        ? `
          ${threadBoxHtml}
          ${sec(
            1,
            `${esc(stName(ST_CHIEF))}의 답변 · 보고서`,
            "읽기 전용 확인 · 파일 수정 없음",
            `<div id="stModalConsultBody" class="st-md">${stMarkdownHtml(parsedConsult.markdown || "보고 내용을 불러오는 중입니다...", { withJump: true })}</div>`
          )}
          <div id="stStudyDrawer" class="st-study-drawer" hidden></div>
          ${stFold(
            "내가 보낸 질문 원문 · 세부 기록 보기",
            `${stDescHtml(j.description, { collapsible: false, jobId: j.id }) || `<div class="st-text">${esc(stPlainTitle(j))}</div>`}<div id="stModalExtra"></div><div id="stModalCouncil"></div>`
          )}
        `
        : `
          ${threadBoxHtml}
          ${sec(1, "작전 명령", "대표님이 보낸 내용", stDescHtml(j.description, { collapsible: true, jobId: j.id }) || `<div class="st-text">${esc(stPlainTitle(j))}</div>`)}
          ${sec(2, "지휘 판단", `<span id="stModalCouncilNote">${esc(councilInit.note)}</span>`, `<div id="stModalCouncil">${councilInit.html}</div>`)}
          ${sec(3, "귀환 보고", "핵심 요약", did)}
          ${sec(4, `${esc(stName(ST_CHIEF))}의 지휘`, "판단 도우미", `<div id="stModalElvin">${stElvinBriefHtml(j, null, {})}</div><div id="stStudyDrawer" class="st-study-drawer" hidden></div>`)}
        `;
    const masterRetryModeBar = "";
    const composerHtml = j.pending
      ? ""
      : `
      <div class="st-modal-composer" id="stModalComposer">
        <div class="st-composer-top">
          ${
            composerQuickChips
              ? `<div id="stModalConsultChips" class="st-quick-chips st-composer-chips">${composerQuickChips}</div>`
              : `<span class="st-composer-label">이어서 말하기 · 바로 지시 <small>Enter 전송 · Shift+Enter 줄바꿈</small></span>`
          }
          <button type="button" class="st-composer-toggle" data-st="toggle-composer" aria-expanded="true" title="입력창 접기/펼치기">입력창 접기</button>
        </div>
        ${masterRetryModeBar}
        <div class="st-composer-body" id="stComposerBody">
          ${stOpinionForm({
            docked: true,
            projectId: j.projectId,
            pickProject: false,
            label: isMasterCard ? "엘빈에게 추가 지시" : isConsultCard ? "이어서 말하기" : "작전 의견",
            placeholder: isMasterCard && masterFailedN > 0
              ? "오류 난 작업의 해결 방향을 적어 보내면 성공한 작업은 두고 오류 건만 다시 돌립니다 · Enter 전송"
              : composerQuickChips
                ? "Tab 키로 위 추천 문구 순환(1→2→3) 또는 바로 답변 입력 · Enter 전송 · Shift+Enter 줄바꿈"
                : "위 보고를 보면서 바로 수정 지시나 다음 방향을 적으세요 · Enter 전송 · Shift+Enter 줄바꿈",
            submit: `${stName(ST_CHIEF)}에게 보내기`,
          })}
        </div>
      </div>`;
    const mobileTabBarHtml = isMasterCard || isConsultCard
      ? ""
      : `
      <nav class="st-mobile-modal-tabs${hasThread ? " has-thread-tab" : ""}" role="tablist" aria-label="보고 구역 전환">
        <button type="button" role="tab" class="st-mm-tab is-active" data-st="mobile-modal-tab" data-mtab="result" aria-selected="true">결과 · 원인</button>
        ${hasThread ? `<button type="button" role="tab" class="st-mm-tab" data-st="mobile-modal-tab" data-mtab="thread" data-root="${esc(threadInfo.rootId)}" aria-selected="false">대화 (${threadInfo.chain.length})</button>` : ""}
        <button type="button" role="tab" class="st-mm-tab" data-st="mobile-modal-tab" data-mtab="council" aria-selected="false">지휘 요약</button>
        <button type="button" role="tab" class="st-mm-tab" data-st="mobile-modal-tab" data-mtab="order" aria-selected="false">작전 명령</button>
      </nav>`;
    const modalHeadSub = isMasterCard
      ? `${stAvatar(ST_CHIEF, 30, 22, "st-row-av")} 엘빈 총괄 취합 · 직원 ${(j.childJobs || []).length || (j.masterMeta && j.masterMeta.total_count) || "?"}명 분담 · ${esc(stTimeAgo(j.createdAt))}에 시킨 일`
      : `${stAvatar(j.employeeId, 30, 22, "st-row-av")} ${esc(emp ? `${stShortName(emp)} 담당` : `담당은 ${stName(ST_CHIEF)}이 정합니다`)} · ${esc(j.projectName)} · ${esc(stTimeAgo(j.createdAt))}에 시킨 일`;
    m.innerHTML = `
      <header class="st-modal-head${emp ? " st-modal-head-emp" : ""}">
        <div class="st-modal-title"><span class="st-chip st-chip-${kind}">${esc(bucketKo === state2 || state2.startsWith(`${bucketKo} · `) ? state2 : `${bucketKo} · ${state2}`)}</span><h2>${esc(stPlainTitle(j))}</h2>
          <p>${modalHeadSub}</p></div>
        ${emp ? stAiForm(emp) : ""}
        ${closeBtn}
      </header>
      ${mobileTabBarHtml}
      <div class="st-modal-body" data-mobile-tab="${isMasterCard || isConsultCard ? "all" : "result"}">
        ${modalBodyHtml}
      </div>
      ${composerHtml}
      <footer class="st-modal-foot">
        ${stAutoActions(j)}
        ${ackBtn ? `<button type="button" class="btn ${acked ? "" : "btn-brass"}" data-st="ack" data-job="${esc(j.id)}">${ackBtn}</button>` : ""}
        <button type="button" class="btn btn-quiet" data-st="back">닫기</button>
      </footer>`;
    stRestoreDraft();
    if (!m.open) m.showModal();
    const dockedBox = m.querySelector("#stReorderText.st-dock-input");
    if (dockedBox) stAutoSizeDockInput(dockedBox);
    m.querySelector(".st-modal-body").scrollTop = 0;
    stHydrateAtts(m);
    if (isMasterCard) {
      stBindMasterTabs(m);
      if (!j.demo && !j.pending) void stLoadMasterModal(j);
    } else {
      if (hasThread) {
        void stHydrateThreadRuns(threadInfo.chain);
      }
      if (!j.demo && !j.pending) stLoadModalExtra(j);
    }
  }

  function stMasterStatusMeta(c) {
    switch (c.status) {
      case "merged": return { badge: "합병 완료", cls: "done", icon: "✓" };
      case "ready_to_merge":
        if (c.weakening_approval_blocked) return { badge: "테스트 확인 필요", cls: "stuck", icon: "!" };
        if (c.has_error || ST_MERGE_ATTENTION_KINDS.includes(c.merge_problem_kind || "")) return { badge: "합병 보류", cls: "stuck", icon: "!" };
        return { badge: "합병 대기", cls: "need", icon: "✓" };
      case "completed":
      case "consult_completed":
        return { badge: "완료", cls: "done", icon: "✓" };
      case "failed":
      case "stopped":
        return { badge: "오류", cls: "stuck", icon: "✕" };
      case "cancelled":
        return { badge: "취소됨", cls: "closed", icon: "–" };
      case "reverted":
        return { badge: "되돌림", cls: "closed", icon: "↩" };
      case "rejected":
        return { badge: "폐기됨", cls: "closed", icon: "✕" };
      default:
        return { badge: "진행 중", cls: "work", icon: "…" };
    }
  }

  function stBuildMasterInitialHtml(j, parsedMaster) {
    const pct = Math.floor(j.progress || 0);
    const body = parsedMaster && parsedMaster.markdown
      ? `<div class="st-md">${stMarkdownHtml(parsedMaster.markdown, { withJump: true })}</div>`
      : `<p class="st-hint">엘빈의 취합 현황과 직원별 결과를 불러오는 중입니다...</p>`;
    return `
      ${j.status === "working" ? `<div class="st-progress" style="margin-bottom:0.8rem;"><i class="st-bar st-bar-big"><u style="width:${pct}%"></u></i><strong>${pct}%</strong></div>` : ""}
      ${body}`;
  }

  function stRenderMasterChildPanel(masterId, c) {
    const stInfo = stMasterStatusMeta(c);
    const empShort = stName(c.employee_id) || c.employee_name || c.employee_id;
    const actions = [];
    if (c.status === "ready_to_merge" && c.merge_queue_id && !ST_MERGE_REDO_KINDS.includes(c.merge_problem_kind || "")) {
      actions.push(`<button type="button" class="btn btn-brass btn-sm" data-st="master-merge-one" data-master="${esc(masterId)}" data-child="${esc(c.task_id)}" data-run="${esc(c.run_id || "")}" data-queue="${esc(c.merge_queue_id)}">합병하기</button>`);
    }
    if (c.merge_queue_id && (c.status === "ready_to_merge" || (c.merge_problem_kind && c.status !== "merged" && c.status !== "reverted" && c.status !== "rejected"))) {
      actions.push(`<button type="button" class="btn btn-danger btn-sm" data-st="master-reject-one" data-master="${esc(masterId)}" data-child="${esc(c.task_id)}" data-queue="${esc(c.merge_queue_id)}">폐기</button>`);
    }
    if (c.status === "merged" && c.merge_queue_id) {
      actions.push(`<button type="button" class="btn btn-danger btn-sm" data-st="master-revert-one" data-master="${esc(masterId)}" data-child="${esc(c.task_id)}" data-queue="${esc(c.merge_queue_id)}">되돌리기</button>`);
    }
    if (c.status !== "running" && c.status !== "queued" && c.status !== "merged" && c.status !== "reverted") {
      actions.push(`<button type="button" class="btn ${c.has_error ? "btn-brass" : "btn-quiet"} btn-sm" data-st="master-retry-one" data-master="${esc(masterId)}" data-child="${esc(c.task_id)}">${c.has_error ? "이 오류만 다시 시키기" : "이 작업 다시 시키기"}</button>`);
    }

    const receiptHtml = Array.isArray(c.receipt_lines) && c.receipt_lines.length
      ? `<div class="st-receipt"><h4>핵심 요약 3줄 <small>코어 증거 기준</small></h4><ul class="st-receipt-lines">${c.receipt_lines.map((l) => `<li>${esc(l)}</li>`).join("")}</ul></div>`
      : "";
    const heldForLook = c.status === "ready_to_merge" && ST_MERGE_ATTENTION_KINDS.includes(c.merge_problem_kind || "");
    const errText = c.failure_reason || ((c.has_error || heldForLook) && c.merge_reason) || "";
    const errHtml = errText
      ? `<div class="st-err-box"><div class="st-err-box-head">왜 멈췄는지 · 오류 원인${c.self_repair_attempts ? ` (자가 수리 ${c.self_repair_attempts}회 시도)` : ""}</div><pre class="st-err-log">${esc(String(errText).slice(0, 1200))}</pre></div>`
      : "";

    let gateHtml = "";
    if (c.check_weakenings || c.independent_review || c.diff_guardrails) {
      gateHtml = stGateHtml(
        { id: c.task_id, runState: c.run_state || "", merge: c.merge_problem_kind ? { status: "needs_ceo", kind: c.merge_problem_kind } : null },
        { check_weakenings: c.check_weakenings || {}, independent_review: c.independent_review || {}, diff_guardrails: c.diff_guardrails || {} }
      );
      if (gateHtml) {
        gateHtml = gateHtml
          .replace(/id="stAckNote"/g, `id="stAckNote-${esc(c.task_id)}" data-master-ack-for="${esc(c.task_id)}"`)
          .replace(/for="stAckNote"/g, `for="stAckNote-${esc(c.task_id)}"`);
      }
    }

    const consultHtml = c.consult_report && !receiptHtml
      ? `<div class="st-md">${stMarkdownHtml(stParseConsultReportAndChoices(c.consult_report).markdown || c.consult_report, { withJump: false })}</div>`
      : "";
    const childCaptureImgs = !consultHtml
      ? stExtractMarkdownImages([c.worker_summary, c.failure_reason].filter(Boolean).join("\n"))
      : [];
    const childCapturesHtml = childCaptureImgs.length
      ? stRenderCaptureGalleryHtml(childCaptureImgs, "작업 결과 캡처")
      : "";

    const more = [];
    if (Array.isArray(c.changed_files) && c.changed_files.length) {
      more.push(`<h4>바뀐 파일 (${c.changed_files.length}개)</h4><p>${c.changed_files.map((f) => `<code>${esc(f)}</code>`).join(", ")}</p>`);
    }
    if (Array.isArray(c.verification_checks) && c.verification_checks.length) {
      more.push(`<h4>돌린 검증 명령</h4><ul class="st-list">${c.verification_checks.map((ck) => `<li>${ck.passed ? "통과" : `실패 (${esc(ck.exit_code)})`} — <code>${esc(ck.command || "")}</code></li>`).join("")}</ul>`);
    }
    if (c.worker_summary) {
      more.push(`<h4>직원이 적은 메모 (참고용)</h4><p class="st-say">${stRich(c.worker_summary)}</p>`);
    }
    more.push(`<h4>엘빈이 ${esc(empShort)}에게 전달한 세부 지시</h4><div class="st-text">${stRich(c.description || c.title)}</div>`);

    return `<div class="st-master-panel-in">
      <div class="st-master-child-head">
        <div class="st-master-child-who">
          ${stAvatar(c.employee_id, 34, 25, "st-row-av")}
          <div>
            <div class="st-master-child-title"><b>${esc(c.project_name)}</b> · ${esc(empShort)} <span class="st-chip st-chip-${stInfo.cls}">${esc(stInfo.badge)}</span></div>
            <div class="st-master-child-sub">${esc(c.title)}</div>
          </div>
        </div>
        ${actions.length ? `<div class="st-master-child-acts">${actions.join("")}</div>` : ""}
      </div>
      ${errHtml}
      ${receiptHtml}
      ${gateHtml}
      ${consultHtml}
      ${childCapturesHtml}
      ${!errHtml && !receiptHtml && !consultHtml && !childCapturesHtml ? `<p class="st-hint">${c.status === "running" || c.status === "queued" ? `${esc(empShort)}이(가) 전장에서 작업 중입니다.` : "표시할 세부 결과가 아직 없습니다."}</p>` : ""}
      ${stFold("세부 기록 보기 <i>바뀐 파일 · 검증 · 엘빈의 분담 지시문</i>", more.join(""))}
    </div>`;
  }

  function stRenderMasterViewHtml(j, view) {
    if (!st.masterTabByJob) st.masterTabByJob = new Map();
    const children = Array.isArray(view.children) ? view.children : [];
    const savedTab = st.masterTabByJob.get(j.id) || "summary";
    const activeTab = savedTab === "summary" || children.some((c) => c.task_id === savedTab) ? savedTab : "summary";
    st.masterTabByJob.set(j.id, activeTab);

    const parsedReport = stParseConsultReportAndChoices(view.report_ko || j.consultReport || "");
    const mergeableClean = children.filter(
      (c) =>
        c.status === "ready_to_merge" &&
        c.merge_queue_id &&
        !c.weakening_approval_blocked &&
        !ST_MERGE_NO_BULK_KINDS.includes(c.merge_problem_kind || "")
    );

    const topActions = [];
    if (mergeableClean.length >= 1) {
      topActions.push(
        `<button type="button" class="btn btn-brass btn-sm" data-st="master-bulk-merge" data-master="${esc(j.id)}">${mergeableClean.length > 1 ? `성공한 ${mergeableClean.length}건 한 번에 합병` : "성공한 1건 바로 합병"}</button>`
      );
    }
    if (view.failed_count > 0 && view.running_count === 0) {
      topActions.push(
        `<button type="button" class="btn btn-sm" data-st="master-retry-all" data-master="${esc(j.id)}">오류 ${view.failed_count}건만 다시 시키기</button>`
      );
    }

    const tabButtons = [
      `<button type="button" role="tab" id="stMasterTab-summary" class="st-master-tab" data-st="master-tab" data-master="${esc(j.id)}" data-mtab="summary" aria-selected="${activeTab === "summary" ? "true" : "false"}"${activeTab === "summary" ? " focusgroupstart" : ""}>엘빈 종합 보고</button>`,
      ...children.map((c) => {
        const info = stMasterStatusMeta(c);
        const empShort = stName(c.employee_id) || c.employee_name || c.employee_id;
        const isSel = activeTab === c.task_id;
        return `<button type="button" role="tab" id="stMasterTab-${esc(c.task_id)}" class="st-master-tab is-${info.cls}" data-st="master-tab" data-master="${esc(j.id)}" data-mtab="${esc(c.task_id)}" aria-selected="${isSel ? "true" : "false"}"${isSel ? " focusgroupstart" : ""}><span class="st-mt-ic" aria-hidden="true">${info.icon}</span><span class="st-mt-label">${esc(empShort)} · ${esc(c.project_name)}</span></button>`;
      }),
    ];

    const overviewStrip = children.length
      ? `<ul class="st-master-strip">${children.map((c) => {
          const info = stMasterStatusMeta(c);
          const empShort = stName(c.employee_id) || c.employee_name || c.employee_id;
          const brief =
            (c.receipt_lines && c.receipt_lines[0] && c.receipt_lines[0].replace(/^①\s*무엇을 바꿨나:\s*/, "")) ||
            (c.failure_reason && String(c.failure_reason).split("\n")[0]) ||
            c.title;
          return `<li><button type="button" class="st-master-strip-btn is-${info.cls}" data-st="master-tab" data-master="${esc(j.id)}" data-mtab="${esc(c.task_id)}" title="눌러서 ${esc(empShort)} 상세 결과 보기">
            ${stAvatar(c.employee_id, 24, 18, "st-row-av")}
            <span class="st-ms-who"><b>${esc(empShort)}</b> <small>${esc(c.project_name)}</small></span>
            <span class="st-ms-brief">${esc(String(brief || "").slice(0, 72))}</span>
            <span class="st-chip st-chip-${info.cls}">${esc(info.badge)}</span>
          </button></li>`;
        }).join("")}</ul>`
      : "";

    const summaryBody = parsedReport.markdown
      ? `<div class="st-md">${stMarkdownHtml(parsedReport.markdown, { withJump: true })}</div>`
      : `<div class="st-master-waiting">
           <p><b>${view.aggregating ? "엘빈이 전원의 결과를 취합해 보고서를 쓰고 있습니다..." : `직원 ${view.total_count}명 중 ${view.done_count}명 완료 (${view.running_count}명 작업 중)`}</b></p>
           <p class="st-hint">전원 작업이 끝나면 엘빈이 이곳에 1장 종합 보고서를 자동으로 올려 드립니다. 위 직원 탭을 누르면 개별 진행 상태도 바로 볼 수 있습니다.</p>
         </div>`;

    const supList = Array.isArray(view.superseded_children) && view.superseded_children.length
      ? stFold(
          `이전 시도·자율 인계 기록 (${view.superseded_children.length}건)`,
          `<ul class="st-list">${view.superseded_children.map((sc) => `<li><b>${esc(sc.project_name)}</b> (${esc(stName(sc.employee_id) || sc.employee_name)}) — ${sc.status === "rerouted" ? "타 프로젝트로 자율 인계됨" : "오류 재시도로 새 작업으로 교체됨"}: ${esc(sc.title)}</li>`).join("")}</ul>`
        )
      : "";

    const summaryPanel = `<div role="tabpanel" class="st-master-panel" data-mpanel="summary" aria-labelledby="stMasterTab-summary"${activeTab === "summary" ? ' tabindex="0"' : ' hidden="until-found"'}>
      <div class="st-master-panel-in">
        ${topActions.length ? `<div class="st-master-action-bar"><span class="st-master-stat">총 ${view.total_count}건 · 성공 ${view.succeeded_count} · 오류 ${view.failed_count}${view.needs_merge_count ? ` · 합병 대기 ${view.needs_merge_count}` : ""}</span><div class="st-master-action-btns">${topActions.join("")}</div></div>` : ""}
        ${overviewStrip}
        ${summaryBody}
        ${supList}
        ${stFold("내가 엘빈에게 보낸 원래 지시문 보기", stDescHtml(view.description || j.description, { collapsible: false, jobId: j.id }))}
      </div>
    </div>`;

    const childPanels = children.map((c) => {
      const isSel = activeTab === c.task_id;
      return `<div role="tabpanel" class="st-master-panel" data-mpanel="${esc(c.task_id)}" aria-labelledby="stMasterTab-${esc(c.task_id)}"${isSel ? ' tabindex="0"' : ' hidden="until-found"'}>${stRenderMasterChildPanel(j.id, c)}</div>`;
    });

    return `
      <div class="st-master-tabs" role="tablist" focusgroup="tablist nomemory" aria-label="엘빈 종합 보고 및 직원별 결과">
        ${tabButtons.join("")}
      </div>
      <div class="st-master-panels">
        ${summaryPanel}
        ${childPanels.join("")}
      </div>`;
  }

  function stSelectMasterTab(masterId, tabKey, focusTab) {
    const hosts = [];
    if (st.dom && st.dom.modal) {
      const mh = st.dom.modal.querySelector("#stMasterHost");
      if (mh) hosts.push(mh);
    }
    if (st.dom && st.dom.chatDock && masterId) {
      const ch = st.dom.chatDock.querySelector(`#stMasterHost-${CSS.escape(masterId)}`);
      if (ch) hosts.push(ch);
    }
    if (!hosts.length) return;
    if (!st.masterTabByJob) st.masterTabByJob = new Map();
    st.masterTabByJob.set(masterId, tabKey);
    hosts.forEach((host) => {
      const tabs = Array.from(host.querySelectorAll('.st-master-tab[role="tab"]'));
      let pickedTab = null;
      tabs.forEach((tab) => {
        const match = tab.dataset.mtab === tabKey;
        tab.setAttribute("aria-selected", match ? "true" : "false");
        tab.toggleAttribute("focusgroupstart", match);
        if (match) pickedTab = tab;
      });
      if (pickedTab) {
        try {
          pickedTab.scrollIntoView({ block: "nearest", inline: "nearest", container: "nearest" });
        } catch (_) {
          pickedTab.scrollIntoView({ block: "nearest", inline: "nearest" });
        }
        if (focusTab) pickedTab.focus();
      }
      host.querySelectorAll('.st-master-panel[role="tabpanel"]').forEach((panel) => {
        const match = panel.dataset.mpanel === tabKey;
        if (match) {
          panel.removeAttribute("hidden");
          panel.setAttribute("tabindex", "0");
        } else {
          panel.setAttribute("hidden", "until-found");
          panel.removeAttribute("tabindex");
        }
      });
    });
  }

  function stBindMasterTabs(modalEl) {
    const host = modalEl && modalEl.querySelector("#stMasterHost");
    if (!host || host.dataset.masterTabsBound === "1") return;
    host.dataset.masterTabsBound = "1";
    host.addEventListener("keydown", (e) => {
      const tab = e.target && e.target.closest ? e.target.closest('.st-master-tab[role="tab"]') : null;
      if (!tab) return;
      const tabs = Array.from(host.querySelectorAll('.st-master-tab[role="tab"]'));
      const idx = tabs.indexOf(tab);
      if (idx < 0) return;
      let nextIdx = -1;
      if (e.key === "ArrowRight") nextIdx = (idx + 1) % tabs.length;
      else if (e.key === "ArrowLeft") nextIdx = (idx - 1 + tabs.length) % tabs.length;
      else if (e.key === "Home") nextIdx = 0;
      else if (e.key === "End") nextIdx = tabs.length - 1;
      if (nextIdx >= 0) {
        e.preventDefault();
        const nextTab = tabs[nextIdx];
        stSelectMasterTab(nextTab.dataset.master, nextTab.dataset.mtab, true);
      }
    });
    host.addEventListener("beforematch", (e) => {
      const panel = e.target && e.target.closest ? e.target.closest('.st-master-panel[role="tabpanel"]') : null;
      if (!panel) return;
      const mtab = panel.dataset.mpanel;
      if (mtab && st.openJobId) {
        stSelectMasterTab(st.openJobId, mtab, false);
      }
    });
    const tablist = host.querySelector(".st-master-tabs");
    if (tablist && typeof IntersectionObserver !== "undefined" && (!window.CSS || !CSS.supports("animation-timeline", "scroll(self inline)"))) {
      const first = tablist.firstElementChild;
      const last = tablist.lastElementChild;
      if (first && last) {
        const obs = new IntersectionObserver(
          (entries) => {
            entries.forEach((entry) => {
              if (entry.target === first) tablist.classList.toggle("more-start", entry.intersectionRatio < 1);
              if (entry.target === last) tablist.classList.toggle("more-end", entry.intersectionRatio < 1);
            });
          },
          { root: tablist, threshold: 1, rootMargin: "1px" }
        );
        obs.observe(first);
        obs.observe(last);
      }
    }
  }

  async function stLoadMasterModal(j) {
    try {
      const view = await api(`/api/v1/tasks/${stEnc(j.id)}/master`);
      if (!st.masterViewCache) st.masterViewCache = new Map();
      st.masterViewCache.set(j.id, view);
      stSyncMasterCountsFromView(j, view);
      if (st.openJobId === j.id) {
        const host = document.getElementById("stMasterHost");
        if (host) {
          host.innerHTML = stRenderMasterViewHtml(j, view);
          stHydrateAtts(host);
          stBindMasterTabs(st.dom.modal);
        }
        if (view && view.report_ko) {
          const parsed = stParseConsultReportAndChoices(view.report_ko);
          const chipHost = document.getElementById("stModalConsultChips");
          if (chipHost && parsed.choices && parsed.choices.length) {
            chipHost.innerHTML = stRenderConsultChipsHtml(parsed.choices, j.id);
          }
        }
      }
      stRenderPanel(true);
      stRenderChatDock(true);
    } catch (err) {
      const host = document.getElementById("stMasterHost");
      if (host) host.innerHTML = `<p class="st-hint st-stuck">묶음 보고를 불러오지 못했습니다: ${esc(err.message)}</p>`;
    }
  }

  // 이유 적는 칸(약화 확인·위험 흔적 확인)은 같은 id 로 대화방과 상세 창 양쪽에 그려질 수 있다.
  // 누른 단추와 가장 가까운 칸을 먼저 읽고, 비어 있으면 적다가 저장해 둔 글을 쓴다.
  function stFindNoteBox(btn, boxId) {
    let node = btn || null;
    while (node && node !== document.body) {
      const found = node.querySelector ? node.querySelector(`textarea[id="${boxId}"]`) : null;
      if (found) return found;
      node = node.parentElement;
    }
    return document.getElementById(boxId);
  }

  function stReadNote(btn, boxId, saved) {
    const box = stFindNoteBox(btn, boxId);
    const typed = box ? box.value.trim() : "";
    return { box, note: typed || String(saved || "").trim() };
  }

  async function stMasterMergeOne(masterId, childId, runId, queueId, btn) {
    if (btn) btn.disabled = true;
    try {
      const d = runId ? await api(`/api/v1/runs/${stEnc(runId)}`) : null;
      const cw = (d && d.check_weakenings) || {};
      if (cw.approval_blocked && runId) {
        const { box, note } = stReadNote(btn, `stAckNote-${childId}`, st.ackNotes && st.ackNotes[childId]);
        if (!note) {
          if (box) box.focus();
          throw new Error("원래 있던 테스트·검사를 바꾼 부분이 있습니다. '괜찮다고 본 이유'를 적은 뒤 합병해 주세요.");
        }
        await api(`/api/v1/runs/${stEnc(runId)}/acknowledge-weakening`, {
          method: "POST",
          body: JSON.stringify({ actor: "ceo", note }),
        });
        if (st.ackNotes) delete st.ackNotes[childId];
      }
      await api(`/api/v1/merge-queue/${stEnc(queueId)}/merge`, {
        method: "POST",
        body: JSON.stringify({ actor: "ceo" }),
      });
      showToast("선택한 직원 작업을 프로젝트에 합쳤습니다.");
      await stLoad();
      stRefresh();
      stRenderPanel(true);
      const mj = st.jobs.find((x) => x.id === masterId);
      if (mj && st.openJobId === masterId) await stLoadMasterModal(mj);
    } catch (err) {
      showToast(err.message || "합병에 실패했습니다.", true);
      if (btn) btn.disabled = false;
    }
  }

  async function stMasterBulkMerge(masterId, btn) {
    const view = st.masterViewCache && st.masterViewCache.get(masterId);
    if (!view || !Array.isArray(view.children)) return;
    const targets = view.children.filter(
      (c) =>
        c.status === "ready_to_merge" &&
        c.merge_queue_id &&
        !c.weakening_approval_blocked &&
        !ST_MERGE_NO_BULK_KINDS.includes(c.merge_problem_kind || "")
    );
    if (!targets.length) {
      showToast("바로 합병할 수 있는 작업이 없습니다.");
      return;
    }
    if (btn) btn.disabled = true;
    let okCount = 0;
    const failNames = [];
    for (const c of targets) {
      try {
        await api(`/api/v1/merge-queue/${stEnc(c.merge_queue_id)}/merge`, {
          method: "POST",
          body: JSON.stringify({ actor: "ceo" }),
        });
        okCount += 1;
      } catch (err) {
        failNames.push(`${c.project_name}: ${err.message}`);
      }
    }
    if (failNames.length) {
      showToast(`${okCount}건 합병 완료 · ${failNames.length}건 실패 (${failNames[0]})`, true);
    } else {
      showToast(`성공한 ${okCount}건을 모두 프로젝트에 합쳤습니다!`);
    }
    await stLoad();
    stRefresh();
    stRenderPanel(true);
    const mj = st.jobs.find((x) => x.id === masterId);
    if (mj && st.openJobId === masterId) await stLoadMasterModal(mj);
  }

  async function stMasterRejectOne(masterId, queueId, btn) {
    if (!window.confirm("이 합병 대기열 항목을 공식 폐기(반려)할까요?\n본선(main)은 건드리지 않고 대기열에서만 안전하게 제외됩니다.")) return;
    if (btn) btn.disabled = true;
    try {
      await api(`/api/v1/merge-queue/${stEnc(queueId)}/reject`, {
        method: "POST",
        body: JSON.stringify({ actor: "ceo", reason: "대표님 UI 폐기" }),
      });
      showToast("합병 대기열 항목을 공식 폐기했습니다.");
      await stLoad();
      stRefresh();
      stRenderPanel(true);
      const mj = st.jobs.find((x) => x.id === masterId);
      if (mj && st.openJobId === masterId) await stLoadMasterModal(mj);
    } catch (err) {
      showToast(err.message || "폐기하지 못했습니다.", true);
      if (btn) btn.disabled = false;
    }
  }

  async function stMasterRevertOne(masterId, queueId, btn) {
    if (!window.confirm("이 직원 작업의 변경을 되돌리는 새 커밋(git revert)을 만듭니다.\n되돌리기를 진행할까요?")) return;
    if (btn) btn.disabled = true;
    try {
      const out = await api(`/api/v1/merge-queue/${stEnc(queueId)}/revert`, {
        method: "POST",
        body: JSON.stringify({ actor: "ceo" }),
      });
      showToast(`되돌렸습니다 (새 커밋 ${String(out.revert_commit || "").slice(0, 7)}).`);
      await stLoad();
      stRefresh();
      stRenderPanel(true);
      const mj = st.jobs.find((x) => x.id === masterId);
      if (mj && st.openJobId === masterId) await stLoadMasterModal(mj);
    } catch (err) {
      showToast(err.message || "되돌리지 못했습니다.", true);
      if (btn) btn.disabled = false;
    }
  }

  async function stMasterRetry(masterId, childId, instruction, btn, restoreText) {
    const origText = restoreText || (btn ? btn.textContent : "");
    if (btn) btn.disabled = true;
    try {
      const out = await api(`/api/v1/tasks/${stEnc(masterId)}/retry-failed`, {
        method: "POST",
        body: JSON.stringify({
          child_task_id: childId || null,
          instruction: instruction || null,
          autopilot: true,
        }),
      });
      showToast(out.summary_ko || "오류 작업만 다시 시작했습니다. 완료되면 엘빈이 다시 취합 보고합니다.");
      st.tab = "working";
      st.tabTouched = true;
      await stLoad();
      stRefresh();
      stRenderPanel(true);
      const mj = st.jobs.find((x) => x.id === masterId);
      if (mj && st.openJobId === masterId) {
        stRenderModal();
      } else if (btn) {
        btn.disabled = false;
        if (origText) btn.textContent = origText;
      }
      return true;
    } catch (err) {
      showToast(err.message || "오류 재시도에 실패했습니다.", true);
      if (btn) {
        btn.disabled = false;
        if (origText) btn.textContent = origText;
      }
      return false;
    }
  }

  async function stLoadModalExtra(j) {
    let html = "";
    let councilView = null;
    const x = { review: null, fin: null };
    try {
      const [detail, councils] = await Promise.all([
        j.runId ? api(`/api/v1/runs/${stEnc(j.runId)}`) : Promise.resolve(null),
        api(`/api/v1/projects/${stEnc(j.projectId)}/councils`).catch(() => []),
      ]);
      const raw = {};
      const more = []; // "자세한 기록 보기" 안에 넣을 것
      let payload = null;
      let workspace = null;

      let detailObj = null;
      // 결과: 요약(3줄 영수증)만 먼저 보여 주고, 세부 항목은 "자세히 보기" 안에 넣는다.
      if (detail) {
        detailObj = detail;
        if (!st.threadRunCache) st.threadRunCache = new Map();
        if (j.runId) st.threadRunCache.set(j.runId, detail);
        const arts = detail.artifacts || [];
        const art = arts[arts.length - 1] || null;
        const revs = detail.reviews || [];
        const rev = revs[revs.length - 1] || null;
        const mq = detail.merge_queue_item;
        const run = detail.run || {};
        x.review = rev;
        x.detail = detail;
        payload = art ? stParse(art.fixture_payload_json) : null;
        workspace = stParse(run.workspace_metadata_json);
        raw["실행 기록"] = Object.assign({}, detail, { run: Object.assign({}, run, { workspace_metadata_json: workspace }), artifacts: arts.map((a) => Object.assign({}, a, { fixture_payload_json: stParse(a.fixture_payload_json) })) });
        if (j.stuck || j.autoStop || run.state === "failed" || run.state === "blocked") {
          const fd = stExtractFailureDetail(j, detail, x);
          if (fd.logBody) {
            html += `<div class="st-err-box"><div class="st-err-box-head">${esc(fd.logTitle || "왜 실패했는지 · 상세 원인")}</div><pre class="st-err-log">${esc(fd.logBody)}</pre></div>`;
          }
        }
        const receiptHtml = stReceiptHtml(detail);
        html += receiptHtml;
        const workerMemo = detail.worker_summary || (payload && payload.summary) || "";
        const modalCaptureImgs = stExtractMarkdownImages(
          [detail.worker_summary, payload && payload.summary, detail.failure_reason]
            .filter(Boolean)
            .join("\n")
        );
        if (modalCaptureImgs.length) {
          html += stRenderCaptureGalleryHtml(modalCaptureImgs, "작업 결과 캡처");
        }
        if (workerMemo) {
          more.push(`<h4>직원이 적은 말 (참고용)</h4><p class="st-say">${stRich(workerMemo)}</p>`);
        }
        const facts = [];
        const files = (payload && payload.changed_files) || [];
        if (files.length) facts.push(`<b>바뀐 파일 ${files.length}개</b> — ${files.slice(0, 8).map((f) => `<code>${esc(f)}</code>`).join(", ")}${files.length > 8 ? ` 외 ${files.length - 8}개` : ""}`);
        const checks = (payload && payload.verification_checks) || [];
        if (checks.length) {
          const ok = checks.filter((c) => c.passed).length;
          facts.push(`<b>확인 테스트</b> — ${checks.length}개 중 ${ok}개 통과${ok === checks.length ? "" : " (통과하지 못한 테스트가 있습니다)"}`);
          more.push(
            `<h4>돌린 테스트</h4><ul class="st-list">${checks
              .map(
                (c) =>
                  `<li>${c.passed ? "통과" : `실패 (종료 코드 ${esc(c.exit_code)})`} — <code>${esc(c.command)}</code>${
                    !c.passed && c.output_tail
                      ? `<pre class="st-err-log st-err-log-sm">${esc(String(c.output_tail).trim())}</pre>`
                      : ""
                  }</li>`
              )
              .join("")}</ul>`
          );
        } else if (art) {
          facts.push(`<b>확인 테스트</b> — ${Number(art.test_exit_code) === 0 ? "통과" : `통과하지 못함 (종료 코드 ${esc(art.test_exit_code)})`}`);
          if (art.test_command) more.push(`<h4>돌린 테스트</h4><p><code>${esc(art.test_command)}</code></p>`);
        } else {
          facts.push("아직 제출된 결과물이 없습니다.");
        }
        if (art) {
          facts.push(rev
            ? `<b>검수</b> — ${esc(stJosa(stReviewer(rev.reviewer), "이", "가"))} 확인하고 ${esc(ST_VERDICT_SAY[rev.verdict] || `"${rev.verdict}"로 판정했습니다`)}`
            : `<b>검수</b> — 아직 검수 전입니다`);
        }
        const ir = detail.independent_review;
        if (ir && ir.latest) facts.push(`<b>다른 AI 검수</b> — ${esc(ST_IR_SAY[ir.latest.status] || `상태: ${ir.latest.status}`)}`);
        if (mq) {
          facts.push(`<b>실제 반영(병합)</b> — ${esc(ST_MERGE_SAY[mq.status] || `상태: ${mq.status}`)}`);
          if (mq.status === "reverted" && mq.revert_commit) {
            facts.push(`<b>되돌림 커밋</b> — <code>${esc(String(mq.revert_commit).slice(0, 7))}</code>${mq.reverted_by ? ` (${esc(mq.reverted_by)})` : ""}`);
          }
        }
        if (facts.length) {
          if (receiptHtml) {
            more.unshift(`<h4>세부 진행 항목</h4><ul class="st-facts">${facts.map((f) => `<li>${f}</li>`).join("")}</ul>`);
          } else {
            html += `<ul class="st-facts">${facts.map((f) => `<li>${f}</li>`).join("")}</ul>`;
          }
        }
        const ai = stAiName(run.resolved_provider, run.resolved_model_id);
        if (ai) more.push(`<p class="st-fine">이 일을 한 AI: ${esc(ai)}${workspace.intended_branch ? ` · 작업 브랜치: ${esc(workspace.intended_branch)}` : ""}</p>`);
      }

      if (j.consultCompleted && j.consultReport && !detail) {
        html += `<div class="st-council-ceo-box"><span class="st-council-ceo-label">${j.councilTier === "tier3_full_council" ? "엘빈 · 원탁 회의 정리 보고" : "엘빈 정리 보고"}</span><div class="st-text">${stRich(j.consultReport)}</div></div>`;
      }
      // ② 엘빈 판단 · 원탁 회의 기록 (전용 2번 칸에 표시, 원본 JSON은 3번 자세히 보기에도 유지)
      const session = (councils || []).filter((s) => s.task_id === j.id).pop() || null;
      if (session) {
        const fin = stParse(session.final_decision_json);
        x.fin = fin;
        raw["원탁 회의 기록"] = Object.assign({}, session, { final_decision_json: fin, opinions: (session.opinions || []).map((o) => ({ actor: o.actor, opinion: stParse(o.opinion_json) })) });
      }
      councilView = stCouncilSectionHtml(j, session);

      if (payload && Object.keys(payload).length) more.push(stFold("결과물에 딸린 자료", stDataHtml(payload)));
      if (workspace && Object.keys(workspace).length) more.push(stFold("작업한 곳 (브랜치 · 폴더)", stDataHtml(workspace)));
      if (Object.keys(raw).length) more.push(stFold("원본 기록 그대로 (개발자용)", `<pre class="st-raw">${esc(JSON.stringify(raw, null, 2))}</pre>`));
      if (more.length) html += stFold("자세히 보기 <i>바뀐 파일 · 테스트 · 세부 기록 · 원본 기록</i>", more.join(""));
      if (st.openJobId !== j.id) return;
      if (!st.elvinSuggestionsCache) st.elvinSuggestionsCache = new Map();
      if (detailObj && detailObj.elvin_suggestions) {
        st.elvinSuggestionsCache.set(j.id, detailObj.elvin_suggestions);
      }
      st.lastModalDetail = { jobId: j.id, detail: detailObj, x };
      const elvinHost = document.getElementById("stModalElvin");
      if (elvinHost) elvinHost.innerHTML = stElvinBriefHtml(j, detailObj, x);
      if (!j.isMaster && !j.consultCompleted) {
        const chipHost = document.getElementById("stModalConsultChips");
        const nextBrief = stComputeElvinBrief(j, detailObj, x);
        if (chipHost && nextBrief.chips.length) {
          chipHost.innerHTML = stRenderConsultChipsHtml(nextBrief.chips, j.id);
        }
        if (stCanAutoSuggestElvin(j) && !(detailObj && detailObj.elvin_suggestions) && !st.elvinSuggestionsCache.has(j.id)) {
          void stEnsureElvinSuggestions(j, detailObj, x, false);
        }
      }
    } catch (err) {
      html = `<p class="st-hint st-stuck">자세한 내용을 불러오지 못했습니다: ${esc(err.message)}</p>`;
      councilView = { note: "불러오기 실패", html: `<p class="st-hint st-stuck">원탁 회의 기록을 불러오지 못했습니다: ${esc(err.message)}</p>` };
    }
    if (st.openJobId !== j.id) return;
    const consultBody = document.getElementById("stModalConsultBody");
    if (consultBody && j.consultCompleted) {
      const cur = String(j.consultReport || "").trim();
      const isOldPlaceholder =
        !cur || cur.startsWith("원탁 회의가 요청하신 기획·체크리스트 내용을 정리했습니다");
      if (isOldPlaceholder && x.fin) {
        const legacyMd = stBuildLegacyConsultMd(x.fin);
        if (legacyMd) {
          j.consultReport = legacyMd;
          const parsedLegacy = stParseConsultReportAndChoices(legacyMd);
          consultBody.innerHTML = stMarkdownHtml(parsedLegacy.markdown, { withJump: true });
          const chipHost = document.getElementById("stModalConsultChips");
          if (chipHost) chipHost.innerHTML = stRenderConsultChipsHtml(parsedLegacy.choices, j.id);
        }
      }
    }
    const councilHost = document.getElementById("stModalCouncil");
    if (councilHost && councilView) councilHost.innerHTML = councilView.html;
    const councilNote = document.getElementById("stModalCouncilNote");
    if (councilNote && councilView) councilNote.textContent = councilView.note;
    const host = document.getElementById("stModalExtra");
    if (host) host.innerHTML = html;
    if (st.dom && st.dom.modal) stHydrateAtts(st.dom.modal);
    const lead = document.getElementById("stModalLead");
    if (lead) lead.textContent = stLeadText(j, x);
  }

  function stOpenJob(jobId) {
    const j = st.jobs.find((x) => x.id === jobId);
    if (!j) return;
    const target = j.parentTaskId && st.jobs.some((x) => x.id === j.parentTaskId)
      ? st.jobs.find((x) => x.id === j.parentTaskId)
      : j;
    if (j.parentTaskId && target && target.id === j.parentTaskId) {
      if (!st.masterTabByJob) st.masterTabByJob = new Map();
      st.masterTabByJob.set(target.id, j.id);
    }
    const rooms = st.threadRooms || stBuildThreads();
    const matchedRoom = rooms.find((r) => r.turns.some((t) => t.id === target.id));
    if (matchedRoom) {
      stOpenThread(matchedRoom.id);
      return;
    }
    const tid = (target.threadId && String(target.threadId).trim()) || target.id;
    stOpenThread(tid);
  }

  function stRenderAutoClarifyBox(box) {
    if (!box) return;
    const item = st.lastAutoClarify;
    if (!item || !item.question) {
      box.hidden = true;
      box.innerHTML = "";
      return;
    }
    box.innerHTML = `<div class="st-clarify-msg">${esc(item.question)}</div>
      <div class="st-clarify-actions">
        ${item.text ? `<button type="button" class="btn btn-quiet btn-xs" data-st="clarify-restore">방금 보낸 내용 불러오기</button>` : ""}
        <button type="button" class="btn btn-quiet btn-xs" data-st="clarify-dismiss">닫기</button>
      </div>`;
    box.hidden = false;
  }

  function stOpenEmp(empId) {
    st.openJobId = "";
    st.openEmpId = empId;
    if (empId === ST_CHIEF && st.chiefJustSent) {
      st.chiefJustSent = false;
      st.chiefDirect = false;
      if (ui.drafts && ui.drafts[`emp:${ST_CHIEF}`]) {
        delete ui.drafts[`emp:${ST_CHIEF}`];
        uiSave();
      }
    }
    stRenderModal();
  }

  // 일은 총괄(엘빈)에게 시킨다. 오른쪽 엘빈 채팅창에서 새 대화를 열고 입력칸에 커서를 둔다.
  function stOpenOrder() {
    if (!stEmp(ST_CHIEF)) {
      showToast("총괄(엘빈)이 병단 명부에 없습니다. 병단 명부에서 팀장을 먼저 등록해 주세요.", true);
      return;
    }
    stCloseModal();
    stStartNewThread(true);
  }

  // 새 데이터가 들어왔을 때: 열려 있는 창의 일이 달라졌으면 다시 그린다 (의견을 적거나 파일을 붙이는 중이면 건드리지 않는다).
  function stSyncModal() {
    stRenderChatDock(false);
    const m = st.dom.modal;
    if (!m || !m.open) return;
    if (st.openEmpId === ST_CHIEF && st.chiefDirect) {
      if (!st.elvinChatPending) stLoadElvinChat(true);
      return;
    }
    const typing = m.querySelector("#stReorderText");
    if ((typing && typing.value.trim()) || st.files.length || st.sending) return;
    if (st.openJobId) {
      const j = st.jobs.find((x) => x.id === st.openJobId);
      if (!j) stCloseModal();
      else if (stModalSig(j) !== st.modalSig) stRenderModal();
    } else if (st.openEmpId) {
      const emp = stEmp(st.openEmpId);
      if (!emp) {
        stCloseModal();
      } else {
        const mine = st.jobs.filter((j) => j.employeeId === emp.id).sort((a, b) => Number(b.createdAt) - Number(a.createdAt));
        const projIds = Object.keys(st.owner).filter((pid) => st.owner[pid] === emp.id);
        const projNames = st.projects.filter((p) => projIds.includes(p.id)).map((p) => p.name);
        const nextSig = `emp|${emp.id}|${projNames.join(",")}|${mine.map(stModalSig).join(",")}`;
        if (nextSig !== st.modalSig) stRenderModal();
      }
    }
  }

  // ---------- 시연 (?demo=1 에서만) ----------
  function stDemoDispatch(empId, projectId, title) {
    const busy = new Set(st.jobs.filter((j) => j.status === "working").map((j) => j.employeeId));
    let emp = empId ? stEmp(empId) : null;
    if (!emp || busy.has(emp.id)) {
      const pool = st.cast.filter((e) => !busy.has(e.id) && e.id !== ST_CHIEF);
      if (!pool.length) {
        showToast("시연: 대기 중인 대원이 없습니다.");
        return;
      }
      emp = pool[Math.floor(Math.random() * pool.length)];
    }
    const pid = projectId || Object.keys(st.owner).find((k) => st.owner[k] === emp.id) || (st.projects[0] && st.projects[0].id) || "";
    const proj = st.projects.find((p) => p.id === pid) || { id: pid, name: "시연 프로젝트" };
    st.demoJobs.push({
      id: `demo-${Date.now()}-${st.demoJobs.length}`,
      demo: true,
      projectId: proj.id,
      projectName: proj.name,
      title: `[시연] ${title || ST_DEMO_TITLES[st.demoJobs.length % ST_DEMO_TITLES.length]}`,
      description: "화면 시연용 가상 작업입니다.",
      employeeId: emp.id,
      runId: "",
      runState: "",
      createdAt: String(Date.now() * 1000),
      status: "working",
      stuck: false,
      progress: 5,
      rawProgress: 5,
      step: 1,
      autoStage: "prepare",
      councilLeft: 5.4,
      councilTotal: 5.4,
      stageLabel: "엘빈 도면 준비 중",
      rate: 75 / stRand(20, 34),
    });
    st.followId = emp.id;
    stRefresh();
  }

  function stDemoTick(dt) {
    let finished = false;
    let moved = false;
    let councilEnded = false;
    st.demoJobs.forEach((j) => {
      if (j.status !== "working") return;
      if (j.autoStage === "prepare" || j.autoStage === "council") {
        j.councilLeft = (j.councilLeft || 0) - dt;
        const frac = Math.max(0, Math.min(1, 1 - j.councilLeft / (j.councilTotal || 5.4)));
        const nextC = stSnap5(5 + frac * 15);
        if (nextC > j.progress) {
          j.progress = nextC;
          moved = true;
        }
        if (j.councilLeft <= 0) {
          j.autoStage = "work";
          j.step = 2;
          j.progress = Math.max(j.progress, 25);
          j.rawProgress = j.progress;
          j.stageLabel = "출격 준비";
          councilEnded = true;
        }
        return;
      }
      const actor = st.actors.get(j.employeeId);
      if (!actor || actor.loc !== "battle") return;
      const before = stSnap5(j.progress);
      j.rawProgress = Math.min(100, (j.rawProgress ?? j.progress) + j.rate * dt);
      j.progress = j.rawProgress >= 100 ? 100 : Math.max(25, stSnap5(j.rawProgress));
      j.stageLabel = j.progress < 75 ? "거인 대응 중" : j.progress < 90 ? "결과물 제출 · 검수 대기" : j.progress < 95 ? "검수 중" : "합병 중";
      j.step = j.progress < 75 ? 2 : j.progress < 95 ? 3 : 4;
      if (j.rawProgress >= 100) {
        j.progress = 100;
        j.status = "done";
        j.step = 4;
        j.stageLabel = "완료 (시연)";
        finished = true;
      } else if (j.progress !== before) {
        moved = true;
      }
    });
    if (finished || councilEnded) stRefresh();
    else if (moved) {
      st.actors.forEach((a) => stPaintActor(a));
      st.titans.forEach((t) => {
        if (!t.dying) stPaintTitan(t);
      });
      stPatchProgress();
    }
  }

  // ---------- 루프 · 마운트 ----------
  function stRefresh(opts = {}) {
    const settle = !!(opts && opts.settle);
    st.jobs = (st.pendingSends || []).concat(st.realJobs).concat(st.demoJobs);
    stSync(false, settle);
    stRenderHud();
    stRenderPanel(settle);
    stPatchProgress();
    stSyncModal();
  }

  function stTickCouncilAndBanter() {
    // 패키지 3 (①단계): 원탁회의 중인 작업이 있으면 중앙 원탁 3인(엘빈·리바이·한지)이 실시간 티키타카 회의를 벌인다.
    // 개시 선언("작전 회의를 개시한다")은 작업당 1회만 출력하고, 이후엔 엘빈·리바이·한지가 셔플된 다양한 전략/위험/연구 대사를 주고받는다.
    // 3인 회의가 실제로 열린 단계("council")에서만 켠다. 엘빈 혼자 하는 준비·검토·자문·지시서 단계에서는 켜지 않는다.
    const councilJobs = st.jobs.filter((j) => j.status === "working" && j.autoStage === "council");
    const cj = councilJobs.find((j) => j.id === st.councilJobId) || councilJobs[0] || null;
    if (cj) {
      if (st.clock >= (st.nextCouncilSay || 0)) {
        const title = stPlainTitle(cj);
        const titlePrev = st.councilAnnouncedTitles.get(title);
        const alreadyOpened = st.councilAnnounced.has(cj.id) || (typeof titlePrev === "number" && st.clock - titlePrev < 120);
        if (st.councilJobId !== cj.id) {
          st.councilJobId = cj.id;
          st.councilTurn = alreadyOpened ? 1 : 0;
        }
        if (!alreadyOpened) {
          st.councilAnnounced.add(cj.id);
          if (st.councilAnnounced.size > 60) {
            const firstKey = st.councilAnnounced.values().next().value;
            st.councilAnnounced.delete(firstKey);
          }
          if (title) {
            st.councilAnnouncedTitles.set(title, st.clock);
            if (st.councilAnnouncedTitles.size > 60) {
              const firstTitle = st.councilAnnouncedTitles.keys().next().value;
              st.councilAnnouncedTitles.delete(firstTitle);
            }
          }
          st.councilTurn = 1;
          st.nextCouncilSay = st.clock + stRand(3.2, 4.0);
          const elvin = st.actors.get("elvin");
          if (elvin && elvin.loc === "village" && !elvin.leaving) {
            const openFn = stPickLine("council:open", ST_COUNCIL_OPEN_LINES);
            stSay(elvin, "", openFn(title), 2.9);
            stVillagePop(elvin, "작전", true);
          }
          return;
        }
        const speakers = ["levi", "hange", "elvin"];
        const turnIdx = ((st.councilTurn || 1) - 1) % speakers.length;
        const cid = speakers[turnIdx];
        st.councilTurn = (st.councilTurn || 1) + 1;
        st.nextCouncilSay = st.clock + stRand(3.2, 4.2);
        const pool = ST_COUNCIL_LINES[cid];
        const picked = pool ? stPickLine(`council:${cid}`, pool) : null;
        const actor = st.actors.get(cid);
        if (actor && picked && actor.loc === "village" && !actor.leaving) {
          stSay(actor, "", picked[0], 2.9);
          stVillagePop(actor, picked[1], true);
        }
      }
      return;
    }
    st.councilJobId = "";
    st.councilTurn = 0;

    // 평시 연출 (전원 경례 중에는 방해하지 않는다)
    if (st.clock < (st.rallyEndAt || 0)) return;

    // 평시 대기 대원 랜덤 한마디 (9~15초 간격, 화면에 말풍선이 조용할 때만 1명씩 원작 대사 출력)
    if (!st.nextIdleChat) st.nextIdleChat = st.clock + stRand(6, 11);
    if (st.clock >= st.nextIdleChat) {
      st.nextIdleChat = st.clock + stRand(9, 15);
      let speakingNow = 0;
      const idlePool = [];
      st.actors.forEach((a) => {
        if (a.loc === "village" && a.sayT > 0) speakingNow += 1;
        if (stCanGreet(a) && ST_CHAT_LINES[a.id] && ST_CHAT_LINES[a.id].length) idlePool.push(a);
      });
      if (speakingNow === 0 && idlePool.length) {
        const speaker = stPickUnique("idle:actor", idlePool, (a) => a.id);
        const line = speaker ? stPickLine(`chat:${speaker.id}`, ST_CHAT_LINES[speaker.id]) : "";
        if (speaker && line) stSay(speaker, "", line, 2.8);
      }
    }

    // 평시 원작 단짝 케미 만담 (16~26초 간격, 실제로 대기 중이고 거리 안에 있는 짝 중에서 중복 없이 골라 주고받기)
    if (st.clock < (st.nextBanter || 10)) return;
    st.nextBanter = st.clock + stRand(16, 26);
    const eligible = ST_BANTER_SKITS.filter((s) => {
      const a1 = st.actors.get(s.a);
      if (!a1 || !stCanGreet(a1)) return false;
      if (!s.b) return true;
      const a2 = st.actors.get(s.b);
      if (!a2 || !stCanGreet(a2)) return false;
      return Math.hypot((a2.x - a1.x) * 16, (a2.y - a1.y) * 9) <= (s.dist || 145);
    });
    if (!eligible.length) return;
    const pick = stPickUnique("banter:skit", eligible, (s) => s.id);
    const a1 = pick ? st.actors.get(pick.a) : null;
    if (!a1) return;
    if (pick.b) {
      const a2 = st.actors.get(pick.b);
      if (!a2) return;
      a1.face = a2.x < a1.x ? -1 : 1;
      a2.face = a1.x < a2.x ? -1 : 1;
      a1.hold = 1.6;
      a2.hold = 4.2;
      stSay(a1, pick.toA, pick.lineA, 2.8);
      setTimeout(() => {
        if (st.mounted && a2.loc === "village" && !a2.leaving && a2.sayT <= 0) {
          stSay(a2, pick.toB, pick.lineB, 2.9);
          if (pick.pop) stVillagePop(a2, pick.pop);
        }
      }, 1450);
    } else {
      stSay(a1, "", pick.lineA, 2.8);
      if (pick.pop) stVillagePop(a1, pick.pop);
    }
  }

  // ---------- 광장 옹기종기 소모임 · 놀기 시스템 (A안: 최대 1~2팀 × 3~4인, 8채 건물 테마 연동 + 업무 시 즉시 해산) ----------
  const ST_HANGOUT_THEMES = [
    {
      id: "feast",
      badge: "🍖 간식 타임",
      prefer: ["sasha", "connie", "jean", "hitch", "falco", "pieck", "kenny"],
      pops: ["🍖", "♪", "😄"],
      cheerful: true,
      scripts: [
        [
          "야, 방금 주방에서 갓 구운 감자빵 얻어 왔어! 다들 모여 봐!",
          "오오, 냄새 미쳤다! 한 입만 나눠 줘!",
          "이거 먹고 나면 다음 원정도 문제없겠는데?!",
        ],
        [
          "오늘 저녁 메뉴가 고기 스튜라던데 진짜야?!",
          "몰래 훔쳐봤는데 솥이 아주 묵직하더라니까!",
          "다들 일 빨리 끝내고 식당 1등으로 달려가자!",
        ],
        [
          "잠깐 숨 좀 돌리고 간식 타임 가질래?",
          "좋지! 배가 든든해야 코드도 버그 없이 짜지!",
          "다음엔 내가 간식 쏠게, 약속했다!",
        ],
      ],
    },
    {
      id: "spar",
      badge: "⚔️ 훈련 수다",
      prefer: ["levi", "mikasa", "eren", "annie", "kenny", "porco", "floch", "reiner", "ymir"],
      pops: ["⚔️", "🔥", "✨"],
      cheerful: true,
      scripts: [
        [
          "몸 좀 풀 겸 입체기동 방향 전환 자세 한번 맞춰 볼래?",
          "좋아, 가스 아끼면서 꺾는 각도는 내가 안 지지!",
          "오, 방금 스텝 엄청 깔끔했는데? 실전에서도 기대된다!",
        ],
        [
          "야, 다들 칼날 점검 끝냈어? 누가 제일 빨리 교체하나 볼까?",
          "그거야 당연히 내가 1등이지, 덤벼 봐!",
          "하하, 역시 우리 병단 실력은 녹슬지 않았어!",
        ],
        [
          "거인 목덜미 노릴 때 타이밍 얘기 좀 해 볼까?",
          "무리하게 먼저 들어가지 말고 신호 보고 한 번에 베는 게 정석이지!",
          "좋아, 다음 출격 땐 호흡 딱 맞춰서 쓸어 버리자!",
        ],
      ],
    },
    {
      id: "tea",
      badge: "☕ 티타임",
      prefer: ["levi", "hange", "armin", "pieck", "zeke", "historia", "yelena", "moblit", "onyankopon", "petra"],
      pops: ["☕", "💡", "✨"],
      cheerful: false,
      scripts: [
        [
          "따뜻한 홍차 한 잔 하면서 아까 아이디어 마저 얘기할래?",
          "좋아, 아까 그 구조 조금만 다듬으면 훨씬 깔끔해질 것 같아.",
          "오, 그 관점은 생각 못 했는데! 메모해 뒀다가 써먹자!",
        ],
        [
          "광장이 넓어지니까 여기서 차 마시며 수다 떨기 딱 좋네.",
          "맞아, 바람도 잘 통하고 다들 얼굴도 한눈에 보여서 편해.",
          "여유 있을 때 이렇게 숨 고르는 게 오래 가는 비결이지.",
        ],
        [
          "요즘 새 장비랑 책 자료 정리한 거 잠깐 구경할래?",
          "오오, 핵심만 딱 정리해 놨네! 이거 진짜 도움 되겠다.",
          "필요하면 언제든 물어봐, 같이 파 보면 금방 풀리니까!",
        ],
      ],
    },
    {
      id: "patrol",
      badge: "🍻 전우 수다",
      prefer: ["hange", "pixis", "nile", "eld", "oluo", "marlo", "bertholdt", "miche", "jean", "reiner"],
      pops: ["🍻", "♪", "😄"],
      cheerful: true,
      scripts: [
        [
          "다들 오늘 구역 이상 없나? 잠깐 모여서 안부나 나누세!",
          "성문 쪽도 조용하고, 광장 분위기도 아주 평화롭습니다!",
          "좋아, 평화로울 때 웃어 둬야 비상시에 힘이 나지!",
        ],
        [
          "어이, 다들 요즘 컨디션 어때? 예비 대원들도 적응 잘하나?",
          "덕분에 금방 익숙해졌어! 다들 반겨 줘서 든든하네.",
          "언제든 부르면 바로 출격할 수 있게 대기하고 있을게!",
        ],
        [
          "잠깐 모여 서서 수다 좀 떨다가 교대할까?",
          "그러지! 혼자 서 있는 것보다 같이 얘기하니까 시간 금방 가네.",
          "좋아, 이제 슬슬 각자 자리로 돌아가서 경계 서자고!",
        ],
      ],
    },
  ];

  function stCanJoinHangout(a) {
    if (!a || ST_TABLE_CHAIRS.has(a.id)) return false;
    return (
      a.loc === "village" &&
      !a.leaving &&
      !a.hurry &&
      !a.job &&
      !a.task &&
      !a.flagJob &&
      !a.stuckJob &&
      !a.rest &&
      !a.trip &&
      !a.hangout &&
      a.hold <= 0 &&
      a.expectT <= 0 &&
      a.greetT <= 0 &&
      a.cheerT <= 0 &&
      a.sayT <= 0 &&
      a.saluteT <= 0 &&
      a.saluteDelay <= 0
    );
  }

  function stLeaveHangout(a, walkHome) {
    if (!a || !a.hangout) return;
    const g = a.hangout.group;
    a.hangout = null;
    a.playPose = "";
    a.playPoseT = 0;
    a.playHopT = 0;
    if (g && Array.isArray(g.members)) {
      g.members = g.members.filter((m) => m !== a);
    }
    if (walkHome && a.loc === "village" && !a.leaving && !a.task && !a.job && !a.flagJob && !a.stuckJob) {
      a.act = "calm";
      stWalkTo(a, a.home, true);
    }
  }

  function stDissolveHangout(g) {
    if (!g) return;
    if (g.ringEl) {
      g.ringEl.remove();
      g.ringEl = null;
    }
    const list = (g.members || []).slice();
    g.members = [];
    list.forEach((a) => stLeaveHangout(a, true));
  }

  function stEnsureHangoutRing(g) {
    if (!g || g.ringEl || !st.dom || !st.dom.villageLayer) return;
    const ring = document.createElement("div");
    ring.className = "st-hangout-ring";
    ring.style.left = `${g.hub.x.toFixed(2)}%`;
    ring.style.top = `${g.hub.y.toFixed(2)}%`;
    ring.innerHTML = `<span class="st-hangout-badge">${esc(g.theme.badge || "♪ 모임")}</span>`;
    st.dom.villageLayer.appendChild(ring);
    g.ringEl = ring;
  }

  function stVillageAnySpeaking() {
    for (const a of st.actors.values()) {
      if (a.loc === "village" && a.sayT > 0) return true;
    }
    return false;
  }

  // 모임 대형(모임 중심 기준 %): 뒤에 둘, 앞 가운데에 하나. 앞사람 몸이 뒷사람 얼굴·이름표를 가리지 않게 가로로 엇갈려 선다.
  // 모임 이름표는 뒷줄 두 사람 머리 사이(앞사람 머리 위)에 뜬다 (styles.css 의 .st-hangout-badge).
  const ST_HANGOUT_SHAPE = [[-3.9, -1.2], [3.9, -1.2], [0, 2.4]];

  // 수다 모임: 가까이 서 있는 대원 3명이 그 사이 빈 돌바닥으로 몇 걸음 모인다.
  // 멀리 걸어가 남의 자리 위에 겹쳐 서지 않도록, 모이는 곳은 참가자들 한가운데 근처에서 누구도 가리지 않는 곳으로 고른다.
  function stSpawnHangout() {
    if (!st.hangouts) st.hangouts = [];
    const theme = stPickUnique("hangout:theme", ST_HANGOUT_THEMES, (t) => t.id) || ST_HANGOUT_THEMES[0];
    const pool = [];
    st.actors.forEach((a) => {
      if (stCanJoinHangout(a) && a.mode === "idle") pool.push(a);
    });
    if (pool.length < 3) return false;
    const preferSet = new Set(theme.prefer || []);
    const hosts = pool.filter((a) => preferSet.has(a.id));
    const host = (hosts.length ? hosts : pool)[Math.floor(Math.random() * (hosts.length ? hosts.length : pool.length))];
    // 이미 열린 모임 바로 옆에는 또 열지 않는다.
    if (st.hangouts.some((g) => Math.hypot((g.hub.x - host.x) * 16, (g.hub.y - host.y) * 9) < 330)) return false;
    const near = pool
      .filter((a) => a !== host)
      .map((a) => ({ a, d: Math.hypot((a.x - host.x) * 16, (a.y - host.y) * 9) - (preferSet.has(a.id) ? 70 : 0) }))
      .sort((u, v) => u.d - v.d)
      .slice(0, 2)
      .filter((u) => u.d < 330);
    if (near.length < 2) return false;
    const picked = [host].concat(near.map((u) => u.a));
    const n = picked.length;
    const cx = picked.reduce((s, a) => s + a.x, 0) / n;
    const cy = picked.reduce((s, a) => s + a.y, 0) / n;
    const b = stHomeBounds();
    const skip = new Set(picked);
    let best = null;
    for (let k = 0; k < 36; k += 1) {
      const hub = { x: cx + (k ? stRand(-5, 5) : 0), y: cy + (k ? stRand(-5, 5) : 0) };
      let room = 99;
      const spots = [];
      for (const [ox, oy] of ST_HANGOUT_SHAPE) {
        const sp = { x: hub.x + ox, y: hub.y + oy };
        const fix = { x: sp.x, y: sp.y };
        stStandFix(fix, b);
        const r = Math.abs(fix.x - sp.x) > 0.05 || Math.abs(fix.y - sp.y) > 0.05 ? 0 : stSpotClearance(sp.x, sp.y, skip);
        room = Math.min(room, r);
        if (!room) break;
        spots.push(sp);
      }
      if (!room) continue;
      const score = room - Math.hypot((hub.x - cx) * 16, (hub.y - cy) * 9) / 300;
      if (!best || score > best.score) best = { hub, spots, score };
    }
    if (!best) return false; // 근처에 빈 돌바닥이 없으면 이번에는 모이지 않는다
    const hub = { id: `hub-${Math.round(st.clock * 10)}`, x: best.hub.x, y: best.hub.y, n: stHomeNode(best.hub.x, best.hub.y) };
    const script = stPickLine(`hangout:script:${theme.id}`, theme.scripts) || theme.scripts[0];
    const group = {
      id: `${theme.id}-${Math.round(st.clock * 10)}`,
      hub,
      theme,
      script,
      members: picked,
      phase: "gather",
      step: 0,
      nextLineAt: 0,
      endAt: st.clock + 24,
      createdAt: st.clock,
    };
    // 왼쪽에 있던 대원이 왼쪽 자리로 가게 짝지어 서로 엇갈려 걷지 않게 한다.
    const order = picked.slice().sort((u, v) => u.x - v.x);
    const spots = best.spots.slice().sort((u, v) => u.x - v.x);
    order.forEach((a, idx) => {
      a.habit = false;
      a.rest = false;
      a.act = "calm";
      a.hangout = { group, phase: "go", cx: hub.x, cy: hub.y };
      // 몇 걸음 거리라 길 지점을 돌아가지 않고 곧장 걷는다.
      stWalkTo(a, { x: spots[idx].x, y: spots[idx].y, n: a.at }, true);
    });
    st.hangouts.push(group);
    return true;
  }

  function stTickHangouts(dt) {
    if (ST_REDUCED || st.catchup) return;
    if (!st.hangouts) st.hangouts = [];
    const busyGlobal = Boolean(st.councilJobId) || st.clock < (st.rallyEndAt || 0);
    if (busyGlobal) {
      if (st.hangouts.length) {
        st.hangouts.forEach(stDissolveHangout);
        st.hangouts = [];
      }
      return;
    }

    const active = [];
    for (const g of st.hangouts) {
      // 업무·지시·출격 발생 대원은 즉시 모임에서 이탈시킨다 (Preemptive Interrupt)
      const keep = [];
      for (const a of g.members) {
        if (!a || a.loc !== "village" || a.task || a.job || a.leaving || a.flagJob || a.stuckJob || a.hurry || a.saluteT > 0 || !a.hangout || a.hangout.group !== g) {
          if (a && a.hangout && a.hangout.group === g) stLeaveHangout(a, false);
        } else {
          keep.push(a);
        }
      }
      g.members = keep;
      if (g.members.length < 2 || st.clock >= g.endAt) {
        stDissolveHangout(g);
        continue;
      }
      const arrived = g.members.filter((a) => a.hangout && a.hangout.phase === "here");
      if (g.phase === "gather") {
        if (arrived.length >= 2) {
          g.phase = "chat";
          g.nextLineAt = st.clock + stRand(0.4, 0.9);
          g.endAt = st.clock + stRand(18, 24);
          stEnsureHangoutRing(g);
        } else if (st.clock - g.createdAt > 14) {
          stDissolveHangout(g);
          continue;
        }
      } else if (g.phase === "chat" && arrived.length >= 2) {
        if (g.step < g.script.length && st.clock >= g.nextLineAt && !stVillageAnySpeaking()) {
          const speaker = arrived[g.step % arrived.length];
          const listener = arrived[(g.step + 1) % arrived.length];
          const line = g.script[g.step];
          speaker.face = listener.x < speaker.x ? -1 : 1;
          listener.face = speaker.x < listener.x ? -1 : 1;
          stSay(speaker, stShortName(listener.emp), line, 2.9);
          const pop = g.theme.pops[g.step % g.theme.pops.length];
          if (pop) stVillagePop(speaker, pop, true);
          if (g.theme.cheerful && (g.step === 0 || g.step === g.script.length - 1)) {
            speaker.playPose = "cheer";
            speaker.playPoseT = 1.6;
            listener.playHopT = 0.55;
          } else {
            speaker.playHopT = 0.55;
            listener.act = "nod";
          }
          g.step += 1;
          g.nextLineAt = st.clock + stRand(3.4, 4.3);
        } else if (g.step >= g.script.length && Math.random() < dt * 0.35) {
          // 대화가 끝난 뒤 잠깐 서로 점프·환호하며 놀다 해산
          const buddy = arrived[Math.floor(Math.random() * arrived.length)];
          if (buddy && buddy.playHopT <= 0 && buddy.playPoseT <= 0) {
            if (g.theme.cheerful && Math.random() < 0.55) {
              buddy.playPose = "cheer";
              buddy.playPoseT = 1.3;
            } else {
              buddy.playHopT = 0.55;
            }
          }
        }
      }
      active.push(g);
    }
    st.hangouts = active;

    if (!st.nextHangoutAt) st.nextHangoutAt = st.clock + stRand(1.2, 2.0);
    if (st.clock >= st.nextHangoutAt) {
      if (st.hangouts.length < 2) {
        stSpawnHangout();
      }
      st.nextHangoutAt = st.clock + (st.hangouts.length < 2 ? stRand(9, 14) : stRand(12, 18));
    }
  }

  // 걸어 다니는 대원이 좌우 건물(마구간·대장간·식당·숙소)과 안뜰 소품·화롯불·원탁 위로 올라가지 못하게 막고, 안뜰 바닥과 성문 통로만 열어 둔다.
  function stClampWalkable(a) {
    if ((a.leaving || a.y < 22.0) && a.y < 24.5 && a.x >= 46.5 && a.x <= 53.5) {
      a.x = stClamp(a.x, 48.0, 52.0);
      a.y = stClamp(a.y, ST_GATE.y, 88.6);
      return;
    }
    stStandFix(a, { x0: 13.5, x1: 86.5, y0: 21.8, y1: 88.6 });
  }

  // 마을 안 보행 회피: 발끝 기준 좁은 반경(3.4% x 3.2%)에서만 진행 방향의 옆(접선)으로 살짝 비켜 가게 해 뒷걸음질·제자리 걸음을 원천 방지한다.
  function stSeparateVillage(dt) {
    const list = [];
    st.actors.forEach((a) => {
      if (a.loc === "village") list.push(a);
    });
    const RX = 3.4;
    const RY = 3.2;
    list.forEach((a) => {
      if (a.mode !== "walk") return;
      const tx = (a.x - ST_TABLE_ZONE.x) / ST_TABLE_ZONE.rx;
      const ty = (a.y - ST_TABLE_ZONE.y) / ST_TABLE_ZONE.ry;
      const td = Math.hypot(tx, ty);
      if (td > 0.001 && td < 1) {
        const push = (1 - td) * Math.min(1, dt * 12);
        a.x += (tx / td) * ST_TABLE_ZONE.rx * push;
        a.y += (ty / td) * ST_TABLE_ZONE.ry * push;
      }
    });
    for (let i = 0; i < list.length; i += 1) {
      for (let j = i + 1; j < list.length; j += 1) {
        const a = list[i];
        const b = list[j];
        if ((a.leaving && a.y < 23 && Math.abs(a.x - ST_NODES[1].x) < 4) || (b.leaving && b.y < 23 && Math.abs(b.x - ST_NODES[1].x) < 4)) continue;
        let wa = a.mode === "walk" ? 1 : 0;
        let wb = b.mode === "walk" ? 1 : 0;
        if (wa + wb <= 0) continue;
        let dx = (b.x - a.x) / RX;
        let dy = (b.y - a.y) / RY;
        let d = Math.hypot(dx, dy);
        if (d >= 1 || d < 0.001) continue;
        const ux = dx / d;
        const uy = dy / d;
        const sum = wa + wb;
        wa /= sum;
        wb /= sum;
        const overlap = (1 - d) * Math.min(1, dt * 10);
        // 뒤로 밀어내지 않고 옆(수직 접선 방향) 위주로만 부드럽게 비켜 가게 한다
        if (wa > 0) {
          a.x += (-ux * 0.25 + uy * 0.85) * RX * overlap * wa;
          a.y += (-uy * 0.25 - ux * 0.85) * RY * overlap * wa;
        }
        if (wb > 0) {
          b.x += (ux * 0.25 - uy * 0.85) * RX * overlap * wb;
          b.y += (uy * 0.25 + ux * 0.85) * RY * overlap * wb;
        }
      }
    }
    list.forEach((a) => {
      if (a.mode === "walk") stClampWalkable(a);
    });
  }

  const ST_SALUTE_SOLO_LINES = {
    elvin: ["전진하라. 심장을 바쳐라.", "나의 병사들이여, 싸워라!", "인류의 승리를 위해, 심장을 바쳐라."],
    levi: ["…심장을 바쳐라.", "후회 없는 선택을 해라. 심장을 바쳐라."],
    hange: ["심장을 바쳐라! 조사병단답게!", "진실을 향해! 심장을 바쳐라!"],
    mikasa: ["심장을 바쳐라.", "싸워라. 심장을 바쳐라."],
    eren: ["심장을 바쳐라!!", "자유를 향해! 심장을 바쳐라!!"],
    armin: ["심장을 바치겠습니다!", "벽 밖을 향해, 심장을 바치겠습니다!"],
    jean: ["심장을 바쳐라! 각오해 두라고!", "병사의 책임을 다한다! 심장을 바쳐라!"],
    sasha: ["심장을 바쳐라!! (고기 몫도!)", "심장을 바치겠습니다!! 배불리 먹고!"],
    connie: ["심장을 바쳐라!!", "조사병단 파이팅! 심장을 바쳐라!!"],
    petra: ["심장을 바치겠습니다!", "리바이반의 이름으로, 심장을 바치겠습니다!"],
    oluo: ["심장을 바쳐라! 본받으라고!", "베테랑답게— 심장을 바쳐라!"],
    eld: ["심장을 바쳐라. 경계 이상 무.", "규율을 지켜라. 심장을 바쳐라."],
    moblit: ["심장을 바치겠습니다!", "분대장님과 함께, 심장을 바치겠습니다!"],
    miche: ["…심장을 바쳐라.", "포기란 없다. 심장을 바쳐라."],
    historia: ["심장을 바쳐라!", "모두를 위해, 심장을 바쳐라!"],
    ymir: ["흥, 심장을 바쳐라.", "당당하게 살아남아라. 심장을 바쳐라."],
    annie: ["…심장을 바쳐라.", "…임무는 완수한다."],
    reiner: ["심장을 바쳐라!!", "병사로서 끝까지, 심장을 바쳐라!!"],
    bertholdt: ["심장을 바치겠습니다!", "최선을 다해… 심장을 바치겠습니다."],
    falco: ["저도 끝까지— 심장을 바치겠습니다!", "포기하지 않겠습니다! 심장을 바쳐라!"],
    floch: ["심장을 바쳐라!! 타협은 없다!!", "우리가 해낸다! 심장을 바쳐라!!"],
    hitch: ["에이, 알았어~ 심장을 바쳐라!", "할 땐 제대로 한다고! 심장을 바쳐라!"],
    kenny: ["헤헤, 한번 맞춰 주지. 심장을 바쳐라!", "재밌군… 심장을 바쳐라!"],
    marlo: ["원칙과 신념으로— 심장을 바치겠습니다!", "정의의 이름으로! 심장을 바쳐라!"],
    nile: ["질서와 책임으로, 심장을 바쳐라.", "지켜야 할 것을 위해. 심장을 바쳐라."],
    onyankopon: ["모두 함께 날아오릅시다! 심장을 바쳐라!", "믿음으로 돌파합니다! 심장을 바쳐라!"],
    pieck: ["차분하게 끝까지~ 심장을 바쳐라.", "내 판단대로, 심장을 바쳐라~"],
    pixis: ["허허, 노병도 빠질 수 없지! 심장을 바쳐라!", "자네들과 함께라면야! 심장을 바쳐라!"],
    porco: ["기다렸다고! 심장을 바쳐라!!", "제일 먼저 돌파한다! 심장을 바쳐라!!"],
    yelena: ["경의를 표하죠. 심장을 바쳐라.", "완벽한 계획을 위해. 심장을 바쳐라."],
    zeke: ["흠, 꽤 근사한 구호군. 심장을 바쳐라.", "계산대로 끝내지. 심장을 바쳐라."],
  };
  const ST_RALLY_CHIEF_LINES = [
    "전원, 심장을 바쳐라!!",
    "나의 병사들이여, 전진하라! 심장을 바쳐라!!",
    "인류의 승리를 향해, 심장을 바쳐라!!",
  ];
  const ST_RALLY_SHOUT_LINES = {
    levi: "…심장을 바쳐라.",
    mikasa: "심장을 바쳐라!",
    eren: "심장을 바쳐라!!",
    hange: "심장을 바쳐라!!",
    armin: "예, 단장님! 심장을 바쳐라!",
    jean: "심장을 바쳐라!!",
    sasha: "심장을 바쳐라!!",
    connie: "예! 심장을 바쳐라!!",
    petra: "심장을 바치겠습니다!",
    reiner: "심장을 바쳐라!!",
    historia: "심장을 바쳐라!",
    eld: "심장을 바쳐라!",
    miche: "심장을 바쳐라!",
    falco: "예! 심장을 바치겠습니다!",
    floch: "심장을 바쳐라!!",
    hitch: "알았어~ 심장을 바쳐라!",
    kenny: "헤헤, 심장을 바쳐라!",
    marlo: "심장을 바치겠습니다!",
    nile: "심장을 바쳐라.",
    onyankopon: "함께 갑니다! 심장을 바쳐라!",
    pieck: "심장을 바쳐라~",
    pixis: "허허, 심장을 바쳐라!",
    porco: "심장을 바쳐라!!",
    yelena: "심장을 바쳐라.",
    zeke: "심장을 바쳐라.",
  };

  function stTriggerSaluteRally(manual) {
    if (ST_REDUCED || st.catchup) return false;
    const chief = stChiefHome();
    if (!chief || !chief.poses.includes("salute")) return false;
    if (!manual && (chief.task || chief.hold > 0 || st.errand || chief.flagJob || chief.stuckJob)) return false;
    if (!manual && st.clock < (st.rallyEndAt || 0)) return false;

    const chiefDur = 4.6;
    const squadDur = 3.9;
    st.rallyEndAt = st.clock + chiefDur + 0.6;
    st.nextRallyAt = st.clock + stRand(120, 180);
    st.nextSoloSaluteAt = Math.max(st.nextSoloSaluteAt || 0, st.clock + stRand(35, 60));

    chief.saluteDelay = 0;
    chief.saluteDur = chiefDur;
    chief.saluteT = chiefDur;
    chief.saluteRally = true;
    chief.saluteLine = "";
    chief.saluteCrest = false;
    chief.rest = false;
    stSay(chief, "", stPickLine("rally:chief", ST_RALLY_CHIEF_LINES), 4.2);
    stVillagePopCrest(chief, true);
    stFireFlare("gold", 50);
    v2Notify.playSalute();

    const eligible = [];
    st.actors.forEach((a) => {
      if (a === chief || a.loc !== "village" || a.leaving || a.flagJob || a.stuckJob) return;
      if (!a.poses.includes("salute")) return;
      eligible.push(a);
    });

    // 화면이 말풍선으로 뒤덮이지 않게, 서로 거리가 떨어진 대원 4명만 대표로 외치고 나머지는 조사병단 문장을 띄운다.
    const priority = ["levi", "mikasa", "eren", "hange", "armin", "sasha", "jean", "reiner", "historia", "petra", "connie", "pieck", "zeke", "pixis", "onyankopon", "porco", "falco", "marlo", "hitch"];
    const pool = eligible.slice().sort((a, b) => {
      const ia = priority.indexOf(a.id);
      const ib = priority.indexOf(b.id);
      const ra = (ia >= 0 ? ia : 40) + Math.random() * 6;
      const rb = (ib >= 0 ? ib : 40) + Math.random() * 6;
      return ra - rb;
    });
    const shouters = new Set();
    const chosenPts = [{ x: chief.x, y: chief.y }];
    for (const a of pool) {
      if (shouters.size >= 4) break;
      // 좌측 AI 직원 도크·우측 작전 상태창 가장자리에서 말풍선이 잘리지 않도록 중앙 광장권 대원에게 우선 말풍선을 배정한다.
      if (a.x < 31 || a.x > 75) continue;
      const farEnough = chosenPts.every((p) => Math.hypot((a.x - p.x) * 16, (a.y - p.y) * 9) > 175);
      if (!farEnough) continue;
      shouters.add(a.id);
      chosenPts.push({ x: a.x, y: a.y });
    }

    eligible.forEach((a) => {
      const dist = Math.hypot((a.x - chief.x) * 16, (a.y - chief.y) * 9);
      a.saluteDelay = 0.25 + stClamp(dist / 950, 0, 0.35);
      a.saluteDur = squadDur;
      a.saluteRally = true;
      a.saluteLine = shouters.has(a.id) ? (ST_RALLY_SHOUT_LINES[a.id] || "심장을 바쳐라!") : "";
      a.saluteCrest = !shouters.has(a.id);
    });
    return true;
  }

  function stTickSaluteEvents() {
    if (ST_REDUCED || st.catchup || st.scene !== "village") return;
    if (!st.nextRallyAt) st.nextRallyAt = st.clock + stRand(110, 165);
    if (!st.nextSoloSaluteAt) st.nextSoloSaluteAt = st.clock + stRand(20, 36);

    if (st.clock >= st.nextRallyAt) {
      if (!stTriggerSaluteRally(false)) {
        st.nextRallyAt = st.clock + stRand(20, 35);
      }
      return;
    }

    if (st.clock >= st.nextSoloSaluteAt && st.clock >= (st.rallyEndAt || 0)) {
      st.nextSoloSaluteAt = st.clock + stRand(42, 74);
      const candidates = [];
      st.actors.forEach((a) => {
        if (a.loc !== "village" || a.leaving || a.job || a.task || a.flagJob || a.stuckJob || a.rest) return;
        if (a.mode !== "idle" || a.hold > 0 || a.greetT > 0 || a.sayT > 0 || a.saluteT > 0 || a.saluteDelay > 0) return;
        if (!a.poses.includes("salute")) return;
        candidates.push(a);
      });
      if (candidates.length) {
        const pick = candidates[Math.floor(Math.random() * candidates.length)];
        const dur = stRand(2.6, 3.2);
        pick.saluteDelay = 0;
        pick.saluteT = dur;
        pick.saluteRally = false;
        pick.rest = false;
        if (Math.random() < 0.55) {
          const sPool = ST_SALUTE_SOLO_LINES[pick.id];
          const sLine = Array.isArray(sPool) ? stPickLine(`salute:${pick.id}`, sPool) : sPool || "심장을 바쳐라!";
          stSay(pick, "", sLine, Math.min(2.6, dur));
        } else {
          stVillagePopCrest(pick, true);
        }
      }
    }
  }

  // ---------- 진격거 배경 연출: 신호탄 · 새 떼 · 성벽 너머 초대형 거인 ----------
  function stFireFlare(color, xPct) {
    if (ST_REDUCED || st.catchup || !st.dom || !st.dom.villageAmbient) return;
    if (st.clock - (st.lastFlareAt || -99) < 1.1) return;
    st.lastFlareAt = st.clock;
    const x = typeof xPct === "number" ? xPct : stRand(46.8, 53.2);
    const wind = stRand(0.8, 2.0) * (Math.random() < 0.5 ? 1 : -1);
    const wrap = document.createElement("div");
    wrap.className = `st-flare is-${color || "green"}`;
    wrap.style.setProperty("--x", `${x.toFixed(1)}%`);
    wrap.style.setProperty("--wind", `${wind.toFixed(2)}cqw`);
    let puffs = "";
    for (let i = 0; i < 6; i += 1) {
      const at = 22 + i * 14 + stRand(-3, 3);
      const sz = stRand(3.2, 5.2);
      const dx = wind * (0.35 + i * 0.16) + stRand(-0.6, 0.6);
      const dl = (0.14 + i * 0.11).toFixed(2);
      puffs += `<i class="st-flare-puff" style="--at:${at.toFixed(0)}%;--sz:${sz.toFixed(1)}cqh;--dx:${dx.toFixed(2)}cqw;--dl:${dl}s"></i>`;
    }
    wrap.innerHTML = `<i class="st-flare-beam"></i><i class="st-flare-spark"></i>${puffs}`;
    st.dom.villageAmbient.appendChild(wrap);
    if (st.scene === "village") v2Notify.playFlare();
    setTimeout(() => wrap.remove(), 5700);
  }

  function stSpawnBirds() {
    if (ST_REDUCED || st.catchup || !st.dom || !st.dom.villageAmbient) return;
    const el = document.createElement("div");
    el.className = "st-bird-flock";
    el.style.setProperty("--top", `${stRand(2.4, 8.2).toFixed(1)}%`);
    el.style.setProperty("--dur", `${stRand(16, 23).toFixed(1)}s`);
    el.innerHTML = `<svg viewBox="0 0 120 40" aria-hidden="true">
      <path class="wing" d="M8 20 Q14 11 20 18 Q26 11 32 20" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round"/>
      <path class="wing" style="animation-delay:-0.25s" d="M46 12 Q51 5 56 11 Q61 5 66 12" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"/>
      <path class="wing" style="animation-delay:-0.5s" d="M78 24 Q82 18 86 23 Q90 18 94 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"/>
    </svg>`;
    st.dom.villageAmbient.appendChild(el);
    setTimeout(() => el.remove(), 24000);
  }

  function stTriggerColossal() {
    if (ST_REDUCED || st.catchup || !st.dom || !st.dom.colossalSlot) return;
    if (st.dom.colossalSlot.childElementCount > 0) return;
    const titan = document.createElement("div");
    titan.className = "st-colossal";
    titan.innerHTML = `<svg viewBox="0 0 120 82" aria-hidden="true">
      <path d="M22 82 C20 50 28 14 60 12 C92 14 100 50 98 82 Z" fill="#8b3428" stroke="#2c120d" stroke-width="4"/>
      <path d="M36 22 Q60 16 84 22 M30 34 Q60 28 90 34 M28 48 Q60 44 92 48" fill="none" stroke="#c46a56" stroke-width="3" opacity="0.72"/>
      <path d="M44 16 L46 42 M76 16 L74 42 M60 13 L60 40" fill="none" stroke="#5b1c15" stroke-width="2.5" opacity="0.7"/>
      <ellipse cx="44" cy="48" rx="8" ry="4.5" fill="#1e0b08"/>
      <ellipse cx="76" cy="48" rx="8" ry="4.5" fill="#1e0b08"/>
      <circle cx="44" cy="48" r="2.4" fill="#ffe794"/>
      <circle cx="76" cy="48" r="2.4" fill="#ffe794"/>
      <path d="M54 58 L60 52 L66 58 Z" fill="#2c120d"/>
      <path d="M36 69 Q60 64 84 69 L82 78 Q60 74 38 78 Z" fill="#e8dcc8" stroke="#2c120d" stroke-width="2.2"/>
    </svg>`;
    st.dom.colossalSlot.appendChild(titan);
    for (let i = 0; i < 6; i += 1) {
      const s = document.createElement("i");
      s.className = "st-colossal-steam";
      s.style.setProperty("--x", `${stRand(24, 76).toFixed(0)}%`);
      s.style.setProperty("--sz", `${stRand(2.8, 4.8).toFixed(1)}cqh`);
      s.style.setProperty("--dx", `${stRand(-1.8, 1.8).toFixed(2)}cqw`);
      s.style.setProperty("--dl", `${(0.4 + i * 0.48).toFixed(2)}s`);
      st.dom.colossalSlot.appendChild(s);
    }
    const g = stGateGuard();
    if (g && g.sayT <= 0 && st.clock >= (st.rallyEndAt || 0)) {
      stSay(g, "", g.id === "miche" ? "…킁?! 성벽 너머로 뜨거운 증기 냄새가…!" : "어?! 저 멀리 성벽 너머로 거인이…!", 3.2);
    }
    setTimeout(() => {
      if (st.dom && st.dom.colossalSlot) st.dom.colossalSlot.innerHTML = "";
    }, 7600);
  }

  function stTickAmbientEvents() {
    if (ST_REDUCED || st.catchup || st.scene !== "village") return;
    if (!st.nextBirdsAt) st.nextBirdsAt = st.clock + stRand(6, 14);
    if (!st.nextColossalAt) st.nextColossalAt = st.clock + stRand(160, 260);
    if (st.clock >= st.nextBirdsAt) {
      st.nextBirdsAt = st.clock + stRand(34, 56);
      stSpawnBirds();
    }
    if (st.clock >= st.nextColossalAt) {
      const backlog = stCounts().approval;
      st.nextColossalAt = st.clock + (backlog >= 3 ? stRand(110, 170) : stRand(220, 340));
      stTriggerColossal();
    }
  }

  function stTickLiveProgress() {
    if (st.clock < (st.nextProgressAt || 0)) return;
    st.nextProgressAt = st.clock + 1.0;
    const nowMs = Date.now();
    let changed = false;
    (st.pendingSends || []).concat(st.realJobs).forEach((j) => {
      if (j.status !== "working" && !stIsPreDeploy(j)) return;
      const next = stComputeProgress5(j, nowMs);
      if (next !== j.progress) {
        j.progress = next;
        changed = true;
      }
    });
    if (changed) {
      st.actors.forEach((a) => stPaintActor(a));
      st.titans.forEach((t) => {
        if (!t.dying) stPaintTitan(t);
      });
    }
    stPatchProgress();
  }

  function stStep(dt) {
    st.clock += dt;
    if (st.demo) stDemoTick(dt);
    stTickLiveProgress();
    stTickCouncilAndBanter();
    stTickHangouts(dt);
    stTickSaluteEvents();
    stTickAmbientEvents();
    stTickChief(dt);
    const inRaid = st.dom.stage.classList.contains("has-raid");
    if (!inRaid) st.titans.forEach((t) => {
      if (!t.dying) stTickTitan(t, dt);
    });
    st.actors.forEach((a) => {
      if (a.sayT > 0) {
        a.sayT -= dt;
        if (a.sayT <= 0) stHush(a);
      }
      if (a.loc === "village") stTickVillage(a, dt);
      else if (a.loc === "battle" && !inRaid) stTickBattle(a, dt);
      else if (a.loc === "returning") stTickReturn(a, dt);
    });
    stSeparateVillage(dt);
  }

  function stTick(ts) {
    if (!st.mounted) return;
    const rawGap = Math.max(0, (ts - (st.last || ts)) / 1000);
    st.last = ts;
    if (rawGap > 2.5) {
      // 탭/창이 오래 비활성화되어 있던 경우 30초 물리 루프를 한 번에 몰아 돌리지 않고 시계와 진행률만 즉시 맞춘다.
      st.catchup = true;
      st.clock += Math.min(rawGap, 30);
      st.nextProgressAt = 0;
      stTickLiveProgress();
      stStep(0.05);
      st.catchup = false;
    } else {
      st.catchup = false;
      let remain = rawGap;
      while (remain > 0.0005) {
        const dt = Math.min(0.05, remain);
        remain -= dt;
        stStep(dt);
      }
    }
    const inBattleScene = st.scene === "battle";
    const inYard = st.dom.stage.classList.contains("has-yard");
    if (st.courtyard) {
      try {
        st.courtyard.tick(ts, st.dom.stage.dataset.tod, inYard, stReadShowProjects());
      } catch (_) {
        // A canvas failure must not stop the chat, stage clock or scene switch.
        st.courtyard.close();
        st.courtyard = null;
        stRenderHud();
      }
    }
    const inRaid = st.dom.stage.classList.contains("has-raid");
    if (st.raid) {
      try {
        st.raid.tick(ts, inRaid, stReadShowProjects());
      } catch (_) {
        st.raid.close();
        st.raid = null;
        stRenderHud();
      }
    }
    if (inBattleScene && !inRaid) {
      st.titans.forEach((t) => {
        if (!t.dying) stApplyTitan(t);
      });
    }
    if (!inYard && !inRaid) st.actors.forEach((a) => {
      if ((a.loc === "village") !== inBattleScene) stApply(a);
    });
    st.raf = requestAnimationFrame(stTick);
  }

  function stUnmount() {
    if (!st.mounted) return;
    st.raid?.close();
    st.raid = null;
    st.courtyard?.close();
    st.courtyard = null;
    st.mounted = false;
    cancelAnimationFrame(st.raf);
    clearInterval(st.timer);
    clearTimeout(st.elvinClickTimer);
    st.elvinClickTimer = 0;
    st.nextRallyAt = 0;
    st.nextSoloSaluteAt = 0;
    st.rallyEndAt = 0;
    st.nextBirdsAt = 0;
    st.nextColossalAt = 0;
    st.lastFlareAt = 0;
    st.nextProgressAt = 0;
    if (st.hangouts && st.hangouts.length) {
      st.hangouts.forEach((g) => {
        if (g && g.ringEl) g.ringEl.remove();
      });
    }
    st.hangouts = [];
    st.nextHangoutAt = 0;
    if (st.ro) st.ro.disconnect();
    st.ro = null;
    document.body.style.removeProperty("--st-right");
    if (st.dom.modal && st.dom.modal.open) st.dom.modal.close();
    st.openJobId = "";
    st.openEmpId = "";
    st.actors.clear();
    st.titans.clear();
    st.briefQ = [];
    st.errand = null;
    st.listSig = "";
    st.rosterDockSig = "";
  }

  // 무대 배치. 넓은 화면: 마을 그림이 화면 전체를 채우고(16:9 를 유지한 채 넘치는 쪽을 잘라 낸다)
  // 머리줄·탭·상태창이 그 위에 뜬다. 좁은 화면: 16:9 무대 아래에 상태창을 둔다.
  // ---------- 마을 장식: 간판 · 깃발 · 문장 ----------
  // 배경 그림(bg-village.webp)에는 글자와 문장이 없어서, 원래 시안에 있던 것들을 그림 위에 얹는다.
  // 좌표는 배경 그림 기준 %. 오른쪽 건물 간판은 상태창에 가리지 않게 건물 왼쪽에 붙였다.
  // 건물 이름표는 뺐다 (대표 요청 2026-12-02: 사람만 보이면 된다). 게이트 간판만 남긴다.
  // 성문 아치 위 현판 자리(y: 7.5%)에 「거인 원정 출정」 간판을 걸고, 상태창을 접거나 펴도 고정되도록 맞춘다.
  const ST_SIGNS = [{ x: 50.0, y: 7.5, icon: "gate", label: "거인 원정 출정", scene: "battle" }];
  const ST_ICONS = {
    gate: '<path d="M2.5 14V6.5a5.5 5.5 0 0 1 11 0V14M5.5 14V7a2.5 2.5 0 0 1 5 0v7"/>',
    plan: '<path d="M4 14.5V2M4 3h8l-2 2.5L12 8H4"/>',
    search: '<circle cx="7" cy="7" r="4"/><path d="M10 10l4 4"/>',
    doc: '<path d="M4 2h6l3 3v9H4zM6.5 7.5h4M6.5 10.5h4"/>',
    box: '<path d="M2.5 5.5L8 3l5.5 2.5v6L8 14l-5.5-2.5zM2.5 5.5L8 8l5.5-2.5M8 8v6"/>',
    star: '<path d="M8 2l1.8 3.8 4.2.5-3.1 2.9.8 4.1L8 11.3l-3.7 2 .8-4.1L2 6.3l4.2-.5z"/>',
    code: '<path d="M5.5 4.5L2 8l3.5 3.5M10.5 4.5L14 8l-3.5 3.5"/>',
    flask: '<path d="M6 2h4M6.5 2v4L3 12.5A1 1 0 0 0 4 14h8a1 1 0 0 0 1-1.5L9.5 6V2M5 10h6"/>',
    memory: '<ellipse cx="8" cy="4" rx="5" ry="2"/><path d="M3 4v8c0 1.1 2.2 2 5 2s5-.9 5-2V4M3 8c0 1.1 2.2 2 5 2s5-.9 5-2"/>',
  };
  const ST_FLAG = null;
  const ST_EMBLEMS = [];

  function stDecorHtml() {
    const icon = (k) => `<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${ST_ICONS[k]}</svg>`;
    const signs = ST_SIGNS.map((g) => {
      const inner = `${icon(g.icon)}<span>${esc(g.label)}${g.sub ? `<small>${esc(g.sub)}</small>` : ""}</span>`;
      const pos = `style="left:${g.x}%;top:${g.y}%"`;
      return g.scene
        ? `<button type="button" class="st-sign" data-st="scene" data-scene="${g.scene}" title="눌러서 전장 보기" ${pos}>${inner}</button>`
        : `<span class="st-sign" ${pos}>${inner}</span>`;
    }).join("");
    const flag = ST_FLAG
      ? `<span class="st-flag" aria-hidden="true" style="left:${ST_FLAG.x}%;top:${ST_FLAG.y}%;z-index:${Math.round(ST_FLAG.y * 10)}"><i class="st-flag-cloth"><img src="/crest.svg" alt=""></i></span>`
      : "";
    const emblems = ST_EMBLEMS.map((e) => `<img class="st-emblem" src="/crest.svg" alt="" aria-hidden="true" style="left:${e.x}%;top:${e.y}%">`).join("");
    return emblems + flag + signs;
  }

  const ST_FULL_MQ = window.matchMedia ? window.matchMedia("(min-width: 721px)") : null;
  function stLayout() {
    if (!st.dom.stage || !st.dom.world) return;
    const topbar = document.querySelector(".topbar");
    if (topbar && topbar.offsetHeight) {
      document.documentElement.style.setProperty("--topbar-h", `${topbar.offsetHeight}px`);
    }
    syncMobileNavMetrics();
    const vw = st.dom.stage.clientWidth;
    const vh = st.dom.stage.clientHeight;
    const full = !!(ST_FULL_MQ && ST_FULL_MQ.matches);
    const isLayoutA = Boolean(st.root && st.root.classList.contains("st-layout-a"));
    st.root.classList.toggle("panel-hidden", !isLayoutA && full && st.panelHidden);
    st.dom.panelTab.hidden = isLayoutA || !(full && st.panelHidden);
    const open = !isLayoutA && full && !st.panelHidden;
    const pw = open ? st.dom.panel.offsetWidth + 24 : 0; // A안에서는 패널이 별도 그리드 칸이므로 0
    let ww = vw;
    let wh = (vw * 9) / 16;
    let left = 0;
    let top = 0;
    if (full) {
      // 대원이 서는 범위(focus)가 "상태창 왼쪽" 영역에 꽉 차게 그림을 확대한다. (무대는 머리줄 바로 아래에서 시작한다)
      const focus = st.scene === "battle" ? ST_FOCUS_BATTLE : ST_FOCUS;
      const top0 = 0;
      const availW = Math.max(320, vw - pw);
      const availH = Math.max(200, vh - top0);
      const fw = (focus.x1 - focus.x0) / 100;
      const fh = (focus.y1 - focus.y0) / 100;
      ww = Math.min(availW / fw, ((availH / fh) * 16) / 9);
      ww = Math.max(ww, availW, (vh * 16) / 9); // 보이는 영역은 항상 그림으로 덮는다
      wh = (ww * 9) / 16;
      left = availW / 2 - (ww * (focus.x0 + focus.x1)) / 200;
      left = Math.min(0, Math.max(left, availW - ww));
      top = st.scene === "battle"
        ? Math.min(0, Math.max(top0 + availH / 2 - (wh * (focus.y0 + focus.y1)) / 200, vh - wh))
        : 0;
    }
    const world = st.dom.world.style;
    world.width = `${ww.toFixed(1)}px`;
    world.height = `${wh.toFixed(1)}px`;
    world.left = `${left.toFixed(1)}px`;
    world.top = `${top.toFixed(1)}px`;
    st.W = ww;
    st.H = wh;
    // 마을 그림에서 지금 화면에 보이는 가로 범위(%). 바뀌면 대원 자리를 보이는 범위 안으로 다시 잡는다.
    if (st.scene !== "battle" && ww > 0) {
      const vx0 = (-left / ww) * 100;
      const vx1 = ((Math.max(320, vw - pw) - left) / ww) * 100;
      if (!st.vis || Math.abs(st.vis.x0 - vx0) > 0.4 || Math.abs(st.vis.x1 - vx1) > 0.4) {
        st.vis = { x0: vx0, x1: vx1 };
        if (st.actors.size) stSolveHomes();
      }
    }
    // 무대 위 버튼이 상태창 밑으로 들어가지 않게 오른쪽을 비운다.
    document.body.style.setProperty("--st-right", `${pw}px`);
  }

  function stShowPanel() {
    if (!st.panelHidden) return;
    st.panelHidden = false;
    try {
      localStorage.setItem("v2_stage_panel_hidden", "0");
    } catch (_) {}
    stLayout();
  }

  function stVillageAmbientHtml() {
    const embers = (seed) =>
      [0, 1, 2]
        .map((i) => {
          const dx = (((seed + i * 3) % 5) - 2) * 0.45;
          const dur = (2.0 + ((seed + i) % 3) * 0.45).toFixed(2);
          const dl = (-(i * 0.8 + seed * 0.3)).toFixed(2);
          return `<i class="st-ember" style="--dx:${dx.toFixed(2)}cqw;--dur:${dur}s;--dl:${dl}s"></i>`;
        })
        .join("");
    const braziers = [
      { x: 46.4, y: 17.6, s: 1 }, // 성문 왼쪽 화로
      { x: 53.6, y: 17.6, s: 4 }, // 성문 오른쪽 화로
      { x: 63.4, y: 86.2, s: 7 }, // 안뜰 남동쪽 모닥불
    ]
      .map((b) => `<span class="st-brazier" style="left:${b.x}%;top:${b.y}%"><i class="st-brazier-glow"></i>${embers(b.s)}</span>`)
      .join("");
    const lamps = [
      { x: 3.8, y: 58.6, w: 5.0, h: 7.8, dl: 0 },     // 서쪽 대장간 화덕 불빛
      { x: 11.8, y: 85.8, w: 4.0, h: 6.6, dl: -1.1 }, // 남서쪽 식당 처마 등불
      { x: 73.6, y: 32.8, w: 4.4, h: 7.0, dl: -0.7 }, // 북동쪽 연구 천막 걸이 등불
      { x: 88.4, y: 39.6, w: 4.2, h: 6.8, dl: -1.8 }, // 동북쪽 고성 숙소 벽등
      { x: 87.6, y: 82.8, w: 4.4, h: 7.2, dl: -2.9 }, // 동남쪽 숙소 앞 가로등
    ]
      .map((l) => `<i class="st-lamp" style="left:${l.x}%;top:${l.y}%;--w:${l.w}cqw;--h:${l.h}cqh;--dl:${l.dl}s"></i>`)
      .join("");
    return `<div class="st-colossal-slot" id="stColossalSlot"></div>${braziers}${lamps}`;
  }

  function stBattleAmbientHtml() {
    const rays = [
      { x: 18, w: 11, rot: -26, dur: 6.8, dl: 0 },
      { x: 38, w: 13, rot: -24, dur: 8.2, dl: -2.5 },
      { x: 64, w: 12, rot: -26, dur: 7.4, dl: -4.1 },
      { x: 82, w: 10, rot: -27, dur: 6.4, dl: -1.6 },
    ]
      .map((r) => `<i class="st-sunray" style="--x:${r.x}%;--w:${r.w}cqw;--rot:${r.rot}deg;--dur:${r.dur}s;--dl:${r.dl}s"></i>`)
      .join("");
    const leaves = [
      { x: 12, dx: 9, dur: 10.5, dl: -1.2 },
      { x: 31, dx: 12, dur: 12.2, dl: -5.4 },
      { x: 52, dx: 8, dur: 9.8, dl: -3.1 },
      { x: 69, dx: 11, dur: 11.6, dl: -7.8 },
      { x: 86, dx: 7, dur: 13.0, dl: -2.0 },
    ]
      .map((l) => `<i class="st-leaf" style="--x:${l.x}%;--dx:${l.dx}cqw;--dur:${l.dur}s;--dl:${l.dl}s"></i>`)
      .join("");
    return rays + leaves;
  }

  function stMount() {
    stUnmount();
    st.rosterDockSig = "";
    st.chatSig = "";
    els.viewHost.innerHTML = `
      <div class="st-wrap st-layout-a is-mobile-stage-collapsed" id="stRoot" data-mobile-pane="${esc(st.mobilePane || "chat")}" aria-live="off">
        <div class="st-mobile-bar" id="stMobileBar"></div>
        <aside class="st-panel st-left-rail" id="stPanel" aria-label="대화방 및 오늘의 자동화"></aside>
        <div class="st-stage" id="stStage">
          <section class="st-yard" aria-label="실시간 병단 마을">
            <div class="yard-floor"><canvas width="1672" height="941" aria-hidden="true"></canvas></div>
            <div class="yard-strip">
              <div class="yard-controls">
                <strong class="yard-status"></strong>
                <button type="button" class="yard-pause"></button>
                <button type="button" class="yard-prev" aria-label="이전 대원">‹</button>
                <button type="button" class="yard-next" aria-label="다음 대원">›</button>
              </div>
              <div class="yard-team"></div>
            </div>
          </section>
          <div class="st-world" id="stWorld">
            <div class="st-scene st-village is-on" id="stVillage"><div class="st-tod-tint" aria-hidden="true"></div><div class="st-ambient" id="stVillageAmbient">${stVillageAmbientHtml()}</div><div class="st-layer" id="stVillageLayer"></div></div>
            <div class="st-scene st-battle" id="stBattle"><div class="st-tod-tint" aria-hidden="true"></div><div class="st-ambient" id="stBattleAmbient">${stBattleAmbientHtml()}</div><div class="st-layer" id="stBattleLayer"></div>
              <div id="stBattleEmpty">
                <p>현재 출격 중인 대원이 없습니다.</p>
              </div>
            </div>
          </div>
          <div class="st-switch" id="stSwitch" aria-label="화면 전환 및 표시 설정"></div>
          <aside class="st-roster-dock st-auto-dock" id="stRosterDock" aria-label="오늘의 자동화" hidden></aside>
          <div class="st-hud" id="stHud"></div>
          <button type="button" class="st-panel-tab" id="stPanelTab" data-st="panel-toggle" hidden></button>
          <button type="button" class="st-chat-reopen-tab" id="stChatReopenBtn" data-st="chat-reopen" hidden>엘빈 채팅 열기</button>
        </div>
        <aside class="st-chat-dock" id="stChatDock" aria-label="엘빈 작전 채팅창"></aside>
        <dialog class="st-modal" id="stModal" aria-label="대원 정보"></dialog>
      </div>`;
    st.root = document.getElementById("stRoot");
    st.dom = {
      mobileBar: document.getElementById("stMobileBar"),
      stage: document.getElementById("stStage"),
      world: document.getElementById("stWorld"),
      panelTab: document.getElementById("stPanelTab"),
      chatReopenBtn: document.getElementById("stChatReopenBtn"),
      village: document.getElementById("stVillage"),
      battle: document.getElementById("stBattle"),
      villageAmbient: document.getElementById("stVillageAmbient"),
      battleAmbient: document.getElementById("stBattleAmbient"),
      colossalSlot: document.getElementById("stColossalSlot"),
      villageLayer: document.getElementById("stVillageLayer"),
      battleLayer: document.getElementById("stBattleLayer"),
      battleEmpty: document.getElementById("stBattleEmpty"),
      sw: document.getElementById("stSwitch"),
      rosterDock: document.getElementById("stRosterDock"),
      hud: document.getElementById("stHud"),
      panel: document.getElementById("stPanel"),
      chatDock: document.getElementById("stChatDock"),
      modal: document.getElementById("stModal"),
    };
    // 오른쪽 채팅창: 접이식 토글 상태 기억 + 열릴 때 마스터/실행 기록 지연 로드 + 드래그 첨부
    if (st.dom.chatDock) {
      st.dom.chatDock.addEventListener(
        "toggle",
        (e) => {
          const det = e.target;
          if (!det || !det.classList || !det.classList.contains("st-chat-fold")) return;
          const key = det.dataset.foldKey;
          if (!st.chatExpandedFolds) st.chatExpandedFolds = new Set();
          if (det.open && key) st.chatExpandedFolds.add(key);
          else if (key) st.chatExpandedFolds.delete(key);
          const fid = det.dataset.foldJob;
          if (det.open && fid) {
            const job = st.jobs.find((x) => x.id === fid);
            if (job && job.isMaster && stMasterCacheNeedsRefresh(job, st.masterViewCache && st.masterViewCache.get(job.id))) {
              void stLoadMasterModal(job);
            } else if (job && job.runId && stRunCacheNeedsRefresh(job, st.threadRunCache && st.threadRunCache.get(job.runId))) {
              void api(`/api/v1/runs/${stEnc(job.runId)}`).then((d) => {
                if (d) {
                  if (!st.threadRunCache) st.threadRunCache = new Map();
                  st.threadRunCache.set(job.runId, d);
                  stRenderChatDock(true);
                }
              }).catch(() => {});
            }
          }
        },
        true
      );
      st.dom.chatDock.addEventListener("dragover", (e) => {
        if (!e.dataTransfer || !Array.from(e.dataTransfer.types || []).includes("Files")) return;
        e.preventDefault();
        st.dom.chatDock.classList.add("is-drop");
      });
      st.dom.chatDock.addEventListener("dragleave", (e) => {
        if (!st.dom.chatDock.contains(e.relatedTarget)) st.dom.chatDock.classList.remove("is-drop");
      });
      st.dom.chatDock.addEventListener("drop", (e) => {
        st.dom.chatDock.classList.remove("is-drop");
        if (!e.dataTransfer || !e.dataTransfer.files.length) return;
        e.preventDefault();
        stAddFiles(e.dataTransfer.files);
      });
      st.dom.chatDock.addEventListener("click", (e) => {
        const pop = st.dom.chatDock.querySelector("#stAiPop");
        if (pop && pop.open && !pop.contains(e.target)) {
          pop.removeAttribute("open");
        }
      });
    }
    stApplyTod();
    // 가운데 창: Esc·바깥(어두운 부분)을 누르면 닫힌다.
    st.dom.modal.addEventListener("click", (e) => {
      const pop = document.getElementById("stAiPop");
      if (pop && pop.open && !pop.contains(e.target)) {
        pop.removeAttribute("open");
      }
    });
    st.dom.modal.addEventListener("close", () => {
      st.openJobId = "";
      st.openEmpId = "";
      stClearFiles();
    });
    // 파일을 창 위로 끌어다 놓으면 의견에 붙는다.
    st.dom.modal.addEventListener("dragover", (e) => {
      if (!document.getElementById("stReorderForm") || !e.dataTransfer || !Array.from(e.dataTransfer.types || []).includes("Files")) return;
      e.preventDefault();
      st.dom.modal.classList.add("is-drop");
    });
    st.dom.modal.addEventListener("dragleave", (e) => {
      if (!st.dom.modal.contains(e.relatedTarget)) st.dom.modal.classList.remove("is-drop");
    });
    st.dom.modal.addEventListener("drop", (e) => {
      st.dom.modal.classList.remove("is-drop");
      if (!document.getElementById("stReorderForm") || !e.dataTransfer || !e.dataTransfer.files.length) return;
      e.preventDefault();
      stAddFiles(e.dataTransfer.files);
    });
    st.dom.modal.addEventListener("click", (e) => {
      if (e.target === st.dom.modal) st.dom.modal.close();
    });
    st.dom.villageLayer.insertAdjacentHTML("beforeend", stDecorHtml());
    if (window.ResizeObserver && window.Path2D) {
      st.courtyard = window.mountVillageStage?.(st.dom.stage, ST_REDUCED, stRenderHud, ST_ROLE_BY_ID);
      if (!st.demo) st.raid = window.mountLiveHunt?.(st.dom.stage, ST_REDUCED, stRenderHud);
    }
    // 무대 크기는 바뀔 때만 잰다(매 프레임 재면 배치 계산이 강제돼 끊긴다).
    stLayout();
    if (window.ResizeObserver) {
      st.ro = new ResizeObserver(stLayout);
      st.ro.observe(st.dom.stage);
      const topbar = document.querySelector(".topbar");
      if (topbar) st.ro.observe(topbar);
    }
    st.scene = "village";
    st.mounted = true;
    st.last = 0;
  }

  // ---------- 화면 이어 보기 ----------
  // 페이지가 다시 읽혀도(브라우저가 쉬는 탭을 내렸다 다시 읽음, 새로고침, 서버 재시작) 보던 화면을 그대로 잇는다.
  // 보던 탭, 마을/전장, 상태창 탭, 열려 있던 창, 쓰던 글, 대원 위치, 펼친 프로젝트를 이 브라우저에 저장한다.
  function uiSnap() {
    if (!st.mounted) {
      uiSave();
      return;
    }
    ui.scene = st.scene;
    ui.tab = st.tab;
    ui.tabTouched = st.tabTouched;
    ui.openJobId = st.openJobId;
    ui.openEmpId = st.openEmpId;
    ui.followId = st.followId || "";
    const pos = {};
    st.actors.forEach((a, id) => {
      if ((a.loc === "village" || a.loc === "battle") && Number.isFinite(a.x) && Number.isFinite(a.y)) pos[id] = [Math.round(a.x * 100) / 100, Math.round(a.y * 100) / 100, a.loc];
    });
    ui.pos = pos;
    const titans = {};
    st.titans.forEach((tt, id) => {
      if (!tt.dying) titans[id] = { look: tt.look, h: Math.round(tt.h * 100) / 100, slot: tt.slot, x: Math.round(tt.x * 100) / 100 };
    });
    ui.titans = titans;
    ui.at = Date.now();
    uiSave();
  }

  function stNearestNode(x, y) {
    let best = 0;
    let bestD = Infinity;
    ST_NODES.forEach((n, i) => {
      const d = (n.x - x) ** 2 + (n.y - y) ** 2;
      if (d < bestD) {
        bestD = d;
        best = i;
      }
    });
    return best;
  }

  // 마을을 새로 띄운 직후 한 번: 저장해 둔 상태를 되살린다.
  function stRestoreUi() {
    if (ui.tab) {
      st.tab = ui.tab;
      st.tabTouched = !!ui.tabTouched;
    }
    if (ui.followId) st.followId = ui.followId;
    const pos = ui.pos || {};
    st.actors.forEach((a, id) => {
      const p = pos[id];
      if (!p) return;
      if (a.loc === "battle" && p[2] === "battle") {
        // 전장 대원: 같은 거인 곁 대기 자리에서 이어 싸운다 (날아오는 과정 없이)
        a.x = p[0];
        a.y = p[1];
        stApply(a);
      }
      // 마을 대원은 예전 위치(ui.pos)로 덮어쓰지 않고 정해진 자기 자리(a.home)에서 차분히 제자리 애니메이션을 시작한다.
    });
    if (ui.scene === "battle") stSetScene("battle", true);
  }

  function stRestoreModal() {
    if (pendingDeepLinkJobId) {
      const target = st.jobs.find((j) => j.id === pendingDeepLinkJobId || j.runId === pendingDeepLinkJobId);
      pendingDeepLinkJobId = "";
      try {
        const u = new URL(window.location.href);
        u.searchParams.delete("job");
        history.replaceState(null, "", u.pathname + u.search + u.hash);
      } catch (_) {}
      if (target) {
        stOpenJob(target.id);
        return;
      }
    }
    if (ui.openJobId && st.jobs.some((j) => j.id === ui.openJobId)) stOpenJob(ui.openJobId);
    else if (ui.openEmpId && stEmp(ui.openEmpId)) stOpenEmp(ui.openEmpId);
  }

  function stDraftKey() {
    return st.openJobId ? `job:${st.openJobId}` : st.openEmpId ? `emp:${st.openEmpId}` : "";
  }

  // 창을 다시 그릴 때 쓰던 글을 되살린다.
  function stRestoreDraft() {
    const box = document.getElementById("stReorderText");
    const key = stDraftKey();
    if (box && key && ui.drafts && ui.drafts[key] && !box.value) box.value = ui.drafts[key];
  }

  const ST_RESUME_SETTLE_MS = 4500;

  async function stSyncNow(opts = {}) {
    const settle = !!(opts && opts.settle);
    const force = !!(opts && opts.force);
    if (!st.mounted || document.hidden) return;
    const now = Date.now();
    if (st.loading) {
      if (settle) st.inFlightSettle = true;
      if (force && now - (st.lastSyncAt || 0) >= 300) {
        st.resyncQueued = true;
        if (settle) st.resyncSettle = true;
      }
      return;
    }
    if (now - (st.lastSyncAt || 0) < 300 && !settle) return;
    st.loading = true;
    st.inFlightSettle = settle;
    st.lastSyncAt = now;
    try {
      await stLoad();
      const applySettle = settle || !!st.inFlightSettle;
      st.inFlightSettle = false;
      stRefresh({ settle: applySettle });
    } catch (_) {
      st.courtyard?.disconnected();
      st.raid?.disconnected();
    } finally {
      st.loading = false;
      st.inFlightSettle = false;
      if (st.resyncQueued && st.mounted && !document.hidden) {
        const nextSettle = !!st.resyncSettle;
        st.resyncQueued = false;
        st.resyncSettle = false;
        stSyncNow({ settle: nextSettle, force: true });
      }
    }
  }

  function stWakeSync(forceSettle = false) {
    const awayMs = st.awaySince ? Date.now() - st.awaySince : 0;
    st.awaySince = 0;
    renderClock();
    if (!st.mounted || document.hidden) return;
    const shouldSettle = forceSettle || awayMs >= ST_RESUME_SETTLE_MS;
    stSyncNow({ settle: shouldSettle, force: true });
  }

  window.addEventListener("pagehide", () => {
    uiSnap();
    if (!st.awaySince) st.awaySince = Date.now();
  });
  window.addEventListener("blur", () => {
    if (!st.awaySince) st.awaySince = Date.now();
  });
  document.addEventListener("visibilitychange", () => {
    if (document.hidden) {
      uiSnap();
      if (!st.awaySince) st.awaySince = Date.now();
      return;
    }
    stWakeSync(false);
  });
  window.addEventListener("focus", () => {
    if (!document.hidden) stWakeSync(false);
  });
  window.addEventListener("pageshow", () => {
    if (!document.hidden) stWakeSync(true);
  });
  setInterval(() => {
    if (st.mounted) uiSnap();
  }, 3000);
  if (hqSyncChannel) {
    hqSyncChannel.onmessage = () => {
      if (st.mounted) stSyncNow({ force: true });
    };
  }
  window.addEventListener("storage", (e) => {
    if (e.key === "v2_hq_sync_ping" && st.mounted) stSyncNow({ force: true });
  });

  async function renderVillage() {
    const alive = st.mounted && st.root && els.viewHost.contains(st.root);
    if (!alive) {
      stMount();
      await stLoad();
      st.jobs = (st.pendingSends || []).concat(st.realJobs).concat(st.demoJobs);
      stSync(true);
      stRestoreUi();
      stRenderHud();
      stRenderPanel(true);
      stRestoreModal();
      st.raf = requestAnimationFrame(stTick);
      st.timer = setInterval(stSyncNow, ST_POLL_MS);
    } else {
      await stLoad();
      stRefresh();
    }
    if (st.pendingOpenOrder) {
      st.pendingOpenOrder = false;
      stOpenOrder();
    }
  }

  els.viewHost.addEventListener("click", (e) => {
    const t = e.target.closest("[data-st]");
    if (!t || !st.mounted) return;
    const act = t.dataset.st;
    if (act === "scene") {
      if (stEgoViewer.open) stEgoHideViewer();
      stSetScene(t.dataset.scene);
    } else if (act === "aside-queue-toggle") {
      st.asideBoardOpen = !st.asideBoardOpen;
      stRenderHud();
    } else if (act === "ego-stage-toggle") {
      if (stEgoViewer.open) {
        stEgoHideViewer();
        stSetScene("village");
      } else {
        void stOpenInEgoLite("", { fallbackToTab: false, focusOnly: true });
      }
    } else if (act === "auto-merge-toggle") {
      const next = st.autoMerge === false;
      t.disabled = true;
      api("/api/v1/autopilot/auto-merge", {
        method: "POST",
        body: JSON.stringify({ enabled: next }),
      })
        .then((res) => {
          st.autoMerge = Boolean(res && res.auto_merge);
          stRenderHud();
          showToast(
            st.autoMerge
              ? "자동 합병을 켰습니다. 검증 통과 시 자동 반영되며, 충돌 시 AI가 자동 리베이스·재검증합니다."
              : "자동 합병을 껐습니다. 작업이 끝나면 대표님 확인 후 수동으로 합병합니다."
          );
        })
        .catch((err) => {
          showToast(err.message || "자동 합병 설정을 바꾸지 못했습니다.", true);
          t.disabled = false;
        });
    } else if (act === "review-gate-toggle") {
      const next = st.strictReviewGate === false;
      t.disabled = true;
      api("/api/v1/autopilot/review-gate", {
        method: "POST",
        body: JSON.stringify({ enabled: next }),
      })
        .then((res) => {
          st.strictReviewGate = Boolean(res && res.strict_review_gate);
          stRenderHud();
          showToast(
            st.strictReviewGate
              ? "강제 검수를 켰습니다. 다른 모델 교차 검수와 테스트 약화 차단을 모두 적용합니다."
              : "강제 검수를 껐습니다(빠른 실행). 프로젝트 자동 테스트만 통과하면 교차 검수 반려 없이 바로 합병합니다."
          );
        })
        .catch((err) => {
          showToast(err.message || "강제 검수 설정을 바꾸지 못했습니다.", true);
          t.disabled = false;
        });
    } else if (act === "proj-toggle") {
      st.showProjects = !stReadShowProjects();
      try {
        localStorage.setItem("v2_stage_show_projects", st.showProjects ? "1" : "0");
      } catch (_) {}
      stRenderHud();
    } else if (act === "panel-toggle") {
      st.panelHidden = !st.panelHidden;
      try {
        localStorage.setItem("v2_stage_panel_hidden", st.panelHidden ? "1" : "0");
      } catch (_) {}
      stLayout();
    } else if (act === "mobile-auto-toggle") {
      st.mobileAutoOpen = !st.mobileAutoOpen;
      stRenderHud();
    } else if (act === "open-routines") {
      openRoutinesTab();
    } else if (act === "mobile-stage-toggle") {
      if (st.root) {
        st.root.classList.toggle("is-mobile-stage-collapsed");
        stRenderHud();
        requestAnimationFrame(() => stLayout());
      }
    } else if (act === "mobile-modal-tab") {
      const m = st.dom.modal;
      const targetTab = t.dataset.mtab || "result";
      if (m) {
        if (targetTab === "thread" && t.dataset.root) {
          if (!st.threadExpandedRoots) st.threadExpandedRoots = new Set();
          st.threadExpandedRoots.add(t.dataset.root);
          const curJob = st.openJobId ? st.jobs.find((x) => x.id === st.openJobId) : null;
          const host = document.getElementById("stThreadHost");
          if (host && curJob) {
            const th = stBuildJobThread(curJob);
            host.innerHTML = stRenderThreadInnerHtml(curJob, th);
            void stHydrateThreadRuns(th.chain);
          }
        }
        const body = m.querySelector(".st-modal-body");
        if (body) {
          body.dataset.mobileTab = targetTab;
          body.scrollTop = 0;
        }
        m.querySelectorAll(".st-mm-tab").forEach((btn) => {
          const on = btn === t;
          btn.classList.toggle("is-active", on);
          btn.setAttribute("aria-selected", String(on));
        });
      }
    } else if (act === "toggle-thread-full") {
      const rootId = t.dataset.root || "";
      if (!rootId) return;
      if (!st.threadExpandedRoots) st.threadExpandedRoots = new Set();
      const willOpen = !st.threadExpandedRoots.has(rootId);
      if (willOpen) st.threadExpandedRoots.add(rootId);
      else st.threadExpandedRoots.delete(rootId);
      const curJob = st.openJobId ? st.jobs.find((x) => x.id === st.openJobId) : null;
      const host = document.getElementById("stThreadHost");
      if (host && curJob) {
        const th = stBuildJobThread(curJob);
        host.innerHTML = stRenderThreadInnerHtml(curJob, th);
        if (willOpen) void stHydrateThreadRuns(th.chain);
      }
    } else if (act === "thread-jump") {
      const jumpId = t.dataset.job || "";
      if (jumpId && st.jobs.some((x) => x.id === jumpId)) {
        stOpenJob(jumpId);
      }
    } else if (act === "tab") {
      stShowPanel();
      const dt = t.dataset.tab;
      st.tab = dt;
      st.tabTouched = true;
      st.railTab = "threads";
      st.threadFilter = ["given", "working", "approval", "done"].includes(dt) ? dt : "approval";
      st.mobilePane = "rail";
      stRenderHud();
      stRenderPanel(true);
      stRenderChatDock(true);
    } else if (act === "open") {
      stOpenJob(t.dataset.job);
    } else if (act === "desc-toggle") {
      const key = t.dataset.descKey || "";
      if (key) {
        if (st.descExpanded.has(key)) st.descExpanded.delete(key);
        else st.descExpanded.add(key);
        st.modalSig = "";
        stSyncModal();
      }
    } else if (act === "back") {
      stCloseModal();
    } else if (act === "ai-pop-close") {
      const pop = document.getElementById("stAiPop");
      if (pop) pop.removeAttribute("open");
    } else if (act === "elvin-chat-refresh") {
      stLoadElvinChat(false);
    } else if (act === "clarify-restore") {
      const item = st.lastAutoClarify;
      const box = document.getElementById("stReorderText");
      if (item && item.text && box) {
        box.value = item.text;
        box.focus();
      }
      st.lastAutoClarify = null;
      stRenderAutoClarifyBox(document.getElementById("stAutoClarify"));
    } else if (act === "clarify-dismiss") {
      st.lastAutoClarify = null;
      stRenderAutoClarifyBox(document.getElementById("stAutoClarify"));
    } else if (act === "ack") {
      const id = t.dataset.job;
      const inChat = Boolean(t.closest && t.closest("#stChatDock"));
      const curRoomId = st.activeThreadId || "";
      const nextAcked = !st.acked.has(id);
      if (nextAcked) st.acked.add(id);
      else st.acked.delete(id);
      stSaveAcked(id, nextAcked);
      if (nextAcked) stFireFlare("gold");
      renderAlerts(state.lastBlockedRuns || []);
      if (inChat) {
        if (nextAcked) {
          const moved = stAdvanceChatToOldestApproval(curRoomId);
          if (moved.count > 0) {
            showToast(`확인 완료 · 가장 오래 기다린 확인 대기 방으로 이동했습니다 (남은 ${moved.count}건)`);
          } else {
            showToast("확인 완료로 정리했습니다.");
          }
        }
      } else {
        const left = nextAcked ? stAdvanceOrCloseApproval(id) : (stCloseModal(), 0);
        if (nextAcked && left > 0) showToast(`확인 완료 · 가장 오래 기다린 확인 대기 건 (남은 ${left}건)`);
      }
      stRefresh();
      stRenderPanel(true);
      stRenderChatDock(true);
    } else if (act === "actor") {
      const a = st.actors.get(t.dataset.emp);
      if (!a) return;
      const job = a.flagJob || a.job || a.stuckJob;
      if (job) {
        stOpenJob(job.id);
      } else if (a.id === ST_CHIEF && st.scene === "village") {
        clearTimeout(st.elvinClickTimer);
        st.elvinClickTimer = setTimeout(() => {
          st.elvinClickTimer = 0;
          if (st.mounted) {
            st.chatHidden = false;
            st.mobilePane = "chat";
            stRenderChatDock(true);
            const box = st.dom.chatDock && st.dom.chatDock.querySelector("#stReorderText");
            if (box) box.focus();
          }
        }, 230);
      } else {
        stOpenEmp(a.id);
      }
    } else if (act === "open-emp") {
      if (t.dataset.emp) stOpenEmp(t.dataset.emp);
    } else if (act === "automation-toggle" || act === "roster-toggle") {
      st.automationDockCollapsed = !st.automationDockCollapsed;
      try {
        localStorage.setItem("v2_automation_dock_collapsed", st.automationDockCollapsed ? "1" : "0");
      } catch (_) {}
      stRenderRosterDock(true);
    } else if (act === "order") {
      stOpenOrder();
    } else if (act === "rail-tab") {
      const rt = t.dataset.rtab === "auto" ? "auto" : "threads";
      st.railTab = rt;
      try {
        localStorage.setItem("v2_left_rail_tab", rt);
      } catch (_) {}
      stRenderPanel(true);
    } else if (act === "thread-filter") {
      const tf = t.dataset.tf || "approval";
      st.threadFilter = ["given", "working", "approval", "done"].includes(tf) ? tf : "approval";
      st.tab = st.threadFilter;
      st.tabTouched = true;
      stRenderPanel(true);
    } else if (act === "open-thread") {
      if (t.dataset.thread) stOpenThread(t.dataset.thread);
    } else if (act === "new-thread") {
      stStartNewThread(true);
    } else if (act === "open-ego") {
      const box = document.getElementById("stReorderText");
      const rawText = box ? String(box.value || "") : "";
      const targetUrl = stExtractFirstHttpUrl(rawText);
      const hint = stExtractEgoSpaceHint(rawText);
      void stOpenInEgoLite(targetUrl, { fallbackToTab: false, focusOnly: !targetUrl, hint });
    } else if (act === "open-ego-focus") {
      const targetUrl = String(t.dataset.url || "").trim();
      const hint = String(t.dataset.hint || "").trim();
      void stOpenInEgoLite(targetUrl, { fallbackToTab: false, focusOnly: true, hint });
    } else if (act === "copy-local-cmd" || act === "copy-text") {
      const cmdKey = String(t.dataset.cmdKey || "");
      const cmdText = st.localExecCmds && st.localExecCmds.get(cmdKey);
      if (cmdText) {
        const toastMsg =
          String(t.dataset.toast || "").trim() ||
          (act === "copy-local-cmd" ? "명령을 복사했습니다." : "클립보드에 복사했습니다.");
        stCopyTextToClipboard(cmdText, t, toastMsg);
      }
    } else if (act === "run-local-cmd") {
      const cmdKey = String(t.dataset.cmdKey || "");
      void stRunLocalExecCmd(cmdKey);
    } else if (act === "kill-local-cmd") {
      const cmdKey = String(t.dataset.cmdKey || "");
      void stKillLocalExecCmd(cmdKey);
    } else if (act === "copy-local-out") {
      const cmdKey = String(t.dataset.cmdKey || "");
      const info = st.localExecState && st.localExecState.get(cmdKey);
      if (info && info.output && navigator.clipboard && navigator.clipboard.writeText) {
        navigator.clipboard.writeText(info.output).then(
          () => stToast("실행 결과를 복사했습니다.", "ok"),
          () => stToast("결과 복사에 실패했습니다.", "err")
        );
      }
    } else if (act === "send-local-out") {
      const cmdKey = String(t.dataset.cmdKey || "");
      stSendLocalExecOutputToElvin(cmdKey);
    } else if (act === "chat-scroll-top") {
      const msgEl = document.getElementById("stChatMessages");
      if (msgEl) msgEl.scrollTo({ top: 0, behavior: "smooth" });
    } else if (act === "chat-scroll-bottom") {
      const msgEl = document.getElementById("stChatMessages");
      if (msgEl) msgEl.scrollTo({ top: msgEl.scrollHeight, behavior: "smooth" });
    } else if (act === "chat-expand") {
      st.chatExpanded = !st.chatExpanded;
      try {
        localStorage.setItem("v2_chat_expanded", st.chatExpanded ? "1" : "0");
      } catch (_) {}
      stRenderChatDock(true);
      stLayout();
    } else if (act === "chat-hide") {
      if (window.matchMedia && window.matchMedia("(max-width: 920px)").matches) {
        st.mobilePane = "rail";
        st.railTab = "threads";
        stRenderHud();
        stRenderPanel(true);
        stRenderChatDock(true);
        stLayout();
      } else {
        st.chatHidden = true;
        st.chatExpanded = false;
        try {
          localStorage.setItem("v2_chat_hidden", "1");
          localStorage.setItem("v2_chat_expanded", "0");
        } catch (_) {}
        stRenderChatDock(true);
        stLayout();
      }
    } else if (act === "chat-reopen") {
      st.chatHidden = false;
      try {
        localStorage.setItem("v2_chat_hidden", "0");
      } catch (_) {}
      stRenderChatDock(true);
      stLayout();
    } else if (act === "toggle-chat-tools") {
      const form = t.closest && t.closest("#stReorderForm");
      if (form) {
        const opened = form.classList.toggle("is-tools-open");
        t.setAttribute("aria-expanded", String(opened));
        t.textContent = opened ? "×" : "+";
      }
    } else if (act === "chat-mode") {
      const nextMode = t.dataset.mode === "plan" ? "plan" : "exec";
      st.chatMode = nextMode;
      try {
        localStorage.setItem("v2_chat_mode", nextMode);
      } catch (_) {}
      stRenderChatDock(true);
    } else if (act === "mobile-pane") {
      const mp = t.dataset.mpane || "chat";
      if (mp === "threads") {
        st.railTab = "threads";
        st.mobilePane = "rail";
      } else if (mp === "auto") {
        st.railTab = "auto";
        st.mobilePane = "rail";
      } else if (mp === "stage") {
        st.mobilePane = "stage";
      } else {
        st.mobilePane = "chat";
      }
      stRenderHud();
      stRenderPanel(true);
      stRenderChatDock(true);
      stLayout();
    } else if (act === "ack-thread") {
      const tid = t.dataset.thread || "";
      const room = (st.threadRooms || []).find((r) => r.id === tid);
      if (room) {
        for (const turn of room.turns) {
          if (stBucket(turn) === "approval" && !st.acked.has(turn.id)) {
            st.acked.add(turn.id);
            void stSaveAcked(turn.id, true);
          }
        }
        const moved = stAdvanceChatToOldestApproval(tid);
        showToast(
          moved.count > 0
            ? `이 방 확인 완료 · 가장 오래 기다린 확인 대기 방으로 이동했습니다 (남은 ${moved.count}건)`
            : "이 대화방을 확인 완료로 정리했습니다."
        );
        stRefresh();
        stRenderPanel(true);
        stRenderChatDock(true);
      }
    } else if (act === "attach-pick") {
      const input =
        (t.closest("form") && t.closest("form").querySelector("#stAttachInput")) ||
        document.getElementById("stAttachInput");
      if (input) input.click();
    } else if (act === "attach-del") {
      const gone = st.files.splice(Number(t.dataset.i), 1)[0];
      if (gone && gone.preview) URL.revokeObjectURL(gone.preview);
      stRenderAttach();
    } else if (act === "council-tab") {
      stSelectCouncilTab(t, false);
    } else if (act === "copy-path") {
      const fullPath = t.dataset.path || "";
      if (fullPath) {
        const label = fullPath.split(/[\\/]/).pop() || fullPath;
        if (navigator.clipboard && navigator.clipboard.writeText) {
          navigator.clipboard.writeText(fullPath).then(
            () => showToast(`파일 경로를 복사했습니다: ${label}`),
            () => showToast(`경로: ${fullPath}`)
          );
        } else {
          showToast(`경로: ${fullPath}`);
        }
      }
    } else if (act === "md-jump") {
      const targetId = t.dataset.target || "";
      const targetEl = targetId ? document.getElementById(targetId) : null;
      if (targetEl) {
        targetEl.scrollIntoView({ behavior: "smooth", block: "start" });
      }
    } else if (act === "toggle-composer") {
      const body = document.getElementById("stComposerBody");
      if (body) {
        const nextHidden = !body.hidden;
        body.hidden = nextHidden;
        t.setAttribute("aria-expanded", nextHidden ? "false" : "true");
        t.textContent = nextHidden ? "입력창 펼치기" : "입력창 접기";
      }
    } else if (act === "toggle-study") {
      const studyJobId = t.dataset.job || st.openJobId;
      if (studyJobId) {
        const curJob = st.jobs.find((x) => x.id === studyJobId);
        if (curJob && curJob.demo) {
          showToast("시연 작업에서는 3분 공부방을 열 수 없습니다.");
        } else {
          stToggleInlineStudy(studyJobId);
        }
      }
    } else if (act === "chat-turn-panel") {
      const jid = t.dataset.job || "";
      const panel = t.dataset.panel || "";
      const isDefaultOpen = t.dataset.defaultOpen === "1";
      if (jid && (panel === "detail" || panel === "study")) {
        if (!st.chatPanelByTurn) st.chatPanelByTurn = new Map();
        const stored = st.chatPanelByTurn.get(jid) || "";
        const cur = stored === "collapsed" ? "" : (stored || (isDefaultOpen ? "detail" : ""));
        const next = cur === panel ? (isDefaultOpen ? "collapsed" : "") : panel;
        if (next) st.chatPanelByTurn.set(jid, next);
        else st.chatPanelByTurn.delete(jid);
        if (next === "detail") {
          const job = st.jobs.find((x) => x.id === jid);
          if (job && job.isMaster && stMasterCacheNeedsRefresh(job, st.masterViewCache && st.masterViewCache.get(job.id))) {
            void stLoadMasterModal(job);
          } else if (job && job.runId && stRunCacheNeedsRefresh(job, st.threadRunCache && st.threadRunCache.get(job.runId))) {
            void api(`/api/v1/runs/${stEnc(job.runId)}`).then((d) => {
              if (d) {
                if (!st.threadRunCache) st.threadRunCache = new Map();
                st.threadRunCache.set(job.runId, d);
                stRenderChatDock(true);
              }
            }).catch(() => {});
          }
        }
        stRenderChatDock(true);
      }
    } else if (act === "study-topic") {
      const studyJobId = t.dataset.job || st.openJobId;
      const topic = t.dataset.topic || "";
      const hint = t.dataset.hint || "";
      if (studyJobId && topic) {
        const prompt = `[빠른 30초 설명] '${topic}'${hint ? ` (${hint})` : ""} 개념이 이번 작업에서 왜 중요했고 어떻게 동작하는지 ① 쉬운 비유 1~2줄 ② 5층 지도 위치 ③ 다음에 AI에게 시키는 주문 문장 1줄로 아주 짧고 쉽게 설명해 줘.`;
        stSendInlineStudyQuestion(studyJobId, prompt);
      }
    } else if (act === "study-rederive") {
      const studyJobId = t.dataset.job || st.openJobId;
      if (studyJobId) {
        stSendInlineStudyQuestion(
          studyJobId,
          "[역질문 훈련] 설명부터 하지 말고 이 작업의 핵심 설계 문제 1개를 전문 용어 없이 내 줘. 내가 직접 풀면서 배워볼게!"
        );
      }
    } else if (act === "close-study") {
      const studyJobId = t.dataset.job || st.openJobId;
      if (studyJobId) {
        stEnsureStudyState();
        st.studyOpen.delete(studyJobId);
        stRenderStudyDrawer(studyJobId);
        const studyBtn =
          document.querySelector(`button[data-st="toggle-study"][data-job="${CSS.escape(studyJobId)}"] span`) ||
          (st.dom.modal && st.dom.modal.querySelector('button[data-st="toggle-study"] span'));
        if (studyBtn) {
          const hasSaved = (st.studyCache.get(studyJobId) || []).length > 0;
          studyBtn.textContent = hasSaved ? "원리 3분 공부 열기" : ST_STUDY_CHIP_LABEL;
        }
      }
    } else if (act === "quick-opinion") {
      stExpandComposerIfCollapsed();
      const scope = (t.closest && t.closest("#stChatDock, #stModal")) || st.dom.chatDock || st.dom.modal || document;
      const box = (scope && scope.querySelector("#stReorderText")) || document.getElementById("stReorderText");
      if (box) {
        const fill = t.dataset.fill || "";
        box.value = fill;
        stAutoSizeDockInput(box);
        const key = stDraftKey();
        if (key) {
          ui.drafts[key] = fill;
          uiSave();
        }
        scope.querySelectorAll('button.st-quick-chip[data-st="quick-opinion"]').forEach((btn) => {
          btn.classList.toggle("is-tab-active", btn === t);
        });
        t.classList.add("is-picked");
        setTimeout(() => t.classList.remove("is-picked"), 450);
        if (!box.classList.contains("st-dock-input")) {
          box.scrollIntoView({ behavior: "smooth", block: "center" });
        }
        box.focus();
        box.setSelectionRange(box.value.length, box.value.length);
      }
    } else if (act === "refresh-elvin-suggestions") {
      const targetJob = st.jobs.find((x) => x.id === t.dataset.job);
      if (targetJob) {
        const cached = st.lastModalDetail && st.lastModalDetail.jobId === targetJob.id ? st.lastModalDetail : { detail: null, x: {} };
        void stEnsureElvinSuggestions(targetJob, cached.detail, cached.x || {}, true);
      }
    } else if (act === "master-tab") {
      if (t.dataset.master && t.dataset.mtab) {
        stSelectMasterTab(t.dataset.master, t.dataset.mtab, false);
      }
    } else if (act === "master-merge-one") {
      void stMasterMergeOne(t.dataset.master, t.dataset.child, t.dataset.run, t.dataset.queue, t);
    } else if (act === "master-reject-one") {
      void stMasterRejectOne(t.dataset.master, t.dataset.queue, t);
    } else if (act === "master-bulk-merge") {
      void stMasterBulkMerge(t.dataset.master, t);
    } else if (act === "master-revert-one") {
      void stMasterRevertOne(t.dataset.master, t.dataset.queue, t);
    } else if (act === "master-retry-all") {
      void stMasterRetry(t.dataset.master, null, null, t);
    } else if (act === "master-retry-one") {
      void stMasterRetry(t.dataset.master, t.dataset.child, null, t);
    } else if (act === "demo") {
      stDemoDispatch();
    } else if (act === "merge-retry" || act === "merge-reject" || act === "resolve-conflict" || act === "fix-review" || act === "explain-merge" || act === "redo" || act === "resend" || act === "revert" || act === "cancel-task") {
      stAutoAction(act, t);
    }
  });

  els.viewHost.addEventListener("dblclick", (e) => {
    const t = e.target.closest('[data-st="actor"]');
    if (!t || !st.mounted || st.scene !== "village") return;
    if (t.dataset.emp !== ST_CHIEF) return;
    clearTimeout(st.elvinClickTimer);
    st.elvinClickTimer = 0;
    if (st.dom.modal && st.dom.modal.open) st.dom.modal.close();
    stTriggerSaluteRally(true);
  });

  function stRecordSentOrigin(id, info) {
    if (!id) return;
    if (!st.sentOriginByTaskId) st.sentOriginByTaskId = new Map();
    const record = Object.assign({ sentAt: Date.now() }, info || {});
    st.sentOriginByTaskId.set(id, record);
    st.lastSentTrack = { jobId: id, sentAt: record.sentAt };
  }

  function stLinkPendingToRealTask(pendingId, realId) {
    if (!pendingId || !realId) return;
    if (!st.pendingToRealId) st.pendingToRealId = new Map();
    st.pendingToRealId.set(pendingId, realId);
    if (st.sentOriginByTaskId && st.sentOriginByTaskId.has(pendingId)) {
      st.sentOriginByTaskId.set(realId, st.sentOriginByTaskId.get(pendingId));
    }
    if (st.lastSentTrack && st.lastSentTrack.jobId === pendingId) {
      st.lastSentTrack.jobId = realId;
    }
    if (st.escCancelCandidate && st.escCancelCandidate.jobId === pendingId) {
      st.escCancelCandidate.jobId = realId;
    }
  }

  function stIsCancellableActiveJob(j) {
    return Boolean(j && !j.demo && (j.pending || stIsPreDeploy(j) || j.status === "working"));
  }

  function stExtractRestorePrompt(j) {
    if (!j) return "";
    const origin = st.sentOriginByTaskId && st.sentOriginByTaskId.get(j.id);
    if (origin && typeof origin.rawPrompt === "string" && origin.rawPrompt.trim()) {
      return origin.rawPrompt;
    }
    const src = String(j.description || "").trim();
    if (!src) return stPlainTitle(j);
    let picked = src;
    for (const mk of ["[대표님 답변·추가 지시]", "[대표님 원문]"]) {
      const idx = src.lastIndexOf(mk);
      if (idx !== -1) {
        picked = src.slice(idx + mk.length).trim();
        break;
      }
    }
    for (const sm of [
      "[이전 대화 맥락",
      "[이전 작업 ID:",
      "[원래 지시 내용]",
      "[직전 보고·질문 내용]",
      "[직전 멈춤·회의 질문]",
      "[첨부 ",
    ]) {
      const pos = picked.indexOf(sm);
      if (pos > 0) picked = picked.slice(0, pos);
    }
    const cleaned = picked.replace(/^\[「[^\]]+」 건에 대한 대표 의견\]\s*/, "").trim();
    return cleaned || stPlainTitle(j);
  }

  function stRestoreCancelledToComposer(j) {
    const promptText = stExtractRestorePrompt(j);
    if (!promptText) return;
    const origin = st.sentOriginByTaskId && st.sentOriginByTaskId.get(j.id);
    if (origin && origin.fromJobId && st.jobs.some((x) => x.id === origin.fromJobId)) {
      if (origin.fromWasApproval && st.acked.has(origin.fromJobId)) {
        st.acked.delete(origin.fromJobId);
        void stSaveAcked(origin.fromJobId, false);
        stRefresh();
        stRenderPanel(true);
      }
      stOpenJob(origin.fromJobId);
    } else if (origin && origin.fromEmpId && origin.fromEmpId !== ST_CHIEF && stEmp(origin.fromEmpId)) {
      stOpenEmp(origin.fromEmpId);
    } else {
      st.chiefJustSent = false;
      if (origin && origin.isDirectChat) st.chiefDirect = true;
      stOpenOrder();
    }
    stExpandComposerIfCollapsed();
    const box = document.getElementById("stReorderText");
    if (box) {
      box.value = promptText;
      stAutoSizeDockInput(box);
      const dKey = stDraftKey();
      if (dKey) {
        ui.drafts[dKey] = promptText;
        uiSave();
      }
      box.focus();
      box.setSelectionRange(box.value.length, box.value.length);
    }
  }

  async function stCancelJobAndRestore(rawJobId, opts = {}) {
    const skipConfirm = Boolean(opts && opts.skipConfirm);
    const resolvedId = (st.pendingToRealId && st.pendingToRealId.get(rawJobId)) || rawJobId;
    const j = st.jobs.find((x) => x.id === resolvedId) || st.jobs.find((x) => x.id === rawJobId);
    if (!j) return false;
    const shouldRestorePrompt = stIsCancellableActiveJob(j);
    const wasApproval = stBucket(j) === "approval";

    if (j.pending) {
      if (!skipConfirm) {
        const pendingConfirm =
          "엘빈이 분류·접수 중인 이 요청을 취소할까요?\n취소하면 방금 입력하신 내용이 입력창으로 바로 되돌아갑니다.";
        if (!window.confirm(pendingConfirm)) return false;
      }
      st.cancelledPendingIds = st.cancelledPendingIds || new Set();
      st.cancelledPendingIds.add(j.id);
      if (j.dispatchKey) {
        api(`/api/v1/elvin/auto-dispatch/${stEnc(j.dispatchKey)}/cancel`, {
          method: "POST",
          body: JSON.stringify({ reason: "대표님이 접수 중 작업을 취소했습니다." }),
        }).catch(() => {});
      }
      st.pendingSends = (st.pendingSends || []).filter((p) => p.id !== j.id);
      st.progressTrack.delete(j.id);
      if (st.lastSentTrack && st.lastSentTrack.jobId === j.id) st.lastSentTrack = null;
      st.escCancelCandidate = null;
      if (st.openJobId === j.id) stCloseModal();
      stRefresh();
      stRenderPanel(true);
      if (shouldRestorePrompt) {
        stRestoreCancelledToComposer(j);
        showToast("맡긴 일을 취소하고 방금 쓴 내용을 입력창에 복원했습니다.");
      } else {
        showToast("접수 중인 맡긴 일을 취소했습니다.");
      }
      return true;
    }

    if (!skipConfirm) {
      const confirmMsg = shouldRestorePrompt
        ? "이 작업을 취소하고 방금 쓴 내용을 입력창으로 되돌릴까요?\n(실행 중인 임시 작업만 중단되며 원본 프로젝트 코드는 변경되지 않습니다.)"
        : "이 작업을 취소할까요?\n합병되지 않고 취소 처리되며 임시 작업 폴더·브랜치도 정리됩니다.\n(원본 프로젝트 코드는 변경되지 않습니다.)";
      if (!window.confirm(confirmMsg)) return false;
    }
    await api(`/api/v1/tasks/${stEnc(j.id)}/cancel`, {
      method: "POST",
      body: JSON.stringify({ reason: "대표님이 작업을 취소했습니다." }),
    });
    st.acked.add(j.id);
    await stSaveAcked(j.id, true);
    if (st.lastSentTrack && (st.lastSentTrack.jobId === j.id || st.lastSentTrack.jobId === rawJobId)) {
      st.lastSentTrack = null;
    }
    st.escCancelCandidate = null;
    await stLoad();
    if (shouldRestorePrompt) {
      stRefresh();
      stRenderPanel(true);
      stRestoreCancelledToComposer(j);
      showToast("작업을 취소하고 방금 쓴 내용을 입력창에 복원했습니다.");
    } else {
      const left = wasApproval ? stAdvanceOrCloseApproval(j.id) : (stCloseModal(), 0);
      stRefresh();
      stRenderPanel(true);
      if (wasApproval && left > 0) showToast(`작업을 취소했습니다 · 다음 확인 대기 건 (남은 ${left}건)`);
      else showToast("작업을 취소했습니다. (원본 코드 변경 없음)");
    }
    return true;
  }

  // 전역 단축키: Ctrl+K (엘빈에게 일 시키기) + Esc 2연속 (맡긴 일 즉시 취소 후 입력창 복원)
  document.addEventListener(
    "keydown",
    (e) => {
      if (document.fullscreenElement?.classList.contains("raid")) return;
      if ((e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey && String(e.key || "").toLowerCase() === "k") {
        e.preventDefault();
        if (state.view !== "village" || !st.mounted) {
          st.pendingOpenOrder = true;
          switchView("village");
          return;
        }
        stOpenOrder();
        return;
      }

      if (
        e.key === "Escape" &&
        !e.ctrlKey &&
        !e.metaKey &&
        !e.altKey &&
        !e.isComposing &&
        state.view === "village" &&
        st.mounted &&
        !(els.authDialog && els.authDialog.open)
      ) {
        const now = Date.now();
        if (st.escCancelCandidate && now <= st.escCancelCandidate.expiresAt) {
          const targetId = st.escCancelCandidate.jobId;
          st.escCancelCandidate = null;
          e.preventDefault();
          e.stopPropagation();
          void stCancelJobAndRestore(targetId, { skipConfirm: true }).catch((err) => {
            showToast(err.message || "취소 중 오류가 발생했습니다.", true);
          });
          return;
        }

        const modalOpen = Boolean(st.dom.modal && st.dom.modal.open);
        if (modalOpen) {
          const curJob = st.openJobId ? st.jobs.find((x) => x.id === st.openJobId) : null;
          if (stIsCancellableActiveJob(curJob)) {
            st.escCancelCandidate = { jobId: curJob.id, expiresAt: now + 2400 };
            showToast("창을 닫았습니다 · 2초 안에 Esc를 한 번 더 누르면 취소 후 입력창으로 되돌립니다.");
          } else {
            st.escCancelCandidate = null;
          }
          return;
        }

        // 창이 이미 닫힌 직후(실수로 Enter 전송 직후 등): 최근 2분 내 보낸 맡긴 일/진행 중 작업이 있으면 Esc 2번으로 즉시 되돌리기
        let recentJob = null;
        if (st.lastSentTrack && now - st.lastSentTrack.sentAt <= 120000) {
          const mappedId = (st.pendingToRealId && st.pendingToRealId.get(st.lastSentTrack.jobId)) || st.lastSentTrack.jobId;
          const cand = st.jobs.find((x) => x.id === mappedId);
          if (stIsCancellableActiveJob(cand)) recentJob = cand;
        }
        if (!recentJob && st.pendingSends && st.pendingSends.length) {
          const topPending = st.pendingSends[0];
          if (stIsCancellableActiveJob(topPending)) recentJob = topPending;
        }
        if (recentJob) {
          e.preventDefault();
          st.escCancelCandidate = { jobId: recentJob.id, expiresAt: now + 2400 };
          const shortTitle = stPlainTitle(recentJob).slice(0, 24);
          showToast(`2초 안에 Esc를 한 번 더 누르면 「${shortTitle}」 일을 취소하고 입력창으로 되돌립니다.`);
        }
      }
    },
    true
  );

  els.viewHost.addEventListener("keydown", (e) => {
    const tab = e.target.closest('[role="tab"][data-st="council-tab"]');
    if (!tab) return;
    const list = tab.closest('[role="tablist"]');
    if (!list) return;
    const tabs = Array.from(list.querySelectorAll('[role="tab"][data-st="council-tab"]'));
    const i = tabs.indexOf(tab);
    if (i < 0) return;
    let next = -1;
    if (e.key === "ArrowRight") next = (i + 1) % tabs.length;
    else if (e.key === "ArrowLeft") next = (i - 1 + tabs.length) % tabs.length;
    else if (e.key === "Home") next = 0;
    else if (e.key === "End") next = tabs.length - 1;
    if (next < 0) return;
    e.preventDefault();
    stSelectCouncilTab(tabs[next], true);
  });

  els.viewHost.addEventListener("beforematch", (e) => {
    const panel = e.target && e.target.closest ? e.target.closest('.st-council-panel[role="tabpanel"]') : null;
    if (!panel || !panel.dataset.step) return;
    const host = panel.closest("#stModalCouncil");
    const tab = host && host.querySelector(`[role="tab"][data-st="council-tab"][data-step="${CSS.escape(panel.dataset.step)}"]`);
    if (tab) stSelectCouncilTab(tab, false);
  });

  function stPickOldestApprovalRoom(excludeThreadId) {
    const rooms = stBuildThreads();
    const pending = rooms
      .filter((r) => r.bucket === "approval" && r.id !== excludeThreadId)
      .sort(
        (a, b) =>
          Number(a.updatedAt || (a.root && a.root.createdAt) || 0) -
          Number(b.updatedAt || (b.root && b.root.createdAt) || 0)
      );
    return { nextRoom: pending[0] || null, count: pending.length };
  }

  function stAdvanceChatToOldestApproval(excludeThreadId) {
    const picked = stPickOldestApprovalRoom(excludeThreadId);
    if (picked.nextRoom) {
      st.threadFilter = "approval";
      st.tab = "approval";
      st.tabTouched = true;
      st.chatNewMode = false;
      st.activeThreadId = picked.nextRoom.id;
    }
    return picked;
  }

  function stAdvanceOrCloseApproval(prevJobId) {
    const remaining = stRowsFor("approval")
      .filter((x) => x.id !== prevJobId)
      .slice()
      .sort((a, b) => Number(a.createdAt || 0) - Number(b.createdAt || 0));
    if (remaining.length) {
      st.tab = "approval";
      st.tabTouched = true;
      stOpenJob(remaining[0].id);
      return remaining.length;
    }
    stCloseModal();
    return 0;
  }

  async function stAutoAction(act, btn) {
    const j = st.jobs.find((x) => x.id === btn.dataset.job);
    if (!j || btn.disabled) return;
    const wasApproval = stBucket(j) === "approval";
    btn.disabled = true;
    try {
      if (act === "merge-retry") {
        const d = await api(`/api/v1/runs/${stEnc(j.runId)}`);
        const q = d.merge_queue_item;
        if (!q) throw new Error("합병 대기열에서 이 작업을 찾지 못했습니다.");
        const cw = d.check_weakenings || {};
        if (cw.approval_blocked) {
          const { box, note } = stReadNote(btn, "stAckNote", st.ackNotes && st.ackNotes[j.id]);
          if (!note) {
            if (box) box.focus();
            throw new Error("원래 있던 테스트·검사를 바꾼 부분이 있습니다. '괜찮다고 본 이유'를 적은 뒤 합병해 주세요.");
          }
          await api(`/api/v1/runs/${stEnc(j.runId)}/acknowledge-weakening`, { method: "POST", body: JSON.stringify({ actor: "ceo", note }) });
          if (st.ackNotes) delete st.ackNotes[j.id];
        }
        const mergedRes = await api(`/api/v1/merge-queue/${stEnc(q.id)}/merge`, { method: "POST", body: JSON.stringify({ actor: "ceo" }) });
        st.acked.add(j.id);
        await stSaveAcked(j.id, true);
        const shortSha = mergedRes && mergedRes.merge_commit ? String(mergedRes.merge_commit).slice(0, 7) : "";
        showToast(shortSha ? `프로젝트에 합쳤습니다 (커밋 ${shortSha}).` : "프로젝트에 합쳤습니다.");
      } else if (act === "merge-reject") {
        const d = await api(`/api/v1/runs/${stEnc(j.runId)}`);
        const q = d.merge_queue_item;
        if (!q) throw new Error("합병 대기열에서 이 작업을 찾지 못했습니다.");
        if (!window.confirm("이 합병 대기열 항목을 공식 폐기(반려)할까요?\n본선(main)은 건드리지 않고 대기열에서만 안전하게 제외되며 감사 기록이 남습니다.")) {
          btn.disabled = false;
          return;
        }
        await api(`/api/v1/merge-queue/${stEnc(q.id)}/reject`, {
          method: "POST",
          body: JSON.stringify({ actor: "ceo", reason: "대표님 UI 폐기" }),
        });
        st.acked.add(j.id);
        await stSaveAcked(j.id, true);
        showToast("합병 대기열 항목을 공식 폐기했습니다.");
      } else if (act === "resolve-conflict") {
        const out = await api(`/api/v1/tasks/${stEnc(j.id)}/resolve-conflict`, { method: "POST", body: "{}" });
        st.acked.delete(j.id);
        st.tab = "working";
        st.tabTouched = true;
        showToast((out && out.summary_ko) || "충돌 자동 리베이스 · 재검증을 시작했습니다.");
      } else if (act === "revert") {
        const d = await api(`/api/v1/runs/${stEnc(j.runId)}`);
        const q = d.merge_queue_item;
        if (!q) throw new Error("합병 기록에서 이 작업을 찾지 못했습니다.");
        if (!window.confirm("이 작업의 변경을 되돌리는 새 커밋(git revert)을 만듭니다.\n되돌리기를 진행할까요?")) {
          btn.disabled = false;
          return;
        }
        try {
          const out = await api(`/api/v1/merge-queue/${stEnc(q.id)}/revert`, {
            method: "POST",
            body: JSON.stringify({ actor: "ceo" }),
          });
          if (st.revertError) delete st.revertError[j.id];
          showToast(`되돌렸습니다 (새 커밋 ${String(out.revert_commit || "").slice(0, 7)}).`);
        } catch (err) {
          st.revertError = st.revertError || {};
          const msg = String(err.message || "");
          if (/conflict/i.test(msg)) {
            st.revertError[j.id] = "뒤에 합쳐진 다른 작업과 같은 부분을 건드려 충돌이 났습니다. 저장소는 안전하게 원래대로 멈춰 두었습니다. 어느 순서로 되돌릴지 결정해 주세요.";
          } else if (/uncommitted_changes|would be overwritten|local changes/i.test(msg)) {
            st.revertError[j.id] = "프로젝트 폴더에 아직 저장(커밋)하지 않은 변경이 같은 파일에 있어 멈췄습니다. 그 변경을 정리한 뒤 다시 눌러 주세요.";
          } else {
            st.revertError[j.id] = `되돌리지 못했습니다: ${msg}`;
          }
          showToast(st.revertError[j.id], true);
          btn.disabled = false;
          await stLoadModalExtra(j);
          return;
        }
      } else if (act === "cancel-task") {
        const ok = await stCancelJobAndRestore(j.id, { skipConfirm: false });
        if (!ok) btn.disabled = false;
        return;
      } else if (act === "explain-merge") {
        // CTO 눈높이로 영문 코드 없이 왜 막혔는지·안 고치면 어떤 사고가 나는지 엘빈에게 바로 물어본다.
        const form = st.dom && st.dom.chatDock && st.dom.chatDock.querySelector("#stReorderForm");
        const box = form && form.querySelector("#stReorderText");
        const explainPrompt = "방금 합병이 막힌 이유와 꼭 고칠 것들을 영문 함수명·코드 없이 비개발자 CTO가 판단할 수 있게 쉽게 풀어서 설명해 줘. ① 각각 어떤 상황에서 무엇이 잘못되는지 ② 안 고치고 그냥 합병하면 실제로 어떤 문제가 생기는지 ③ 고치는 게 맞는지 그냥 합병해도 되는지 추천까지 알려 줘.";
        if (form && box) {
          box.value = explainPrompt;
          btn.disabled = false;
          form.requestSubmit ? form.requestSubmit() : form.dispatchEvent(new Event("submit", { cancelable: true, bubbles: true }));
          return;
        }
        throw new Error("채팅 입력창을 찾지 못했습니다.");
      } else if (act === "fix-review") {
        const d = (j.runId && st.threadRunCache && st.threadRunCache.get(j.runId)) || (j.runId ? await api(`/api/v1/runs/${stEnc(j.runId)}`) : null);
        const rev = d && d.independent_review ? d.independent_review.latest : null;
        const blocking = rev && Array.isArray(rev.findings) ? rev.findings.filter((f) => f && f.severity === "blocking") : [];
        const weak = d && d.check_weakenings && Array.isArray(d.check_weakenings.findings) ? d.check_weakenings.findings : [];
        const fixLines = [];
        blocking.forEach((f, idx) => {
          fixLines.push(`${idx + 1}. [검수 지적] ${f.problem_ko || ""}${f.path ? ` (${f.path})` : ""}`);
        });
        weak.forEach((w) => {
          fixLines.push(`- [기존 테스트 원복 필수] ${ST_WEAK_KO[w.kind] || w.kind}${w.path ? ` (${w.path})` : ""}`);
        });
        const fixBlock = fixLines.length
          ? `[직전 검수에서 지적된 항목만 정확히 수정하세요 — 기존 정상 수정·기본값·기존 테스트는 유지]\n${fixLines.join("\n")}`
          : "[직전 검수 반려 사유를 반영해 보완 수정하고, 기존 테스트는 약화시키지 마세요]";
        await api(`/api/v1/projects/${stEnc(j.projectId)}/tasks`, {
          method: "POST",
          body: JSON.stringify({
            title: `${stPlainTitle(j).slice(0, 62)} (검수 지적 수정)`,
            description: `${fixBlock}\n\n[원래 작업 내용]\n${j.description || stPlainTitle(j)}`,
            origin: "pwa",
            thread_id: j.threadId || j.id,
          }),
        });
        st.acked.add(j.id);
        await stSaveAcked(j.id, true);
        st.tab = "working";
        st.threadFilter = "working";
        st.tabTouched = true;
        showToast("검수 지적 사항 수정 작업을 바로 맡겼습니다.");
      } else if (act === "resend") {
        if (st.acked.has(j.id)) {
          st.acked.delete(j.id);
          await stSaveAcked(j.id, false);
        }
        await api(`/api/v1/tasks/${stEnc(j.id)}/autopilot`, { method: "POST", body: "{}" });
        st.tab = "working";
        st.threadFilter = "working";
        st.tabTouched = true;
        showToast(`${stName(ST_CHIEF)}에게 다시 보냈습니다.`);
      } else {
        // 같은 일은 한 번만 작업할 수 있어서, 같은 내용으로 새 일을 만들어 맡긴다.
        await api(`/api/v1/projects/${stEnc(j.projectId)}/tasks`, {
          method: "POST",
          body: JSON.stringify({
            title: stPlainTitle(j).slice(0, 80),
            description: `[다시 맡김: 이전 작업이 ${j.merge ? "프로젝트에 합쳐지지 못함" : "중간에 멈춤"}. 최신 내용 기준으로 다시 작업]\n\n${j.description || stPlainTitle(j)}`,
            origin: "pwa",
          }),
        });
        st.acked.add(j.id);
        await stSaveAcked(j.id, true);
        st.tab = "given";
        st.tabTouched = true;
        showToast(`${stName(ST_CHIEF)}에게 새로 맡겼습니다.`);
      }
      await stLoad();
      const left = wasApproval ? stAdvanceOrCloseApproval(j.id) : (stCloseModal(), 0);
      if (wasApproval && left > 0) showToast(`다음 확인 대기 건을 열었습니다 (남은 ${left}건)`);
      stRefresh();
      stRenderPanel(true);
    } catch (err) {
      showToast(err.message, true);
      btn.disabled = false;
    }
  }

  // 적던 이유는 과제별로 기억해 둔다(화면이 다시 그려져도 남게). 묶음의 직원별 칸은 id 뒤에 과제 번호가 붙는다.
  els.viewHost.addEventListener("input", (e) => {
    const t = e.target;
    const tid = (t && t.id) || "";
    if (tid !== "stAckNote" && !tid.startsWith("stAckNote-")) return;
    st.ackNotes = st.ackNotes || {};
    st.ackNotes[t.dataset.job] = t.value;
  });

  // 첨부 고르기 · 캡쳐 붙여 넣기(Ctrl+V)
  els.viewHost.addEventListener("change", (e) => {
    if (e.target.id !== "stAttachInput") return;
    stAddFiles(e.target.files);
    e.target.value = "";
  });
  els.viewHost.addEventListener("paste", (e) => {
    if (!e.target.closest || !e.target.closest("#stReorderForm")) return;
    const files = e.clipboardData && e.clipboardData.files;
    if (!files || !files.length) return;
    e.preventDefault();
    stAddFiles(files);
  });
  function stExtractFirstHttpUrl(text) {
    const m = String(text || "").match(/https?:\/\/[^\s<>"'`)]+/i);
    let u = m ? m[0] : "";
    while (u && /[.,);:\]!?'"”’]$/.test(u)) {
      u = u.slice(0, -1);
    }
    return u;
  }

  function stIsLocalHost() {
    try {
      const h = String(window.location && window.location.hostname ? window.location.hostname : "").toLowerCase();
      return h === "127.0.0.1" || h === "localhost" || h === "::1" || h === "[::1]";
    } catch (_) {
      return false;
    }
  }

  function stExtractEgoSpaceHint(text) {
    const raw = String(text || "");
    const numMatch = raw.match(/(?:Space\s*#?|작업\s*공간\s*#?)(\d+)|\b(\d+)\s*번\s*(?:작업\s*공간|방|탭)/i);
    if (numMatch) {
      return String(numMatch[1] || numMatch[2] || "").trim();
    }
    const namedMatch = raw.match(/\b(Hometax[^\n()|]{0,32}|X-Proxy[^\n()|]{0,24})/i);
    if (namedMatch) return namedMatch[1].trim();
    return "";
  }

  function stCanUseEgoLite() {
    return true;
  }

  // 지휘소 중앙 무대 내장 실시간 어사이드(Aside 2.0) 뷰어 (MJPEG 연속 스트림 + 즉시 입력)
  const stEgoViewer = {
    open: false,
    fullscreen: false,
    streamActive: false,
    title: "",
    url: "",
    viewportW: 1920,
    viewportH: 1080,
    frameInFlight: false,
    pollTimer: 0,
    lastBlobUrl: "",
    wheelTimer: 0,
    wheelAccY: 0,
    wheelLastX: 200,
    wheelLastY: 200,
    el: null,
  };

  function stEgoAuthHeaders(extra = {}) {
    const h = { ...extra };
    if (state.token) h.Authorization = `Bearer ${state.token}`;
    return h;
  }

  function stEgoStopPolling() {
    if (stEgoViewer.pollTimer) {
      clearTimeout(stEgoViewer.pollTimer);
      stEgoViewer.pollTimer = 0;
    }
    if (stEgoViewer.streamActive && stEgoViewer.el) {
      const img = stEgoViewer.el.querySelector("#stEgoFrameImg");
      if (img) img.removeAttribute("src");
    }
    stEgoViewer.streamActive = false;
  }

  function stEgoSchedulePoll(delayMs = 80) {
    if (stEgoViewer.streamActive) return;
    if (stEgoViewer.pollTimer) {
      clearTimeout(stEgoViewer.pollTimer);
      stEgoViewer.pollTimer = 0;
    }
    if (!stEgoViewer.open) return;
    stEgoViewer.pollTimer = setTimeout(() => {
      stEgoViewer.pollTimer = 0;
      void stEgoFetchFrame();
    }, delayMs);
  }

  function stEgoStartStream() {
    if (!stEgoViewer.open || !stEgoViewer.el) return;
    // Bearer 토큰 전용 접속은 헤더가 필요하므로 빠른 폴백 폴링 사용, 쿠키/로컬 접속은 연속 MJPEG 스트림 사용
    if (state.token) {
      stEgoViewer.streamActive = false;
      void stEgoFetchFrame();
      return;
    }
    const img = stEgoViewer.el.querySelector("#stEgoFrameImg");
    if (!img) return;
    stEgoViewer.streamActive = true;
    img.onload = () => {
      const ph = stEgoViewer.el && stEgoViewer.el.querySelector(".st-ego-empty");
      if (ph) ph.style.display = "none";
      stEgoSetStatus(stEgoViewer.title || "실시간 스트림 연결됨");
    };
    img.onerror = () => {
      if (!stEgoViewer.open) return;
      stEgoViewer.streamActive = false;
      void stEgoFetchFrame();
    };
    img.src = `/api/v1/aside/stream?quality=62&max_w=1280&t=${Date.now()}`;
  }

  async function stEgoRefreshStatusMeta() {
    try {
      const stData = await api("/api/v1/aside/status");
      if (stData && stData.window) {
        if (stData.window.width >= 64) stEgoViewer.viewportW = Number(stData.window.width);
        if (stData.window.height >= 64) stEgoViewer.viewportH = Number(stData.window.height);
        if (stData.window.title) {
          stEgoViewer.title = String(stData.window.title);
          stEgoSetStatus(stEgoViewer.title);
        }
      }
    } catch (_) {}
  }

  function stEgoSetStatus(text, isErr = false) {
    if (!stEgoViewer.el) return;
    const dot = stEgoViewer.el.querySelector(".st-ego-status-txt");
    if (dot) {
      dot.textContent = text;
      dot.classList.toggle("is-err", Boolean(isErr));
    }
  }

  function stEgoSyncControls() {
    if (!stEgoViewer.el) return;
    const fsBtn = stEgoViewer.el.querySelector('[data-ego-act="fullscreen"]');
    if (fsBtn) {
      fsBtn.textContent = stEgoViewer.fullscreen ? "분할 보기" : "전체 화면";
    }
    stEgoViewer.el.classList.toggle("is-full", stEgoViewer.fullscreen);
    stEgoViewer.el.classList.toggle("is-hidden", !stEgoViewer.open);
    const stageHost = (st.dom && st.dom.stage) || document.querySelector(".st-stage");
    if (stageHost) {
      stageHost.classList.toggle("is-ego-open", Boolean(stEgoViewer.open && !stEgoViewer.fullscreen));
      if (!stEgoViewer.fullscreen && stEgoViewer.el.parentElement !== stageHost) {
        stageHost.appendChild(stEgoViewer.el);
      } else if (stEgoViewer.fullscreen && stEgoViewer.el.parentElement !== document.body) {
        document.body.appendChild(stEgoViewer.el);
      }
    }
    stEgoViewer.el.style.top = "";
    stEgoViewer.el.style.right = "";
    stEgoViewer.el.style.bottom = "";
    stEgoViewer.el.style.left = "";
  }

  async function stEgoFetchFrame() {
    if (!stEgoViewer.open || !stEgoViewer.el) return;
    if (stEgoViewer.frameInFlight) return;
    stEgoViewer.frameInFlight = true;
    try {
      const res = await fetch(`/api/v1/aside/frame?quality=62&max_w=1280&t=${Date.now()}`, {
        credentials: "same-origin",
        headers: stEgoAuthHeaders(),
      });
      if (!res.ok) {
        let msg = `HTTP ${res.status}`;
        try {
          const j = await res.json();
          if (j && j.error) msg = j.error;
        } catch (_) {}
        stEgoSetStatus(`연결 오류: ${msg}`, true);
        return;
      }
      const vw = Number(res.headers.get("X-Aside-Width") || 0);
      const vh = Number(res.headers.get("X-Aside-Height") || 0);
      if (vw >= 64 && vh >= 64) {
        stEgoViewer.viewportW = vw;
        stEgoViewer.viewportH = vh;
      }
      const rawTitle = res.headers.get("X-Aside-Title") || "";
      try {
        if (rawTitle) stEgoViewer.title = decodeURIComponent(rawTitle);
      } catch (_) {}

      const blob = await res.blob();
      const nextUrl = URL.createObjectURL(blob);
      const img = stEgoViewer.el.querySelector("#stEgoFrameImg");
      if (img) {
        const prev = stEgoViewer.lastBlobUrl;
        stEgoViewer.lastBlobUrl = nextUrl;
        img.onload = () => {
          if (prev && prev !== nextUrl) URL.revokeObjectURL(prev);
        };
        img.src = nextUrl;
        const ph = stEgoViewer.el.querySelector(".st-ego-empty");
        if (ph) ph.style.display = "none";
      } else {
        URL.revokeObjectURL(nextUrl);
      }
      stEgoSetStatus(stEgoViewer.title ? stEgoViewer.title : "어사이드 실시간 연결됨");
    } catch (err) {
      stEgoSetStatus(`화면 갱신 지연: ${err.message || err}`, true);
    } finally {
      stEgoViewer.frameInFlight = false;
      if (stEgoViewer.open && !stEgoViewer.streamActive) stEgoSchedulePoll(60);
    }
  }

  async function stEgoSendAction(payload) {
    if (!stEgoViewer.open) return null;
    try {
      const data = await api("/api/v1/aside/action", {
        method: "POST",
        body: JSON.stringify(payload),
      });
      if (data && data.window) {
        if (data.window.width) stEgoViewer.viewportW = Number(data.window.width) || stEgoViewer.viewportW;
        if (data.window.height) stEgoViewer.viewportH = Number(data.window.height) || stEgoViewer.viewportH;
        if (data.window.title) {
          stEgoViewer.title = String(data.window.title);
          stEgoSetStatus(stEgoViewer.title);
        }
      }
      if (!stEgoViewer.streamActive) stEgoSchedulePoll(25);
      return data;
    } catch (err) {
      stEgoSetStatus(`조작 실패: ${err.message}`, true);
      showToast(`어사이드 조작 오류: ${err.message}`, true);
      return null;
    }
  }

  function stEgoHideViewer() {
    stEgoViewer.open = false;
    stEgoViewer.fullscreen = false;
    stEgoStopPolling();
    if (stEgoViewer.wheelTimer) {
      clearTimeout(stEgoViewer.wheelTimer);
      stEgoViewer.wheelTimer = 0;
    }
    if (stEgoViewer.el) {
      stEgoSyncControls();
    }
    if (st.mounted && st.dom && st.dom.sw) stRenderHud();
  }

  function stEgoCloseViewer() {
    stEgoHideViewer();
    if (stEgoViewer.lastBlobUrl) {
      URL.revokeObjectURL(stEgoViewer.lastBlobUrl);
      stEgoViewer.lastBlobUrl = "";
    }
    if (stEgoViewer.el) {
      stEgoViewer.el.remove();
      stEgoViewer.el = null;
    }
  }

  function stEgoMapImgCoords(img, clientX, clientY) {
    const rect = img.getBoundingClientRect();
    const natW = img.naturalWidth || stEgoViewer.viewportW || 1920;
    const natH = img.naturalHeight || stEgoViewer.viewportH || 1080;
    const boxRatio = rect.width / Math.max(1, rect.height);
    const imgRatio = natW / Math.max(1, natH);
    let drawW = rect.width;
    let drawH = rect.height;
    let offX = 0;
    let offY = 0;
    if (imgRatio > boxRatio) {
      drawH = rect.width / imgRatio;
      offY = (rect.height - drawH) / 2;
    } else {
      drawW = rect.height * imgRatio;
      offX = (rect.width - drawW) / 2;
    }
    const relX = (clientX - rect.left - offX) / Math.max(1, drawW);
    const relY = (clientY - rect.top - offY) / Math.max(1, drawH);
    if (relX < 0 || relX > 1 || relY < 0 || relY > 1) return null;
    return {
      x: Math.round(relX * (stEgoViewer.viewportW || natW)),
      y: Math.round(relY * (stEgoViewer.viewportH || natH)),
      px: clientX - rect.left,
      py: clientY - rect.top,
    };
  }

  function stEgoFlashRipple(stage, px, py) {
    const dot = document.createElement("span");
    dot.className = "st-ego-ripple";
    dot.style.left = `${px}px`;
    dot.style.top = `${py}px`;
    stage.appendChild(dot);
    setTimeout(() => dot.remove(), 360);
  }

  function stEgoEnsureDom() {
    if (stEgoViewer.el && document.body.contains(stEgoViewer.el)) return stEgoViewer.el;
    const wrap = document.createElement("section");
    wrap.id = "stEgoRemotePane";
    wrap.className = `st-ego-pane${stEgoViewer.fullscreen ? " is-full" : ""}`;
    wrap.setAttribute("aria-label", "어사이드 실시간 브라우저");
    wrap.innerHTML = `
      <form class="st-ego-nav" id="stEgoNavForm">
        <span class="st-ego-brand">어사이드</span>
        <span class="st-ego-status-txt">연결 중…</span>
        <button type="button" class="st-ego-btn" data-ego-key="Alt+ArrowLeft" title="뒤로">←</button>
        <button type="button" class="st-ego-btn" data-ego-key="Alt+ArrowRight" title="앞으로">→</button>
        <button type="button" class="st-ego-btn" data-ego-key="F5" title="새로고침">↻</button>
        <input id="stEgoUrlInput" class="st-ego-url" type="text" placeholder="어사이드 새 탭으로 열 https:// 주소 입력 후 Enter" autocomplete="off" spellcheck="false">
        <button type="submit" class="st-ego-btn st-ego-btn-accent">열기</button>
        <button type="button" class="st-ego-btn" data-ego-act="focus" title="서버 PC 어사이드 창 깨우기">깨우기</button>
        <button type="button" class="st-ego-btn" data-ego-act="fullscreen">전체 화면</button>
        <button type="button" class="st-ego-btn" data-ego-act="close" title="마을로 돌아가기">✕</button>
      </form>
      <div class="st-ego-stage" id="stEgoStage" tabindex="0">
        <div class="st-ego-empty">서버 PC의 어사이드 화면을 불러오는 중입니다…</div>
        <img id="stEgoFrameImg" class="st-ego-img" alt="어사이드 실시간 화면" draggable="false">
      </div>
      <form class="st-ego-inputbar" id="stEgoTypeForm">
        <input id="stEgoTypeInput" class="st-ego-type" type="text" placeholder="어사이드 화면에서 입력칸 클릭 후 한글·아이디·비밀번호 입력 + Enter" autocomplete="off">
        <button type="submit" class="st-ego-btn st-ego-btn-accent">입력 전송</button>
        <button type="button" class="st-ego-btn" data-ego-key="Enter">Enter</button>
        <button type="button" class="st-ego-btn" data-ego-key="Tab">Tab</button>
        <button type="button" class="st-ego-btn" data-ego-key="Backspace">⌫</button>
        <button type="button" class="st-ego-btn" data-ego-key="Escape">Esc</button>
      </form>
    `;

    wrap.addEventListener("click", (e) => {
      const actBtn = e.target.closest("[data-ego-act]");
      if (actBtn) {
        const act = actBtn.dataset.egoAct;
        if (act === "close") {
          stEgoHideViewer();
        } else if (act === "fullscreen") {
          stEgoViewer.fullscreen = !stEgoViewer.fullscreen;
          stEgoSyncControls();
        } else if (act === "focus") {
          void stEgoSendAction({ type: "launch" });
        }
        return;
      }
      const keyBtn = e.target.closest("[data-ego-key]");
      if (keyBtn) {
        void stEgoSendAction({ type: "key", key: keyBtn.dataset.egoKey });
      }
    });

    const navForm = wrap.querySelector("#stEgoNavForm");
    navForm.addEventListener("submit", (e) => {
      e.preventDefault();
      const input = wrap.querySelector("#stEgoUrlInput");
      const val = String(input.value || "").trim();
      if (!val) return;
      input.value = "";
      void stEgoSendAction({ type: "goto", url: val });
    });

    const typeForm = wrap.querySelector("#stEgoTypeForm");
    typeForm.addEventListener("submit", (e) => {
      e.preventDefault();
      const input = wrap.querySelector("#stEgoTypeInput");
      const text = String(input.value || "");
      if (!text) return;
      input.value = "";
      void stEgoSendAction({ type: "type", text });
    });

    const stage = wrap.querySelector("#stEgoStage");
    const img = wrap.querySelector("#stEgoFrameImg");
    img.addEventListener("click", (e) => {
      const pos = stEgoMapImgCoords(img, e.clientX, e.clientY);
      if (!pos) return;
      stage.focus({ preventScroll: true });
      stEgoFlashRipple(stage, pos.px, pos.py);
      void stEgoSendAction({ type: "click", x: pos.x, y: pos.y });
    });
    img.addEventListener("dblclick", (e) => {
      const pos = stEgoMapImgCoords(img, e.clientX, e.clientY);
      if (!pos) return;
      stEgoFlashRipple(stage, pos.px, pos.py);
      void stEgoSendAction({ type: "dblclick", x: pos.x, y: pos.y });
    });
    img.addEventListener("contextmenu", (e) => {
      const pos = stEgoMapImgCoords(img, e.clientX, e.clientY);
      if (!pos) return;
      e.preventDefault();
      stEgoFlashRipple(stage, pos.px, pos.py);
      void stEgoSendAction({ type: "rclick", x: pos.x, y: pos.y });
    });
    stage.addEventListener("wheel", (e) => {
      const pos = stEgoMapImgCoords(img, e.clientX, e.clientY);
      if (!pos) return;
      e.preventDefault();
      stEgoViewer.wheelAccY += e.deltaY;
      stEgoViewer.wheelLastX = pos.x;
      stEgoViewer.wheelLastY = pos.y;
      if (!stEgoViewer.wheelTimer) {
        stEgoViewer.wheelTimer = setTimeout(() => {
          stEgoViewer.wheelTimer = 0;
          const dy = Math.round(stEgoViewer.wheelAccY);
          stEgoViewer.wheelAccY = 0;
          if (dy !== 0) {
            void stEgoSendAction({
              type: "wheel",
              x: stEgoViewer.wheelLastX,
              y: stEgoViewer.wheelLastY,
              deltaY: dy,
            });
          }
        }, 90);
      }
    }, { passive: false });

    stage.addEventListener("keydown", (e) => {
      if (document.activeElement !== stage) return;
      const special = ["Enter", "Backspace", "Tab", "Escape", "ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight", "Delete", "Home", "End", "PageUp", "PageDown", "F5"];
      if (special.includes(e.key)) {
        e.preventDefault();
        void stEgoSendAction({ type: "key", key: e.key });
      } else if ((e.ctrlKey || e.metaKey) && ["a", "c", "v", "x", "z", "l", "t", "w"].includes(e.key.toLowerCase())) {
        e.preventDefault();
        void stEgoSendAction({ type: "key", key: `ControlOrMeta+${e.key.toLowerCase()}` });
      } else if (e.key.length === 1 && !e.ctrlKey && !e.metaKey && !e.altKey) {
        e.preventDefault();
        void stEgoSendAction({ type: "type", text: e.key });
      }
    });

    const stageHost = (st.dom && st.dom.stage) || document.querySelector(".st-stage");
    (stageHost || document.body).appendChild(wrap);
    stEgoViewer.el = wrap;
    return wrap;
  }

  async function stOpenInEgoLite(url, opts = {}) {
    const fallbackToTab = typeof opts === "boolean" ? opts : opts.fallbackToTab !== false;
    const cleanUrl = String(url || "").trim();
    stEgoViewer.open = true;
    stEgoEnsureDom();
    stEgoSyncControls();
    if (st.mounted && st.dom && st.dom.sw) stRenderHud();
    try {
      if (cleanUrl) {
        await stEgoSendAction({ type: "goto", url: cleanUrl });
      } else {
        await stEgoSendAction({ type: "launch" });
      }
      await stEgoRefreshStatusMeta();
      stEgoStartStream();
      return true;
    } catch (err) {
      stEgoSetStatus(`연결 실패: ${err.message}`, true);
      if (fallbackToTab && cleanUrl) {
        window.open(cleanUrl, "_blank", "noopener,noreferrer");
        showToast("서버 PC 어사이드 연결에 실패해 내 PC 새 탭으로 열었습니다.", true);
      } else {
        showToast(`어사이드 연결 실패: ${err.message}`, true);
      }
      return false;
    }
  }

  // 인증 토큰을 쓰는 접속에서는 첨부를 토큰과 함께 받아서 새 창에 연다.
  els.viewHost.addEventListener("click", (e) => {
    const link = e.target.closest("a[data-att]");
    if (!link || !state.token) return;
    e.preventDefault();
    stAttBlobUrl(link.getAttribute("href"))
      .then((u) => window.open(u, "_blank", "noopener"))
      .catch((err) => showToast(`첨부를 열지 못했습니다: ${err.message}`, true));
  });
  // PC 지휘소(로컬 및 데스크톱 PWA)에서는 채팅·보고서의 외부 웹 링크를 에고라이트(Profile 1)로 바로 연다.
  els.viewHost.addEventListener("click", (e) => {
    if (!stCanUseEgoLite()) return;
    if (e.defaultPrevented || e.button !== 0 || e.ctrlKey || e.metaKey || e.shiftKey || e.altKey) return;
    const link = e.target.closest("a.st-md-link[href]");
    if (!link) return;
    const href = link.getAttribute("href") || "";
    if (!/^https?:\/\//i.test(href)) return;
    e.preventDefault();
    void stOpenInEgoLite(href, true);
  });

  els.viewHost.addEventListener("change", (e) => {
    const chk = e.target;
    if (!chk || chk.id !== "stChiefDirectCheck") return;
    const form = chk.closest("#stReorderForm");
    if (!form) return;
    st.chiefDirect = Boolean(chk.checked);
    stApplyDirectChatUi(form, st.chiefDirect);
    if (st.chiefDirect) {
      stLoadElvinChat(false);
      const box = form.querySelector("#stReorderText");
      if (box) box.focus();
    }
  });

  // 모든 지시·의견 입력칸: Enter 전송 · Shift+Enter 줄바꿈 · Tab 추천 문구 순환(1→2→3→1)
  els.viewHost.addEventListener("keydown", (e) => {
    if (e.target.id !== "stReorderText") return;
    if (e.key === "Tab" && !e.ctrlKey && !e.metaKey && !e.altKey) {
      if (e.isComposing || e.keyCode === 229) return;
      const scope = (e.target.closest && e.target.closest("#stChatDock, #stModal")) || st.dom.chatDock || st.dom.modal;
      const chips = scope
        ? Array.from(scope.querySelectorAll('button.st-quick-chip[data-st="quick-opinion"]'))
        : [];
      if (!chips.length) return;
      e.preventDefault();
      const box = e.target;
      const curVal = box.value;
      const curIdx = chips.findIndex((c) => c.classList.contains("is-tab-active") && (c.dataset.fill || "") === curVal);
      const fallbackIdx = curIdx >= 0 ? curIdx : chips.findIndex((c) => (c.dataset.fill || "") === curVal);
      let nextIdx;
      if (fallbackIdx >= 0) {
        nextIdx = e.shiftKey
          ? (fallbackIdx - 1 + chips.length) % chips.length
          : (fallbackIdx + 1) % chips.length;
      } else {
        nextIdx = e.shiftKey ? chips.length - 1 : 0;
      }
      const picked = chips[nextIdx];
      if (picked) picked.click();
      return;
    }
    if (e.key === "Enter" && !e.shiftKey && !e.altKey) {
      if (e.isComposing || e.keyCode === 229) return;
      const isTouchMobile = Boolean(
        (window.matchMedia &&
          (window.matchMedia("(pointer: coarse)").matches || window.matchMedia("(hover: none)").matches)) ||
          /Android|iPhone|iPad|iPod/i.test(navigator.userAgent || "")
      );
      if (isTouchMobile && !e.ctrlKey && !e.metaKey) return;
      e.preventDefault();
      const form = e.target.closest("#stReorderForm");
      if (form) form.requestSubmit();
    }
  });

  els.viewHost.addEventListener("submit", async (e) => {
    const form = e.target;
    if (form.id === "stStudyForm") {
      e.preventDefault();
      const input = form.querySelector("#stStudyInput");
      const q = input ? input.value.trim() : "";
      const jobId = form.dataset.job || st.openJobId;
      if (!q || !jobId) return;
      if (input) input.value = "";
      stSendInlineStudyQuestion(jobId, q);
      return;
    }
    if (form.id !== "stReorderForm") return;
    e.preventDefault();
    if (st.sending) return;
    const fd = new FormData(form);
    const isChatDock = form.dataset.chatDock === "1";
    const rawText = String(fd.get("text") || "").trim();
    const isPlanMode = isChatDock && st.chatMode === "plan";
    const text =
      isPlanMode && rawText && !rawText.includes("기획·상담·체크리스트 전용")
        ? `[기획·상담·체크리스트 전용 — 코드나 파일을 수정하지 말고 쉬운 한국어로 점검·계획만 보고해 주세요]\n${rawText}`
        : rawText;
    const projectId = String(fd.get("project_id") || (isChatDock ? form.dataset.project || "__auto__" : ""));
    const assignTo = String(fd.get("assign_to") || "");
    const directChk = form.querySelector("#stChiefDirectCheck");
    const isDirectChat = Boolean(directChk && directChk.checked);
    const files = st.files.slice();
    if (!rawText && !files.length) {
      showToast("의견을 적거나 사진·파일을 붙여 주세요.", true);
      return;
    }
    if (!isDirectChat && !projectId) {
      showToast("프로젝트가 없습니다. [프로젝트] 칸에서 프로젝트를 먼저 등록해 주세요.", true);
      return;
    }
    const title = (rawText.split("\n")[0] || `첨부 파일 ${files.length}개 전달`).slice(0, 80);
    const fromJobId = isChatDock ? (form.dataset.fromJob || "") : st.openJobId;
    const fromJob = st.jobs.find((x) => x.id === fromJobId);
    const activeThreadId = isChatDock
      ? (form.dataset.thread || (fromJob && (fromJob.threadId || fromJob.id)) || "")
      : ((fromJob && (fromJob.threadId || fromJob.id)) || "");
    const sentKey = stDraftKey();
    const openEmpBeforeSend = st.openEmpId;
    const btn = form.querySelector('button[type="submit"]');
    const btnText = btn ? btn.textContent : "";
    const isAutoClassify = !isDirectChat && (projectId === "__auto__" || isChatDock);
    const clarifyBox = form.querySelector("#stAutoClarify");
    if (clarifyBox) {
      clarifyBox.hidden = true;
      clarifyBox.innerHTML = "";
    }
    st.sending = true;
    if (btn) {
      btn.disabled = true;
      btn.textContent = files.length
        ? "파일 올리는 중..."
        : (isDirectChat ? "생각 중..." : "전달 중...");
    }
    try {
      if (isDirectChat) {
        if (st.demo) {
          st.elvinChatMessages = (st.elvinChatMessages || []).concat([
            { id: `demo-u-${Date.now()}`, source: "web", role: "ceo", body_text: text, created_at: String(Date.now() * 1000) },
            { id: `demo-a-${Date.now()}`, source: "web", role: "elvin", body_text: "시연 모드에서는 가상 답장을 보여드립니다. 실제 서버에서는 엘빈 AI가 텔레그램과 똑같이 바로 답장합니다.", created_at: String(Date.now() * 1000 + 1) },
          ]);
          const box = form.querySelector("#stReorderText");
          if (box) box.value = "";
          stClearFiles();
          stRenderElvinChat(true);
        } else {
          const saved = [];
          for (const f of files) saved.push(await stUpload(f));
          const parts = [];
          if (text) parts.push(text);
          if (saved.length) {
            parts.push([`[첨부 ${saved.length}개]`]
              .concat(saved.map((s) => `- ${s.name} : /api/v1/attachments/${s.id}/${encodeURIComponent(s.name)} (PC 저장 위치: ${s.path})`))
              .join("\n"));
          }
          const fullText = parts.join("\n\n");
          const box = form.querySelector("#stReorderText");
          if (box) box.value = "";
          stClearFiles();
          if (sentKey && ui.drafts[sentKey]) {
            delete ui.drafts[sentKey];
            uiSave();
          }
          st.elvinChatPending = { text: fullText };
          stRenderElvinChat(true);
          const reply = await api("/api/v1/elvin/chat", {
            method: "POST",
            body: JSON.stringify({ text: fullText, project_id: projectId === "__auto__" ? null : (projectId || null) }),
          });
          st.elvinChatPending = null;
          const prev = Array.isArray(st.elvinChatMessages) ? st.elvinChatMessages.slice() : [];
          if (reply && reply.user_message) prev.push(reply.user_message);
          if (reply && reply.reply_message) prev.push(reply.reply_message);
          st.elvinChatMessages = prev;
          stRenderElvinChat(true);
          if (reply && reply.launched_task) {
            const launchedId = reply.launched_task.task_id || reply.launched_task.id || "";
            if (launchedId) {
              stRecordSentOrigin(launchedId, {
                rawPrompt: text,
                fromEmpId: ST_CHIEF,
                isDirectChat: true,
              });
            }
            showToast(`[${reply.launched_task.project_name}] 엘빈 단독 작업을 시작했습니다.`);
            await stLoad();
            stRefresh();
            stRenderPanel(true);
          }
          if (box) box.focus();
        }
        if (btn) {
          btn.disabled = false;
          btn.textContent = btnText || `${stName(ST_CHIEF)}에게 말하기`;
        }
        st.sending = false;
        return;
      }

      // 파일이 있으면 먼저 업로드(보통 0.2초 내외)한 뒤, 창은 즉시 비우고 닫아 다음 일을 바로 시킬 수 있게 한다.
      const saved = [];
      if (!st.demo && files.length) {
        for (const f of files) saved.push(await stUpload(f));
      }

      // 채팅창 입력은 항상 대표님 말풍선 + 엘빈 자동 분류/즉답 경로로 보낸다 (오류 1건만 재시도는 전용 버튼으로 분리).

      // 입력칸·임시저장·첨부를 즉시 비워 다음에 다시 열 때 항상 새 대화창으로 뜨게 한다.
      const box = form.querySelector("#stReorderText");
      if (box) box.value = "";
      stClearFiles();
      if (sentKey && ui.drafts[sentKey]) delete ui.drafts[sentKey];
      if (openEmpBeforeSend === ST_CHIEF && ui.drafts[`emp:${ST_CHIEF}`]) {
        delete ui.drafts[`emp:${ST_CHIEF}`];
      }
      uiSave();
      if (openEmpBeforeSend === ST_CHIEF) {
        st.chiefJustSent = true;
        st.lastAutoClarify = null;
      }
      const fromRoom = isChatDock && activeThreadId
        ? (st.threadRooms || []).find((r) => r.id === activeThreadId)
        : null;
      const fromWasApproval = Boolean(
        (fromJob && (fromJob.status === "done" || fromJob.stuck || stBucket(fromJob) === "approval")) ||
        (fromRoom && fromRoom.bucket === "approval")
      );
      // 새 작업이 실제로 접수되기 전에는 기존 확인 대기 턴을 미리 '완료(acked)'로 저장하지 않는다.
      // (분류 중 새로고침·clarify·오류 시 대화방이 엉뚱하게 '완료' 탭으로 떨어지는 버그 방지)
      const pendingAckIds = [];
      if (fromWasApproval) {
        if (fromJob && !st.acked.has(fromJob.id)) pendingAckIds.push(fromJob.id);
        if (fromRoom) {
          for (const turn of fromRoom.turns) {
            if (stBucket(turn) === "approval" && !st.acked.has(turn.id) && !pendingAckIds.includes(turn.id)) {
              pendingAckIds.push(turn.id);
            }
          }
        }
      }
      const commitPendingAcks = () => {
        for (const id of pendingAckIds) {
          st.acked.add(id);
          stSaveAcked(id, true);
        }
      };
      st.sending = false;
      if (btn) {
        btn.disabled = false;
        btn.textContent = btnText || "보내기";
      }
      const leftApproval = isChatDock
        ? 0
        : (fromWasApproval ? stAdvanceOrCloseApproval(fromJob.id) : (stCloseModal(), 0));
      if (!isChatDock && !leftApproval) {
        st.tab = "given";
        st.tabTouched = true;
      }

      if (st.demo) {
        commitPendingAcks();
        stRefresh();
        stRenderPanel(true);
        const demoPid = projectId === "__auto__"
          ? ((st.projects.find((p) => text.includes(p.name)) || st.projects[0] || {}).id || "")
          : projectId;
        stDemoDispatch(assignTo || (fromJob && fromJob.employeeId) || "", demoPid, title);
        showToast("시연: 가상 지시를 보냈습니다. 대원이 출정합니다.");
        return;
      }

      const stExtractCoreRequest = (raw) => {
        const src = String(raw || "").trim();
        if (!src) return "";
        const stopMarkers = [
          "[이전 대화 맥락",
          "[이전 작업 ID:",
          "[원래 지시 내용]",
          "[직전 보고·질문 내용]",
          "[직전 멈춤·회의 질문]",
          "[첨부 ",
        ];
        const trimAtStop = (s) => {
          let cutAt = s.length;
          for (const sm of stopMarkers) {
            const pos = s.indexOf(sm);
            if (pos > 0 && pos < cutAt) cutAt = pos;
          }
          return s
            .slice(0, cutAt)
            .replace(/^\[「[^\]]+」 건에 대한 대표 의견\]\s*/, "")
            .trim();
        };
        const isJunkFragment = (s) => !s || /^[\s\]\[「」"'()·.,!?-]+$/.test(s);
        // 줄 맨 앞에서 시작하는 진짜 섹션 헤더만 매칭해 '「[대표님 답변·추가 지시]」' 괄호 제목 오인식을 막는다.
        const headerRe = /(?:^|\r?\n)\[대표님 (?:답변·추가 지시|원문)\]\s*(?:\r?\n|$)/g;
        let picked = "";
        let lastMatchEnd = -1;
        let m;
        while ((m = headerRe.exec(src)) !== null) {
          const candidate = trimAtStop(src.slice(m.index + m[0].length));
          if (!isJunkFragment(candidate)) {
            picked = candidate;
            lastMatchEnd = m.index + m[0].length;
          }
        }
        if (!picked) {
          picked = trimAtStop(src);
        }
        // 이전 턴에서 이미 보존돼 있던 '- 직전 요청 핵심:'이 있고 이번 문구가 짧은 재시도 지시뿐이면 원 요청 핵심도 함께 유지한다.
        const prevCoreMatch = src.match(/(?:^|\r?\n)-\s*직전 요청 핵심:\s*([^\r\n]+)/);
        const prevCoreLine = prevCoreMatch ? prevCoreMatch[1].trim() : "";
        if (!isJunkFragment(prevCoreLine)) {
          if (isJunkFragment(picked)) {
            picked = prevCoreLine;
          } else if (
            picked.length < 70 &&
            !picked.includes(prevCoreLine.slice(0, 20)) &&
            lastMatchEnd !== -1
          ) {
            picked = `${picked} / 원 요청: ${prevCoreLine}`;
          }
        }
        return isJunkFragment(picked) ? "" : picked;
      };

      const useAutoClassifier = isAutoClassify || !assignTo;
      if (useAutoClassifier) {
        const pendingProj = !isAutoClassify ? st.projects.find((p) => p.id === projectId) : null;
        const pendingId = `pending-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`;
        const dispatchKey =
          window.crypto && typeof window.crypto.randomUUID === "function"
            ? `ed-${window.crypto.randomUUID()}`
            : `ed-${pendingId}`;
        const pendingThreadId = activeThreadId || pendingId;
        st.pendingSends.unshift({
          id: pendingId,
          dispatchKey,
          threadId: pendingThreadId,
          pending: true,
          demo: false,
          projectId: isAutoClassify ? "__auto__" : projectId,
          projectName: pendingProj ? pendingProj.name : "엘빈 자동 분류",
          title,
          description: rawText,
          employeeId: ST_CHIEF,
          runId: "",
          runState: "",
          runCreatedAt: "",
          taskState: "received",
          createdAt: String(Date.now() * 1000),
          status: "working",
          stuck: false,
          progress: 5,
          step: 0,
          autoStage: "submitting",
          stageLabel: isPlanMode ? "엘빈이 기획·점검 준비 중" : "엘빈이 내용 분류 중",
        });
        stRecordSentOrigin(pendingId, {
          rawPrompt: rawText,
          fromJobId: fromJob ? fromJob.id : "",
          threadId: pendingThreadId,
          fromWasApproval,
          fromEmpId: openEmpBeforeSend || ST_CHIEF,
          projectId: isAutoClassify ? "__auto__" : projectId,
        });
        if (isChatDock) {
          st.chatNewMode = false;
          // 대화 중인 방에서 질문·추가 지시를 보낼 때는 다른 방으로 튕겨 나가지 않고 이 방에 그대로 머문다.
          st.activeThreadId = pendingThreadId;
        }
        stRefresh();
        stRenderPanel(true);
        stRenderChatDock(true);
        showToast(
          isChatDock
            ? "엘빈에게 보냈습니다. 이 방에서 바로 답변·진행을 보여 드립니다."
            : leftApproval > 0
              ? `엘빈에게 넘겼습니다 · 가장 오래 기다린 확인 대기 건 (남은 ${leftApproval}건)`
              : "엘빈에게 넘겼습니다. 대화방에서 진행 상황을 바로 보실 수 있습니다."
        );
        const attBlock = saved.length
          ? [`[첨부 ${saved.length}개]`]
              .concat(saved.map((s) => `- ${s.name} : /api/v1/attachments/${s.id}/${encodeURIComponent(s.name)} (PC 저장 위치: ${s.path})`))
              .join("\n")
          : null;
        const stBuildFollowupText = (job, latestText, includeConsultReport) => {
          const blocks = [];
          const cleanLatest = String(latestText || "").trim();
          if (cleanLatest) blocks.push(`[대표님 답변·추가 지시]\n${cleanLatest}`);
          const tidLine = activeThreadId ? `\n[스레드 ID: ${activeThreadId}]` : "";
          const ctx = [`[이전 대화 맥락 · 「${stPlainTitle(job)}」]\n[이전 작업 ID: ${job.id}]${tidLine}`];
          const prevCore = stExtractCoreRequest(job.description);
          if (prevCore) ctx.push(`- 직전 요청 핵심: ${prevCore.slice(0, 500)}`);
          const prevNote = String(
            (includeConsultReport ? job.consultReport : "") ||
              job.stopReason ||
              job.reason ||
              job.councilReason ||
              ""
          ).trim();
          if (prevNote) {
            ctx.push(`- 직전 보고·질문 핵심:\n${prevNote.slice(0, 700)}`);
          }
          if (ctx.length > 1) blocks.push(ctx.join("\n"));
          return blocks.join("\n\n");
        };
        let dispatchText = text;
        if (fromJob) {
          dispatchText = stBuildFollowupText(fromJob, text, true);
        }
        const payload = JSON.stringify({
          text: dispatchText,
          origin: "pwa",
          project_id: isAutoClassify ? null : projectId,
          assign_to: assignTo || null,
          attachments_block: attBlock,
          autopilot: true,
          idempotency_key: dispatchKey,
          async_dispatch: true,
          thread_id: activeThreadId || null,
        });
        stSubscribeLiveStream(dispatchKey);
        void (async () => {
          try {
            let autoRes = await api("/api/v1/elvin/auto-dispatch", {
              method: "POST",
              headers: { "Idempotency-Key": dispatchKey },
              body: payload,
              keepalive: payload.length < 55000,
            });
            const dispatchId = (autoRes && autoRes.dispatch_id) || dispatchKey;
            if (autoRes && (autoRes.status === "accepted" || autoRes.status === "processing")) {
              const maxPolls = 200; // up to ~5 minutes
              for (let pollIdx = 0; pollIdx < maxPolls; pollIdx++) {
                if (st.cancelledPendingIds && st.cancelledPendingIds.has(pendingId)) {
                  try {
                    await api(`/api/v1/elvin/auto-dispatch/${stEnc(dispatchId)}/cancel`, {
                      method: "POST",
                      body: JSON.stringify({ reason: "대표님이 접수 중 작업을 취소했습니다." }),
                    });
                  } catch (_) {}
                  st.cancelledPendingIds.delete(pendingId);
                  await stLoad();
                  return;
                }
                await new Promise((r) => setTimeout(r, 1500));
                try {
                  const polled = await api(`/api/v1/elvin/auto-dispatch/${stEnc(dispatchId)}`);
                  if (polled && polled.status !== "accepted" && polled.status !== "processing") {
                    autoRes = polled;
                    break;
                  }
                } catch (_) {
                  // Transient mobile/network sleep while polling GET is safe to retry.
                }
              }
            }
            if (st.cancelledPendingIds && st.cancelledPendingIds.has(pendingId)) {
              st.cancelledPendingIds.delete(pendingId);
              try {
                await api(`/api/v1/elvin/auto-dispatch/${stEnc(dispatchId)}/cancel`, {
                  method: "POST",
                  body: JSON.stringify({ reason: "대표님이 접수 중 작업을 취소했습니다." }),
                });
              } catch (_) {}
              const cancelTargets = [];
              if (autoRes && autoRes.master_task_id) cancelTargets.push(autoRes.master_task_id);
              else cancelTargets.push(...((autoRes && autoRes.tasks) || []).map((t) => t && t.id).filter(Boolean));
              for (const cid of cancelTargets) {
                try {
                  await api(`/api/v1/tasks/${stEnc(cid)}/cancel`, {
                    method: "POST",
                    body: JSON.stringify({ reason: "대표님이 접수 중 작업을 취소했습니다." }),
                  });
                  st.acked.add(cid);
                  await stSaveAcked(cid, true);
                } catch (_) {}
              }
              if (cancelTargets.length) await stLoad();
              return;
            }
            if (autoRes && autoRes.status === "cancelled") {
              await stLoad();
              return;
            }
            if (autoRes && autoRes.status === "failed") {
              throw new Error(autoRes.error || "엘빈 자동 분류에 실패했습니다.");
            }
            if (autoRes && (autoRes.status === "accepted" || autoRes.status === "processing")) {
              showToast("엘빈이 계속 분류 중입니다. 완료되면 '맡긴 일'에 자동 표시됩니다.");
              await stLoad();
              return;
            }
            if (!autoRes || autoRes.status === "clarify") {
              const msg = (autoRes && (autoRes.question_ko || autoRes.summary_ko))
                || "어느 프로젝트에서 진행할지 프로젝트 이름을 함께 적어 주시거나 드롭다운에서 직접 골라 주세요.";
              st.lastAutoClarify = { text, question: msg };
              showToast("프로젝트 확인 필요. 엘빈의 안내를 확인해 주세요.", true);
              if (st.openEmpId === ST_CHIEF && st.dom.modal && st.dom.modal.open) {
                stRenderAutoClarifyBox(st.dom.modal.querySelector("#stAutoClarify"));
              }
              return;
            }
            showToast(autoRes.summary_ko || `${stName(ST_CHIEF)}이 자동 분류해 접수했습니다.`);
            const createdIdsAll = ((autoRes && autoRes.tasks) || []).map((t) => t && t.id).filter(Boolean);
            const firstCreatedId = (autoRes && autoRes.master_task_id) || createdIdsAll[0];
            if (firstCreatedId) {
              commitPendingAcks();
              stLinkPendingToRealTask(pendingId, firstCreatedId);
            }
            await stLoad();
            if (firstCreatedId && st.openJobId === pendingId) {
              st.openJobId = firstCreatedId;
            }
            if (firstCreatedId && st.activeThreadId === pendingId) {
              const realJob = st.jobs.find((x) => x.id === firstCreatedId);
              st.activeThreadId = (realJob && realJob.threadId) || firstCreatedId;
            }
          } catch (bgErr) {
            if (!(st.cancelledPendingIds && st.cancelledPendingIds.has(pendingId))) {
              showToast(`자동 분류 실패: ${bgErr.message}`, true);
            }
          } finally {
            st.pendingSends = st.pendingSends.filter((p) => p.id !== pendingId);
            st.progressTrack.delete(pendingId);
            stRefresh();
            stRenderPanel(true);
            stSyncModal();
          }
        })();
        return;
      }

      // 특정 프로젝트를 지정한 경우에도 창은 즉시 넘어가고 '맡긴 일'에 바로 카드를 띄운다.
      const pendingProj = st.projects.find((p) => p.id === projectId);
      const pendingId = `pending-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`;
      const pendingThreadId = activeThreadId || pendingId;
      st.pendingSends.unshift({
        id: pendingId,
        threadId: pendingThreadId,
        pending: true,
        demo: false,
        projectId,
        projectName: pendingProj ? pendingProj.name : projectId,
        title,
        description: text,
        employeeId: assignTo || (pendingProj && st.owner[pendingProj.id]) || ST_CHIEF,
        runId: "",
        runState: "",
        runCreatedAt: "",
        taskState: "received",
        createdAt: String(Date.now() * 1000),
        status: "working",
        stuck: false,
        progress: 5,
        step: 0,
        autoStage: "submitting",
        stageLabel: "지시 접수 중",
      });
      stRecordSentOrigin(pendingId, {
        rawPrompt: text,
        fromJobId: fromJob ? fromJob.id : "",
        threadId: pendingThreadId,
        fromWasApproval,
        fromEmpId: openEmpBeforeSend || ST_CHIEF,
        projectId,
      });
      let directNextApproval = { nextRoom: null, count: 0 };
      if (isChatDock) {
        st.chatNewMode = false;
        if (fromWasApproval) {
          directNextApproval = stAdvanceChatToOldestApproval(pendingThreadId);
          if (!directNextApproval.nextRoom) {
            st.activeThreadId = pendingThreadId;
          }
        } else {
          st.activeThreadId = pendingThreadId;
        }
      }
      stRefresh();
      stRenderPanel(true);
      stRenderChatDock(true);
      showToast(
        isChatDock && directNextApproval.nextRoom
          ? `답변을 보냈습니다 · 가장 오래 기다린 확인 대기 방으로 이동했습니다 (남은 ${directNextApproval.count}건)`
          : assignTo === ST_CHIEF
            ? `${stName(ST_CHIEF)}에게 넘겼습니다. '맡긴 일'에서 진행 상황을 바로 보실 수 있습니다.`
            : assignTo
              ? `${stName(assignTo)}에게 맡겼습니다. 끝나면 ${stName(ST_CHIEF)}이 보고합니다.`
              : `${stName(ST_CHIEF)}에게 전달했습니다. 회의 없이 바로 담당 직원에게 넘어갑니다. '맡긴 일'에서 진행 상황을 보실 수 있습니다.`
      );
      const parts = [];
      if (fromJob) {
        if (text) parts.push(`[대표님 답변·추가 지시]\n${text}`);
        const ctx = [`[이전 대화 맥락 · 「${stPlainTitle(fromJob)}」]\n[이전 작업 ID: ${fromJob.id}]`];
        const prevCore = stExtractCoreRequest(fromJob.description);
        if (prevCore) ctx.push(`- 직전 요청 핵심: ${prevCore.slice(0, 500)}`);
        const prevQuestion = String(
          fromJob.stopReason || fromJob.reason || fromJob.councilReason || ""
        ).trim();
        if (prevQuestion) ctx.push(`- 직전 멈춤·회의 질문:\n${prevQuestion.slice(0, 600)}`);
        if (ctx.length > 1) parts.push(ctx.join("\n"));
      } else if (text) {
        parts.push(text);
      }
      if (saved.length) {
        parts.push([`[첨부 ${saved.length}개]`]
          .concat(saved.map((s) => `- ${s.name} : /api/v1/attachments/${s.id}/${encodeURIComponent(s.name)} (PC 저장 위치: ${s.path})`))
          .join("\n"));
      }
      const reqKey =
        window.crypto && typeof window.crypto.randomUUID === "function"
          ? `tk-${window.crypto.randomUUID()}`
          : `tk-${pendingId}`;
      const taskPayload = JSON.stringify({
        title,
        description: parts.join("\n\n"),
        origin: "pwa",
        assign_to: assignTo || null,
        request_hash: reqKey,
        thread_id: activeThreadId || null,
      });
      void (async () => {
        try {
          const createdTask = await api(`/api/v1/projects/${stEnc(projectId)}/tasks`, {
            method: "POST",
            body: taskPayload,
            keepalive: taskPayload.length < 55000,
          });
          if (st.cancelledPendingIds && st.cancelledPendingIds.has(pendingId)) {
            st.cancelledPendingIds.delete(pendingId);
            if (createdTask && createdTask.id) {
              try {
                await api(`/api/v1/tasks/${stEnc(createdTask.id)}/cancel`, {
                  method: "POST",
                  body: JSON.stringify({ reason: "대표님이 접수 중 작업을 취소했습니다." }),
                });
                st.acked.add(createdTask.id);
                await stSaveAcked(createdTask.id, true);
              } catch (_) {}
            }
            await stLoad();
            return;
          }
          if (createdTask && createdTask.id) {
            commitPendingAcks();
            stLinkPendingToRealTask(pendingId, createdTask.id);
          }
          await stLoad();
          if (createdTask && createdTask.id && st.openJobId === pendingId) {
            st.openJobId = createdTask.id;
          }
        } catch (bgErr) {
          if (!(st.cancelledPendingIds && st.cancelledPendingIds.has(pendingId))) {
            showToast(`작업 전달 실패: ${bgErr.message}`, true);
          }
        } finally {
          st.pendingSends = st.pendingSends.filter((p) => p.id !== pendingId);
          st.progressTrack.delete(pendingId);
          stRefresh();
          stRenderPanel(true);
          stSyncModal();
        }
      })();
      return;
    } catch (err) {
      st.elvinChatPending = null;
      if (isDirectChat) stRenderElvinChat(false);
      showToast(err.message, true);
      if (btn) {
        btn.disabled = false;
        btn.textContent = btnText;
      }
    } finally {
      st.sending = false;
    }
  });

  els.tabs.forEach((tab) => tab.setAttribute("aria-selected", String(tab.dataset.view === state.view)));
  render();
})();
