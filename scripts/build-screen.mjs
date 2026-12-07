import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { PublicKey } from "@solana/web3.js";

const JOSA = { "발행인": ["SPC 운용사", { "이": "가", "은": "는", "을": "를", "과": "와" }], "수탁사": ["SPC 수탁기관", { "가": "이", "는": "은", "를": "을", "와": "과" }] };
const relabel = (s) => Object.entries(JOSA).reduce((acc, [from, [to, map]]) => acc.replace(new RegExp(from + "([" + Object.keys(map).join("") + "])(?=[\\s,.)]|$)", "g"), (_, j) => to + map[j]).replaceAll(from, to), s);
const ROOT = path.join(path.dirname(fileURLToPath(import.meta.url)), "..");
const run = JSON.parse(fs.readFileSync(path.join(ROOT, "notes/devnet-run-latest.json"), "utf8"));
const PID = new PublicKey(run.program);
const pda = (seed) => PublicKey.findProgramAddressSync([Buffer.from(seed)], PID)[0].toBase58();
const data = {
  program: run.program,
  config: pda("config"),
  usdcVault: pda("usdc-vault"),
  distVault: pda("dist-vault"),
  // 화면 표시는 11/25 구조 용어로(기록 원본 라벨은 그대로 둔다)
  log: run.log.filter((l) => l.scene !== "준비").map((l) => ({ ...l, label: relabel(l.label) })),
  got: run.got,
  wallets: run.wallets,
};
const idl = JSON.parse(fs.readFileSync(path.join(ROOT, "idl/rail.json"), "utf8"));
const snap = JSON.parse(fs.readFileSync(path.join(ROOT, "notes/devnet-state-snapshot.json"), "utf8"));
const IX = Object.fromEntries(["approve_investor", "attest_holdings", "transfer_units", "withdraw_proceeds"].map((n) => {
  const i = idl.instructions.find((x) => x.name === n);
  return [n, { disc: i.discriminator, accounts: i.accounts.map((a) => ({ name: a.name, w: !!a.writable, s: !!a.signer })) }];
}));
const CSV = "data/emsa_thetis-mrv_2025_v96_korean-operators.csv";
const u32 = (n) => { const b = Buffer.alloc(4); b.writeUInt32LE(n); return b; };
const pda2 = (seed, a, b) => PublicKey.findProgramAddressSync([Buffer.from(seed), u32(a), u32(b)], PID)[0].toBase58();
const check = { file: CSV, b64: fs.readFileSync(path.join(ROOT, CSV)).toString("base64"), report: pda2("report", 4, 2025), record: pda2("dist", 4, 202512), rate: 0.02 };
const find = (label) => (run.log.find((l) => l.label.includes(label)) ?? {}).sig ?? "";
const flow = {
  subscribe: find("A가 20만 USDC 청약"),
  attest: find("수탁사가 발행 한도를"),
  claim: find("A가 200단위 수령"),
  withdraw: find("발행인이 발행된 몫"),
  deposit: find("설비 리스 분배"),
  payout: find("A가 분배금 수령"),
};

const VENDOR = { file: "vendor/solana-web3-1.95.3.iife.min.js", sha256: "99f1431018f5c8bf2f6e551f10ff47d9e6e9d980e08c1f296f173ceb80e8cd5f" };
const vendorSha = crypto.createHash("sha256").update(fs.readFileSync(path.join(ROOT, "app", VENDOR.file))).digest("hex");
if (vendorSha !== VENDOR.sha256) throw new Error("app/" + VENDOR.file + " sha256 " + vendorSha + " != " + VENDOR.sha256);

