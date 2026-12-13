// 투자자·수탁기관 화면 공통. 원본은 app/investor/common.js, scripts/build-dashboards.mjs 가 custodian 으로 복사한다.
// 읽기와 서명 없는 모의 실행(simulateTransaction)만 한다. 거래를 보내는 코드는 없다.
(function () {
  const R = window.RAIL;
  const TOK = "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA", SYS = "11111111111111111111111111111111";
  const RPCS = ["https://api.devnet.solana.com", "https://solana-devnet.api.onfinality.io/public"];
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
  const limit = (ms) => { if (window.AbortSignal && AbortSignal.timeout) return AbortSignal.timeout(ms); const c = new AbortController(); setTimeout(() => c.abort(), ms); return c.signal; };

  // 요청은 한 번에 하나씩, 사이를 띄워 보낸다. 429·시간 초과는 다시 해 보고 예비 주소로 넘어간다.
  let chain = Promise.resolve(), primaryDownUntil = 0;
  function rpc(method, params) {
    const run = chain.then(() => rpcOnce(method, params));
    chain = run.then(() => sleep(250), () => sleep(250));
    return run;
  }
  async function rpcOnce(method, params) {
    let last;
    const start = Date.now() < primaryDownUntil ? 1 : 0;
    for (let k = 0; k < RPCS.length; k++) {
      const at = (start + k) % RPCS.length;
      for (let tries = 0; tries < 3; tries++) {
        if (tries) await sleep(1100);
        let j;
        try {
          const r = await fetch(RPCS[at], { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ jsonrpc: "2.0", id: 1, method, params }), signal: limit(8000) });
          if (!r.ok) { last = new Error("devnet RPC HTTP " + r.status); if (r.status === 429) continue; break; }
          j = await r.json();
        } catch (e) { last = e; if (tries) break; continue; }
        if (j && j.error && (j.error.code === 429 || j.error.code === -32029)) { last = new Error(j.error.message); continue; }
        if (j && !j.error && "result" in j) { if (at === 0) primaryDownUntil = 0; return j.result; }
        last = new Error(j && j.error ? j.error.message : "devnet RPC 응답 형식이 다릅니다");
        break;
      }
      if (at === 0) primaryDownUntil = Date.now() + 30000;
    }
    throw last;
  }

  // 바이트
  const bytes = (b64) => Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
  const hex = (u) => Array.from(u, (x) => x.toString(16).padStart(2, "0")).join("");
  const u32 = (b, o) => new DataView(b.buffer, b.byteOffset).getUint32(o, true);
  const u16 = (b, o) => new DataView(b.buffer, b.byteOffset).getUint16(o, true);
  const u64 = (b, o) => new DataView(b.buffer, b.byteOffset).getBigUint64(o, true);
  const u128 = (b, o) => u64(b, o) + (u64(b, o + 8) << 64n);
  const B58 = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
  function b58(u) {
    let n = 0n; for (const x of u) n = (n << 8n) + BigInt(x);
    let s = ""; while (n > 0n) { s = B58[Number(n % 58n)] + s; n /= 58n; }
    for (const x of u) { if (x !== 0) break; s = "1" + s; }
    return s;
  }
  const key = (b, o) => b58(b.subarray(o, o + 32));
  const le = (n, size) => { const u = new Uint8Array(size); let v = BigInt(n); for (let i = 0; i < size; i++) { u[i] = Number(v & 255n); v >>= 8n; } return u; };

  // 계정 해독 (오프셋은 internal/화면재료_체인재고_1212.md 2절)
  const parseConfig = (b) => ({
    issuer: key(b, 8), verifier: key(b, 40), custodian: key(b, 72), reporter: key(b, 104), usdcMint: key(b, 136), shareMint: key(b, 168),
    unitPrice: u64(b, 200), capUnits: u64(b, 208), issuedUnits: u64(b, 216), maxHolders: u32(b, 224), maxUnitsPerHolder: u64(b, 228), holderCount: u32(b, 236),
    accPerUnit: u128(b, 240), currentRound: u32(b, 256), roundOpen: b[260] === 1, proceedsAvailable: u64(b, 261), assetCount: u32(b, 269),
  });
  const parseInvestor = (b) => ({ owner: key(b, 8), jurisdiction: u16(b, 40), eligible: b[42] === 1, units: u64(b, 43), lastAcc: u128(b, 51), pending: u64(b, 67), claimed: u64(b, 75) });
  // 빌드 때 값(문자열)을 같은 모양(BigInt)으로
  const big = (o, keys) => { const out = { ...o }; for (const k of keys) out[k] = BigInt(o[k]); return out; };
  const configOf = (c) => big(c, ["unitPrice", "capUnits", "issuedUnits", "maxUnitsPerHolder", "accPerUnit", "proceedsAvailable"]);
  const investorOf = (i) => big(i, ["units", "lastAcc", "pending", "claimed"]);
  const claimable = (inv, cfg) => inv.pending + (inv.units * (cfg.accPerUnit - inv.lastAcc)) / 1000000000000n;

  // 표시
  const group = (s) => s.replace(/\B(?=(\d{3})+(?!\d))/g, ",");
  const int = (v) => group(BigInt(v).toString());
  // USDC(소수 6자리 정수)를 dp자리로. 버림이 아니라 반올림.
  function usdc(v, dp) {
    let n = BigInt(v); const neg = n < 0n; if (neg) n = -n;
    if (dp < 6) { const cut = 10n ** BigInt(6 - dp); n = (n + cut / 2n) / cut; }
    const unit = 10n ** BigInt(Math.min(dp, 6));
    const whole = group((n / unit).toString()), frac = dp ? "." + (n % unit).toString().padStart(Math.min(dp, 6), "0") : "";
    return (neg ? "−" : "") + whole + frac;
  }
  // 소수점 아래가 0이면 정수로, 아니면 두 자리로
  const usdcShort = (v) => usdc(v, BigInt(v) % 1000000n === 0n ? 0 : 2);
  const pct = (num, den, dp) => { if (BigInt(den) === 0n) return "–"; const scale = 10n ** BigInt(dp + 2); const v = (BigInt(num) * scale * 10n / BigInt(den) + 5n) / 10n; const s = v.toString().padStart(dp + 1, "0"); return s.slice(0, s.length - dp) + (dp ? "." + s.slice(-dp) : "") + "%"; };
  const p2 = (n) => String(n).padStart(2, "0");
  // 시각은 한국 시간으로 적는다
  const kst = (sec) => { const d = new Date((sec + 9 * 3600) * 1000); return d.getUTCFullYear() + "-" + p2(d.getUTCMonth() + 1) + "-" + p2(d.getUTCDate()) + " " + p2(d.getUTCHours()) + ":" + p2(d.getUTCMinutes()) + ":" + p2(d.getUTCSeconds()); };
  const kstDate = (sec) => kst(sec).slice(0, 10);
  const short = (a, n) => a.slice(0, n || 4) + "…" + a.slice(-4);
  const period = (p) => (p > 9999 ? String(p).slice(0, 4) + "-" + String(p).slice(4) : String(p) + "년");
  const ex = { addr: (a) => "https://explorer.solana.com/address/" + a + "?cluster=devnet", tx: (s) => "https://explorer.solana.com/tx/" + s + "?cluster=devnet" };

  // DOM
  function h(tag, attrs, ...kids) {
    const e = document.createElement(tag);
    for (const [k, v] of Object.entries(attrs || {})) { if (v == null || v === false) continue; if (k === "class") e.className = v; else if (k === "on") for (const [n, f] of Object.entries(v)) e.addEventListener(n, f); else e.setAttribute(k, v); }
    for (const k of kids.flat(Infinity)) if (k != null && k !== false) e.append(k);
    return e;
  }
  const link = (href, text, cls) => h("a", { href, target: "_blank", rel: "noopener", class: cls || "x" }, text);
  const addr = (a, n) => h("a", { href: ex.addr(a), target: "_blank", rel: "noopener", class: "addr mono", title: a + " (Solana Explorer에서 열기)" }, short(a, n));
  const txl = (sig) => h("a", { href: ex.tx(sig), target: "_blank", rel: "noopener", class: "addr mono", title: sig + " (Solana Explorer에서 열기)" }, sig.slice(0, 8) + "…");
  const acct = (a) => link(ex.addr(a), "계정");
  const fill = (id, ...kids) => { const e = document.getElementById(id); e.replaceChildren(...kids.flat(Infinity).filter((k) => k != null && k !== false)); return e; };
  // 금액: 앞 두 자리까지 진하게, 나머지 네 자리는 흐리게
  const money = (v) => { const s = usdc(v, 6); return [s.slice(0, -4), h("span", { class: "frac" }, s.slice(-4))]; };

  // 연결 상태 표시
  function setConn(state, slot) {
    const e = document.getElementById("conn");
    const now = new Date(), t = p2(now.getHours()) + ":" + p2(now.getMinutes()) + ":" + p2(now.getSeconds());
    if (state === "live") { e.className = "conn live"; fill("conn", h("i"), "devnet 조회 " + t + " · 슬롯 " + int(slot)); }
    else if (state === "saved") { e.className = "conn saved"; fill("conn", h("i"), "devnet 연결 안 됨 · 기준 시각 " + kst(Date.parse(R.builtAt) / 1000) + " KST 값"); }
    else { e.className = "conn"; fill("conn", h("i"), "devnet 조회 중 · 기준 시각 " + kst(Date.parse(R.builtAt) / 1000) + " KST 값 표시"); }
  }

  // 여러 계정을 한 번에 읽는다(요청 한 건)
  async function readAccounts(addrs) {
    const r = await rpc("getMultipleAccounts", [addrs, { encoding: "base64", commitment: "confirmed" }]);
    return { slot: r.context.slot, data: r.value.map((v) => (v ? bytes(v.data[0]) : null)) };
  }
  const tokenAmount = (b) => u64(b, 64); // SPL 토큰 계좌의 잔고 위치
  const mintSupply = (b) => u64(b, 36);

  const reasons = {
    NothingToClaim: "받을 분배금 없음", CapBelowIssued: "발행량보다 낮은 한도", NotCustodian: "수탁기관 키 아님", NotEligible: "자격이 취소된 지갑",
    AccountNotInitialized: "승인 기록이 없는 지갑", CapExceeded: "서명 한도 초과", ReportRequired: "실적 보고 없음",
  };
  const reason = (code) => (reasons[code] ? reasons[code] + " (" + code + ")" : code || "거래 실패");

  // 서명 없는 모의 실행. 체인 상태는 바뀌지 않는다.
  async function simulate(name, args, accounts, payer) {
    const W = window.solanaWeb3;
    if (!W) throw new Error("모의 실행에 쓰는 라이브러리 파일(app/vendor)을 불러오지 못했습니다.");
    const spec = R.ix[name], data = new Uint8Array(8 + args.length);
    data.set(spec.disc, 0); data.set(args, 8);
    const pk = (s) => new W.PublicKey(s);
    const ix = new W.TransactionInstruction({ programId: pk(R.program), data, keys: spec.accounts.map((a) => ({ pubkey: pk(accounts[a.name]), isSigner: a.s, isWritable: a.w })) });
    const tx = new W.Transaction().add(ix);
    tx.feePayer = pk(payer); tx.recentBlockhash = SYS;
    const raw = tx.serialize({ requireAllSignatures: false, verifySignatures: false });
    let bin = ""; raw.forEach((c) => { bin += String.fromCharCode(c); });
    const res = (await rpc("simulateTransaction", [btoa(bin), { sigVerify: false, replaceRecentBlockhash: true, encoding: "base64", commitment: "confirmed" }])).value;
    const logs = res.logs || [], joined = logs.join(" | ");
    const at = joined.indexOf("Error Code: ");
    const events = {};
    for (const l of logs) {
      if (l.indexOf("Program data: ") !== 0) continue;
      const b = bytes(l.slice(14));
      for (const [n, d] of Object.entries(R.evDisc)) if (d.every((x, i) => b[i] === x)) events[n] = b;
    }
    return { ok: !res.err, code: at >= 0 ? joined.slice(at + 12).split(".")[0].trim() : "", logs, events };
  }

  // SHA-256: 브라우저 기능을 쓰고, 막힌 주소(http 등)에서는 아래 계산으로 대신한다
  async function sha256(u) {
    if (window.crypto && crypto.subtle) return hex(new Uint8Array(await crypto.subtle.digest("SHA-256", u)));
    const K = [], H = [], pr = []; for (let n = 2; pr.length < 64; n++) if (pr.every((p) => n % p)) pr.push(n);
    pr.forEach((p, i) => { K[i] = (Math.cbrt(p) % 1) * 4294967296 | 0; if (i < 8) H[i] = (Math.sqrt(p) % 1) * 4294967296 | 0; });
    const len = u.length, m = new Uint8Array(((len + 72) >> 6) << 6); m.set(u); m[len] = 128;
    const dv = new DataView(m.buffer); dv.setUint32(m.length - 8, Math.floor(len / 536870912)); dv.setUint32(m.length - 4, len << 3);
    const rot = (x, n) => (x >>> n) | (x << (32 - n)), w = new Int32Array(64);
    for (let o = 0; o < m.length; o += 64) {
      for (let i = 0; i < 16; i++) w[i] = dv.getInt32(o + 4 * i);
      for (let i = 16; i < 64; i++) { const a = w[i - 15], b = w[i - 2]; w[i] = (w[i - 16] + (rot(a, 7) ^ rot(a, 18) ^ (a >>> 3)) + w[i - 7] + (rot(b, 17) ^ rot(b, 19) ^ (b >>> 10))) | 0; }
      let [a, b, c, d, e, f, g, hh] = H;
      for (let i = 0; i < 64; i++) {
        const t1 = (hh + (rot(e, 6) ^ rot(e, 11) ^ rot(e, 25)) + ((e & f) ^ (~e & g)) + K[i] + w[i]) | 0, t2 = ((rot(a, 2) ^ rot(a, 13) ^ rot(a, 22)) + ((a & b) ^ (a & c) ^ (b & c))) | 0;
        hh = g; g = f; f = e; e = (d + t1) | 0; d = c; c = b; b = a; a = (t1 + t2) | 0;
      }
      [a, b, c, d, e, f, g, hh].forEach((v, i) => { H[i] = (H[i] + v) | 0; });
    }
    return H.map((v) => (v >>> 0).toString(16).padStart(8, "0")).join("");
  }

  window.UI = { R, TOK, rpc, sleep, bytes, hex, u32, u64, u128, key, le, parseConfig, parseInvestor, configOf, investorOf, claimable, int, usdc, usdcShort, pct, kst, kstDate, short, period, ex, h, link, addr, txl, acct, fill, money, setConn, readAccounts, tokenAmount, mintSupply, reasons, reason, simulate, sha256 };
})();
