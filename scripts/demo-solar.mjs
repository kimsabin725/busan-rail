import * as anchor from "@anchor-lang/core";
import { Connection, Keypair, PublicKey, SystemProgram, Transaction } from "@solana/web3.js";
import { TOKEN_PROGRAM_ID, getAssociatedTokenAddressSync, getAccount } from "@solana/spl-token";
import fs from "node:fs";
import path from "node:path";
import os from "node:os";
import crypto from "node:crypto";
import { fileURLToPath } from "node:url";

const ROOT = path.join(path.dirname(fileURLToPath(import.meta.url)), "..");
const KEYS = path.join(ROOT, ".keys");
const RPC = process.env.RPC_URL ?? "https://api.devnet.solana.com";
const DRY = process.argv.includes("--dry-run");
const idl = JSON.parse(fs.readFileSync(path.join(ROOT, "idl/rail.json"), "utf8"));
const PID = new PublicKey(idl.address);
const USDC = 1_000_000n;
const ACC_SCALE = 1_000_000_000_000n;
const bn = (v) => new anchor.BN(v.toString());
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const load = (file) => Keypair.fromSecretKey(Uint8Array.from(JSON.parse(fs.readFileSync(file, "utf8"))));

export const SOLAR = {
  asset: 5,
  period: 202601,
  file: "data/kospo_202601.csv",
  priceKrwPerKwh: 177.205,
  kw: 115,
  opexKrwPerKwYear: 47_800,
  krwPerUsd: 1_332.1,
};
export function solarPayout(text) {
  const kwh = text.split("\n").reduce((t, l) => t + Number(l.split(",")[2]), 0);
  const revenue = kwh * SOLAR.priceKrwPerKwh;
  const opex = (SOLAR.kw * SOLAR.opexKrwPerKwYear) / 12;
  const usdc = BigInt(Math.round(((revenue - opex) / SOLAR.krwPerUsd) * 1e6));
  return { kwh, revenue, opex, usdc };
}

async function retry(fn) {
  for (let i = 0; ; i++) {
    try { return await fn(); } catch (e) { if (i >= 8) throw e; await sleep(2000 * (i + 1)); }
  }
}

