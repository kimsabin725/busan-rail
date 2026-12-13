# devnet 추가 실행 기록 2026-12-11T08-07-51 (태양광 실적 분배)

- 프로그램: `G3QJ3KmrbY97mgg8t7SGwSYYz9MAQ9L7ARwMxBuh5tzk`
- 자산 5, 기간 202601, 보고 자료 `data/kospo_202601.csv` (SHA-256 `8db710b951ea8576c41be9d0b0b29aa78bb0838a56e9789a347553f87b7d2983`)
- 분배액 산식: 6561.12kWh × 177.205원/kWh − 115kW × 47,800원/kW·년 ÷ 12 = 704,580원, ÷ 1332.1원/달러 = 528.924207 USDC (부채 상환 전·세전 영업현금, 펀드 분배액 아님)
- 분배는 전체 발행 498단위에 나뉩니다. 수령액에는 이전 분배의 미수령분이 함께 들어 있습니다: A 161단위 수령 1717.242166 USDC 중 이번 몫 170.997584, D 40단위 수령 1026.644016 USDC 중 이번 몫 42.483872

| 장면 | 거래 | 결과 | 링크 |
|---|---|---|---|
| 12 태양광 실적 분배 | 5호 자산 등록: 태양광 발전 실적 연동 몫 | 성공 | [2f7sH4zK](https://explorer.solana.com/tx/2f7sH4zKhNmhbC7gc1hdE8c4S2E7css1zyAJg37J7Ji16yZsjZ475vvrY4KuDoTtU6sDDazyE69suPxRmivjr1V2?cluster=devnet) |
| 12 태양광 실적 분배 | 태양광 실적 보고 없이 분배 시도 | 거절 (ReportRequired) | [5xDitH4u](https://explorer.solana.com/tx/5xDitH4ubcib8FDHD9kizKGJYfeNfukFU2iBAhSqztxLAahRwp7wgVYCKx16ZCZ3MST8xPBm4AHcibqeui3nkVcT?cluster=devnet) |
| 12 태양광 실적 분배 | 보고 기관이 2026년 1월 발전 기록(31일치)의 해시 제출 | 성공 | [3T5ocrXW](https://explorer.solana.com/tx/3T5ocrXWCgNUzzE2h5APPwShFBgqLjSxtn29fp9zJJ353xMW1hMfbUtNyFaY4gudjnbx8wXm7RkavJJHpKRTDeUq?cluster=devnet) |
| 12 태양광 실적 분배 | 산식 금액 528.924207 USDC 분배 (보고 첨부) | 성공 | [43Jtp1xk](https://explorer.solana.com/tx/43Jtp1xkMQkAmiCK4V4KRauHSDw7CcQhyphc31VPXn2ZWKH8b11MDAqAXvUkUCT4tW5C3NVNewdXHbpWmmQQMB8M?cluster=devnet) |
| 12 태양광 실적 분배 | A가 분배금 수령 | 성공 | [5kyr77hP](https://explorer.solana.com/tx/5kyr77hPU92w7LfkV8RVtXrtKPTVSkXXLuv6E1V3sBkj7GZF9MFJFbohoVwB39QJZmc6osckNfJpAakVpPnN312F?cluster=devnet) |
| 12 태양광 실적 분배 | D가 분배금 수령 | 성공 | [tLemtjav](https://explorer.solana.com/tx/tLemtjavobyqEKrtsGHkvW7NYkQwmgHpD71qgc4pcX6Qr57N5jmz9zZKieZV26AeLArrEVpzGiJckTwhkJhTn8m?cluster=devnet) |
