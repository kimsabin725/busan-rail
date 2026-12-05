# Busan RWA: Infrastructure Fund Tokenization

**RWA: ship environmental equipment lease receivables first, Busan port infrastructure next**

A service that lets offshore investors invest, through tokens, in a fund holding Busan real-world assets (RWA). Tokens are issued only up to the cap signed by the offshore SPC custodian, and a performance-linked distribution can run only after the report hash for the period is on chain; anyone can check the data file against that hash. The repository name busan-rail is a working title.

A demonstration of an offshore token window for a Korean private fund. The fund is designed to start with a lease receivable on ship environmental-compliance equipment in Busan and grow toward fleet-level equipment receivables and Busan port infrastructure. An offshore SPC (a Singapore VCC sub-fund by default) buys units of that onshore fund and issues its own shares as tokens on Solana, to offshore professional investors only.

The structure borrows the premises of Korea's Financial Services Commission interpretation No. 260142 (20 Aug 2026), which addressed a domestic money market fund bought by an offshore fund; applying it to a real-asset fund would need its own interpretation. Investors buy tokens of an offshore SPC run by a separate manager; the SPC buys the Korean fund through a Korean securities firm, which converts USD to KRW. It is a demonstration: there is no real fund and there are no real investors.

## What runs today

- Anchor program `programs/rail`: 19 instructions, 34 LiteSVM tests.
- Eight separate review passes (run apart from the code author; not an external audit). The fourth to seventh covered only the pledge instructions added later; one high, five medium and two low issues were fixed. The seventh pass confirmed the sixth-pass fix; the fixes for its own medium and low findings were re-reviewed in the eighth pass, which found nothing above low. The first found one high and four medium issues, the second one medium issue; all were fixed. The third found nothing above low; the two low findings are listed as known limits in `docs/DESIGN.md`.
- Deployed on devnet: `G3QJ3KmrbY97mgg8t7SGwSYYz9MAQ9L7ARwMxBuh5tzk`. 394 test transactions in all (8 setup transactions, then eleven scenes), 31 of which are rejections recorded on chain. Scene 8 uses 98 test wallets (97 fill the 100-holder limit; the 98th is rejected, then enters a freed slot) and accounts for 301 of them. Links are in `notes/devnet-run-*.md`. The deployed program is byte-identical to `target/deploy/rail.so` built with `anchor build` on the author's machine (solana-cli 4.1.2): `solana-verify get-program-hash` and `get-executable-hash` both return `6a5f7268…411e5e` (5 Dec 2026). It is not registered as an OtterSec verified build.
- One static page, `app/index.html`, shows the run and reads the live state from devnet.

## What the program enforces

1. Only wallets admitted by the verifier can subscribe. Residency is decided off chain; the program applies that decision on every subscription, issuance and transfer.
2. Subscription money stays in a program vault. If a round misses its target, anyone can trigger the refund and the money can only go back to the subscriber.
3. Units are issued only within a ceiling signed by the SPC custodian key, which must differ from the issuer key (the SPC manager).
4. The issuer can withdraw only the money behind units that were actually issued.
5. Units can be transferred only to admitted wallets, with both sides signing (enforcing a pledge after its due date is the one exception). Token accounts are frozen outside the program (Token-2022, default account state).
6. Distributions are paid pro rata in the settlement currency set by the SPC (USDC in the demo). A performance-linked asset cannot pay without a report hash for the period.

## Check it without keys

1. Open `app/index.html` in a browser.
2. `npm install && node scripts/state.mjs` reads the on-chain state. If the public RPC does not respond, prefix `RPC_URL=<url>` to use another one.
3. `anchor build && cargo test` runs the 34 tests locally.
4. `node scripts/verify-report.mjs` checks that the ship report file in `data/` matches the hash fixed on chain.

## Limits

- All four role keys (issuer = SPC manager, verifier = tokenization partner, custodian = SPC custodian, reporter) and the program upgrade authority are held by the demo operator.
- The "USDC" is a devnet test token made for this demonstration.
- Figures such as lease terms, unit price and ownership shares are assumptions and are marked as such.
- The Korean asset manager, the SPC manager, the tokenization partner, the real-asset and SPC custodians and the reporter are roles. No company has agreed to take any of them.
- No legal advice was obtained. Open questions are listed in `docs/DESIGN.md`, section 8.

## Documents (Korean)

`docs/DESIGN.md`, `docs/01-펀드개요.md` (term sheet), `docs/02-조문대응표.md` (statute mapping), `docs/03-경제성.md` (economics), `docs/04-자산취득경로비교.md` (asset acquisition routes), `docs/05-동일인성점검표.md` (independence checklist).

## License

MIT. See `LICENSE`.