async function main() {
  const conn = new Connection(RPC, { commitment: "confirmed", disableRetryOnRateLimit: true });
  const anchorWallet = (fs.readFileSync(path.join(ROOT, "Anchor.toml"), "utf8").match(/^wallet\s*=\s*"([^"]+)"/m) ?? [])[1];
  const issuer = load(process.env.ISSUER_KEY ?? anchorWallet.replace(/^~/, os.homedir()));
  const reporter = load(path.join(KEYS, "reporter.json"));
  const program = new anchor.Program(idl, new anchor.AnchorProvider(conn, new anchor.Wallet(issuer), { commitment: "confirmed" }));

  const pda = (...seeds) => PublicKey.findProgramAddressSync(seeds, PID)[0];
  const u32 = (n) => { const b = Buffer.alloc(4); b.writeUInt32LE(n); return b; };
  const config = pda(Buffer.from("config"));
  const distVault = pda(Buffer.from("dist-vault"));
  const investorPda = (w) => pda(Buffer.from("investor"), w.toBuffer());
  const assetPda = (id) => pda(Buffer.from("asset"), u32(id));
  const reportPda = (id, p) => pda(Buffer.from("report"), u32(id), u32(p));
  const recordPda = (id, p) => pda(Buffer.from("dist"), u32(id), u32(p));
  const latest = JSON.parse(fs.readFileSync(path.join(ROOT, "notes", "devnet-run-latest.json"), "utf8"));
  const usdc = new PublicKey(latest.usdc);
  const ata = (w) => getAssociatedTokenAddressSync(usdc, w);
  const cfg = () => retry(() => program.account.config.fetch(config));
  const usdcOf = (w) => retry(async () => (await getAccount(conn, ata(w))).amount);

  const runs = path.join(KEYS, "runs");
  const first = fs.readdirSync(runs).filter((d) => /^\d+$/.test(d)).sort().pop();
  const A = load(path.join(runs, first, "A.json")), D = load(path.join(runs, first, "D.json"));

  const { asset: ID, period: P, file } = SOLAR;
  const bytes = fs.readFileSync(path.join(ROOT, file));
  const hash = Array.from(crypto.createHash("sha256").update(bytes).digest());
  const pay = solarPayout(bytes.toString("latin1"));

  const c0 = await cfg();
  console.log(`자료 ${file}: ${pay.kwh.toFixed(2)}kWh, 해시 ${Buffer.from(hash).toString("hex")}`);
  console.log(`산식: ${pay.kwh.toFixed(2)}kWh × ${SOLAR.priceKrwPerKwh}원 − ${SOLAR.kw}kW × ${SOLAR.opexKrwPerKwYear}원 ÷ 12 = ${Math.round(pay.revenue - pay.opex).toLocaleString("ko-KR")}원 ÷ ${SOLAR.krwPerUsd}원 = ${(Number(pay.usdc) / 1e6).toFixed(6)} USDC`);
  console.log(`체인: 자산 ${c0.assetCount}개, 발행 ${c0.issuedUnits}단위, 보유자 ${c0.holderCount}명`);

  const progFile = path.join(KEYS, "solar-progress.json");
  const prog = fs.existsSync(progFile) ? JSON.parse(fs.readFileSync(progFile, "utf8")) : {};
  const save = () => fs.writeFileSync(progFile, JSON.stringify(prog));
  if (!Object.keys(prog).length && c0.assetCount !== ID - 1) throw new Error(`자산 수가 ${ID - 1}이 아님: ${c0.assetCount}`);
  if (BigInt((await retry(() => getAccount(conn, ata(issuer.publicKey)))).amount) < pay.usdc) throw new Error("발행인 USDC 부족");

  const addAsset = () => program.methods.addAsset("solar-perf-kospo-115kw", { performanceLinked: {} }).accountsPartial({ issuer: issuer.publicKey, config, asset: assetPda(ID), systemProgram: SystemProgram.programId }).instruction();
  const submit = () => program.methods.submitReport(ID, P, hash).accountsPartial({ reporter: reporter.publicKey, config, asset: assetPda(ID), report: reportPda(ID, P), systemProgram: SystemProgram.programId }).instruction();
  const deposit = (withReport) => program.methods.depositDistribution(ID, P, bn(pay.usdc)).accountsPartial({ issuer: issuer.publicKey, config, asset: assetPda(ID), report: withReport ? reportPda(ID, P) : null, record: recordPda(ID, P), usdcMint: usdc, issuerUsdc: ata(issuer.publicKey), distVault, tokenProgram: TOKEN_PROGRAM_ID, systemProgram: SystemProgram.programId }).instruction();
  const claimDist = (k) => program.methods.claimDistribution().accountsPartial({ owner: k.publicKey, config, investor: investorPda(k.publicKey), usdcMint: usdc, ownerUsdc: ata(k.publicKey), distVault, tokenProgram: TOKEN_PROGRAM_ID }).instruction();

  if (DRY) {
    const tx = new Transaction().add(await addAsset());
    tx.feePayer = issuer.publicKey;
    tx.recentBlockhash = (await conn.getLatestBlockhash("confirmed")).blockhash;
    tx.sign(issuer);
    const sim = await conn.simulateTransaction(tx);
    console.log("자산 등록 시뮬레이션:", sim.value.err ? `실패 ${JSON.stringify(sim.value.err)}` : "성공");
    console.log((sim.value.logs ?? []).slice(-4).join("\n"));
    for (const [n, a] of [["자산", assetPda(ID)], ["보고", reportPda(ID, P)], ["분배 기록", recordPda(ID, P)]]) {
      console.log(`${n} 계정 ${a.toBase58()}: ${(await conn.getAccountInfo(a)) ? "이미 있음" : "비어 있음"}`);
    }
    return;
  }

  const log = [];
  const fetchTx = (sig) => retry(() => conn.getTransaction(sig, { commitment: "confirmed", maxSupportedTransactionVersion: 0 }));
  async function step(label, build, signers, expect = null) {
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
      const logs = res.meta?.logMessages ?? [];
      const failed = !!res.meta?.err;
      const code = (logs.join("\n").match(/Error Code: (\w+)/) ?? [])[1] ?? (failed ? JSON.stringify(res.meta.err) : "");
      if (expect === null && failed) throw new Error(`${label}: 성공해야 하는데 실패 (${code})`);
      if (expect !== null && (!failed || !code.includes(expect))) throw new Error(`${label}: 기대한 거절 ${expect}, 실제 ${failed ? code : "성공"}`);
      p.done = { scene: "12 태양광 실적 분배", label, result: failed ? `거절 (${expect})` : "성공", sig };
      delete p.tries;
      save();
      console.log(`${label} → ${p.done.result}  ${sig.slice(0, 12)}…`);
    }
    log.push(p.done);
  }

  const amt = (Number(pay.usdc) / 1e6).toLocaleString("ko-KR", { maximumFractionDigits: 6 });
  await step("5호 자산 등록: 태양광 발전 실적 연동 몫", async () => [await addAsset()], [issuer]);
  await step("태양광 실적 보고 없이 분배 시도", async () => [await deposit(false)], [issuer], "ReportRequired");
  await step("보고 기관이 2026년 1월 발전 기록(31일치)의 해시 제출", async () => [await submit()], [reporter]);
  await step(`산식 금액 ${amt} USDC 분배 (보고 첨부)`, async () => [await deposit(true)], [issuer]);

  const issued = BigInt((await cfg()).issuedUnits.toString());
  const shares = {};
  for (const [n, k] of [["A", A], ["D", D]]) {
    const label = `${n}가 분배금 수령`;
    const fresh = !prog[label]?.done;
    let want = null, before = 0n, units = 0n;
    if (fresh) {
      const inv = await retry(() => program.account.investor.fetch(investorPda(k.publicKey)));
      const acc = BigInt((await cfg()).accPerUnit.toString());
      units = BigInt(inv.units.toString());
      want = BigInt(inv.pending.toString()) + (units * (acc - BigInt(inv.lastAcc.toString()))) / ACC_SCALE;
      before = await usdcOf(k.publicKey);
    }
    await step(label, async () => [await claimDist(k)], [k]);
    if (fresh) {
      const got = (await usdcOf(k.publicKey)) - before;
      if (got !== want) throw new Error(`${n}의 수령액 ${got}이 계산값 ${want}과 다름`);
      shares[n] = { units: units.toString(), got: got.toString(), solarShare: ((pay.usdc * units) / issued).toString() };
    }
  }

  const stamp = new Date().toISOString().replace(/[:.]/g, "-").slice(0, 19);
  const link = (sig) => `https://explorer.solana.com/tx/${sig}?cluster=devnet`;
  const out = [
    `# devnet 추가 실행 기록 ${stamp} (태양광 실적 분배)`, "",
    `- 프로그램: \`${PID.toBase58()}\``,
    `- 자산 ${ID}, 기간 ${P}, 보고 자료 \`${file}\` (SHA-256 \`${Buffer.from(hash).toString("hex")}\`)`,
    `- 분배액 산식: ${pay.kwh.toFixed(2)}kWh × ${SOLAR.priceKrwPerKwh}원/kWh − ${SOLAR.kw}kW × ${SOLAR.opexKrwPerKwYear.toLocaleString("ko-KR")}원/kW·년 ÷ 12 = ${Math.round(pay.revenue - pay.opex).toLocaleString("ko-KR")}원, ÷ ${SOLAR.krwPerUsd}원/달러 = ${amt} USDC (부채 상환 전 영업현금)`,
    `- 분배는 전체 발행 ${issued}단위에 나뉩니다. 수령액에는 이전 분배의 미수령분이 함께 들어 있습니다: ${Object.entries(shares).map(([n, s]) => `${n} ${s.units}단위 수령 ${Number(s.got) / 1e6} USDC 중 이번 몫 ${Number(s.solarShare) / 1e6}`).join(", ")}`, "",
    "| 장면 | 거래 | 결과 | 링크 |", "|---|---|---|---|",
    ...log.map((l) => `| ${l.scene} | ${l.label} | ${l.result} | [${l.sig.slice(0, 8)}](${link(l.sig)}) |`), "",
  ].join("\n");
  fs.writeFileSync(path.join(ROOT, "notes", `devnet-run-${stamp}-solar.md`), out);
  console.log(`\n이번 실행 ${log.length}건. 기록: notes/devnet-run-${stamp}-solar.md`);
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  main().catch((e) => { console.error("\n중단:", e?.message ?? e); process.exit(1); });
}
