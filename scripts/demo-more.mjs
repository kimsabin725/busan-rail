import * as anchor from "@anchor-lang/core";
import { Connection, Keypair, PublicKey, SystemProgram, Transaction } from "@solana/web3.js";
import {
  TOKEN_PROGRAM_ID, TOKEN_2022_PROGRAM_ID, getAssociatedTokenAddressSync,
  createAssociatedTokenAccountIdempotentInstruction, createMintToInstruction, createTransferCheckedInstruction, getAccount,
} from "@solana/spl-token";
import fs from "node:fs";
import path from "node:path";
import os from "node:os";
import { fileURLToPath } from "node:url";

const ROOT = path.join(path.dirname(fileURLToPath(import.meta.url)), "..");
const KEYS = path.join(ROOT, ".keys");
const RPC = process.env.RPC_URL ?? "https://api.devnet.solana.com";
const idl = JSON.parse(fs.readFileSync(path.join(ROOT, "idl/rail.json"), "utf8"));
const PID = new PublicKey(idl.address);
const USDC = 1_000_000n;
const PRICE = 1_000n * USDC;
const NEW_HOLDERS = 98;
const ASSET = 3, ROUND_A = 3, ROUND_B = 4, PERIOD = 202603;
const bn = (v) => new anchor.BN(v.toString());
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const load = (file) => Keypair.fromSecretKey(Uint8Array.from(JSON.parse(fs.readFileSync(file, "utf8"))));

const stray = (e) => {
  const m = String(e?.message ?? e);
  if (/429|Too Many Requests|fetch failed/.test(m)) return console.error("(무시한 RPC 제한 오류)", m.slice(0, 80));
  console.error("\n중단:", m, e?.stack ?? "");
  process.exit(1);
};
process.on("unhandledRejection", stray);
process.on("uncaughtException", stray);
async function retry(fn) {
  for (let i = 0; ; i++) {
    try { return await fn(); } catch (e) { if (i >= 8) throw e; await sleep(2000 * (i + 1)); }
  }
}
const conn = new Connection(RPC, { commitment: "confirmed", disableRetryOnRateLimit: true });
const anchorWallet = (fs.readFileSync(path.join(ROOT, "Anchor.toml"), "utf8").match(/^wallet\s*=\s*"([^"]+)"/m) ?? [])[1];
const issuer = load(process.env.ISSUER_KEY ?? anchorWallet.replace(/^~/, os.homedir()));
const verifier = load(path.join(KEYS, "verifier.json")), custodian = load(path.join(KEYS, "custodian.json")), reporter = load(path.join(KEYS, "reporter.json"));
const REPORT_FILE = "data/emsa_thetis-mrv_2025_v96_korean-operators.csv";
const RATE_PER_HOUR = 0.02;
const program = new anchor.Program(idl, new anchor.AnchorProvider(conn, new anchor.Wallet(issuer), { commitment: "confirmed" }));

const pda = (...seeds) => PublicKey.findProgramAddressSync(seeds, PID)[0];
const u32 = (n) => { const b = Buffer.alloc(4); b.writeUInt32LE(n); return b; };
const config = pda(Buffer.from("config"));
const shareMint = pda(Buffer.from("share-mint"));
const usdcVault = pda(Buffer.from("usdc-vault"));
const distVault = pda(Buffer.from("dist-vault"));
const investorPda = (w) => pda(Buffer.from("investor"), w.toBuffer());
const offeringPda = (r) => pda(Buffer.from("offering"), u32(r));
const subPda = (r, w) => pda(Buffer.from("sub"), u32(r), w.toBuffer());
const assetPda = (id) => pda(Buffer.from("asset"), u32(id));
const reportPda = (id, p) => pda(Buffer.from("report"), u32(id), u32(p));
const pledgePda = (w) => pda(Buffer.from("pledge"), w.toBuffer());
const lendingPda = (w) => pda(Buffer.from("lending"), w.toBuffer());
const recordPda = (id, p) => pda(Buffer.from("dist"), u32(id), u32(p));

