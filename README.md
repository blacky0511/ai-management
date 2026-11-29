# 사장님용 3분 안내

대표님은 Aside 세션 **`총괄 HQ | CTO 겸 부사장 · DeepSeek Max`**(`5qn9cSya8HkeQeez`) 한 곳에 목표만 말씀하시면 됩니다. 대표 요청으로 보존되는 새 최상위 세션 한 개를 만들었습니다. 기존 시범 대화와 봇은 보존했습니다. `이전 총괄 기록 | 아침 브리핑`은 기존 예약·이력 보존용입니다.
운영 순서: 대표 목표 → 기획·자료·검수 팀장 회의 → CTO 결정 → 담당 팀장이 프로젝트 전담 직원 1곳에 위임 → 다른 팀장이 결과 검수 → CTO 보고. 세션 등록과 실제 가동은 다릅니다. 재테크 첫 시범 상태는 [현재 업무 기록](meeting-notes/D-20261121-01.md)에서 확인합니다.

## 매일 쓰는 명령 3개

1. **지금 상태 보기** (아무 세션에서)
   ```
   powershell -NoProfile -File C:\Users\앤기브마케팅\workspace\ai-management\state\health-check.ps1
   ```
   → 표 + 3줄 요약. 파일은 `state/health-latest.md`에 남습니다.

2. **상태표 갱신** (점검 + STATUS.md 다시 쓰기)
   ```
   powershell -NoProfile -File C:\Users\앤기브마케팅\workspace\ai-management\state\health-check.ps1 -WriteStatus
   ```

3. **총괄 새로 부팅** (새 세션에 붙여넣기)
   `hq\BOOT.md` 안의 코드블록을 그대로 복사.

## 사장님이 기억할 것
- 승인 4종(금전·삭제·권한·외부 공개)은 총괄이 절대 혼자 못 합니다. `hq\APPROVALS.md`에 쌓입니다.
- 보고는 5줄. 로그 안 붙입니다.
- 상태는 `state/projects.json` 하나만 진실로 봅니다. 인수인계 문서는 과거 기록입니다.