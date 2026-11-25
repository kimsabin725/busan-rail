# Busan RWA: Infrastructure Fund Tokenization

A service that lets offshore investors invest, through tokens, in a fund holding Busan real-world assets (RWA). Tokens are issued only up to the cap signed by the offshore SPC custodian, and performance-linked distributions are computed from public ship operation data. The repository name busan-rail is a working title.

A demonstration of an offshore token window for a Korean private fund. The fund is designed to start with a lease receivable on ship environmental-compliance equipment in Busan and grow toward fleet-level equipment receivables and Busan port infrastructure. An offshore SPC (a Singapore VCC sub-fund by default) buys units of that onshore fund and issues its own shares as tokens on Solana, to offshore professional investors only.

The structure borrows the premises of Korea's Financial Services Commission interpretation No. 260142 (20 Aug 2026), which addressed a domestic money market fund bought by an offshore fund; applying it to a real-asset fund would need its own interpretation. Investors (LPs) buy tokens of an offshore SPC run by a separate GP; the SPC buys the Korean fund through a Korean securities firm, which converts USD to KRW. It is a demonstration: there is no real fund and there are no real investors.

English materials: a six-page guide (`docs/guide.en.pdf`), a ten-slide deck (`docs/deck.en.pdf`) and the demo page (`app/index.en.html`). The design documents under `docs/` are in Korean.

## What runs today

- Anchor program `programs/rail`: 19 instructions, 23 LiteSVM tests.
- Seven independent reviews (separate review passes, not an external audit firm). The fourth to seventh covered only the pledge instructions added later; one high, five medium and one low issue were fixed. The seventh pass confirmed the sixth-pass fix; the fixes for its own medium and low findings were not re-reviewed. The first found one high and four medium issues, the second one medium issue; all were fixed. The third found nothing above low; the two low findings are listed as known limits in `docs/DESIGN.md`.
- Deployed on devnet: `G3QJ3KmrbY97mgg8t7SGwSYYz9MAQ9L7ARwMxBuh5tzk`. Eleven scenes were run as 394 real transactions, 31 of which are rejections recorded on chain. Scene 8 fills the 100-holder limit with 98 test wallets and accounts for 301 of them. Links are in `notes/devnet-run-*.md`.
- One static page, `app/index.html`, shows the run and reads the live state from devnet.

## What the program enforces

1. Only wallets admitted by the verifier can subscribe. Residency is decided off chain; the program applies that decision on every subscription, issuance and transfer.
2. Subscription money stays in a program vault. If a round misses its target, anyone can trigger the refund and the money can only go back to the subscriber.
3. Units are issued only within a ceiling signed by the SPC custodian key, which must differ from the issuer key (the SPC manager).
4. The issuer can withdraw only the money behind units that were actually issued.
5. Units move only between admitted wallets, with both sides signing. Token accounts are frozen outside the program (Token-2022, default account state).
6. Distributions are paid pro rata in the settlement currency set by the SPC (USDC in the demo). A performance-linked asset cannot pay without a report hash for the period.

## Check it without keys

1. Open `app/index.en.html` in a browser (`app/index.html` is the Korean page). One button checks the embedded ship report data against the chain; six more simulate transactions against the devnet program, with no wallet.
2. `npm install && node scripts/state.mjs` reads the on-chain state.
3. `anchor build && cargo test` runs the 23 tests locally.

## Limits

- All four role keys (issuer = SPC manager, verifier = tokenization partner, custodian = SPC custodian, reporter) and the program upgrade authority are held by the demo operator.
- The "USDC" is a devnet test token made for this demonstration.
- Figures such as lease terms, unit price and ownership shares are assumptions and are marked as such.
- The Korean asset manager, the SPC manager, the tokenization partner, the real-asset and SPC custodians and the reporter are roles. No company has agreed to take any of them.
- No legal advice was obtained. Open questions are listed in `docs/DESIGN.md`, section 8.

## Documents (Korean)

`docs/DESIGN.md`, `docs/01-펀드개요.md` (term sheet), `docs/02-조문대응표.md` (statute mapping), `docs/03-경제성.md` (economics), `docs/04-자산취득경로비교.md` (asset acquisition routes), `docs/05-동일인성점검표.md` (independence checklist).
