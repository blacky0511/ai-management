/* Standalone Survey Corps V2 "사용법" tab controller (zero edits to app.js) */
(() => {
  const usageState = {
    data: null,
    loading: false,
    filter: "tabs",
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
    const defaultLabel = button.dataset.defaultLabel || button.textContent || "복사";
    if (!button.dataset.defaultLabel) button.dataset.defaultLabel = defaultLabel;
    clearTimeout(copyTimers.get(button));
    button.removeAttribute("data-copied");
    button.removeAttribute("data-failed");
    let message = ok ? "복사됨" : "복사 실패";
    if (message === lastCopyAnnouncement) message += "\u00A0";
    lastCopyAnnouncement = message;
    if (tip) tip.textContent = "";
    void button.offsetWidth;
    button.setAttribute(ok ? "data-copied" : "data-failed", "");
    button.textContent = ok ? "복사됨 ✓" : "실패";
    requestAnimationFrame(() => {
      if (tip) tip.textContent = message;
    });
    copyTimers.set(
      button,
      setTimeout(() => {
        button.removeAttribute("data-copied");
        button.removeAttribute("data-failed");
        button.textContent = button.dataset.defaultLabel || "복사";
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
    const label = labelText || "복사";
    return `<span class="usage-copy-wrap">
      <button type="button" class="usage-copy-btn" data-default-label="${esc(label)}" command="--copy" commandfor="${esc(targetId)}">${esc(label)}</button>
      <span class="usage-copy-tip" role="status"></span>
    </span>`;
  }

  function getUsageTabs(data) {
    return [
      ["tabs", "화면 탭별"],
      ["playbooks", `상황별 (${(data.playbooks || []).length})`],
      ["omp", "OMP 사용법"],
      ["safety", "안전선 · AI"],
      ["skills", `내 스킬 (${(data.skills || []).length})`],
      ["prompts", "복사 프롬프트"],
      ["engine", "V2 엔진 · 습관"],
      ["telegram", "텔레그램 명령"],
    ];
  }

  function buildPanelContents(data) {
    const filteredTabs = (data.screen_tabs || []).filter((t) =>
      matchesQuery([t.tab_name, t.one_liner_ko, (t.actions_ko || []).join(" ")])
    );
    const filteredPlaybooks = (data.playbooks || []).filter((pb) =>
      matchesQuery([pb.situation_ko, pb.tag, (pb.steps_ko || []).join(" ")])
    );
    const filteredOmp = (data.omp_guide || []).filter((item) =>
      matchesQuery([
        item.title_ko,
        item.badge,
        item.summary_ko,
        (item.bullets_ko || []).join(" "),
        item.copy_command,
      ])
    );
    const filteredTools = (data.ai_tools || []).filter((t) =>
      matchesQuery([t.tool_name, t.best_for_ko, t.tip_ko])
    );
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
    const filteredHabits = (data.habit_tips || []).filter((h) =>
      matchesQuery([h.title_ko, h.detail_ko])
    );

    const screenTabsHtml = filteredTabs.length
      ? `<div class="usage-cards-grid">${filteredTabs
          .map(
            (t) => `<article class="usage-card">
              <div class="usage-card-top">
                <h4 class="usage-card-title">${esc(t.tab_name)}</h4>
                <span class="usage-badge core">상단 탭</span>
              </div>
              <p class="usage-card-desc">${esc(t.one_liner_ko)}</p>
              <ul class="usage-list">${(t.actions_ko || []).map((a) => `<li>${esc(a)}</li>`).join("")}</ul>
            </article>`
          )
          .join("")}</div>`
      : `<div class="usage-empty">검색어와 일치하는 화면 설명이 없습니다.</div>`;

    const playbooksHtml = filteredPlaybooks.length
      ? filteredPlaybooks
          .map(
            (pb, idx) => `<details ${idx === 0 ? "open" : ""}>
              <summary>${esc(pb.situation_ko)}<span class="usage-playbook-tag">${esc(pb.tag)}</span></summary>
              <div class="usage-accordion-body">
                <ol class="usage-playbook-steps">${(pb.steps_ko || []).map((s) => `<li>${esc(s)}</li>`).join("")}</ol>
              </div>
            </details>`
          )
          .join("")
      : `<div class="usage-empty">검색어와 일치하는 상황별 안내가 없습니다.</div>`;

    const sb = data.safety_boundary || { auto_allowed: [], human_only: [] };
    const safetyHtml = `<div class="usage-safety-grid">
      <div class="usage-safety-box auto">
        <h4>AI가 자동으로 처리하는 일</h4>
        <ul class="usage-list">${(sb.auto_allowed || []).map((x) => `<li>${esc(x)}</li>`).join("")}</ul>
      </div>
      <div class="usage-safety-box human">
        <h4>대표님 클릭·승인 없이 절대 못 하는 일</h4>
        <ul class="usage-list">${(sb.human_only || []).map((x) => `<li>${esc(x)}</li>`).join("")}</ul>
      </div>
    </div>`;

    const ompHtml = filteredOmp.length
      ? `<div class="usage-cards-grid">${filteredOmp
          .map((item, idx) => {
            const cid = `usage-omp-cmd-${idx}`;
            const cmdBox = item.copy_command
              ? `<div class="usage-prompt-box">
                  <pre class="usage-prompt-text" id="${cid}">${esc(item.copy_command)}</pre>
                  ${renderCopyButton(cid, item.copy_label || "명령 복사")}
                </div>`
              : "";
            return `<article class="usage-card ${idx < 3 ? "core" : ""}">
              <div class="usage-card-top">
                <h4 class="usage-card-title">${esc(item.title_ko)}</h4>
                <span class="usage-badge core">${esc(item.badge)}</span>
              </div>
              <p class="usage-card-desc">${esc(item.summary_ko)}</p>
              <ul class="usage-list">${(item.bullets_ko || []).map((b) => `<li>${esc(b)}</li>`).join("")}</ul>
              ${cmdBox}
            </article>`;
          })
          .join("")}</div>`
      : `<div class="usage-empty">검색어와 일치하는 OMP 안내가 없습니다.</div>`;

    const aiToolsHtml = filteredTools.length
      ? `<div class="usage-cards-grid">${filteredTools
          .map(
            (t) => `<article class="usage-card">
              <div class="usage-card-top">
                <h4 class="usage-card-title">${esc(t.tool_name)}</h4>
              </div>
              <p class="usage-card-desc">${esc(t.best_for_ko)}</p>
              <p class="usage-card-desc"><strong>활용 팁:</strong> ${esc(t.tip_ko)}</p>
            </article>`
          )
          .join("")}</div>`
      : `<div class="usage-empty">검색어와 일치하는 AI 도구 설명이 없습니다.</div>`;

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

    const habitsHtml = filteredHabits.length
      ? filteredHabits
          .map(
            (tip, idx) => `<details ${idx === 0 ? "open" : ""}>
              <summary>${esc(tip.title_ko)}</summary>
              <div class="usage-accordion-body">${esc(tip.detail_ko)}</div>
            </details>`
          )
          .join("")
      : `<div class="usage-empty">검색어와 일치하는 습관 팁이 없습니다.</div>`;

    const safetyMatches =
      matchesQuery([...(sb.auto_allowed || []), ...(sb.human_only || []), "안전선", "승인"]) ||
      filteredTools.length > 0;

    return {
      tabs: {
        hasMatch: filteredTabs.length > 0,
        html: `<section class="usage-section" aria-labelledby="usageScreenTabsTitle">
          <div class="usage-section-head">
            <h3 id="usageScreenTabsTitle">화면 탭별 한눈에 보기 (어디서 뭘 누르나요?)</h3>
            <span class="usage-section-sub">상단 4개 탭의 역할 정리</span>
          </div>
          ${screenTabsHtml}
        </section>`,
      },
      playbooks: {
        hasMatch: filteredPlaybooks.length > 0,
        html: `<section class="usage-section usage-accordion" aria-labelledby="usagePlaybooksTitle">
          <div class="usage-section-head">
            <h3 id="usagePlaybooksTitle">상황별 "이럴 땐 이렇게" (6가지)</h3>
            <span class="usage-section-sub">막힐 때 해당 상황을 눌러 순서대로 따라 하세요</span>
          </div>
          ${playbooksHtml}
        </section>`,
      },
      omp: {
        hasMatch: filteredOmp.length > 0,
        html: `<section class="usage-section" aria-labelledby="usageOmpTitle">
          <div class="usage-section-head">
            <h3 id="usageOmpTitle">OMP 통합 하네스 사용법 (우리 PC 세팅 기준)</h3>
            <span class="usage-section-sub">V2 자동 연결 · 연습장 실행 · 슈퍼킷 · 단축키 · 1초 롤백</span>
          </div>
          ${ompHtml}
        </section>`,
      },
      safety: {
        hasMatch: safetyMatches,
        html: `<div class="usage-panel-stack">
          <section class="usage-section" aria-labelledby="usageSafetyTitle">
            <div class="usage-section-head">
              <h3 id="usageSafetyTitle">안전선 한눈에 보기 (AI 자동 범위 vs 대표님 전용)</h3>
              <span class="usage-section-sub">위험한 작업은 코드와 DB 양쪽에서 차단됩니다</span>
            </div>
            ${safetyHtml}
          </section>
          <section class="usage-section" aria-labelledby="usageAiToolsTitle">
            <div class="usage-section-head">
              <h3 id="usageAiToolsTitle">AI 3종(Antigravity · 클로드 코드 · 코덱스) 언제 뭘 쓰나요?</h3>
              <span class="usage-section-sub">역할별 추천 도구</span>
            </div>
            ${aiToolsHtml}
          </section>
        </div>`,
      },
      skills: {
        hasMatch: filteredSkills.length > 0,
        html: `<section class="usage-section" aria-labelledby="usageSkillsTitle">
          <div class="usage-section-head">
            <h3 id="usageSkillsTitle">내 PC 설치 스킬 (자동 스캔 · 원클릭 복사)</h3>
            <span class="usage-section-sub">스캔 폴더: ${esc((data.skill_roots_scanned || []).join(" · ") || "없음")}</span>
          </div>
          ${skillsHtml}
        </section>`,
      },
      prompts: {
        hasMatch: filteredPrompts.length > 0,
        html: `<section class="usage-section" aria-labelledby="usagePromptsTitle">
          <div class="usage-section-head">
            <h3 id="usagePromptsTitle">바로 붙여 쓰는 한국어 프롬프트 모음</h3>
            <span class="usage-section-sub">명령어를 외우지 않아도 복사해서 채팅창에 넣으면 바로 동작합니다</span>
          </div>
          ${promptsHtml}
        </section>`,
      },
      engine: {
        hasMatch: filteredSteps.length > 0 || filteredHabits.length > 0,
        html: `<div class="usage-panel-stack">
          <section class="usage-section" aria-labelledby="usageEngineTitle">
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
          </section>
        </div>`,
      },
      telegram: {
        hasMatch: filteredTg.length > 0,
        html: `<section class="usage-section" aria-labelledby="usageTgTitle">
          <div class="usage-section-head">
            <h3 id="usageTgTitle">텔레그램 봇 빠른 명령어</h3>
            <span class="usage-section-sub">외부에서도 영수증·성적표·건의함을 바로 확인합니다</span>
          </div>
          ${tgHtml}
        </section>`,
      },
    };
  }

  function renderSectionsHtml(data) {
    const panels = buildPanelContents(data);
    const tabs = getUsageTabs(data);
    const q = usageState.query.trim();

    if (q) {
      const matched = tabs
        .map(([key]) => panels[key])
        .filter((p) => p && p.hasMatch)
        .map((p) => p.html)
        .join("");
      return matched
        ? `<div class="usage-panel-stack">${matched}</div>`
        : `<div class="usage-section"><div class="usage-empty">"${esc(q)}"와 일치하는 사용법 항목이 없습니다.</div></div>`;
    }

    const active = tabs.some(([k]) => k === usageState.filter) ? usageState.filter : "tabs";
    return tabs
      .map(([key]) => {
        const isActive = key === active;
        return `<div class="usage-panel" role="tabpanel" id="usage-panel-${key}" data-usage-panel="${key}" aria-labelledby="usage-tab-${key}" ${
          isActive ? 'tabindex="0"' : 'hidden="until-found"'
        }>${panels[key].html}</div>`;
      })
      .join("");
  }

  function selectUsageTab(key, opts) {
    const options = opts || {};
    usageState.filter = key;
    const host = document.getElementById("viewHost");
    if (!host) return;
    const tabs = Array.from(host.querySelectorAll('[role="tab"][data-usage-filter]'));
    tabs.forEach((btn) => {
      const active = btn.dataset.usageFilter === key;
      btn.setAttribute("aria-selected", String(active));
      btn.setAttribute("tabindex", active ? "0" : "-1");
      btn.toggleAttribute("focusgroupstart", active);
      if (active) {
        if (options.focusTab) btn.focus({ preventScroll: true });
        if (typeof btn.scrollIntoView === "function") {
          try {
            btn.scrollIntoView({ block: "nearest", inline: "nearest", container: "nearest" });
          } catch (_) {
            btn.scrollIntoView({ block: "nearest", inline: "nearest" });
          }
        }
      }
    });

    if (usageState.query.trim()) {
      usageState.query = "";
      const searchInput = document.getElementById("usageSearchInput");
      if (searchInput) searchInput.value = "";
      updateBodyOnly();
      return;
    }

    const panels = Array.from(host.querySelectorAll('[role="tabpanel"][data-usage-panel]'));
    if (!panels.length) {
      updateBodyOnly();
      return;
    }
    panels.forEach((panel) => {
      const active = panel.dataset.usagePanel === key;
      if (active) {
        panel.removeAttribute("hidden");
        panel.setAttribute("tabindex", "0");
      } else {
        panel.setAttribute("hidden", "until-found");
        panel.removeAttribute("tabindex");
      }
    });
  }

  function wirePanelBeforeMatch() {
    const bodyEl = document.getElementById("usageBody");
    if (!bodyEl) return;
    bodyEl.querySelectorAll('[role="tabpanel"][data-usage-panel]').forEach((panel) => {
      panel.addEventListener("beforematch", () => {
        const key = panel.dataset.usagePanel;
        if (key && key !== usageState.filter) {
          selectUsageTab(key, { focusTab: false });
        }
      });
    });
  }

  function updateBodyOnly() {
    const bodyEl = document.getElementById("usageBody");
    if (!bodyEl || !usageState.data) return;
    bodyEl.innerHTML = renderSectionsHtml(usageState.data);
    wirePanelBeforeMatch();
    document.querySelectorAll('[role="tab"][data-usage-filter]').forEach((btn) => {
      const active = btn.dataset.usageFilter === usageState.filter && !usageState.query.trim();
      btn.setAttribute("aria-selected", String(active));
      btn.setAttribute("tabindex", active ? "0" : "-1");
      btn.toggleAttribute("focusgroupstart", active);
    });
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
    const tabs = getUsageTabs(data);
    if (!tabs.some(([k]) => k === usageState.filter)) {
      usageState.filter = "tabs";
    }
    const active = usageState.filter;
    const filterBtns = tabs
      .map(([key, label]) => {
        const isActive = key === active && !usageState.query.trim();
        return `<button type="button" role="tab" id="usage-tab-${key}" class="usage-filter-btn" data-usage-filter="${key}" aria-selected="${String(isActive)}" tabindex="${isActive ? "0" : "-1"}" ${isActive ? "focusgroupstart" : ""}>${esc(label)}</button>`;
      })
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
        ${
          st.scorecard_summary_ko
            ? `<details class="usage-scorecard-details">
                <summary>성적표 · 현황 요약 보기</summary>
                <div class="usage-scorecard-box">${esc(st.scorecard_summary_ko)}</div>
              </details>`
            : ""
        }
      </section>

      <div class="usage-toolbar">
        <input type="search" id="usageSearchInput" class="usage-search" placeholder="전체 탭 빠른 검색 (예: OMP, 슈퍼킷, 되돌리기, 한도)..." value="${esc(usageState.query)}" aria-label="사용법 검색">
        <div class="usage-filters" role="tablist" focusgroup="tablist nomemory" aria-label="사용법 목차 탭">${filterBtns}</div>
      </div>

      <div id="usageBody" class="usage-panels">${renderSectionsHtml(data)}</div>
    </div>`;

    wirePanelBeforeMatch();

    const searchInput = document.getElementById("usageSearchInput");
    if (searchInput) {
      searchInput.addEventListener("input", (e) => {
        usageState.query = e.target.value;
        updateBodyOnly();
      });
    }

    const tabButtons = Array.from(host.querySelectorAll('[role="tab"][data-usage-filter]'));
    tabButtons.forEach((btn, index) => {
      btn.addEventListener("click", () => {
        selectUsageTab(btn.dataset.usageFilter || "tabs", { focusTab: false });
      });
      btn.addEventListener("keydown", (e) => {
        let nextIdx = -1;
        if (e.key === "ArrowRight") nextIdx = (index + 1) % tabButtons.length;
        else if (e.key === "ArrowLeft") nextIdx = (index - 1 + tabButtons.length) % tabButtons.length;
        else if (e.key === "Home") nextIdx = 0;
        else if (e.key === "End") nextIdx = tabButtons.length - 1;
        if (nextIdx >= 0) {
          e.preventDefault();
          selectUsageTab(tabButtons[nextIdx].dataset.usageFilter || "tabs", { focusTab: true });
        }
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
