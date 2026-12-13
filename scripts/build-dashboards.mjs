// 투자자·수탁기관 화면에 넣을 정적 자료를 devnet에서 읽어 만든다. 읽기만 하고 거래는 보내지 않는다.
//   node scripts/build-dashboards.mjs            devnet을 읽어 app/investor/data.js, app/custodian/data.js 를 다시 쓴다
//   RPC_URL=<주소> node scripts/build-dashboards.mjs
// 거래 원문을 매번 새로 읽는다(2~3분). 이력 합계가 계정 값과 다르면 파일을 쓰지 않고 멈춘다. 공통 파일(common.css, common.js)은 investor 쪽이 원본이고 custodian 으로 복사한다.
import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { PublicKey } from "@solana/web3.js";
import { SOLAR } from "./demo-solar.mjs";

const ROOT = path.join(path.dirname(fileURLToPath(import.meta.url)), "..");
const idl = JSON.parse(fs.readFileSync(path.join(ROOT, "idl/rail.json"), "utf8"));
const PID = new PublicKey(idl.address);
const RPCS = [process.env.RPC_URL ?? "https://api.devnet.solana.com", "https://solana-devnet.api.onfinality.io/public"];
const GAP = 350;
const TOK = "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA", T22 = "TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb", ATA = "ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL";
const WALLETS = {
  A: "G3hgTr95e8EKbaeiapBq7xaERUHmaq2n6MF858WAbxei",
  B: "4rEbw2qCF6jvrLuzWqP62dUM19tAHNEhEgnoUsUfV6Qi",
  C: "7M7tpPwu5vDTUUCWHHSQHejHEFSgvuJbKw2KJzAL9GDV",
  D: "8ojQsVPQFZu8NH7JgoZLeyJrZcQfiknJwT6idE2VYVT2",
};

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let calls = 0;
// ok: 결과가 믿을 만한지 보는 검사. 예비 RPC가 옛 거래를 null로 돌려주는 일이 있어, 빈 결과는 실패로 보고 다시 묻는다
async function rpc(method, params, ok = () => true) {
  let last;
  for (let round = 0; round < 6; round++) {
    for (const url of RPCS) {
      await sleep(round ? 1500 * round : GAP);
      try {
        calls++;
        const r = await fetch(url, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ jsonrpc: "2.0", id: 1, method, params }), signal: AbortSignal.timeout(20000) });
        if (!r.ok) { last = new Error(method + " HTTP " + r.status); continue; }
        const j = await r.json();
        if (j.error) { last = new Error(method + ": " + j.error.message); continue; }
        if (!ok(j.result)) { last = new Error(method + ": 빈 결과 " + JSON.stringify(params[0]).slice(0, 60)); continue; }
        return j.result;
      } catch (e) { last = e; }
    }
  }
  throw last;
}

const u32 = (n) => { const b = Buffer.alloc(4); b.writeUInt32LE(n); return b; };
const pda = (...seeds) => PublicKey.findProgramAddressSync(seeds.map((s) => (typeof s === "string" ? Buffer.from(s) : s)), PID)[0].toBase58();
const ata = (owner, mint, prog) => PublicKey.findProgramAddressSync([new PublicKey(owner).toBuffer(), new PublicKey(prog).toBuffer(), new PublicKey(mint).toBuffer()], new PublicKey(ATA))[0].toBase58();
const key = (b, o) => new PublicKey(b.subarray(o, o + 32)).toBase58();
const u64 = (b, o) => b.readBigUInt64LE(o).toString();
const u128 = (b, o) => (b.readBigUInt64LE(o) + (b.readBigUInt64LE(o + 8) << 64n)).toString();
// 없는 계정(null)은 한 번 더 물어 두 번 다 없을 때만 없다고 본다
const account = async (addr) => { let r; for (let i = 0; i < 2; i++) { r = await rpc("getAccountInfo", [addr, { encoding: "base64", commitment: "confirmed" }]); if (r.value) break; } return r.value ? Buffer.from(r.value.data[0], "base64") : null; };
const balance = async (addr) => { try { return (await rpc("getTokenAccountBalance", [addr, { commitment: "confirmed" }])).value.amount; } catch (e) { if (/could not find|Invalid param/.test(e.message)) return null; throw e; } };

