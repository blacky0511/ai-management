'use strict';

// Read-only excerpts of scout-office-dev/pilot-runs/code-council-706313ded897.json.
const councilCases = {
 display: {
  title: '금액 표시 점검', route: '이견 1건', ticket: 'FUN-08fce6b6700e4ba4',
  topic: '화면이 금액의 부호를 보존하는가?', opinions: ['유지', '유지', '수정'],
  decision: '세 번째 시험 팀장만 발견한 오류를 재현하니 −7이 7로 표시됐다. 엘빈은 표시 함수 수정과 음수·0·양수 검사를 최종 지시에 넣었다.',
  assignment: '셀프배포 담당 1명에게 배정', review: '팀장 3이 제출본에서 −7, 0, 7을 검증했다.',
  hash: '877340c2457987598736117d5c298333af9fc5b57b14bb337c3f97ca4e0eeb6a'
 },
 guide: {
  title: '도움말 오탈자', route: '의견 일치', ticket: 'FUN-a249ae4a73024f1d',
  topic: '도움말의 오탈자를 고칠까?', opinions: ['진행', '진행', '진행'],
  decision: '세 의견의 수정 범위가 같았다. 엘빈이 곧바로 도움말 수정을 지시했다.',
  assignment: '셀프배포 담당 1명에게 배정', review: '팀장 3이 수정한 파일과 제출본의 바이트를 대조했다.',
  hash: 'bccdb84326caa994690ac892e71007fc8d5fd10726507d17bfe0aa8ab7c0b645'
 },
 policy: {
  title: '환불 반올림 정책', route: '대표 결정 대기', ticket: 'FUN-4a2d6d8d0a69437d',
  topic: '환불 소수점 처리 기준을 누가 정할까?', opinions: ['대표 선택', '대표 선택', '대표 선택'],
  decision: '같은 환불에도 소수점 처리 기준에 따라 고객이 받는 금액이 달라진다. 엘빈이 대표에게 기준 선택을 요청했다.',
  assignment: '대표 선택 전 · 배정 0건'
 }
};