const latestFile = path.join(ROOT, "notes", "devnet-run-latest.json");
const latest = JSON.parse(fs.readFileSync(latestFile, "utf8"));
const usdc = new PublicKey(latest.usdc);
const ata = (w) => getAssociatedTokenAddressSync(usdc, w);
const shareAta = (w) => getAssociatedTokenAddressSync(shareMint, w, false, TOKEN_2022_PROGRAM_ID);

const progFile = path.join(KEYS, "more-progress.json");
const prog = fs.existsSync(progFile) ? JSON.parse(fs.readFileSync(progFile, "utf8")) : {};
const save = () => fs.writeFileSync(progFile, JSON.stringify(prog));
const log = [];
let scene = "";

function judge(label, res, expect) {
  const logs = res.meta?.logMessages ?? [];
  const failed = !!res.meta?.err;
  const code = (logs.join("\n").match(/Error Code: (\w+)/) ?? [])[1] ?? (logs.find((l) => /insufficient|frozen/.test(l)) ?? (failed ? JSON.stringify(res.meta.err) : ""));
  if (expect === null && failed) throw new Error(`${label}: 성공해야 하는데 실패 (${code})\n${logs.slice(-6).join("\n")}`);
  if (expect !== null && !failed) throw new Error(`${label}: 실패해야 하는데 성공`);
  if (expect !== null && !String(code).includes(expect)) throw new Error(`${label}: 기대한 거절 사유 ${expect}, 실제 ${code}`);
  return failed ? `거절 (${expect})` : "성공";
}
const fetchTx = (sig) => retry(() => conn.getTransaction(sig, { commitment: "confirmed", maxSupportedTransactionVersion: 0 }));

async function step(label, build, signers, expect = null, group = null) {
  const p = (prog[label] ??= { tries: [] });
  if (!p.done) {
    let res = null, sig = null;
    for (const t of p.tries) {
      for (;;) {
        res = await fetchTx(t.sig);
        if (res || (await retry(() => conn.getBlockHeight("confirmed"))) > t.last) break;
        await sleep(3000);
      }
      if (res) { sig = t.sig; break; }
    }
    for (let attempt = 0; attempt < 4 && !res; attempt++) {
      await sleep(600);
      const tx = new Transaction().add(...(await build()));
      tx.feePayer = signers[0].publicKey;
      const bh = await retry(() => conn.getLatestBlockhash("confirmed"));
      tx.recentBlockhash = bh.blockhash;
      tx.sign(...signers);
      const raw = tx.serialize();
      sig = anchor.utils.bytes.bs58.encode(tx.signature);
      p.tries.push({ sig, last: bh.lastValidBlockHeight });
      save();
      for (;;) {
        try { await conn.sendRawTransaction(raw, { skipPreflight: true, maxRetries: 0 }); } catch { }
        await sleep(1500);
        res = await fetchTx(sig);
        if (res) break;
        if ((await retry(() => conn.getBlockHeight("confirmed"))) > bh.lastValidBlockHeight) break;
      }
    }
    if (!res) throw new Error(`${label}: 거래가 체인에 반영되지 않았습니다`);
    p.done = { scene, label, result: judge(label, res, expect), sig, ...(group ? { group } : {}) };
    delete p.tries;
    save();
    console.log(`[${scene}] ${label} → ${p.done.result}  ${sig.slice(0, 12)}…`);
  }
  log.push(p.done);
}

const cfg = () => retry(() => program.account.config.fetch(config));
const usdcOf = (w) => retry(async () => (await getAccount(conn, ata(w))).amount);
async function chainNow() {
  for (;;) { const t = await retry(async () => conn.getBlockTime(await conn.getSlot("confirmed"))); if (t) return t; await sleep(500); }
}

