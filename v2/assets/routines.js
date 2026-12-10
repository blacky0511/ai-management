/* Standalone Survey Corps V2 "루틴" tab controller (zero edits to app.js) */
(() => {
  const state = {
    data: null,
    loading: false,
    runningId: null,
    editingId: null,
    editingRuleId: null,
  };

  const DAYS_LIST = [
    ["mon", "월"],
    ["tue", "화"],
    ["wed", "수"],
    ["thu", "목"],
    ["fri", "금"],
    ["sat", "토"],
    ["sun", "일"],
  ];

  const ASIDE_SUPPORTED_PROVIDERS = new Set([
    "gemini-cli",
    "gemini",
    "google-gemini",
    "claude-cli",
    "claude",
    "anthropic-claude",
    "omp-cli",
    "omp",
    "oh-my-pi",
  ]);

  const INACTIVE_AVAILABILITIES = new Set([
    "unavailable",
    "paused",
    "inactive",
    "standby",
    "archived",
  ]);

  function isGhostOrHiddenEmployee(e) {
    if (!e || !e.id) return true;
    const id = String(e.id).trim().toLowerCase();
    if (!id || id === "unassigned-dev" || /^(div1|div2|div3)-/.test(id)) return true;
    if (e.archived_at) return true;
    const avail = String(e.availability || "available").trim().toLowerCase();
    return INACTIVE_AVAILABILITIES.has(avail);
  }

  function providerSupportsAside(providerId) {
    return ASIDE_SUPPORTED_PROVIDERS.has(String(providerId || "").trim().toLowerCase());
  }

  function getSelectableRoutineEmployees(mode) {
    const all = (state.data && state.data.employees) || [];
    const active = all.filter((e) => !isGhostOrHiddenEmployee(e));
    if (mode === "aside") {
      return active.filter((e) => providerSupportsAside(e.default_provider));
    }
    return active;
  }

  function formatRoutineEmployeeOption(e) {
    return `<option value="${esc(e.id)}">${esc(e.display_name)} (${esc(e.default_model_id)})</option>`;
  }

  function syncRoutineEmployeeSelect(form, preferredEmpId, opts = {}) {
    if (!form || !form.elements || !form.elements.employee_id) return;
    const empSel = form.elements.employee_id;
    const mode = form.elements.execution_mode ? form.elements.execution_mode.value : "read_only";
    const isAside = mode === "aside";
    const emps = getSelectableRoutineEmployees(mode);
    const hasPreferred = Boolean(preferredEmpId && emps.some((e) => e.id === preferredEmpId));

    let optionsHtml = emps.map(formatRoutineEmployeeOption).join("");
    let nextId = "";
    if (isAside) {
      if (!emps.length) {
        optionsHtml = `<option value="" disabled selected>Aside 지원 활성 직원 없음</option>`;
      } else if (hasPreferred) {
        nextId = preferredEmpId;
      } else {
        const elvin = emps.find((e) => e.id === "elvin");
        const reiner = emps.find((e) => e.id === "reiner");
        nextId = (elvin && elvin.id) || (reiner && reiner.id) || emps[0].id;
      }
    } else {
      if (opts.editingExisting && preferredEmpId && !hasPreferred) {
        const legacyLabel = `${findEmployeeName(preferredEmpId)} (현재 비활성 · 변경 권장)`;
        optionsHtml = `<option value="${esc(preferredEmpId)}">${esc(legacyLabel)}</option>` + optionsHtml;
        nextId = preferredEmpId;
      } else if (hasPreferred) {
        nextId = preferredEmpId;
      } else {
        const elvin = emps.find((e) => e.id === "elvin");
        nextId = (elvin && elvin.id) || (emps[0] ? emps[0].id : "");
      }
    }

    empSel.innerHTML = optionsHtml;
    if (nextId) empSel.value = nextId;

    const hintEl = form.querySelector("#rtAsideEmpHint");
    if (hintEl) {
      if (!isAside) {
        hintEl.hidden = true;
        hintEl.textContent = "";
      } else if (!emps.length) {
        hintEl.hidden = false;
        hintEl.textContent =
          "현재 Aside 브라우저 실행을 지원하는 활성 직원(Gemini · Claude · OMP)이 없습니다. 병단 명부에서 AI 회사를 변경하거나 읽기 전용 모드를 선택해 주세요.";
      } else if (preferredEmpId && preferredEmpId !== nextId && opts.notifyAutoSwitch) {
        hintEl.hidden = false;
        hintEl.textContent =
          "Aside 브라우저 실행은 외부 CLI 지원 직원(Gemini · Claude · OMP)만 가능해 담당 직원을 자동 전환했습니다.";
      } else {
        hintEl.hidden = false;
        hintEl.textContent =
          "Aside 브라우저 실행은 외부 CLI 지원 직원(Gemini · Claude · OMP)만 선택할 수 있습니다.";
      }
    }
  }

  function esc(v) {
    return String(v ?? "")
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;")
      .replace(/'/g, "&#39;");
  }

  function getAuthToken() {
    return localStorage.getItem("v2_api_token") || sessionStorage.getItem("v2_api_token") || "";
  }

  function isRoutinesTabActive() {
    const tab = document.querySelector('.nav-tab[data-view="routines"]');
    return Boolean(tab && tab.getAttribute("aria-selected") === "true");
  }

  async function apiFetch(path, options = {}) {
    const headers = Object.assign({ "Content-Type": "application/json" }, options.headers || {});
    const token = getAuthToken();
    if (token) headers.Authorization = `Bearer ${token}`;
    const res = await fetch(path, Object.assign({}, options, { headers }));
    const text = await res.text();
    let json = null;
    try {
      json = text ? JSON.parse(text) : null;
    } catch (_) {}
    if (!res.ok) {
      throw new Error((json && json.error) || `HTTP ${res.status}`);
    }
    return json;
  }

  function formatDaysKo(days) {
    const d = String(days || "daily").trim();
    if (!d || d === "daily") return "매일";
    if (d === "weekdays") return "평일(월~금)";
    if (d === "weekends") return "주말(토·일)";
    const map = Object.fromEntries(DAYS_LIST);
    const names = d.split(",").map((x) => map[x.trim()]).filter(Boolean);
    return names.length ? `매주 ${names.join("·")}` : "매일";
  }

  function formatMicrosTime(micros) {
    const num = Number(micros);
    if (!Number.isFinite(num) || num <= 0) return "-";
    const dt = new Date(Math.floor(num / 1000));
    const pad = (n) => String(n).padStart(2, "0");
    return `${dt.getMonth() + 1}/${dt.getDate()} ${pad(dt.getHours())}:${pad(dt.getMinutes())}`;
  }

  function findEmployeeName(id) {
    const emps = (state.data && state.data.employees) || [];
    const found = emps.find((e) => e.id === id);
    return found ? found.display_name : id;
  }

  function findProjectName(id) {
    if (!id) return "지휘소 전체";
    const projs = (state.data && state.data.projects) || [];
    const found = projs.find((p) => p.id === id);
    return found ? found.name : id;
  }

  function showBannerNotice(msg, isError) {
    const host = document.getElementById("toastHost");
    if (!host) return;
    const item = document.createElement("div");
    item.className = isError ? "toast toast-error" : "toast";
    item.textContent = msg;
    host.appendChild(item);
    setTimeout(() => item.remove(), 3500);
  }

  function renderRoutineCard(r) {
    const empName = findEmployeeName(r.employee_id);
    const projName = findProjectName(r.project_id);
    const daysKo = formatDaysKo(r.schedule_days);
    const isRunning = state.runningId === r.id;
    const isAside = r.execution_mode === "aside";
    const modeLabel = isAside ? "Aside 브라우저 실행" : "읽기 전용 보고";
    const statusBadge =
      r.last_status === "succeeded"
        ? `<span class="routine-status-ok">최근 보고 성공</span>`
        : r.last_status === "failed"
          ? `<span class="routine-status-fail">최근 보고 실패</span>`
          : `<span>아직 실행 전</span>`;

    const lastReportBlock = r.last_report
      ? `<details class="routine-last-report">
          <summary><span>최근 보고서 보기 (${esc(formatMicrosTime(r.last_run_at))})</span>${statusBadge}</summary>
          <pre>${esc(r.last_report)}</pre>
        </details>`
      : "";

    return `
      <article class="routine-card ${r.enabled ? "" : "is-paused"}" data-routine-id="${esc(r.id)}">
        <div class="routine-card-top">
          <div>
            <span class="routine-schedule-pill">${esc(daysKo)} ${esc(r.schedule_time)}</span>
            <h3 class="routine-card-title">${esc(r.title)}</h3>
          </div>
          <label class="routine-toggle" title="루틴 자동 실행 켜기/끄기">
            <input type="checkbox" data-act="toggle" data-id="${esc(r.id)}" ${r.enabled ? "checked" : ""}>
            <span>${r.enabled ? "켜짐" : "일시정지"}</span>
          </label>
        </div>

        <div class="routine-meta">
          <span>모드: <b>${esc(modeLabel)}</b></span>
          <span>담당: <b>${esc(empName)}</b></span>
          <span>대상: <b>${esc(projName)}</b></span>
          <span>보고: <b>${r.notify_telegram ? "텔레그램 + 화면" : "화면만"}</b></span>
          <span>등록: <b>${esc(r.created_by === "elvin" ? "엘빈 자동 등록" : "대표님 직접 등록")}</b></span>
        </div>

        <p class="routine-prompt-box">${esc(r.prompt)}</p>

        ${lastReportBlock}

        <div class="routine-card-actions">
          <button type="button" class="routines-btn routines-btn-primary routines-btn-sm" data-act="run" data-id="${esc(r.id)}" ${isRunning ? "disabled" : ""}>
            ${isRunning ? "분석·보고 실행 중..." : "지금 1회 실행"}
          </button>
          <button type="button" class="routines-btn routines-btn-sm" data-act="edit" data-id="${esc(r.id)}">수정</button>
          <button type="button" class="routines-btn routines-btn-danger routines-btn-sm" data-act="delete" data-id="${esc(r.id)}">삭제</button>
        </div>
      </article>
    `;
  }

  function renderRunHistory(runs) {
    if (!runs || !runs.length) {
      return `<p style="margin:0;font-size:0.84rem;color:#9aa6b8;">아직 쌓인 정기 보고 기록이 없습니다. 루틴의 '지금 1회 실행'을 눌러 바로 시험해 보실 수 있습니다.</p>`;
    }
    return runs
      .map((run) => {
        const empName = findEmployeeName(run.employee_id);
        const projName = findProjectName(run.project_id);
        const triggerKo = run.trigger_kind === "schedule" ? "자동 예약" : "직접 실행";
        const stHtml =
          run.status === "succeeded"
            ? `<span class="routine-status-ok">성공</span>`
            : `<span class="routine-status-fail">실패</span>`;
        return `
          <details class="routine-run-item">
            <summary>
              <span><strong>${esc(run.routine_title)}</strong> · ${esc(empName)} · ${esc(projName)} · ${esc(triggerKo)}</span>
              <span>${stHtml} · ${esc(formatMicrosTime(run.finished_at))}</span>
            </summary>
            <pre>${esc(run.report_text)}</pre>
          </details>
        `;
      })
      .join("");
  }

  function renderElvinRulesSection(rules) {
    const items = rules || [];
    const body = items.length
      ? `<div class="routines-grid">
          ${items
            .map(
              (rule) => `
            <article class="routine-card ${rule.enabled ? "" : "is-paused"}">
              <div class="routine-card-top">
                <div>
                  <span class="routine-schedule-pill">${rule.created_by === "elvin" ? "엘빈 기억 저장" : "대표님 직접 입력"}</span>
                  <h4 class="routine-card-title">${esc(rule.title)}</h4>
                </div>
                <label class="routine-toggle" title="이 규칙 적용 켜기/끄기">
                  <input type="checkbox" data-act="rule-toggle" data-id="${esc(rule.id)}" ${rule.enabled ? "checked" : ""}>
                  <span>${rule.enabled ? "적용 중" : "꺼짐"}</span>
                </label>
              </div>
              <p class="routine-prompt-box">${esc(rule.rule_text)}</p>
              <div class="routine-card-actions">
                <button type="button" class="routines-btn routines-btn-sm" data-act="rule-edit" data-id="${esc(rule.id)}">수정</button>
                <button type="button" class="routines-btn routines-btn-danger routines-btn-sm" data-act="rule-delete" data-id="${esc(rule.id)}">삭제</button>
              </div>
            </article>
          `
            )
            .join("")}
        </div>`
      : `<p style="margin:0;font-size:0.84rem;color:#9aa6b8;">아직 저장된 영구 규칙이 없습니다. 엘빈에게 "앞으로 플레이스 세팅할 때 리워드는 셀프마케팅연구소, 블로그는 셀프배포한테 맡겨. 기억해 둬"라고 말하거나 오른쪽 [+ 규칙 추가]로 직접 적어 둘 수 있습니다.</p>`;

    return `
      <section class="routines-history">
        <div class="routines-header-actions" style="justify-content:space-between;width:100%;">
          <div>
            <h3>엘빈 업무 분배 수첩 (영구 기억 · ${items.filter((r) => r.enabled).length}/${items.length})</h3>
            <p style="margin:3px 0 0;font-size:0.82rem;color:#a9b6c7;">여기에 적힌 규칙은 엘빈이 자동 분류·직통 대화·다중 프로젝트 분배 시 최우선으로 따릅니다.</p>
          </div>
          <button type="button" class="routines-btn routines-btn-sm" id="rtAddRuleBtn">+ 규칙 추가</button>
        </div>
        ${body}
      </section>
    `;
  }

  function renderRuleModalMarkup() {
    return `
      <dialog id="elvinRuleModal" class="routine-modal" aria-labelledby="elvinRuleModalTitle">
        <h3 id="elvinRuleModalTitle">엘빈 영구 규칙 추가</h3>
        <form id="elvinRuleForm">
          <div class="routine-form-grid">
            <div class="routine-field full">
              <label for="erTitle">규칙 이름</label>
              <input id="erTitle" name="title" type="text" placeholder="예: 플레이스 세팅 업무 분담" maxlength="80" required>
            </div>
            <div class="routine-field full">
              <label for="erText">엘빈이 항상 기억해야 할 분배·업무 규칙</label>
              <textarea id="erText" name="rule_text" placeholder="예: 플레이스 세팅 요청 시 리워드 세팅은 셀프마케팅연구소(portfolio-selfmarketing-lab) 담당자, 블로그·배포 세팅은 셀프배포(selfpost-py) 담당자에게 나눠 맡긴다." required></textarea>
            </div>
          </div>
          <div class="routine-modal-foot">
            <button type="button" class="routines-btn" id="erCancelBtn">취소</button>
            <button type="submit" class="routines-btn routines-btn-primary" id="erSaveBtn">저장</button>
          </div>
        </form>
      </dialog>
    `;
  }

  function openRuleModal(existing) {
    const dlg = document.getElementById("elvinRuleModal");
    if (!dlg) return;
    state.editingRuleId = existing ? existing.id : null;
    const titleEl = dlg.querySelector("#elvinRuleModalTitle");
    const form = dlg.querySelector("#elvinRuleForm");
    if (titleEl) titleEl.textContent = existing ? "엘빈 영구 규칙 수정" : "엘빈 영구 규칙 추가";
    form.elements.title.value = existing ? existing.title : "";
    form.elements.rule_text.value = existing ? existing.rule_text : "";
    dlg.showModal();
  }

  function renderModalMarkup() {
    const emps = getSelectableRoutineEmployees("read_only");
    const projs = (state.data && state.data.projects) || [];
    const empOpts = emps.map(formatRoutineEmployeeOption).join("");
    const projOpts =
      `<option value="">지휘소 전체 (모든 프로젝트 요약)</option>` +
      projs.map((p) => `<option value="${esc(p.id)}">${esc(p.name)}</option>`).join("");
    const dayChecks = DAYS_LIST.map(
      ([code, label]) =>
        `<label class="routine-day-chip"><input type="checkbox" name="custom_day" value="${code}"><span>${label}</span></label>`
    ).join("");

    return `
      <dialog id="routineModal" class="routine-modal" aria-labelledby="routineModalTitle">
        <h3 id="routineModalTitle">새 정기 보고 루틴 만들기</h3>
        <form id="routineForm">
          <div class="routine-form-grid">
            <div class="routine-field full">
              <label for="rtTitle">루틴 이름</label>
              <input id="rtTitle" name="title" type="text" placeholder="예: 매일 아침 9시 국비실 현황 보고" maxlength="80" required>
            </div>
            <div class="routine-field">
              <label for="rtTime">실행 시각 (한국시간 KST)</label>
              <input id="rtTime" name="schedule_time" type="time" value="09:00" required>
            </div>
            <div class="routine-field">
              <label for="rtDaysPreset">반복 주기</label>
              <select id="rtDaysPreset" name="days_preset">
                <option value="daily">매일</option>
                <option value="weekdays">평일 (월~금)</option>
                <option value="weekends">주말 (토·일)</option>
                <option value="custom">요일 직접 선택</option>
              </select>
            </div>
            <div class="routine-field full" id="rtCustomDaysRow" hidden>
              <label>실행 요일 선택</label>
              <div class="routine-day-chips">${dayChecks}</div>
            </div>
            <div class="routine-field">
              <label for="rtEmployee">담당 직원</label>
              <select id="rtEmployee" name="employee_id" required>${empOpts}</select>
            </div>
            <div class="routine-field">
              <label for="rtProject">대상 프로젝트</label>
              <select id="rtProject" name="project_id">${projOpts}</select>
            </div>
            <div class="routine-field full">
              <label for="rtExecMode">실행 방식</label>
              <select id="rtExecMode" name="execution_mode">
                <option value="read_only">읽기 전용 분석·보고 (파일·외부 변경 없음)</option>
                <option value="aside">Aside 브라우저 실행 (실제 웹 확인·게시, 순차 대기줄 보호)</option>
              </select>
              <small id="rtAsideEmpHint" class="routine-field-hint" hidden></small>
            </div>
            <div class="routine-field full">
              <label for="rtPrompt">실행·보고할 내용</label>
              <textarea id="rtPrompt" name="prompt" placeholder="예: 어제 끝난 일, 막힌 일, 합병 대기 건을 정리하고 오늘 챙겨야 할 우선순위 3가지를 알려 줘." required></textarea>
            </div>
            <div class="routine-field full">
              <label class="routine-toggle">
                <input id="rtNotifyTg" name="notify_telegram" type="checkbox" checked>
                <span>실패하거나 예정 시각보다 지연될 때 대표님 텔레그램으로 알림 보내기</span>
              </label>
            </div>
          </div>
          <div class="routine-modal-foot">
            <button type="button" class="routines-btn" id="rtCancelBtn">취소</button>
            <button type="submit" class="routines-btn routines-btn-primary" id="rtSaveBtn">저장</button>
          </div>
        </form>
      </dialog>
    `;
  }

  function openRoutineModal(existing) {
    const dlg = document.getElementById("routineModal");
    if (!dlg) return;
    state.editingId = existing ? existing.id : null;
    const titleEl = dlg.querySelector("#routineModalTitle");
    const form = dlg.querySelector("#routineForm");
    if (titleEl) titleEl.textContent = existing ? "루틴 수정" : "새 정기 보고 루틴 만들기";
    form.elements.title.value = existing ? existing.title : "";
    form.elements.schedule_time.value = existing ? existing.schedule_time : "09:00";
    form.elements.project_id.value = existing && existing.project_id ? existing.project_id : "";
    if (form.elements.execution_mode) {
      form.elements.execution_mode.value =
        existing && existing.execution_mode === "aside" ? "aside" : "read_only";
    }
    syncRoutineEmployeeSelect(form, existing ? existing.employee_id : "elvin", {
      editingExisting: Boolean(existing),
      notifyAutoSwitch: Boolean(existing && existing.execution_mode === "aside"),
    });
    form.elements.prompt.value = existing ? existing.prompt : "";
    form.elements.notify_telegram.checked = existing ? Boolean(existing.notify_telegram) : true;

    const daysVal = existing ? String(existing.schedule_days || "daily") : "daily";
    const presetSel = form.elements.days_preset;
    const customRow = dlg.querySelector("#rtCustomDaysRow");
    const dayInputs = Array.from(dlg.querySelectorAll('input[name="custom_day"]'));
    if (daysVal === "daily" || daysVal === "weekdays" || daysVal === "weekends") {
      presetSel.value = daysVal;
      customRow.hidden = true;
      dayInputs.forEach((cb) => {
        cb.checked = false;
      });
    } else {
      presetSel.value = "custom";
      customRow.hidden = false;
      const picked = new Set(daysVal.split(",").map((s) => s.trim()));
      dayInputs.forEach((cb) => {
        cb.checked = picked.has(cb.value);
      });
    }
    dlg.showModal();
  }

  function todayStatusMeta(status, delayedMinutes) {
    switch (status) {
      case "done":
        return { cls: "is-done", label: "✓ 완료" };
      case "running":
        return { cls: "is-running", label: "● 진행 중" };
      case "delayed":
        return {
          cls: "is-delayed",
          label: delayedMinutes ? `⚠ 지연 (${delayedMinutes}분)` : "⚠ 지연",
        };
      case "failed":
        return { cls: "is-failed", label: "✕ 실패" };
      case "not_scheduled_today":
        return { cls: "is-tomorrow", label: "내일부터" };
      default:
        return { cls: "is-pending", label: "⏳ 대기" };
    }
  }

  function renderTodayAutomationSection(board) {
    const data = board && typeof board === "object" ? board : null;
    const items = data && Array.isArray(data.items) ? data.items : [];
    const done = data ? Number(data.done_count || 0) : 0;
    const total = data ? Number(data.total || 0) : 0;
    const alertCount = data ? Number(data.alert_count || 0) : 0;
    const dateLabel = data && data.date_kst ? `${data.date_kst} KST` : "오늘 KST";

    const bodyHtml = items.length
      ? `<ol class="routines-today-list">
          ${items
            .map((item) => {
              const m = todayStatusMeta(item.status, item.delayed_minutes);
              const isAlert = item.status === "failed" || item.status === "delayed";
              const running = state.runningId === item.routine_id;
              const modeTag = item.execution_mode === "aside" ? "Aside 실행" : "읽기 전용";
              const metaText = `${modeTag} · ${item.employee_name || item.employee_id} · ${item.project_name || "지휘소 전체"}`;
              const summaryHtml = item.last_report_summary
                ? `<div class="routines-today-summary">${esc(item.last_report_summary)}</div>`
                : "";
              const actionHtml = isAlert
                ? `<button type="button" class="routines-btn routines-btn-sm" data-act="run" data-id="${esc(item.routine_id)}" ${running ? "disabled" : ""}>${running ? "실행 중..." : item.status === "failed" ? "다시 실행" : "지금 실행"}</button>`
                : "";
              return `<li class="routines-today-row ${m.cls}">
                <span class="routines-today-num">${Number(item.order || 0)}.</span>
                <span class="routines-today-time">${esc(item.schedule_time)}</span>
                <div class="routines-today-main">
                  <div class="routines-today-title">${esc(item.title)}</div>
                  <div class="routines-today-meta">${esc(metaText)}</div>
                  ${summaryHtml}
                </div>
                <div class="routines-today-right">
                  <span class="routines-today-badge ${m.cls}">${esc(m.label)}</span>
                  ${actionHtml}
                </div>
              </li>`;
            })
            .join("")}
        </ol>`
      : `<p class="routines-today-empty">오늘 예정된 자동화 일정이 없습니다. 아래에서 새 루틴을 등록하면 시간대별 체크판에 표시됩니다.</p>`;

    return `
      <section class="routines-today-board ${alertCount ? "has-alert" : ""}" aria-label="오늘의 자동화 체크판">
        <div class="routines-today-head">
          <div class="routines-today-head-left">
            <h3>오늘의 자동화 체크판</h3>
            <span class="routines-today-date">${esc(dateLabel)}</span>
          </div>
          <div class="routines-today-stats">
            ${alertCount ? `<span class="routines-today-alert-pill">실패·지연 ${alertCount}건</span>` : ""}
            <span class="routines-today-progress">오늘 <strong>${done}</strong> / ${total} 완료</span>
          </div>
        </div>
        ${bodyHtml}
      </section>
    `;
  }

  function paintRoutinesView() {
    const host = document.getElementById("viewHost");
    if (!host || !isRoutinesTabActive()) return;
    if (state.loading && !state.data) {
      host.innerHTML = `<div class="routines-page"><div class="routines-header"><div class="routines-header-copy"><h2>정기 보고 루틴</h2><p>루틴 목록을 불러오는 중입니다...</p></div></div></div>`;
      return;
    }
    const routines = (state.data && state.data.routines) || [];
    const runs = (state.data && state.data.runs) || [];
    const elvinRules = (state.data && state.data.elvin_rules) || [];
    const todayBoard = (state.data && state.data.today) || null;
    const kstNow = (state.data && state.data.kst_now) || "";
    const activeCount = routines.filter((r) => r.enabled).length;

    const listHtml = routines.length
      ? `<div class="routines-grid">${routines.map(renderRoutineCard).join("")}</div>`
      : `<div class="routines-empty">
          <h3>등록된 루틴이 아직 없습니다</h3>
          <p>오른쪽 위 <strong>[+ 새 루틴 만들기]</strong>로 직접 등록하거나,<br>엘빈에게 <strong>"매일 오전 9시에 지휘소 현황 분석해서 보고하게 루틴 만들어 줘"</strong>라고 말로 시키면 여기에 자동으로 추가됩니다.</p>
          <button type="button" class="routines-btn routines-btn-primary" id="rtEmptyCreateBtn">+ 첫 루틴 만들기</button>
        </div>`;

    host.innerHTML = `
      <div class="routines-page">
        <section class="routines-header">
          <div class="routines-header-copy">
            <h2>정기 분석·보고 루틴 (${activeCount}/${routines.length} 켜짐)</h2>
            <p>정해진 시간에 자동화를 실행해 '오늘의 자동화' 체크판에 조용히 완료 표시를 남기고, 실패·지연 시에만 알림과 텔레그램으로 알립니다.</p>
          </div>
          <div class="routines-header-actions">
            <button type="button" class="routines-btn routines-btn-primary" id="rtCreateBtn">+ 새 루틴 만들기</button>
          </div>
        </section>

        ${renderTodayAutomationSection(todayBoard)}

        <div class="routines-tip-bar">
          <span><strong>말로 등록 팁:</strong> 엘빈 직통방·텔레그램에서 "매일 오전 9시에 코니한테 국비실 점검해서 보고하게 루틴 만들어 줘" 또는 "리워드는 셀마연, 블로그는 셀프배포한테 맡겨. 기억해 둬"라고 말하면 자동으로 여기에 저장됩니다.</span>
          <span>한국시간 기준 ${esc(kstNow)}</span>
        </div>

        ${listHtml}

        ${renderElvinRulesSection(elvinRules)}

        <section class="routines-history">
          <h3>최근 정기 보고 기록</h3>
          ${renderRunHistory(runs)}
        </section>

        ${renderModalMarkup()}
        ${renderRuleModalMarkup()}
      </div>
    `;

    wireRoutinesEvents(host);
  }

  function wireRoutinesEvents(host) {
    const openCreate = () => openRoutineModal(null);
    const createBtn = host.querySelector("#rtCreateBtn");
    const emptyBtn = host.querySelector("#rtEmptyCreateBtn");
    if (createBtn) createBtn.addEventListener("click", openCreate);
    if (emptyBtn) emptyBtn.addEventListener("click", openCreate);

    const dlg = host.querySelector("#routineModal");
    const form = host.querySelector("#routineForm");
    const cancelBtn = host.querySelector("#rtCancelBtn");
    const presetSel = host.querySelector("#rtDaysPreset");
    const customRow = host.querySelector("#rtCustomDaysRow");
    const execModeSel = host.querySelector("#rtExecMode");
    if (cancelBtn && dlg) {
      cancelBtn.addEventListener("click", () => dlg.close());
    }
    if (presetSel && customRow) {
      presetSel.addEventListener("change", () => {
        customRow.hidden = presetSel.value !== "custom";
      });
    }
    if (execModeSel && form) {
      execModeSel.addEventListener("change", () => {
        syncRoutineEmployeeSelect(form, form.elements.employee_id.value, {
          editingExisting: Boolean(state.editingId),
          notifyAutoSwitch: execModeSel.value === "aside",
        });
      });
    }
    if (form && dlg) {
      form.addEventListener("submit", async (e) => {
        e.preventDefault();
        const saveBtn = form.querySelector("#rtSaveBtn");
        let scheduleDays = form.elements.days_preset.value;
        if (scheduleDays === "custom") {
          const picked = Array.from(form.querySelectorAll('input[name="custom_day"]:checked')).map(
            (cb) => cb.value
          );
          if (!picked.length) {
            showBannerNotice("실행할 요일을 하나 이상 선택해 주세요.", true);
            return;
          }
          scheduleDays = picked.join(",");
        }
        const executionMode = form.elements.execution_mode ? form.elements.execution_mode.value : "read_only";
        const selectedEmpId = form.elements.employee_id.value;
        if (executionMode === "aside") {
          const allowedAside = getSelectableRoutineEmployees("aside");
          if (!selectedEmpId || !allowedAside.some((emp) => emp.id === selectedEmpId)) {
            showBannerNotice(
              "Aside 브라우저 실행은 외부 CLI 지원 활성 직원(Gemini · Claude · OMP)만 선택할 수 있습니다.",
              true
            );
            return;
          }
        }
        const payload = {
          title: form.elements.title.value.trim(),
          schedule_time: form.elements.schedule_time.value,
          schedule_days: scheduleDays,
          employee_id: selectedEmpId,
          project_id: form.elements.project_id.value || null,
          execution_mode: executionMode,
          prompt: form.elements.prompt.value.trim(),
          notify_telegram: Boolean(form.elements.notify_telegram.checked),
        };
        if (saveBtn) saveBtn.disabled = true;
        try {
          if (state.editingId) {
            await apiFetch(`/api/v1/routines/${encodeURIComponent(state.editingId)}`, {
              method: "PATCH",
              body: JSON.stringify(payload),
            });
            showBannerNotice("루틴을 수정했습니다.", false);
          } else {
            await apiFetch("/api/v1/routines", {
              method: "POST",
              body: JSON.stringify(payload),
            });
            showBannerNotice("새 루틴을 등록했습니다.", false);
          }
          dlg.close();
          await loadAndRenderRoutines(true);
        } catch (err) {
          showBannerNotice(`저장 실패: ${err.message}`, true);
        } finally {
          if (saveBtn) saveBtn.disabled = false;
        }
      });
    }

    const addRuleBtn = host.querySelector("#rtAddRuleBtn");
    if (addRuleBtn) addRuleBtn.addEventListener("click", () => openRuleModal(null));
    const ruleDlg = host.querySelector("#elvinRuleModal");
    const ruleForm = host.querySelector("#elvinRuleForm");
    const ruleCancelBtn = host.querySelector("#erCancelBtn");
    if (ruleCancelBtn && ruleDlg) {
      ruleCancelBtn.addEventListener("click", () => ruleDlg.close());
    }
    if (ruleForm && ruleDlg) {
      ruleForm.addEventListener("submit", async (e) => {
        e.preventDefault();
        const saveBtn = ruleForm.querySelector("#erSaveBtn");
        const payload = {
          title: ruleForm.elements.title.value.trim(),
          rule_text: ruleForm.elements.rule_text.value.trim(),
        };
        if (saveBtn) saveBtn.disabled = true;
        try {
          if (state.editingRuleId) {
            await apiFetch(`/api/v1/elvin/rules/${encodeURIComponent(state.editingRuleId)}`, {
              method: "PATCH",
              body: JSON.stringify(payload),
            });
            showBannerNotice("엘빈 영구 규칙을 수정했습니다.", false);
          } else {
            await apiFetch("/api/v1/elvin/rules", {
              method: "POST",
              body: JSON.stringify(payload),
            });
            showBannerNotice("엘빈 영구 수첩에 규칙을 저장했습니다.", false);
          }
          ruleDlg.close();
          await loadAndRenderRoutines(true);
        } catch (err) {
          showBannerNotice(`규칙 저장 실패: ${err.message}`, true);
        } finally {
          if (saveBtn) saveBtn.disabled = false;
        }
      });
    }

    host.addEventListener("change", async (e) => {
      const target = e.target;
      if (!target) return;
      if (target.dataset.act === "rule-toggle") {
        const id = target.dataset.id;
        const enabled = Boolean(target.checked);
        try {
          await apiFetch(`/api/v1/elvin/rules/${encodeURIComponent(id)}`, {
            method: "PATCH",
            body: JSON.stringify({ enabled }),
          });
          showBannerNotice(enabled ? "규칙 적용을 켰습니다." : "규칙 적용을 껐습니다.", false);
          await loadAndRenderRoutines(true);
        } catch (err) {
          showBannerNotice(`규칙 상태 변경 실패: ${err.message}`, true);
          await loadAndRenderRoutines(true);
        }
        return;
      }
      if (target.dataset.act !== "toggle") return;
      const id = target.dataset.id;
      const enabled = Boolean(target.checked);
      try {
        await apiFetch(`/api/v1/routines/${encodeURIComponent(id)}`, {
          method: "PATCH",
          body: JSON.stringify({ enabled }),
        });
        showBannerNotice(enabled ? "루틴을 켰습니다." : "루틴을 일시정지했습니다.", false);
        await loadAndRenderRoutines(true);
      } catch (err) {
        showBannerNotice(`상태 변경 실패: ${err.message}`, true);
        await loadAndRenderRoutines(true);
      }
    });

    host.addEventListener("click", async (e) => {
      const btn = e.target.closest("button[data-act]");
      if (!btn) return;
      const act = btn.dataset.act;
      const id = btn.dataset.id;
      const routines = (state.data && state.data.routines) || [];
      const elvinRules = (state.data && state.data.elvin_rules) || [];
      const item = routines.find((r) => r.id === id);
      const ruleItem = elvinRules.find((r) => r.id === id);
      if (act === "rule-edit" && ruleItem) {
        openRuleModal(ruleItem);
      } else if (act === "rule-delete" && ruleItem) {
        if (!window.confirm(`'${ruleItem.title}' 규칙을 엘빈 수첩에서 삭제할까요?`)) return;
        try {
          await apiFetch(`/api/v1/elvin/rules/${encodeURIComponent(id)}`, { method: "DELETE" });
          showBannerNotice("엘빈 수첩에서 규칙을 삭제했습니다.", false);
          await loadAndRenderRoutines(true);
        } catch (err) {
          showBannerNotice(`삭제 실패: ${err.message}`, true);
        }
      } else if (act === "edit" && item) {
        openRoutineModal(item);
      } else if (act === "delete" && item) {
        if (!window.confirm(`'${item.title}' 루틴을 삭제할까요?`)) return;
        try {
          await apiFetch(`/api/v1/routines/${encodeURIComponent(id)}`, { method: "DELETE" });
          showBannerNotice("루틴을 삭제했습니다.", false);
          await loadAndRenderRoutines(true);
        } catch (err) {
          showBannerNotice(`삭제 실패: ${err.message}`, true);
        }
      } else if (act === "run" && item) {
        state.runningId = id;
        paintRoutinesView();
        showBannerNotice(`'${item.title}' 분석·보고를 시작했습니다...`, false);
        try {
          const runRes = await apiFetch(`/api/v1/routines/${encodeURIComponent(id)}/run`, {
            method: "POST",
            body: "{}",
          });
          showBannerNotice(
            runRes && runRes.status === "succeeded"
              ? `'${item.title}' 보고가 완료되었습니다.`
              : `'${item.title}' 보고 중 오류가 발생했습니다.`,
            !(runRes && runRes.status === "succeeded")
          );
        } catch (err) {
          showBannerNotice(`실행 실패: ${err.message}`, true);
        } finally {
          state.runningId = null;
          await loadAndRenderRoutines(true);
        }
      }
    });
  }

  async function loadAndRenderRoutines(forceReload, opts = {}) {
    if (!isRoutinesTabActive()) return;
    if (state.data && !forceReload) {
      paintRoutinesView();
      return;
    }
    if (state.loading) return;
    state.loading = true;
    if (!opts.silent || !state.data) {
      paintRoutinesView();
    }
    let fetchErr = null;
    try {
      state.data = await apiFetch("/api/v1/routines");
    } catch (err) {
      fetchErr = err;
    } finally {
      state.loading = false;
    }
    if (fetchErr) {
      if (!opts.silent) {
        const host = document.getElementById("viewHost");
        if (host && isRoutinesTabActive()) {
          host.innerHTML = `<div class="routines-page"><div class="routines-header"><div class="routines-header-copy"><h2>불러오기 오류</h2><p>${esc(fetchErr.message)}</p></div></div></div>`;
        }
      }
      return;
    }
    if (state.data && isRoutinesTabActive()) {
      try {
        paintRoutinesView();
      } catch (renderErr) {
        const host = document.getElementById("viewHost");
        if (host) {
          host.innerHTML = `<div class="routines-page"><div class="routines-header"><div class="routines-header-copy"><h2>화면 표시 오류</h2><p>${esc(renderErr && renderErr.message ? renderErr.message : String(renderErr))}</p></div></div></div>`;
        }
      }
    }
  }

  function hasOpenRoutineDialog() {
    return Boolean(document.querySelector("#routineModal[open], #elvinRuleModal[open]"));
  }

  function wireRoutinesTab() {
    const tab = document.querySelector('.nav-tab[data-view="routines"]');
    if (!tab) return;
    tab.addEventListener("click", () => {
      queueMicrotask(() => loadAndRenderRoutines(true));
    });
    const refreshBtn = document.getElementById("refreshBtn");
    if (refreshBtn) {
      refreshBtn.addEventListener("click", () => {
        if (isRoutinesTabActive()) {
          queueMicrotask(() => loadAndRenderRoutines(true));
        }
      });
    }
    if (isRoutinesTabActive()) {
      loadAndRenderRoutines(true);
    }
    // 루틴 탭이 열려 있는 동안 10초마다 최신 자동화·규칙 상태를 실시간 동기화 (모달 편집 중엔 방해하지 않음)
    setInterval(() => {
      if (isRoutinesTabActive() && !document.hidden && !hasOpenRoutineDialog() && !state.runningId) {
        void loadAndRenderRoutines(true, { silent: true });
      }
    }, 10000);
  }

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", wireRoutinesTab);
  } else {
    wireRoutinesTab();
  }
})();
