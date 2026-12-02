(() => {
  const state = {
    view: "home",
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
      { id: "gemini-4-neon-xhigh", label: "Gemini 4 Neon (XHigh · 최고 추론)" },
      { id: "gemini-4-neon-high", label: "Gemini 4 Neon (High · 추천)" },
      { id: "gemini-4-neon-medium", label: "Gemini 4 Neon (Medium)" },
      { id: "gemini-4-neon-low", label: "Gemini 4 Neon (Low · 고속)" },
      { id: "gemini-4-carbon-high", label: "Gemini 4 Carbon (High)" },
      { id: "gemini-4-carbon-medium", label: "Gemini 4 Carbon (Medium)" },
      { id: "gemini-4-carbon-low", label: "Gemini 4 Carbon (Low)" },
      { id: "gemini-4-hydrogen-xhigh", label: "Gemini 4 Hydrogen (XHigh)" },
      { id: "gemini-4-hydrogen-high", label: "Gemini 4 Hydrogen (High)" },
      { id: "gemini-4-hydrogen-medium", label: "Gemini 4 Hydrogen (Medium)" },
      { id: "gemini-4-hydrogen-low", label: "Gemini 4 Hydrogen (Low)" },
      { id: "claude-opus-5-5-high", label: "Claude Opus 5.5 High (AGY 경유)" },
      { id: "claude-sonnet-5-5-high", label: "Claude Sonnet 5.5 High (AGY 경유)" },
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

      if (state.view === "home") await renderHome(dash, projects);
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

  render();
})();