const approve = (w, j) => program.methods.approveInvestor(j).accountsPartial({ verifier: verifier.publicKey, config, wallet: w, investor: investorPda(w), systemProgram: SystemProgram.programId }).instruction();
const open = async (round, target, secs) => program.methods.openOffering(bn(target), bn((await chainNow()) + secs)).accountsPartial({ issuer: issuer.publicKey, config, offering: offeringPda(round), systemProgram: SystemProgram.programId }).instruction();
const subscribe = (k, round, amount) => program.methods.subscribe(bn(amount)).accountsPartial({ owner: k.publicKey, config, investor: investorPda(k.publicKey), offering: offeringPda(round), subscription: subPda(round, k.publicKey), usdcMint: usdc, ownerUsdc: ata(k.publicKey), usdcVault, tokenProgram: TOKEN_PROGRAM_ID, systemProgram: SystemProgram.programId }).instruction();
const close = (caller, round) => program.methods.closeOffering().accountsPartial({ caller: caller.publicKey, config, offering: offeringPda(round) }).instruction();
const attest = (cap) => program.methods.attestHoldings(bn(cap)).accountsPartial({ custodian: custodian.publicKey, config }).instruction();
const claim = (k, round) => program.methods.claimUnits().accountsPartial({ owner: k.publicKey, config, investor: investorPda(k.publicKey), offering: offeringPda(round), subscription: subPda(round, k.publicKey), shareMint, ownerShares: shareAta(k.publicKey), token2022Program: TOKEN_2022_PROGRAM_ID }).instruction();
const withdraw = (amount) => program.methods.withdrawProceeds(bn(amount)).accountsPartial({ issuer: issuer.publicKey, config, usdcMint: usdc, usdcVault, to: ata(issuer.publicKey), tokenProgram: TOKEN_PROGRAM_ID }).instruction();
const transfer = (from, to, units) => program.methods.transferUnits(bn(units)).accountsPartial({ owner: from, config, fromInvestor: investorPda(from), toOwner: to, toInvestor: investorPda(to), shareMint, fromShares: shareAta(from), toShares: shareAta(to), fromPledge: pledgePda(from), fromLending: lendingPda(from), token2022Program: TOKEN_2022_PROGRAM_ID }).instruction();
const deposit = (id, period, amount, withReport = false) => program.methods.depositDistribution(id, period, bn(amount)).accountsPartial({ issuer: issuer.publicKey, config, asset: assetPda(id), report: withReport ? reportPda(id, period) : null, record: recordPda(id, period), usdcMint: usdc, issuerUsdc: ata(issuer.publicKey), distVault, tokenProgram: TOKEN_PROGRAM_ID, systemProgram: SystemProgram.programId }).instruction();
const claimDist = (k) => program.methods.claimDistribution().accountsPartial({ owner: k.publicKey, config, investor: investorPda(k.publicKey), usdcMint: usdc, ownerUsdc: ata(k.publicKey), distVault, tokenProgram: TOKEN_PROGRAM_ID }).instruction();