// 이벤트·명령 해독표 (IDL에서)
const EVENTS = Object.fromEntries(idl.events.map((e) => [Buffer.from(e.discriminator).toString("hex"), { name: e.name, fields: idl.types.find((t) => t.name === e.name).type.fields }]));
const IXNAME = Object.fromEntries(idl.instructions.map((i) => [Buffer.from(i.discriminator).toString("hex"), i]));
function decodeEvent(b64) {
  const b = Buffer.from(b64, "base64");
  const ev = EVENTS[b.subarray(0, 8).toString("hex")];
  if (!ev) return null;
  let o = 8; const out = { name: ev.name };
  for (const f of ev.fields) {
    const t = f.type;
    if (t === "pubkey") { out[f.name] = key(b, o); o += 32; }
    else if (t === "u64" || t === "i64") { out[f.name] = u64(b, o); o += 8; }
    else if (t === "u128") { out[f.name] = u128(b, o); o += 16; }
    else if (t === "u32") { out[f.name] = b.readUInt32LE(o); o += 4; }
    else if (t === "u16") { out[f.name] = b.readUInt16LE(o); o += 2; }
    else if (t === "bool") { out[f.name] = b[o] === 1; o += 1; }
    else if (t.array) { out[f.name] = b.subarray(o, o + t.array[1]).toString("hex"); o += t.array[1]; }
    else throw new Error("모르는 이벤트 필드 형식 " + JSON.stringify(t));
  }
  return out;
}
// 이 프로그램이 실행 중일 때 나온 Program data 줄만 이벤트로 읽는다
function eventsOf(logs) {
  const stack = [], out = [];
  for (const l of logs ?? []) {
    let m;
    if ((m = l.match(/^Program (\w+) invoke \[\d+\]$/))) stack.push(m[1]);
    else if (/^Program \w+ (success|failed)/.test(l)) stack.pop();
    else if (l.startsWith("Program data: ") && stack[stack.length - 1] === PID.toBase58()) { const e = decodeEvent(l.slice(14)); if (e) out.push(e); }
  }
  return out;
}
const B58 = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
function b58decode(s) {
  let n = 0n; for (const c of s) n = n * 58n + BigInt(B58.indexOf(c));
  const out = []; while (n > 0n) { out.unshift(Number(n & 255n)); n >>= 8n; }
  for (const c of s) { if (c !== "1") break; out.unshift(0); }
  return Buffer.from(out);
}
// 거래 안에서 이 프로그램을 부른 명령(이름과 계정)
function ixsOf(tx) {
  const msg = tx.transaction.message;
  const keys = [...msg.accountKeys, ...(tx.meta.loadedAddresses?.writable ?? []), ...(tx.meta.loadedAddresses?.readonly ?? [])];
  const all = [...msg.instructions, ...(tx.meta.innerInstructions ?? []).flatMap((i) => i.instructions)];
  return all.filter((i) => keys[i.programIdIndex] === PID.toBase58()).map((i) => {
    const d = b58decode(i.data);
    const spec = IXNAME[d.subarray(0, 8).toString("hex")];
    return spec ? { name: spec.name, data: d, accounts: Object.fromEntries(spec.accounts.map((a, k) => [a.name, keys[i.accounts[k]]])) } : null;
  }).filter(Boolean);
}
const txCache = new Map();
async function getTx(sig) {
  if (!txCache.has(sig)) txCache.set(sig, await rpc("getTransaction", [sig, { encoding: "json", commitment: "confirmed", maxSupportedTransactionVersion: 0 }], (r) => !!r && !!r.meta));
  return txCache.get(sig);
}
const signatures = async (addr) => rpc("getSignaturesForAddress", [addr, { limit: 1000, commitment: "confirmed" }], (r) => Array.isArray(r) && r.length > 0);
const errorName = (logs) => { const j = (logs ?? []).join(" | "); const at = j.indexOf("Error Code: "); return at >= 0 ? j.slice(at + 12).split(".")[0].trim() : ""; };
const usesProgram = (tx) => (tx?.meta?.logMessages ?? []).some((l) => l.startsWith("Program " + PID.toBase58() + " invoke"));

console.log("devnet 읽는 중:", RPCS[0]);
const slot = await rpc("getSlot", [{ commitment: "confirmed" }]);
const builtAt = new Date().toISOString();

