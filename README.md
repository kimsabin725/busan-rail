# 부산 RWA: 인프라 펀드 토큰화

**RWA 첫 자산은 선박 환경 설비 리스채권, 다음은 부산항 인프라**

부산의 실물자산(RWA)을 담은 펀드에 해외 투자자가 토큰으로 투자하게 하는 서비스다. 토큰은 역외 SPC 수탁기관이 서명한 한도까지만 발행되고, 실적 연동 자산의 분배는 보고 자료의 해시가 체인에 올라가야 실행되고, 누구나 자료 파일을 체인의 값과 대조할 수 있다. 저장소 이름 busan-rail은 임시다.

부산 실증에서 거론된 선박 설비 채권에서 시작해 부산항 인프라로 자산을 늘려 가는 전문투자자 사모펀드를, 금융위 회신 260142의 전제를 따르도록 설계해 해외 전문투자자에게 솔라나 토큰으로 파는 창구다. 회신은 국내 MMF를 역외 펀드가 사는 구조에 대한 것이어서, 실물 펀드에 적용하는 범위는 법령해석으로 따로 확정해야 한다. 돈은 해외 투자자 → 역외 SPC(별도 운용사) → 국내 증권사(달러를 원화로 환전) → 국내 운용사 순으로 간다. 시범이며 실제 펀드와 투자자는 없다.

설계는 [`docs/DESIGN.md`](docs/DESIGN.md)에, 여덟 쪽짜리 안내는 [`docs/서비스안내.pdf`](docs/서비스안내.pdf)에, 발표 자료는 [`docs/발표자료.pdf`](docs/발표자료.pdf)에 있다.

## 상태 (2026-11-27)

- 솔라나 Anchor 프로그램 `programs/rail`: 명령 19개. LiteSVM 테스트 34개 통과.
- 분리 검토를 여덟 번 받았다. 1차에서 높음 1건과 중간 4건을, 2차에서 중간 1건을 고쳤다. 3차에서는 치명·높음·중간이 없었다. 4차부터 7차는 나중에 넣은 담보 명령만 봤고 높음 1건과 중간 5건, 낮음 2건을 고쳤다. 6차의 높음 1건 수정은 7차에서 문제없음을 확인받았고, 7차에서 나온 중간 1건과 낮음 1건의 수정은 8차에서 다시 점검받았고 치명·높음·중간이 없었다. 남은 낮음과 한계는 `docs/DESIGN.md` 4절에 적었다. 점검은 외부 회사가 아니라 코드를 쓴 쪽과 분리해 돌린 별도 검토다.
- devnet에 배포했다(`G3QJ3KmrbY97mgg8t7SGwSYYz9MAQ9L7ARwMxBuh5tzk`). 열한 장면을 시험 거래 394건으로 돌렸고 그중 31건은 거절되어야 해서 거절된 거래다. 장면 8은 시험 지갑 98개를 쓴 것이라(97개로 보유자 100명을 채우고 98번째는 거절된 뒤 빈자리로 들어옴) 거래 301건이 여기서 나왔다. 394건에는 장면에 들어가기 전 준비 거래 8건이 들어 있다. 거래는 프로그램을 고쳐 가며 올린 앞선 바이너리에서 돌린 것이고, 7차 수정 뒤의 담보 경로는 devnet에서 다시 돌리지 않고 LiteSVM 테스트로 확인했다. 기록은 `notes/devnet-run-*.md`에 있다. 2026-12-05 기준 devnet의 프로그램은 작성자 환경(solana-cli 4.1.2)에서 `anchor build`로 만든 `target/deploy/rail.so`와 바이트 단위로 같다. `solana-verify get-program-hash`와 `get-executable-hash`가 둘 다 `6a5f7268…411e5e`를 출력한다. 검증 빌드 등록(OtterSec)은 하지 않았다.
- 화면은 `app/index.html` 한 장이다. 거래 기록을 보여 주고 현재 상태를 devnet에서 읽는다. "실물 자료와 대조하기" 버튼은 화면에 담긴 선박 보고 자료의 해시와 분배액을 브라우저에서 계산해 체인의 값과 견준다. "직접 눌러 보기"의 버튼 여섯 개는 devnet의 프로그램에 거래를 모의 실행해 통과와 거절을 바로 보여 준다. 지갑과 수수료가 필요 없고 체인의 상태는 바뀌지 않는다. 지갑 주소를 붙여 넣으면 그 주소로 보내는 이전이 미승인으로 거절되는 것도 볼 수 있다.
- 설계 문서: `docs/01-펀드개요.md`, `docs/02-조문대응표.md`, `docs/03-경제성.md`, `docs/04-자산취득경로비교.md`, `docs/05-동일인성점검표.md`.

