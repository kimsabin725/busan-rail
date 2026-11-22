// Runs the six scenes on devnet and writes the transaction links to notes/.
import * as anchor from "@anchor-lang/core";
import { Connection, Keypair, PublicKey, SystemProgram, Transaction } from "@solana/web3.js";
import {
  TOKEN_PROGRAM_ID, TOKEN_2022_PROGRAM_ID, createMint, getAssociatedTokenAddressSync,
  createAssociatedTokenAccountIdempotentInstruction, createMintToInstruction,
  createTransferCheckedInstruction, getAccount,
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
const MAX_HOLDERS = 100;
const MAX_PER_HOLDER = 200n;
const bn = (v) => new anchor.BN(v.toString());
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

fs.mkdirSync(KEYS, { recursive: true });
const load = (file) => Keypair.fromSecretKey(Uint8Array.from(JSON.parse(fs.readFileSync(file, "utf8"))));
function roleKey(name) {
  const f = path.join(KEYS, `${name}.json`);
  if (!fs.existsSync(f)) fs.writeFileSync(f, JSON.stringify(Array.from(Keypair.generate().secretKey)), { mode: 0o600 });
  return load(f);
}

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
    try { return await fn(); } catch (e) { if (i >= 6) throw e; await sleep(2000 * (i + 1)); }
  }
}
const conn = new Connection(RPC, { commitment: "confirmed", disableRetryOnRateLimit: true });
const anchorWallet = (fs.readFileSync(path.join(ROOT, "Anchor.toml"), "utf8").match(/^wallet\s*=\s*"([^"]+)"/m) ?? [])[1];
const issuer = load(process.env.ISSUER_KEY ?? anchorWallet.replace(/^~/, os.homedir()));
const verifier = roleKey("verifier"), custodian = roleKey("custodian"), reporter = roleKey("reporter");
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
const recordPda = (id, p) => pda(Buffer.from("dist"), u32(id), u32(p));
const programData = PublicKey.findProgramAddressSync([PID.toBuffer()], new PublicKey("BPFLoaderUpgradeab1e11111111111111111111111"))[0];

const log = [];
let scene = "준비";
const link = (sig) => `https://explorer.solana.com/tx/${sig}?cluster=devnet`;

// Resends only after the blockhash expired, so a step never runs twice.
async function send(label, ixs, signers, expect = null) {
  await sleep(900);
  let res = null, sig = null;
  for (let attempt = 0; attempt < 4 && !res; attempt++) {
    const tx = new Transaction().add(...ixs);
    tx.feePayer = signers[0].publicKey;
    const bh = await retry(() => conn.getLatestBlockhash("confirmed"));
    tx.recentBlockhash = bh.blockhash;
    tx.sign(...signers);
    const raw = tx.serialize();
    sig = anchor.utils.bytes.bs58.encode(tx.signature);
    for (;;) {
      try { await conn.sendRawTransaction(raw, { skipPreflight: true, maxRetries: 0 }); } catch { /* resent below until it lands or expires */ }
      await sleep(1500);
      res = await retry(() => conn.getTransaction(sig, { commitment: "confirmed", maxSupportedTransactionVersion: 0 }));
      if (res) break;
      if ((await retry(() => conn.getBlockHeight("confirmed"))) > bh.lastValidBlockHeight) break;
    }
  }
  if (!res) throw new Error(`${label}: 거래가 체인에 반영되지 않았습니다`);
  const logs = res.meta?.logMessages ?? [];
  const failed = !!res.meta?.err;
  const code = (logs.join("\n").match(/Error Code: (\w+)/) ?? [])[1] ?? (logs.find((l) => /frozen|already in use|Error:/.test(l)) ?? (failed ? JSON.stringify(res.meta.err) : ""));
  if (expect === null && failed) throw new Error(`${label}: 성공해야 하는데 실패 (${code})\n${logs.slice(-6).join("\n")}`);
  if (expect !== null && !failed) throw new Error(`${label}: 실패해야 하는데 성공`);
  if (expect !== null && !String(code).includes(expect)) throw new Error(`${label}: 기대한 거절 사유 ${expect}, 실제 ${code}`);
  log.push({ scene, label, result: failed ? `거절 (${expect})` : "성공", sig });
  console.log(`[${scene}] ${label} → ${failed ? "거절 " + expect : "성공"}  ${sig.slice(0, 12)}…`);
  return sig;
}