// ── 현재 상태 ─────────────────────────────────────────────
const configAddr = pda("config"), usdcVault = pda("usdc-vault"), distVault = pda("dist-vault");
const cb = await account(configAddr);
const config = {
  issuer: key(cb, 8), verifier: key(cb, 40), custodian: key(cb, 72), reporter: key(cb, 104), usdcMint: key(cb, 136), shareMint: key(cb, 168),
  unitPrice: u64(cb, 200), capUnits: u64(cb, 208), issuedUnits: u64(cb, 216), maxHolders: cb.readUInt32LE(224), maxUnitsPerHolder: u64(cb, 228), holderCount: cb.readUInt32LE(236),
  accPerUnit: u128(cb, 240), currentRound: cb.readUInt32LE(256), roundOpen: cb[260] === 1, proceedsAvailable: u64(cb, 261), assetCount: cb.readUInt32LE(269),
};
const vaults = { usdc: await balance(usdcVault), dist: await balance(distVault) };
const supply = (await rpc("getTokenSupply", [config.shareMint, { commitment: "confirmed" }])).value.amount;

const invRaw = await rpc("getProgramAccounts", [PID.toBase58(), { encoding: "base64", commitment: "confirmed", filters: [{ dataSize: 84 }] }], (r) => r.length > 0);
const parseInvestor = (b) => ({ owner: key(b, 8), jurisdiction: b.readUInt16LE(40), eligible: b[42] === 1, units: u64(b, 43), lastAcc: u128(b, 51), pending: u64(b, 67), claimed: u64(b, 75) });
const investors = invRaw.map((r) => ({ account: r.pubkey, ...parseInvestor(Buffer.from(r.account.data[0], "base64")) })).filter((i) => pda("investor", new PublicKey(i.owner).toBuffer()) === i.account);

const offerings = [];
for (let r = 1; r <= config.currentRound; r++) {
  const addr = pda("offering", u32(r)), b = await account(addr);
  if (b) offerings.push({ round: r, account: addr, target: u64(b, 12), deadline: Number(b.readBigInt64LE(20)), raised: u64(b, 28), status: b[36], closedAt: Number(b.readBigInt64LE(37)) });
}
const assets = [];
for (let id = 1; id <= config.assetCount; id++) {
  const addr = pda("asset", u32(id)), b = await account(addr);
  const len = b.readUInt32LE(12);
  assets.push({ id, account: addr, name: b.subarray(16, 16 + len).toString("utf8"), kind: b[16 + len], addedAt: Number(b.readBigInt64LE(17 + len)) });
}
const recRaw = await rpc("getProgramAccounts", [PID.toBase58(), { encoding: "base64", commitment: "confirmed", filters: [{ dataSize: 26 }] }], (r) => r.length > 0);
const dists = recRaw.map((r) => { const b = Buffer.from(r.account.data[0], "base64"); return { account: r.pubkey, asset: b.readUInt32LE(8), period: b.readUInt32LE(12), amount: u64(b, 16), reported: b[24] === 1 }; })
  .filter((d) => pda("dist", u32(d.asset), u32(d.period)) === d.account);
const repRaw = await rpc("getProgramAccounts", [PID.toBase58(), { encoding: "base64", commitment: "confirmed", filters: [{ dataSize: 57 }] }], (r) => r.length > 0);
const reports = repRaw.map((r) => { const b = Buffer.from(r.account.data[0], "base64"); return { account: r.pubkey, asset: b.readUInt32LE(8), period: b.readUInt32LE(12), hash: b.subarray(16, 48).toString("hex"), submittedAt: Number(b.readBigInt64LE(48)) }; })
  .filter((d) => pda("report", u32(d.asset), u32(d.period)) === d.account);

// ── 분배 거래(시각·서명·단위당 금액): 분배 금고의 거래에서 Distributed 이벤트 ──────────
const distSigs = (await signatures(distVault)).filter((s) => !s.err);
const distEvents = [];
for (const s of distSigs) {
  const tx = await getTx(s.signature);
  if (!tx || tx.meta.err || !usesProgram(tx)) continue;
  for (const e of eventsOf(tx.meta.logMessages)) if (e.name === "Distributed") distEvents.push({ ...e, sig: s.signature, time: tx.blockTime, slot: tx.slot });
}
distEvents.sort((a, b) => a.slot - b.slot);
let prevAcc = 0n;
for (const e of distEvents) {
  const d = dists.find((x) => x.asset === e.asset_id && x.period === e.period);
  if (!d) throw new Error("분배 이벤트에 맞는 기록 계정이 없음 " + e.asset_id + "/" + e.period);
  if (d.amount !== e.amount_usdc) throw new Error("분배 이벤트 금액과 기록 계정 금액이 다름 " + e.asset_id + "/" + e.period);
  Object.assign(d, { sig: e.sig, time: e.time, accAfter: e.acc_per_unit, accDelta: (BigInt(e.acc_per_unit) - prevAcc).toString() });
  prevAcc = BigInt(e.acc_per_unit);
}
for (const d of dists) if (!d.sig) throw new Error("분배 거래를 찾지 못함 " + d.asset + "/" + d.period);
if (prevAcc.toString() !== config.accPerUnit) throw new Error("분배 이벤트의 마지막 지수가 Config와 다름");
dists.sort((a, b) => a.time - b.time);
for (const d of dists) { const r = reports.find((x) => x.asset === d.asset && x.period === d.period); d.report = d.reported && r ? { account: r.account, hash: r.hash, submittedAt: r.submittedAt } : null; }

