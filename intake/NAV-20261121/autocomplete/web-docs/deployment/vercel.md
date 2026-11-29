# 독립 Vercel 배포

현재 배포 절차는 ../NAC_PROTOCOL.md 를 따릅니다.

새 Vercel 프로젝트와 새 PostgreSQL DB를 사용하세요. 원본 reward_1의 .vercel, .env, 운영 데이터는 복사하지 않습니다.

빌드는 자동 마이그레이션을 수행하지 않습니다. 전용 DB에서 명시적으로 prisma migrate deploy를 실행한 뒤 배포하세요.

현재 소스는 naver_autocomplete 저장소의 web/에 통합되어 있습니다. Vercel에서 이 저장소를 연결하고 Root Directory를 web으로 지정하세요. 기존 reward-1 프로젝트 대신 새 배포 프로젝트를 사용합니다.
