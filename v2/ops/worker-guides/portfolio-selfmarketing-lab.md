## 저장소 지도
네이버 플레이스 키워드 순위 추적 서비스. Java 17 · Spring Boot 3.3 · Thymeleaf · MyBatis · PostgreSQL, 화면은 Tailwind CSS와 Vanilla JS(jQuery).
- `src/main/java/self/marketing/lab/`: `controller/`(웹 요청) → `service/`(비즈니스 로직) → `dao/`(MyBatis 매퍼 인터페이스), `entity/`·`parameter/`(모델·조회 조건)
- 같은 패키지의 `collector/`·`job/`·`async/`·`util/naver/`: 네이버 수집(전송·프록시·속도 제한), 예약 작업, 응답 파싱. `conf/`: 인터셉터·보안·스케줄 설정과 `Constants`
- `src/main/resources/sql/*.xml`: DAO와 짝인 SQL 매퍼. `schema.sql`: 테이블 정의
- `src/main/resources/templates/`: Thymeleaf 화면(`include/`에 공통 head·navbar·footer). `static/custom/js/`: 직접 쓴 JS. `static/assets/`: CSS와 외부 라이브러리
- `src/test/java/`: JUnit 5 테스트(본 코드와 같은 패키지). `src/test/js/`, `src/test/python/`: 화면 스크립트와 Python 보조 코드 테스트
- `scripts/`: 수집 보조 Python(`integrated_pc_observations.py`는 빌드에 포함된다), 릴리스·검증 스크립트. `smartplace-service/`: 리뷰 답글용 별도 Python 서비스
- 루트의 `test_*.py`·`ralph_iter*.py`·`analyze_*.py`·`*.png`·`plan*.md`, `captures/`, `outputs/`, `transfer/`, `docs/`: 과거 조사 스크립트·캡처·산출물·문서

## 작업 규칙
- SQL은 `sql/*.xml`에만 둔다. DAO는 `BaseDao`를 상속한 `@Mapper` 인터페이스이고, 메서드를 추가하면 같은 id의 구문을 짝 XML에 넣는다.
- SQL은 PostgreSQL 문법으로 쓴다(기존 매퍼의 `ILIKE`, `ON CONFLICT`, `LIMIT … OFFSET` 참고). MariaDB·MySQL 전용 문법을 쓰지 않는다.
- `src/main/resources-{local,dev,prd}/`의 `application.properties`·`system.properties`는 저장소에 없다. 만들지 않는다. 설정값은 `SystemProperties.getProperty`나 `Constants`로 읽는다.
- CSS는 `tailwind.css → theme.css → components.css` 순서로 로드된다. 색상 토큰은 `theme.css`, 공통 컴포넌트는 `components.css`에 두고, `tailwind.css`와 `*.min.*` 외부 라이브러리 파일은 고치지 않는다.
- `templates/keyword/keyword.html`·`keyword_fragment.html`, `templates/rank/place.html`, `components.css`, `sql/memberPlace.xml`은 테스트가 파일 내용을 직접 읽어 검사한다(`src/test/java/.../template/`, `dao/`, `src/test/js/`). 바꾸면 해당 테스트를 함께 본다.
- 새 테스트는 Spring 컨텍스트(`@SpringBootTest`), DB, 외부 API, 프록시, 하위 프로세스, `system.properties`의 실제 설정값(`Constants`) 없이 돌아야 한다. 기존 `*OfflineTest`처럼 대역과 합성 데이터를 쓴다.
- `NaverUtilTest`, `NaverGraphqlUtilTest`, `NaverAdUtilTest`, `GoogleUtilTest`, `PlaceJobTest`, `SelfMarketingLabApplicationTests`는 실서비스·DB를 호출한다. 본보기로 삼지 않는다.
- 오프라인 테스트 실행 목록은 `scripts/verify-place-offline.py`의 `TESTS`에 따로 있다. 새 테스트 클래스를 만들었으면 요약에 클래스 이름을 적는다.
- 루트의 `test_*.py` 등 조사 스크립트는 실제 네이버·프록시를 호출한다. 테스트로 취급하지 않는다.
- 조사 스크립트·캡처·산출물·문서, `schema.sql`·`init-db.sql`, `*.bat`·`run-*.sh`·`nginx.conf`, `scripts/`의 릴리스 스크립트(`Place-Release.ps1`, `stage-place-*.py`)는 고치거나 지우지 않는다.