// ── 투자자별 이력: 지갑 주소와 Investor 주소의 거래를 합친다. 실패 거래와 다른 프로그램 거래는 버린다 ──
async function historyOf(wallet) {
  const inv = pda("investor", new PublicKey(wallet).toBuffer());
  const sigs = new Map();
  for (const addr of [wallet, inv]) for (const s of await signatures(addr)) sigs.set(s.signature, s);
  const rows = [];
  for (const s of sigs.values()) {
    if (s.err) continue;
    const tx = await getTx(s.signature);
    if (!tx || tx.meta.err || !usesProgram(tx)) continue;
    const add = (type, o) => rows.push({ type, sig: s.signature, time: tx.blockTime, slot: tx.slot, ...o });
    for (const e of eventsOf(tx.meta.logMessages)) {
      if (e.name === "InvestorApproved" && e.owner === wallet) add("approve", { jurisdiction: e.jurisdiction });
      else if (e.name === "Subscribed" && e.owner === wallet) add("subscribe", { round: e.round, usdc: e.amount_usdc });
      else if (e.name === "Refunded" && e.owner === wallet) add("refund", { round: e.round, usdc: e.amount_usdc, self: e.caller === wallet, caller: e.caller });
      else if (e.name === "UnitsClaimed" && e.owner === wallet) add("units", { round: e.round, units: e.units });
      else if (e.name === "DistributionClaimed" && e.owner === wallet) add("payout", { usdc: e.amount_usdc });
      else if (e.name === "UnitsTransferred" && e.from === wallet) add("send", { units: e.units, other: e.to });
      else if (e.name === "UnitsTransferred" && e.to === wallet) add("receive", { units: e.units, other: e.from });
      else if (e.name === "UnitsPledged" && e.owner === wallet) add("pledge", { units: e.units, other: e.lender, usdc: e.lent_usdc, repay: e.repay_usdc, due: Number(e.due) });
      else if (e.name === "UnitsPledged" && e.lender === wallet) add("lend", { units: e.units, other: e.owner, usdc: e.lent_usdc, repay: e.repay_usdc, due: Number(e.due) });
      else if (e.name === "PledgeEnded" && (e.owner === wallet || e.lender === wallet)) add(e.foreclosed ? "foreclosed" : BigInt(e.repaid_usdc) > 0n ? "repaid" : "released", { units: e.units, other: e.owner === wallet ? e.lender : e.owner, usdc: e.repaid_usdc, asOwner: e.owner === wallet });
    }
    // 자격 취소는 이벤트가 없어 명령과 계정으로 찾는다
    for (const ix of ixsOf(tx)) if (ix.name === "revoke_investor" && ix.accounts.investor === inv) add("revoke", {});
  }
  rows.sort((a, b) => b.slot - a.slot);
  return rows;
}

const wallets = {};
for (const [name, wallet] of Object.entries(WALLETS)) {
  const inv = pda("investor", new PublicKey(wallet).toBuffer());
  const state = investors.find((i) => i.account === inv);
  if (!state) throw new Error("Investor 계정 없음: " + name);
  const usdcAta = ata(wallet, config.usdcMint, TOK), shareAta = ata(wallet, config.shareMint, T22), pledge = pda("pledge", new PublicKey(wallet).toBuffer());
  const subs = [];
  for (let r = 1; r <= config.currentRound; r++) {
    const addr = pda("sub", u32(r), new PublicKey(wallet).toBuffer()), b = await account(addr);
    if (b) subs.push({ round: r, account: addr, amount: u64(b, 44), settled: b[52] === 1 });
  }
  const history = await historyOf(wallet);
  wallets[name] = { wallet, investor: inv, usdcAta, shareAta, pledge, state, usdc: await balance(usdcAta), shares: await balance(shareAta), pledgeOpen: !!(await account(pledge)), subs, history };
  const paid = history.filter((h) => h.type === "payout").reduce((t, h) => t + BigInt(h.usdc), 0n);
  if (paid.toString() !== state.claimed) throw new Error("지갑 " + name + ": 수령 이력 합 " + paid + " 이 계정의 수령 누계 " + state.claimed + " 와 다름(거래가 빠졌음)");
  console.log("지갑", name, "이력", history.length, "건, 수령 합이 계정 값과 같음");
}