## 키 없이 확인하는 방법

1. `app/index.html`을 브라우저로 연다. 현재 상태를 devnet에서 읽고, 거래마다 탐색기 링크가 붙어 있다.
2. `npm install && node scripts/state.mjs`로 체인 상태를 직접 읽는다. 공개 RPC가 응답하지 않으면 `RPC_URL=<주소>`를 앞에 붙여 다른 RPC를 쓴다.
3. `anchor build && cargo test`로 테스트 34개를 로컬에서 돌린다. 네트워크와 키가 필요 없다.
4. `node scripts/verify-report.mjs`로 `data/`의 선박 보고 자료 해시가 체인에 고정된 값과 같은지 대조한다.

English: [README.en.md](README.en.md)

## 빌드와 테스트

```
export PATH="$HOME/.cargo/bin:$HOME/.local/share/solana/install/active_release/bin:$PATH"
anchor build && cargo test
```

`cargo test`는 `target/deploy/rail.so`를 읽는다. 코드를 고쳤으면 `anchor build`를 먼저 돌린다. Anchor 1.2.2와 `rust-toolchain.toml`의 Rust 버전으로 빌드했다. 새로 받은 저장소에는 배포 키가 없어 `anchor build`가 프로그램 ID가 다르다는 경고를 내는데, 빌드와 테스트에는 영향이 없다.

## 주의

- 이 저장소의 숫자(리스 상환 일정, 단가, 지분율)는 가상이다. 실제 데이터는 그렇게 표시한 곳에만 쓴다.
- 장면 10의 보고 자료는 EMSA THETIS-MRV 공개 배출 보고서 2025년분(v96, 2026-11-24 생성)에서 한국 선사가 운항하는 선박 120척의 행을 뽑은 것이다(`data/emsa_thetis-mrv_2025_v96_korean-operators.csv`). 유럽 항구 관련 항해분만 담긴 값이며, 이 선박들은 이 펀드의 자산이 아니다. 실적 연동 분배액은 이 자료의 해상 시간 합계에 시간당 0.02 USDC를 곱해 계산했고 요율은 시범용 가정이다. 출처: https://mrv.emsa.europa.eu/#public/emission-report
- 기록에 나오는 투자자 A, B, C, D와 시험 지갑 98개는 모두 스크립트가 만든 지갑이다. USDC는 이 시범이 만든 devnet 토큰이다.
- 운용사, 역외 SPC 운용사, 토큰화 파트너, 실물자산 수탁과 역외 SPC 수탁, 보고자는 자리다. 프로그램의 발행인 키는 역외 SPC 운용사 자리다. 어느 회사와도 협의한 바 없다.
- 법률 자문을 받은 구조가 아니다. 미해결 항목은 `docs/DESIGN.md` 8절에 있다.

## devnet에서 다시 돌려 보기

```
npm install
ISSUER_KEY=<발행인 키 파일> node scripts/demo.mjs    # 장면 1~6. 발행인 키가 있어야 돈다. 이미 돌린 주소에서는 다시 돌지 않게 막아 두었다
ISSUER_KEY=<발행인 키 파일> node scripts/demo-more.mjs    # 장면 7~11. 장면 1~6 직후 상태에서 한 번만 돈다
node scripts/build-screen.mjs   # 최근 실행으로 app/index.html 생성
node scripts/state.mjs   # 체인 상태 읽기. 키 없이 누구나 돌릴 수 있다
```

역할 키와 실행 지갑은 `.keys/`에 생기며 저장소에 올리지 않는다.

## 라이선스

MIT. `LICENSE` 참고.
