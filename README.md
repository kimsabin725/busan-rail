# 부산 RWA: 인프라 펀드 토큰화

부산의 실물자산(RWA)을 담은 펀드를 토큰으로 쪼개서 해외 투자자에게 파는 서비스다. 저장소 이름 busan-rail은 임시다.

부산 실증이 대상으로 삼은 선박 설비 채권에서 시작해 부산항 인프라로 자산을 늘려 가는 전문투자자 사모펀드를, 금융위 회신 260142의 전제를 따르도록 설계해 해외 전문투자자에게 솔라나 토큰으로 파는 창구. 시범이며 실제 펀드와 투자자는 없다.

설계는 `docs/DESIGN.md`에, 다섯 쪽짜리 안내는 `docs/서비스안내.pdf`에 있다.

## 상태 (2026-11-22)

- 솔라나 Anchor 프로그램 `programs/rail`: 명령 15개. LiteSVM 테스트 16개 통과.
- 독립 점검을 세 번 받았다. 1차에서 높음 1건과 중간 4건을, 2차에서 중간 1건을 고쳤다. 3차에서는 치명·높음·중간이 없었고 낮음 2건은 한계로 적었다(`docs/DESIGN.md` 4절).
- devnet에 배포했다(`G3QJ3KmrbY97mgg8t7SGwSYYz9MAQ9L7ARwMxBuh5tzk`). 열 장면을 실제 거래 382건으로 돌렸고 그중 27건은 거절되어야 해서 거절된 거래다. 장면 8은 보유자 상한 100명을 시험 지갑 98개로 채운 것이라 거래 301건이 여기서 나왔다. 기록은 `notes/devnet-run-*.md`에 있다.
- 화면은 `app/index.html` 한 장이다. 거래 기록을 보여 주고 현재 상태를 devnet에서 읽는다.
- 설계 문서: `docs/01-펀드개요.md`, `docs/02-조문대응표.md`, `docs/03-경제성.md`, `docs/04-자산취득경로비교.md`, `docs/05-동일인성점검표.md`.

## 키 없이 확인하는 방법

1. `app/index.html`을 브라우저로 연다. 현재 상태를 devnet에서 읽고, 거래마다 탐색기 링크가 붙어 있다.
2. `npm install && node scripts/state.mjs`로 체인 상태를 직접 읽는다.
3. `anchor build && cargo test`로 테스트 16개를 로컬에서 돌린다. 네트워크와 키가 필요 없다.
4. `node scripts/verify-report.mjs`로 `data/`의 선박 보고 자료 해시가 체인에 고정된 값과 같은지 대조한다.

English: [README.en.md](README.en.md)

## 빌드와 테스트

```
export PATH="$HOME/.cargo/bin:$HOME/.local/share/solana/install/active_release/bin:$PATH"
anchor build && cargo test
```

`cargo test`는 `target/deploy/rail.so`를 읽는다. 코드를 고쳤으면 `anchor build`를 먼저 돌린다.

## 주의

- 이 저장소의 숫자(리스 상환 일정, 단가, 지분율)는 가상이다. 실제 데이터는 그렇게 표시한 곳에만 쓴다.
- 장면 10의 보고 자료는 EMSA THETIS-MRV 공개 배출 보고서 2025년분(v96, 2026-11-24 생성)에서 한국 선사가 운항하는 선박 120척의 행을 뽑은 것이다(`data/emsa_thetis-mrv_2025_v96_korean-operators.csv`). 유럽 항구 관련 항해분만 담긴 값이며, 이 선박들은 이 펀드의 자산이 아니다. 출처: https://mrv.emsa.europa.eu/#public/emission-report
- 운용사, 해외 발행인, 수탁사, 보고자는 자리다. 어느 회사와도 협의한 바 없다.
- 법률 자문을 받은 구조가 아니다. 미해결 항목은 `docs/DESIGN.md` 8절에 있다.

## devnet에서 다시 돌려 보기

```
npm install
ISSUER_KEY=<발행인 키 파일> node scripts/demo.mjs    # 장면 1~6. 발행인 키가 있어야 돈다. 제출용 주소에서는 다시 돌리지 않는다
ISSUER_KEY=<발행인 키 파일> node scripts/demo-more.mjs    # 장면 7~10. 장면 1~6 직후 상태에서 한 번만 돈다
node scripts/build-screen.mjs   # 최근 실행으로 app/index.html 생성
node scripts/state.mjs   # 체인 상태 읽기. 키 없이 누구나 돌릴 수 있다
```

역할 키와 실행 지갑은 `.keys/`에 생기며 저장소에 올리지 않는다.