// ── 수탁기관 한도 서명 이력과 거절된 시도 ───────────────────────────
const attest = { signed: [], rejected: [] };
const seen = new Set();
const custSigs = await signatures(config.custodian);
const cfgFailed = (await signatures(configAddr)).filter((s) => s.err);
for (const s of [...custSigs, ...cfgFailed]) {
  if (seen.has(s.signature)) continue; seen.add(s.signature);
  const tx = await getTx(s.signature);
  if (!tx || !usesProgram(tx)) continue; // 옛 프로그램 주소 때 거래는 여기서 걸러진다
  const ix = ixsOf(tx).find((i) => i.name === "attest_holdings");
  if (!ix) continue;
  const asked = ix.data.readBigUInt64LE(8).toString();
  if (tx.meta.err) attest.rejected.push({ sig: s.signature, time: tx.blockTime, slot: tx.slot, signer: ix.accounts.custodian, asked, reason: errorName(tx.meta.logMessages) });
  else for (const e of eventsOf(tx.meta.logMessages)) if (e.name === "HoldingsAttested") attest.signed.push({ sig: s.signature, time: tx.blockTime, slot: tx.slot, signer: e.custodian, cap: e.cap_units, issued: e.issued_units });
}
attest.signed.sort((a, b) => a.slot - b.slot); attest.rejected.sort((a, b) => a.slot - b.slot);

// ── 분배 근거 대조 재료(2026년 1월 태양광 발전 기록) ─────────────────
const csv = fs.readFileSync(path.join(ROOT, SOLAR.file));
const check = {
  asset: SOLAR.asset, period: SOLAR.period, file: SOLAR.file, b64: csv.toString("base64"), bytes: csv.length,
  report: pda("report", u32(SOLAR.asset), u32(SOLAR.period)), record: pda("dist", u32(SOLAR.asset), u32(SOLAR.period)),
  priceKrwPerKwh: SOLAR.priceKrwPerKwh, kw: SOLAR.kw, opexKrwPerKwYear: SOLAR.opexKrwPerKwYear, krwPerUsd: SOLAR.krwPerUsd,
  fileShaAtBuild: crypto.createHash("sha256").update(csv).digest("hex"),
};

const ix = Object.fromEntries(["claim_distribution", "attest_holdings"].map((n) => { const i = idl.instructions.find((x) => x.name === n); return [n, { disc: i.discriminator, accounts: i.accounts.map((a) => ({ name: a.name, w: !!a.writable, s: !!a.signer })) }]; }));
const evDisc = Object.fromEntries(idl.events.filter((e) => ["DistributionClaimed", "HoldingsAttested"].includes(e.name)).map((e) => [e.name, e.discriminator]));
const base = { builtAt, slot, program: PID.toBase58(), configAddr, usdcVault, distVault, config, vaults, supply, ix, evDisc };

const write = (dir, name, obj) => {
  const file = path.join(ROOT, "app", dir, name);
  fs.mkdirSync(path.dirname(file), { recursive: true });
  const body = "// scripts/build-dashboards.mjs 가 만든 파일. devnet " + builtAt + " (슬롯 " + slot + ") 기준. 손으로 고치지 않는다.\nwindow.RAIL = " + JSON.stringify(obj) + ";\n";
  fs.writeFileSync(file, body);
  console.log("app/" + dir + "/" + name, body.length, "bytes");
};
write("investor", "data.js", { ...base, wallets, dists, assets, offerings, check });
write("custodian", "data.js", { ...base, investors, offerings, attest, labels: Object.fromEntries(Object.entries(WALLETS).map(([k, v]) => [v, k])) });
for (const f of ["common.css", "common.js"]) {
  const src = path.join(ROOT, "app/investor", f);
  if (fs.existsSync(src)) fs.copyFileSync(src, path.join(ROOT, "app/custodian", f));
}
console.log("RPC 호출", calls, "회, 거래 원문", txCache.size, "건");
