'use strict';

const projectStreets = [
 { key: 'market', name: '군수 보급로', shops: ["partners","shopping","offerwall"] },
 { key: 'print', name: '명령서 골목', shops: ["press","autocomplete","web"] },
 { key: 'roads', name: '원정 가도', shops: ["traffic","marketing","place"] },
 { key: 'works', name: '병단 정비로', shops: ["haevi","gukbi","browser"] }
];

// One scout at each post. Text describes what the representative can observe.
const crewWorkrooms = {
 partners: { id: "eren", action: "원정 보급상회 근무", observation: "보급품의 견본과 장부를 맞춘다." },
 offerwall: { id: "connie", action: "보급표 교환소 근무", observation: "회수한 교환권을 묶음별로 정리한다." },
 autocomplete: { id: "historia", action: "명령서 필사실 근무", observation: "명령서의 색인과 표제어를 정리한다." },
 traffic: { id: "miche", action: "정찰 역참 근무", observation: "정찰 노선과 연락 시각을 대조한다." },
 shopping: { id: "sasha", action: "군수품 진열장 근무", observation: "보급 명세서와 창고의 물자를 맞춘다." },
 web: { id: "moblit", action: "원정 설계실 근무", observation: "도면에 기록한 관측 지점을 확인한다." },
 haevi: { id: "petra", action: "병단 정비소 근무", observation: "원정 장비의 정비 순서를 확인한다." },
 gukbi: { id: "oluo", action: "장비 계측실 근무", observation: "기록한 눈금과 장비의 기준값을 대조한다." },
 browser: { id: "armin", action: "관측 공방 근무", observation: "관측창으로 같은 표식을 비교한다." },
 marketing: { id: "mikasa", action: "전령 연락소 근무", observation: "지시서와 전달 순서를 대조한다." },
 place: { id: "eld", action: "원정 측량소 근무", observation: "원정 지도의 거리와 방위를 기록한다." },
 rail: { id: "marlowe", action: "원정 준비", observation: "승차권과 편성표를 대조한다." },
 dock: { id: "floch", action: "원정 준비", observation: "다음 수송에 쓸 보급표를 정리한다." },
 forest: { id: "ymir", action: "원정 준비", observation: "숲길의 표식과 관측 수첩을 맞춘다." },
};