const cfg = () => retry(() => program.account.config.fetch(config));
const usdcOf = (w, mint) => retry(async () => (await getAccount(conn, getAssociatedTokenAddressSync(mint, w))).amount);
async function chainNow() {
  for (;;) { const t = await retry(async () => conn.getBlockTime(await conn.getSlot("confirmed"))); if (t) return t; await sleep(500); }
}

async function main() {
  const existing = await conn.getAccountInfo(config);
  if (existing && process.env.RAIL_RERUN !== "1") {
    console.error("이 주소에서는 이미 실행했습니다. 다시 돌리면 화면의 숫자가 쌓입니다. 그래도 돌리려면 RAIL_RERUN=1을 붙이세요.");
    process.exit(1);
  }
  console.log("프로그램", PID.toBase58(), "| 발행인", issuer.publicKey.toBase58());
  const fund = [verifier, custodian, reporter].map((k) => k.publicKey);
  const need = [];
  for (const k of fund) if ((await conn.getBalance(k)) < 20_000_000) need.push(SystemProgram.transfer({ fromPubkey: issuer.publicKey, toPubkey: k, lamports: 50_000_000 }));
  if (need.length) await send("역할 지갑 수수료 충전", need, [issuer]);

  const stateFile = path.join(KEYS, "devnet-state.json");
  const state = fs.existsSync(stateFile) ? JSON.parse(fs.readFileSync(stateFile, "utf8")) : {};
  if (!state.usdcMint) {
    state.usdcMint = (await createMint(conn, issuer, issuer.publicKey, null, 6)).toBase58();
    fs.writeFileSync(stateFile, JSON.stringify(state, null, 2));
  }
  const usdc = new PublicKey(state.usdcMint);
  const ata = (w) => getAssociatedTokenAddressSync(usdc, w);
  const shareAta = (w) => getAssociatedTokenAddressSync(shareMint, w, false, TOKEN_2022_PROGRAM_ID);

  if (!(await conn.getAccountInfo(config))) {
    const ix = await program.methods.initialize(bn(PRICE), MAX_HOLDERS, bn(MAX_PER_HOLDER), verifier.publicKey, custodian.publicKey, reporter.publicKey)
      .accountsPartial({ issuer: issuer.publicKey, program: PID, programData, config, usdcMint: usdc, shareMint, usdcVault, distVault, tokenProgram: TOKEN_PROGRAM_ID, token2022Program: TOKEN_2022_PROGRAM_ID, systemProgram: SystemProgram.programId }).instruction();
    await send("초기화: 역할 키 넷과 상한 설정", [ix], [issuer]);
  }

  const runDir = path.join(KEYS, "runs", String(Date.now()));
  fs.mkdirSync(runDir, { recursive: true });
  let n = 0;
  const mk = async (usdcAmount) => {
    const k = Keypair.generate();
    // Kept so an interrupted run can be cleaned up.
    fs.writeFileSync(path.join(runDir, `${"ABCKXD"[n++]}.json`), JSON.stringify(Array.from(k.secretKey)), { mode: 0o600 });
    await send("투자자 지갑 준비 (수수료, 시험용 USDC)", [
      SystemProgram.transfer({ fromPubkey: issuer.publicKey, toPubkey: k.publicKey, lamports: 20_000_000 }),
      createAssociatedTokenAccountIdempotentInstruction(issuer.publicKey, ata(k.publicKey), k.publicKey, usdc),
      createAssociatedTokenAccountIdempotentInstruction(issuer.publicKey, shareAta(k.publicKey), k.publicKey, shareMint, TOKEN_2022_PROGRAM_ID),
      ...(usdcAmount > 0n ? [createMintToInstruction(usdc, ata(k.publicKey), issuer.publicKey, usdcAmount)] : []),
    ], [issuer]);
    return k;
  };
  const A = await mk(400n * PRICE), B = await mk(200n * PRICE), C = await mk(0n), K = await mk(100n * PRICE), X = await mk(100n * PRICE), D = await mk(100n * PRICE);
  await send("발행인 USDC 계좌 준비", [
    createAssociatedTokenAccountIdempotentInstruction(issuer.publicKey, ata(issuer.publicKey), issuer.publicKey, usdc),
    createMintToInstruction(usdc, ata(issuer.publicKey), issuer.publicKey, 100_000n * USDC),
  ], [issuer]);

  const approve = async (w, j) => program.methods.approveInvestor(j).accountsPartial({ verifier: verifier.publicKey, config, wallet: w, investor: investorPda(w), systemProgram: SystemProgram.programId }).instruction();
  const open = async (target, secs) => {
    const round = (await cfg()).currentRound + 1;
    const ix = await program.methods.openOffering(bn(target), bn((await chainNow()) + secs)).accountsPartial({ issuer: issuer.publicKey, config, offering: offeringPda(round), systemProgram: SystemProgram.programId }).instruction();
    return [round, ix];
  };
  const subscribe = (k, round, amount) => program.methods.subscribe(bn(amount)).accountsPartial({ owner: k.publicKey, config, investor: investorPda(k.publicKey), offering: offeringPda(round), subscription: subPda(round, k.publicKey), usdcMint: usdc, ownerUsdc: ata(k.publicKey), usdcVault, tokenProgram: TOKEN_PROGRAM_ID, systemProgram: SystemProgram.programId }).instruction();
  const close = (caller, round) => program.methods.closeOffering().accountsPartial({ caller: caller.publicKey, config, offering: offeringPda(round) }).instruction();
  const refund = (caller, round, owner) => program.methods.refund().accountsPartial({ caller: caller.publicKey, config, offering: offeringPda(round), subscription: subPda(round, owner), investor: investorPda(owner), usdcMint: usdc, ownerUsdc: ata(owner), usdcVault, tokenProgram: TOKEN_PROGRAM_ID }).instruction();
  const attest = (cap) => program.methods.attestHoldings(bn(cap)).accountsPartial({ custodian: custodian.publicKey, config }).instruction();
  const claim = (k, round) => program.methods.claimUnits().accountsPartial({ owner: k.publicKey, config, investor: investorPda(k.publicKey), offering: offeringPda(round), subscription: subPda(round, k.publicKey), shareMint, ownerShares: shareAta(k.publicKey), token2022Program: TOKEN_2022_PROGRAM_ID }).instruction();
  const withdraw = (amount) => program.methods.withdrawProceeds(bn(amount)).accountsPartial({ issuer: issuer.publicKey, config, usdcMint: usdc, usdcVault, to: ata(issuer.publicKey), tokenProgram: TOKEN_PROGRAM_ID }).instruction();
  const transfer = (from, to, units) => program.methods.transferUnits(bn(units)).accountsPartial({ owner: from, config, fromInvestor: investorPda(from), toOwner: to, toInvestor: investorPda(to), shareMint, fromShares: shareAta(from), toShares: shareAta(to), token2022Program: TOKEN_2022_PROGRAM_ID }).instruction();
  const deposit = (id, period, amount, withReport) => program.methods.depositDistribution(id, period, bn(amount)).accountsPartial({ issuer: issuer.publicKey, config, asset: assetPda(id), report: withReport ? reportPda(id, period) : null, record: recordPda(id, period), usdcMint: usdc, issuerUsdc: ata(issuer.publicKey), distVault, tokenProgram: TOKEN_PROGRAM_ID, systemProgram: SystemProgram.programId }).instruction();
  const claimDist = (k) => program.methods.claimDistribution().accountsPartial({ owner: k.publicKey, config, investor: investorPda(k.publicKey), usdcMint: usdc, ownerUsdc: ata(k.publicKey), distVault, tokenProgram: TOKEN_PROGRAM_ID }).instruction();

  // Clean up after an interrupted run.
  let c0 = await cfg();
  if (c0.roundOpen) {
    const r = c0.currentRound;
    const o = await retry(() => program.account.offering.fetch(offeringPda(r)));
    console.log(`이전 실행이 ${r}회차를 열어 둔 채 끊겼습니다. 기한을 기다려 닫습니다.`);
    while ((await chainNow()) <= o.deadline.toNumber()) await sleep(5000);
    await send(`이전 실행의 ${r}회차 마감`, [await close(issuer, r)], [issuer]);
    const runs = path.join(KEYS, "runs");
    for (const dir of fs.existsSync(runs) ? fs.readdirSync(runs) : []) {
      for (const f of fs.readdirSync(path.join(runs, dir))) {
        const k = load(path.join(runs, dir, f));
        const sub = await retry(() => program.account.subscription.fetchNullable(subPda(r, k.publicKey)));
        if (sub && !sub.settled) await send(`이전 실행의 ${r}회차 청약금 환불`, [await refund(k, r, k.publicKey)], [k]);
      }
    }
    c0 = await cfg();
  }
  if (BigInt(c0.proceedsAvailable.toString()) > 0n) await send("이전 실행에서 남은 발행 대금 인출", [await withdraw(BigInt(c0.proceedsAvailable.toString()))], [issuer]);
  if (BigInt(c0.capUnits.toString()) > BigInt(c0.issuedUnits.toString())) await send("수탁사가 한도를 현재 발행량에 맞춤", [await attest(BigInt(c0.issuedUnits.toString()))], [custodian]);

  // 장면 1: 자격
  scene = "1 자격";
  await send("싱가포르 투자자 A 승인", [await approve(A.publicKey, 702)], [verifier]);
  await send("홍콩 투자자 B 승인", [await approve(B.publicKey, 344)], [verifier]);
  await send("싱가포르 투자자 C 승인", [await approve(C.publicKey, 702)], [verifier]);
  await send("거주지가 한국(코드 410)인 지갑 승인 시도", [await approve(K.publicKey, 410)], [verifier], "BlockedJurisdiction");
  await send("홍콩 투자자 D 승인", [await approve(D.publicKey, 344)], [verifier]);
  await send("발행인이 직접 승인 시도", [await program.methods.approveInvestor(702).accountsPartial({ verifier: issuer.publicKey, config, wallet: X.publicKey, investor: investorPda(X.publicKey), systemProgram: SystemProgram.programId }).instruction()], [issuer], "NotVerifier");

  // 장면 2: 무산된 회차는 전액 돌아간다
  scene = "2 무산 회차";
  let [round, ix] = await open(500n * PRICE, 25);
  await send(`${round}회차 개시 (목표 50만 USDC, 기한 25초)`, [ix], [issuer]);
  await send("A가 10만 USDC 청약", [await subscribe(A, round, 100n * PRICE)], [A]);
  await send("승인받지 않은 지갑의 청약 시도", [await subscribe(X, round, 10n * PRICE)], [X], "AccountNotInitialized");
  const deadline = (await program.account.offering.fetch(offeringPda(round))).deadline.toNumber();
  while ((await chainNow()) <= deadline) await sleep(3000);
  await send("제3자(B)가 회차 마감: 목표 미달로 무산", [await close(B, round)], [B]);
  await send("발행인의 청약금 인출 시도", [await withdraw(1n)], [issuer], "ExceedsProceeds");
  await send("제3자(B)가 A의 청약금을 자기 계좌로 돌리려는 시도", [await program.methods.refund().accountsPartial({ caller: B.publicKey, config, offering: offeringPda(round), subscription: subPda(round, A.publicKey), investor: investorPda(A.publicKey), usdcMint: usdc, ownerUsdc: ata(B.publicKey), usdcVault, tokenProgram: TOKEN_PROGRAM_ID }).instruction()], [B], "ConstraintTokenOwner");
  await send("제3자(B)가 A의 환불 실행: 돈은 A 계좌로 감", [await refund(B, round, A.publicKey)], [B]);
  if ((await usdcOf(A.publicKey, usdc)) !== 400n * PRICE) throw new Error("환불 뒤 A 잔고가 맞지 않음");

  // 장면 3: 성사된 회차, 수탁사 서명 한도 안에서만 발행
  scene = "3 성사 회차";
  [round, ix] = await open(300n * PRICE, 3600);
  await send(`${round}회차 개시 (목표 30만 USDC)`, [ix], [issuer]);
  await send("A가 1인 상한(200단위)을 넘겨 청약 시도", [await subscribe(A, round, 250n * PRICE)], [A], "HolderLimitExceeded");
  await send("A가 20만 USDC 청약", [await subscribe(A, round, 200n * PRICE)], [A]);
  await send("B가 목표를 넘겨 청약 시도", [await subscribe(B, round, 150n * PRICE)], [B], "Oversubscribed");
  await send("B가 5만 USDC 청약", [await subscribe(B, round, 50n * PRICE)], [B]);
  await send("D가 5만 USDC 청약", [await subscribe(D, round, 50n * PRICE)], [D]);
  await send("목표 달성으로 마감", [await close(B, round)], [B]);
  await send("성사 직후 발행인의 인출 시도", [await withdraw(1n)], [issuer], "ExceedsProceeds");
  const issued0 = BigInt((await cfg()).issuedUnits.toString());
  await send("수탁사 서명 전 A의 토큰 수령 시도", [await claim(A, round)], [A], "CapExceeded");
  await send("발행인이 한도 서명 시도", [await program.methods.attestHoldings(bn(issued0 + 300n)).accountsPartial({ custodian: issuer.publicKey, config }).instruction()], [issuer], "NotCustodian");
  await send("수탁사가 발행 한도를 250단위만 올림", [await attest(issued0 + 250n)], [custodian]);
  await send("A가 200단위 수령", [await claim(A, round)], [A]);
  await send("B가 50단위 수령", [await claim(B, round)], [B]);
  await send("한도가 다 찬 뒤 D의 수령 시도", [await claim(D, round)], [D], "CapExceeded");
  await send("제3자가 D의 청약금 환불 시도 (성사된 회차)", [await refund(B, round, D.publicKey)], [B], "RefundNotAllowed");
  await send("토큰을 못 받은 D가 직접 청약금을 돌려받음", [await refund(D, round, D.publicKey)], [D]);
  if ((await usdcOf(D.publicKey, usdc)) !== 100n * PRICE) throw new Error("환불 뒤 D 잔고가 맞지 않음");
  await send("발행인의 30만 USDC 인출 시도 (발행된 몫은 25만)", [await withdraw(300n * PRICE)], [issuer], "ExceedsProceeds");
  await send("발행인이 발행된 몫 25만 USDC 인출", [await withdraw(250n * PRICE)], [issuer]);
  await send("발행인의 추가 인출 시도", [await withdraw(1n)], [issuer], "ExceedsProceeds");

  // 장면 4: 이전은 승인된 지갑 사이에서만
  scene = "4 이전";
  await send("A → C 50단위 (양쪽 서명)", [await transfer(A.publicKey, C.publicKey, 50n)], [A, C]);
  await send("A → 미승인 지갑 이전 시도", [await transfer(A.publicKey, X.publicKey, 1n)], [A, X], "AccountNotInitialized");
  await send("프로그램을 거치지 않은 직접 이전 시도", [createTransferCheckedInstruction(shareAta(A.publicKey), shareMint, shareAta(C.publicKey), A.publicKey, 1n, 0, [], TOKEN_2022_PROGRAM_ID)], [A], "frozen");

  // 장면 5: 분배
  scene = "5 분배";
  const lease = (await cfg()).assetCount + 1, perf = lease + 1, period = 202602;
  const addAsset = (id, name, kind) => program.methods.addAsset(name, kind).accountsPartial({ issuer: issuer.publicKey, config, asset: assetPda(id), systemProgram: SystemProgram.programId }).instruction();
  await send("자산 등록: 설비 리스 (고정 수익)", [await addAsset(lease, "equipment-lease", { fixedIncome: {} })], [issuer]);
  await send("자산 등록: 실적 연동 몫", [await addAsset(perf, "performance-linked", { performanceLinked: {} })], [issuer]);
  await send("실적 연동 자산을 보고 없이 분배 시도", [await deposit(perf, period, 3_000n * USDC, false)], [issuer], "ReportRequired");
  // data.go.kr 15043388, February 2026 rows. That plant is not an asset of this fund.
  const rows = fs.readFileSync(path.join(ROOT, "data/kospo_busan-sinhang_solar_20130101-20260228.csv")).toString("latin1").split(/\r?\n/).filter((l) => l.startsWith("2026-02-"));
  if (rows.length !== 28) throw new Error("2026년 2월 발전 기록이 28일치가 아님");
  const hash = Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256", Buffer.from(rows.join("\n"), "latin1"))));
  await send("보고 기관이 실적 자료의 해시 제출 (공공데이터: 부산신항 태양광 2026년 2월 발전 기록)", [await program.methods.submitReport(perf, period, hash).accountsPartial({ reporter: reporter.publicKey, config, asset: assetPda(perf), report: reportPda(perf, period), systemProgram: SystemProgram.programId }).instruction()], [reporter]);
  await send("실적 연동 자산 분배 3,000 USDC (보고 첨부)", [await deposit(perf, period, 3_000n * USDC, true)], [issuer]);
  await send("설비 리스 분배 6,000 USDC", [await deposit(lease, period, 6_000n * USDC, false)], [issuer]);
  await send("같은 자산·같은 기간 두 번째 분배 시도", [await deposit(lease, period, 6_000n * USDC, false)], [issuer], "already in use");
  const before = { A: await usdcOf(A.publicKey, usdc), B: await usdcOf(B.publicKey, usdc), C: await usdcOf(C.publicKey, usdc) };
  await send("A가 분배금 수령", [await claimDist(A)], [A]);
  await send("B가 분배금 수령", [await claimDist(B)], [B]);
  await send("C가 분배금 수령", [await claimDist(C)], [C]);
  const got = { A: (await usdcOf(A.publicKey, usdc)) - before.A, B: (await usdcOf(B.publicKey, usdc)) - before.B, C: (await usdcOf(C.publicKey, usdc)) - before.C };
  const total = BigInt((await cfg()).issuedUnits.toString());
  for (const [who, units] of [["A", 150n], ["B", 50n], ["C", 50n]]) {
    const want = (9_000n * USDC * units) / total;
    if (got[who] > want || want - got[who] > 2n) throw new Error(`${who}의 분배금 ${got[who]}이 보유 비율 값 ${want}과 다름`);
  }

  // 장면 6: 자격 취소
  scene = "6 자격 취소";
  await send("C의 자격 취소", [await program.methods.revokeInvestor().accountsPartial({ verifier: verifier.publicKey, config, investor: investorPda(C.publicKey) }).instruction()], [verifier]);
  await send("A → 자격이 취소된 C 이전 시도", [await transfer(A.publicKey, C.publicKey, 1n)], [A, C], "NotEligible");
  await send("C → B 50단위 (취소된 보유자는 넘기고 나갈 수 있음)", [await transfer(C.publicKey, B.publicKey, 50n)], [C, B]);

  const c = await cfg();
  const stamp = new Date().toISOString().replace(/[:.]/g, "-").slice(0, 19);
  const out = [
    `# devnet 실행 기록 ${stamp}`, "",
    `- 프로그램: \`${PID.toBase58()}\``,
    `- 시험용 USDC 민트: \`${usdc.toBase58()}\` (이 스크립트가 만든 devnet 토큰이며 실제 USDC가 아닙니다)`,
    `- 지분 민트: \`${shareMint.toBase58()}\``,
    `- 역할: 발행인 \`${issuer.publicKey.toBase58()}\`, 자격 확인 \`${verifier.publicKey.toBase58()}\`, 수탁사 \`${custodian.publicKey.toBase58()}\`, 보고 \`${reporter.publicKey.toBase58()}\``,
    `- 이번 실행의 지갑: A \`${A.publicKey.toBase58()}\`, B \`${B.publicKey.toBase58()}\`, C \`${C.publicKey.toBase58()}\``,
    `- 실행 뒤 상태: 발행 ${c.issuedUnits} / 한도 ${c.capUnits} 단위, 보유자 ${c.holderCount}명, 회차 ${c.currentRound}`,
    `- 이번 분배 수령액(USDC): A ${Number(got.A) / 1e6}, B ${Number(got.B) / 1e6}, C ${Number(got.C) / 1e6}. 분배 9,000 USDC를 전체 발행량 ${total}단위로 나눈 값이며 이전 실행의 보유자 몫이 포함됩니다`, "",
    "| 장면 | 거래 | 결과 | 링크 |", "|---|---|---|---|",
    ...log.map((l) => `| ${l.scene} | ${l.label} | ${l.result} | [${l.sig.slice(0, 8)}](${link(l.sig)}) |`), "",
  ].join("\n");
  const file = path.join(ROOT, "notes", `devnet-run-${stamp}.md`);
  fs.writeFileSync(file, out);
  fs.writeFileSync(path.join(ROOT, "notes", "devnet-run-latest.json"), JSON.stringify({ program: PID.toBase58(), usdc: usdc.toBase58(), log, got: Object.fromEntries(Object.entries(got).map(([k, v]) => [k, v.toString()])) }, null, 2));
  console.log(`\n거래 ${log.length}건 (거절 ${log.filter((l) => l.result !== "성공").length}건). 기록: ${file}`);
}

main().catch((e) => { console.error("\n중단:", e?.message ?? e, e?.stack ?? ""); console.error(`여기까지 ${log.length}건 실행됨`); process.exit(1); });
