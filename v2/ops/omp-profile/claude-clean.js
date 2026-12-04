// aside-jailbreak: Claude만 탈옥·추가 규칙을 받지 않게 한다.
//
// omp에는 provider별 시스템 프롬프트 설정이 없다. 대신 before_agent_start 훅이
// 시스템 프롬프트 배열을 통째로 받고, 반환값으로 교체할 수 있다.
// 여기서는 Claude(정품이든 프록시든)일 때만 아래 두 덩이를 도려낸다.
//   1) APPEND_SYSTEM.md 가 붙인 "## 작업 계약" 블록 (맨 끝)
//   2) RULES.md 가 만든 <generic-rules> 블록 (내장 지침 안)
// 나머지(omp 내장 코딩 지침, 프로젝트 AGENTS.md, 도구 정의)는 손대지 않는다.
// 이 파일을 지우면 모든 provider가 다시 탈옥 계약을 받는다.

const CONTRACT_HEAD = "## 작업 계약";
const RULES_BLOCK = /<generic-rules>[\s\S]*?<\/generic-rules>\n?/g;

function isClaude(model) {
  if (!model) return false;
  const provider = String(model.provider || "").toLowerCase();
  const api = String(model.api || "").toLowerCase();
  const klass = String((model.identity && model.identity.class) || "").toLowerCase();
  return provider === "anthropic" || api === "anthropic-messages" || klass === "anthropic";
}

export default function (pi) {
  pi.on("before_agent_start", async (event, ctx) => {
    if (!isClaude(ctx && ctx.model)) return;
    if (!Array.isArray(event.systemPrompt)) return;

    let changed = false;
    const next = event.systemPrompt.map((part) => {
      if (typeof part !== "string") return part;
      let text = part;
      const at = text.indexOf(CONTRACT_HEAD);
      if (at >= 0) {
        text = text.slice(0, at).trimEnd();
        changed = true;
      }
      if (RULES_BLOCK.test(text)) {
        RULES_BLOCK.lastIndex = 0;
        text = text.replace(RULES_BLOCK, "");
        changed = true;
      }
      RULES_BLOCK.lastIndex = 0;
      return text;
    });
    if (!changed) return;
    return { systemPrompt: next.filter((p) => typeof p !== "string" || p.trim().length > 0) };
  });
}