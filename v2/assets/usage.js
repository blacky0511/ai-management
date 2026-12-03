/* Standalone Survey Corps V2 "사용법" tab controller (zero edits to app.js) */
(() => {
  const usageState = {
    data: null,
    loading: false,
    filter: "all",
    query: "",
  };

  const copyTimers = new WeakMap();
  let lastCopyAnnouncement = "";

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

  function isUsageTabActive() {
    const tab = document.querySelector('.nav-tab[data-view="usage"]');
    return Boolean(tab && tab.getAttribute("aria-selected") === "true");
  }

  function legacyCopy(text) {
    const previousFocus = document.activeElement;
    const field = Object.assign(document.createElement("textarea"), { value: text });
    field.setAttribute("readonly", "");
    field.style.cssText = "position:fixed;inset-block-start:0;opacity:0";
    document.body.append(field);
    field.select();
    try {
      return document.execCommand("copy");
    } finally {
      field.remove();
      if (previousFocus && typeof previousFocus.focus === "function") {
        previousFocus.focus({ preventScroll: true });
      }
    }
  }

  function reportCopy(button, ok) {
    const tip = button.nextElementSibling;
    clearTimeout(copyTimers.get(button));
    button.removeAttribute("data-copied");
    button.removeAttribute("data-failed");
    let message = ok ? "복사됨" : "복사 실패";
    if (message === lastCopyAnnouncement) message += "\u00A0";
    lastCopyAnnouncement = message;
    if (tip) tip.textContent = "";
    void button.offsetWidth;
    button.setAttribute(ok ? "data-copied" : "data-failed", "");
    requestAnimationFrame(() => {
      if (tip) tip.textContent = message;
    });
    copyTimers.set(
      button,
      setTimeout(() => {
        button.removeAttribute("data-copied");
        button.removeAttribute("data-failed");
        if (tip) tip.textContent = "";
      }, 2000)
    );
  }

  async function runCopy(button, target) {
    if (!button || !target) return;
    const text = target.matches("input, textarea")
      ? target.value
      : (target.innerText || target.textContent || "").trim();
    if (!text) return;
    try {
      if (navigator.clipboard && navigator.clipboard.writeText) {
        await navigator.clipboard.writeText(text);
      } else if (!legacyCopy(text)) {
        throw new Error("copy failed");
      }
      reportCopy(button, true);
    } catch (_) {
      try {
        if (legacyCopy(text)) {
          reportCopy(button, true);
        } else {
          reportCopy(button, false);
        }
      } catch (_err) {
        reportCopy(button, false);
      }
    }
  }

  // Invoker Commands (`command="--copy" commandfor="..."`) with feature-detected fallback
  if ("CommandEvent" in window) {
    document.addEventListener(
      "command",
      (event) => {
        if (event.command === "--copy") {
          runCopy(event.source, event.target);
        }
      },
      true
    );
  } else {
    document.addEventListener("click", (event) => {
      if (event.defaultPrevented) return;
      const button = event.target.closest('button[command="--copy"]');
      if (!button) return;
      const targetId = button.getAttribute("commandfor");
      const target = targetId ? document.getElementById(targetId) : null;
      if (target) runCopy(button, target);
    });
  }

  function matchesQuery(fields) {
    const q = usageState.query.trim().toLowerCase();
    if (!q) return true;
    return fields.some((f) => String(f || "").toLowerCase().includes(q));
  }

  function renderCopyButton(targetId, labelText) {
    return `<span class="usage-copy-wrap">
      <button type="button" class="usage-copy-btn" command="--copy" commandfor="${esc(targetId)}">${esc(labelText || "복사")}</button>
      <span class="usage-copy-tip" role="status"></span>
    </span>`;
  }

  function paintUsageView() {
    const host = document.getElementById("viewHost");
    if (!host || !isUsageTabActive()) return;
    const data = usageState.data;
    if (!data) {
      host.innerHTML = `<div class="usage-page"><div class="usage-section">사용법 교본을 불러오는 중...</div></div>`;
      return;
    }

    const st = data.live_status || {};
    const f = usageState.filter;
    const showEngine = f === "all" || f === "engine";
    const showSkills = f === "all" || f === "skills";
    const showPrompts = f === "all" || f === "prompts";
    const showTelegram = f === "all" || f === "telegram";

    const filteredSkills = (data.skills || []).filter((sk) =>
      matchesQuery([sk.id, sk.title_ko, sk.description_ko, sk.trigger_example, sk.copy_prompt, (sk.tools || []).join(" ")])
    );
    const filteredPrompts = (data.quick_prompts || []).filter((qp) =>
      matchesQuery([qp.title_ko, qp.when_ko, qp.prompt, (qp.tools || []).join(" ")])
    );
    const filteredTg = (data.telegram_commands || []).filter((tc) =>
      matchesQuery([tc.command, tc.description_ko, tc.example])
    );
    const filteredSteps = (data.engine_steps || []).filter((step) =>
      matchesQuery([step.title_ko, step.summary_ko, step.badge])
    );

    const filterBtns = [
      ["all", "전체"],
      ["skills", `내 스킬 (${(data.skills || []).length})`],
      ["prompts", "복사 프롬프트"],
      ["engine", "V2 엔진 작동법"],
      ["telegram", "텔레그램 명령"],
    ]
      .map(
        ([key, label]) =>
          `<button type="button" class="usage-filter-btn" data-usage-filter="${key}" aria-pressed="${String(f === key)}">${esc(label)}</button>`
      )
      .join("");

    const skillsHtml = filteredSkills.length
      ? `<div class="usage-cards-grid">${filteredSkills
          .map((sk, idx) => {
            const pid = `usage-skill-prompt-${idx}`;
            const isCore = sk.category === "core";
            const toolsHtml = (sk.tools || [])
              .map((t) => `<span class="usage-tool-pill">${esc(t)}</span>`)
              .join("");
            return `<article class="usage-card ${isCore ? "core" : ""}">
              <div class="usage-card-top">
                <h4 class="usage-card-title">${esc(sk.title_ko)}</h4>
                <span class="usage-badge ${isCore ? "core" : ""}">${isCore ? "핵심 추천" : "보조 스킬"}</span>
              </div>
              <p class="usage-card-desc">${esc(sk.description_ko)}</p>
              <div class="usage-tool-row">${toolsHtml}</div>
              <div class="usage-prompt-box">
                <pre class="usage-prompt-text" id="${pid}">${esc(sk.copy_prompt)}</pre>
                ${renderCopyButton(pid, "복사")}
              </div>
            </article>`;
          })
          .join("")}</div>`
      : `<div class="usage-empty">검색어와 일치하는 스킬이 없습니다.</div>`;

    const promptsHtml = filteredPrompts.length
      ? `<div class="usage-cards-grid">${filteredPrompts
          .map((qp, idx) => {
            const pid = `usage-qp-${idx}`;
            const toolsHtml = (qp.tools || [])
              .map((t) => `<span class="usage-tool-pill">${esc(t)}</span>`)
              .join("");
            return `<article class="usage-card">
              <div class="usage-card-top">
                <h4 class="usage-card-title">${esc(qp.title_ko)}</h4>
              </div>
              <p class="usage-card-desc">${esc(qp.when_ko)}</p>
              <div class="usage-tool-row">${toolsHtml}</div>
              <div class="usage-prompt-box">
                <pre class="usage-prompt-text" id="${pid}">${esc(qp.prompt)}</pre>
                ${renderCopyButton(pid, "복사")}
              </div>
            </article>`;
          })
          .join("")}</div>`
      : `<div class="usage-empty">검색어와 일치하는 프롬프트가 없습니다.</div>`;

    const stepsHtml = filteredSteps.length
      ? `<div class="usage-steps-grid">${filteredSteps
          .map(
            (s) => `<article class="usage-step-card">
              <div class="usage-step-top">
                <span class="usage-step-num">${s.step}</span>
                <span class="usage-badge core">${esc(s.badge)}</span>
              </div>
              <strong>${esc(s.title_ko)}</strong>
              <p>${esc(s.summary_ko)}</p>
            </article>`
          )
          .join("")}</div>`
      : `<div class="usage-empty">검색어와 일치하는 단계가 없습니다.</div>`;

    const tgHtml = filteredTg.length
      ? `<div class="usage-tg-table">${filteredTg
          .map((tc, idx) => {
            const cid = `usage-tg-${idx}`;
            return `<div class="usage-tg-row">
              <div class="usage-tg-main">
                <span class="usage-tg-cmd" id="${cid}">${esc(tc.example)}</span>
                <span class="usage-tg-desc">${esc(tc.description_ko)}</span>
              </div>
              ${renderCopyButton(cid, "명령 복사")}
            </div>`;
          })
          .join("")}</div>`
      : `<div class="usage-empty">검색어와 일치하는 텔레그램 명령이 없습니다.</div>`;

    const habitsHtml = (data.habit_tips || [])
      .map(
        (tip, idx) => `<details ${idx === 0 ? "open" : ""}>
          <summary>${esc(tip.title_ko)}</summary>
          <div class="usage-accordion-body">${esc(tip.detail_ko)}</div>
        </details>`
      )
      .join("");

    host.innerHTML = `<div class="usage-page">
      <section class="usage-hero" aria-labelledby="usageHeroTitle">
        <div class="usage-hero-top">
          <div>
            <h2 id="usageHeroTitle">${esc(data.title_ko)}</h2>
            <p>${esc(data.intro_metaphor_ko)}</p>
          </div>
        </div>
        <div class="usage-status-strip">
          <div class="usage-stat">
            <span class="usage-stat-label">공통 워커 지침</span>
            <span class="usage-stat-value">${st.common_guide_registered ? `등록됨 (${st.common_guide_chars}자)` : "미등록"}</span>
          </div>
          <div class="usage-stat">
            <span class="usage-stat-label">프로젝트 개별 지침</span>
            <span class="usage-stat-value">${st.project_guide_count || 0} / ${st.project_count || 0}곳</span>
          </div>
          <div class="usage-stat">
            <span class="usage-stat-label">근무 인계장 재주입 대기</span>
            <span class="usage-stat-value">${st.reinject_ready_projects || 0}곳 · ${st.reinject_ready_items || 0}건</span>
          </div>
          <div class="usage-stat">
            <span class="usage-stat-label">승인 대기 규칙 제안</span>
            <span class="usage-stat-value">${st.pending_proposals_count || 0}건</span>
          </div>
          <div class="usage-stat">
            <span class="usage-stat-label">자동 스캔된 PC 스킬</span>
            <span class="usage-stat-value">${(data.skills || []).length}개</span>
          </div>
        </div>
        <div class="usage-scorecard-box">${esc(st.scorecard_summary_ko || "")}</div>
      </section>

      <div class="usage-toolbar">
        <input type="search" id="usageSearchInput" class="usage-search" placeholder="스킬·명령어·사용법 검색 (예: 플레이그라운드, 그림, 성적표)..." value="${esc(usageState.query)}" aria-label="사용법 검색">
        <div class="usage-filters" role="group" aria-label="섹션 필터">${filterBtns}</div>
      </div>

      ${
        showSkills
          ? `<section class="usage-section" aria-labelledby="usageSkillsTitle">
              <div class="usage-section-head">
                <h3 id="usageSkillsTitle">내 PC 설치 스킬 (자동 스캔 · 원클릭 복사)</h3>
                <span class="usage-section-sub">스캔 폴더: ${esc((data.skill_roots_scanned || []).join(" · ") || "없음")}</span>
              </div>
              ${skillsHtml}
            </section>`
          : ""
      }

      ${
        showPrompts
          ? `<section class="usage-section" aria-labelledby="usagePromptsTitle">
              <div class="usage-section-head">
                <h3 id="usagePromptsTitle">바로 붙여 쓰는 한국어 프롬프트 모음</h3>
                <span class="usage-section-sub">명령어를 외우지 않아도 복사해서 채팅창에 넣으면 바로 동작합니다</span>
              </div>
              ${promptsHtml}
            </section>`
          : ""
      }

      ${
        showEngine
          ? `<section class="usage-section" aria-labelledby="usageEngineTitle">
              <div class="usage-section-head">
                <h3 id="usageEngineTitle">V2 엔진 5단계 작동 원리 (D-027 ~ D-040)</h3>
                <span class="usage-section-sub">워커의 말을 믿지 않고 코어가 검증·기록·보호합니다</span>
              </div>
              ${stepsHtml}
            </section>
            <section class="usage-section usage-accordion" aria-labelledby="usageHabitsTitle">
              <div class="usage-section-head">
                <h3 id="usageHabitsTitle">AI를 가장 잘 쓰는 황금 습관 5가지</h3>
                <span class="usage-section-sub">눌러서 펼쳐 보기</span>
              </div>
              ${habitsHtml}
            </section>`
          : ""
      }

      ${
        showTelegram
          ? `<section class="usage-section" aria-labelledby="usageTgTitle">
              <div class="usage-section-head">
                <h3 id="usageTgTitle">텔레그램 봇 빠른 명령어</h3>
                <span class="usage-section-sub">외부에서도 영수증·성적표·건의함을 바로 확인합니다</span>
              </div>
              ${tgHtml}
            </section>`
          : ""
      }
    </div>`;

    const searchInput = document.getElementById("usageSearchInput");
    if (searchInput) {
      searchInput.addEventListener("input", (e) => {
        usageState.query = e.target.value;
        const pos = searchInput.selectionStart;
        paintUsageView();
        const nextInput = document.getElementById("usageSearchInput");
        if (nextInput) {
          nextInput.focus();
          if (typeof pos === "number") nextInput.setSelectionRange(pos, pos);
        }
      });
    }

    host.querySelectorAll("[data-usage-filter]").forEach((btn) => {
      btn.addEventListener("click", () => {
        usageState.filter = btn.dataset.usageFilter || "all";
        paintUsageView();
      });
    });
  }

  async function loadAndRenderUsage(forceReload) {
    if (!isUsageTabActive()) return;
    if (usageState.data && !forceReload) {
      paintUsageView();
      return;
    }
    if (usageState.loading) return;
    usageState.loading = true;
    paintUsageView();
    try {
      const headers = {};
      const token = getAuthToken();
      if (token) headers.Authorization = `Bearer ${token}`;
      const res = await fetch("/api/v1/guide/overview", { headers });
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      usageState.data = await res.json();
    } catch (err) {
      const host = document.getElementById("viewHost");
      if (host && isUsageTabActive()) {
        host.innerHTML = `<div class="usage-page"><div class="usage-section"><h3>불러오기 오류</h3><p>${esc(err.message)}</p></div></div>`;
      }
    } finally {
      usageState.loading = false;
      if (usageState.data && isUsageTabActive()) {
        paintUsageView();
      }
    }
  }

  function wireUsageTab() {
    const usageTab = document.querySelector('.nav-tab[data-view="usage"]');
    if (!usageTab) return;
    usageTab.addEventListener("click", () => {
      // Wait one microtask so app.js switchView finishes updating aria-selected & stage classes
      queueMicrotask(() => loadAndRenderUsage(false));
    });
    const refreshBtn = document.getElementById("refreshBtn");
    if (refreshBtn) {
      refreshBtn.addEventListener("click", () => {
        if (isUsageTabActive()) {
          queueMicrotask(() => loadAndRenderUsage(true));
        }
      });
    }
    if (isUsageTabActive()) {
      loadAndRenderUsage(false);
    }
  }

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", wireUsageTab);
  } else {
    wireUsageTab();
  }
})();