const html = `<!doctype html>
<html lang="ko">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>부산 RWA: 인프라 펀드 토큰화</title>
<style>
:root { --bg:#f6f4ef; --card:#fffdf8; --ink:#1c1f24; --sub:#5d6470; --line:#ddd7ca; --ok:#1f7a4d; --okbg:#e4f3ea; --no:#b3372f; --nobg:#fbe9e6; --accent:#0d4f6e; --chain:#eaf2f6; }
@media (prefers-color-scheme: dark) { :root { --bg:#14171b; --card:#1c2026; --ink:#e9e6df; --sub:#9aa3b0; --line:#2e343d; --ok:#6fcf97; --okbg:#173325; --no:#f08a80; --nobg:#3a1c19; --accent:#7cc4e6; --chain:#18262e; } }
* { box-sizing: border-box; min-width: 0; }
.try { display: flex; flex-wrap: wrap; gap: 8px; margin: 10px 0 26px; }
.try button { font: inherit; font-size: 14px; padding: 9px 13px; border-radius: 8px; border: 1px solid rgba(128,128,128,.55); background: rgba(128,128,128,.12); color: inherit; cursor: pointer; }
.try button:hover { border-color: #6fb7e6; }
.try .mine { display: flex; gap: 8px; flex: 1 1 100%; }
.try input { flex: 1; font: 13px ui-monospace, Menlo, monospace; padding: 9px 11px; border-radius: 8px; border: 1px solid rgba(128,128,128,.55); background: transparent; color: inherit; }
.try #try-out, .try #chk-out { flex: 1 1 100%; border: 1px solid rgba(128,128,128,.4); border-radius: 8px; }
.try pre { flex: 1 1 100%; margin: 0; font: 12px ui-monospace, Menlo, monospace; white-space: pre-wrap; word-break: break-all; opacity: .7; }
html { overflow-x: hidden; }
body { word-break:keep-all; overflow-wrap:anywhere; margin:0; background:var(--bg); color:var(--ink); font:16px/1.6 -apple-system, "Apple SD Gothic Neo", "Pretendard", "Noto Sans KR", sans-serif; }
main { max-width:1040px; margin:0 auto; padding:32px 16px 64px; }
a { color:var(--accent); }
.tag { font-size:13px; color:var(--sub); letter-spacing:.02em; }
h1 { font-size:clamp(22px, 3.4vw, 32px); line-height:1.35; margin:8px 0 12px; text-wrap:balance; }
.subt { color:var(--accent); font-weight:600; margin:-4px 0 12px; }
.lede { color:var(--sub); margin:0 0 24px; max-width:60ch; }
h2 { font-size:18px; margin:40px 0 4px; }
.note { color:var(--sub); font-size:14px; margin:0 0 14px; }
.warn { font-size:14px; margin:0; padding:10px 14px; border:1px solid var(--line); border-left:3px solid var(--no); border-radius:6px; background:var(--card); }
.nums { display:grid; grid-template-columns:repeat(4, 1fr); gap:12px; }
.num { background:var(--card); border:1px solid var(--line); border-radius:10px; padding:14px 16px; }
.num b { display:block; font-size:26px; font-variant-numeric:tabular-nums; line-height:1.2; }
.num span { font-size:13px; color:var(--sub); }
.flow { display:grid; grid-template-columns:repeat(5, 1fr); gap:10px; align-items:stretch; }
.box { background:var(--card); border:1px solid var(--line); border-radius:10px; padding:14px; position:relative; }
.box.chain { background:var(--chain); border-color:var(--accent); }
.box h3 { margin:0 0 4px; font-size:15px; }
.box p { margin:0; font-size:13px; color:var(--sub); }
.box .where { font-size:12px; font-weight:600; color:var(--accent); margin-bottom:6px; display:block; }
.steps { display:grid; grid-template-columns:1fr 1fr; gap:12px; margin-top:12px; }
.steps ol { margin:0; padding:14px 14px 14px 34px; background:var(--card); border:1px solid var(--line); border-radius:10px; font-size:14px; }
.steps li { margin:2px 0; }
.steps .off { color:var(--sub); }
.steps strong { display:block; margin:-2px 0 6px -20px; font-size:13px; color:var(--sub); font-weight:600; }
.scene { background:var(--card); border:1px solid var(--line); border-radius:10px; margin:10px 0; overflow:hidden; }
.scene h3 { margin:0; padding:10px 14px; font-size:15px; border-bottom:1px solid var(--line); display:flex; justify-content:space-between; gap:8px; }
.scene h3 small { font-weight:400; color:var(--sub); }
.row { display:grid; grid-template-columns:1fr auto auto; gap:10px; padding:7px 14px; font-size:14px; align-items:center; border-top:1px solid var(--line); }
.row:first-of-type { border-top:0; }
.pill { font-size:12px; padding:2px 8px; border-radius:999px; white-space:nowrap; }
.pill.ok { background:var(--okbg); color:var(--ok); }
.pill.no { background:var(--nobg); color:var(--no); }
.row a { font:12px ui-monospace, Menlo, monospace; white-space:nowrap; }
footer { margin-top:36px; font-size:13px; color:var(--sub); border-top:1px solid var(--line); padding-top:14px; }
footer code { font-size:12px; word-break:break-all; }
@media (max-width:760px) { .nums { grid-template-columns:1fr 1fr; } .flow { grid-template-columns:1fr; } .steps { grid-template-columns:1fr; } .row { grid-template-columns:1fr auto; } .row a { grid-column:1 / -1; } }
</style>
</head>
<body>
<main>
  <div class="tag">솔라나 devnet에서 시험 거래로 돌린 시범 · 시험용 USDC</div>
  <h1>부산 RWA: 인프라 펀드 토큰화</h1>
  <p class="subt">RWA 첫 자산은 선박 환경 설비 리스채권, 다음은 부산항 인프라</p>
  <p class="lede">부산의 실물자산(RWA)을 담은 펀드에 해외 투자자가 토큰으로 투자하게 하는 서비스입니다. 토큰은 역외 SPC가 발행하고, SPC 수탁기관이 서명한 한도까지만 나옵니다. 실적 연동 자산의 분배는 보고 자료의 해시가 체인에 올라가야 실행되고, 누구나 자료 파일을 체인의 값과 대조할 수 있습니다. 그 밖에 이 프로그램은 자격을 확인받은 지갑만 청약하게 하고, 목표에 못 미치면 전액 돌려주고, 승인된 지갑으로만 옮기게 합니다. <span id="lede-live">아래 숫자는 지금 체인에서 읽은 값입니다.</span></p>

  <section class="nums" aria-label="현재 상태">
    <div class="num"><b id="n-issued">–</b><span>발행량 / SPC 수탁 서명 한도 (단위)</span></div>
    <div class="num"><b id="n-holders">–</b><span>보유자 수 / 상한</span></div>
    <div class="num"><b id="n-rounds">–</b><span>청약 회차</span></div>
    <div class="num"><b id="n-assets">–</b><span>등록된 자산</span></div>
  </section>
  <p class="note" id="live">체인에서 읽는 중입니다.</p>
  <p class="warn">시범입니다. 실제 펀드와 실제 투자자는 없고, SPC 운용사(발행인)·자격 확인·SPC 수탁·보고의 역할 키 넷과 프로그램 업그레이드 권한은 모두 시범 운영자가 갖고 있습니다. 아래의 투자자 A, B, C, D와 시험 지갑 98개도 이 시범이 만든 지갑입니다. <span id="runs">위 숫자는 아래 열한 장면을 돌린 결과입니다.</span></p>

  <h2>돈이 지나가는 길</h2>
  <p class="note">색이 있는 칸이 이 프로그램이 맡는 구간입니다. 나머지는 설계이고 체인 밖에서 일어납니다.</p>
  <section class="flow">
    <div class="box"><span class="where">해외</span><h3>투자자</h3><p>토큰화 파트너(자격 확인)가 승인한 지갑. 한국 거주자는 승인되지 않습니다.</p></div>
    <div class="box chain"><span class="where">싱가포르 · 솔라나</span><h3>역외 SPC의 토큰</h3><p>VCC 하위펀드(설계). 청약 금고, 한도 안 발행, 승인된 이전, 분배는 이 프로그램이 맡습니다.</p></div>
    <div class="box"><span class="where">한국</span><h3>증권사</h3><p>SPC가 보낸 달러를 원화로 바꾸고 국내 펀드를 SPC에 팝니다.</p></div>
    <div class="box"><span class="where">한국</span><h3>운용사</h3><p>부산 설비 펀드를 운용합니다. 전문투자자 전용 사모펀드.</p></div>
    <div class="box"><span class="where">부산</span><h3>선박 설비</h3><p>설계상 첫 편입 자산. 부산 실증에서 거론된 선박 환경 설비 한 건(가정, 설치비 약 20억 원으로 보도)의 리스료.</p></div>
  </section>
  <section class="steps">
    <ol><strong>들어올 때</strong>
      <li>역외 SPC에 청약(시범은 USDC), 돈은 금고에 <a data-f="subscribe">거래</a></li>
      <li>SPC 수탁기관이 발행 한도에 서명 <a data-f="attest">거래</a></li>
      <li>투자자가 토큰 수령 <a data-f="claim">거래</a></li>
      <li>SPC 운용사는 발행된 몫만 인출 <a data-f="withdraw">거래</a></li>
      <li class="off">증권사에서 원화로 바꿔 국내 펀드 지분 매입 (체인 밖)</li>
    </ol>
    <ol><strong>나갈 때</strong>
      <li class="off">리스료가 국내 펀드로 (체인 밖)</li>
      <li class="off">결산 분배와 원천징수, 증권사에서 달러로 바꿔 SPC로 (체인 밖)</li>
      <li>SPC 운용사가 분배금을 금고에 넣음 <a data-f="deposit">거래</a></li>
      <li>보유량대로 수령(시범은 USDC) <a data-f="payout">거래</a></li>
    </ol>
  </section>

  <h2>실물 자료와 대조하기</h2>
  <p class="note">시범의 실적 연동 자산은 유럽 공개 배출 보고서에서 뽑은 한국 선사 선박 120척의 운항 자료를 씁니다(펀드 자산 아님). 버튼을 누르면 이 화면에 담긴 자료 파일의 해시를 브라우저가 계산해 체인에 고정된 값과 견주고, 해상 시간으로 계산한 분배액을 체인의 분배 기록과 견줍니다. <a href="../${check.file}">자료 파일</a></p>
  <section class="try">
    <button id="chk">선박 자료를 체인의 값과 대조해 본다</button>
    <div id="chk-out" class="row"><span>아직 누르지 않았습니다.</span></div>
    <pre id="chk-log"></pre>
  </section>

  <h2>직접 눌러 보기</h2>
  <p class="note">버튼을 누르면 지금 devnet에 올라가 있는 프로그램에 거래를 모의 실행합니다. 지갑도 수수료도 필요 없고 체인의 상태는 바뀌지 않습니다. 결과와 사유는 프로그램이 돌려준 그대로입니다.</p>
  <section class="try">
    <button data-try="kr">한국 거주 지갑을 승인해 본다</button>
    <button data-try="take">SPC 운용사가 금고에서 1 USDC를 꺼내 본다</button>
    <button data-try="attest">SPC 운용사가 발행 한도를 직접 올려 본다</button>
    <button data-try="limit">1인 상한이 찬 B에게 1단위를 보내 본다</button>
    <button data-try="ok">승인된 A가 승인된 D에게 1단위를 보내 본다</button>
    <div class="mine"><input id="mine" placeholder="솔라나 지갑 주소를 붙여 넣으세요" spellcheck="false"><button data-try="mine">이 주소로 1단위를 보내 본다</button></div>
    <div id="try-out" class="row"><span>아직 누르지 않았습니다.</span></div>
    <pre id="try-log"></pre>
  </section>

  <h2>열한 장면</h2>
  <p class="note">거절되어야 하는 거래도 체인에 실패로 남겼습니다. 링크를 누르면 탐색기에서 사유를 볼 수 있습니다.</p>
  <div id="scenes"></div>

  <footer>
    프로그램 <code id="pid"></code><br>
    청약 금고 <span id="v-usdc">–</span> · 분배 금고 <span id="v-dist">–</span> 시험용 USDC. 분배 금고에 남은 금액은 보유자가 아직 찾아가지 않은 분배금입니다.<br>
    USDC는 이 시범을 위해 만든 devnet 토큰입니다. 실제 펀드나 실제 투자자는 없습니다.
  </footer>
</main>
<script src="${VENDOR.file}"></script>
<script>
const IX = ${JSON.stringify(IX)};
const DATA = ${JSON.stringify(data)};
const FLOW = ${JSON.stringify(flow)};
const CHECK = ${JSON.stringify(check)};
const SNAP = ${JSON.stringify(snap)};
const tx = (sig) => "https://explorer.solana.com/tx/" + sig + "?cluster=devnet";
document.getElementById("pid").textContent = DATA.program;
document.querySelectorAll("a[data-f]").forEach((a) => { const s = FLOW[a.dataset.f]; if (s) { a.href = tx(s); a.target = "_blank"; a.rel = "noopener"; } else a.remove(); });

const reasons = { BlockedJurisdiction: "승인할 수 없는 거주지", NotVerifier: "자격 확인 기관이 아님", AccountNotInitialized: "승인 기록이 없는 지갑", ExceedsProceeds: "꺼낼 수 있는 돈이 없음", HolderLimitExceeded: "1인 보유 상한 초과", Oversubscribed: "목표 초과", CapExceeded: "SPC 수탁 서명 한도 초과", NotCustodian: "SPC 수탁기관이 아님", frozen: "동결된 계좌", ReportRequired: "실적 보고 없음", "already in use": "이미 분배한 기간", NotEligible: "자격이 취소된 지갑", ConstraintTokenOwner: "청약자의 계좌가 아님", RefundNotAllowed: "본인만 환불 가능", TooManyHolders: "보유자 수 상한 도달", CapBelowIssued: "이미 발행된 양보다 낮은 한도", insufficient: "대금 부족", NotReporter: "보고 기관이 아님", UnitsPledged: "담보로 잡힌 단위", PledgeNotDue: "기한 전", NotLender: "대주가 아님" };
const titles = { "1 자격": "자격을 확인받은 지갑만 들어옵니다", "2 무산 회차": "목표에 못 미치면 전액 돌아갑니다", "3 성사 회차": "SPC 수탁기관이 서명한 한도 안에서만 발행됩니다", "4 이전": "승인된 지갑으로만 옮겨집니다", "5 분배": "보유량대로 분배됩니다", "6 자격 취소": "자격이 취소된 지갑으로는 옮길 수 없고, 그 지갑이 넘기고 나갈 수는 있습니다", "7 자산 추가 편입": "자산을 더 담으면 SPC 수탁기관이 한도를 올린 만큼만 더 발행됩니다", "8 보유자 상한": "보유자가 100명이 되면 101번째는 들어오지 못합니다", "9 동시 교환": "토큰과 대금이 한 거래로 맞바뀌고, 한쪽이 안 되면 둘 다 무효입니다", "10 선박 실적 보고": "실적에 연동하는 몫은 선박 보고 자료가 체인에 고정된 뒤에만 분배됩니다", "11 담보": "6년 만기 동안 환매가 없어, 토큰을 팔지 않고 맡긴 채 달러를 빌립니다" };
const root = document.getElementById("scenes");
for (const key of Object.keys(titles)) {
  const rows = DATA.log.filter((l) => l.scene === key);
  if (!rows.length) continue;
  const no = rows.filter((r) => r.result !== "성공").length;
  const el = document.createElement("section");
  el.className = "scene";
  const h = document.createElement("h3");
  h.append(key.split(" ")[0] + ". " + titles[key]);
  const small = document.createElement("small");
  small.textContent = "성공 " + (rows.length - no) + " · 거절 " + no;
  h.append(small);
  el.append(h);
  const shown = [];
  for (const r of rows) {
    const prev = shown[shown.length - 1];
    if (r.group && prev && prev.group === r.group) { prev.n++; continue; }
    shown.push({ ...r, n: 1 });
  }
  for (const r of shown) {
    const row = document.createElement("div");
    row.className = "row";
    const label = document.createElement("span");
    const plain = (t) => t.replace(/투자자 (\\d\\d)/g, "시험 지갑 $1").replace("새 투자자의", "시험 지갑의").replace("101번째 투자자가", "101번째 지갑이").replace("101번째 투자자에게", "101번째 지갑으로").replace("101번째 투자자", "101번째 지갑").replace("새 투자자 D", "D");
    label.textContent = plain(r.n > 1 ? r.group + " (같은 거래 " + r.n + "건, 링크는 첫 건)" : r.label);
    const pill = document.createElement("span");
    pill.className = "pill " + (r.result === "성공" ? "ok" : "no");
    const code = r.result.startsWith("거절") ? r.result.slice(r.result.indexOf("(") + 1, -1) : "";
    pill.textContent = code ? "거절 · " + (reasons[code] ?? code) : r.result;
    if (code) pill.title = code;
    const a = document.createElement("a");
    a.href = tx(r.sig); a.target = "_blank"; a.rel = "noopener"; a.textContent = r.sig.slice(0, 8) + "…";
    row.append(label, pill, a);
    el.append(row);
  }
  root.append(el);
}

let KEYS = null, READY = null;
const NO_LIB = "모의 실행에 쓰는 라이브러리 파일을 불러오지 못했습니다. index.html 옆에 vendor 폴더가 함께 있는지 확인해 주세요.";
const TOK = "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA", T22 = "TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb", ATA = "ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL", SYS = "11111111111111111111111111111111";
let trySeq = 0;
async function tryIt(kind) {
  const my = ++trySeq, latest = () => my === trySeq;
  const out = document.getElementById("try-out"), logEl = document.getElementById("try-log");
  const show = (text, cls, code) => { if (!latest()) return; out.innerHTML = ""; const s = document.createElement("span"); s.textContent = text; const p = document.createElement("span"); p.className = "pill " + cls; p.textContent = code; out.append(s, p); };
  logEl.textContent = "";
  const W = window.solanaWeb3;
  if (!W) return show(NO_LIB, "no", "파일 없음");
  let mineTo = null;
  if (kind === "mine") { try { mineTo = new W.PublicKey(document.getElementById("mine").value.trim()); } catch (e) { return show("지갑 주소를 읽지 못했습니다. 솔라나 주소를 그대로 붙여 넣어 주세요.", "no", "주소 오류"); } }
  if (!KEYS) { show("체인을 읽는 중입니다. 잠시 기다리면 실행합니다.", "", "읽는 중"); await READY; }
  if (!KEYS) { READY = readChain(); await READY; }
  if (!KEYS) return show("devnet에 연결하지 못해 모의 실행을 할 수 없습니다. 잠시 뒤에 다시 눌러 주세요.", "no", "연결 안 됨");
  const K = Object.fromEntries(Object.entries(KEYS).map(([k, v]) => [k, new W.PublicKey(v)]));
  const pk = (s) => new W.PublicKey(s), PIDK = pk(DATA.program), enc = (s) => new TextEncoder().encode(s);
  const pdaOf = (...seeds) => W.PublicKey.findProgramAddressSync(seeds, PIDK)[0];
  const ataOf = (owner, mint, prog) => W.PublicKey.findProgramAddressSync([owner.toBytes(), pk(prog).toBytes(), mint.toBytes()], pk(ATA))[0];
  const inv = (w) => pdaOf(enc("investor"), w.toBytes());
  const num = (n, size) => { const u = new Uint8Array(size); let v = BigInt(n); for (let i = 0; i < size; i++) { u[i] = Number(v & 255n); v >>= 8n; } return u; };
  const config = pk(DATA.config), A = pk(DATA.wallets.A), B = pk(DATA.wallets.B), D = pk(DATA.wallets.D);
  let name, args, acc, payer, title;
  const transferTo = (to) => { name = "transfer_units"; args = num(1, 8); payer = A; acc = { owner: A, config, from_investor: inv(A), to_owner: to, to_investor: inv(to), share_mint: K.shares, from_shares: ataOf(A, K.shares, T22), to_shares: ataOf(to, K.shares, T22), from_pledge: pdaOf(enc("pledge"), A.toBytes()), from_lending: pdaOf(enc("lending"), A.toBytes()), token_2022_program: pk(T22) }; };
  if (kind === "kr") { const w = W.Keypair.generate().publicKey; name = "approve_investor"; args = num(410, 2); payer = K.verifier; title = "한국 거주(코드 410) 지갑 승인"; acc = { verifier: K.verifier, config, wallet: w, investor: inv(w), system_program: pk(SYS) }; }
  else if (kind === "take") { name = "withdraw_proceeds"; args = num(1000000, 8); payer = K.issuer; title = "SPC 운용사의 1 USDC 인출"; acc = { issuer: K.issuer, config, usdc_mint: K.usdc, usdc_vault: pk(DATA.usdcVault), to: ataOf(K.issuer, K.usdc, TOK), token_program: pk(TOK) }; }
  else if (kind === "attest") { name = "attest_holdings"; args = num(1000, 8); payer = K.issuer; title = "SPC 운용사의 한도 서명"; acc = { custodian: K.issuer, config }; }
  else if (kind === "limit") { transferTo(B); title = "A → B 1단위 이전"; }
  else if (kind === "ok") { transferTo(D); title = "A → D 1단위 이전"; }
  else { transferTo(mineTo); title = "A → 입력한 주소 1단위 이전"; }
  const spec = IX[name], data = new Uint8Array(8 + args.length);
  data.set(spec.disc, 0); data.set(args, 8);
  const ix = new W.TransactionInstruction({ programId: PIDK, data, keys: spec.accounts.map((a) => ({ pubkey: acc[a.name], isSigner: a.s, isWritable: a.w })) });
  show(title + " 모의 실행 중입니다.", "ok", "실행 중");
  try {
    const tx = new W.Transaction().add(ix);
    tx.feePayer = payer; tx.recentBlockhash = SYS;
    const raw = tx.serialize({ requireAllSignatures: false, verifySignatures: false });
    let bin = ""; raw.forEach((c) => { bin += String.fromCharCode(c); });
    const res = (await rpc("simulateTransaction", [btoa(bin), { sigVerify: false, replaceRecentBlockhash: true, encoding: "base64", commitment: "confirmed" }])).value;
    const logs = res.logs || [], joined = logs.join(" | ");
    const at = joined.indexOf("Error Code: ");
    const code = at >= 0 ? joined.slice(at + 12).split(".")[0].trim() : "";
    if (!res.err) show(title + ": 통과합니다. 모의 실행이라 체인의 상태는 바뀌지 않습니다.", "ok", "통과");
    else show(title + ": 프로그램이 거절했습니다.", "no", "거절 · " + (reasons[code] || code || "거래 실패"));
    const hit = logs.filter((l) => l.indexOf("Error Code") >= 0);
    const why = code === "AccountNotInitialized" && joined.indexOf("to_investor") >= 0 ? ["→ The receiving wallet has no admission record (Investor account), so the transfer is refused."] : [];
    if (latest()) logEl.textContent = (hit.length ? hit : logs.filter((l) => l.indexOf("Program log:") === 0).slice(-3)).concat(why).join("\\n");
  } catch (e) { show("devnet이 응답하지 않아 모의 실행을 하지 못했습니다. 잠시 뒤에 다시 눌러 주세요.", "no", "연결 안 됨"); if (latest()) logEl.textContent = String(e.message || e); }
}
document.querySelectorAll("button[data-try]").forEach((bt) => bt.addEventListener("click", () => tryIt(bt.dataset.try)));

let chkSeq = 0;
document.getElementById("chk").addEventListener("click", async () => {
  const my = ++chkSeq, latest = () => my === chkSeq;
  const out = document.getElementById("chk-out"), logEl = document.getElementById("chk-log");
  const show = (text, cls, code) => { if (!latest()) return; out.innerHTML = ""; const s = document.createElement("span"); s.textContent = text; const p = document.createElement("span"); p.className = "pill " + cls; p.textContent = code; out.append(s, p); };
  if (!(window.crypto && crypto.subtle)) { show("이 주소로 연 화면에서는 브라우저가 해시 계산을 막습니다. 파일을 직접 열거나 https 주소로 열어 주세요.", "no", "계산 불가"); return; }
  show("대조 중입니다.", "ok", "실행 중");
  try {
    const bytes = Uint8Array.from(atob(CHECK.b64), (c) => c.charCodeAt(0));
    const hex = (u) => Array.from(u, (x) => x.toString(16).padStart(2, "0")).join("");
    const local = hex(new Uint8Array(await crypto.subtle.digest("SHA-256", bytes)));
    const get = async (k) => Uint8Array.from(atob((await rpc("getAccountInfo", [k, { encoding: "base64", commitment: "confirmed" }])).value.data[0]), (c) => c.charCodeAt(0));
    const rep = await get(CHECK.report), rec = await get(CHECK.record);
    const onChain = hex(rep.slice(16, 48));
    const lines = new TextDecoder().decode(bytes).trim().split(String.fromCharCode(10)).slice(1);
    const hours = lines.reduce((t, l) => { const c = l.split(","); return t + Number(c[c.length - 3]); }, 0);
    const expected = Math.round(hours * CHECK.rate * 1e6);
    const paid = Number(new DataView(rec.buffer).getBigUint64(16, true));
    const same = local === onChain && paid === expected;
    show(same ? "선박 " + lines.length + "척의 자료가 체인에 고정된 값과 같고, 분배액도 이 자료에서 계산한 값과 같습니다." : "자료와 체인의 값이 다릅니다.", same ? "ok" : "no", same ? "일치" : "불일치");
    if (latest()) logEl.textContent = ["파일의 해시 " + local, "체인의 해시 " + onChain, "해상 시간 합계 " + hours.toFixed(2) + "시간 × 시간당 " + CHECK.rate + " USDC = " + (expected / 1e6).toFixed(6) + " USDC", "체인의 분배 기록 " + (paid / 1e6).toFixed(6) + " USDC"].join("\\n");
  } catch (e) { show("devnet에서 값을 읽지 못해 대조하지 못했습니다. 잠시 뒤에 다시 눌러 주세요.", "no", "연결 안 됨"); if (latest()) logEl.textContent = String(e.message || e); }
});

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const usd = (s) => Number(s).toLocaleString(undefined, { maximumFractionDigits: 6 });
const RPCS = ["https://api.devnet.solana.com", "https://solana-devnet.api.onfinality.io/public"];
let primaryDownUntil = 0;
const limit = (ms) => { if (window.AbortSignal && AbortSignal.timeout) return AbortSignal.timeout(ms); if (!window.AbortController) return undefined; const c = new AbortController(); setTimeout(() => c.abort(), ms); return c.signal; };
async function rpc(method, params) {
  let last;
  const start = Date.now() < primaryDownUntil ? 1 : 0;
  for (let k = 0; k < RPCS.length; k++) {
    const at = (start + k) % RPCS.length;
    for (let tries = 0; tries < 3; tries++) {
      if (tries) await sleep(1100);
      let j;
      try {
        const r = await fetch(RPCS[at], { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ jsonrpc: "2.0", id: 1, method, params }), signal: limit(7000) });
        if (!r.ok) { last = new Error("devnet RPC HTTP " + r.status); if (r.status === 429 && (at > 0 || !tries)) continue; break; }
        j = await r.json();
      } catch (e) { last = e; if (e.name === "TimeoutError" || e.name === "AbortError" || tries) break; continue; }
      if (j && j.error && (j.error.code === 429 || j.error.code === -32029)) { last = new Error(j.error.message); if (at > 0 || !tries) continue; break; }
      if (j && !j.error && "result" in j) { if (at === 0) primaryDownUntil = 0; return j.result; }
      last = new Error(j && j.error ? j.error.message : "devnet RPC 응답 형식이 다릅니다");
      break;
    }
    if (at === 0) primaryDownUntil = Date.now() + 30000;
  }
  throw last;
}
let reading = null;
const readChain = () => reading || (reading = readChainOnce().finally(() => { reading = null; }));
async function readChainOnce() {
  if (KEYS) return;
  const live = document.getElementById("live");
  const tail = window.solanaWeb3 ? "" : " " + NO_LIB;
  const saved = (why) => {
    if (KEYS) return;
    document.getElementById("n-issued").textContent = SNAP.issued.toLocaleString() + " / " + SNAP.cap.toLocaleString();
    document.getElementById("n-holders").textContent = SNAP.holders + " / " + SNAP.maxHolders;
    document.getElementById("n-rounds").textContent = SNAP.round;
    document.getElementById("n-assets").textContent = SNAP.assets;
    document.getElementById("v-usdc").textContent = usd(SNAP.usdcVault);
    document.getElementById("v-dist").textContent = usd(SNAP.distVault);
    document.getElementById("lede-live").textContent = "아래 숫자는 지금 devnet에서 읽지 못해 저장해 둔 값을 보여 줍니다.";
    live.className = "warn"; live.style.margin = "10px 0 12px";
    live.textContent = why + " 위 숫자는 " + SNAP.readAt + "에 devnet에서 읽어 저장해 둔 값이라 지금 값과 다를 수 있고, 아래 거래 기록은 저장된 실행 결과입니다." + tail;
  };
  let acc;
  try { acc = await rpc("getAccountInfo", [DATA.config, { encoding: "base64", commitment: "confirmed" }]); }
  catch (e) { saved("지금은 devnet에 연결하지 못했습니다."); return; }
  if (KEYS) return;
  if (!acc || !acc.value) { saved("지금은 devnet에서 이 프로그램의 설정 계정을 찾지 못했습니다."); return; }
  const b = Uint8Array.from(atob(acc.value.data[0]), (c) => c.charCodeAt(0));
  const v = new DataView(b.buffer);
  const u64 = (o) => Number(v.getBigUint64(o, true));
  const cap = u64(208), issued = u64(216), maxHolders = v.getUint32(224, true), holders = v.getUint32(236, true), round = v.getUint32(256, true), assets = v.getUint32(269, true);
  document.getElementById("n-issued").textContent = issued.toLocaleString() + " / " + cap.toLocaleString();
  document.getElementById("n-holders").textContent = holders + " / " + maxHolders;
  document.getElementById("n-rounds").textContent = round;
  document.getElementById("n-assets").textContent = assets;
  const key = (i) => b.slice(8 + 32 * i, 40 + 32 * i);
  KEYS = { issuer: key(0), verifier: key(1), custodian: key(2), usdc: key(4), shares: key(5) };
  let vaults = "";
  try {
    const bal = async (k) => usd((await rpc("getTokenAccountBalance", [k, { commitment: "confirmed" }])).value.uiAmountString);
    document.getElementById("v-usdc").textContent = await bal(DATA.usdcVault);
    document.getElementById("v-dist").textContent = await bal(DATA.distVault);
  } catch (e) { vaults = " 금고 잔액은 읽지 못했습니다."; document.getElementById("v-usdc").textContent = "–"; document.getElementById("v-dist").textContent = "–"; }
  document.getElementById("lede-live").textContent = "아래 숫자는 지금 체인에서 읽은 값입니다.";
  live.className = "note"; live.style.margin = "";
  live.textContent = "솔라나 devnet에서 방금 읽었습니다 (" + new Date().toLocaleString("ko-KR") + ")." + vaults + tail;
}
if (!window.solanaWeb3) document.querySelector("#try-out span").textContent = NO_LIB;
READY = readChain();
</script>
</body>
</html>
`;
fs.mkdirSync(path.join(ROOT, "app"), { recursive: true });
fs.writeFileSync(path.join(ROOT, "app/index.html"), html);
console.log("app/index.html", html.length, "bytes,", data.log.length, "거래");
