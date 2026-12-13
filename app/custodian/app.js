// 수탁기관 화면. 서명 이력은 data.js(빌드 때 읽은 값), 현재 상태와 명부는 열 때 devnet에서 읽는다.
(function () {
  const U = window.UI, R = U.R, h = U.h;
  const builtKst = U.kst(Date.parse(R.builtAt) / 1000);
  let S = { live: false, regLive: false, cfg: U.configOf(R.config), usdcVault: BigInt(R.vaults.usdc), distVault: BigInt(R.vaults.dist), supply: BigInt(R.supply), investors: R.investors.map((i) => ({ account: i.account, ...U.investorOf(i) })) };
  const keyName = (k) => (k === S.cfg.custodian ? "수탁기관 키" : k === S.cfg.issuer ? "발행인 키" : "다른 키");

  function renderStatic() {
    U.fill("f-pid", U.addr(R.program, 8)); U.fill("f-mint", U.addr(R.config.shareMint, 8)); U.fill("f-uv", U.addr(R.usdcVault, 8)); U.fill("f-dv", U.addr(R.distVault, 8)); U.fill("f-built", builtKst);
    U.fill("cap-acct", U.acct(R.configAddr)); U.fill("v-dist-x", U.acct(R.distVault)); U.fill("v-usdc-x", U.acct(R.usdcVault));

    const A = R.attest;
    U.fill("a-sum", A.signed.map((x) => x.cap).join(" → ") + "단위");
    U.fill("a-rows", [...A.signed].reverse().map((x) => h("tr", null, h("td", null, U.kst(x.time)), h("td", { class: "n" }, h("b", null, U.int(x.cap))), h("td", { class: "n" }, U.int(x.issued)), h("td", null, keyName(x.signer) + " ", U.addr(x.signer)), h("td", null, U.txl(x.sig)))));
    U.fill("r-sum", A.rejected.length + "건 · 체인에 실패로 남은 거래");
    U.fill("r-rows", [...A.rejected].reverse().map((x) => h("tr", null, h("td", null, U.kst(x.time).slice(0, 16)), h("td", { class: "n" }, U.int(x.asked)), h("td", null, keyName(x.signer)), h("td", { title: x.reason }, h("span", { class: "tag warn" }, U.reason(x.reason).replace(/ \(.*/, ""))), h("td", null, U.txl(x.sig)))));

    const ST = { 0: ["진행", "plain"], 1: ["성사", "ok"], 2: ["무산", "warn"] };
    U.fill("o-sum", R.offerings.length + "회 · 진행 중 " + R.offerings.filter((o) => o.status === 0).length + "회");
    U.fill("o-rows", R.offerings.map((o) => h("tr", null, h("td", null, o.round + "회차"), h("td", { class: "n" }, U.usdc(o.target, 0)), h("td", { class: "n" }, U.usdc(o.raised, 0)), h("td", null, h("span", { class: "tag " + ST[o.status][1] }, ST[o.status][0])), h("td", null, U.kstDate(o.deadline)), h("td", null, U.acct(o.account)))));
  }

  function render() {
    const c = S.cfg, inv = S.investors;
    U.fill("c-cust", U.addr(c.custodian, 8)); U.fill("c-issuer", U.addr(c.issuer, 8));
    U.fill("c-diff", h("span", { class: "tag " + (c.custodian !== c.issuer ? "ok" : "no") }, c.custodian !== c.issuer ? "두 키 다름" : "두 키 같음"));
    U.fill("c-src", S.live ? "현재 상태 devnet 실시간 · 서명 이력 " + builtKst.slice(0, 10) + " 기준" : "현재 상태·이력 " + builtKst + " KST 기준");

    // 발행 한도
    const left = c.capUnits - c.issuedUnits;
    U.fill("k-issued", U.int(c.issuedUnits), h("small", null, "단위")); U.fill("k-cap", U.int(c.capUnits), h("small", null, "단위")); U.fill("k-left", U.int(left), h("small", null, "단위"));
    const bar = document.getElementById("cap-bar");
    bar.firstElementChild.style.width = (c.capUnits === 0n ? 0 : Number(c.issuedUnits * 1000n / c.capUnits) / 10) + "%";
    U.fill("cap-pct", "한도 사용 " + U.pct(c.issuedUnits, c.capUnits, 1));
    U.fill("cap-supply", "체인의 토큰 총량 " + U.int(S.supply) + " ", h("span", { class: "tag " + (S.supply === c.issuedUnits ? "ok" : "no") }, S.supply === c.issuedUnits ? "발행량과 일치" : "발행량과 불일치"), U.acct(c.shareMint));

    // 금고 대조
    const due = inv.reduce((t, i) => t + U.claimable(i, c), 0n), gap = S.distVault - due;
    U.fill("v-dist", U.usdc(S.distVault, 6)); U.fill("v-sum-l", "미수령 분배금 합 (명부 " + inv.length + "계정)"); U.fill("v-sum", U.usdc(due, 6)); U.fill("v-gap", U.usdc(gap, 6));
    U.fill("v-usdc", U.usdc(S.usdcVault, 6)); U.fill("v-proceeds", U.usdc(c.proceedsAvailable, 6));
    U.fill("v-verdict", h("span", { class: "tag " + (gap >= 0n ? "ok" : "no") }, gap >= 0n ? "부족 없음" : "금고 부족"));

    // 보유자
    const holders = inv.filter((i) => i.units > 0n).length, ok = inv.filter((i) => i.eligible).length;
    const jur = {}; for (const i of inv) jur[i.jurisdiction] = (jur[i.jurisdiction] || 0) + 1;
    U.fill("k-holders", U.int(c.holderCount), h("small", null, "/ " + U.int(c.maxHolders) + "명"));
    U.fill("k-per", U.int(c.maxUnitsPerHolder), h("small", null, "단위"));
    const hb = document.getElementById("h-bar");
    hb.className = "bar big" + (c.holderCount >= c.maxHolders ? " full" : "");
    hb.firstElementChild.style.width = Math.min(100, (c.holderCount / c.maxHolders) * 100) + "%";
    U.fill("h-verdict", c.holderCount >= c.maxHolders ? h("span", { class: "tag warn" }, "상한 도달") : h("span", { class: "tag ok" }, "여유 " + (c.maxHolders - c.holderCount) + "명"));
    U.fill("h-count", holders + "명 ", h("span", { class: "tag " + (holders === c.holderCount ? "ok" : "no") }, holders === c.holderCount ? "일치" : "불일치"));
    U.fill("h-elig", ok + " / " + (inv.length - ok));
    const JUR = { 702: "싱가포르", 344: "홍콩" }; // ISO 3166-1 숫자 코드의 이름. 체인에는 숫자만 있다
    U.fill("h-jur", Object.keys(jur).sort().map((k) => (JUR[k] ? JUR[k] + "(" + k + ")" : k) + " " + jur[k]).join(" · "));
    U.fill("h-price", U.usdc(c.unitPrice, 2) + " USDC");

    // 명부
    const units = inv.reduce((t, i) => t + i.units, 0n);
    const sorted = [...inv].sort((a, b) => (a.units === b.units ? (a.owner < b.owner ? -1 : 1) : a.units > b.units ? -1 : 1));
    U.fill("g-sum", inv.length + "계정 · 보유 단위 합 " + U.int(units) + " ", h("span", { class: "tag " + (units === c.issuedUnits ? "ok" : "no") }, units === c.issuedUnits ? "발행량과 일치" : "발행량과 불일치"));
    U.fill("g-src", S.regLive ? "devnet 실시간" : builtKst + " KST 기준");
    U.fill("g-rows", sorted.map((i, n) => {
      const d = U.claimable(i, c), name = R.labels[i.owner];
      return h("tr", null, h("td", { class: "n dim" }, n + 1), h("td", null, U.addr(i.owner, 8)), h("td", { class: name ? null : "faint" }, name ? "시험 지갑 " + name : "–"), h("td", null, i.jurisdiction),
        h("td", null, h("span", { class: "tag " + (i.eligible ? "ok" : "no") }, i.eligible ? "승인" : "취소")),
        h("td", { class: "n" }, h("b", null, U.int(i.units))), h("td", { class: "n" }, U.pct(i.units, c.issuedUnits, 2)),
        h("td", { class: "n" }, i.units >= c.maxUnitsPerHolder ? h("span", { class: "tag warn" }, "상한") : U.pct(i.units, c.maxUnitsPerHolder, 1)),
        h("td", { class: "n" }, U.usdc(d, 6)), h("td", { class: "n" }, U.usdc(i.claimed, 6)), h("td", null, U.addr(i.account)));
    }));
  }

  async function readLive() {
    try {
      const r = await U.readAccounts([R.configAddr, R.usdcVault, R.distVault, R.config.shareMint]);
      const [cfg, uv, dv, mint] = r.data;
      if (!cfg || !uv || !dv || !mint) throw new Error("계정 없음");
      S = { ...S, live: true, cfg: U.parseConfig(cfg), usdcVault: U.tokenAmount(uv), distVault: U.tokenAmount(dv), supply: U.mintSupply(mint) };
      U.setConn("live", r.slot); render();
    } catch (e) { U.setConn("saved"); render(); return; }
    try { // 명부 전체. 무거운 요청이라 실패하면 빌드 때 명부를 그대로 둔다
      const list = await U.rpc("getProgramAccounts", [R.program, { encoding: "base64", commitment: "confirmed", filters: [{ dataSize: 84 }] }]);
      if (list.length) { S = { ...S, regLive: true, investors: list.map((x) => ({ account: x.pubkey, ...U.parseInvestor(U.bytes(x.account.data[0])) })) }; render(); }
    } catch (e) { /* 빌드 때 명부 유지 */ }
  }

  let seq = 0;
  async function attest(cap) {
    const my = ++seq, out = document.getElementById("sim-out"), btns = [document.getElementById("b600"), document.getElementById("b400")];
    const show = (cls, ...kids) => { if (my !== seq) return; out.className = "out " + cls; out.replaceChildren(...kids.flat(Infinity).filter((k) => k != null)); };
    btns.forEach((b) => { b.disabled = true; }); show("", "한도 " + cap + "단위 서명 · 모의 실행 중");
    try {
      const r = await U.simulate("attest_holdings", U.le(cap, 8), { custodian: S.cfg.custodian, config: R.configAddr }, S.cfg.custodian);
      if (r.ok) {
        const ev = r.events.HoldingsAttested;
        show("ok", h("span", null, h("b", null, "통과"), " · 한도를 " + cap + "단위로 바꾸는 서명", ev ? [" → 서명 한도 ", h("b", null, U.int(U.u64(ev, 40))), " · 발행량 ", h("b", null, U.int(U.u64(ev, 48)))] : null),
          h("br"), h("span", { class: "dim" }, "프로그램 응답 · 모의 실행(전송 없음)"));
      } else show("no", h("span", null, h("b", null, "거절"), " · ", r.code === "CapBelowIssued" ? ["발행량 ", h("b", null, U.int(S.cfg.issuedUnits) + "단위"), "보다 낮은 한도 " + cap + "단위 · 서명 불가"] : (U.reasons && U.reasons[r.code]) || r.code || "거래 실패"),
          h("br"), h("span", { class: "dim" }, "프로그램 응답 " + (r.code || "") + " · 모의 실행(전송 없음)"));
    } catch (e) { show("no", h("b", null, "실행 못 함"), " · devnet 응답 없음 · 잠시 뒤 다시 시도 ", h("span", { class: "mono" }, String(e.message || e))); }
    if (my === seq) btns.forEach((b) => { b.disabled = false; });
  }
  document.getElementById("b600").addEventListener("click", () => attest(600));
  document.getElementById("b400").addEventListener("click", () => attest(400));

  renderStatic(); render(); U.setConn("wait");
  readLive().then(() => { const m = location.hash.match(/^#sim(600|400)$/); if (m) attest(Number(m[1])); }); // #sim600, #sim400: 열자마자 단추를 누른다(확인·촬영용)
})();
