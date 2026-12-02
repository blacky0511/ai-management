(() => {
  const state = {
    view: "village",
    projectId: "",
    selectedRunId: "",
    eventFilter: "",
    probeResults: null,
    token: localStorage.getItem("v2_api_token") || sessionStorage.getItem("v2_api_token") || "",
    dashboard: null,
  };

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
    projectBar: document.getElementById("projectBar"),
    authDialog: document.getElementById("authDialog"),
    authForm: document.getElementById("authForm"),
    tokenInput: document.getElementById("tokenInput"),
    closeAuthBtn: document.getElementById("closeAuthBtn"),
    tabs: Array.from(document.querySelectorAll(".nav-tab")),
  };

  if ("serviceWorker" in navigator) {
    navigator.serviceWorker.register("/sw.js").catch(() => {});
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
    { id: "fixture", label: "fixture (로컬 테스트)" },
  ];

  const PROVIDER_MODELS = {
    "openai-codex": [
      { id: "gpt-6.2-sol", label: "GPT-6.2 Sol (최신 플래그십)" },
      { id: "gpt-6.2-astra", label: "GPT-6.2 Astra" },
      { id: "gpt-6.1-sol", label: "GPT-6.1 Sol" },
      { id: "gpt-6.1-terra", label: "GPT-6.1 Terra" },
      { id: "gpt-6-sol", label: "GPT-6 Sol" },
      { id: "gpt-6-astra", label: "GPT-6 Astra" },
      { id: "gpt-6-luna", label: "GPT-6 Luna" },
      { id: "gpt-5.6-sol", label: "GPT-5.6 Sol" },
      { id: "gpt-5.6-terra", label: "GPT-5.6 Terra" },
      { id: "gpt-5.6-luna", label: "GPT-5.6 Luna" },
    ],
    "claude-cli": [
      { id: "claude-opus-5-5", label: "Claude Opus 5.5 (최신 플래그십)" },
      { id: "claude-sonnet-5-5", label: "Claude Sonnet 5.5 (최신 밸런스)" },
      { id: "claude-opus-4-6", label: "Claude Opus 4.6" },
      { id: "claude-sonnet-4-6", label: "Claude Sonnet 4.6" },
      { id: "claude-haiku-4-5", label: "Claude Haiku 4.5 (고속)" },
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
    "fixture": [
      { id: "fixture-model", label: "fixture-model (로컬 테스트)" },
    ],
  };

  const AVATAR_MAP = {
    elvin: "/sprites/erwin.png",
    erwin: "/sprites/erwin.png",
    levi: "/sprites/levi.png",
    hange: "/sprites/hange.png",
    jean: "/sprites/jean.png",
    mikasa: "/sprites/mikasa.png",
    eren: "/sprites/eren.png",
    petra: "/sprites/petra.png",
    oluo: "/sprites/oluo.png",
    connie: "/sprites/connie.png",
    eld: "/sprites/eld.png",
    historia: "/sprites/historia.png",
    miche: "/sprites/miche.png",
    sasha: "/sprites/sasha.png",
    moblit: "/sprites/moblit.png",
    armin: "/sprites/armin.png",
    reiner: "/sprites/reiner.png",
    ymir: "/sprites/ymir.png",
  };

  function avatarUrlFor(empId) {
    return AVATAR_MAP[String(empId || "").toLowerCase()] || "/crest.svg";
  }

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

  async function api(path, options = {}) {
    const headers = Object.assign({ "Content-Type": "application/json" }, options.headers || {});
    if (state.token) {
      headers["Authorization"] = `Bearer ${state.token}`;
    }
    const res = await fetch(path, Object.assign({}, options, { headers }));
    if (res.status === 401) {
      els.authDialog.showModal();
      throw new Error("인증 토큰이 필요합니다 (401 Unauthorized)");
    }
    const data = await res.json();
    if (!res.ok) {
      throw new Error(data.error || `HTTP ${res.status}`);
    }
    return data;
  }

  function renderAlerts(blockedRuns) {
    if (!blockedRuns || blockedRuns.length === 0) {
      els.alertHost.innerHTML = "";
      return;
    }
    els.alertHost.innerHTML = `<div class="alert-banner" role="alert">
      <strong>차단 경보 (${blockedRuns.length}건)</strong> —
      ${blockedRuns.map((r) => `${esc(r.id.slice(0, 8))} (${esc(r.employee_id)} · ${esc(r.policy_state)})`).join(", ")}
    </div>`;
  }

  function switchView(nextView) {
    if (nextView !== "village") stUnmount();
    state.view = nextView;
    els.tabs.forEach((t) => t.setAttribute("aria-selected", String(t.dataset.view === nextView)));
    render();
  }

  // ---------- 프로젝트 (등록하기 · 관리하기) ----------
  // 지켜야 할 것·기억해야 할 것·하지 말아야 할 것은 직원(워커)에게 가는 프로젝트 지침서 한 장에 세 칸으로 적는다.
  // 원탁 회의도 보도록 지켜야 할 것+기억해야 할 것은 목표의 '제약', 하지 말아야 할 것은 목표의 '금지'에 같이 넣는다.
  const PJ_SECTIONS = [
    { key: "keep", title: "지켜야 할 것", hint: "예: 기존 로그인 방식은 바꾸지 않는다" },
    { key: "remember", title: "기억해야 할 것", hint: "예: 운영 서버는 매일 새벽 3시에 재시작된다" },
    { key: "avoid", title: "하지 말아야 할 것", hint: "예: 결제 관련 파일은 건드리지 않는다" },
  ];
  const pj = { open: "", cache: {} };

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

  async function renderProjects() {
    const dash = state.dashboard || (await api("/api/v1/dashboard"));
    const projects = dash.projects || [];
    const [emps, assignments] = await Promise.all([
      api("/api/v1/employees").catch(() => []),
      api("/api/v1/assignments").catch(() => []),
    ]);
    const nameOf = {};
    (emps || []).forEach((e) => (nameOf[e.id] = stShortName(e)));
    const owner = {};
    (assignments || []).forEach((a) => {
      if (a.status === "active" && !a.task_id && !owner[a.project_id]) owner[a.project_id] = a.employee_id;
    });

    els.viewHost.innerHTML = `
      <div class="pj-page">
        <article class="card pj-new">
          <div class="row-header">
            <h2>프로젝트 등록하기</h2>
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
            <h2>등록된 프로젝트 관리하기 <small>${projects.length}개</small></h2>
          </div>
          <div class="pj-list">
            ${projects.length ? projects.map((p) => {
              const own = owner[p.id];
              return `<section class="pj-item${pj.open === p.id ? " is-open" : ""}" data-pj="${esc(p.id)}">
                <button class="pj-head" type="button" data-pj-toggle="${esc(p.id)}" aria-expanded="${pj.open === p.id}">
                  <span class="pj-name">${esc(p.name)}</span>
                  <span class="pj-owner">${own ? `담당 ${esc(nameOf[own] || own)}` : `<em>담당 없음</em>`}</span>
                  <span class="pj-path" title="${esc(p.repository_root)}">${esc(p.repository_root)}</span>
                  <span class="pj-caret" aria-hidden="true">›</span>
                </button>
                <div class="pj-body" id="pjBody-${esc(p.id)}" ${pj.open === p.id ? "" : "hidden"}></div>
              </section>`;
            }).join("") : `<p class="card-meta">아직 등록된 프로젝트가 없습니다. 위에서 첫 프로젝트를 등록해 주세요.</p>`}
          </div>
        </article>
      </div>`;
    if (pj.open) await pjOpen(pj.open, true);
  }

  async function pjOpen(projectId, keep) {
    const body = document.getElementById(`pjBody-${projectId}`);
    if (!body) return;
    if (!keep && pj.open === projectId) {
      pj.open = "";
      body.hidden = true;
      body.closest(".pj-item").classList.remove("is-open");
      return;
    }
    document.querySelectorAll(".pj-item.is-open").forEach((el) => {
      if (el.dataset.pj !== projectId) {
        el.classList.remove("is-open");
        const b = el.querySelector(".pj-body");
        if (b) b.hidden = true;
      }
    });
    pj.open = projectId;
    body.hidden = false;
    body.closest(".pj-item").classList.add("is-open");
    body.innerHTML = `<p class="card-meta">불러오는 중...</p>`;
    try {
      const enc = encodeURIComponent(projectId);
      const [summary, worker] = await Promise.all([
        api(`/api/v1/projects/${enc}/summary`),
        api(`/api/v1/projects/${enc}/worker`),
      ]);
      const p = summary.project;
      const g = summary.active_goal || {};
      const guide = (worker.guide && worker.guide.guide_text) || "";
      const parts = pjSplitGuide(guide);
      // 화면에 없던 기존 금지 항목이 저장 때 사라지지 않게, 지침서에 칸이 없으면 목표의 금지 항목을 미리 보여 준다.
      if (!parts.avoid && (g.prohibited_scope || []).length) parts.avoid = g.prohibited_scope.join("\n");
      const max = worker.guide_max_chars || 4000;
      const allowed = (worker.settings && worker.settings.allowed_paths) || [];
      pj.cache[projectId] = { project: p, goal: g, guide, parts };
      body.innerHTML = `
        <form class="pj-form pj-edit" data-pj-form="${esc(projectId)}">
          <div class="pj-grid">
            <div class="form-field">
              <label>프로젝트명</label>
              <input name="name" value="${esc(p.name)}" required>
            </div>
            <div class="form-field">
              <label>경로</label>
              <input name="repository_root" value="${esc(p.repository_root)}" required>
              <small class="card-meta">기준 브랜치: ${esc(p.base_branch)}${allowed.length ? ` · 직원이 고칠 수 있는 곳: ${esc(allowed.join(", "))}` : ""}</small>
            </div>
          </div>
          <div class="form-field">
            <label>프로젝트 목표</label>
            <textarea name="objective" rows="2" required>${esc(g.objective || "")}</textarea>
          </div>
          ${PJ_SECTIONS.map((s) => `<div class="form-field">
            <label>${s.title} <small>한 줄에 하나씩</small></label>
            <textarea name="${s.key}" rows="${s.key === "keep" ? 5 : 3}" placeholder="${esc(s.hint)}">${esc(parts[s.key])}</textarea>
          </div>`).join("")}
          <p class="card-meta pj-note">지켜야 할 것·기억해야 할 것·하지 말아야 할 것은 이 프로젝트 일을 맡는 직원에게 매번 전달되고, 원탁 회의(엘빈·리바이·한지)도 봅니다. 세 칸 합쳐 ${max.toLocaleString()}자까지 · 지금 <b data-pj-count>${pjJoinGuide(parts).length.toLocaleString()}</b>자</p>
          <div class="btn-row">
            <button class="btn btn-brass" type="submit">저장</button>
            <button class="btn" type="button" data-pj-toggle="${esc(projectId)}">닫기</button>
          </div>
        </form>`;
    } catch (err) {
      body.innerHTML = `<p class="card-meta">불러오지 못했습니다: ${esc(err.message)}</p>`;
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
    state.dashboard = await api("/api/v1/dashboard");
    await renderProjects();
  }

  async function renderRoster() {
    const [emps, assignments] = await Promise.all([
      api("/api/v1/employees"),
      api("/api/v1/assignments"),
    ]);
    const projects = (state.dashboard && state.dashboard.projects) || [];
    // 프로젝트 하나의 담당은 한 명: 가장 최근에 맡긴 배정이 담당이다 (목록은 최신 순, 마을 화면과 같은 기준).
    const ownerOf = {};
    assignments.forEach((x) => {
      if (x.status === "active" && !ownerOf[x.project_id]) ownerOf[x.project_id] = x.employee_id;
    });
    const nameOf = {};
    emps.forEach((e) => { nameOf[e.id] = stShortName(e); });
    const availKo = { available: "일할 수 있음", busy: "작업 중", paused: "쉬는 중" };

    els.viewHost.innerHTML = `
        <article class="card roster-card">
          <div class="row-header" style="margin-bottom:0.3rem;">
            <h2>병단 명부 <small>${emps.length}명</small></h2>
            <div class="btn-row">
              <button class="btn btn-sm" type="button" id="toggleAllEmpsBtn">설정 모두 펼치기</button>
              <button class="btn btn-sm" type="button" id="newEmpBtn">＋ 새 직원 등록</button>
              <button class="btn btn-sm btn-brass" type="button" id="seedCouncilLeadsBtn">팀장 3명 등록</button>
            </div>
          </div>
          <p class="card-meta">대원을 누르면 담당 프로젝트를 맡기고, 쓰는 AI와 상태를 바꿀 수 있습니다.</p>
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
                <select id="empReason"><option value="high">깊게</option><option value="xhigh">아주 깊게</option><option value="medium">보통</option><option value="low">가볍게</option><option value="standard">기본</option></select>
              </div>
            </div>
            <div class="form-field"><label for="empCaps">잘하는 일 (쉼표로 구분)</label><input id="empCaps" value="rust,backend,testing"></div>
            <button class="btn btn-brass" type="submit">직원 등록</button>
          </form>
          </div>
          <div class="emp-grid">${emps.map((e) => {
            const isLead = ["elvin", "levi", "hange"].includes(e.id);
            const mine = projects.filter((p) => ownerOf[p.id] === e.id);
            const others = projects.filter((p) => ownerOf[p.id] !== e.id);
            return `<details class="emp-accordion emp-card ${isLead ? "emp-lead" : ""}" ${state.rosterOpen === e.id ? "open" : ""}>
            <summary class="emp-summary">
              ${stAvatar(e.id, 84, 63, "emp-avatar-hd")}
              <div class="emp-summary-info">
                <div class="emp-summary-title">
                  ${isLead ? `<span class="badge badge-warn">★ 원탁 팀장</span>` : ""}
                  <span>${esc(e.display_name)}</span>
                </div>
                <div class="emp-summary-line">쓰는 AI: ${esc(stAiName(e.default_provider, e.default_model_id))}</div>
                <div class="emp-summary-line">담당: ${esc(mine.map((p) => p.name).join(", ") || "아직 없음")}</div>
                <div class="emp-summary-line">지금 하는 일 <b>${e.active_run_count}건</b> · 지금까지 ${e.total_run_count}건</div>
              </div>
              <div class="emp-summary-right">
                <span class="st-chip st-chip-${e.availability === "available" ? "done" : e.availability === "busy" ? "need" : "wait"}">${esc(availKo[e.availability] || e.availability)}</span>
                <span class="emp-chevron">▼</span>
              </div>
            </summary>
            <div class="emp-body">
              <section class="emp-sec">
                <h4>담당 프로젝트</h4>
                <p class="emp-proj-now">${mine.length ? mine.map((p) => `<span class="st-chip st-chip-info">${esc(p.name)}</span>`).join(" ") : "아직 맡은 프로젝트가 없습니다."}</p>
                ${others.length ? `<form class="emp-assign-form form-row" data-emp-id="${esc(e.id)}" style="align-items:end;">
                  <div class="form-field">
                    <label>맡길 프로젝트</label>
                    <select name="project_id">${others.map((p) => `<option value="${esc(p.id)}">${esc(p.name)} — ${ownerOf[p.id] ? `지금 담당: ${esc(nameOf[ownerOf[p.id]] || ownerOf[p.id])}` : "담당 없음"}</option>`).join("")}</select>
                  </div>
                  <button class="btn btn-sm btn-brass" type="submit">이 대원에게 맡기기</button>
                </form>
                <p class="card-meta">프로젝트 하나의 담당은 한 명입니다. 맡기면 그 프로젝트의 담당이 이 대원으로 바뀝니다.</p>` : ""}
              </section>
              <section class="emp-sec">
                <h4>쓰는 AI · 상태</h4>
                <p class="card-meta" style="margin:0 0 0.45rem;">잘하는 일: ${esc((e.capabilities || []).join(", ") || "-")}</p>
              <form class="emp-update-form form-row" data-emp-id="${esc(e.id)}" style="align-items:end;">
                <div class="form-field">
                  <label>AI 회사</label>
                  <select name="default_provider" class="js-provider-select">${providerOptionsHtml(e.default_provider)}</select>
                </div>
                <div class="form-field">
                  <label>AI 모델</label>
                  <select name="default_model_id" class="js-model-select">${modelOptionsHtml(e.default_provider, e.default_model_id)}</select>
                  <input name="custom_model_id" class="custom-model-input" placeholder="직접 모델 ID 입력" style="display:none;">
                </div>
                <div class="form-field"><label>생각 깊이</label>
                  <select name="default_reasoning_effort">
                    <option value="xhigh" ${e.default_reasoning_effort === "xhigh" ? "selected" : ""}>아주 깊게</option>
                    <option value="high" ${e.default_reasoning_effort === "high" ? "selected" : ""}>깊게</option>
                    <option value="medium" ${e.default_reasoning_effort === "medium" ? "selected" : ""}>보통</option>
                    <option value="low" ${e.default_reasoning_effort === "low" ? "selected" : ""}>가볍게</option>
                    <option value="standard" ${e.default_reasoning_effort === "standard" ? "selected" : ""}>기본</option>
                  </select>
                </div>
                <div class="form-field"><label>상태</label>
                  <select name="availability">
                    <option value="available" ${e.availability === "available" ? "selected" : ""}>일할 수 있음</option>
                    <option value="busy" ${e.availability === "busy" ? "selected" : ""}>작업 중</option>
                    <option value="paused" ${e.availability === "paused" ? "selected" : ""}>쉬는 중</option>
                  </select>
                </div>
                <button class="btn btn-sm btn-brass" type="submit">변경 저장</button>
              </form>
              </section>
            </div>
          </details>`;
          }).join("")}</div>
        </article>
    `;
  }

  async function renderRuns() {
    if (!state.projectId) {
      els.viewHost.innerHTML = `<article class="card"><p>먼저 프로젝트를 선택하세요.</p></article>`;
      return;
    }
    const [summary, emps, queue, allHandovers] = await Promise.all([
      api(`/api/v1/projects/${encodeURIComponent(state.projectId)}/summary`),
      api("/api/v1/employees"),
      api("/api/v1/merge-queue"),
      api("/api/v1/handovers").catch(() => []),
    ]);
    const handovers = allHandovers.filter((h) => h.project_id === state.projectId);
    const runs = summary.runs || [];
    const tasks = summary.tasks || [];
    if (!state.selectedRunId && runs.length > 0) {
      state.selectedRunId = runs[0].id;
    }
    const detail = state.selectedRunId && runs.some((r) => r.id === state.selectedRunId)
      ? await api(`/api/v1/runs/${encodeURIComponent(state.selectedRunId)}`)
      : null;

    els.viewHost.innerHTML = `
      <div class="grid">
        <article class="card">
          <div class="row-header">
            <h2>작전 Run 생성 & 만료 복구</h2>
            <button class="btn btn-sm" type="button" id="reapLeasesBtn">만료 Lease 회수</button>
          </div>
          ${tasks.length && emps.length ? `<form id="createRunForm">
            <div class="form-row">
              <div class="form-field">
                <label for="runTask">업무 (Task)</label>
                <select id="runTask">${tasks.map((t) => `<option value="${esc(t.id)}">${esc(t.title)}</option>`).join("")}</select>
              </div>
              <div class="form-field">
                <label for="runEmp">수행 직원</label>
                <select id="runEmp">${emps.map((e) => `<option value="${esc(e.id)}">${esc(e.display_name)} (${esc(e.id)})</option>`).join("")}</select>
              </div>
            </div>
            <div class="form-row">
              <div class="form-field"><label for="runModelOv">Run 전용 Model Override (선택)</label><input id="runModelOv" placeholder="비우면 배정/직원 기본값 스냅샷"></div>
              <div class="form-field"><label for="runReasonOv">Reasoning Override (선택)</label><input id="runReasonOv" placeholder="예: high"></div>
            </div>
            <button class="btn btn-brass" type="submit">새 Run 생성 (모델 스냅샷 고정)</button>
          </form>` : `<p class="card-meta">Task와 직원이 모두 필요합니다.</p>`}

          <hr style="border:0;border-top:1px solid rgba(90,62,40,0.25);margin:0.8rem 0;">
          <h3>프로젝트 Run 목록 (${runs.length})</h3>
          <div class="list">${runs.map((r) => `<div class="row-item" style="${r.id === state.selectedRunId ? "border:2px solid #1d3b2c;" : ""}">
            <div class="row-header">
              <strong>${esc(r.id.slice(0, 8))} · ${esc(r.employee_id)}</strong>
              <div class="btn-row">${badge(r.state)}${badge(r.policy_state)}</div>
            </div>
            <p class="mono">${esc(r.resolved_provider)}/${esc(r.resolved_model_id)} (${esc(r.resolved_reasoning_effort)})${r.parent_run_id ? ` · parent=${esc(r.parent_run_id.slice(0, 8))}` : ""}</p>
            <button class="btn btn-sm" type="button" data-select-run="${esc(r.id)}">상세·산출물·검수 열기</button>
          </div>`).join("") || "<p>Run이 없습니다.</p>"}</div>
        </article>

        <article class="card">
          <h2>Merge Queue (사람 병합 게이트 · ${queue.length})</h2>
          <p class="card-meta">main 자동 병합은 영구 차단됩니다. 검수 통과 → 사람 승인 → 수동 병합 커밋 기록 순서를 강제합니다.</p>
          <div class="list">${queue.length ? queue.map((q) => `<div class="row-item">
            <div class="row-header"><strong>${esc(q.branch_name)} → ${esc(q.base_branch)}</strong>${badge(q.status)}</div>
            <p class="mono">run=${esc(q.run_id.slice(0, 8))} · diff=${esc(q.diff_hash.slice(0, 14))} · approved_by=${esc(q.approved_by || "-")}</p>
            ${q.status === "queued" ? `<button class="btn btn-sm btn-brass" data-approve-mq="${esc(q.id)}">1단계: 사람 병합 승인</button>` : ""}
            ${q.status === "approved_for_human_merge" ? `<form class="record-merged-form form-row" data-mq-id="${esc(q.id)}" style="margin-top:0.4rem;align-items:end;">
              <div class="form-field"><label>병합 커밋 해시</label><input name="merge_commit" required placeholder="예: 9f3c2a1"></div>
              <button class="btn btn-sm" type="submit">2단계: 병합 완료 기록</button>
            </form>` : ""}
            ${q.merge_commit ? `<p class="mono">merged_commit=${esc(q.merge_commit)} (${esc(q.merged_by || "")})</p>` : ""}
          </div>`).join("") : "<p>병합 대기열이 비어 있습니다.</p>"}</div>
        </article>
      </div>

      ${detail ? `<article class="card" style="margin-top:1rem;">
        <div class="row-header">
          <h2>Run 상세 · ${esc(detail.run.id)}</h2>
          <div class="btn-row">
            ${badge(detail.run.state)}
            <button class="btn btn-sm" type="button" data-lease-run="${esc(detail.run.id)}">Lease 획득 (300s)</button>
            ${detail.run.state === "ready_for_human_merge" && !detail.merge_queue_item ? `<button class="btn btn-sm btn-brass" type="button" data-enqueue-mq="${esc(detail.run.id)}">Merge Queue 등록</button>` : ""}
            ${["failed", "blocked"].includes(detail.run.state) ? `<button class="btn btn-sm btn-danger" type="button" data-recover-run="${esc(detail.run.id)}">자식 Run으로 복구</button>` : ""}
          </div>
        </div>
        <p class="mono">직원=${esc(detail.run.employee_id)} · 모델스냅샷=${esc(detail.run.resolved_provider)}/${esc(detail.run.resolved_model_id)} · Lease=${detail.lease ? `${esc(detail.lease.status)} (${esc(detail.lease.holder_id)})` : "없음"}</p>

        <div class="grid" style="margin-top:0.75rem;">
          <div>
            <h3>산출물 (Artifacts · ${detail.artifacts.length})</h3>
            <form id="createArtifactForm" data-run-id="${esc(detail.run.id)}" style="margin-bottom:0.6rem;">
              <div class="form-field"><label>변경 요약</label><input name="summary" required value="기능 구현 및 테스트 통과"></div>
              <div class="form-row">
                <div class="form-field"><label>테스트 명령</label><input name="test_command" value="cargo test --locked"></div>
                <div class="form-field"><label>Exit Code</label><input name="test_exit_code" type="number" value="0"></div>
              </div>
              <button class="btn btn-sm" type="submit">산출물 제출</button>
            </form>
            <div class="list">${detail.artifacts.map((a) => `<div class="row-item">
              <div class="row-header"><strong>${esc(a.id.slice(0, 8))}</strong>${badge(a.test_exit_code === 0 ? "pass" : "failed")}</div>
              <p class="mono">diff=${esc(a.diff_hash.slice(0, 14))} · cmd=${esc(a.test_command)}</p>
            </div>`).join("")}</div>
          </div>

          <div>
            <h3>검수 (Reviews · ${detail.reviews.length})</h3>
            ${detail.artifacts.length ? `<form id="createReviewForm" data-run-id="${esc(detail.run.id)}" style="margin-bottom:0.6rem;">
              <div class="form-row">
                <div class="form-field">
                  <label>검수 대상 Artifact</label>
                  <select name="artifact_id">${detail.artifacts.map((a) => `<option value="${esc(a.id)}">${esc(a.id.slice(0, 8))} (${esc(a.diff_hash.slice(0, 10))})</option>`).join("")}</select>
                </div>
                <div class="form-field">
                  <label>판정</label>
                  <select name="verdict"><option value="pass">pass (사람 병합 대기)</option><option value="fail">fail (반려)</option></select>
                </div>
                <div class="form-field"><label>검수자</label><input name="reviewer" value="levi"></div>
              </div>
              <button class="btn btn-sm btn-brass" type="submit">검수 판정 기록</button>
            </form>` : `<p class="card-meta">먼저 산출물을 제출하면 검수 판정을 남길 수 있습니다.</p>`}
            <div class="list">${detail.reviews.map((rv) => `<div class="row-item">
              <div class="row-header"><strong>${esc(rv.reviewer)}</strong>${badge(rv.verdict)}</div>
              <p class="mono">checked_hash=${esc(rv.checked_artifact_hash.slice(0, 16))}</p>
            </div>`).join("")}</div>
          </div>
        </div>
      </article>` : ""}
      <article class="card" style="margin-top:1rem;">
        <h2>인수인계 <small>${handovers.length}건</small></h2>
        <p class="card-meta">한 대원이 하던 작업을 다른 대원에게 넘길 때 씁니다 (막혔거나 AI를 바꿔서 다시 시킬 때). 지금까지의 결과물·남은 일·다음 확인 명령을 묶어 넘기고, 받는 쪽이 수락하면 이어서 할 새 작업이 만들어집니다.</p>
          ${runs.length && emps.length ? `<form id="createHandoverForm" style="margin-bottom:0.8rem;">
            <div class="form-row">
              <div class="form-field">
                <label for="hoRun">넘길 작업</label>
                <select id="hoRun">${runs.map((r) => `<option value="${esc(r.id)}">${esc(r.id.slice(0, 8))} · ${esc(r.employee_id)} (${esc(r.state)})</option>`).join("")}</select>
              </div>
              <div class="form-field">
                <label for="hoTo">넘겨받을 대원</label>
                <select id="hoTo">${emps.map((e) => `<option value="${esc(e.id)}">${esc(e.display_name)} (${esc(e.id)})</option>`).join("")}</select>
              </div>
            </div>
            <div class="form-row">
              <div class="form-field"><label for="hoPending">남은 일 (쉼표로 구분)</label><input id="hoPending" value="남은 테스트 보강"></div>
              <div class="form-field"><label for="hoNext">다음에 돌릴 확인 명령</label><input id="hoNext" value="cargo test --locked"></div>
            </div>
            <button class="btn" type="submit">인수인계 보내기</button>
          </form>` : `<p class="card-meta">이 프로젝트에 작업 기록이 생기면 인수인계를 보낼 수 있습니다.</p>`}
          <div class="list">${handovers.length ? handovers.map((h) => `<div class="row-item">
            <div class="row-header"><strong>${esc(h.from_employee_id)} → ${esc(h.to_employee_id)}</strong>${badge(h.status)}</div>
            <p class="mono">넘긴 작업 ${esc(h.from_run_id.slice(0, 8))} → 새 작업 ${esc(h.to_run_id ? h.to_run_id.slice(0, 8) : "아직 없음 (수락 전)")}</p>
            ${h.status === "pending_acceptance" ? `<button class="btn btn-sm btn-brass" data-accept-ho="${esc(h.id)}" data-actor="${esc(h.to_employee_id)}">넘겨받기 수락 (새 작업 생성)</button>` : ""}
          </div>`).join("") : "<p class=\"card-meta\">이 프로젝트에는 인수인계 기록이 없습니다.</p>"}</div>
      </article>
    `;
  }

  async function renderLogs() {
    const [events, outbox] = await Promise.all([api("/api/v1/events"), api("/api/v1/telegram/outbox")]);
    const filtered = state.eventFilter
      ? events.filter((e) => `${e.event_type} ${e.aggregate_type} ${e.actor} ${e.aggregate_id}`.toLowerCase().includes(state.eventFilter.toLowerCase()))
      : events;

    els.viewHost.innerHTML = `
      <div class="grid">
        <article class="card">
          <h2>Telegram 명령 게이트웨이 (8종 명령 + 멱등성)</h2>
          <p class="card-meta">지원: /projects, /summary &lt;id&gt;, /goal &lt;id&gt;, /runs &lt;id&gt;, /logs &lt;id&gt;, /assign &lt;proj&gt; &lt;emp&gt;, /handover &lt;run&gt; &lt;emp&gt;, /probe</p>
          <form id="telegramIngestForm">
            <div class="form-row">
              <div class="form-field"><label for="tgText">명령어 *</label><input id="tgText" required value="/summary ${esc(state.projectId || "demo-project")}"></div>
              <div class="form-field"><label for="tgMsgId">Message ID (동일 ID 재전송 시 멱등 차단)</label><input id="tgMsgId" value="pwa-${Date.now()}"></div>
            </div>
            <button class="btn btn-brass" type="submit">명령 수신 & Outbox 생성</button>
          </form>

          <hr style="border:0;border-top:1px solid rgba(90,62,40,0.25);margin:0.8rem 0;">
          <h3>Telegram Outbox 승인·영수증 (${outbox.length})</h3>
          <div class="list">${outbox.map((o) => `<div class="row-item">
            <div class="row-header"><strong>reply_to=${esc(o.reply_to_message_id)}</strong><div class="btn-row">${badge(o.status)}${badge(o.policy_state)}</div></div>
            <pre class="code-box">${esc(o.body_text)}</pre>
            <div class="btn-row" style="margin-top:0.4rem;">
              ${o.status === "pending_approval" ? `<button class="btn btn-sm btn-brass" data-approve-tg="${esc(o.id)}">발송 승인</button>` : ""}
              ${o.status === "approved" ? `<button class="btn btn-sm" data-sent-tg="${esc(o.id)}">발송 영수증 기록</button>` : ""}
            </div>
          </div>`).join("") || "<p>Outbox 항목이 없습니다.</p>"}</div>
        </article>

        <article class="card">
          <div class="row-header">
            <h2>원정 기록 (Append-Only Events · ${filtered.length})</h2>
            <input id="eventFilterInput" placeholder="이벤트/액터 필터" value="${esc(state.eventFilter)}" style="max-width:190px;">
          </div>
          <div class="list" style="max-height:640px;overflow-y:auto;margin-top:0.5rem;">
            ${filtered.map((ev) => `<div class="row-item">
              <div class="row-header"><strong>${esc(ev.event_type)}</strong><span class="card-meta">${esc(ev.actor)}</span></div>
              <p class="mono">${esc(ev.aggregate_type)}:${esc(ev.aggregate_id.slice(0, 14))} · hash=${esc(ev.payload_hash.slice(0, 14))}</p>
              <details><summary>payload</summary><pre class="code-box">${esc(ev.payload_json)}</pre></details>
            </div>`).join("")}
          </div>
        </article>
      </div>
    `;
  }

  async function renderSettings() {
    const [settings, memories] = await Promise.all([api("/api/v1/settings"), api("/api/v1/memory")]);
    els.viewHost.innerHTML = `
      <div class="grid">
        <article class="card">
          <h2>4대 AI 두뇌 상태 (Codex · Claude · Gemini · DeepSeek)</h2>
          <p class="card-meta">기준 거점: <strong>시안 2 (${esc(settings.default_concept || "shiganshina")})</strong> · 팀장·직원별 모델을 병단 명부에서 자유롭게 교체 가능 · 실패 시 fail-closed</p>
          <div class="list">${(settings.provider_catalog || []).map((c) => `<div class="row-item">
            <div class="row-header"><strong>${esc(c.label)} (${esc(c.provider_id)})</strong>${badge(c.readiness?.status || "blocked")}</div>
            <p class="card-meta">${esc(c.readiness?.message || "준비 완료")}</p>
            <p class="mono">추천 모델: ${esc((c.recommended_models || []).join(", "))}</p>
          </div>`).join("")}</div>

          ${(settings.council_leads || []).length ? `<hr style="border:0;border-top:1px solid rgba(90,62,40,0.25);margin:0.8rem 0;">
          <h3>현재 원탁 팀장 배정 모델</h3>
          <div class="list">${settings.council_leads.map((l) => `<div class="row-item">
            <div class="row-header"><strong>${esc(l.display_name)} (${esc(l.id)})</strong><span class="mono">${esc(l.default_provider)} / ${esc(l.default_model_id)}</span></div>
          </div>`).join("")}</div>` : ""}

          <div class="btn-row" style="margin-top:0.75rem;">
            <button class="btn btn-brass" type="button" data-run-probe="all">전체 Probe 실행</button>
            <button class="btn btn-sm" type="button" data-run-probe="codex">Codex Probe</button>
            <button class="btn btn-sm" type="button" data-run-probe="deepseek">DeepSeek Probe</button>
            <button class="btn btn-sm" type="button" data-run-probe="kimi">Kimi Probe</button>
          </div>
          ${state.probeResults ? `<pre class="code-box" style="margin-top:0.65rem;">${esc(JSON.stringify(state.probeResults, null, 2))}</pre>` : ""}
        </article>

        <article class="card">
          <h2>Source-Linked Memory (${memories.length})</h2>
          <form id="memForm" class="form-field">
            <label for="memInput">명시적 기억 등록 (API 키·토큰·비밀번호 자동 차단)</label>
            <div class="form-row">
              <input id="memInput" type="text" placeholder="기억할 확정 규칙 입력" required>
              <select id="memScope" style="max-width:130px;"><option value="global">global</option><option value="project">project</option></select>
            </div>
            <button class="btn btn-brass" type="submit">기억 저장</button>
          </form>
          <div class="list">${memories.map((m) => `<div class="row-item">
            <div class="row-header"><strong>${esc(m.kind)} (${esc(m.scope)})</strong>${badge(m.verification_status)}</div>
            <p>${esc(m.content)}</p>
            ${m.supersedes_memory_id ? `<p class="mono">supersedes=${esc(m.supersedes_memory_id.slice(0, 12))}</p>` : ""}
            ${m.warning ? `<p class="card-meta">⚠ ${esc(m.warning)}</p>` : ""}
            <details>
              <summary>불변 개정 (새 memory_id 발행)</summary>
              <form class="mem-revise-form form-row" data-mem-id="${esc(m.memory_id)}" style="margin-top:0.4rem;">
                <input name="new_content" required value="${esc(m.content)}">
                <button class="btn btn-sm" type="submit">개정 저장</button>
              </form>
            </details>
          </div>`).join("")}</div>
        </article>
      </div>
    `;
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
      // 프로젝트 고르기는 프로젝트 하나를 들여다보는 화면에서만 보인다.
      if (els.projectBar) els.projectBar.hidden = !["runs", "settings"].includes(state.view);

      const mainEl = document.getElementById("appMain");
      if (mainEl) mainEl.classList.toggle("stage-mode", state.view === "village");
      if (mainEl) mainEl.classList.toggle("roster-mode", state.view === "roster");
      document.body.classList.toggle("stage-mode", state.view === "village");

      if (state.view === "village") await renderVillage();
      else if (state.view === "projects") await renderProjects();
      else if (state.view === "roster") await renderRoster();
      else if (state.view === "runs") await renderRuns();
      else if (state.view === "logs") await renderLogs();
      else if (state.view === "settings") await renderSettings();
    } catch (err) {
      els.viewHost.innerHTML = `<article class="card"><h2>오류</h2><p>${esc(err.message)}</p></article>`;
    }
  }

  els.tabs.forEach((tab) => {
    tab.addEventListener("click", () => switchView(tab.dataset.view));
  });
  els.projectSelect.addEventListener("change", () => {
    state.projectId = els.projectSelect.value;
    state.selectedRunId = "";
    render();
  });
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
    els.tokenInput.value = state.token;
    els.authDialog.showModal();
  });
  els.closeAuthBtn.addEventListener("click", () => els.authDialog.close());
  els.authForm.addEventListener("submit", (e) => {
    e.preventDefault();
    state.token = els.tokenInput.value.trim();
    localStorage.setItem("v2_api_token", state.token);
    sessionStorage.setItem("v2_api_token", state.token);
    els.authDialog.close();
    render();
  });

  els.viewHost.addEventListener("input", (e) => {
    const pjForm = e.target.closest && e.target.closest("form[data-pj-form]");
    if (pjForm) {
      const fd = new FormData(pjForm);
      const n = pjJoinGuide({ keep: fd.get("keep"), remember: fd.get("remember"), avoid: fd.get("avoid") }).length;
      const out = pjForm.querySelector("[data-pj-count]");
      if (out) out.textContent = n.toLocaleString();
      return;
    }
    if (e.target.id === "eventFilterInput") {
      state.eventFilter = e.target.value;
      renderLogs();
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
        modelSel.innerHTML = modelOptionsHtml(provider, firstModel, allowEmpty);
      }
      if (customInput) {
        customInput.style.display = "none";
        customInput.value = "";
      }
      return;
    }
    if (e.target.classList.contains("js-model-select")) {
      const field = e.target.closest(".form-field");
      const customInput = field?.querySelector(".custom-model-input");
      if (customInput) {
        const isCustom = e.target.value === "__custom__";
        customInput.style.display = isCustom ? "block" : "none";
        if (isCustom) customInput.focus();
      }
    }
  });

  els.viewHost.addEventListener("click", async (e) => {
    const btn = e.target.closest("button");
    if (!btn) return;
    try {
      if (btn.dataset.pjToggle) {
        await pjOpen(btn.dataset.pjToggle);
        return;
      }
      if (btn.id === "toggleAllEmpsBtn") {
        const cards = Array.from(els.viewHost.querySelectorAll("details.emp-accordion"));
        const anyClosed = cards.some((d) => !d.open);
        cards.forEach((d) => { d.open = anyClosed; });
        btn.textContent = anyClosed ? "설정 모두 접기" : "설정 모두 펼치기";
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
        showToast("팀장 3명(엘빈·리바이·한지) 명부 등록 완료!");
        await renderRoster();
        return;
      }
      if (btn.dataset.selectRun) {
        state.selectedRunId = btn.dataset.selectRun;
        await renderRuns();
        return;
      }
      if (btn.id === "reapLeasesBtn") {
        const rep = await api("/api/v1/recovery/reap-leases", { method: "POST", body: "{}" });
        showToast(`만료 Lease 회수 완료: ${rep.reaped_count}건`);
        await render();
        return;
      }
      if (btn.dataset.leaseRun) {
        await api(`/api/v1/runs/${encodeURIComponent(btn.dataset.leaseRun)}/lease`, {
          method: "POST",
          body: JSON.stringify({ holder_id: "pwa-operator", ttl_seconds: 300 }),
        });
        showToast("Run Lease(300초) 획득 완료!");
        await renderRuns();
        return;
      }
      if (btn.dataset.enqueueMq) {
        await api(`/api/v1/runs/${encodeURIComponent(btn.dataset.enqueueMq)}/enqueue-merge`, {
          method: "POST",
          body: "{}",
        });
        showToast("Merge Queue 등록 완료 (사람 승인 대기)");
        await renderRuns();
        return;
      }
      if (btn.dataset.recoverRun) {
        const rep = await api(`/api/v1/runs/${encodeURIComponent(btn.dataset.recoverRun)}/recover`, {
          method: "POST",
          body: JSON.stringify({ actor: "operator" }),
        });
        state.selectedRunId = rep.new_run.id;
        showToast(`자식 Run(${rep.new_run.id.slice(0, 8)})으로 복구 완료!`);
        await renderRuns();
        return;
      }
      if (btn.dataset.approveMq) {
        await api(`/api/v1/merge-queue/${encodeURIComponent(btn.dataset.approveMq)}/approve`, {
          method: "POST",
          body: JSON.stringify({ actor: "operator" }),
        });
        showToast("사람 병합 승인 완료!");
        await render();
        return;
      }
      if (btn.dataset.acceptHo) {
        await api(`/api/v1/handovers/${encodeURIComponent(btn.dataset.acceptHo)}/accept`, {
          method: "POST",
          body: JSON.stringify({ actor: btn.dataset.actor || "elvin", note: "PWA에서 인수 수락" }),
        });
        showToast("인수인계를 수락했습니다. 새 작업이 만들어졌습니다.");
        await render();
        return;
      }
      if (btn.dataset.approveTg) {
        await api(`/api/v1/telegram/outbox/${encodeURIComponent(btn.dataset.approveTg)}/approve`, {
          method: "POST",
          body: JSON.stringify({ actor: "operator" }),
        });
        showToast("Telegram Outbox 발송 승인 완료!");
        await renderLogs();
        return;
      }
      if (btn.dataset.sentTg) {
        await api(`/api/v1/telegram/outbox/${encodeURIComponent(btn.dataset.sentTg)}/sent`, {
          method: "POST",
          body: JSON.stringify({ receipt_id: `rcpt-${Date.now()}` }),
        });
        showToast("Telegram 발송 영수증 기록 완료!");
        await renderLogs();
        return;
      }
      if (btn.dataset.runProbe) {
        showToast(`Provider Probe(${btn.dataset.runProbe}) 실행 중...`);
        state.probeResults = await api("/api/v1/probe", {
          method: "POST",
          body: JSON.stringify({ only: btn.dataset.runProbe }),
        });
        showToast("Provider Probe 완료!");
        await renderSettings();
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
          pj.open = p.id;
          state.dashboard = await api("/api/v1/dashboard");
          await renderProjects();
        } finally {
          if (btn) btn.disabled = false;
        }
        return;
      }
      if (form.dataset.pjForm) {
        const btn = form.querySelector('button[type="submit"]');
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
        return;
      }
      if (form.classList.contains("emp-assign-form")) {
        const pid = String(new FormData(form).get("project_id") || "");
        if (!pid) return;
        await api(`/api/v1/projects/${encodeURIComponent(pid)}/assignments`, {
          method: "POST",
          body: JSON.stringify({ employee_id: form.dataset.empId, task_id: null, reviewer: "elvin", scope: ["**"] }),
        });
        showToast("프로젝트 담당을 바꿨습니다.");
        state.rosterOpen = form.dataset.empId;
        await renderRoster();
        return;
      }
      if (form.id === "createHandoverForm") {
        await api("/api/v1/handovers", {
          method: "POST",
          body: JSON.stringify({
            from_run_id: document.getElementById("hoRun").value,
            to_employee_id: document.getElementById("hoTo").value,
            pending_items: csvList(document.getElementById("hoPending").value),
            next_command: document.getElementById("hoNext").value.trim(),
          }),
        });
        showToast("인수인계를 보냈습니다. 받는 대원이 수락하면 새 작업이 만들어집니다.");
        await render();
        return;
      }
      if (form.id === "createRunForm") {
        const r = await api(`/api/v1/tasks/${encodeURIComponent(document.getElementById("runTask").value)}/runs`, {
          method: "POST",
          body: JSON.stringify({
            employee_id: document.getElementById("runEmp").value,
            model_override: document.getElementById("runModelOv").value.trim() || null,
            reasoning_override: document.getElementById("runReasonOv").value.trim() || null,
          }),
        });
        state.selectedRunId = r.id;
        showToast(`Run ${r.id.slice(0, 8)} 생성 완료!`);
        await renderRuns();
        return;
      }
      if (form.id === "createArtifactForm") {
        const runId = form.dataset.runId;
        const fd = new FormData(form);
        await api(`/api/v1/runs/${encodeURIComponent(runId)}/artifacts`, {
          method: "POST",
          body: JSON.stringify({
            summary: fd.get("summary"),
            test_command: fd.get("test_command"),
            test_exit_code: Number(fd.get("test_exit_code") || 0),
            test_output: "submitted via PWA",
          }),
        });
        showToast("산출물(Artifact) 제출 완료!");
        await renderRuns();
        return;
      }
      if (form.id === "createReviewForm") {
        const runId = form.dataset.runId;
        const fd = new FormData(form);
        await api(`/api/v1/runs/${encodeURIComponent(runId)}/reviews`, {
          method: "POST",
          body: JSON.stringify({
            artifact_id: fd.get("artifact_id"),
            verdict: fd.get("verdict"),
            reviewer: fd.get("reviewer"),
          }),
        });
        showToast("검수 판정 기록 완료!");
        await renderRuns();
        return;
      }
      if (form.classList.contains("record-merged-form")) {
        const mqId = form.dataset.mqId;
        const fd = new FormData(form);
        await api(`/api/v1/merge-queue/${encodeURIComponent(mqId)}/record-merged`, {
          method: "POST",
          body: JSON.stringify({ merge_commit: fd.get("merge_commit"), actor: "operator" }),
        });
        showToast("사람 수동 병합 완료 기록!");
        await renderRuns();
        return;
      }
      if (form.id === "telegramIngestForm") {
        const rep = await api("/api/v1/telegram/ingest", {
          method: "POST",
          body: JSON.stringify({
            chat_id: "pwa-console",
            message_id: document.getElementById("tgMsgId").value.trim(),
            actor: "operator",
            text: document.getElementById("tgText").value.trim(),
          }),
        });
        showToast(rep.deduplicated ? "중복 메시지 멱등 차단됨!" : "Telegram 명령 접수 및 Outbox 생성 완료!");
        await renderLogs();
        return;
      }
      if (form.id === "memForm") {
        const res = await api("/api/v1/memory/remember", {
          method: "POST",
          body: JSON.stringify({
            content: document.getElementById("memInput").value.trim(),
            scope: document.getElementById("memScope").value,
            project_id: document.getElementById("memScope").value === "project" ? state.projectId : null,
            actor: "operator",
          }),
        });
        if (!res.saved && res.warning) {
          showToast(`비밀값 차단: ${res.warning}`, true);
        } else {
          showToast("Source-Linked Memory 저장 완료!");
        }
        await renderSettings();
        return;
      }
      if (form.classList.contains("mem-revise-form")) {
        const memId = form.dataset.memId;
        const fd = new FormData(form);
        await api(`/api/v1/memory/${encodeURIComponent(memId)}/revise`, {
          method: "POST",
          body: JSON.stringify({
            new_content: fd.get("new_content"),
            actor: "operator",
            verification_status: "confirmed",
          }),
        });
        showToast("기억 불변 개정 완료!");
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
  const ST_POLL_MS = 6000;
  const ST_RUN_WORKING = ["queued", "running"];
  const ST_RUN_DONE = ["ready_for_human_merge", "merged", "completed"];
  const ST_ACK_KEY = "v2_stage_acked_jobs";
  // 마을 길 지도 (배경 bg-village.webp 기준, 단위 %). 0번이 원정 출정 게이트.
  const ST_NODES = [
    { x: 48.3, y: 30.5 }, // 0 게이트
    { x: 48.3, y: 44 }, // 1 게이트 앞길
    { x: 48.3, y: 53 }, // 2 광장 북
    { x: 48.2, y: 63.5, plaza: true }, // 3 광장
    { x: 33.5, y: 64 }, // 4 광장 서
    { x: 63, y: 64 }, // 5 광장 동
    { x: 48.3, y: 72.5 }, // 6 광장 남
    { x: 26.5, y: 46 }, // 7 원정 계획 텐트 앞
    { x: 73.5, y: 46.5 }, // 8 지휘 본부 앞
    { x: 28, y: 72 }, // 9 문서 정리 텐트 앞
    { x: 29.5, y: 88 }, // 10 보급 텐트 앞
    { x: 69.5, y: 71.5 }, // 11 실험실 앞
    { x: 66.5, y: 88.5 }, // 12 기억 저장 앞
    { x: 72.5, y: 58 }, // 13 코드 개발 텐트 앞
    { x: 26.5, y: 58 }, // 14 리서치 텐트 앞
  ];
  // 광장 한가운데(3번, 꽃밭)는 지나가지 않고 둘레로 돈다.
  const ST_LINKS = [[0, 1], [1, 2], [2, 4], [2, 5], [4, 6], [5, 6], [4, 7], [5, 8], [4, 14], [14, 7], [4, 9], [9, 10], [5, 13], [13, 8], [5, 11], [11, 12]];
  // 대원마다 정해진 자기 자리. 평소에는 여기 머물고, 가끔 산책만 다녀온다. n = 가까운 길 지점.
  // 움직임 규칙(자기 자리·한두 걸음 옮기기·산책·마주치면 인사)은 agent-village 의 주민 움직임을 옮긴 것이다.
  //   https://github.com/kangCCCC/agent-village (MIT License, Copyright (c) 2026 강C)
  // 위아래 줄이 겹쳐 이름표를 가리지 않게 좌우로 엇갈려 놓았다.
  // 대원별 자리. 마을 전체에 넓게 흩어 놓고, 몇 명씩은 모여 있게 했다 (대표 요청 2026-12-02).
  const ST_HOME_BY_ID = {
    levi: { x: 37.5, y: 58.5, n: 4 }, // 광장 북서
    jean: { x: 42.5, y: 53, n: 2 }, // 게시판 앞
    eld: { x: 34, y: 49.5, n: 7 }, // 왼쪽 위 텐트 앞
    petra: { x: 27.5, y: 62, n: 14 }, // 망원경 옆
    oluo: { x: 33.5, y: 65.5, n: 4 }, // 광장 서쪽
    miche: { x: 60.5, y: 43.5, n: 1 }, // 게이트 오른쪽 풀밭 (울타리를 피해서)
    eren: { x: 64, y: 52.5, n: 5 }, // 에렌·미카사·아르민: 본부 앞 풀밭에 모여 있다
    mikasa: { x: 68, y: 54, n: 13 },
    armin: { x: 72, y: 52.5, n: 13 },
    ymir: { x: 75.5, y: 44, n: 8 }, // 유미르·히스토리아: 본부 계단 앞
    historia: { x: 79.5, y: 44.5, n: 8 },
    hange: { x: 67.5, y: 70.5, n: 11 }, // 한지·모블릿: 오른쪽 아래 텐트 앞
    moblit: { x: 63.5, y: 72.5, n: 5 },
    sasha: { x: 65.5, y: 88.5, n: 12 }, // 사샤·코니: 연못 오른쪽
    connie: { x: 69.5, y: 90, n: 12 },
    annie: { x: 23.5, y: 88, n: 10 }, // 애니·라이너·베르톨트: 왼쪽 아래 길목
    reiner: { x: 27, y: 90, n: 10 },
    bertholdt: { x: 30.5, y: 87.5, n: 10 },
  };
  // 위 목록에 없는 직원이 생기면 차례로 쓰는 빈자리
  const ST_HOMES = [
    { x: 48.3, y: 46, n: 1 }, // 게이트 길
    { x: 39, y: 70.5, n: 4 }, // 광장 남서
    { x: 57.5, y: 70.5, n: 5 }, // 광장 남동
    { x: 48.3, y: 75, n: 6 }, // 광장 남쪽 계단 아래
    { x: 30, y: 76, n: 9 },
    { x: 61, y: 45, n: 1 },
    { x: 73, y: 61, n: 13 },
    { x: 70, y: 79, n: 11 },
  ];
  const ST_GATE = ST_NODES[0];
  const ST_CHIEF = "elvin"; // 지시를 전하고 보고를 받는 총괄
  // 마을에 세우지 않는 직원: 시험용 미배정 직원 (대표 지시 2026-12-02). 원장과 상태창의 작업 기록에는 그대로 남는다.
  const ST_HIDDEN = new Set(["unassigned-dev"]);
  const ST_POST = { x: 57.5, y: 57.5, n: 2 }; // 총괄의 자리: 광장 북동쪽 포장길
  // 화면에 꼭 보여야 하는 범위(배경 그림 기준 %): 대원이 서는 곳과 게이트. 이 범위가 화면에 꽉 차게 확대한다.
  const ST_FOCUS = { x0: 15, x1: 85, y0: 20, y1: 97 };
  const ST_CELL = { w: 320, h: 240 };
  // 캐릭터 아틀라스 가로 칸 순서 (ops/build-cast-atlas.py 의 POSES 와 같아야 한다)
  const ST_POSES = ["idle", "walkA", "walkB", "raise", "sleep", "cheer", "fly", "slash"];
  // 새 그림(평상복 + 입체기동)이 준비된 대원. 아틀라스 줄 순서와 같다. ops/build-cast-atlas.py 가 갱신한다.
  // CAST-ATLAS:BEGIN (자동 생성 구간 — 직접 고치지 말 것)
  const ST_CAST = ["annie", "armin", "bertholdt", "connie", "eld", "elvin", "eren", "hange", "historia", "jean", "levi", "miche", "mikasa", "moblit", "oluo", "petra", "reiner", "sasha", "ymir"];
  const ST_CAST_POSES = {
    "annie": ["idle", "walkA", "walkB", "raise", "sleep", "cheer", "fly", "slash"],
    "armin": ["idle", "walkA", "walkB", "raise", "sleep", "cheer", "fly", "slash"],
    "bertholdt": ["idle", "walkA", "walkB", "raise", "sleep", "cheer", "fly", "slash"],
    "connie": ["idle", "walkA", "walkB", "raise", "sleep", "cheer", "fly", "slash"],
    "eld": ["idle", "walkA", "walkB", "raise", "sleep", "cheer", "fly", "slash"],
    "elvin": ["idle", "walkA", "walkB", "raise", "sleep", "cheer", "fly", "slash"],
    "eren": ["idle", "walkA", "walkB", "raise", "sleep", "cheer", "fly", "slash"],
    "hange": ["idle", "walkA", "walkB", "raise", "sleep", "cheer", "fly", "slash"],
    "historia": ["idle", "walkA", "walkB", "raise", "sleep", "cheer", "fly", "slash"],
    "jean": ["idle", "walkA", "walkB", "raise", "sleep", "cheer", "fly", "slash"],
    "levi": ["idle", "walkA", "walkB", "raise", "sleep", "cheer", "fly", "slash"],
    "miche": ["idle", "walkA", "walkB", "raise", "sleep", "cheer", "fly", "slash"],
    "mikasa": ["idle", "walkA", "walkB", "raise", "sleep", "cheer", "fly", "slash"],
    "moblit": ["idle", "walkA", "walkB", "raise", "sleep", "cheer", "fly", "slash"],
    "oluo": ["idle", "walkA", "walkB", "raise", "sleep", "cheer", "fly", "slash"],
    "petra": ["idle", "walkA", "walkB", "raise", "sleep", "cheer", "fly", "slash"],
    "reiner": ["idle", "walkA", "walkB", "raise", "sleep", "cheer", "fly", "slash"],
    "sasha": ["idle", "walkA", "walkB", "raise", "sleep", "cheer", "fly", "slash"],
    "ymir": ["idle", "walkA", "walkB", "raise", "sleep", "cheer", "fly", "slash"],
  };
  // CAST-ATLAS:END
  // 거인 그림 수(titans.webp 가로 칸 수). 0이면 임시 실루엣을 쓴다.
  // TITAN-ATLAS:BEGIN (자동 생성 구간 — 직접 고치지 말 것)
  const ST_TITAN_COUNT = 14;
  // TITAN-ATLAS:END
  const ST_REDUCED =!!(window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches);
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
    openJobId: "",
    openEmpId: "",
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
    panelHidden: localStorage.getItem("v2_stage_panel_hidden") === "1", // 상태창을 접어 두었는지
    demo: new URLSearchParams(location.search).has("demo"),
    demoJobs: [],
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
  // 길 지도 위의 한 지점(약간 흩뿌림). 광장은 타원 안 아무 곳.
  function stNodePoint(n, spread) {
    const node = ST_NODES[n];
    if (node.plaza && spread) {
      const ang = stRand(0, 6.283);
      const r = Math.sqrt(Math.random());
      return { x: node.x + Math.cos(ang) * r * 14, y: node.y + Math.sin(ang) * r * 8.5, n };
    }
    const k = spread ? 1 : 0.35;
    return { x: node.x + stRand(-1.8, 1.8) * k, y: node.y + stRand(-1.5, 1.5) * k, n };
  }

  // 길을 따라 from → to 로 가는 노드 순서 (너비 우선 탐색).
  function stNodePath(from, to) {
    if (from === to) return [from];
    const prev = new Map([[from, -1]]);
    const queue = [from];
    while (queue.length) {
      const cur = queue.shift();
      if (cur === to) break;
      ST_LINKS.forEach(([a, b]) => {
        const next = a === cur ? b : b === cur ? a : -1;
        if (next >= 0 && !prev.has(next)) {
          prev.set(next, cur);
          queue.push(next);
        }
      });
    }
    if (!prev.has(to)) return [from, to];
    const out = [];
    for (let cur = to; cur !== -1; cur = prev.get(cur)) out.unshift(cur);
    return out;
  }

  // 산책 갈 곳: 광장 둘레(가운데 꽃밭은 피한다) 또는 게이트 앞길.
  function stStrollPoint() {
    if (Math.random() < 0.65) {
      const ang = stRand(0, 6.283);
      const r = stRand(0.8, 0.94);
      const p = { x: 48.1 + Math.cos(ang) * 15 * r, y: 63.8 + Math.sin(ang) * 9.6 * r, n: 2 };
      let best = 1e9;
      [2, 4, 5, 6].forEach((k) => {
        const d = Math.hypot((ST_NODES[k].x - p.x) * 16, (ST_NODES[k].y - p.y) * 9);
        if (d < best) {
          best = d;
          p.n = k;
        }
      });
      return p;
    }
    return { x: 48.3 + stRand(-1.4, 1.4), y: stRand(43.5, 50), n: 1 };
  }

  function stAssignHome(a) {
    if (a.id === ST_CHIEF) {
      a.home = { x: ST_POST.x, y: ST_POST.y, n: ST_POST.n, slot: -1 };
      return;
    }
    const own = ST_HOME_BY_ID[String(a.id).toLowerCase()];
    if (own) {
      a.home = { x: own.x, y: own.y, n: own.n, slot: -1 };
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
  }

  // 마주치면 인사: 쉬는 대원 둘이 가까워지면 서로 마주 보고 손을 든다 (같은 짝은 1분에 한 번).
  function stCanGreet(a) {
    // 지시·보고하러 가는 중(hurry)이거나 보고를 기다리는 중(expectT)에는 인사하느라 멈추지 않는다.
    return a.loc === "village" && !a.leaving && !a.hurry && !a.job && !a.task && !a.flagJob && !a.rest && a.hold <= 0 && a.expectT <= 0 && a.greetT <= 0 && a.cheerT <= 0 && a.sayT <= 0;
  }

  function stTryGreet(a) {
    if (a.trip && a.trip.phase === "go") return; // 산책 나가는 길에는 그냥 지나간다
    for (const o of st.actors.values()) {
      if (o === a || !stCanGreet(o)) continue;
      if (Math.hypot((o.x - a.x) * 16, (o.y - a.y) * 9) > 50) continue;
      const key = a.id < o.id ? `${a.id}|${o.id}` : `${o.id}|${a.id}`;
      if (st.clock - (st.greeted.get(key) || -1e9) < 60) continue;
      st.greeted.set(key, st.clock);
      a.greetT = 1.9;
      o.greetT = 1.9;
      a.face = o.x < a.x ? -1 : 1;
      o.face = a.x < o.x ? -1 : 1;
      return;
    }
  }

  // 지금 위치에서 목적지(노드 번호 또는 흩뿌린 지점)까지 길을 따라 가는 경로.
  function stWalkTo(a, dest, exact) {
    const first = a.path.length ? a.path[0] : null;
    const startNode = first ? first.n : a.at;
    const nodes = stNodePath(startNode, dest.n);
    const pts = nodes.slice(1, -1).map((n) => stNodePoint(n, false));
    if (nodes.length > 1 || !first || exact) pts.push(dest);
    a.path = first ? [first].concat(pts) : pts;
    a.mode = "walk";
  }

  function stAvatar(empId, h, w, cls) {
    const row = ST_CAST.indexOf(String(empId || "").toLowerCase());
    if (row < 0) return `<img class="${cls}" src="${esc(stSprite(empId))}" alt="">`;
    const k = h / ST_CELL.h;
    const offX = -((ST_CELL.w * k - w) / 2);
    return `<span class="${cls} hd" style="width:${w}px;height:${h}px;background-size:${(ST_CELL.w * ST_POSES.length * k).toFixed(1)}px ${(ST_CELL.h * ST_CAST.length * k).toFixed(1)}px;background-position:${offX.toFixed(1)}px ${(-h * row).toFixed(1)}px"></span>`;
  }

  function stShortName(emp) {
    return String((emp && (emp.display_name || emp.id)) || "대원").split(/[\s(]/)[0];
  }
  function stSprite(empId) {
    return AVATAR_MAP[String(empId || "").toLowerCase()] || "/crest.svg"; // 그림이 없는 직원은 문장으로 표시
  }
  function stEmp(empId) {
    return st.employees.find((e) => e.id === empId) || null;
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
  function stSaveAcked() {
    try {
      localStorage.setItem(ST_ACK_KEY, JSON.stringify(Array.from(st.acked).slice(-500)));
    } catch (_) {}
  }

  function stMakeJob(project, task, run, ownerId) {
    const job = {
      id: task.id,
      demo: false,
      projectId: project.id,
      projectName: project.name,
      title: task.title || "(제목 없음)",
      description: task.description || "",
      employeeId: (run && run.employee_id) || ownerId || "",
      runId: run ? run.id : "",
      runState: run ? run.state : "",
      taskState: task.state,
      createdAt: task.created_at,
      status: "waiting",
      stuck: false,
      progress: 0,
      step: 0,
      stageLabel: "출격 대기",
    };
    if (run && ST_RUN_WORKING.includes(run.state)) {
      job.status = "working";
      job.step = 2;
      job.progress = run.state === "queued" ? 15 : 55;
      job.stageLabel = run.state === "queued" ? "출격 준비" : "거인 대응 중";
    } else if (run && ST_RUN_DONE.includes(run.state)) {
      job.status = "done";
      job.step = 4;
      job.progress = 100;
      job.stageLabel = run.state === "ready_for_human_merge" ? "완료 · 병합 승인 대기" : "완료";
    } else if (run) {
      job.stuck = true;
      job.step = 2;
      job.stageLabel = `막힘 · 실행 ${run.state}`;
    } else if (task.state === "blocked" || task.policy_state === "blocked") {
      job.stuck = true;
      job.step = 1;
      job.stageLabel = "막힘 · 원탁 회의에서 차단";
    }
    return job;
  }

  // ---------- 자동 진행 (엘빈에게 맡긴 일: 회의 → 직원에게 넘김 → 작업 → 자동 합병, D-032·D-034) ----------
  function stAutoStopKo(d) {
    const why = String((d && d.reason) || "");
    switch (d && d.stage) {
      case "policy":
        return "승인이 필요한 일로 등록돼서 자동으로 돌리지 않았습니다.";
      case "council":
        if (/402|payment|insufficient/i.test(why)) return "원탁 회의에서 멈췄습니다. 회의에 쓰는 AI 하나가 결제 문제로 답하지 못했습니다.";
        if (/final decision is (ask_user|block)/.test(why)) return "원탁 회의 결과, 엘빈이 대표님 확인이 필요하다고 판단해 작업을 시작하지 않았습니다.";
        return "원탁 회의에서 멈췄습니다. 회의에 쓰는 AI가 제대로 답하지 못했습니다.";
      case "dispatch":
        if (/no assigned employee/.test(why)) return "이 프로젝트에 담당 직원이 없어서 엘빈이 일을 넘기지 못했습니다. 병단 명부에서 담당을 정해 주세요.";
        if (/not in the roster/.test(why)) return "지정한 직원이 병단 명부에 없어서 일을 넘기지 못했습니다.";
        return "엘빈이 직원에게 일을 넘기지 못했습니다.";
      case "work":
        if (/text-only/.test(why)) return "담당 직원의 AI가 글만 쓰는 AI라 파일을 고칠 수 없습니다. 병단 명부에서 담당을 Claude·Gemini 직원으로 바꿔 주세요.";
        if (/already has/.test(why)) return "이미 한 번 작업한 일이라 같은 일로는 다시 돌릴 수 없습니다. 아래 단추로 새로 맡겨 주세요.";
        if (/base branch|branch .* is not/.test(why)) return "프로젝트 폴더의 기준 브랜치를 찾지 못해 작업을 시작하지 못했습니다. 프로젝트 칸에서 경로를 확인해 주세요.";
        return "직원 작업을 시작하지 못했습니다.";
      case "restart":
        return "서버가 다시 켜지면서 진행 중이던 일이 멈췄습니다. 다시 보내 주세요.";
      default:
        return "자동 진행 중 오류로 멈췄습니다.";
    }
  }

  const ST_MERGE_KO = {
    conflict: "먼저 합쳐진 다른 작업과 같은 부분을 고쳐서 자동으로 합치지 못했습니다. 최신 내용으로 다시 작업시키는 것이 안전합니다.",
    uncommitted_changes: "프로젝트 폴더에 아직 저장(커밋)하지 않은 변경이 같은 파일에 있어서 합치지 않았습니다. 그 변경을 정리한 뒤 '다시 합병'을 눌러 주세요.",
    branch_moved: "검증이 끝난 뒤 작업 내용이 바뀌어서 합치지 않았습니다. 다시 작업시켜 주세요.",
    auto_merge_off: "자동 합병이 꺼져 있어 대표님 승인을 기다립니다.",
    other: "합병하지 못했습니다.",
  };

  function stApplyAutopilot(jobs, ap) {
    if (!ap) return;
    const running = {};
    (ap.running || []).forEach((r) => (running[r.task_id] = r));
    const queued = new Set(ap.queued || []);
    const last = {};
    (ap.recent || []).forEach((r) => (last[r.task_id] = r));
    jobs.forEach((j) => {
      const r = running[j.id];
      const l = last[j.id];
      const d = (l && l.detail) || {};
      if (l && d.employee_id && !j.runId) j.employeeId = d.employee_id;
      if (r) {
        if (r.employee_id) j.employeeId = r.employee_id;
        j.status = "working";
        j.stuck = false;
        if (r.stage === "council") {
          j.step = 1;
          j.progress = Math.max(j.progress, 15);
          j.stageLabel = "원탁 회의 중";
          j.autoStage = "council";
        } else if (r.stage === "waiting") {
          j.step = 2;
          j.progress = Math.max(j.progress, 30);
          j.stageLabel = "직원 차례 기다리는 중";
          j.autoStage = "waiting";
        } else if (r.stage === "merge") {
          j.step = 4;
          j.progress = 95;
          j.stageLabel = "합병 중";
          j.autoStage = "merge";
        } else if (!j.runId) {
          j.step = 2;
          j.progress = Math.max(j.progress, 40);
          j.stageLabel = "출격 준비";
          j.autoStage = "work";
        }
        return;
      }
      if (queued.has(j.id)) {
        j.stageLabel = `${stName(ST_CHIEF)} 대기열에서 차례 기다리는 중`;
        j.autoStage = "queued";
        return;
      }
      if (!l) return;
      if (l.event_type === "autopilot_stopped") {
        j.stuck = true;
        j.autoStop = d;
        j.stageLabel = "막힘";
      } else if (l.event_type === "autopilot_finished" && d.merge) {
        j.merge = d.merge;
        if (d.merge.status === "needs_ceo") {
          j.stuck = true;
          j.stageLabel = "합병 확인 필요";
        } else if (d.merge.status === "merged") {
          j.stageLabel = "완료 · 자동 합병됨";
        }
      }
    });
  }

  async function stLoad() {
    const dash = await api("/api/v1/dashboard");
    state.dashboard = dash;
    const projects = dash.projects || [];
    const [employees, assignments, autopilot, per] = await Promise.all([
      api("/api/v1/employees"),
      api("/api/v1/assignments").catch(() => []),
      api("/api/v1/autopilot").catch(() => null),
      Promise.all(
        projects.map((p) =>
          Promise.all([
            api(`/api/v1/projects/${stEnc(p.id)}/tasks`),
            api(`/api/v1/projects/${stEnc(p.id)}/runs`),
          ]).catch(() => [[], []])
        )
      ),
    ]);
    const owner = {};
    (assignments || []).forEach((a) => {
      if (a.status === "active" && !owner[a.project_id]) owner[a.project_id] = a.employee_id;
    });
    const jobs = [];
    projects.forEach((p, i) => {
      const [tasks, runs] = per[i];
      (tasks || []).forEach((t) => {
        const mine = (runs || []).filter((r) => r.task_id === t.id);
        const run =
          mine.find((r) => ST_RUN_WORKING.includes(r.state)) ||
          mine.find((r) => ST_RUN_DONE.includes(r.state)) ||
          mine[mine.length - 1] ||
          null;
        jobs.push(stMakeJob(p, t, run, owner[p.id]));
      });
    });
    stApplyAutopilot(jobs, autopilot);
    st.autopilot = autopilot;
    await Promise.all(
      jobs
        .filter((j) => j.status === "working" && j.runId)
        .map(async (j) => {
          try {
            const d = await api(`/api/v1/runs/${stEnc(j.runId)}`);
            if ((d.reviews || []).length) {
              j.progress = 90;
              j.step = 3;
              j.stageLabel = "검수 중";
            } else if ((d.artifacts || []).length) {
              j.progress = 75;
              j.step = 3;
              j.stageLabel = "결과물 제출 · 검수 대기";
            }
          } catch (_) {}
        })
    );
    st.projects = projects;
    st.employees = employees || [];
    st.cast = st.employees.filter((e) => !ST_HIDDEN.has(e.id)); // 마을·전장에 실제로 서는 대원
    st.owner = owner;
    st.realJobs = jobs;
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
      cheerT: 0,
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
    const sig = [a.loc, a.job && a.job.id, a.job && Math.floor(a.job.progress), a.flagJob && a.flagJob.id, a.stuckJob && a.stuckJob.id].join("|");
    if (sig === a.sig) return;
    a.sig = sig;
    if (inBattle && a.job) {
      const pct = Math.floor(a.job.progress);
      a.tagEl.innerHTML = `<b>${esc(name)}</b><i class="st-bar"><u style="width:${pct}%"></u></i><em>${pct}%</em>`;
    } else {
      a.tagEl.innerHTML = `<b>${esc(name)}</b>`;
    }
    let mark = `<span class="mk mk-zz">Zz</span>`;
    // 이 표시를 누르면 상태창에 그 일의 내용이 열린다.
    if (!inBattle && a.flagJob) mark = `<span class="mk mk-done" title="눌러서 결과 보기">✓ 완료</span>`;
    else if (!inBattle && a.stuckJob) mark = `<span class="mk mk-stuck" title="눌러서 막힌 이유 보기">! 막힘</span>`;
    a.markEl.innerHTML = mark;
    a.el.classList.toggle("flagged", !inBattle && !!a.flagJob);
    a.el.classList.toggle("in-battle", inBattle);
    const label = inBattle && a.job
      ? `${name} 출격 중 ${Math.floor(a.job.progress)}%: ${a.job.title}`
      : a.flagJob
        ? `${name} 완료 보고 대기: ${a.flagJob.title}`
        : `${name} 대기 중`;
    a.el.setAttribute("aria-label", label);
    a.el.title = label;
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
      a.wait = stRand(2, 12);
      a.nextStroll = st.clock + stRand(15, 80);
      a.wire.hidden = true;
      st.dom.villageLayer.appendChild(a.el);
    }
  }

  function stRoute(a, want) {
    if (want === "battle") {
      if (a.loc === "village" && !a.leaving) {
        if (stNeedsBrief(a)) {
          // 총괄이 와서 지시할 때까지 그 자리에서 기다린다.
          if (!a.task) {
            a.task = { kind: "await-brief", t: 0 };
            a.trip = null;
            a.path = [];
            a.mode = "idle";
            a.vel = 0;
            a.rest = false;
            a.hold = 99;
            st.briefQ.push(a.id);
          }
          return;
        }
        if (a.task) return; // 보고를 마친 뒤에 출발한다
        a.trip = null;
        a.leaving = true;
        a.rest = false;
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

  function stEnterBattle(a) {
    a.loc = "battle";
    a.missionId = a.job ? a.job.id : "";
    a.leaving = false;
    a.b = null;
    a.snapBattle = false;
    a.x = -6;
    a.y = stRand(28, 55);
    st.dom.battleLayer.appendChild(a.el);
    st.dom.battleLayer.appendChild(a.wire);
    stPaintActor(a);
    if (st.followId === a.id) stSetScene("battle", true);
  }

  function stReturnHome(a) {
    a.loc = "village";
    a.x = ST_GATE.x;
    a.y = ST_GATE.y;
    a.tilt = 0;
    a.at = 0;
    a.path = [];
    a.rest = false;
    const mission = st.jobs.find((j) => j.id === a.missionId);
    const finished = mission && mission.status === "done" && !st.acked.has(mission.id) && !st.reported.has(mission.id);
    const chief = stChiefHome();
    if (finished && chief && chief !== a && !ST_REDUCED) {
      // 총괄에게 걸어가 보고한다.
      a.task = { kind: "report", jobId: mission.id, phase: "go", t: 0 };
      a.justBack = false;
      stWalkNear(a, chief);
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
    if (a.greetT > 0) {
      a.greetT -= dt; // 인사하는 동안은 걸음을 멈춘다
      return;
    }
    if (stCanGreet(a)) stTryGreet(a);
    if (a.task) stTickTask(a, dt);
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
      const target = lastStop && d < 45 ? base * Math.max(0.3, d / 45) : base;
      a.vel += (target - a.vel) * Math.min(1, dt * 6);
      const step = Math.max(a.vel, 8) * dt;
      if (a.path.length > 1 && d < 12) {
        // 중간 지점은 정확히 밟지 않고 둥글게 돌아간다.
        a.at = p.n;
        a.path.shift();
      } else if (d <= step) {
        a.x = p.x;
        a.y = p.y;
        a.at = p.n;
        a.vel = 0;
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
          if (a.trip && a.trip.phase === "go") {
            a.trip.phase = "stay"; // 산책 간 곳에서 잠깐 머문다
            a.trip.t = stRand(5, 8);
          } else if (a.trip) {
            a.trip = null; // 산책에서 돌아왔다
            a.wait = stRand(4, 8);
          } else {
            a.wait = stRand(6, 12);
          }
        }
      } else {
        a.x += ((px / d) * step) / 16;
        a.y += ((py / d) * step) / 9;
        if (Math.abs(px) > 2) a.face = px < 0 ? -1 : 1;
      }
    } else {
      if (a.cheerT > 0) a.cheerT -= dt;
      if (a.expectT > 0) a.expectT -= dt;
      if (a.hold > 0) {
        // 지시를 듣거나 보고하는 중: 그 자리에 서 있는다.
        a.hold -= dt;
        a.rest = false;
        return;
      }
      if (a.task || a.expectT > 0) return;
      // 자기 자리에서 멀리 있으면 먼저 자리로 돌아간다 (지시·보고·출정에서 돌아온 뒤).
      if (!a.trip && Math.hypot((a.home.x - a.x) * 16, (a.home.y - a.y) * 9) > 45) {
        a.rest = false;
        stWalkTo(a, a.home, true);
        return;
      }
      if (a.flagJob) return; // 확인을 기다리는 동안은 제자리에 서 있는다
      if (a.trip) {
        // 산책 간 곳에서 잠깐 머물다가 자기 자리로 돌아간다.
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
      if (a.id !== ST_CHIEF && !a.rest && st.clock >= a.nextStroll) {
        // 40~100초마다 한 번씩, 3번에 1번꼴로 광장이나 게이트 앞까지 산책을 다녀온다.
        a.nextStroll = st.clock + stRand(40, 100);
        if (Math.random() < 0.35) {
          a.trip = { phase: "go", t: 0 };
          stWalkTo(a, stStrollPoint(), true);
          return;
        }
      }
      a.wait -= dt;
      if (a.wait > 0) return;
      if (a.rest) {
        a.rest = false; // 낮잠에서 깬다
        a.wait = stRand(5, 10);
      } else if (a.id !== ST_CHIEF && Math.random() < 0.12) {
        a.rest = true; // 자기 자리에서 잠깐 존다
        a.wait = stRand(14, 28);
      } else {
        // 자기 자리 근처에서 한두 걸음만 옮긴다.
        stWalkTo(a, { x: a.home.x + stRand(-1.1, 1.1), y: a.home.y + stRand(-0.7, 0.7), n: a.home.n }, true);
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
    a.bubbleEl.innerHTML = `${to ? `<small>→ ${esc(to)}</small>` : ""}<span>${esc(text)}</span>`;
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
    if (k.kind === "await-brief") {
      if (!a.job) {
        a.task = null;
        a.hold = 0;
      } else if (k.t > 18 || !c) {
        // 총괄이 못 오면 기다리지 않고 바로 출정한다.
        st.briefed.add(a.job.id);
        a.task = null;
        a.hold = 0;
        stRoute(a, "battle");
      }
      return;
    }
    const job = st.jobs.find((j) => j.id === k.jobId);
    if (!job || !c || st.acked.has(k.jobId) || (k.phase === "go" && k.t > 24)) {
      stEndReport(a, k);
      return;
    }
    if (k.phase === "go") {
      if (!st.errand) c.expectT = 0.6; // 총괄은 보고하러 오는 대원을 기다린다
      if (a.mode === "walk") return;
      if (Math.hypot((c.x - a.x) * 16, (c.y - a.y) * 9) > 110) {
        stWalkNear(a, c); // 총괄이 자리를 옮겼으면 다시 따라간다
        return;
      }
      k.phase = "talk";
      k.t = 0;
      a.hurry = false;
      a.face = c.x < a.x ? -1 : 1;
      if (!st.errand) {
        if (c.mode === "walk") {
          c.path = [];
          c.mode = "idle";
          c.vel = 0;
        }
        c.face = a.x < c.x ? -1 : 1;
        c.rest = false;
        c.hold = Math.max(c.hold, 3);
      }
      stSay(a, stShortName(c.emp), `「${stPlainTitle(job)}」 완료했습니다.`, 3);
      a.cheerT = 3;
      a.hold = 3;
    } else if (k.t >= 3) {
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
        stSay(w, "", "출정합니다!", 1.8);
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

  // ---------- 전장 연출 ----------
  // 대원: 공중 대기 → 접근(호를 그리며 가속) → 목덜미 베기 → 반대편으로 솟구쳐 이탈 → 다시 대기.
  // 거인: 천천히 걸어 다니다가 가끔 대원에게 팔을 휘두르고(대원은 회피), 베이면 움찔하며 증기를 뿜는다.

  // 거인 몸 위의 한 지점(%). k = 발끝에서부터의 높이 비율 (0.88 머리, 0.8 목덜미)
  function stTitanPoint(t, k) {
    return {
      x: t.x + t.leanX + Math.sin(t.leanRad) * t.h * k * 0.5625,
      y: t.y - t.lift - Math.cos(t.leanRad) * t.h * k,
    };
  }

  // 대원이 떠서 기다리는 자리: 거인 머리 기준 옆·위쪽
  function stHoverOffset(t, side, high) {
    const half = t.h * 0.19;
    return { dx: side * (half + stRand(3, 7.5)), dy: high ? stRand(-12, -4) : stRand(-9, 6) };
  }

  function stBattlePhase(a, t, phase, T) {
    const b = a.b || (a.b = { side: Math.random() < 0.5 ? -1 : 1, off: { dx: 0, dy: 0 } });
    b.phase = phase;
    b.t = 0;
    b.bob = 0;
    b.titanId = t.id;
    b.p0 = { x: a.x, y: a.y };
    b.cdy = 0;
    if (phase === "enter") {
      b.off = stHoverOffset(t, b.side, true);
      b.T = 2.4;
      b.cdy = -8;
    } else if (phase === "hover") {
      b.T = T || stRand(1.6, 3.4);
    } else if (phase === "swing") {
      b.T = stRand(0.95, 1.2);
      b.cdy = 9; // 진자처럼 아래로 처졌다가 올라오며 벤다
    } else if (phase === "retreat") {
      b.side = -b.side; // 거인을 지나쳐 반대편으로
      b.off = stHoverOffset(t, b.side, true);
      b.T = stRand(1.15, 1.5);
      b.cdy = -10;
    } else if (phase === "dodge") {
      b.off = { dx: b.side * (t.h * 0.19 + stRand(10, 15)), dy: stRand(-17, -9) };
      b.T = 0.55;
      b.cdy = -3;
    }
  }

  function stFx(cls, x, y, ms, vars, text) {
    if (ST_REDUCED) return;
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
    for (let i = 0; i < n; i += 1) {
      stFx("steam", x + stRand(-spread, spread), y + stRand(-spread, spread * 0.6), 1500, {
        "--dx": `${stRand(-2.5, 2.5).toFixed(1)}cqw`,
        "--sz": `${stRand(3.5, 7).toFixed(1)}cqh`,
        "--dl": `${(i * 0.07).toFixed(2)}s`,
      });
    }
  }

  // 대원의 칼이 목덜미를 지나갔다
  function stHit(t, side) {
    t.flinch = 1;
    t.flinchSide = side;
    const p = stTitanPoint(t, 0.8);
    stFx("slash", p.x, p.y, 380, { "--rot": `${(side * stRand(12, 38)).toFixed(0)}deg` });
    stSteam(p.x, p.y, 3, 1.8);
    t.el.classList.add("hit");
    setTimeout(() => t.el.classList.remove("hit"), 150);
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
      const p = t.atk / 1.1;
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
        t.nextAtk = stRand(5, 9);
      }
    } else {
      t.nextAtk -= dt;
      if (t.nextAtk <= 0) {
        const a = t.attacker;
        if (a && a.loc === "battle" && a.b && a.b.phase === "hover" && a.b.T - a.b.t > 0.9) {
          t.atk = 0;
          t.atkDone = false;
          t.atkSide = a.x < t.x ? -1 : 1;
        } else {
          t.nextAtk = 0.4;
        }
      }
    }
    if (t.flinch > 0) {
      t.flinch = Math.max(0, t.flinch - dt * 2.4);
      lean += -t.flinchSide * 6 * t.flinch * t.flinch;
    }
    t.leanRad += ((lean * Math.PI) / 180 - t.leanRad) * Math.min(1, dt * 14);
    t.leanX += (shift - t.leanX) * Math.min(1, dt * 14);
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
        a.b.off = stHoverOffset(t, a.b.side, false);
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
      nx = head.x + b.off.dx + Math.sin(b.bob * 1.1) * 0.35;
      ny = head.y + b.off.dy + Math.sin(b.bob * 1.9) * 0.7;
      done = b.t >= b.T;
    } else {
      const tt = Math.min(1, b.t / b.T);
      // 접근은 점점 빨라지고(가속), 이탈·회피는 점점 느려진다(감속)
      const u = b.phase === "swing" ? tt * tt : b.phase === "enter" ? stEase(tt) : 1 - (1 - tt) * (1 - tt);
      let target;
      if (b.phase === "swing") {
        const nape = stTitanPoint(t, 0.8);
        target = { x: nape.x + b.side * 1.5, y: nape.y };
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
    ny = stClamp(ny, 31, 88);
    // 왼쪽 위 표지판·날짜·주요 업무 상자 밑으로 들어가지 않게 한다.
    nx = stClamp(nx, ny < 47 ? 27 : 15, 86);
    const vx = (nx - a.x) * 16;
    const vy = (ny - a.y) * 9;
    const speed = Math.hypot(vx, vy) / Math.max(dt, 0.001);
    if (b.phase === "hover") a.face = t.x + t.leanX < nx ? -1 : 1; // 거인을 바라본다
    else if (Math.abs(vx) > 0.02) a.face = vx < 0 ? -1 : 1;
    // 기울기 = 내려가는 각도(양수면 머리가 아래로). 좌우 반전은 CSS 가 처리한다.
    const want = speed > 12 ? stClamp((Math.atan2(vy, Math.abs(vx)) * 180) / Math.PI, -32, 32) * 0.85 : 0;
    a.tilt += (want - a.tilt) * Math.min(1, dt * 9);
    a.x = nx;
    a.y = ny;
    if (done) {
      if (b.phase === "hover") {
        stBattlePhase(a, t, "swing");
      } else if (b.phase === "swing") {
        stHit(t, b.side);
        stBattlePhase(a, t, "retreat");
      } else {
        stBattlePhase(a, t, "hover", b.phase === "dodge" ? stRand(0.8, 1.5) : 0);
      }
    }
    if (b.phase !== "dodge" && !(b.phase === "enter" && b.t < b.T * 0.5)) {
      const nape = stTitanPoint(t, 0.8);
      const ax = a.x;
      const ay = a.y - 3.5;
      const dxp = ((nape.x - ax) / 100) * st.W;
      const dyp = ((nape.y - ay) / 100) * st.H;
      if (a.wire.hidden) a.wire.hidden = false;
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
    if (a.greetT > 0) return has("raise") ? "raise" : "idle";
    if (a.mode === "walk") {
      // 걷기 그림 두 장을 번갈아 보여 준다 (0.26초마다)
      if (has("walkA") && has("walkB")) return Math.floor(st.clock / 0.26) % 2 ? "walkA" : "walkB";
      return "idle";
    }
    if (a.cheerT > 0 && has("cheer")) return "cheer";
    // 확인 안 된 완료 건이 있는 대원, 그리고 확인 카드를 든 총괄은 손을 들고 기다린다.
    if (a.flagJob && has("raise")) return "raise";
    if (a.rest && has("sleep")) return "sleep";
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
    const s = inVillage ? 0.9 + ((a.y - 30) / 62) * 0.18 : a.castRow >= 0 ? 0.85 : 0.75;
    const el = a.el;
    el.style.transform = `translate3d(${((a.x / 100) * st.W).toFixed(2)}px, ${((a.y / 100) * st.H).toFixed(2)}px, 0) translate(-50%, -100%) scale(${s.toFixed(3)})`;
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
      // 옆모습 그림(걷기·비행·베기)만 가는 방향으로 뒤집는다. 정면 그림은 그대로 둔다.
      if (pose === "idle" || pose === "raise" || pose === "sleep" || pose === "cheer") flip = 1;
    }
    if (flip !== a.pf) {
      a.pf = flip;
      el.style.setProperty("--f", String(flip));
    }
    const cheering = inVillage && a.cheerT > 0;
    if (cheering !== a.pc) {
      a.pc = cheering;
      el.classList.toggle("cheering", cheering);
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
    const walking = inVillage && a.mode === "walk" && a.greetT <= 0;
    const greeting = inVillage && a.greetT > 0;
    if (greeting !== a.pg) {
      a.pg = greeting;
      el.classList.toggle("greeting", greeting);
    }
    if (walking !== a.pw) {
      a.pw = walking;
      el.classList.toggle("walking", walking);
    }
    const resting = inVillage && a.mode === "idle" && a.rest;
    if (resting !== a.prs) {
      a.prs = resting;
      el.classList.toggle("resting", resting);
    }
  }

  function stApplyTitan(t) {
    t.el.style.transform = `translate3d(${(((t.x + t.leanX) / 100) * st.W).toFixed(2)}px, ${((t.y / 100) * st.H).toFixed(2)}px, 0) translate(-50%, -100%)`;
    // 몸통: 발끝을 축으로 기울고(걷기·공격·움찔), 걸음마다 살짝 들썩이고, 숨쉬듯 늘었다 줄어든다.
    t.bodyEl.style.transform = `translateY(${(-(t.lift / 100) * st.H).toFixed(2)}px) rotate(${(t.leanRad * 57.2958).toFixed(2)}deg) scaleY(${t.breath.toFixed(4)})`;
  }

  // ---------- 거인 (작업 1건 = 거인 1마리) ----------
  function stCreateTitan(job) {
    const used = new Set(Array.from(st.titans.values()).map((t) => t.slot));
    let slot = 0;
    while (used.has(slot)) slot += 1;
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
    const pick = looks.length ? looks[Math.floor(Math.random() * looks.length)] : 0;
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
  function stSync(initial) {
    const byEmp = {};
    st.jobs.forEach((j) => {
      if (!j.employeeId) return;
      (byEmp[j.employeeId] = byEmp[j.employeeId] || []).push(j);
    });
    const working = st.jobs.filter((j) => j.status === "working");
    working.forEach((j) => {
      let t = st.titans.get(j.id);
      if (!t || t.dying) {
        t = stCreateTitan(j);
        st.titans.set(j.id, t);
      }
      t.job = j;
      stPaintTitan(t);
    });
    st.titans.forEach((t, id) => {
      if (!t.dying && !working.some((j) => j.id === id)) stKillTitan(t);
    });
    // 화면을 처음 열었을 때 이미 진행 중인 일은 지시가 끝난 것으로 본다.
    if (initial || ST_REDUCED) working.forEach((j) => st.briefed.add(j.id));
    st.cast.forEach((emp) => {
      let a = st.actors.get(emp.id);
      if (!a) {
        a = stCreateActor(emp);
        stAssignHome(a);
        st.actors.set(emp.id, a);
      }
      a.emp = emp;
      const list = byEmp[emp.id] || [];
      a.job = list.find((j) => j.status === "working") || null;
      a.flagJob = list.find((j) => j.status === "done" && !st.acked.has(j.id)) || null;
      a.stuckJob = list.find((j) => j.stuck && !st.acked.has(j.id)) || null;
      if (a.task && a.task.kind === "await-brief" && !a.job) {
        a.task = null;
        a.hold = 0;
      }
      const want = a.job ? "battle" : "village";
      if (initial || ST_REDUCED || !a.loc) stPlace(a, want);
      else stRoute(a, want);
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
    st.dom.battleEmpty.hidden = working.length > 0;
  }

  // ---------- 상태 분류 ----------
  // 대표 지시 2026-12-03: 맡긴 일 · 진행 중 · 확인 대기 · 완료 순서로 흘러간다.
  // 맡긴 일(given): 엘빈에게 맡겼고 아직 시작하지 않은 일.
  // 진행 중(working): 대원이 지금 하고 있는 일.
  // 확인 대기(approval): 대원이 일을 끝냈거나(결과 확인) 막혀서(결정 필요) 대표가 확인할 일.
  // 완료(done): 대표가 확인을 끝낸 일.
  const ST_DONE_LIMIT = 30; // 완료 목록은 최근 30건만 보여 준다
  function stBucket(j) {
    if (j.status === "working") return "working";
    // 검증을 통과해 자동으로 합쳐진 일은 대표님이 따로 볼 필요가 없다 (D-034: 겹칠 때만 묻는다).
    if (j.merge && j.merge.status === "merged") return "done";
    if (j.status === "done" || j.stuck) return st.acked.has(j.id) ? "done" : "approval";
    return "given";
  }

  function stCounts() {
    const c = { waiting: 0, working: 0, done: 0, given: 0, approval: 0, active: 0, closed: 0 };
    st.jobs.forEach((j) => {
      c[j.status] += 1;
      const b = stBucket(j);
      if (b === "approval") c.approval += 1;
      else if (b === "working") c.active += 1;
      else if (b === "given") c.given += 1;
      else c.closed += 1;
    });
    c.out = new Set(st.jobs.filter((j) => j.status === "working" && st.actors.has(j.employeeId)).map((j) => j.employeeId)).size;
    return c;
  }

  function stRenderHud() {
    const c = stCounts();
    const total = st.cast.length;
    st.dom.plaque.innerHTML =
      st.scene === "village"
        ? `<img src="/crest.svg" alt=""><span><strong>숲속 원정 전진기지</strong><small>대기 중인 대원 ${total - c.out}명</small></span>`
        : `<img src="/crest.svg" alt=""><span><strong>거인 토벌 작전</strong><small>출격 ${c.out}명 · 진행 중 업무 ${c.working}건</small></span>`;
    st.dom.sw.innerHTML = `
      <button type="button" class="st-pill" role="tab" data-st="scene" data-scene="village" aria-selected="${st.scene === "village"}">마을 <b>${total - c.out}</b></button>
      <button type="button" class="st-pill" role="tab" data-st="scene" data-scene="battle" aria-selected="${st.scene === "battle"}">전장 <b>${c.out}</b></button>`;
    st.dom.hud.innerHTML = `
      <span class="st-pill st-pill-static">AI 직원 <b>${c.out}</b> / ${total} 출격</span>
      <button type="button" class="st-pill" data-st="tab" data-tab="given">맡긴 일 <b>${c.given}</b></button>
      <button type="button" class="st-pill" data-st="tab" data-tab="working">진행 중 <b>${c.active}</b></button>
      <button type="button" class="st-pill ${c.approval ? "is-hot" : ""}" data-st="tab" data-tab="approval">확인 대기 <b>${c.approval}</b></button>
      <button type="button" class="st-pill" data-st="tab" data-tab="done">완료 <b>${c.closed}</b></button>
      <button type="button" class="st-pill st-pill-order" data-st="order" title="일은 엘빈에게 시키면 알맞은 대원에게 나눠 줍니다">＋ ${esc(stName(ST_CHIEF))}에게 일 시키기</button>
      ${st.demo ? `<button type="button" class="st-pill st-pill-demo" data-st="demo">시연: 일 시키기</button>` : ""}`;
    st.dom.panelTab.innerHTML = `‹ 상태창${c.approval ? `<i class="st-dot">확인 대기 ${c.approval}</i>` : ""}`;
    if (els.bellCount) {
      els.bellCount.textContent = c.approval > 99 ? "99+" : String(c.approval);
      els.bellCount.hidden = !c.approval;
    }
    stRenderDate();
  }

  // 날짜·시각. "원정 N일째"는 지휘소에 첫 프로젝트를 등록한 날부터 센 날짜다.
  function stRenderDate() {
    const now = new Date();
    const hour = now.getHours();
    const day = ["일", "월", "화", "수", "목", "금", "토"][now.getDay()];
    const clock = `${hour < 12 ? "오전" : "오후"} ${hour % 12 || 12}:${String(now.getMinutes()).padStart(2, "0")}`;
    const first = Math.min(...st.projects.map((p) => Number(p.created_at) / 1000).filter((v) => v > 0));
    let nth = "";
    if (Number.isFinite(first)) {
      const d0 = new Date(first);
      const days = Math.round((new Date(now.getFullYear(), now.getMonth(), now.getDate()) - new Date(d0.getFullYear(), d0.getMonth(), d0.getDate())) / 86400000) + 1;
      nth = `<i title="지휘소에 첫 프로젝트를 등록한 날부터 센 날짜">원정 ${days}일째</i>`;
    }
    const icon = hour >= 6 && hour < 18
      ? '<svg viewBox="0 0 16 16" aria-hidden="true"><circle cx="8" cy="8" r="3.2" fill="currentColor"/><path d="M8 1v2M8 13v2M1 8h2M13 8h2M3 3l1.4 1.4M11.6 11.6L13 13M3 13l1.4-1.4M11.6 4.4L13 3" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></svg>'
      : '<svg viewBox="0 0 16 16" aria-hidden="true"><path d="M11.5 10.8A5.5 5.5 0 0 1 6 2.2a6 6 0 1 0 7.6 7.4 5.4 5.4 0 0 1-2.1 1.2z" fill="currentColor"/></svg>';
    const html = `${icon}<b>${now.getMonth() + 1}월 ${now.getDate()}일 (${day}) · ${clock}</b>${nth}`;
    if (html !== st.dateSig) {
      st.dateSig = html;
      st.dom.date.innerHTML = html;
    }
  }

  function stSetScene(scene, keepFollow) {
    st.scene = scene;
    if (!keepFollow) st.followId = "";
    st.dom.village.classList.toggle("is-on", scene === "village");
    st.dom.battle.classList.toggle("is-on", scene === "battle");
    stRenderHud();
  }

  // ---------- 상태창 ----------
  function stRowsFor(tab) {
    const rows = st.jobs.filter((j) => stBucket(j) === tab);
    const ts = (j) => Number(j.createdAt) || 0;
    if (tab === "working") rows.sort((a, b) => Number(b.status === "working") - Number(a.status === "working") || b.progress - a.progress || ts(b) - ts(a));
    else rows.sort((a, b) => ts(b) - ts(a));
    return rows;
  }

  // 한 줄 상태 설명 (목록 오른쪽 · 모달 머리 공용)
  function stStateText(j) {
    if (j.status === "working") return j.autoStage && j.autoStage !== "work" ? j.stageLabel : "진행 중";
    const acked = st.acked.has(j.id);
    if (j.merge && j.merge.status === "merged") return "완료 · 자동 합병됨";
    if (j.merge && j.merge.status === "needs_ceo") return acked ? "확인함 · 합병 안 됨" : "합병 확인 필요";
    if (j.autoStage === "queued") return "차례 기다리는 중";
    if (j.status === "done") {
      if (acked) return "완료";
      return j.runState === "ready_for_human_merge" ? "병합 승인 필요" : "결과 확인 필요";
    }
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
    if (j.status === "working") {
      const pct = Math.floor(j.progress);
      return `<i class="st-bar"><u style="width:${pct}%"></u></i><em class="st-pct">${pct}%</em>`;
    }
    return `<span class="st-chip st-chip-${stStateKind(j)}">${esc(stStateText(j))}</span>`;
  }

  function stRowHtml(j) {
    const emp = stEmp(j.employeeId);
    return `<li><button type="button" class="st-row is-${stStateKind(j)}" data-st="open" data-job="${esc(j.id)}" title="눌러서 내용 보기">
      ${stAvatar(j.employeeId, 34, 25, "st-row-av")}
      <span class="st-row-main"><b class="st-row-title">${esc(stPlainTitle(j))}</b><small>${esc(emp ? stShortName(emp) : "담당 미정")} · ${esc(j.projectName)} · ${esc(stTimeAgo(j.createdAt))}</small></span>
      <span class="st-row-side">${stRowSide(j)}</span>
    </button></li>`;
  }

  function stRenderPanel(force) {
    const c = stCounts();
    if (!st.tabTouched) st.tab = c.approval ? "approval" : c.active ? "working" : c.given ? "given" : "done";
    if (!["given", "working", "approval", "done"].includes(st.tab)) st.tab = "approval";
    const all = stRowsFor(st.tab);
    const rows = st.tab === "done" ? all.slice(0, ST_DONE_LIMIT) : all;
    const sig = JSON.stringify([st.tab, c, rows.map((j) => [j.id, j.status, j.stuck, st.acked.has(j.id), j.title, j.employeeId, j.runState])]);
    if (!force && sig === st.listSig) {
      stPatchProgress();
      return;
    }
    st.listSig = sig;
    const tabBtn = (id, label, n, hot) =>
      `<button type="button" class="st-tab" role="tab" data-st="tab" data-tab="${id}" aria-selected="${st.tab === id}">${label} <b class="${hot && n ? "is-hot" : ""}">${n}</b></button>`;
    const empty = {
      given: "맡겨 두고 아직 시작하지 않은 일이 없습니다.",
      approval: "지금 확인할 일이 없습니다.",
      working: "지금 진행 중인 일이 없습니다.",
      done: "확인을 끝낸 일이 아직 없습니다.",
    }[st.tab];
    const guide = {
      given: "엘빈에게 맡겼고 아직 시작하지 않은 일입니다.",
      approval: "대표님이 확인할 일입니다. 눌러서 내용을 보고 확인해 주세요.",
      working: "대원들이 지금 하고 있는 일입니다.",
      done: all.length > ST_DONE_LIMIT ? `확인을 끝낸 일 ${all.length}건 중 최근 ${ST_DONE_LIMIT}건만 보여 줍니다.` : "대표님이 확인을 끝낸 일입니다.",
    }[st.tab];
    st.dom.panel.innerHTML = `
      <div class="st-panel-in">
        <header class="st-panel-head"><h2>작전 상태창</h2><span>전체 ${st.jobs.length}건</span><button type="button" class="st-panel-close" data-st="panel-toggle" title="상태창을 접고 마을을 넓게 봅니다">접기 ›</button></header>
        <div class="st-tabs" role="tablist" aria-label="작업 상태">
          ${tabBtn("given", "맡긴 일", c.given)}
          ${tabBtn("working", "진행 중", c.active)}
          ${tabBtn("approval", "확인 대기", c.approval, true)}
          ${tabBtn("done", "완료", c.closed)}
        </div>
        <p class="st-panel-guide">${esc(guide)}</p>
        <ul class="st-rows">
          ${rows.length ? rows.map(stRowHtml).join("") : `<li class="st-empty-row">${empty}</li>`}
        </ul>
      </div>`;
  }

  function stPatchProgress() {
    st.jobs.forEach((j) => {
      if (j.status !== "working") return;
      const pct = Math.floor(j.progress);
      const row = st.dom.panel.querySelector(`.st-row[data-job="${CSS.escape(j.id)}"]`);
      if (row) {
        const bar = row.querySelector(".st-bar u");
        const txt = row.querySelector(".st-pct");
        if (bar) bar.style.width = `${pct}%`;
        if (txt) txt.textContent = `${pct}%`;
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
  const ST_PROVIDER_KO = { "gemini-cli": "Gemini", "claude-cli": "Claude", "openai-codex": "Codex(GPT)", inferhub: "DeepSeek 계열", fixture: "시험용 모형" };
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
  const ST_DECISION_SAY = { proceed: "그대로 진행", revise: "고쳐서 진행", reject: "반려", block: "중단", hold: "보류" };
  const ST_VERDICT_SAY = { pass: "통과시켰습니다", fail: "불합격으로 처리했습니다", reject: "반려했습니다", rejected: "반려했습니다" };
  const ST_MERGE_SAY = {
    queued: "병합 대기열에 올라 있습니다. 대표님이 승인하면 실제로 반영됩니다.",
    approved: "대표님이 승인했습니다. 실제 반영(병합 기록)만 남았습니다.",
    approved_for_human_merge: "대표님이 승인했습니다. 실제 반영(병합 기록)만 남았습니다.",
    merged: "실제 반영(병합)까지 끝났습니다.",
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
  const ST_IMG_RE = /\.(png|jpe?g|gif|webp|avif|svg)([?#][^\s]*)?$/i;

  // 받침에 따라 조사를 고른다: stJosa("엘빈", "이", "가") → "엘빈이", stJosa("리바이", "이", "가") → "리바이가"
  function stJosa(word, withFinal, withoutFinal) {
    const s = String(word || "");
    const code = s.charCodeAt(s.length - 1);
    if (!(code >= 0xac00 && code <= 0xd7a3)) return s + withoutFinal;
    return s + ((code - 0xac00) % 28 ? withFinal : withoutFinal);
  }
  function stName(empId) {
    const emp = stEmp(empId);
    return emp ? stShortName(emp) : String(empId || "담당자");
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

  // 글 속의 주소는 누를 수 있게, 그림 주소는 그림으로 바로 보여 준다.
  function stRich(text) {
    const s = String(text ?? "");
    const re = /(data:image\/[a-z0-9.+-]+;base64,[A-Za-z0-9+/=]+|https?:\/\/[^\s<>"'`)\]]+)/gi;
    let out = "";
    let last = 0;
    let m;
    while ((m = re.exec(s))) {
      out += esc(s.slice(last, m.index));
      const url = m[0];
      if (url.startsWith("data:image/")) out += `<span class="st-fig"><img src="${esc(url)}" alt="첨부 그림"></span>`;
      else if (ST_IMG_RE.test(url)) out += `<a class="st-fig" href="${esc(url)}" target="_blank" rel="noopener" title="새 창에서 크게 보기"><img src="${esc(url)}" alt="첨부 그림" loading="lazy"></a>`;
      else out += `<a href="${esc(url)}" target="_blank" rel="noopener">${esc(url)}</a>`;
      last = m.index + url.length;
    }
    return out + esc(s.slice(last));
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
    if (j.autoStage === "queued") return `${stJosa(chief, "이", "가")} 다른 일을 먼저 처리하고 있어서, 이 일은 차례를 기다리는 중입니다.`;
    if (j.autoStage === "council") return `원탁 회의 중입니다. 엘빈과 리바이가 서로의 의견을 모르는 채로 각자 판단하고 있고, 의견이 다르면 한지가 함께 봅니다. 회의가 끝나면 ${stJosa(chief, "이", "가")} 담당 대원에게 일을 넘깁니다.`;
    if (j.autoStage === "waiting") return `회의를 통과했습니다. ${whoGa} 다른 일을 하고 있어서 자리가 나면 바로 시작합니다 (대원 한 명당 동시에 3건까지).`;
    if (j.autoStage === "merge") return `${whoGa} 작업을 끝냈고 검증을 통과했습니다. 지금 프로젝트에 합치는 중입니다.`;
    if (j.merge && j.merge.status === "merged") return `${whoGa} 작업을 끝냈고, 검증을 통과해서 프로젝트에 자동으로 합쳤습니다.${revSay}`;
    if (j.merge && j.merge.status === "needs_ceo") return `${whoGa} 작업을 끝냈고 검증도 통과했지만, ${ST_MERGE_KO[j.merge.kind] || ST_MERGE_KO.other}`;
    if (j.autoStop) return stAutoStopKo(j.autoStop);
    if (j.status === "working") {
      return `${whoGa} 지금 작업하고 있습니다 (${j.stageLabel} · 약 ${Math.floor(j.progress)}%).${revSay}`;
    }
    if (j.status === "done") {
      if (j.runState === "ready_for_human_merge") return `${whoGa} 작업을 끝냈습니다.${revSay} 이제 대표님이 결과를 확인하고, 실제 반영(병합)을 승인할 차례입니다.`;
      if (j.runState === "merged") return `${whoGa} 작업을 끝냈고, 실제 반영(병합)까지 마쳤습니다.${revSay}`;
      return `${whoGa} 작업을 끝냈습니다.${revSay}`;
    }
    if (j.stuck && j.runId) {
      return `${whoGa} 작업하다가 멈췄습니다. ${ST_RUN_STATE_KO[j.runState] || `기록된 상태는 "${j.runState}"입니다.`} 아래 "내 의견 적기"에서 다시 지시할 수 있습니다.`;
    }
    if (j.stuck) {
      const why = x && stBlockReason(x.fin);
      return `${why || "원탁 회의 단계에서 멈췄습니다. 아직 작업은 시작되지 않았습니다."} 다시 시키려면 아래 "내 의견 적기"에 적어 보내 주세요.`;
    }
    return "지시가 접수됐습니다. 아직 원탁 회의와 작업은 시작되지 않았습니다.";
  }

  // ---------- 첨부 파일 (캡쳐 사진 · 문서) ----------
  const ST_ATT_MAX = 25 * 1024 * 1024; // 서버 attachments.rs 의 한도와 같다
  const ST_ATT_IMG = /\.(png|jpe?g|gif|webp|bmp)$/i;
  // 지시문에 적히는 첨부 한 줄: "- 이름 : /api/v1/attachments/<id>/<이름> (PC 저장 위치: 경로)"
  const ST_ATT_LINE = /^- (.+?) : (\/api\/v1\/attachments\/[0-9a-f]{32}\/\S+?)(?: \(PC 저장 위치: (.*)\))?$/;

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
  function stDescHtml(desc) {
    const atts = [];
    const lines = [];
    String(desc || "").split("\n").forEach((line) => {
      const m = ST_ATT_LINE.exec(line.trim());
      if (m) atts.push({ name: m[1], url: m[2] });
      else if (!/^\[첨부 \d+개\]$/.test(line.trim())) lines.push(line);
    });
    const text = lines.join("\n").trim();
    const pics = atts.filter((a) => ST_ATT_IMG.test(a.name));
    const docs = atts.filter((a) => !ST_ATT_IMG.test(a.name));
    return (
      (text ? `<div class="st-text">${stRich(text)}</div>` : "") +
      (pics.length ? `<div class="st-pics">${pics.map((a) => `<a class="st-fig" href="${esc(a.url)}" target="_blank" rel="noopener" data-att="1" title="${esc(a.name)} — 눌러서 크게 보기"><img data-att-src="${esc(a.url)}" alt="${esc(a.name)}"></a>`).join("")}</div>` : "") +
      (docs.length ? `<div class="st-docs">${docs.map((a) => `<a class="st-att" href="${esc(a.url)}" target="_blank" rel="noopener" data-att="1"><i class="st-att-doc" aria-hidden="true"></i><span class="st-att-name">${esc(a.name)}</span></a>`).join("")}</div>` : "")
    );
  }

  // 첨부 그림을 불러온다. 인증 토큰을 쓰는 접속이면 토큰을 붙여 받아서 보여 준다.
  async function stAttBlobUrl(url) {
    const res = await fetch(url, { headers: { Authorization: `Bearer ${state.token}` } });
    if (!res.ok) throw new Error(`HTTP ${res.status}`);
    return URL.createObjectURL(await res.blob());
  }
  function stHydrateAtts(root) {
    if (!root) return;
    root.querySelectorAll("img[data-att-src]").forEach((img) => {
      const url = img.dataset.attSrc;
      img.removeAttribute("data-att-src");
      if (!state.token) img.src = url;
      else stAttBlobUrl(url).then((u) => { img.src = u; }).catch(() => { img.alt = "그림을 불러오지 못했습니다"; });
    });
  }

  // 내 의견 적기 · 엘빈에게 일 시키기 공용 입력칸. projectId 가 정해져 있으면(이어지는 의견) 프로젝트를 묻지 않는다.
  function stOpinionForm(opt) {
    const opts = st.projects
      .map((p) => `<option value="${esc(p.id)}" ${p.id === opt.projectId ? "selected" : ""}>${esc(p.name)}</option>`)
      .join("");
    const project = opt.pickProject
      ? `<label class="sr-only" for="stReorderProject">프로젝트</label><select id="stReorderProject" name="project_id" title="어느 프로젝트의 일인지">${opts}</select>`
      : `<input type="hidden" name="project_id" value="${esc(opt.projectId)}">`;
    return `<form id="stReorderForm" class="st-form">
      <label class="sr-only" for="stReorderText">${esc(opt.label)}</label>
      <textarea id="stReorderText" name="text" rows="4" placeholder="${esc(opt.placeholder)}"></textarea>
      <div class="st-attach" id="stAttachList"></div>
      <div class="st-form-row">
        <button type="button" class="btn btn-quiet" data-st="attach-pick"><svg viewBox="0 0 20 20" aria-hidden="true"><path d="M14.5 9.2 9 14.7a3 3 0 0 1-4.2-4.2l6.3-6.3a2 2 0 0 1 2.8 2.8l-6.2 6.2a1 1 0 0 1-1.4-1.4L11.8 6.3" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>사진·파일 붙이기</button>
        <input type="file" id="stAttachInput" multiple hidden>
        ${project}
        <button type="submit" class="btn btn-brass">${esc(opt.submit)}</button>
      </div>
      <p class="st-hint">캡쳐는 이 칸에서 Ctrl+V 로 바로 붙일 수 있고, 파일을 끌어다 놓아도 됩니다 (하나에 25MB까지). 보내면 엘빈에게 새 지시로 전달됩니다.</p>
    </form>`;
  }

  // ---------- 가운데 창 (일 내용 · 대원 정보) ----------
  function stModalSig(j) {
    return [j.id, j.status, j.stuck, st.acked.has(j.id), j.runId, j.runState, j.step].join("|");
  }

  function stCloseModal() {
    const m = st.dom.modal;
    if (m && m.open) m.close();
    st.openJobId = "";
    st.openEmpId = "";
    stClearFiles();
  }

  // 자동 진행이 멈추거나 합병이 안 된 일에만 나오는 단추. 겹침이 있을 때만 대표님께 묻는다 (D-034).
  function stAutoActions(j) {
    if (j.demo) return "";
    const chief = esc(stName(ST_CHIEF));
    const out = [];
    const m = j.merge && j.merge.status === "needs_ceo" ? j.merge : null;
    if (m && !["conflict", "branch_moved"].includes(m.kind)) {
      out.push(`<button type="button" class="btn btn-brass" data-st="merge-retry" data-job="${esc(j.id)}" data-run="${esc(j.runId)}">합병하기</button>`);
    }
    if (m || (j.autoStop && j.runId)) {
      out.push(`<button type="button" class="btn ${m && ["conflict", "branch_moved"].includes(m.kind) ? "btn-brass" : ""}" data-st="redo" data-job="${esc(j.id)}">${chief}에게 새로 맡기기</button>`);
    } else if (j.autoStop) {
      out.push(`<button type="button" class="btn btn-brass" data-st="resend" data-job="${esc(j.id)}">${chief}에게 다시 보내기</button>`);
    }
    return out.join("");
  }

  function stRenderModal() {
    const m = st.dom.modal;
    if (!m) return;
    stClearFiles();
    const closeBtn = `<button type="button" class="st-modal-x" data-st="back" aria-label="닫기" title="닫기 (Esc)">×</button>`;
    const sec = (n, title, note, body) =>
      `<section class="st-box"><h3><b>${n}</b>${title}${note ? `<small>${note}</small>` : ""}</h3>${body}</section>`;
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
      st.modalSig = `emp|${emp.id}|${mine.map(stModalSig).join(",")}`;
      const jobsHtml = `<ul class="st-rows st-rows-inline">${mine.length ? mine.map(stRowHtml).join("") : `<li class="st-empty-row">아직 맡은 일이 없습니다.</li>`}</ul>`;
      const order = isChief
        ? sec(1, `${esc(name)}에게 일 시키기`, "", stOpinionForm({
            projectId: state.projectId || (st.projects[0] && st.projects[0].id) || "",
            pickProject: true,
            label: "시킬 일",
            placeholder: "시킬 일을 적어 주세요. 첫 줄이 제목이 됩니다.",
            submit: `${name}에게 보내기`,
          }))
        : "";
      m.innerHTML = `
        <header class="st-modal-head">
          <div class="st-modal-title"><span class="st-chip st-chip-info">${isChief ? "총괄" : "대원 정보"}</span><h2>${esc(emp.display_name)}</h2>
            <p>쓰는 AI: ${esc(stAiName(emp.default_provider, emp.default_model_id) || "정해지지 않음")} · 담당 프로젝트: ${esc(projNames.join(", ") || "없음")}</p></div>
          ${closeBtn}
        </header>
        <div class="st-modal-body">
          <div class="st-emp">${stAvatar(emp.id, 96, 72, "st-emp-av")}<p class="st-lead">${esc(lead)}</p></div>
          ${order}
          ${sec(isChief ? 2 : 1, "맡은 일", `${mine.length}건`, jobsHtml)}
          ${isChief ? "" : `<p class="st-hint st-order-hint">일은 대원에게 따로 시키지 않아도 됩니다. ${esc(stName(ST_CHIEF))}에게 시키면 알맞은 대원에게 나눠 주고, 끝나면 보고합니다. <button type="button" class="btn btn-sm btn-brass" data-st="order">${esc(stName(ST_CHIEF))}에게 일 시키기</button></p>`}
        </div>`;
      if (!m.open) m.showModal();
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
    const did = `
      <p class="st-lead st-lead-${kind}" id="stModalLead">${esc(stLeadText(j, null))}</p>
      ${j.status === "working" ? `<div class="st-progress"><i class="st-bar st-bar-big"><u style="width:${pct}%"></u></i><strong>${pct}%</strong></div>` : ""}
      <div id="stModalExtra">${j.demo ? "" : `<p class="st-hint">자세한 내용을 불러오는 중입니다...</p>`}</div>`;
    m.innerHTML = `
      <header class="st-modal-head">
        <div class="st-modal-title"><span class="st-chip st-chip-${kind}">${esc(bucketKo === state2 ? state2 : `${bucketKo} · ${state2}`)}</span><h2>${esc(stPlainTitle(j))}</h2>
          <p>${stAvatar(j.employeeId, 30, 22, "st-row-av")} ${esc(emp ? `${stShortName(emp)} 담당` : `담당은 ${stName(ST_CHIEF)}이 정합니다`)} · ${esc(j.projectName)} · ${esc(stTimeAgo(j.createdAt))}에 시킨 일</p></div>
        ${closeBtn}
      </header>
      <div class="st-modal-body">
        ${sec(1, "내가 시킨 일", "", stDescHtml(j.description) || `<div class="st-text">${esc(stPlainTitle(j))}</div>`)}
        ${sec(2, "진행한 일", `${esc(stName(ST_CHIEF))}의 보고`, did)}
        ${sec(3, "내 의견 적기", "", stOpinionForm({
          projectId: j.projectId,
          pickProject: false,
          label: "내 의견",
          placeholder: j.status === "done" ? "결과를 보고 드는 생각이나 다음에 할 일을 적어 주세요." : "고칠 점이나 더 시킬 일을 적어 주세요.",
          submit: `${stName(ST_CHIEF)}에게 보내기`,
        }))}
      </div>
      <footer class="st-modal-foot">
        ${stAutoActions(j)}
        ${ackBtn ? `<button type="button" class="btn ${acked ? "" : "btn-brass"}" data-st="ack" data-job="${esc(j.id)}">${ackBtn}</button>` : ""}
        ${j.runId ? `<button type="button" class="btn" data-st="goto-run" data-run="${esc(j.runId)}" data-project="${esc(j.projectId)}">${j.runState === "ready_for_human_merge" ? "병합 승인 화면 열기" : "작전·병합 화면에서 보기"}</button>` : ""}
        <button type="button" class="btn btn-quiet" data-st="back">닫기</button>
      </footer>`;
    if (!m.open) m.showModal();
    m.querySelector(".st-modal-body").scrollTop = 0;
    stHydrateAtts(m);
    if (!j.demo) stLoadModalExtra(j);
  }

  async function stLoadModalExtra(j) {
    let html = "";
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

      // 결과: 요약 한 문단 + 사실 몇 줄
      if (detail) {
        const arts = detail.artifacts || [];
        const art = arts[arts.length - 1] || null;
        const revs = detail.reviews || [];
        const rev = revs[revs.length - 1] || null;
        const mq = detail.merge_queue_item;
        const run = detail.run || {};
        x.review = rev;
        payload = art ? stParse(art.fixture_payload_json) : null;
        workspace = stParse(run.workspace_metadata_json);
        raw["실행 기록"] = Object.assign({}, detail, { run: Object.assign({}, run, { workspace_metadata_json: workspace }), artifacts: arts.map((a) => Object.assign({}, a, { fixture_payload_json: stParse(a.fixture_payload_json) })) });
        if (payload && payload.summary) html += `<p class="st-say">${stRich(payload.summary)}</p>`;
        const facts = [];
        const files = (payload && payload.changed_files) || [];
        if (files.length) facts.push(`<b>바뀐 파일 ${files.length}개</b> — ${files.slice(0, 4).map((f) => `<code>${esc(f)}</code>`).join(", ")}${files.length > 4 ? ` 외 ${files.length - 4}개` : ""}`);
        const checks = (payload && payload.verification_checks) || [];
        if (checks.length) {
          const ok = checks.filter((c) => c.passed).length;
          facts.push(`<b>확인 테스트</b> — ${checks.length}개 중 ${ok}개 통과${ok === checks.length ? "" : " (통과하지 못한 테스트가 있습니다)"}`);
          more.push(`<h4>돌린 테스트</h4><ul class="st-list">${checks.map((c) => `<li>${c.passed ? "통과" : `실패 (종료 코드 ${esc(c.exit_code)})`} — <code>${esc(c.command)}</code></li>`).join("")}</ul>`);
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
        if (mq) facts.push(`<b>실제 반영(병합)</b> — ${esc(ST_MERGE_SAY[mq.status] || `상태: ${mq.status}`)}`);
        html += `<ul class="st-facts">${facts.map((f) => `<li>${f}</li>`).join("")}</ul>`;
        const ai = stAiName(run.resolved_provider, run.resolved_model_id);
        if (ai) more.push(`<p class="st-fine">이 일을 한 AI: ${esc(ai)}${workspace.intended_branch ? ` · 작업 브랜치: ${esc(workspace.intended_branch)}` : ""}</p>`);
      }

      // 회의 내용은 "자세한 기록" 안으로
      const session = (councils || []).filter((s) => s.task_id === j.id).pop();
      if (session) {
        const fin = stParse(session.final_decision_json);
        x.fin = fin;
        const opinions = (session.opinions || []).filter((o) => !/_final$/.test(o.actor)).map((o) => ({ actor: o.actor, body: stParse(o.opinion_json) }));
        raw["원탁 회의 기록"] = Object.assign({}, session, { final_decision_json: fin, opinions: (session.opinions || []).map((o) => ({ actor: o.actor, opinion: stParse(o.opinion_json) })) });
        const plan = fin.packet || fin.opinion || null;
        const decision = fin.decision || fin.verdict || (plan && (plan.decision || plan.verdict)) || "";
        const p = [];
        if (fin.error_type) {
          if (fin.reason) p.push(`<p class="st-fine">회의가 멈춘 이유로 기록에 남은 원문: ${esc(String(fin.reason).slice(0, 400))}</p>`);
        } else if (decision) {
          const sure = plan && ST_LEVEL_KO[plan.confidence] ? ` 확신하는 정도는 "${ST_LEVEL_KO[plan.confidence]}"입니다.` : "";
          const how = session.hange_called ? ` 의견이 갈려서 ${esc(stJosa(stName("hange"), "이", "가"))} 중재했습니다.` : opinions.length > 1 ? " 의견이 서로 같았습니다." : "";
          p.push(`<p>회의에서 ${esc(stName(fin.actor || ST_CHIEF))}의 결정은 <b>${esc(ST_DECISION_SAY[decision] || decision)}</b>이었습니다.${how}${esc(sure)}</p>`);
        }
        if (plan) p.push(stFold("회의에서 정한 계획", stPlanHtml(plan)));
        opinions.forEach((o) => {
          const d = o.body.decision || o.body.verdict || "";
          const ai = stAiName(o.body.provider_id, o.body.requested_model_id);
          p.push(stFold(`${esc(stName(o.actor))}의 의견${d ? ` — ${esc(ST_DECISION_SAY[d] || d)}` : ""}${ai ? ` <i>${esc(ai)}</i>` : ""}`, stPlanHtml(o.body)));
        });
        if (plan || opinions.length) p.push(`<p class="st-fine">회의 내용은 AI가 적은 원문 그대로라서 영어가 섞여 있습니다.</p>`);
        if (p.length) more.push(`<h4>원탁 회의</h4>${p.join("")}`);
      }

      if (payload && Object.keys(payload).length) more.push(stFold("결과물에 딸린 자료", stDataHtml(payload)));
      if (workspace && Object.keys(workspace).length) more.push(stFold("작업한 곳 (브랜치 · 폴더)", stDataHtml(workspace)));
      if (Object.keys(raw).length) more.push(stFold("원본 기록 그대로 (개발자용)", `<pre class="st-raw">${esc(JSON.stringify(raw, null, 2))}</pre>`));
      if (more.length) html += stFold("자세한 기록 보기 <i>회의 내용 · 테스트 · 원본 자료</i>", more.join(""));
    } catch (err) {
      html = `<p class="st-hint st-stuck">자세한 내용을 불러오지 못했습니다: ${esc(err.message)}</p>`;
    }
    if (st.openJobId !== j.id) return;
    const host = document.getElementById("stModalExtra");
    if (host) host.innerHTML = html;
    const lead = document.getElementById("stModalLead");
    if (lead) lead.textContent = stLeadText(j, x);
  }

  function stOpenJob(jobId) {
    const j = st.jobs.find((x) => x.id === jobId);
    if (!j) return;
    st.openEmpId = "";
    st.openJobId = jobId;
    stRenderModal();
  }

  function stOpenEmp(empId) {
    st.openJobId = "";
    st.openEmpId = empId;
    stRenderModal();
  }

  // 일은 총괄(엘빈)에게 시킨다. 총괄 창을 열고 입력칸에 바로 커서를 둔다.
  function stOpenOrder() {
    if (!stEmp(ST_CHIEF)) {
      showToast("총괄(엘빈)이 병단 명부에 없습니다. 병단 명부에서 팀장을 먼저 등록해 주세요.", true);
      return;
    }
    stOpenEmp(ST_CHIEF);
    const box = document.getElementById("stReorderText");
    if (box) box.focus();
  }

  // 새 데이터가 들어왔을 때: 열려 있는 창의 일이 달라졌으면 다시 그린다 (의견을 적거나 파일을 붙이는 중이면 건드리지 않는다).
  function stSyncModal() {
    const m = st.dom.modal;
    if (!m || !m.open) return;
    const typing = m.querySelector("#stReorderText");
    if ((typing && typing.value.trim()) || st.files.length || st.sending) return;
    if (st.openJobId) {
      const j = st.jobs.find((x) => x.id === st.openJobId);
      if (!j) stCloseModal();
      else if (stModalSig(j) !== st.modalSig) stRenderModal();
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
      progress: 2,
      step: 2,
      stageLabel: "출격 준비",
      rate: 100 / stRand(20, 34),
    });
    st.followId = emp.id;
    stRefresh();
  }

  function stDemoTick(dt) {
    let finished = false;
    let moved = false;
    st.demoJobs.forEach((j) => {
      if (j.status !== "working") return;
      const actor = st.actors.get(j.employeeId);
      if (!actor || actor.loc !== "battle") return;
      const before = Math.floor(j.progress);
      j.progress = Math.min(100, j.progress + j.rate * dt);
      j.stageLabel = j.progress < 70 ? "거인 대응 중" : "검수 중";
      j.step = j.progress < 70 ? 2 : 3;
      if (j.progress >= 100) {
        j.status = "done";
        j.step = 4;
        j.stageLabel = "완료 (시연)";
        finished = true;
      } else if (Math.floor(j.progress) !== before) {
        moved = true;
      }
    });
    if (finished) stRefresh();
    else if (moved) {
      st.actors.forEach((a) => stPaintActor(a));
      st.titans.forEach((t) => {
        if (!t.dying) stPaintTitan(t);
      });
      stPatchProgress();
    }
  }

  // ---------- 루프 · 마운트 ----------
  function stRefresh() {
    st.jobs = st.realJobs.concat(st.demoJobs);
    stSync(false);
    stRenderHud();
    stRenderPanel(false);
    stSyncModal();
  }

  function stStep(dt) {
    st.clock += dt;
    if (st.demo) stDemoTick(dt);
    stTickChief(dt);
    st.titans.forEach((t) => {
      if (!t.dying) stTickTitan(t, dt);
    });
    st.actors.forEach((a) => {
      if (a.sayT > 0) {
        a.sayT -= dt;
        if (a.sayT <= 0) stHush(a);
      }
      if (a.loc === "village") stTickVillage(a, dt);
      else if (a.loc === "battle") stTickBattle(a, dt);
      else if (a.loc === "returning") stTickReturn(a, dt);
    });
  }

  function stTick(ts) {
    if (!st.mounted) return;
    // 프레임이 느려져도(백그라운드 탭 등) 실제 흐른 시간만큼 진행한다.
    let remain = Math.min(2, Math.max(0, (ts - (st.last || ts)) / 1000));
    st.last = ts;
    while (remain > 0.0005) {
      const dt = Math.min(0.05, remain);
      remain -= dt;
      stStep(dt);
    }
    st.titans.forEach((t) => {
      if (!t.dying) stApplyTitan(t);
    });
    st.actors.forEach((a) => stApply(a));
    st.raf = requestAnimationFrame(stTick);
  }

  function stUnmount() {
    if (!st.mounted) return;
    st.mounted = false;
    cancelAnimationFrame(st.raf);
    clearInterval(st.timer);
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
  }

  // 무대 배치. 넓은 화면: 마을 그림이 화면 전체를 채우고(16:9 를 유지한 채 넘치는 쪽을 잘라 낸다)
  // 머리줄·탭·상태창이 그 위에 뜬다. 좁은 화면: 16:9 무대 아래에 상태창을 둔다.
  // ---------- 마을 장식: 간판 · 깃발 · 문장 ----------
  // 배경 그림(bg-village.webp)에는 글자와 문장이 없어서, 원래 시안에 있던 것들을 그림 위에 얹는다.
  // 좌표는 배경 그림 기준 %. 오른쪽 건물 간판은 상태창에 가리지 않게 건물 왼쪽에 붙였다.
  // 건물 이름표는 뺐다 (대표 요청 2026-12-02: 사람만 보이면 된다). 게이트 간판만 남긴다.
  const ST_SIGNS = [{ x: 48.3, y: 22, icon: "gate", label: "원정 출정 게이트", scene: "battle" }];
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
  const ST_FLAG = { x: 48.2, y: 63 }; // 광장 한가운데 깃대
  const ST_EMBLEMS = [{ x: 37.5, y: 28.6 }, { x: 59, y: 28.6 }]; // 게이트 양쪽 초록 깃발 위 문장

  function stDecorHtml() {
    const icon = (k) => `<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${ST_ICONS[k]}</svg>`;
    const signs = ST_SIGNS.map((g) => {
      const inner = `${icon(g.icon)}<span>${esc(g.label)}${g.sub ? `<small>${esc(g.sub)}</small>` : ""}</span>`;
      const pos = `style="left:${g.x}%;top:${g.y}%"`;
      return g.scene
        ? `<button type="button" class="st-sign" data-st="scene" data-scene="${g.scene}" title="눌러서 전장 보기" ${pos}>${inner}</button>`
        : `<span class="st-sign" ${pos}>${inner}</span>`;
    }).join("");
    const flag = `<span class="st-flag" aria-hidden="true" style="left:${ST_FLAG.x}%;top:${ST_FLAG.y}%;z-index:${Math.round(ST_FLAG.y * 10)}"><i class="st-flag-cloth"><img src="/crest.svg" alt=""></i></span>`;
    const emblems = ST_EMBLEMS.map((e) => `<img class="st-emblem" src="/crest.svg" alt="" aria-hidden="true" style="left:${e.x}%;top:${e.y}%">`).join("");
    return emblems + flag + signs;
  }

  const ST_FULL_MQ = window.matchMedia ? window.matchMedia("(min-width: 1081px)") : null;
  function stLayout() {
    if (!st.dom.stage || !st.dom.world) return;
    const vw = st.dom.stage.clientWidth;
    const vh = st.dom.stage.clientHeight;
    const full = !!(ST_FULL_MQ && ST_FULL_MQ.matches);
    st.root.classList.toggle("panel-hidden", full && st.panelHidden);
    st.dom.panelTab.hidden = !(full && st.panelHidden);
    const open = full && !st.panelHidden;
    const pw = open ? st.dom.panel.offsetWidth + 24 : 0; // 상태창 폭 + 양쪽 여백
    let ww = vw;
    let wh = (vw * 9) / 16;
    let left = 0;
    let top = 0;
    if (full) {
      // 대원이 서는 범위(ST_FOCUS)가 "상태창 왼쪽" 영역에 꽉 차게 그림을 확대한다. (무대는 머리줄 바로 아래에서 시작한다)
      // 그림 가장자리(하늘, 양옆 텐트 끝)는 잘려도 된다. 상태창을 접어도 확대 정도는 거의 같고 가운데만 옮겨진다.
      const top0 = 0;
      const availW = Math.max(320, vw - pw);
      const availH = Math.max(200, vh - top0);
      const fw = (ST_FOCUS.x1 - ST_FOCUS.x0) / 100;
      const fh = (ST_FOCUS.y1 - ST_FOCUS.y0) / 100;
      ww = Math.min(availW / fw, ((availH / fh) * 16) / 9);
      ww = Math.max(ww, availW, (vh * 16) / 9); // 보이는 영역은 항상 그림으로 덮는다
      wh = (ww * 9) / 16;
      left = availW / 2 - (ww * (ST_FOCUS.x0 + ST_FOCUS.x1)) / 200;
      left = Math.min(0, Math.max(left, availW - ww));
      top = top0 + availH / 2 - (wh * (ST_FOCUS.y0 + ST_FOCUS.y1)) / 200;
      top = Math.min(0, Math.max(top, vh - wh));
    }
    const world = st.dom.world.style;
    world.width = `${ww.toFixed(1)}px`;
    world.height = `${wh.toFixed(1)}px`;
    world.left = `${left.toFixed(1)}px`;
    world.top = `${top.toFixed(1)}px`;
    st.W = ww;
    st.H = wh;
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

  function stMount() {
    stUnmount();
    els.viewHost.innerHTML = `
      <div class="st-wrap" id="stRoot" aria-live="off">
        <div class="st-stage" id="stStage">
          <div class="st-world" id="stWorld">
            <div class="st-scene st-village is-on" id="stVillage"><div class="st-layer" id="stVillageLayer"></div></div>
            <div class="st-scene st-battle" id="stBattle"><div class="st-layer" id="stBattleLayer"></div><p class="st-battle-empty" id="stBattleEmpty">출격 중인 대원이 없습니다. 일을 시키면 대원이 이곳으로 출정합니다.</p></div>
          </div>
          <div class="st-side" id="stSide">
            <div class="st-plaque" id="stPlaque"></div>
            <div class="st-date" id="stDate"></div>
          </div>
          <div class="st-switch" id="stSwitch" role="tablist" aria-label="무대 전환"></div>
          <div class="st-hud" id="stHud"></div>
          <button type="button" class="st-panel-tab" id="stPanelTab" data-st="panel-toggle" hidden></button>
        </div>
        <aside class="st-panel" id="stPanel" aria-label="작전 상태창"></aside>
        <dialog class="st-modal" id="stModal" aria-label="일 내용"></dialog>
      </div>`;
    st.root = document.getElementById("stRoot");
    st.dom = {
      stage: document.getElementById("stStage"),
      world: document.getElementById("stWorld"),
      panelTab: document.getElementById("stPanelTab"),
      village: document.getElementById("stVillage"),
      battle: document.getElementById("stBattle"),
      villageLayer: document.getElementById("stVillageLayer"),
      battleLayer: document.getElementById("stBattleLayer"),
      battleEmpty: document.getElementById("stBattleEmpty"),
      plaque: document.getElementById("stPlaque"),
      date: document.getElementById("stDate"),
      sw: document.getElementById("stSwitch"),
      hud: document.getElementById("stHud"),
      panel: document.getElementById("stPanel"),
      modal: document.getElementById("stModal"),
    };
    // 가운데 창: Esc·바깥(어두운 부분)을 누르면 닫힌다.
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
    st.dateSig = "";
    // 무대 크기는 바뀔 때만 잰다(매 프레임 재면 배치 계산이 강제돼 끊긴다).
    stLayout();
    if (window.ResizeObserver) {
      st.ro = new ResizeObserver(stLayout);
      st.ro.observe(st.dom.stage);
    }
    st.scene = "village";
    st.mounted = true;
    st.last = 0;
  }

  async function renderVillage() {
    const alive = st.mounted && st.root && els.viewHost.contains(st.root);
    if (!alive) {
      stMount();
      await stLoad();
      st.jobs = st.realJobs.concat(st.demoJobs);
      stSync(true);
      stRenderHud();
      stRenderPanel(true);
      st.raf = requestAnimationFrame(stTick);
      st.timer = setInterval(async () => {
        if (!st.mounted || st.loading || document.hidden) return;
        st.loading = true;
        try {
          await stLoad();
          stRefresh();
        } catch (_) {
        } finally {
          st.loading = false;
        }
      }, ST_POLL_MS);
    } else {
      await stLoad();
      stRefresh();
    }
  }

  els.viewHost.addEventListener("click", (e) => {
    const t = e.target.closest("[data-st]");
    if (!t || !st.mounted) return;
    const act = t.dataset.st;
    if (act === "scene") {
      stSetScene(t.dataset.scene);
    } else if (act === "panel-toggle") {
      st.panelHidden = !st.panelHidden;
      try {
        localStorage.setItem("v2_stage_panel_hidden", st.panelHidden ? "1" : "0");
      } catch (_) {}
      stLayout();
    } else if (act === "tab") {
      stShowPanel();
      st.tab = t.dataset.tab;
      st.tabTouched = true;
      stRenderPanel(true);
    } else if (act === "open") {
      stOpenJob(t.dataset.job);
    } else if (act === "back") {
      stCloseModal();
    } else if (act === "ack") {
      const id = t.dataset.job;
      if (st.acked.has(id)) st.acked.delete(id);
      else st.acked.add(id);
      stSaveAcked();
      stCloseModal();
      stRefresh();
      stRenderPanel(true);
    } else if (act === "goto-run") {
      state.projectId = t.dataset.project;
      state.selectedRunId = t.dataset.run;
      stCloseModal();
      switchView("runs");
    } else if (act === "actor") {
      const a = st.actors.get(t.dataset.emp);
      if (!a) return;
      const job = a.flagJob || a.job || a.stuckJob;
      if (job) stOpenJob(job.id);
      else stOpenEmp(a.id);
    } else if (act === "order") {
      stOpenOrder();
    } else if (act === "attach-pick") {
      const input = document.getElementById("stAttachInput");
      if (input) input.click();
    } else if (act === "attach-del") {
      const gone = st.files.splice(Number(t.dataset.i), 1)[0];
      if (gone && gone.preview) URL.revokeObjectURL(gone.preview);
      stRenderAttach();
    } else if (act === "demo") {
      stDemoDispatch();
    } else if (act === "merge-retry" || act === "redo" || act === "resend") {
      stAutoAction(act, t);
    }
  });

  async function stAutoAction(act, btn) {
    const j = st.jobs.find((x) => x.id === btn.dataset.job);
    if (!j || btn.disabled) return;
    btn.disabled = true;
    try {
      if (act === "merge-retry") {
        const d = await api(`/api/v1/runs/${stEnc(j.runId)}`);
        const q = d.merge_queue_item;
        if (!q) throw new Error("합병 대기열에서 이 작업을 찾지 못했습니다.");
        await api(`/api/v1/merge-queue/${stEnc(q.id)}/merge`, { method: "POST", body: JSON.stringify({ actor: "ceo" }) });
        showToast("프로젝트에 합쳤습니다.");
      } else if (act === "resend") {
        await api(`/api/v1/tasks/${stEnc(j.id)}/autopilot`, { method: "POST", body: "{}" });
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
        stSaveAcked();
        showToast(`${stName(ST_CHIEF)}에게 새로 맡겼습니다.`);
      }
      stCloseModal();
      await stLoad();
      stRefresh();
      stRenderPanel(true);
    } catch (err) {
      showToast(err.message, true);
      btn.disabled = false;
    }
  }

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
  // 인증 토큰을 쓰는 접속에서는 첨부를 토큰과 함께 받아서 새 창에 연다.
  els.viewHost.addEventListener("click", (e) => {
    const link = e.target.closest("a[data-att]");
    if (!link || !state.token) return;
    e.preventDefault();
    stAttBlobUrl(link.getAttribute("href"))
      .then((u) => window.open(u, "_blank", "noopener"))
      .catch((err) => showToast(`첨부를 열지 못했습니다: ${err.message}`, true));
  });

  els.viewHost.addEventListener("submit", async (e) => {
    const form = e.target;
    if (form.id !== "stReorderForm") return;
    e.preventDefault();
    if (st.sending) return;
    const fd = new FormData(form);
    const text = String(fd.get("text") || "").trim();
    const projectId = String(fd.get("project_id") || "");
    const files = st.files.slice();
    if (!text && !files.length) {
      showToast("의견을 적거나 사진·파일을 붙여 주세요.", true);
      return;
    }
    if (!projectId) {
      showToast("프로젝트가 없습니다. [프로젝트] 칸에서 프로젝트를 먼저 등록해 주세요.", true);
      return;
    }
    const title = (text.split("\n")[0] || `첨부 파일 ${files.length}개 전달`).slice(0, 80);
    const fromJob = st.jobs.find((x) => x.id === st.openJobId);
    const btn = form.querySelector('button[type="submit"]');
    const btnText = btn ? btn.textContent : "";
    st.sending = true;
    if (btn) {
      btn.disabled = true;
      btn.textContent = files.length ? "파일 올리는 중..." : "보내는 중...";
    }
    try {
      if (st.demo) {
        stDemoDispatch((fromJob && fromJob.employeeId) || "", projectId, title);
        showToast("시연: 가상 지시를 보냈습니다. 대원이 출정합니다.");
      } else {
        // 파일을 먼저 올리고, 지시문에 주소와 PC 저장 위치를 적는다 (작업하는 AI가 그 위치의 파일을 읽을 수 있게).
        const saved = [];
        for (const f of files) saved.push(await stUpload(f));
        const parts = [];
        if (fromJob) parts.push(`[「${stPlainTitle(fromJob)}」 건에 대한 대표 의견]`);
        if (text) parts.push(text);
        if (saved.length) {
          parts.push([`[첨부 ${saved.length}개]`]
            .concat(saved.map((s) => `- ${s.name} : /api/v1/attachments/${s.id}/${encodeURIComponent(s.name)} (PC 저장 위치: ${s.path})`))
            .join("\n"));
        }
        await api(`/api/v1/projects/${stEnc(projectId)}/tasks`, {
          method: "POST",
          body: JSON.stringify({ title, description: parts.join("\n\n"), origin: "pwa" }),
        });
        showToast(`${stName(ST_CHIEF)}에게 전달했습니다. '맡긴 일' 목록에 추가됐습니다.`);
        await stLoad();
      }
      if (fromJob && fromJob.status === "done") {
        st.acked.add(fromJob.id);
        stSaveAcked();
      }
      st.tab = "given";
      st.tabTouched = true;
      st.sending = false;
      stCloseModal();
      stRefresh();
      stRenderPanel(true);
    } catch (err) {
      showToast(err.message, true);
      if (btn) {
        btn.disabled = false;
        btn.textContent = btnText;
      }
    } finally {
      st.sending = false;
    }
  });

  render();
})();
