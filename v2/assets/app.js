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
    alertHost: document.getElementById("alertHost"),
    toastHost: document.getElementById("toastHost"),
    viewHost: document.getElementById("viewHost"),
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
    setTimeout(() => {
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

  async function renderHome(dash, projects) {
    els.viewHost.innerHTML = `
      <div class="stage-banner">
        <img src="/sprites/village.webp" alt="시안 2 시간시나 구 광장 기준 배경">
        <div class="stage-banner-meta">
          <strong>기준 거점: 시안 2 · 시간시나 구 광장 (무인 원화 고정)</strong>
          <span>기능 우선 완성 모드 · 모든 백엔드 API/Ledger/Worktree/Merge Gate 실시간 연동</span>
        </div>
        <a class="btn btn-brass" href="/concepts">시안 2 프리뷰 열기</a>
      </div>

      <div class="grid">
        <article class="card">
          <h2>작전 현황판</h2>
          <p>등록 프로젝트: <strong>${projects.length}</strong> · 병단 직원: <strong>${dash.employee_count}</strong></p>
          <p>병합 대기열: <strong>${dash.merge_queue_count}</strong> · 차단 경보: <strong>${(dash.blocked_runs || []).length}</strong></p>
          <p class="card-meta">모든 상태 변경은 append-only SQLite Event Ledger에 해시와 함께 기록되며 main 자동 병합은 금지됩니다.</p>
          <div class="btn-row" style="margin-top:0.6rem;">
            <button class="btn" type="button" data-goto="summary">작전 요약</button>
            <button class="btn" type="button" data-goto="council">원탁 회의</button>
            <button class="btn btn-brass" type="button" data-goto="runs">작전·병합 게이트</button>
          </div>
        </article>

        <article class="card">
          <h2>새 프로젝트 등록 (Goal v1 자동 생성)</h2>
          <form id="createProjectForm">
            <div class="form-row">
              <div class="form-field">
                <label for="projName">프로젝트명 *</label>
                <input id="projName" required placeholder="예: 쿠파스 상품 수집 엔진">
              </div>
              <div class="form-field">
                <label for="projId">프로젝트 ID (선택)</label>
                <input id="projId" placeholder="예: coupang-engine">
              </div>
            </div>
            <div class="form-field">
              <label for="projObjective">초기 목표 (Goal v1) *</label>
              <input id="projObjective" required placeholder="예: 상품 수집 파이프라인 안정화 및 회귀 테스트 통과">
            </div>
            <div class="form-row">
              <div class="form-field">
                <label for="projRepo">저장소 경로</label>
                <input id="projRepo" value=".">
              </div>
              <div class="form-field">
                <label for="projBase">기준 브랜치</label>
                <input id="projBase" value="main">
              </div>
              <div class="form-field">
                <label for="projDev">개발 브랜치</label>
                <input id="projDev" value="codex/dev">
              </div>
            </div>
            <div class="form-row">
              <div class="form-field">
                <label for="projScope">허용 범위 (쉼표 구분)</label>
                <input id="projScope" value="v2/**">
              </div>
              <div class="form-field">
                <label for="projProhibited">금지 범위 (쉼표 구분)</label>
                <input id="projProhibited" value="main,secrets">
              </div>
            </div>
            <button class="btn btn-brass" type="submit">프로젝트 + Goal v1 생성</button>
          </form>
        </article>
      </div>

      <h2 style="margin:1.2rem 0 0.6rem;">등록된 프로젝트 (${projects.length})</h2>
      <div class="grid">
        ${projects.length ? projects.map((p) => `<article class="card">
          <div class="row-header"><h3>${esc(p.name)}</h3>${badge("active")}</div>
          <p class="card-meta">${esc(p.summary)}</p>
          <p class="mono">id=${esc(p.id)} · ${esc(p.development_branch)} → ${esc(p.base_branch)}</p>
          <div class="btn-row" style="margin-top:0.5rem;">
            <button class="btn btn-sm" type="button" data-select-project="${esc(p.id)}">이 프로젝트 작전 열기</button>
          </div>
        </article>`).join("") : `<article class="card"><p>등록된 프로젝트가 없습니다. 위 폼에서 첫 프로젝트를 생성하세요.</p></article>`}
      </div>
    `;
  }

  async function renderSummary() {
    if (!state.projectId) {
      els.viewHost.innerHTML = `<article class="card"><p>먼저 지휘소 홈에서 프로젝트를 생성하거나 선택하세요.</p></article>`;
      return;
    }
    const [s, goalHistory] = await Promise.all([
      api(`/api/v1/projects/${encodeURIComponent(state.projectId)}/summary`),
      api(`/api/v1/projects/${encodeURIComponent(state.projectId)}/goals`),
    ]);
    const g = s.active_goal;
    els.viewHost.innerHTML = `
      <div class="grid">
        <article class="card">
          <div class="row-header">
            <h2>작전 요약 · ${esc(s.project.name)}</h2>
            ${badge(g ? `Goal v${g.version}` : "no_goal")}
          </div>
          <p><strong>활성 목표:</strong> ${esc(g ? g.objective : "없음")}</p>
          ${g ? `<p class="mono">허용: ${esc((g.scope || []).join(", "))} | 금지: ${esc((g.prohibited_scope || []).join(", "))}</p>
          <p class="mono">수락 기준: ${esc((g.acceptance || []).join(", "))}</p>` : ""}
          <p class="mono">Tasks: ${s.tasks.length} · Runs: ${s.runs.length} · Worktrees: ${s.worktrees.length} · Merge Queue: ${s.merge_queue.length}</p>

          <hr style="border:0;border-top:1px solid rgba(90,62,40,0.25);margin:0.8rem 0;">
          <h3>Goal 버전 이력 (${goalHistory.length})</h3>
          <div class="list" style="margin-bottom:0.75rem;">
            ${goalHistory.length ? goalHistory.map((gv) => `<div class="row-item">
              <div class="row-header">
                <strong>v${esc(gv.version)} · ${esc(gv.change_type)}</strong>
                <span class="badge">${esc(gv.created_at || "")}</span>
              </div>
              <p>${esc(gv.objective)}</p>
            </div>`).join("") : "<p>기록된 Goal 버전이 없습니다.</p>"}
          </div>
          <h3>Goal 새 버전 개정 (기존 버전 불변 보존)</h3>
          <form id="reviseGoalForm">
            <div class="form-row">
              <div class="form-field">
                <label for="goalChangeType">변경 분류</label>
                <select id="goalChangeType">
                  <option value="superseding">superseding (새 활성 목표)</option>
                  <option value="compatible">compatible (기존 호환 보완)</option>
                  <option value="ambiguous">ambiguous (모호 · 확인 필요)</option>
                </select>
              </div>
              <div class="form-field">
                <label for="goalObjectiveInput">개정 목표 문구 *</label>
                <input id="goalObjectiveInput" required placeholder="새 목표 설명을 입력하세요">
              </div>
            </div>
            <div class="form-row">
              <div class="form-field">
                <label for="goalScopeInput">허용 범위 (선택, 쉼표)</label>
                <input id="goalScopeInput" placeholder="비워두면 유지">
              </div>
              <div class="form-field">
                <label for="goalAcceptInput">수락 기준 (선택, 쉼표)</label>
                <input id="goalAcceptInput" placeholder="예: cargo test,review pass">
              </div>
            </div>
            <button class="btn" type="submit">Goal 새 버전 발행</button>
          </form>
        </article>

        <article class="card">
          <h2>새 업무 (Task) 등록</h2>
          <form id="createTaskForm">
            <div class="form-field">
              <label for="taskTitle">업무 제목 *</label>
              <input id="taskTitle" required placeholder="예: 쿠파스 수집기 타임아웃 버그 수정">
            </div>
            <div class="form-field">
              <label for="taskDesc">상세 지시</label>
              <textarea id="taskDesc" rows="3" placeholder="요구사항, 수정 대상, 검증 조건을 입력하세요"></textarea>
            </div>
            <div class="form-row">
              <div class="form-field">
                <label for="taskPolicy">정책 상태</label>
                <select id="taskPolicy">
                  <option value="auto_allowed">auto_allowed</option>
                  <option value="approval_pending">approval_pending</option>
                  <option value="ask_user">ask_user</option>
                  <option value="blocked">blocked</option>
                </select>
              </div>
              <div class="form-field">
                <label for="taskReqHash">요청 해시 (선택 · 중복 방지)</label>
                <input id="taskReqHash" placeholder="비워두면 자동 생성">
              </div>
            </div>
            <button class="btn btn-brass" type="submit">업무 등록</button>
          </form>

          <hr style="border:0;border-top:1px solid rgba(90,62,40,0.25);margin:0.8rem 0;">
          <h3>Goal Version 이력 (${s.goals.length})</h3>
          <div class="list">${s.goals.map((ver) => `<div class="row-item">
            <div class="row-header"><strong>v${ver.version} (${esc(ver.change_type)})</strong>${badge(ver.is_active ? "confirmed" : "stale")}</div>
            <div>${esc(ver.objective)}</div>
          </div>`).join("")}</div>
        </article>
      </div>

      <article class="card" style="margin-top:1rem;">
        <h2>프로젝트 업무 (Tasks · ${s.tasks.length})</h2>
        <div class="list">${s.tasks.length ? s.tasks.map((t) => `<div class="row-item">
          <div class="row-header">
            <strong>${esc(t.title)}</strong>
            <div class="btn-row">${badge(t.state)}${badge(t.policy_state)}</div>
          </div>
          <p class="card-meta">${esc(t.description || "(설명 없음)")}</p>
          <p class="mono">task_id=${esc(t.id)} · origin=${esc(t.origin)} · goal=${esc(t.goal_version_id.slice(0, 8))}</p>
          <div class="btn-row" style="margin-top:0.45rem;">
            <button class="btn btn-sm" type="button" data-council-agree="${esc(t.id)}">원탁 합의 실행</button>
            <button class="btn btn-sm" type="button" data-council-disagree="${esc(t.id)}">원탁 불일치(한지 소집)</button>
            <button class="btn btn-sm btn-brass" type="button" data-council-live="${esc(t.id)}">실제 3자 라이브 원탁</button>
            <button class="btn btn-sm" type="button" data-exec-worker="${esc(t.id)}">격리 Worker 실행</button>
          </div>
        </div>`).join("") : "<p>등록된 업무가 없습니다. 위 폼에서 첫 업무를 등록하세요.</p>"}</div>
      </article>
    `;
  }

  async function renderCouncil() {
    if (!state.projectId) {
      els.viewHost.innerHTML = `<article class="card"><p>먼저 프로젝트를 선택하세요.</p></article>`;
      return;
    }
    const [summary, sessions] = await Promise.all([
      api(`/api/v1/projects/${encodeURIComponent(state.projectId)}/summary`),
      api(`/api/v1/projects/${encodeURIComponent(state.projectId)}/councils`),
    ]);
    const tasks = summary.tasks || [];
    els.viewHost.innerHTML = `
      <article class="card" style="margin-bottom:1rem;">
        <h2>원탁 회의 소집 (Elvin GPT-6.1 Sol · Levi DeepSeek 4.1 Flash · Hange Kimi 3.1 Pro)</h2>
        <p class="card-meta">Elvin과 Levi가 동일한 frozen packet으로 독립 분석하며, 의견 불일치 시에만 Hange가 최대 1라운드 참여합니다.</p>
        ${tasks.length ? `<form id="councilTriggerForm" class="form-row" style="align-items:end;">
          <div class="form-field">
            <label for="councilTaskSelect">대상 업무 (Task)</label>
            <select id="councilTaskSelect">${tasks.map((t) => `<option value="${esc(t.id)}">${esc(t.title)} (${esc(t.id.slice(0, 8))})</option>`).join("")}</select>
          </div>
          <div class="form-field">
            <label for="councilModeSelect">실행 모드</label>
            <select id="councilModeSelect">
              <option value="agree">Fixture · 합의 (Hange 생략)</option>
              <option value="disagree">Fixture · 불일치 (Hange 1라운드 토론)</option>
              <option value="live">Live 3자 실제 모델 호출 (Dry-Run)</option>
            </select>
          </div>
          <div class="form-field">
            <button class="btn btn-brass" type="submit">원탁 회의 실행</button>
          </div>
        </form>` : `<p>먼저 [작전 요약] 탭에서 업무(Task)를 등록하세요.</p>`}
      </article>

      <article class="card">
        <h2>원탁 회의 기록 (${sessions.length})</h2>
        <div class="list">${sessions.length ? sessions.map((c) => `<div class="row-item">
          <div class="row-header">
            <strong>Session ${esc(c.id.slice(0, 8))} · Task ${esc(c.task_id.slice(0, 8))}</strong>
            <div class="btn-row">${badge(c.mode)}${badge(c.hange_called ? "disagree" : "confirmed")}</div>
          </div>
          <p class="mono">packet_hash=${esc(c.packet_hash.slice(0, 16))} · hange_called=${c.hange_called} · rounds=${c.hange_rounds}</p>
          <details>
            <summary>Elvin 최종 결정 & 위원별 독립 의견 (${(c.opinions || []).length}건) · Provider 감사 (${(c.attempts || []).length}건)</summary>
            <p class="card-meta" style="margin-top:0.4rem;"><strong>최종 결정:</strong></p>
            <pre class="code-box">${esc(c.final_decision_json || "미결정")}</pre>
            ${(c.opinions || []).map((op) => `<p class="card-meta"><strong>${esc(op.actor)}</strong> (packet=${esc(op.packet_hash.slice(0, 10))})</p><pre class="code-box">${esc(op.opinion_json)}</pre>`).join("")}
            ${(c.attempts || []).length ? `<p class="card-meta"><strong>Provider 호출 감사:</strong></p><pre class="code-box">${esc(JSON.stringify(c.attempts, null, 2))}</pre>` : ""}
          </details>
        </div>`).join("") : "<p>기록된 원탁 회의 세션이 없습니다.</p>"}</div>
      </article>
    `;
  }

  async function renderRoster() {
    const [emps, handovers, assignments, summary] = await Promise.all([
      api("/api/v1/employees"),
      api("/api/v1/handovers"),
      api("/api/v1/assignments"),
      state.projectId ? api(`/api/v1/projects/${encodeURIComponent(state.projectId)}/summary`) : Promise.resolve({ runs: [], tasks: [] }),
    ]);
    const runs = summary.runs || [];
    const tasks = summary.tasks || [];

    els.viewHost.innerHTML = `
      <div class="grid">
        <article class="card">
          <h2>병단 직원 등록</h2>
          <form id="createEmployeeForm">
            <div class="form-row">
              <div class="form-field"><label for="empId">직원 ID *</label><input id="empId" required placeholder="예: jean"></div>
              <div class="form-field"><label for="empName">표시 이름 *</label><input id="empName" required placeholder="예: 장 키르슈타인"></div>
            </div>
            <div class="form-row">
              <div class="form-field">
                <label for="empProvider">기본 Provider</label>
                <select id="empProvider" class="js-provider-select">
                  ${providerOptionsHtml("openai-codex")}
                </select>
              </div>
              <div class="form-field">
                <label for="empModel">기본 모델 *</label>
                <select id="empModel" class="js-model-select">${modelOptionsHtml("openai-codex", "gpt-6.2-sol")}</select>
                <input id="empModelCustom" class="custom-model-input" placeholder="직접 모델 ID 입력" style="display:none;">
              </div>
              <div class="form-field">
                <label for="empReason">추론 강도</label>
                <select id="empReason"><option value="high">high</option><option value="xhigh">xhigh</option><option value="medium">medium</option><option value="low">low</option><option value="standard">standard</option></select>
              </div>
            </div>
            <div class="form-field"><label for="empCaps">역량 (쉼표 구분)</label><input id="empCaps" value="rust,backend,testing"></div>
            <button class="btn btn-brass" type="submit">직원 등록</button>
          </form>
        </article>

        <article class="card">
          <h2>프로젝트 배정 (4단계 모델 Override)</h2>
          ${state.projectId && emps.length ? `<form id="createAssignForm">
            <div class="form-row">
              <div class="form-field">
                <label for="assignEmp">직원</label>
                <select id="assignEmp">${emps.map((e) => `<option value="${esc(e.id)}">${esc(e.display_name)} (${esc(e.id)})</option>`).join("")}</select>
              </div>
              <div class="form-field">
                <label for="assignTask">특정 업무 (선택)</label>
                <select id="assignTask"><option value="">프로젝트 전체 배정</option>${tasks.map((t) => `<option value="${esc(t.id)}">${esc(t.title)}</option>`).join("")}</select>
              </div>
            </div>
            <div class="form-row">
              <div class="form-field"><label for="assignProv">Provider Override (선택)</label><select id="assignProv" class="js-provider-select" data-allow-empty="1">${providerOptionsHtml("", true)}</select></div>
              <div class="form-field">
                <label for="assignModel">Model Override (선택)</label>
                <select id="assignModel" class="js-model-select" data-allow-empty="1">${modelOptionsHtml("", "", true)}</select>
                <input id="assignModelCustom" class="custom-model-input" placeholder="직접 모델 ID 입력" style="display:none;">
              </div>
              <div class="form-field"><label for="assignScope">허용 Scope</label><input id="assignScope" value="v2/**"></div>
            </div>
            <button class="btn" type="submit">배정 저장</button>
          </form>` : `<p class="card-meta">프로젝트와 직원이 모두 있어야 배정할 수 있습니다.</p>`}
          <div class="list" style="margin-top:0.75rem;">
            ${assignments.map((a) => `<div class="row-item">
              <div class="row-header"><strong>${esc(a.project_id)} · ${esc(a.employee_id)} (rev ${a.revision})</strong>${badge(a.status)}</div>
              <p class="mono">override=${esc(a.provider_override || "-")}/${esc(a.model_override || "-")} · scope=${esc((a.scope || []).join(","))}</p>
            </div>`).join("") || `<p class="card-meta">기록된 배정이 없습니다.</p>`}
          </div>
        </article>
      </div>

      <div class="grid" style="margin-top:1rem;">
        <article class="card">
          <div class="row-header" style="margin-bottom:0.5rem;">
            <h2>병단 명부 & 모델 자유 교체 (${emps.length})</h2>
            <div class="btn-row">
              <button class="btn btn-sm" type="button" id="toggleAllEmpsBtn">전체 펼치기</button>
              <button class="btn btn-sm btn-brass" type="button" id="seedCouncilLeadsBtn">팀장 3명 등록</button>
            </div>
          </div>
          <p class="card-meta">직원을 클릭해 펼친 뒤 Provider를 바꾸면 해당 최신 모델 목록이 자동으로 연동됩니다.</p>
          <div class="list">${emps.map((e) => {
            const isLead = ["elvin", "levi", "hange"].includes(e.id);
            const avatar = avatarUrlFor(e.id);
            return `<details class="emp-accordion ${isLead ? "emp-lead" : ""}">
            <summary class="emp-summary">
              <img class="emp-avatar" src="${esc(avatar)}" alt="${esc(e.display_name)}" loading="lazy">
              <div class="emp-summary-info">
                <div class="emp-summary-title">
                  ${isLead ? `<span class="badge badge-warn">★ 원탁 팀장</span>` : ""}
                  <span>${esc(e.display_name)}</span>
                  <span class="card-meta">(${esc(e.id)})</span>
                </div>
                <div class="emp-summary-sub">${esc(e.default_provider)} / ${esc(e.default_model_id)} (${esc(e.default_reasoning_effort)}) · 활성 ${e.active_run_count} / 누적 ${e.total_run_count}</div>
              </div>
              <div class="emp-summary-right">
                ${badge(e.availability)}
                <span class="emp-chevron">▼</span>
              </div>
            </summary>
            <div class="emp-body">
              <p class="card-meta" style="margin:0 0 0.45rem;">역량: ${esc((e.capabilities || []).join(", ") || "-")}</p>
              <form class="emp-update-form form-row" data-emp-id="${esc(e.id)}" style="align-items:end;">
                <div class="form-field">
                  <label>Provider</label>
                  <select name="default_provider" class="js-provider-select">${providerOptionsHtml(e.default_provider)}</select>
                </div>
                <div class="form-field">
                  <label>Model ID</label>
                  <select name="default_model_id" class="js-model-select">${modelOptionsHtml(e.default_provider, e.default_model_id)}</select>
                  <input name="custom_model_id" class="custom-model-input" placeholder="직접 모델 ID 입력" style="display:none;">
                </div>
                <div class="form-field"><label>추론 강도</label>
                  <select name="default_reasoning_effort">
                    <option value="xhigh" ${e.default_reasoning_effort === "xhigh" ? "selected" : ""}>xhigh</option>
                    <option value="high" ${e.default_reasoning_effort === "high" ? "selected" : ""}>high</option>
                    <option value="medium" ${e.default_reasoning_effort === "medium" ? "selected" : ""}>medium</option>
                    <option value="low" ${e.default_reasoning_effort === "low" ? "selected" : ""}>low</option>
                    <option value="standard" ${e.default_reasoning_effort === "standard" ? "selected" : ""}>standard</option>
                  </select>
                </div>
                <div class="form-field"><label>상태</label>
                  <select name="availability">
                    <option value="available" ${e.availability === "available" ? "selected" : ""}>available</option>
                    <option value="busy" ${e.availability === "busy" ? "selected" : ""}>busy</option>
                    <option value="paused" ${e.availability === "paused" ? "selected" : ""}>paused</option>
                  </select>
                </div>
                <button class="btn btn-sm btn-brass" type="submit">변경 저장</button>
              </form>
            </div>
          </details>`;
          }).join("")}</div>
        </article>

        <article class="card">
          <h2>인수인계 (6단계 Handover · ${handovers.length})</h2>
          ${runs.length && emps.length ? `<form id="createHandoverForm" style="margin-bottom:0.8rem;">
            <div class="form-row">
              <div class="form-field">
                <label for="hoRun">원본 Run</label>
                <select id="hoRun">${runs.map((r) => `<option value="${esc(r.id)}">${esc(r.id.slice(0, 8))} · ${esc(r.employee_id)} (${esc(r.state)})</option>`).join("")}</select>
              </div>
              <div class="form-field">
                <label for="hoTo">인수 직원</label>
                <select id="hoTo">${emps.map((e) => `<option value="${esc(e.id)}">${esc(e.display_name)} (${esc(e.id)})</option>`).join("")}</select>
              </div>
            </div>
            <div class="form-row">
              <div class="form-field"><label for="hoPending">미완료 항목 (쉼표)</label><input id="hoPending" value="남은 테스트 보강"></div>
              <div class="form-field"><label for="hoNext">다음 검증 명령</label><input id="hoNext" value="cargo test --locked"></div>
            </div>
            <button class="btn" type="submit">인수인계 패키지 발행</button>
          </form>` : `<p class="card-meta">Run과 직원이 있으면 인수인계를 발행할 수 있습니다.</p>`}
          <div class="list">${handovers.length ? handovers.map((h) => `<div class="row-item">
            <div class="row-header"><strong>${esc(h.from_employee_id)} → ${esc(h.to_employee_id)}</strong>${badge(h.status)}</div>
            <p class="mono">from_run=${esc(h.from_run_id.slice(0, 8))} · to_run=${esc(h.to_run_id ? h.to_run_id.slice(0, 8) : "-")}</p>
            ${h.status === "pending_acceptance" ? `<button class="btn btn-sm btn-brass" data-accept-ho="${esc(h.id)}" data-actor="${esc(h.to_employee_id)}">6단계 인수 수락 (새 Run 생성)</button>` : ""}
          </div>`).join("") : "<p>대기 중인 인수인계가 없습니다.</p>"}</div>
        </article>
      </div>
    `;
  }

  async function renderRuns() {
    if (!state.projectId) {
      els.viewHost.innerHTML = `<article class="card"><p>먼저 프로젝트를 선택하세요.</p></article>`;
      return;
    }
    const [summary, emps, queue] = await Promise.all([
      api(`/api/v1/projects/${encodeURIComponent(state.projectId)}/summary`),
      api("/api/v1/employees"),
      api("/api/v1/merge-queue"),
    ]);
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
            ${q.status === "approved" ? `<form class="record-merged-form form-row" data-mq-id="${esc(q.id)}" style="margin-top:0.4rem;align-items:end;">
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

      const mainEl = document.getElementById("appMain");
      if (mainEl) mainEl.classList.toggle("stage-mode", state.view === "village");
      document.body.classList.toggle("stage-mode", state.view === "village");

      if (state.view === "village") await renderVillage();
      else if (state.view === "home") await renderHome(dash, projects);
      else if (state.view === "summary") await renderSummary();
      else if (state.view === "council") await renderCouncil();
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
  els.refreshBtn.addEventListener("click", render);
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
      if (btn.id === "toggleAllEmpsBtn") {
        const cards = Array.from(els.viewHost.querySelectorAll("details.emp-accordion"));
        const anyClosed = cards.some((d) => !d.open);
        cards.forEach((d) => { d.open = anyClosed; });
        btn.textContent = anyClosed ? "전체 접기" : "전체 펼치기";
        return;
      }
      if (btn.id === "seedCouncilLeadsBtn") {
        await api("/api/v1/employees/seed-council", { method: "POST", body: "{}" });
        showToast("팀장 3명(엘빈·리바이·한지) 명부 등록 완료!");
        await renderRoster();
        return;
      }
      if (btn.dataset.goto) {
        switchView(btn.dataset.goto);
        return;
      }
      if (btn.dataset.selectProject) {
        state.projectId = btn.dataset.selectProject;
        state.selectedRunId = "";
        switchView("summary");
        return;
      }
      if (btn.dataset.selectRun) {
        state.selectedRunId = btn.dataset.selectRun;
        await renderRuns();
        return;
      }
      if (btn.dataset.councilAgree || btn.dataset.councilDisagree) {
        const taskId = btn.dataset.councilAgree || btn.dataset.councilDisagree;
        const mode = btn.dataset.councilAgree ? "agree" : "disagree";
        await api(`/api/v1/tasks/${encodeURIComponent(taskId)}/council`, {
          method: "POST",
          body: JSON.stringify({ mode }),
        });
        showToast(`원탁 회의 (${mode}) 완료!`);
        switchView("council");
        return;
      }
      if (btn.dataset.councilLive) {
        showToast("실제 3자 원탁 회의(Elvin·Levi·Hange) 호출 중...");
        await api(`/api/v1/tasks/${encodeURIComponent(btn.dataset.councilLive)}/council/dry-run`, {
          method: "POST",
          body: "{}",
        });
        showToast("실제 3자 라이브 원탁 회의 완료!");
        switchView("council");
        return;
      }
      if (btn.dataset.execWorker) {
        showToast("격리 Worktree Worker 실행 중...");
        const rep = await api(`/api/v1/tasks/${encodeURIComponent(btn.dataset.execWorker)}/execute`, {
          method: "POST",
          body: JSON.stringify({ executor: "deterministic", enqueue_merge_queue: true, run_cargo_checks: false }),
        });
        showToast(`Worker 완료: ${rep.final_state}`);
        switchView("runs");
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
        showToast("인수인계 6단계 수락 완료 (새 Run 생성됨)!");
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
      if (form.id === "createProjectForm") {
        const p = await api("/api/v1/projects", {
          method: "POST",
          body: JSON.stringify({
            project_id: document.getElementById("projId").value.trim() || null,
            name: document.getElementById("projName").value.trim(),
            objective: document.getElementById("projObjective").value.trim(),
            repository_root: document.getElementById("projRepo").value.trim() || ".",
            base_branch: document.getElementById("projBase").value.trim() || "main",
            development_branch: document.getElementById("projDev").value.trim() || "codex/dev",
            summary: document.getElementById("projObjective").value.trim(),
            scope: csvList(document.getElementById("projScope").value),
            prohibited_scope: csvList(document.getElementById("projProhibited").value),
            constraints: ["SQLite-first", "no auto main merge"],
            acceptance: ["cargo test", "review pass"],
          }),
        });
        state.projectId = p.id;
        showToast(`프로젝트 '${p.name}' 생성 완료!`);
        switchView("summary");
        return;
      }
      if (form.id === "reviseGoalForm") {
        const g = await api(`/api/v1/projects/${encodeURIComponent(state.projectId)}/goals/revise`, {
          method: "POST",
          body: JSON.stringify({
            change_type: document.getElementById("goalChangeType").value,
            objective: document.getElementById("goalObjectiveInput").value.trim(),
            scope: csvList(document.getElementById("goalScopeInput").value).length ? csvList(document.getElementById("goalScopeInput").value) : null,
            acceptance: csvList(document.getElementById("goalAcceptInput").value).length ? csvList(document.getElementById("goalAcceptInput").value) : null,
          }),
        });
        showToast(`Goal v${g.version} (${g.change_type}) 발행 완료!`);
        await renderSummary();
        return;
      }
      if (form.id === "createTaskForm") {
        const t = await api(`/api/v1/projects/${encodeURIComponent(state.projectId)}/tasks`, {
          method: "POST",
          body: JSON.stringify({
            title: document.getElementById("taskTitle").value.trim(),
            description: document.getElementById("taskDesc").value.trim(),
            policy_state: document.getElementById("taskPolicy").value,
            request_hash: document.getElementById("taskReqHash").value.trim() || null,
          }),
        });
        showToast(`업무 '${t.title}' 등록 완료!`);
        await renderSummary();
        return;
      }
      if (form.id === "councilTriggerForm") {
        const taskId = document.getElementById("councilTaskSelect").value;
        const mode = document.getElementById("councilModeSelect").value;
        if (mode === "live") {
          showToast("실제 3자 라이브 원탁 회의 호출 중...");
          await api(`/api/v1/tasks/${encodeURIComponent(taskId)}/council/dry-run`, { method: "POST", body: "{}" });
        } else {
          await api(`/api/v1/tasks/${encodeURIComponent(taskId)}/council`, { method: "POST", body: JSON.stringify({ mode }) });
        }
        showToast(`원탁 회의 (${mode}) 완료!`);
        await renderCouncil();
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
      if (form.id === "createAssignForm") {
        const rawAssignModel = document.getElementById("assignModel").value;
        const resolvedAssignModel = rawAssignModel === "__custom__"
          ? document.getElementById("assignModelCustom").value.trim()
          : rawAssignModel.trim();
        await api(`/api/v1/projects/${encodeURIComponent(state.projectId)}/assignments`, {
          method: "POST",
          body: JSON.stringify({
            employee_id: document.getElementById("assignEmp").value,
            task_id: document.getElementById("assignTask").value || null,
            provider_override: document.getElementById("assignProv").value.trim() || null,
            model_override: resolvedAssignModel || null,
            scope: csvList(document.getElementById("assignScope").value),
          }),
        });
        showToast("프로젝트 배정 등록 완료!");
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
        showToast("인수인계 패키지 발행 완료!");
        await renderRoster();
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
  const ST_DECISION_KO = { proceed: "진행", revise: "수정 후 진행", reject: "반려", block: "차단", hold: "보류" };
  const ST_VERDICT_KO = { pass: "통과", fail: "불합격", reject: "반려", rejected: "반려" };
  const ST_MERGE_KO = { queued: "병합 대기열 등록", approved: "병합 승인됨", merged: "병합 완료", rejected: "병합 반려" };
  const ST_STEPS = ["지시 접수", "원탁 회의", "출격·작업", "검수", "완료"];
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

  async function stLoad() {
    const dash = await api("/api/v1/dashboard");
    state.dashboard = dash;
    const projects = dash.projects || [];
    const [employees, assignments, per] = await Promise.all([
      api("/api/v1/employees"),
      api("/api/v1/assignments").catch(() => []),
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

  function stCounts() {
    const c = { waiting: 0, working: 0, done: 0, need: 0, stuck: 0 };
    st.jobs.forEach((j) => {
      c[j.status] += 1;
      if (j.status === "done" && !st.acked.has(j.id)) c.need += 1;
      if (j.stuck) c.stuck += 1;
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
      <button type="button" class="st-pill" data-st="tab" data-tab="waiting">대기중 <b>${c.waiting}</b>${c.stuck ? `<i class="st-dot st-dot-red">막힘 ${c.stuck}</i>` : ""}</button>
      <button type="button" class="st-pill" data-st="tab" data-tab="working">진행 중 업무 <b>${c.working}</b></button>
      <button type="button" class="st-pill ${c.need ? "is-hot" : ""}" data-st="tab" data-tab="done">완료 <b>${c.done}</b>${c.need ? `<i class="st-dot">확인 필요 ${c.need}</i>` : ""}</button>
      ${st.demo ? `<button type="button" class="st-pill st-pill-demo" data-st="demo">시연: 일 시키기</button>` : ""}`;
    st.dom.panelTab.innerHTML = `‹ 상태창${c.need ? `<i class="st-dot">확인 필요 ${c.need}</i>` : ""}`;
    stRenderDate();
    stRenderToday();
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

  // 오늘의 주요 업무: 오늘 시킨 일 + 아직 안 끝난 일 + 끝났지만 확인 안 한 일. 급한 순서로 몇 줄만 보여 준다.
  function stTodayJobs() {
    const now = new Date();
    const dayStart = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
    const isToday = (j) => Number(j.createdAt) / 1000 >= dayStart;
    const rank = (j) => (j.status === "working" ? 0 : j.stuck ? 1 : j.status === "done" && !st.acked.has(j.id) ? 2 : j.status === "waiting" ? 3 : 4);
    return st.jobs
      .filter((j) => j.status !== "done" || !st.acked.has(j.id) || isToday(j))
      .sort((a, b) => rank(a) - rank(b) || Number(b.createdAt) - Number(a.createdAt));
  }

  function stRenderToday() {
    const all = stTodayJobs();
    const rows = all.slice(0, 5);
    const sig = JSON.stringify(rows.map((j) => [j.id, j.status, j.stuck, st.acked.has(j.id), Math.floor(j.progress), j.title])) + all.length;
    if (sig === st.todaySig) return;
    st.todaySig = sig;
    const box = (j) => {
      if (j.status === "done") return '<svg class="st-check is-done" viewBox="0 0 16 16" aria-hidden="true"><rect x="1.5" y="1.5" width="13" height="13" rx="2.5"/><path d="M4.5 8.2l2.4 2.4 4.6-5"/></svg>';
      if (j.stuck) return '<svg class="st-check is-stuck" viewBox="0 0 16 16" aria-hidden="true"><rect x="1.5" y="1.5" width="13" height="13" rx="2.5"/><path d="M8 4.5v4.2M8 11.3v.2"/></svg>';
      return '<svg class="st-check" viewBox="0 0 16 16" aria-hidden="true"><rect x="1.5" y="1.5" width="13" height="13" rx="2.5"/></svg>';
    };
    const note = (j) => {
      if (j.status === "working") return `<em>${Math.floor(j.progress)}%</em>`;
      if (j.stuck) return '<em class="st-stuck">막힘</em>';
      if (j.status === "done") return st.acked.has(j.id) ? "" : '<em class="st-need">확인 필요</em>';
      return "<em>대기</em>";
    };
    st.dom.today.innerHTML = `
      <h3><svg viewBox="0 0 16 16" aria-hidden="true"><path d="M8 1.5l1.9 4 4.4.5-3.3 3 .9 4.3L8 11.2l-3.9 2.1.9-4.3-3.3-3 4.4-.5z" fill="currentColor"/></svg>오늘의 주요 업무</h3>
      ${rows.length ? `<ul>${rows.map((j) => {
        const emp = stEmp(j.employeeId);
        return `<li><button type="button" data-st="open" data-job="${esc(j.id)}" title="${esc(j.projectName)} · ${esc(emp ? stShortName(emp) : "미배정")} — 눌러서 내용 보기">${box(j)}<span>${esc(stPlainTitle(j))}</span>${note(j)}</button></li>`;
      }).join("")}</ul>` : '<p>오늘 챙길 일이 없습니다.</p>'}
      ${all.length > rows.length ? `<button type="button" class="st-today-more" data-st="tab" data-tab="${rows[0] ? rows[0].status : "working"}">외 ${all.length - rows.length}건 더 보기</button>` : ""}`;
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
    const rows = st.jobs.filter((j) => j.status === tab);
    const ts = (j) => Number(j.createdAt) || 0;
    if (tab === "waiting") rows.sort((a, b) => Number(b.stuck) - Number(a.stuck) || ts(b) - ts(a));
    else if (tab === "working") rows.sort((a, b) => b.progress - a.progress);
    else rows.sort((a, b) => Number(st.acked.has(a.id)) - Number(st.acked.has(b.id)) || ts(b) - ts(a));
    return rows;
  }

  function stRowSide(j) {
    if (j.status === "working") {
      const pct = Math.floor(j.progress);
      return `<i class="st-bar"><u style="width:${pct}%"></u></i><em class="st-pct">${pct}%</em>`;
    }
    if (j.status === "done") {
      return st.acked.has(j.id) ? `<span class="st-muted">확인함</span>` : `<span class="st-need">확인 필요</span>`;
    }
    return j.stuck ? `<span class="st-stuck">막힘</span>` : `<span class="st-muted">대기</span>`;
  }

  function stRenderPanel(force) {
    if (st.openJobId || st.openEmpId) {
      if (force) stRenderDetail();
      return;
    }
    const c = stCounts();
    if (!st.tabTouched) st.tab = c.need ? "done" : c.working ? "working" : c.waiting ? "waiting" : "done";
    const rows = stRowsFor(st.tab);
    const sig = JSON.stringify([st.tab, c, rows.map((j) => [j.id, j.stuck, st.acked.has(j.id), j.title, j.employeeId])]);
    if (!force && sig === st.listSig) {
      stPatchProgress();
      return;
    }
    st.listSig = sig;
    const tabBtn = (id, label, n, extra) =>
      `<button type="button" class="st-tab" role="tab" data-st="tab" data-tab="${id}" aria-selected="${st.tab === id}">${label} <b>${n}</b>${extra || ""}</button>`;
    const empty = { waiting: "대기 중인 지시가 없습니다.", working: "지금 일하는 대원이 없습니다.", done: "완료된 일이 없습니다." }[st.tab];
    st.dom.panel.innerHTML = `
      <div class="st-panel-in">
        <header class="st-panel-head"><h2>작전 상태창</h2><span>시킨 일 ${st.jobs.length}건</span><button type="button" class="st-panel-close" data-st="panel-toggle" title="상태창을 접고 마을을 넓게 봅니다">접기 ›</button></header>
        <div class="st-tabs" role="tablist" aria-label="작업 상태">
          ${tabBtn("waiting", "대기중", c.waiting, c.stuck ? `<i class="st-dot st-dot-red">${c.stuck}</i>` : "")}
          ${tabBtn("working", "일하는 중", c.working)}
          ${tabBtn("done", "완료", c.done, c.need ? `<i class="st-dot">${c.need}</i>` : "")}
        </div>
        <ul class="st-rows">
          ${rows.length ? rows.map((j) => {
            const emp = stEmp(j.employeeId);
            const cls = j.status === "done" && !st.acked.has(j.id) ? "need" : j.stuck ? "stuck" : "";
            return `<li><button type="button" class="st-row ${cls}" data-st="open" data-job="${esc(j.id)}" title="${esc(j.projectName)} · ${esc(j.title)}">
              ${stAvatar(j.employeeId, 30, 22, "st-row-av")}
              <span class="st-row-name">${esc(emp ? stShortName(emp) : "미배정")}</span>
              <span class="st-row-proj">${esc(j.projectName)}</span>
              <span class="st-row-title">${esc(j.title)}</span>
              <span class="st-row-side">${stRowSide(j)}</span>
            </button></li>`;
          }).join("") : `<li class="st-empty-row">${empty}</li>`}
        </ul>
      </div>`;
  }

  function stPatchProgress() {
    st.jobs.forEach((j) => {
      if (j.status !== "working") return;
      const row = st.dom.panel.querySelector(`.st-row[data-job="${CSS.escape(j.id)}"]`);
      if (!row) return;
      const pct = Math.floor(j.progress);
      const bar = row.querySelector(".st-bar u");
      const txt = row.querySelector(".st-pct");
      if (bar) bar.style.width = `${pct}%`;
      if (txt) txt.textContent = `${pct}%`;
    });
  }

  function stStatusBadge(j) {
    if (j.status === "working") return `<span class="badge badge-warn">▲ 일하는 중</span>`;
    if (j.status === "done") return `<span class="badge badge-ok">✓ 완료</span>`;
    return j.stuck ? `<span class="badge badge-blocked">! 막힘</span>` : `<span class="badge badge-info">• 대기중</span>`;
  }

  function stReorderForm(projectId, placeholder) {
    const opts = st.projects
      .map((p) => `<option value="${esc(p.id)}" ${p.id === projectId ? "selected" : ""}>${esc(p.name)}</option>`)
      .join("");
    return `<form id="stReorderForm" class="st-form">
      <h4>이어서 일 시키기</h4>
      <label class="sr-only" for="stReorderProject">프로젝트</label>
      <select id="stReorderProject" name="project_id">${opts}</select>
      <label class="sr-only" for="stReorderText">지시 내용</label>
      <textarea id="stReorderText" name="text" rows="3" required placeholder="${esc(placeholder)}"></textarea>
      <button type="submit" class="btn btn-brass">지시 등록</button>
      <p class="st-hint">첫 줄이 제목이 되고, 대기중 목록에 한 줄로 추가됩니다.</p>
    </form>`;
  }

  function stRenderDetail() {
    if (st.openEmpId) {
      const emp = stEmp(st.openEmpId);
      if (!emp) {
        st.openEmpId = "";
        stRenderPanel(true);
        return;
      }
      const mine = st.jobs.filter((j) => j.employeeId === emp.id);
      const projIds = Object.keys(st.owner).filter((pid) => st.owner[pid] === emp.id);
      const projNames = st.projects.filter((p) => projIds.includes(p.id)).map((p) => p.name);
      st.dom.panel.innerHTML = `
        <div class="st-panel-in st-detail">
          <header class="st-panel-head"><button type="button" class="st-back" data-st="back">← 목록</button><span>대원 정보</span></header>
          <div class="st-detail-body">
            <div class="st-emp">${stAvatar(emp.id, 72, 54, "st-emp-av")}<div><h3>${esc(emp.display_name)}</h3>
              <p class="st-meta">${esc(emp.default_provider)} · ${esc(emp.default_model_id)}</p>
              <p class="st-meta">담당: ${esc(projNames.join(", ") || "미배정")}</p></div></div>
            <h4>맡은 일 (${mine.length})</h4>
            <ul class="st-rows st-rows-inline">${mine.length ? mine.map((j) => `<li><button type="button" class="st-row" data-st="open" data-job="${esc(j.id)}">
              <span class="st-row-title">${esc(j.title)}</span><span class="st-row-side">${stRowSide(j)}</span></button></li>`).join("") : `<li class="st-empty-row">아직 맡은 일이 없습니다.</li>`}</ul>
            ${stReorderForm(projIds[0] || (st.projects[0] && st.projects[0].id) || "", `${stShortName(emp)}에게 시킬 일을 적어 주세요`)}
          </div>
        </div>`;
      return;
    }
    const j = st.jobs.find((x) => x.id === st.openJobId);
    if (!j) {
      st.openJobId = "";
      stRenderPanel(true);
      return;
    }
    const emp = stEmp(j.employeeId);
    const pct = Math.floor(j.progress);
    const acked = st.acked.has(j.id);
    st.dom.panel.innerHTML = `
      <div class="st-panel-in st-detail">
        <header class="st-panel-head"><button type="button" class="st-back" data-st="back">← 목록</button>${stStatusBadge(j)}</header>
        <div class="st-detail-body">
          <h3>${esc(j.title)}</h3>
          <p class="st-meta">${stAvatar(j.employeeId, 30, 22, "st-row-av")} ${esc(emp ? emp.display_name : "미배정")} · ${esc(j.projectName)} · ${esc(stTimeAgo(j.createdAt))}</p>
          <ol class="st-steps">${ST_STEPS.map((s, i) => `<li class="${i < j.step || j.status === "done" ? "is-done" : i === j.step ? (j.stuck ? "is-stuck" : "is-now") : ""}">${s}</li>`).join("")}</ol>
          <div class="st-progress"><i class="st-bar st-bar-big"><u style="width:${pct}%"></u></i><strong>${pct}%</strong></div>
          <p class="st-stage-label ${j.stuck ? "st-stuck" : ""}">${esc(j.stageLabel)}</p>
          ${j.description ? `<h4>지시 내용</h4><p class="st-text">${esc(j.description)}</p>` : ""}
          <div id="stDetailExtra">${j.demo ? `<p class="st-hint">시연용 가상 작업입니다. 실제 실행·원장 기록은 없습니다.</p>` : `<p class="st-hint">결과를 불러오는 중...</p>`}</div>
          <div class="btn-row st-actions">
            ${j.status === "done" ? `<button type="button" class="btn ${acked ? "" : "btn-brass"}" data-st="ack" data-job="${esc(j.id)}">${acked ? "확인 취소" : "확인 완료"}</button>` : ""}
            ${j.runId ? `<button type="button" class="btn" data-st="goto-run" data-run="${esc(j.runId)}" data-project="${esc(j.projectId)}">작전·병합에서 열기</button>` : ""}
          </div>
          ${stReorderForm(j.projectId, j.status === "done" ? "결과 확인했으면 다음 지시를 적어 주세요" : "추가로 시킬 일을 적어 주세요")}
        </div>
      </div>`;
    if (!j.demo) stLoadDetailExtra(j);
  }

  async function stLoadDetailExtra(j) {
    let html = "";
    try {
      const [detail, councils] = await Promise.all([
        j.runId ? api(`/api/v1/runs/${stEnc(j.runId)}`) : Promise.resolve(null),
        api(`/api/v1/projects/${stEnc(j.projectId)}/councils`).catch(() => []),
      ]);
      if (detail) {
        const art = (detail.artifacts || [])[detail.artifacts.length - 1];
        const rev = (detail.reviews || [])[detail.reviews.length - 1];
        const mq = detail.merge_queue_item;
        let summary = "";
        try {
          summary = art && art.fixture_payload_json ? JSON.parse(art.fixture_payload_json).summary || "" : "";
        } catch (_) {}
        html += `<h4>결과</h4><dl class="st-dl">
          ${summary ? `<dt>요약</dt><dd>${esc(summary)}</dd>` : ""}
          ${art ? `<dt>테스트</dt><dd>${esc(art.test_command || "-")} → ${Number(art.test_exit_code) === 0 ? "통과" : `종료코드 ${esc(art.test_exit_code)}`}</dd>` : `<dt>결과물</dt><dd>아직 제출된 결과물이 없습니다.</dd>`}
          ${rev ? `<dt>검수</dt><dd>${esc(stEmp(rev.reviewer) ? stShortName(stEmp(rev.reviewer)) : rev.reviewer)} · ${esc(ST_VERDICT_KO[rev.verdict] || rev.verdict)}</dd>` : `<dt>검수</dt><dd>아직 없음</dd>`}
          ${mq ? `<dt>병합</dt><dd>${esc(ST_MERGE_KO[mq.status] || mq.status)}${mq.merged_at || mq.approved_at ? "" : " · 대표 승인 대기"}</dd>` : ""}
        </dl>`;
      }
      const session = (councils || []).filter((s) => s.task_id === j.id).pop();
      if (session) {
        let fin = {};
        try {
          fin = JSON.parse(session.final_decision_json || "{}");
        } catch (_) {}
        const risks = (fin.packet && fin.packet.risks) || [];
        html += `<h4>엘빈 결정</h4><dl class="st-dl">
          ${fin.decision ? `<dt>결정</dt><dd>${esc(ST_DECISION_KO[fin.decision] || fin.decision)}${fin.hange_called ? " · 한지 중재 거침" : ""}</dd>` : ""}
          ${fin.error_type ? `<dt>차단</dt><dd>${esc(fin.blocked_actor || fin.actor || "")} · ${esc(fin.error_type)}${fin.reason ? ` · ${esc(String(fin.reason).slice(0, 160))}` : ""}</dd>` : ""}
          ${risks.length ? `<dt>위험</dt><dd>${risks.slice(0, 3).map((r) => esc(String(typeof r === "string" ? r : r.statement || r.code || JSON.stringify(r)).slice(0, 180))).join("<br>")}</dd>` : ""}
        </dl>`;
      }
      if (!html) html = `<p class="st-hint">아직 실행 기록이 없습니다. 원탁 회의·출격 전 단계입니다.</p>`;
    } catch (err) {
      html = `<p class="st-hint st-stuck">결과를 불러오지 못했습니다: ${esc(err.message)}</p>`;
    }
    const host = document.getElementById("stDetailExtra");
    if (host && st.openJobId === j.id) host.innerHTML = html;
  }

  function stOpenJob(jobId) {
    const j = st.jobs.find((x) => x.id === jobId);
    if (!j) return;
    stShowPanel();
    st.openEmpId = "";
    st.openJobId = jobId;
    st.tab = j.status;
    st.tabTouched = true;
    stRenderDetail();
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
      stRenderToday();
    }
  }

  // ---------- 루프 · 마운트 ----------
  function stRefresh() {
    st.jobs = st.realJobs.concat(st.demoJobs);
    stSync(false);
    stRenderHud();
    stRenderPanel(false);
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
    document.body.classList.remove("st-one-row");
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
    const oneRow = full && vw - pw >= 1700; // 가로가 넉넉하면 제목·탭·버튼을 한 줄에, 아니면 두 줄에 놓는다
    let ww = vw;
    let wh = (vw * 9) / 16;
    let left = 0;
    let top = 0;
    if (full) {
      // 대원이 서는 범위(ST_FOCUS)가 "머리줄 아래 · 상태창 왼쪽" 영역에 꽉 차게 그림을 확대한다.
      // 그림 가장자리(하늘, 양옆 텐트 끝)는 잘려도 된다. 상태창을 접어도 확대 정도는 거의 같고 가운데만 옮겨진다.
      const top0 = oneRow ? 50 : 92;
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
    // 머리줄·탭·무대 위 버튼이 상태창 밑으로 들어가지 않게 오른쪽을 비운다.
    document.body.style.setProperty("--st-right", `${pw}px`);
    document.body.classList.toggle("st-one-row", oneRow);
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
            <section class="st-today" id="stToday" aria-label="오늘의 주요 업무"></section>
          </div>
          <div class="st-switch" id="stSwitch" role="tablist" aria-label="무대 전환"></div>
          <div class="st-hud" id="stHud"></div>
          <button type="button" class="st-panel-tab" id="stPanelTab" data-st="panel-toggle" hidden></button>
        </div>
        <aside class="st-panel" id="stPanel" aria-label="작전 상태창"></aside>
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
      today: document.getElementById("stToday"),
      sw: document.getElementById("stSwitch"),
      hud: document.getElementById("stHud"),
      panel: document.getElementById("stPanel"),
    };
    st.dom.villageLayer.insertAdjacentHTML("beforeend", stDecorHtml());
    st.dateSig = "";
    st.todaySig = "";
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
      st.openJobId = "";
      st.openEmpId = "";
      stRenderPanel(true);
    } else if (act === "open") {
      stOpenJob(t.dataset.job);
    } else if (act === "back") {
      st.openJobId = "";
      st.openEmpId = "";
      stRenderPanel(true);
    } else if (act === "ack") {
      const id = t.dataset.job;
      if (st.acked.has(id)) st.acked.delete(id);
      else st.acked.add(id);
      stSaveAcked();
      st.openJobId = "";
      stRefresh();
      stRenderPanel(true);
    } else if (act === "goto-run") {
      state.projectId = t.dataset.project;
      state.selectedRunId = t.dataset.run;
      switchView("runs");
    } else if (act === "actor") {
      const a = st.actors.get(t.dataset.emp);
      if (!a) return;
      const job = a.flagJob || a.job || a.stuckJob;
      if (job) {
        stOpenJob(job.id);
      } else {
        stShowPanel();
        st.openJobId = "";
        st.openEmpId = a.id;
        stRenderDetail();
      }
    } else if (act === "demo") {
      stDemoDispatch();
    }
  });

  els.viewHost.addEventListener("submit", async (e) => {
    const form = e.target;
    if (form.id !== "stReorderForm") return;
    e.preventDefault();
    const fd = new FormData(form);
    const text = String(fd.get("text") || "").trim();
    const projectId = String(fd.get("project_id") || "");
    if (!text || !projectId) return;
    const title = text.split("\n")[0].slice(0, 80);
    const fromJob = st.jobs.find((x) => x.id === st.openJobId);
    try {
      if (st.demo) {
        stDemoDispatch(st.openEmpId || (fromJob && fromJob.employeeId) || "", projectId, title);
        showToast("시연: 가상 지시를 보냈습니다. 대원이 출정합니다.");
        st.tab = "working";
      } else {
        await api(`/api/v1/projects/${stEnc(projectId)}/tasks`, {
          method: "POST",
          body: JSON.stringify({ title, description: text, origin: "pwa" }),
        });
        showToast("지시를 등록했습니다. 대기중 목록에 추가됐습니다.");
        st.tab = "waiting";
        await stLoad();
      }
      if (fromJob && fromJob.status === "done") {
        st.acked.add(fromJob.id);
        stSaveAcked();
      }
      st.tabTouched = true;
      st.openJobId = "";
      st.openEmpId = "";
      stRefresh();
      stRenderPanel(true);
    } catch (err) {
      showToast(err.message, true);
    }
  });

  render();
})();
