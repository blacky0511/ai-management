//! Read-only Usage Guide & Live PC Skill Inventory for the Survey Corps HQ "사용법" tab (D-041).
//!
//! Safety boundaries:
//! - Strictly read-only: never modifies skills, ledger rows, or project files.
//! - Scans local user skill directories (`~/.agents/skills`, `~/.claude/skills`, `~/.codex/skills`)
//!   for `*/SKILL.md` YAML frontmatter (`name`, `description`), skipping hidden/system folders and
//!   masking any secret-like text before returning over HTTP.
//! - Never leaks OS user directory paths in API payloads (reports display labels like `~/.agents/skills`).

use crate::core::Ledger;
use crate::errors::CoreResult;
use crate::providers::redact_secrets_in_text;
use serde::Serialize;
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct DiscoveredSkill {
    pub id: String,
    pub title_ko: String,
    pub category: String,
    pub tools: Vec<String>,
    pub description_ko: String,
    pub raw_description: String,
    pub trigger_example: String,
    pub copy_prompt: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct GuideStep {
    pub step: usize,
    pub title_ko: String,
    pub summary_ko: String,
    pub badge: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct QuickPromptItem {
    pub id: String,
    pub title_ko: String,
    pub when_ko: String,
    pub tools: Vec<String>,
    pub prompt: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct TelegramCommandGuide {
    pub command: String,
    pub description_ko: String,
    pub example: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct HabitTip {
    pub title_ko: String,
    pub detail_ko: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ScreenTabGuide {
    pub tab_name: String,
    pub one_liner_ko: String,
    pub actions_ko: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SituationPlaybook {
    pub situation_ko: String,
    pub steps_ko: Vec<String>,
    pub tag: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SafetyBoundary {
    pub auto_allowed: Vec<String>,
    pub human_only: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct AiToolGuide {
    pub tool_name: String,
    pub best_for_ko: String,
    pub tip_ko: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct OmpGuideItem {
    pub id: String,
    pub badge: String,
    pub title_ko: String,
    pub summary_ko: String,
    pub bullets_ko: Vec<String>,
    pub copy_command: Option<String>,
    pub copy_label: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct LiveEngineStatus {
    pub project_count: usize,
    pub project_guide_count: usize,
    pub worker_settings_count: usize,
    pub common_guide_registered: bool,
    pub common_guide_chars: usize,
    pub reinject_ready_projects: usize,
    pub reinject_ready_items: usize,
    pub pending_proposals_count: usize,
    pub scorecard_summary_ko: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct GuideOverview {
    pub title_ko: String,
    pub intro_metaphor_ko: String,
    pub live_status: LiveEngineStatus,
    pub screen_tabs: Vec<ScreenTabGuide>,
    pub playbooks: Vec<SituationPlaybook>,
    pub safety_boundary: SafetyBoundary,
    pub ai_tools: Vec<AiToolGuide>,
    pub engine_steps: Vec<GuideStep>,
    pub skills: Vec<DiscoveredSkill>,
    pub skill_roots_scanned: Vec<String>,
    pub quick_prompts: Vec<QuickPromptItem>,
    pub telegram_commands: Vec<TelegramCommandGuide>,
    pub habit_tips: Vec<HabitTip>,
    pub omp_guide: Vec<OmpGuideItem>,
    pub organization_roster: crate::core::OrganizationRosterOverview,
}

struct SkillMetaKo {
    title_ko: &'static str,
    category: &'static str,
    description_ko: &'static str,
    trigger_example: &'static str,
    copy_prompt: &'static str,
}

fn known_skill_meta(name: &str) -> Option<SkillMetaKo> {
    match name {
        "playground" => Some(SkillMetaKo {
            title_ko: "슬라이더 디자인판 (Playground)",
            category: "core",
            description_ko: "말로 설명하기 어려운 색상·여백·카드 크기·배치를 브라우저 슬라이더로 직접 만져 보고, 마음에 든 설정을 원클릭 프롬프트로 복사합니다.",
            trigger_example: "/playground 또는 \"플레이그라운드로 띄워 줘\"",
            copy_prompt: "/playground 지금 보고 있는 화면의 카드 크기, 색상, 여백, 모서리 둥글기를 슬라이더와 색상 선택기로 조절할 수 있는 플레이그라운드를 만들어 줘.",
        }),
        "html-plan" => Some(SkillMetaKo {
            title_ko: "그림 기획서 1장 (HTML Plan)",
            category: "core",
            description_ko: "긴 글 계획서 대신 쉬운 요약·화면 목업·흐름 그림·선택지 결재판이 한 페이지에 담긴 HTML 기획서를 브라우저로 열어 줍니다.",
            trigger_example: "/html-plan 또는 \"코드 짜기 전에 그림으로 계획 보여 줘\"",
            copy_prompt: "/html-plan 이 기능의 개발 계획을 HTML 파일 하나로 만들어 줘. 쉬운 비유 요약, 화면 목업, 사용자·데이터 흐름 그림, 내가 고를 선택지 결재판을 넣고 브라우저로 열어 줘.",
        }),
        "grill-me" => Some(SkillMetaKo {
            title_ko: "기획 심문 인터뷰 (Grill Me)",
            category: "core",
            description_ko: "코딩 시작 전 AI가 쉬운 질문을 하나씩 던져 애매한 요구사항을 3~5분 안에 또렷하게 정리해 줍니다.",
            trigger_example: "/grill-me + 아이디어",
            copy_prompt: "/grill-me 새로 만들 기능을 코딩 전에 빈틈없이 정리하고 싶어. 비개발자 눈높이로 한 번에 질문 하나씩, 추천안과 함께 물어봐 줘.",
        }),
        "aside-browser" => Some(SkillMetaKo {
            title_ko: "내 로그인 브라우저 조종 (Aside)",
            category: "core",
            description_ko: "대표님이 로그인해 둔 Aside 브라우저로 웹 조사, 화면 확인, 스크린샷, 자료 수집을 진행합니다.",
            trigger_example: "\"Aside 브라우저로 이 페이지 확인해 줘\"",
            copy_prompt: "Aside 브라우저로 이 페이지를 열어서 핵심 내용과 화면 상태를 확인하고 5줄로 정리해 줘.",
        }),
        "smart-crawl" => Some(SkillMetaKo {
            title_ko: "스마트 웹 수집 (Smart Crawl)",
            category: "core",
            description_ko: "웹 문서나 페이지를 깔끔하게 읽어 와 핵심 정보만 구조화해서 정리합니다.",
            trigger_example: "\"이 URL 내용 정리해 줘\"",
            copy_prompt: "이 페이지의 핵심 내용과 우리가 참고할 만한 구조만 쉬운 한국어 표로 정리해 줘.",
        }),
        "browser-chrome" => Some(SkillMetaKo {
            title_ko: "크롬 브라우저 점검 (Browser Chrome)",
            category: "extra",
            description_ko: "크롬 화면을 열어 버튼 동작·화면 깨짐·콘솔 오류를 확인합니다.",
            trigger_example: "/browser-chrome",
            copy_prompt: "크롬으로 로컬 화면을 열어서 레이아웃 깨짐과 콘솔 오류가 없는지 점검해 줘.",
        }),
        "debug-chrome" => Some(SkillMetaKo {
            title_ko: "로그인 크롬 정밀 진단 (Debug Chrome)",
            category: "extra",
            description_ko: "9222 디버그 포트로 실제 크롬 프로필에 붙어 로그인·네트워크·보호 상태를 정밀 점검합니다.",
            trigger_example: "/debug-chrome",
            copy_prompt: "/debug-chrome 크롬 디버그 포트로 연결해서 네트워크 요청과 오류 원인을 확인해 줘.",
        }),
        "cross-review" => Some(SkillMetaKo {
            title_ko: "교차 코드 검수 (Cross Review)",
            category: "extra",
            description_ko: "작성한 AI와 다른 관점으로 변경분과 위험 요소를 한 번 더 훑어 봅니다.",
            trigger_example: "/cross-review",
            copy_prompt: "/cross-review 방금 수정한 변경분에 놓친 예외나 위험이 없는지 검수해 줘.",
        }),
        "guide" => Some(SkillMetaKo {
            title_ko: "작업 안내 가이드 (Guide)",
            category: "extra",
            description_ko: "현재 프로젝트에 맞는 작업 절차와 확인 사항을 안내합니다.",
            trigger_example: "/guide",
            copy_prompt: "/guide 이 프로젝트의 구조와 안전한 작업 순서를 쉽게 설명해 줘.",
        }),
        "packet-fidelity" => Some(SkillMetaKo {
            title_ko: "패킷 정합성 대조 (Packet Fidelity)",
            category: "extra",
            description_ko: "실제 브라우저 요청과 자동화 패킷의 헤더·순서·페이로드 차이를 대조합니다.",
            trigger_example: "/packet-fidelity",
            copy_prompt: "/packet-fidelity 실제 브라우저 패킷과 현재 코드의 요청 차이를 비교해 줘.",
        }),
        _ => None,
    }
}

impl Ledger {
    /// Builds the read-only Usage Guide payload combining live ledger state and installed PC skills.
    pub fn build_guide_overview(&self) -> CoreResult<GuideOverview> {
        let roots = default_skill_roots();
        self.build_guide_overview_with_skill_roots(&roots)
    }

    pub(crate) fn build_guide_overview_with_skill_roots(
        &self,
        roots: &[(&str, &str, PathBuf)],
    ) -> CoreResult<GuideOverview> {
        let projects = self.list_projects()?;
        let mut project_guide_count = 0usize;
        let mut worker_settings_count = 0usize;
        let mut reinject_ready_projects = 0usize;
        let mut reinject_ready_items = 0usize;

        for p in &projects {
            if self.get_project_worker_guide(&p.id)?.is_some() {
                project_guide_count += 1;
            }
            if self.get_project_worker_settings(&p.id)?.is_some() {
                worker_settings_count += 1;
            }
            if let Ok(pkt) = self.build_worker_reinjection_packet(&p.id, None, None) {
                if !pkt.is_empty() {
                    reinject_ready_projects += 1;
                    reinject_ready_items += pkt.items.len();
                }
            }
        }

        let common_guide = self.get_worker_common_guide()?;
        let common_guide_chars = common_guide
            .as_ref()
            .map(|g| g.guide_text.chars().count())
            .unwrap_or(0);
        let pending_proposals_count = self
            .list_rule_proposals(None, Some("pending"))
            .map(|v| v.len())
            .unwrap_or(0);
        let scorecard_summary_ko = self
            .build_metrics_scorecard(None, None)
            .map(|sc| sc.summary_ko)
            .unwrap_or_else(|_| "성적표를 불러오는 중입니다.".to_string());

        let (skills, skill_roots_scanned) = scan_skill_roots(roots);

        Ok(GuideOverview {
            title_ko: "조사병단 V2 사용법 · AI 스킬 교본".to_string(),
            intro_metaphor_ko: "서랍을 뒤질 필요 없이 본부 현관에 걸어 둔 '작전 교본 게시판'입니다. PC의 스킬 폴더 3곳(Antigravity · Claude Code · Codex)을 자동으로 읽어 오며, 버튼 한 번으로 바로 복사해 쓸 수 있습니다.".to_string(),
            live_status: LiveEngineStatus {
                project_count: projects.len(),
                project_guide_count,
                worker_settings_count,
                common_guide_registered: common_guide.is_some(),
                common_guide_chars,
                reinject_ready_projects,
                reinject_ready_items,
                pending_proposals_count,
                scorecard_summary_ko,
            },
            screen_tabs: vec![
                ScreenTabGuide {
                    tab_name: "병단 마을".to_string(),
                    one_liner_ko: "본부 메인 광장 — 일 시키기, 진행 확인, 3줄 영수증 결재".to_string(),
                    actions_ko: vec![
                        "아래 입력창에서 엘빈에게 바로 새 업무 지시".to_string(),
                        "완료된 직원 말풍선을 눌러 3줄 한글 영수증 확인 (합병은 자동, 보류된 일만 [합병하기] · 문제가 있으면 [되돌리기])".to_string(),
                        "오른쪽 위 게이지에서 클로드·제미나이·코덱스 주간 남은 한도(%) 확인".to_string(),
                    ],
                },
                ScreenTabGuide {
                    tab_name: "프로젝트".to_string(),
                    one_liner_ko: "내 프로젝트 등록과 '프로젝트 지침 3칸' 관리".to_string(),
                    actions_ko: vec![
                        "지켜야 할 것 · 기억해야 할 것 · 하지 말아야 할 것 3칸을 적으면 직원 출근 시 자동 전달".to_string(),
                        "허용 경로(직원이 만져도 되는 폴더)와 자동 검증 명령 확인".to_string(),
                        "프로젝트별 진행 과제와 과거 이력 조회".to_string(),
                    ],
                },
                ScreenTabGuide {
                    tab_name: "병단 명부".to_string(),
                    one_liner_ko: "AI 팀장(엘빈·리바이·한지)과 직원별 모델 배정표".to_string(),
                    actions_ko: vec![
                        "각 직원이 Claude / Gemini / Codex 중 어느 모델로 일하는지 확인".to_string(),
                        "한도가 부족한 모델의 직원을 여유 있는 모델로 교체".to_string(),
                    ],
                },
                ScreenTabGuide {
                    tab_name: "설정".to_string(),
                    one_liner_ko: "모든 프로젝트 공통 지침과 본부 기본 환경 확인".to_string(),
                    actions_ko: vec![
                        "전체 프로젝트 직원에게 공통으로 적용되는 기본 규칙 확인·수정".to_string(),
                        "로컬 API 토큰 인증 및 자동조종 상태 확인".to_string(),
                    ],
                },
            ],
            playbooks: vec![
                SituationPlaybook {
                    situation_ko: "새 일을 맡기고 싶을 때".to_string(),
                    tag: "기본 흐름".to_string(),
                    steps_ko: vec![
                        "병단 마을 아래 입력창에 프로젝트를 고르고 원하는 결과를 쉬운 말로 적습니다.".to_string(),
                        "엘빈이 회의 없이 바로 담당 직원에게 넘기고, 직원은 독립 작업방에서 일합니다. 끝나면 코어가 검증하고 다른 계열 AI가 독립 검수합니다.".to_string(),
                        "검증과 검수를 통과하면 자동으로 프로젝트에 합쳐집니다. 완료 알림이 오면 3줄 한글 영수증(①바꾼 것 ②확인 결과 ③남은 위험)을 읽고, 합병이 보류된 일만 이유를 확인해 [합병하기]나 [폐기]를 누릅니다.".to_string(),
                        "지시문에 [회의]를 붙이면 엘빈·리바이·한지 3인 회의를 먼저 열고, [자문]을 붙이면 가벼운 자문을 받은 뒤 시작합니다. [바로]는 회의·자문 없이 바로 시작하라는 뜻으로, 아무것도 붙이지 않았을 때와 같습니다.".to_string(),
                    ],
                },
                SituationPlaybook {
                    situation_ko: "합병한 결과가 이상하거나 문제가 생겼을 때".to_string(),
                    tag: "안전 복구".to_string(),
                    steps_ko: vec![
                        "완료된 작업 창에서 [되돌리기] 버튼을 누르고 짧은 사유를 적습니다(대표님만 가능).".to_string(),
                        "코어가 위험한 reset/강제 덮어쓰기 없이 안전한 '되돌리는 새 커밋(git revert)'을 만들고 기록합니다.".to_string(),
                        "남겨 둔 되돌림 사유는 다음 직원이 출근할 때 근무 인계장(D-038)으로 자동 전달돼 같은 실수를 막습니다.".to_string(),
                    ],
                },
                SituationPlaybook {
                    situation_ko: "테스트·검사 약화 경고가 떠서 합병이 막혔을 때".to_string(),
                    tag: "D-031 보호".to_string(),
                    steps_ko: vec![
                        "직원이 통과하려고 기존 테스트를 지우거나 건너뛰기(.skip 등)를 넣으면 코어가 합병을 자동으로 막습니다.".to_string(),
                        "독립 검수자가 붙인 한국어 설명을 보고 '진짜 필요한 변경'이면 사람 사유를 적어 확인 후 합병, 꼼수면 반려합니다.".to_string(),
                    ],
                },
                SituationPlaybook {
                    situation_ko: "오른쪽 위 AI 주간 한도(%)가 빨갛게 떨어졌을 때".to_string(),
                    tag: "한도 관리".to_string(),
                    steps_ko: vec![
                        "병단 명부 탭에서 한도가 넉넉한 다른 모델(예: 클로드 부족 시 제미나이)로 담당 모델을 바꿉니다.".to_string(),
                        "채팅이 너무 길어지면 토큰을 빨리 먹으므로 '기능 1개 = 새 채팅 1개' 습관을 지킵니다.".to_string(),
                    ],
                },
                SituationPlaybook {
                    situation_ko: "특정 프로젝트에서 계속 지켜야 할 규칙이 생겼을 때".to_string(),
                    tag: "지침·기억".to_string(),
                    steps_ko: vec![
                        "프로젝트 탭 → 해당 프로젝트의 3칸(지켜야 할 것 / 기억해야 할 것 / 하지 말아야 할 것)에 1줄로 적습니다.".to_string(),
                        "저장 즉시 SHA-256 판본이 기록되고, 다음 출근 직원부터 시스템 지침으로 자동 전달됩니다.".to_string(),
                    ],
                },
                SituationPlaybook {
                    situation_ko: "비슷한 실수가 자꾸 반복되는 것 같을 때".to_string(),
                    tag: "D-039 · D-040".to_string(),
                    steps_ko: vec![
                        "텔레그램 /scorecard(또는 이 화면 맨 위 성적표)에서 반려·결함 추이와 최다 반복 항목을 확인합니다.".to_string(),
                        "2회 이상 반복된 새 실수는 건의함(/proposals)에 규칙 제안서로 올라오며, 대표님이 승인·반영할 때만 지침에 1줄 추가됩니다.".to_string(),
                    ],
                },
            ],
            safety_boundary: SafetyBoundary {
                auto_allowed: vec![
                    "엘빈의 담당 배정과 작업 도면 작성 ([회의]를 붙인 일은 엘빈·리바이·한지 3인 회의)".to_string(),
                    "독립 작업방(git worktree) 안에서 허용 경로 파일만 수정".to_string(),
                    "프로젝트 검증 명령 실행 · 테스트 약화 감지 · 다른 모델 독립 검수".to_string(),
                    "3줄 한글 영수증 생성 · 근무 인계장 자동 재주입(비밀값 이중 차단)".to_string(),
                    "성적표 집계 · 반복 실수 분석 및 '제안서 초안' 작성(자동 수정 없음)".to_string(),
                    "검증과 독립 검수를 통과한 작업을 기준 브랜치에 자동 합병 (자동 합병이 켜져 있을 때. 충돌·검수 미통과·테스트 약화·비밀값 파일·데이터를 지우는 SQL 은 보류)".to_string(),
                ],
                human_only: vec![
                    "자동 합병이 보류된 작업의 합병([합병하기]) 및 합병 되돌리기([되돌리기])".to_string(),
                    "테스트 약화 경고 확인 통과 및 규칙 제안 승인·지침 반영".to_string(),
                    "금전 결제·충전·구독·광고 집행·환불".to_string(),
                    "파일·DB·계정·게시물 삭제, 초기화, 덮어쓰기".to_string(),
                    "외부 공개·발송(git push, 게시, 메일, 메시지) 및 운영 exe 교체·재시작".to_string(),
                ],
            },
            ai_tools: vec![
                AiToolGuide {
                    tool_name: "Antigravity (제미나이)".to_string(),
                    best_for_ko: "대표님 일상 대화·기획·그림 계획서(/html-plan)·슬라이더 디자인(/playground)·브라우저 확인·V2 총괄".to_string(),
                    tip_ko: "새 채팅에서 'ㅎㅇ'만 치면 자주 쓰는 명령어 메뉴판이 바로 뜹니다.".to_string(),
                },
                AiToolGuide {
                    tool_name: "Claude Code (클로드)".to_string(),
                    best_for_ko: "깊은 코드 수정·복잡한 버그 추적·V2 기본 코딩 워커·설정 건강검진(/checkup)".to_string(),
                    tip_ko: "기능 1개 작업이 끝나면 새 세션을 열고, 정리할 때 /simplify를 쓰면 깔끔합니다.".to_string(),
                },
                AiToolGuide {
                    tool_name: "Codex (오픈AI)".to_string(),
                    best_for_ko: "빠른 보조 코드 작성·독립 교차 의견 검토·V2 원탁회의/검수 참여".to_string(),
                    tip_ko: "/playground, /html-plan 공용 스킬도 똑같이 설치돼 있어 바로 부를 수 있습니다.".to_string(),
                },
            ],
            engine_steps: vec![
                GuideStep {
                    step: 1,
                    title_ko: "일 시키기 (목표·과제 등록)".to_string(),
                    summary_ko: "병단 마을 아래 입력창이나 프로젝트 탭, 텔레그램에서 할 일을 쉽게 적습니다. 프로젝트별 '지켜야 할 것·기억해야 할 것·하지 말아야 할 것'은 프로젝트 탭에서 관리합니다.".to_string(),
                    badge: "시작".to_string(),
                },
                GuideStep {
                    step: 2,
                    title_ko: "엘빈의 배정 (회의는 [회의]를 붙였을 때만)".to_string(),
                    summary_ko: "엘빈이 회의 없이 바로 담당 직원을 정해 일을 넘깁니다. [회의]를 붙인 일만 엘빈·리바이·한지가 먼저 반례 조건과 최소 수정 범위를 합의하고(의견이 다르면 한지가 중재), [자문]을 붙이면 가벼운 자문만 받습니다. 회의를 하지 않는 대신 모든 코딩 결과는 4단계의 검증과 독립 검수를 거칩니다.".to_string(),
                    badge: "D-030 · D-046".to_string(),
                },
                GuideStep {
                    step: 3,
                    title_ko: "격리 직원 출근 + 근무 인계장 자동 주입".to_string(),
                    summary_ko: "직원은 독립 작업방(worktree)에서 허용된 파일만 고칩니다. 출근할 때 공통 지침·프로젝트 지침·이전 반려/되돌림/검증된 기억(최대 2,400자)을 자동으로 받아 갑니다.".to_string(),
                    badge: "D-029 · D-038".to_string(),
                },
                GuideStep {
                    step: 4,
                    title_ko: "코어 3중 검문소 + 3줄 한글 영수증".to_string(),
                    summary_ko: "직원의 '됐어요' 말을 믿지 않고 ① 프로젝트 검증 명령 실행 ② 테스트 약화 자동 감지 ③ 다른 모델 계열 독립 검수를 거쳐 비개발자용 3줄 한글 영수증을 만듭니다.".to_string(),
                    badge: "D-031 · D-036 · D-037".to_string(),
                },
                GuideStep {
                    step: 5,
                    title_ko: "자동 합병 · 보류된 일만 대표 결재 + 성적표·건의함".to_string(),
                    summary_ko: "검증과 독립 검수를 통과하면 자동으로 합쳐집니다. 충돌·검수 미통과·테스트 약화·되돌리기 어려운 변경(비밀값 파일, 데이터를 지우는 SQL)으로 보류된 일만 영수증과 이유를 보고 [합병하기]를 누르고, 문제 시 사람 전용 [되돌리기](git revert)로 안전 복구합니다. 쌓인 결과는 성적표(/scorecard)와 반복 실수 건의함(/proposals)으로 이어집니다.".to_string(),
                    badge: "D-034 · D-037 · D-039 · D-040".to_string(),
                },
            ],
            skills,
            skill_roots_scanned,
            quick_prompts: vec![
                QuickPromptItem {
                    id: "qp-playground".to_string(),
                    title_ko: "UI 디자인 슬라이더로 직접 만지기".to_string(),
                    when_ko: "색상·여백·버튼 크기·카드 배치를 말로 설명하기 애매할 때".to_string(),
                    tools: vec!["Antigravity".into(), "Claude Code".into(), "Codex".into()],
                    prompt: "이 화면의 카드 크기, 색상, 여백, 모서리 둥글기를 슬라이더와 색상 선택기로 직접 만져 볼 수 있게 플레이그라운드로 띄워 줘.".to_string(),
                },
                QuickPromptItem {
                    id: "qp-html-plan".to_string(),
                    title_ko: "새 기능 그림 기획서 1장으로 보기".to_string(),
                    when_ko: "긴 글 계획서 대신 화면 목업·흐름 그림·선택지를 보고 결정할 때".to_string(),
                    tools: vec!["Antigravity".into(), "Claude Code".into(), "Codex".into()],
                    prompt: "코드 짜기 전에 이 기능 계획을 HTML 그림 계획서 1장으로 만들어서 브라우저로 열어 줘. 쉬운 비유 요약, 화면 목업, 흐름 그림, 내가 고를 선택지 결재판을 넣어 줘.".to_string(),
                },
                QuickPromptItem {
                    id: "qp-grill".to_string(),
                    title_ko: "코딩 전 쉬운 질문으로 기획 다듬기".to_string(),
                    when_ko: "아이디어만 떠올랐고 세부 결정이 아직 덜 정리됐을 때".to_string(),
                    tools: vec!["Antigravity".into(), "Claude Code".into()],
                    prompt: "/grill-me 내 아이디어를 코딩 전에 빈틈없이 정리하고 싶어. 초등학생도 이해하는 쉬운 말로 질문 1개씩, 추천안과 함께 물어봐 줘.".to_string(),
                },
                QuickPromptItem {
                    id: "qp-guide-draft".to_string(),
                    title_ko: "프로젝트 지침 3칸(지켜야 할 것·기억·금지) 뽑기".to_string(),
                    when_ko: "새 프로젝트를 V2에 맡기기 전 프로젝트 탭 지침을 채울 때".to_string(),
                    tools: vec!["Antigravity".into(), "Claude Code".into(), "Codex".into()],
                    prompt: "이 저장소를 읽어 보고 V2 프로젝트 지침 3칸(지켜야 할 것 / 기억해야 할 것 / 하지 말아야 할 것)과 허용 경로·검증 명령 초안을 1,500자 이내로 정리해 줘.".to_string(),
                },
                QuickPromptItem {
                    id: "qp-hi".to_string(),
                    title_ko: "치트시트 메뉴판 즉시 띄우기".to_string(),
                    when_ko: "Antigravity 새 채팅에서 자주 쓰는 명령어가 기억 안 날 때".to_string(),
                    tools: vec!["Antigravity".into()],
                    prompt: "ㅎㅇ".to_string(),
                },
            ],
            telegram_commands: vec![
                TelegramCommandGuide {
                    command: "/projects".to_string(),
                    description_ko: "등록된 전체 프로젝트 목록과 상태 보기".to_string(),
                    example: "/projects".to_string(),
                },
                TelegramCommandGuide {
                    command: "/summary <프로젝트ID>".to_string(),
                    description_ko: "특정 프로젝트 현황 + 최근 완료 작업의 3줄 영수증".to_string(),
                    example: "/summary adspower-packet".to_string(),
                },
                TelegramCommandGuide {
                    command: "/receipt <RunID>".to_string(),
                    description_ko: "특정 작업 1건의 3줄 한글 영수증(①바꾼 것 ②확인 ③남은 위험)".to_string(),
                    example: "/receipt <run_id>".to_string(),
                },
                TelegramCommandGuide {
                    command: "/scorecard [프로젝트ID]".to_string(),
                    description_ko: "코어 검증 성적표·지침/재주입 전후 비교·7일 반려 추이 (별칭 /metrics)".to_string(),
                    example: "/scorecard".to_string(),
                },
                TelegramCommandGuide {
                    command: "/proposals [프로젝트ID]".to_string(),
                    description_ko: "반복 실수에서 올라온 사람 승인 대기 규칙 제안 목록".to_string(),
                    example: "/proposals".to_string(),
                },
                TelegramCommandGuide {
                    command: "/runs <프로젝트ID>".to_string(),
                    description_ko: "최근 실행 작업 목록과 마지막 완료 영수증 보기".to_string(),
                    example: "/runs adspower-packet".to_string(),
                },
            ],
            habit_tips: vec![
                HabitTip {
                    title_ko: "기능 1개 = 새 채팅 1개".to_string(),
                    detail_ko: "채팅이 너무 길어지면 AI가 앞 내용을 흐리게 기억합니다. 큰 일이 하나 끝나면 새 채팅을 여는 게 결과 품질이 훨씬 높습니다.".to_string(),
                },
                HabitTip {
                    title_ko: "UI 수정은 캡처 첨부 또는 플레이그라운드".to_string(),
                    detail_ko: "글로 '조금 더 예쁘게'보다 화면 캡처를 붙이거나 /playground 슬라이더로 수치를 고른 뒤 복사해 주면 한 번에 정확히 반영됩니다.".to_string(),
                },
                HabitTip {
                    title_ko: "큰 변경 전에는 그림 기획서(/html-plan) 먼저".to_string(),
                    detail_ko: "코드를 500줄 고친 뒤 되돌리는 것보다, HTML 그림 계획서 1장에서 선택지를 먼저 고르고 시작하는 게 5배 빠릅니다.".to_string(),
                },
                HabitTip {
                    title_ko: "대화 중간에 추론 강도(Reasoning) 바꾸지 않기".to_string(),
                    detail_ko: "같은 채팅 안에서 추론 모드를 자주 바꾸면 맥락이 꼬일 수 있습니다. 복잡한 설계는 처음부터 깊은 모드로 시작하세요.".to_string(),
                },
                HabitTip {
                    title_ko: "잘 고쳐진 노하우는 지침 3칸이나 /learn에 저장".to_string(),
                    detail_ko: "같은 실수를 두 번 설명하지 않게 프로젝트 지침(지켜야 할 것·기억·금지)에 적어 두면 V2 직원이 다음 출근 때 자동으로 읽습니다.".to_string(),
                },
            ],
            omp_guide: vec![
                OmpGuideItem {
                    id: "omp-overview".to_string(),
                    badge: "자동 연결".to_string(),
                    title_ko: "OMP가 뭔가요? (V2 연결 구조)".to_string(),
                    summary_ko: "V2 본사(원탁회의·검수·승인)는 100% 그대로 두고, 아래쪽 실행기(GPT·클로드·딥시크)만 OMP 하나로 통일했습니다.".to_string(),
                    bullets_ko: vec![
                        "자동 OMP 연결: openai-codex(GPT), claude-cli(클로드), inferhub(딥시크·키미) — 직원 명부를 안 바꿔도 V2_OMP_ROUTING 스위치가 자동 연결합니다.".to_string(),
                        "제미나이(gemini-cli)는 구글 계정 보호를 위해 공식 agy 통로를 그대로 유지합니다.".to_string(),
                        "V2 실행 시 --no-extensions --no-context-files --no-session --no-tools 4중 자물쇠가 걸려 파일 읽기·수정만 허용하고 셸/외부전송은 차단합니다.".to_string(),
                    ],
                    copy_command: None,
                    copy_label: None,
                },
                OmpGuideItem {
                    id: "omp-sandbox-vanilla".to_string(),
                    badge: "직접 체험".to_string(),
                    title_ko: "터미널에서 순정 OMP 켜기 (연습장)".to_string(),
                    summary_ko: "운영 중인 조사병단 V2(~/.v2-worker)와 완전히 분리된 연습장에서 OMP CLI를 바로 켜서 대화·코딩 테스트를 할 수 있습니다.".to_string(),
                    bullets_ko: vec![
                        "Windows Terminal 또는 PowerShell을 열고 아래 한 줄을 붙여넣어 실행하세요.".to_string(),
                        "기본 역할 배정: default=Claude Sonnet 5.5, smol=DeepSeek V4.1 Flash, slow=Claude Opus 5.5, plan=GPT-6.2 Sol.".to_string(),
                        "로컬 GPU 다국어 기억(Mnemopi)이 프로젝트별로 분리되어 섞이지 않습니다.".to_string(),
                    ],
                    copy_command: Some(r#"& "C:\Users\앤기브마케팅\workspace\omp-sandbox\omp-sandbox.ps1""#.to_string()),
                    copy_label: Some("실행 명령 복사".to_string()),
                },
                OmpGuideItem {
                    id: "omp-sandbox-superkit".to_string(),
                    badge: "대형 작업".to_string(),
                    title_ko: "슈퍼킷(Superkit) 풀버전 켜기".to_string(),
                    summary_ko: "GPT로 큰 설계·대규모 리팩토링을 할 때 계획→검증 흐름을 강화해 주는 Superkit v0.2.1을 명시적으로 얹어 실행합니다.".to_string(),
                    bullets_ko: vec![
                        "실측 벤치마크에서 ChatGPT Pro 직결(gpt-6.2-sol) 완성도를 6/10 → 10/10으로 끌어올렸습니다.".to_string(),
                        "평소 빠른 작업은 순정 OMP가 더 가볍고 토큰을 아낍니다. 어려운 설계·리팩토링 때만 이 명령을 쓰세요.".to_string(),
                        "주의: GPT + Superkit은 직결(openai-codex)로 쓰세요 (InferHub 프록시 경유 시 암호화 추론 오류 발생).".to_string(),
                    ],
                    copy_command: Some(r#"& "C:\Users\앤기브마케팅\workspace\omp-sandbox\omp-superkit.ps1""#.to_string()),
                    copy_label: Some("슈퍼킷 명령 복사".to_string()),
                },
                OmpGuideItem {
                    id: "omp-models-effort".to_string(),
                    badge: "베스트 세팅".to_string(),
                    title_ko: "모델별 베스트 조합 · 생각 깊이 고르기".to_string(),
                    summary_ko: "직원 명부에서 최신 모델과 생각 깊이(최대 깊게 max ~ 가볍게 low)를 고르면 OMP --thinking 옵션으로 그대로 전달됩니다.".to_string(),
                    bullets_ko: vec![
                        "일반 개발·빠른 수정 1등: Claude Sonnet 5.5 (18초 초고속 · 10/10 만점).".to_string(),
                        "고난도 설계 1등: Claude Opus 5.5 · GPT-6.2 Sol · GPT-6.2 Astra · GPT-6 Astra(아스트라 6.0, gpt-6.0-astra 입력 시 자동 통역).".to_string(),
                        "테스트 보강 1등: DeepSeek V4.1 Flash (회귀 테스트 다량 작성) · UI/프론트: Gemini 4 (공식 agy).".to_string(),
                        "생각 깊이 팁: 평소엔 보통(medium)/가볍게(low), 어려운 일에만 깊게(high) 이상 선택. GPT 동시 작업은 2~3명 이하가 가장 쾌적합니다.".to_string(),
                    ],
                    copy_command: None,
                    copy_label: None,
                },
                OmpGuideItem {
                    id: "omp-shortcuts".to_string(),
                    badge: "조작법".to_string(),
                    title_ko: "OMP 안에서 자주 쓰는 단축키 · 명령어".to_string(),
                    summary_ko: "터미널에서 OMP를 켰을 때 이 4가지만 알면 모델 전환·생각 깊이·종료까지 바로 다룰 수 있습니다.".to_string(),
                    bullets_ko: vec![
                        "/model 또는 Ctrl + P : 대화 도중 GPT · 클로드 · 딥시크 모델 즉시 교체.".to_string(),
                        "/thinking : 사고 깊이(low / medium / high / xhigh / max) 실시간 전환.".to_string(),
                        "/login : 구독 계정 재로그인 (구글 14번 Antigravity CLI는 정지 위험 있어 미사용).".to_string(),
                        "/exit 또는 Ctrl + C 두 번 : 작업 마치고 깔끔하게 종료.".to_string(),
                    ],
                    copy_command: None,
                    copy_label: None,
                },
                OmpGuideItem {
                    id: "omp-safety-rollback".to_string(),
                    badge: "안전·복구".to_string(),
                    title_ko: "보안 자물쇠 · 1초 롤백 · 모델 목록 점검".to_string(),
                    summary_ko: "공식 GitHub 릴리즈(v19.4.1)를 파일 지문(SHA256)으로 고정했고, 자동 업데이트·텔레메트리·유료 폴백을 모두 꺼뒀습니다.".to_string(),
                    bullets_ko: vec![
                        "1초 롤백: 특정 모델만 옛날 통로로 되돌리려면 v2/ops/load-v2-env.ps1의 V2_OMP_ROUTING 목록에서 해당 이름만 빼고 서버를 재시작하면 됩니다.".to_string(),
                        "보안 수칙: 출처 모르는 짝퉁 OMP npm 패키지나 비공식 플러그인은 설치하지 말고 고정된 공식 omp.exe만 사용하세요.".to_string(),
                        "아래 명령을 복사해 실행하면 V2 전용 OMP에 등록된 GPT 모델 목록을 즉시 확인할 수 있습니다.".to_string(),
                    ],
                    copy_command: Some(r#"$env:PI_CODING_AGENT_DIR="$env:USERPROFILE\.v2-worker\omp-home"; & "$env:USERPROFILE\.v2-worker\omp-bin\omp.exe" models find openai-codex"#.to_string()),
                    copy_label: Some("점검 명령 복사".to_string()),
                },
            ],
            organization_roster: crate::core::organization_roster_overview(),
        })
    }
}

fn default_skill_roots() -> Vec<(&'static str, &'static str, PathBuf)> {
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from);
    let Some(home) = home else {
        return Vec::new();
    };
    vec![
        (
            "Antigravity",
            "~/.agents/skills",
            home.join(".agents").join("skills"),
        ),
        (
            "Claude Code",
            "~/.claude/skills",
            home.join(".claude").join("skills"),
        ),
        (
            "Codex",
            "~/.codex/skills",
            home.join(".codex").join("skills"),
        ),
    ]
}

fn scan_skill_roots(roots: &[(&str, &str, PathBuf)]) -> (Vec<DiscoveredSkill>, Vec<String>) {
    let mut by_name: BTreeMap<String, (Vec<String>, String)> = BTreeMap::new();
    let mut scanned = Vec::new();

    for (tool_label, display_root, dir_path) in roots {
        if !dir_path.is_dir() {
            continue;
        }
        scanned.push(format!("{tool_label} ({display_root})"));
        let Ok(entries) = fs::read_dir(dir_path) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let Some(folder_name) = path.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            if folder_name.starts_with('.') || folder_name.eq_ignore_ascii_case("synced") {
                continue;
            }
            let skill_md = path.join("SKILL.md");
            if !skill_md.is_file() {
                continue;
            }
            let Ok(raw) = fs::read_to_string(&skill_md) else {
                continue;
            };
            let (parsed_name, parsed_desc) = parse_skill_frontmatter(&raw);
            let name = parsed_name
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| folder_name.to_string());
            let clean_desc = parsed_desc
                .as_deref()
                .and_then(redact_secrets_in_text)
                .unwrap_or_default();

            let entry_slot = by_name
                .entry(name)
                .or_insert_with(|| (Vec::new(), String::new()));
            let label = (*tool_label).to_string();
            if !entry_slot.0.contains(&label) {
                entry_slot.0.push(label);
            }
            if entry_slot.1.is_empty() && !clean_desc.is_empty() {
                entry_slot.1 = clean_desc;
            }
        }
    }

    let mut skills: Vec<DiscoveredSkill> = by_name
        .into_iter()
        .map(|(id, (tools, raw_description))| {
            if let Some(meta) = known_skill_meta(&id) {
                DiscoveredSkill {
                    id,
                    title_ko: meta.title_ko.to_string(),
                    category: meta.category.to_string(),
                    tools,
                    description_ko: meta.description_ko.to_string(),
                    raw_description,
                    trigger_example: meta.trigger_example.to_string(),
                    copy_prompt: meta.copy_prompt.to_string(),
                }
            } else {
                let desc_ko = if raw_description.is_empty() {
                    "설치된 사용자 스킬입니다.".to_string()
                } else {
                    truncate_chars(&raw_description, 180)
                };
                let trigger = format!("/{id}");
                let prompt = format!("/{id} 지금 작업에 이 스킬을 적용해 줘.");
                DiscoveredSkill {
                    id: id.clone(),
                    title_ko: id,
                    category: "extra".to_string(),
                    tools,
                    description_ko: desc_ko,
                    raw_description,
                    trigger_example: trigger,
                    copy_prompt: prompt,
                }
            }
        })
        .collect();

    skills.sort_by(|a, b| {
        let rank = |s: &DiscoveredSkill| -> (u8, usize) {
            let cat_rank = if s.category == "core" { 0 } else { 1 };
            let pin_rank = match s.id.as_str() {
                "playground" => 0,
                "html-plan" => 1,
                "grill-me" => 2,
                "aside-browser" => 3,
                "smart-crawl" => 4,
                _ => 99,
            };
            (cat_rank, pin_rank)
        };
        rank(a).cmp(&rank(b)).then_with(|| a.id.cmp(&b.id))
    });

    (skills, scanned)
}

fn parse_skill_frontmatter(raw: &str) -> (Option<String>, Option<String>) {
    let trimmed = raw.trim_start_matches('\u{feff}');
    let mut lines = trimmed.lines();
    if lines.next().map(str::trim) != Some("---") {
        return (None, None);
    }
    let mut name: Option<String> = None;
    let mut desc: Option<String> = None;
    let mut in_multiline_desc = false;
    let mut desc_buf: Vec<String> = Vec::new();

    for line in lines {
        let t = line.trim();
        if t == "---" {
            break;
        }
        if in_multiline_desc {
            if line.starts_with(' ') || line.starts_with('\t') {
                if !t.is_empty() {
                    desc_buf.push(t.to_string());
                }
                continue;
            } else {
                in_multiline_desc = false;
            }
        }
        if let Some(rest) = line.strip_prefix("name:") {
            let val = strip_yaml_quotes(rest.trim());
            if !val.is_empty() {
                name = Some(val);
            }
        } else if let Some(rest) = line.strip_prefix("description:") {
            let val = rest.trim();
            if val == "|" || val == ">" || val == "|-" || val == ">-" {
                in_multiline_desc = true;
            } else {
                let clean = strip_yaml_quotes(val);
                if !clean.is_empty() {
                    desc = Some(clean);
                }
            }
        }
    }
    if desc.is_none() && !desc_buf.is_empty() {
        desc = Some(desc_buf.join(" "));
    }
    (name, desc)
}

fn strip_yaml_quotes(s: &str) -> String {
    let bytes = s.as_bytes();
    if bytes.len() >= 2
        && ((bytes[0] == b'"' && bytes[bytes.len() - 1] == b'"')
            || (bytes[0] == b'\'' && bytes[bytes.len() - 1] == b'\''))
    {
        s[1..s.len() - 1].trim().to_string()
    } else {
        s.to_string()
    }
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for (idx, ch) in s.chars().enumerate() {
        if idx >= max_chars {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
pub(crate) fn scan_dir_for_test(path: &std::path::Path) -> Vec<DiscoveredSkill> {
    let roots = vec![("TestTool", "~/.test/skills", path.to_path_buf())];
    scan_skill_roots(&roots).0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::ProjectInput;

    #[test]
    fn scans_temp_skill_roots_merges_tools_skips_hidden_and_masks_secrets() {
        let dir = tempfile::tempdir().unwrap();
        let agy = dir.path().join("agy");
        let claude = dir.path().join("claude");
        fs::create_dir_all(agy.join("playground")).unwrap();
        fs::create_dir_all(claude.join("playground")).unwrap();
        fs::create_dir_all(claude.join("custom-tool")).unwrap();
        fs::create_dir_all(claude.join(".system")).unwrap();

        fs::write(
            agy.join("playground").join("SKILL.md"),
            "---\nname: playground\ndescription: Interactive UI sandbox\n---\n# Body",
        )
        .unwrap();
        fs::write(
            claude.join("playground").join("SKILL.md"),
            "---\nname: playground\ndescription: Interactive UI sandbox\n---\n# Body",
        )
        .unwrap();
        fs::write(
            claude.join("custom-tool").join("SKILL.md"),
            "---\nname: custom-tool\ndescription: |\n  Uses Authorization: Bearer sk-live-9999999999999999 cleanly\n---\n",
        )
        .unwrap();
        fs::write(
            claude.join(".system").join("SKILL.md"),
            "---\nname: hidden-sys\ndescription: Should be skipped\n---\n",
        )
        .unwrap();

        let mut ledger = Ledger::open_in_memory().unwrap();
        ledger
            .init_project(ProjectInput {
                project_id: Some("p-guide".into()),
                name: "Guide Proj".into(),
                repository_root: ".".into(),
                base_branch: "main".into(),
                development_branch: "dev".into(),
                summary: String::new(),
                objective: "obj".into(),
                scope: vec![],
                prohibited_scope: vec![],
                constraints: vec![],
                acceptance: vec!["ok".into()],
            })
            .unwrap();
        ledger
            .set_worker_common_guide("- 최소 변경 원칙", "ceo")
            .unwrap();

        let roots = vec![
            ("Antigravity", "~/.agents/skills", agy),
            ("Claude Code", "~/.claude/skills", claude.clone()),
        ];
        let overview = ledger
            .build_guide_overview_with_skill_roots(&roots)
            .unwrap();

        assert_eq!(overview.live_status.project_count, 1);
        assert!(overview.live_status.common_guide_registered);
        assert_eq!(overview.screen_tabs.len(), 4);
        assert_eq!(overview.playbooks.len(), 6);
        assert!(!overview.safety_boundary.auto_allowed.is_empty());
        assert!(!overview.safety_boundary.human_only.is_empty());
        assert_eq!(overview.ai_tools.len(), 3);
        assert_eq!(overview.omp_guide.len(), 6);
        assert_eq!(overview.organization_roster.total_seats, 23);
        assert_eq!(overview.organization_roster.division1_seats, 11);
        assert!(overview.organization_roster.python_maintenance_restored);
        assert!(!overview.organization_roster.java_seat_created);
        assert!(overview.organization_roster.design_specialist_active);
        assert_eq!(overview.organization_roster.tech_stack_tiers.len(), 3);
        assert_eq!(overview.skills.len(), 2);
        assert_eq!(overview.skills[0].id, "playground");
        assert_eq!(overview.skills[0].category, "core");
        assert_eq!(overview.skills[0].tools, vec!["Antigravity", "Claude Code"]);

        let custom = overview
            .skills
            .iter()
            .find(|s| s.id == "custom-tool")
            .unwrap();
        assert!(!custom.description_ko.contains("sk-live-9999999999999999"));
        assert!(!overview.skills.iter().any(|s| s.id == "hidden-sys"));
        assert!(!scan_dir_for_test(&claude).is_empty());
    }
}