async function main() {
  const runs = path.join(KEYS, "runs");
  const first = fs.readdirSync(runs).filter((d) => /^\d+$/.test(d)).sort().pop();
  const A = load(path.join(runs, first, "A.json")), B = load(path.join(runs, first, "B.json")), D = load(path.join(runs, first, "D.json"));
  const c0 = await cfg();
  if (!Object.keys(prog).length && !(c0.currentRound === 2 && c0.assetCount === 2 && c0.holderCount === 2 && !c0.roundOpen)) throw new Error("체인 상태가 첫 실행 직후와 다릅니다");
  for (const [n, k, units] of [["A", A, 150n], ["B", B, 100n], ["D", D, 0n]]) {
    const inv = await retry(() => program.account.investor.fetch(investorPda(k.publicKey)));
    if (!Object.keys(prog).length && (!inv.eligible || BigInt(inv.units.toString()) !== units)) throw new Error(`${n}의 상태가 예상과 다름`);
  }
  console.log("프로그램", PID.toBase58(), "| 발행인", issuer.publicKey.toBase58());

  scene = "준비";
  if ((await conn.getBalance(verifier.publicKey)) < 300_000_000 && !prog["자격 확인 기관 수수료 충전"]?.done) {
    await step("자격 확인 기관 수수료 충전", async () => [SystemProgram.transfer({ fromPubkey: issuer.publicKey, toPubkey: verifier.publicKey, lamports: 300_000_000 })], [issuer]);
  }

  scene = "7 자산 추가 편입";
  await step("3호 자산 등록: 선대 설비 리스 (고정 수익)", async () => [await program.methods.addAsset("fleet-equipment-lease", { fixedIncome: {} }).accountsPartial({ issuer: issuer.publicKey, config, asset: assetPda(ASSET), systemProgram: SystemProgram.programId }).instruction()], [issuer]);
  await step(`${ROUND_A}회차 개시 (추가 모집, 목표 15만 USDC)`, async () => [await open(ROUND_A, 150n * PRICE, 3600)], [issuer]);
  await step("기존 보유자 B가 10만 USDC 추가 청약", async () => [await subscribe(B, ROUND_A, 100n * PRICE)], [B]);
  await step("새 투자자 D가 5만 USDC 청약", async () => [await subscribe(D, ROUND_A, 50n * PRICE)], [D]);
  await step("목표 달성으로 마감", async () => [await close(D, ROUND_A)], [D]);
  await step("한도를 올리기 전 B의 수령 시도", async () => [await claim(B, ROUND_A)], [B], "CapExceeded");
  await step("수탁사가 발행 한도를 250에서 400단위로 올림", async () => [await attest(400n)], [custodian]);
  await step("B가 100단위 수령", async () => [await claim(B, ROUND_A)], [B]);
  await step("D가 50단위 수령", async () => [await claim(D, ROUND_A)], [D]);
  await step("수탁사가 한도를 발행량 아래로 내리려는 시도", async () => [await attest(399n)], [custodian], "CapBelowIssued");
  await step("발행인이 추가 발행된 몫 15만 USDC 인출", async () => [await withdraw(150n * PRICE)], [issuer]);
  await step("3호 자산 분배 4,000 USDC", async () => [await deposit(ASSET, PERIOD, 4_000n * USDC)], [issuer]);
  for (const [n, k, units] of [["A", A, 150n], ["B", B, 200n], ["D", D, 50n]]) {
    const fresh = !prog[`${n}가 분배금 수령`]?.done;
    const before = fresh ? await usdcOf(k.publicKey) : 0n;
    await step(`${n}가 분배금 수령`, async () => [await claimDist(k)], [k]);
    if (fresh) {
      const got = (await usdcOf(k.publicKey)) - before, want = 10n * USDC * units;
      if (got > want || want - got > 2n) throw new Error(`${n}의 분배금 ${got}이 보유 비율 값 ${want}과 다름`);
    }
  }

  scene = "8 보유자 상한";
  const dir = path.join(runs, "more");
  fs.mkdirSync(dir, { recursive: true });
  const H = [];
  for (let i = 1; i <= NEW_HOLDERS; i++) {
    const f = path.join(dir, `h${String(i).padStart(2, "0")}.json`);
    if (!fs.existsSync(f)) fs.writeFileSync(f, JSON.stringify(Array.from(Keypair.generate().secretKey)), { mode: 0o600 });
    H.push(load(f));
  }
  const tag = (i) => `투자자 ${String(i + 1).padStart(2, "0")}`;
  for (let i = 0; i < NEW_HOLDERS; i++) {
    const w = H[i].publicKey;
    await step(`${tag(i)} 지갑 준비와 자격 승인`, async () => [
      SystemProgram.transfer({ fromPubkey: issuer.publicKey, toPubkey: w, lamports: 4_000_000 }),
      createAssociatedTokenAccountIdempotentInstruction(issuer.publicKey, ata(w), w, usdc),
      createAssociatedTokenAccountIdempotentInstruction(issuer.publicKey, shareAta(w), w, shareMint, TOKEN_2022_PROGRAM_ID),
      createMintToInstruction(usdc, ata(w), issuer.publicKey, PRICE),
      await approve(w, i % 2 ? 344 : 702),
    ], [issuer, verifier], null, "새 투자자의 지갑 준비와 자격 승인");
  }
  await step(`${ROUND_B}회차 개시 (목표 9만 8천 USDC, 한 사람이 1단위씩)`, async () => [await open(ROUND_B, BigInt(NEW_HOLDERS) * PRICE, 6 * 3600)], [issuer]);
  for (let i = 0; i < NEW_HOLDERS; i++) await step(`${tag(i)} 1,000 USDC 청약`, async () => [await subscribe(H[i], ROUND_B, PRICE)], [H[i]], null, "새 투자자의 1,000 USDC 청약");
  await step("98명 청약으로 목표 달성, 마감", async () => [await close(A, ROUND_B)], [A]);
  await step("수탁사가 발행 한도를 400에서 498단위로 올림", async () => [await attest(498n)], [custodian]);
  for (let i = 0; i < NEW_HOLDERS - 1; i++) await step(`${tag(i)} 1단위 수령`, async () => [await claim(H[i], ROUND_B)], [H[i]], null, "새 투자자의 1단위 수령");
  const last = H[NEW_HOLDERS - 1];
  if (!prog["101번째 투자자의 수령 시도 (보유자 100명이 찬 뒤)"]?.done && (await cfg()).holderCount !== 100) throw new Error("보유자 수가 100이 아님");
  await step("101번째 투자자의 수령 시도 (보유자 100명이 찬 뒤)", async () => [await claim(last, ROUND_B)], [last], "TooManyHolders");
  await step("기존 보유자 A가 101번째 투자자에게 1단위 이전 시도", async () => [await transfer(A.publicKey, last.publicKey, 1n)], [A, last], "TooManyHolders");
  await step("투자자 01이 1단위를 A에게 넘기고 나감 (자리 하나가 빔)", async () => [await transfer(H[0].publicKey, A.publicKey, 1n)], [H[0], A]);
  await step("빈 자리로 101번째 투자자가 1단위 수령", async () => [await claim(last, ROUND_B)], [last]);
  await step("발행인이 발행된 몫 9만 8천 USDC 인출", async () => [await withdraw(BigInt(NEW_HOLDERS) * PRICE)], [issuer]);

  scene = "9 동시 교환";
  const X = load(path.join(runs, first, "X.json")), poor = H[1];
  const pay = (from, to, amount) => createTransferCheckedInstruction(ata(from), usdc, ata(to), from, amount, 6);
  const unitsOf = async (w) => BigInt((await retry(() => program.account.investor.fetch(investorPda(w)))).units.toString());
  {
    const label = "A가 D에게 10단위를 넘기고 D가 1만 USDC를 치름 (한 거래)";
    const fresh = !prog[label]?.done;
    const a0 = fresh ? await usdcOf(A.publicKey) : 0n, d0 = fresh ? await unitsOf(D.publicKey) : 0n;
    await step(label, async () => [await transfer(A.publicKey, D.publicKey, 10n), pay(D.publicKey, A.publicKey, 10n * PRICE)], [A, D]);
    if (fresh && ((await usdcOf(A.publicKey)) - a0 !== 10n * PRICE || (await unitsOf(D.publicKey)) - d0 !== 10n)) throw new Error("교환 뒤 잔고가 맞지 않음");
  }
  {
    const label = "미승인 지갑이 대금을 먼저 보내고 토큰을 받으려는 시도 (대금까지 무효)";
    const fresh = !prog[label]?.done;
    const x0 = fresh ? await usdcOf(X.publicKey) : 0n;
    await step(label, async () => [pay(X.publicKey, A.publicKey, PRICE), await transfer(A.publicKey, X.publicKey, 1n)], [A, X], "AccountNotInitialized");
    if (fresh && (await usdcOf(X.publicKey)) !== x0) throw new Error("무효가 된 거래에서 대금이 빠져나감");
  }
  {
    const label = "대금이 모자란 매수자에게 토큰을 먼저 넘기려는 시도 (토큰 이전까지 무효)";
    const fresh = !prog[label]?.done;
    const u0 = fresh ? await unitsOf(poor.publicKey) : 0n;
    await step(label, async () => [await transfer(A.publicKey, poor.publicKey, 10n), pay(poor.publicKey, A.publicKey, 10n * PRICE)], [A, poor], "insufficient");
    if (fresh && (await unitsOf(poor.publicKey)) !== u0) throw new Error("무효가 된 거래에서 토큰이 넘어감");
  }

  scene = "10 선박 실적 보고";
  const SHIP = 4, YEAR = 2025;
  const hash = Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256", fs.readFileSync(path.join(ROOT, REPORT_FILE)))));
  const submit = (who) => program.methods.submitReport(SHIP, YEAR, hash).accountsPartial({ reporter: who.publicKey, config, asset: assetPda(SHIP), report: reportPda(SHIP, YEAR), systemProgram: SystemProgram.programId }).instruction();
  await step("4호 자산 등록: 연료 절감 설비의 실적 연동 몫", async () => [await program.methods.addAsset("fuel-saving-performance", { performanceLinked: {} }).accountsPartial({ issuer: issuer.publicKey, config, asset: assetPda(SHIP), systemProgram: SystemProgram.programId }).instruction()], [issuer]);
  await step("발행인이 실적 보고를 직접 제출하려는 시도", async () => [await submit(issuer)], [issuer], "NotReporter");
  await step("선박 실적 보고 없이 분배 시도", async () => [await deposit(SHIP, YEAR, 4_980n * USDC)], [issuer], "ReportRequired");
  await step("보고 기관이 선박 연료·배출 보고 자료의 해시 제출 (유럽 공개 배출 보고서 2025년분, 한국 선사 운항 선박 120척)", async () => [await submit(reporter)], [reporter]);
  await step("실적 연동 몫 분배 4,980 USDC (보고 첨부)", async () => [await deposit(SHIP, YEAR, 4_980n * USDC, true)], [issuer]);
  for (const [n, k, units] of [["A", A, 141n], ["D", D, 60n]]) {
    const label = `${n}가 실적 연동 분배금 수령`;
    const fresh = !prog[label]?.done;
    const before = fresh ? await usdcOf(k.publicKey) : 0n;
    await step(label, async () => [await claimDist(k)], [k]);
    if (fresh) {
      const got = (await usdcOf(k.publicKey)) - before, want = 10n * USDC * units;
      if (got > want || want - got > 2n) throw new Error(`${n}의 분배금 ${got}이 보유 비율 값 ${want}과 다름`);
    }
  }

  scene = "11 담보";
  const pledge = async (owner, lender, units, secs, lent, repay) => program.methods.pledgeUnits(bn(units), bn((await chainNow()) + secs), bn(lent), bn(repay)).accountsPartial({ owner, config, investor: investorPda(owner), lender, lenderInvestor: investorPda(lender), pledge: pledgePda(owner), lending: lendingPda(lender), lenderPledge: pledgePda(lender), ownerLending: lendingPda(owner), shareMint, ownerShares: shareAta(owner), usdcMint: usdc, lenderUsdc: ata(lender), ownerUsdc: ata(owner), tokenProgram: TOKEN_PROGRAM_ID, token2022Program: TOKEN_2022_PROGRAM_ID, systemProgram: SystemProgram.programId }).instruction();
  const repayIx = (owner, lender) => program.methods.repayPledge().accountsPartial({ owner, config, pledge: pledgePda(owner), usdcMint: usdc, ownerUsdc: ata(owner), lenderUsdc: ata(lender), lending: lendingPda(lender), tokenProgram: TOKEN_PROGRAM_ID }).instruction();
  const release = (caller, owner) => program.methods.releasePledge().accountsPartial({ caller, pledge: pledgePda(owner), owner, lending: lendingPda(caller) }).instruction();
  const foreclose = (lender, owner) => program.methods.foreclosePledge().accountsPartial({ lender, config, pledge: pledgePda(owner), owner, fromInvestor: investorPda(owner), toInvestor: investorPda(lender), shareMint, fromShares: shareAta(owner), toShares: shareAta(lender), lending: lendingPda(lender), token2022Program: TOKEN_2022_PROGRAM_ID }).instruction();
  await step("1인 상한이 꽉 찬 B가 대주로 80단위를 담보로 받으려는 시도", async () => [await pledge(A.publicKey, B.publicKey, 80n, 3600, 50n * PRICE, 50_500n * USDC)], [A, B], "HolderLimitExceeded");
  {
    const label = "A가 80단위를 담보로 잡히고 D에게서 3만 USDC를 빌림 (갚을 돈 3만 300 USDC)";
    const fresh = !prog[label]?.done;
    const a0 = fresh ? await usdcOf(A.publicKey) : 0n;
    await step(label, async () => [await pledge(A.publicKey, D.publicKey, 80n, 3600, 30n * PRICE, 30_300n * USDC)], [A, D]);
    if (fresh && (await usdcOf(A.publicKey)) - a0 !== 30n * PRICE) throw new Error("빌린 돈이 맞지 않음");
  }
  await step("담보로 잡힌 단위까지 넘기려는 시도", async () => [await transfer(A.publicKey, D.publicKey, 62n)], [A, D], "UnitsPledged");
  await step("기한 전에 대주 D가 담보를 가져가려는 시도", async () => [await foreclose(D.publicKey, A.publicKey)], [D], "PledgeNotDue");
  await step("제3자 B가 A의 담보를 풀려는 시도", async () => [await release(B.publicKey, A.publicKey)], [B], "NotLender");
  await step("담보 중에 3호 자산 분배 4,980 USDC", async () => [await deposit(ASSET, 202604, 4_980n * USDC)], [issuer]);
  {
    const label = "담보를 잡힌 A가 분배금을 그대로 수령";
    const fresh = !prog[label]?.done;
    const before = fresh ? await usdcOf(A.publicKey) : 0n;
    await step(label, async () => [await claimDist(A)], [A]);
    if (fresh) {
      const got = (await usdcOf(A.publicKey)) - before, want = 10n * USDC * 141n;
      if (got > want || want - got > 2n) throw new Error(`A의 분배금 ${got}이 ${want}과 다름`);
    }
  }
  {
    const label = "A가 3만 300 USDC를 갚고 담보가 풀림";
    const fresh = !prog[label]?.done;
    const b0 = fresh ? await usdcOf(D.publicKey) : 0n;
    await step(label, async () => [createAssociatedTokenAccountIdempotentInstruction(A.publicKey, ata(D.publicKey), D.publicKey, usdc), await repayIx(A.publicKey, D.publicKey)], [A]);
    if (fresh && (await usdcOf(D.publicKey)) - b0 !== 30_300n * USDC) throw new Error("갚은 돈이 맞지 않음");
  }
  await step("D가 20단위를 담보로 잡히고 A에게서 1만 USDC를 빌림 (기한 40초)", async () => [await pledge(D.publicKey, A.publicKey, 20n, 40, 10n * PRICE, 10_100n * USDC)], [D, A]);
  if (!prog["기한이 지나도 갚지 않아 대주 A가 담보 20단위를 가져감"]?.done) {
    const p = await retry(() => program.account.pledge.fetch(pledgePda(D.publicKey)));
    while ((await chainNow()) <= p.due.toNumber()) await sleep(4000);
  }
  await step("기한이 지나도 갚지 않아 대주 A가 담보 20단위를 가져감", async () => [await foreclose(A.publicKey, D.publicKey)], [A]);
  if ((await unitsOf(A.publicKey)) !== 161n || (await unitsOf(D.publicKey)) !== 40n) throw new Error("담보 집행 뒤 보유량이 맞지 않음");

  scene = "10 선박 실적 보고";
  const CLOSE = 202512;
  const hours = fs.readFileSync(path.join(ROOT, REPORT_FILE), "utf8").trim().split("\n").slice(1).reduce((t, l) => t + Number(l.split(",").at(-3)), 0);
  const payout = BigInt(Math.round(hours * RATE_PER_HOUR * 1e6));
  await step("보고 기관이 2025년 결산분 보고 자료의 해시 제출", async () => [await program.methods.submitReport(SHIP, CLOSE, hash).accountsPartial({ reporter: reporter.publicKey, config, asset: assetPda(SHIP), report: reportPda(SHIP, CLOSE), systemProgram: SystemProgram.programId }).instruction()], [reporter]);
  await step(`보고 자료의 해상 시간 합계 ${Math.round(hours).toLocaleString("ko-KR")}시간에 시간당 ${RATE_PER_HOUR} USDC를 곱한 ${(Number(payout) / 1e6).toLocaleString("ko-KR")} USDC 분배`, async () => [await deposit(SHIP, CLOSE, payout, true)], [issuer]);

  const c = await cfg();
  if (c.issuedUnits.toString() !== "498" || c.capUnits.toString() !== "498" || c.holderCount !== 100) throw new Error(`끝 상태가 예상과 다름: ${c.issuedUnits}/${c.capUnits}, ${c.holderCount}명`);
  const base = latest.log.filter((l) => !/^(7|8|9|10|11) /.test(l.scene) && l.label !== "자격 확인 기관 수수료 충전");
  const all = [...base, ...log];
  const stamp = new Date().toISOString().replace(/[:.]/g, "-").slice(0, 19);
  const link = (sig) => `https://explorer.solana.com/tx/${sig}?cluster=devnet`;
  const out = [
    `# devnet 추가 실행 기록 ${stamp}`, "",
    `- 프로그램: \`${PID.toBase58()}\``,
    `- 첫 실행(장면 1~6) 뒤에 같은 주소에서 장면 7~11을 이어서 돌렸습니다`,
    `- 실행 뒤 상태: 발행 ${c.issuedUnits} / 한도 ${c.capUnits} 단위, 보유자 ${c.holderCount}명 / 상한 ${c.maxHolders}명, 회차 ${c.currentRound}, 자산 ${c.assetCount}`, "",
    "| 장면 | 거래 | 결과 | 링크 |", "|---|---|---|---|",
    ...log.map((l) => `| ${l.scene} | ${l.label} | ${l.result} | [${l.sig.slice(0, 8)}](${link(l.sig)}) |`), "",
  ].join("\n");
  fs.writeFileSync(path.join(ROOT, "notes", `devnet-run-${stamp}-more.md`), out);
  fs.writeFileSync(latestFile, JSON.stringify({ ...latest, log: all, wallets: { A: A.publicKey.toBase58(), B: B.publicKey.toBase58(), D: D.publicKey.toBase58() } }, null, 2));
  console.log(`\n이번 실행 ${log.length}건 (거절 ${log.filter((l) => l.result !== "성공").length}건). 전체 ${all.length}건 (거절 ${all.filter((l) => l.result !== "성공").length}건).`);
}

main().catch((e) => { console.error("\n중단:", e?.message ?? e, e?.stack ?? ""); console.error(`여기까지 ${log.length}건`); process.exit(1); });
