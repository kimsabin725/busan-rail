# 부산 RWA: 인프라 펀드 토큰화

**자산 1은 선박 환경 설비 리스채권, 자산 2는 부산신항 창고 지붕 태양광, 다음은 부산항 인프라**

> 결선 보완(요청 2026-12-10): 운영팀 요청에 따라 자산 2로 부산신항 창고 지붕 태양광을 더했다. 자산 2의 사업성은 [`docs/06-태양광사업성.md`](docs/06-태양광사업성.md)에 있고, 결선 장표는 [`docs/결선발표_v3.pdf`](docs/결선발표_v3.pdf)다. 아래의 리스채권 서술과 수익률(3.8% 등)은 자산 1의 것이다.

- 라이브 데모(설치 없이 바로 보기): https://busan-rwa-oido.vercel.app
- 결선 화면 셋(태양광 자산): [증권사 앱 예시](https://busan-rwa-oido.vercel.app/app/broker/) · [해외 투자자 화면](https://busan-rwa-oido.vercel.app/app/investor/) · [수탁기관 화면](https://busan-rwa-oido.vercel.app/app/custodian/)
- 피칭 영상(1차 제출): https://youtu.be/zNcaPaBtDQ8
- 데모 영상(1차 제출): https://youtu.be/9newypy7MEQ

부산의 실물자산(RWA)을 담은 펀드에 해외 투자자가 솔라나 토큰으로 투자하는 서비스다. 토큰은 역외 SPC 수탁기관이 서명한 한도까지만 발행되고, 실적 연동 자산의 분배는 보고 자료의 해시가 체인에 올라가야 실행되고, 누구나 자료 파일을 체인의 값과 대조할 수 있다. 저장소 이름 busan-rail은 임시다.

선박 설비 리스채권에서 시작해 부산항 인프라로 자산을 늘려 가는 전문투자자 사모펀드를 금융위 회신 260142의 전제에 맞춰 설계하고, 해외 전문투자자에게 솔라나 토큰으로 파는 창구다. 돈은 해외 투자자 → 역외 SPC(별도 운용사) → 국내 증권사(달러를 원화로 환전) → 국내 운용사 순으로 간다. 회신은 국내 MMF를 역외 펀드가 사는 구조에 한정된 답이어서, 실물자산 펀드에 적용되는지는 법령해석을 따로 받아야 한다. 해외 자금은 수익률이 높은 후순위 30%로 들어가고(손실이 나면 먼저 진다), 국내 전문투자자는 더 안전한 선순위를 산다. 해외 투자자 수령은 중간 가정에서 연 3.8%로 수익률만으로는 낮고, 해외 수요는 검증하지 않았다([`docs/03-경제성.md`](docs/03-경제성.md) 4절). 시범이며 실제 펀드와 투자자는 없다.

설계는 [`docs/DESIGN.md`](docs/DESIGN.md)에, 여덟 쪽짜리 안내는 [`docs/서비스안내.pdf`](docs/서비스안내.pdf)에, 발표 자료는 [`docs/발표자료.pdf`](docs/발표자료.pdf)에 있다.

## 지금 돌아가는 것

- devnet 배포본(`G3QJ3KmrbY97mgg8t7SGwSYYz9MAQ9L7ARwMxBuh5tzk`)은 이 저장소를 도커 검증 빌드(`solana-verify build --library-name rail --arch v3`, 이미지 solana-verifiable-build 4.1.2)로 만든 바이너리와 바이트 단위로 같다. `solana-verify get-program-hash`와 `get-executable-hash`가 둘 다 `d442b2a0…ba0d74dd`를 출력한다(2026-12-07).
- 시험 거래 400건을 실행했다(준비 거래 8건과 장면 1~11이 394건, 결선 요청 뒤 장면 12가 6건). 거절되어야 할 32건은 모두 거절됐다. 301건은 보유자 상한을 시험한 장면 8의 거래다(시험 지갑 98개). 거래마다 탐색기 링크가 있다(`notes/devnet-run-*.md`). 결선 요청 뒤 돌린 장면 12(태양광 실적 분배, 거래 6건)의 기록은 `notes/devnet-run-2026-12-11T08-07-51-solar.md`다. 거래는 프로그램을 고쳐 가며 올린 앞선 바이너리에서 실행했고, 마지막 수정이 닿은 담보 경로는 테스트로 확인했다.
- 한국 선사 선박 120척의 공개 운항 자료로 만든 보고 해시와 분배액 4,782.79 USDC가 체인의 값과 같다. 누구나 `node scripts/verify-report.mjs`로 대조할 수 있다.
- 솔라나 Anchor 프로그램 `programs/rail`: 명령 19개. LiteSVM 테스트 34개 통과.
- 코드를 쓴 쪽과 분리한 보안 검토를 8회 실시해 나온 높음·중간 지적을 모두 고쳤다. 외부 감사는 아니다. 차수별 기록과 남은 낮음은 `docs/DESIGN.md` 4절에 있다.
- 화면 `app/index.html` 한 장에서 거래 기록과 devnet의 현재 상태를 본다. "실물 자료와 대조하기"는 선박 보고 자료의 해시와 분배액을 브라우저에서 계산해 체인의 값과 견준다. "직접 눌러 보기"의 버튼 여섯 개는 거래를 devnet에 모의 실행해 통과와 거절을 바로 보여 준다. 지갑과 수수료가 필요 없다.
- 결선 화면 셋: `app/broker/`는 증권사 앱에 태양광 펀드가 상품으로 오른 모습을 보여 주는 예시 화면이고, `app/investor/`와 `app/custodian/`은 해외 투자자와 수탁기관이 devnet의 현재 값을 읽는 화면이다. 태양광 발전 기록(`data/kospo_202601.csv`)의 해시와 분배액 528.92 USDC를 체인의 값과 견준다.

## 프로그램이 지키는 규칙

1. 토큰화 파트너가 승인한 지갑만 청약할 수 있다. 거주지 확인은 체인 밖에서 하고, 프로그램은 그 결과를 청약·발행·이전마다 적용한다.
2. 청약금은 프로그램 금고에 있다. 모집이 무산되면 누구든 환불을 실행할 수 있고 돈은 넣은 사람에게만 돌아간다.
3. 토큰은 SPC 수탁기관 열쇠가 서명한 한도 안에서만 나온다. 이 열쇠는 발행인(SPC 운용사) 열쇠와 달라야 한다.
4. 발행인은 실제로 나간 토큰만큼의 돈만 꺼낼 수 있다.
5. 토큰은 승인된 지갑으로만, 양쪽이 서명해야 옮겨진다(만기가 지난 담보의 집행만 예외). 프로그램 밖에서는 토큰 계정이 동결돼 있다(Token-2022 기본 계정 상태).
6. 분배는 SPC가 정한 결제 통화(시범은 USDC)로 보유 비율대로 나간다. 실적 연동 자산은 그 회차의 보고 해시가 없으면 분배되지 않는다.

## 키 없이 확인하는 방법

1. `app/index.html`을 브라우저로 연다. 현재 상태를 devnet에서 읽고, 거래마다 탐색기 링크가 붙어 있다.
2. `npm install && node scripts/state.mjs`로 체인 상태를 직접 읽는다. 공개 RPC가 응답하지 않으면 `RPC_URL=<주소>`를 앞에 붙여 다른 RPC를 쓴다.
3. `anchor build && cargo test`로 테스트 34개를 로컬에서 실행한다. 네트워크와 키가 필요 없다.
4. `node scripts/verify-report.mjs`로 `data/`의 선박 보고 자료 해시가 체인에 고정된 값과 같은지 대조한다.
5. `node scripts/verify-report.mjs 5 202601 data/kospo_202601.csv`로 장면 12(태양광 1월분)의 해시와 산식 금액을 대조한다.

English: [README.en.md](README.en.md)

## 설계 문서

`docs/01-펀드개요.md`(펀드 조건), `docs/02-조문대응표.md`(조문 대응), `docs/03-경제성.md`(수익률과 규모), `docs/04-자산취득경로비교.md`, `docs/05-동일인성점검표.md`, `docs/06-태양광사업성.md`(결선 보완 사업성).

## 빌드와 테스트

```
export PATH="$HOME/.cargo/bin:$HOME/.local/share/solana/install/active_release/bin:$PATH"
anchor build && cargo test
```

`cargo test`는 `target/deploy/rail.so`를 읽는다. 코드를 고쳤으면 `anchor build`를 먼저 실행한다. Anchor 1.2.2와 `rust-toolchain.toml`의 Rust 버전으로 빌드했다. 새로 받은 저장소에는 배포 키가 없어 `anchor build`가 프로그램 ID가 다르다는 경고를 내는데, 빌드와 테스트에는 영향이 없다.

## 주의

- 이 저장소의 숫자(리스 상환 일정, 단가, 지분율)는 가상이다. 실제 데이터는 그렇게 표시한 곳에만 쓴다.
- 장면 5의 보고 자료는 부산신항 태양광 2026년 2월 발전 기록(공공데이터포털 15043388)이다. 이 발전소는 펀드 자산이 아니고 분배액은 가상이다.
- 장면 12의 분배액 528.92 USDC는 같은 신항 기존 115kW 설비의 2026년 1월 영업현금(부채 상환 전·세전)을 산식으로 계산한 값이다. 펀드 분배액이 아니고, 이 발전소는 펀드 자산이 아니다.
- 장면 10의 보고 자료는 EMSA THETIS-MRV 공개 배출 보고서 2025년분(v96)에서 한국 선사가 운항하는 선박 120척의 행을 뽑은 것이다(`data/emsa_thetis-mrv_2025_v96_korean-operators.csv`). 이 선박들은 펀드 자산이 아니고, 분배액은 해상 시간 합계에 시범용 요율(시간당 0.02 USDC)을 곱한 값이다. 출처: https://mrv.emsa.europa.eu/#public/emission-report
- 투자자 A, B, C, D와 시험 지갑 98개, devnet USDC는 모두 이 시범이 만든 것이다. 역할 열쇠 넷과 업그레이드 권한은 시범 운영자가 갖고 있다.
- 운용사, 역외 SPC 운용사, 토큰화 파트너, 수탁, 보고자는 자리이며 어느 회사와도 협의한 바 없다.
- 법률 자문을 받은 구조가 아니다. 미해결 항목은 `docs/DESIGN.md` 8절에 있다.

## devnet에서 다시 실행하기

```
npm install
ISSUER_KEY=<발행인 키 파일> node scripts/demo.mjs    # 장면 1~6. 발행인 키가 필요하다. 이미 실행한 주소에서는 다시 실행되지 않는다
ISSUER_KEY=<발행인 키 파일> node scripts/demo-more.mjs    # 장면 7~11. 장면 1~6 직후 상태에서 한 번만 실행된다
ISSUER_KEY=<발행인 키 파일> node scripts/demo-solar.mjs  # 장면 12. 자산 4개 상태에서 한 번만
node scripts/verify-report.mjs 5 202601 data/kospo_202601.csv   # 장면 12 대조: 태양광 1월 발전 기록의 해시와 산식 금액 528.924207 USDC를 체인 값과 견준다. 키 없이 돌릴 수 있다
node scripts/build-screen.mjs   # 최근 실행으로 app/index.html 생성
node scripts/state.mjs   # 체인 상태 읽기. 키 없이 누구나 돌릴 수 있다
```

역할 키와 실행 지갑은 `.keys/`에 생기며 저장소에 올리지 않는다.

## 라이선스

MIT. `LICENSE` 참고.
