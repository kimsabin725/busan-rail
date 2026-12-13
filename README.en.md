# Busan RWA: Infrastructure Fund Tokenization

**Final-round core asset: rooftop solar on Busan New Port warehouses (first submission: ship equipment lease receivables), Busan port infrastructure next**

> Final-round update (requested 2026-12-10): at the organizers' request, the core asset is now rooftop solar on Busan New Port warehouses. [`docs/06-태양광사업성.md`](docs/06-태양광사업성.md) (Korean) supersedes the economics below; the final-round deck is [`docs/결선발표_v2.pdf`](docs/결선발표_v2.pdf). The lease-receivable description and returns (3.8% etc.) below are the first submission.

- Live demo (no install): https://busan-rwa-oido.vercel.app
- Final-round screens (solar asset, Korean): [brokerage app mock-up](https://busan-rwa-oido.vercel.app/app/broker/) · [offshore investor view](https://busan-rwa-oido.vercel.app/app/investor/) · [custodian view](https://busan-rwa-oido.vercel.app/app/custodian/)
- Pitch video (first submission): https://youtu.be/zNcaPaBtDQ8
- Demo video (first submission): https://youtu.be/9newypy7MEQ

A service that lets offshore investors invest, through tokens, in a fund holding Busan real-world assets (RWA). Tokens are issued only up to the cap signed by the offshore SPC custodian, and a performance-linked distribution can run only after the report hash for the period is on chain; anyone can check the data file against that hash. The repository name busan-rail is a working title.

A demonstration of an offshore token window for a Korean private fund. The fund is designed to start with a lease receivable on ship environmental-compliance equipment in Busan and grow toward fleet-level equipment receivables and Busan port infrastructure. An offshore SPC (a Singapore VCC sub-fund by default) buys units of that onshore fund and issues its own shares as tokens on Solana, to offshore professional investors only.

The structure borrows the premises of Korea's Financial Services Commission interpretation No. 260142 (20 Aug 2026), which addressed a domestic money market fund bought by an offshore fund; applying it to a real-asset fund would need its own interpretation. Investors buy tokens of an offshore SPC run by a separate manager; the SPC buys the Korean fund through a Korean securities firm, which converts USD to KRW. Offshore money takes the higher-yielding junior 30% of the fund (and is first in line for losses), while Korean professional investors buy the safer senior tranche. In the base case the offshore investor nets about 3.8% a year, which is low on yield alone, and offshore demand has not been tested (see section 4 of `docs/03-경제성.md`). It is a demonstration: there is no real fund and there are no real investors.

## What runs today

- The devnet program (`G3QJ3KmrbY97mgg8t7SGwSYYz9MAQ9L7ARwMxBuh5tzk`) is byte-identical to the Docker verifiable build of this repository (`solana-verify build --library-name rail --arch v3`, solana-verifiable-build 4.1.2 image): `solana-verify get-program-hash` and `get-executable-hash` both return `d442b2a0…ba0d74dd` (7 Dec 2026).
- 400 test transactions (394 for the 8 setup transactions and scenes 1–11, plus 6 for scene 12, run after the finals request); all 32 that should be rejected were rejected on chain. Scene 8 (the 100-holder limit, 98 test wallets) accounts for 301 of them. Links are in `notes/devnet-run-*.md`. The runs used earlier binaries as the program was revised; the pledge path touched by the last fix was checked by tests.
- The report hash and the 4,782.79 USDC payout built from public voyage data for 120 Korean-operated ships match the on-chain values; `node scripts/verify-report.mjs` reproduces the check.
- Anchor program `programs/rail`: 19 instructions, 34 LiteSVM tests.
- Eight separate security review passes (run apart from the code author; not an external audit). Passes four to seven covered only the pledge instructions added later, and the eighth re-checked the seventh-pass fixes. Every high and medium finding was fixed; the per-pass record and the remaining low findings are in `docs/DESIGN.md`, section 4.
- One static page, `app/index.html`, shows the run, reads the live state from devnet, checks the ship report against the chain in the browser, and simulates six transactions without a wallet.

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
5. `node scripts/verify-report.mjs 5 202601 data/kospo_202601.csv` checks scene 12 (solar, run 2026-12-11): the January 2026 generation record matches the on-chain report hash, and the formula payout of 528.924207 USDC matches the on-chain distribution record.

Scene 12 was run once, after the four earlier assets were registered, with `ISSUER_KEY=<issuer key file> node scripts/demo-solar.mjs`; its log is `notes/devnet-run-2026-12-11T08-07-51-solar.md`.

## Limits

- All four role keys (issuer = SPC manager, verifier = tokenization partner, custodian = SPC custodian, reporter) and the program upgrade authority are held by the demo operator.
- The "USDC" is a devnet test token made for this demonstration.
- The 120 ships in the voyage data and the solar plant used for the report hash are not fund assets. The ship payout is ship hours times a demo rate of 0.02 USDC per hour; scene 5 (first submission) used a hypothetical 3,000 USDC; scene 12 pays the formula amount computed from the public January 2026 generation record (528.92 USDC, the existing plant's operating cash for the month, before debt service and tax, not a fund distribution).
- Figures such as lease terms, unit price and ownership shares are assumptions and are marked as such.
- The Korean asset manager, the SPC manager, the tokenization partner, the real-asset and SPC custodians and the reporter are roles. No company has agreed to take any of them.
- No legal advice was obtained. Open questions are listed in `docs/DESIGN.md`, section 8.

## Documents (Korean)

`docs/DESIGN.md`, `docs/01-펀드개요.md` (term sheet), `docs/02-조문대응표.md` (statute mapping), `docs/03-경제성.md` (economics), `docs/04-자산취득경로비교.md` (asset acquisition routes), `docs/05-동일인성점검표.md` (independence checklist), `docs/06-태양광사업성.md` (final-round solar economics).

## License

MIT. See `LICENSE`.
