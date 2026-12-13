// 해외 투자자 대시보드. 이력은 data.js(빌드 때 읽은 값), 현재 상태는 열 때 devnet에서 읽는다.
(function () {
  const U = window.UI, R = U.R, h = U.h;
  const q = new URLSearchParams(location.search).get("w");
  const NAME = R.wallets[(q || "").toUpperCase()] ? q.toUpperCase() : "A";
  const W = R.wallets[NAME];
  const JUR = { 702: "싱가포르", 344: "홍콩" }; // ISO 3166-1 숫자 코드의 이름. 체인에는 숫자만 있다
  const KIND = ["고정 수익", "실적 연동"];
  // 자산 표시 이름은 화면에서 붙인 표기다(체인에는 영문 등록명만 있다). 뜻은 실행 기록의 자산 등록 문구를 따랐다
  const ASSET = { 1: "설비 리스", 2: "실적 연동 몫 · 시범", 3: "선대 설비 리스", 4: "선박 연료 절감 설비", 5: "부산신항 태양광 115kW" };
  const assetName = (a, withKind) => (ASSET[a.id] || a.name) + (withKind && !(ASSET[a.id] || "").includes(KIND[a.kind]) ? " (" + KIND[a.kind] + ")" : "");
  const label = (a) => { const n = Object.keys(R.wallets).find((k) => R.wallets[k].wallet === a); return n ? "시험 지갑 " + n : U.short(a); };
  const who = (a) => h("a", { href: U.ex.addr(a), target: "_blank", rel: "noopener", class: "addr", title: a }, label(a));
  const solar = R.dists.find((d) => d.asset === R.check.asset && d.period === R.check.period);

  // 빌드 때 값으로 먼저 그리고, devnet을 읽으면 바꿔 그린다
  let S = {
    live: false, cfg: U.configOf(R.config), inv: U.investorOf(W.state), usdc: W.usdc == null ? null : BigInt(W.usdc), pledgeOpen: W.pledgeOpen,
    reportHash: solar && solar.report ? solar.report.hash : null, recordAmount: solar ? BigInt(solar.amount) : null,
  };

  function renderStatic() {
    document.title = "부산 RWA 인프라 펀드 · 투자자 · 시험 지갑 " + NAME;
    U.fill("who", "시험 지갑 " + NAME);
    U.fill("seg", Object.keys(R.wallets).map((n) => h("a", { href: "?w=" + n, class: n === NAME ? "on" : null }, n)));
    U.fill("c-wallet", U.addr(W.wallet, 8), U.acct(W.investor));
    U.fill("f-pid", U.addr(R.program, 8)); U.fill("f-mint", U.addr(R.config.shareMint, 8)); U.fill("f-vault", U.addr(R.distVault, 8));
    U.fill("f-built", U.kst(Date.parse(R.builtAt) / 1000));

    // 분배 내역 (최근 순)
    const total = R.dists.reduce((t, d) => t + BigInt(d.amount), 0n);
    U.fill("d-sum", R.dists.length + "회 · 합계 " + U.usdc(total, 6));
    U.fill("d-rows", [...R.dists].reverse().map((d, n) => {
      const a = R.assets.find((x) => x.id === d.asset);
      return h("tr", { class: n === 0 ? "recent" : null },
        h("td", null, U.kst(d.time).slice(0, 16)),
        h("td", null, h("span", { class: "nm" }, d.asset + "호 " + (a ? assetName(a, true) : "")), h("span", { class: "chainname" }, a ? a.name : "")),
        h("td", null, U.period(d.period)),
        h("td", { class: "n" }, h("a", { href: U.ex.addr(d.account), target: "_blank", rel: "noopener", class: "addr", title: U.usdc(d.amount, 6) + " USDC · 분배 기록 계정 " + d.account }, h("b", null, U.usdc(d.amount, 2)))),
        h("td", { class: "n", title: "누적 분배 지수 증가분 ÷ 1e12, 여섯째 자리 아래 버림" }, U.usdc(BigInt(d.accDelta) / 1000000000000n, 6)),
        d.report ? h("td", null, h("a", { href: U.ex.addr(d.report.account), target: "_blank", rel: "noopener", class: "addr mono", title: d.report.hash }, d.report.hash.slice(0, 8) + "…")) : h("td", { class: "faint" }, "보고 대상 아님"),
        h("td", { class: d.report ? null : "faint" }, d.report ? U.kst(d.report.submittedAt).slice(5, 16) : "–"),
        h("td", null, U.txl(d.sig)));
    }));

    // 거래 이력
    const round = (n) => { const o = R.offerings.find((x) => x.round === n); return n + "회차" + (o ? (o.status === 2 ? "(무산)" : o.status === 1 ? "(성사)" : "(진행)") : ""); };
    const plus = (v) => h("span", { class: "pos" }, "+" + v), minus = (v) => h("span", { class: "neg" }, "−" + v);
    const m = (v) => U.usdc(v, 2);
    const rows = W.history.map((x) => {
      let kind, text = "", units = "", amt = "";
      if (x.type === "approve") { kind = "자격 승인"; text = "거주지 코드 " + x.jurisdiction; }
      else if (x.type === "revoke") { kind = "자격 취소"; text = "자격 확인 기관 처리"; }
      else if (x.type === "subscribe") { kind = "청약"; text = round(x.round); amt = minus(m(x.usdc)); }
      else if (x.type === "refund") { kind = "환불"; text = [round(x.round) + " · ", x.self ? "본인 실행" : ["대리 실행 ", who(x.caller)]]; amt = plus(m(x.usdc)); }
      else if (x.type === "units") { kind = "토큰 수령"; text = round(x.round) + " 청약분"; units = plus(U.int(x.units)); }
      else if (x.type === "payout") { kind = "분배 수령"; text = "분배 금고에서 수령"; amt = plus(m(x.usdc)); }
      else if (x.type === "send") { kind = "이전(보냄)"; text = ["받는 지갑 ", who(x.other)]; units = minus(U.int(x.units)); }
      else if (x.type === "receive") { kind = "이전(받음)"; text = ["보낸 지갑 ", who(x.other)]; units = plus(U.int(x.units)); }
      else if (x.type === "pledge") { kind = "담보 설정"; text = ["대주 ", who(x.other), " · 담보 " + U.int(x.units) + "단위 · 상환액 " + m(x.repay) + " · 기한 " + U.kstDate(x.due)]; amt = plus(m(x.usdc)); }
      else if (x.type === "lend") { kind = "담보 대출"; text = ["차주 ", who(x.other), " · 담보 " + U.int(x.units) + "단위 · 상환액 " + m(x.repay) + " · 기한 " + U.kstDate(x.due)]; amt = minus(m(x.usdc)); }
      else if (x.type === "repaid") { kind = x.asOwner ? "담보 상환" : "상환 수취"; text = [x.asOwner ? "대주 " : "차주 ", who(x.other), " · 담보 " + U.int(x.units) + "단위 해제"]; amt = x.asOwner ? minus(m(x.usdc)) : plus(m(x.usdc)); }
      else if (x.type === "foreclosed") { kind = x.asOwner ? "담보 집행" : "담보 취득"; text = [x.asOwner ? "대주 " : "차주 ", who(x.other), x.asOwner ? " 앞으로 이전" : " 담보분 이전받음"]; units = x.asOwner ? minus(U.int(x.units)) : plus(U.int(x.units)); }
      else if (x.type === "released") { kind = "담보 해제"; text = [x.asOwner ? "대주 " : "차주 ", who(x.other), " · " + U.int(x.units) + "단위"]; }
      return h("tr", null, h("td", null, U.kst(x.time)), h("td", null, h("b", null, kind)), h("td", { class: "wrapok" }, text), h("td", { class: "n" }, units), h("td", { class: "n" }, amt), h("td", null, U.txl(x.sig)));
    });
    U.fill("h-sum", W.history.length + "건");
    U.fill("h-rows", rows.length ? rows : h("tr", null, h("td", { colspan: 6, class: "dim" }, "거래 없음")));

    // 청약 내역: 처리 결과는 이벤트로 구분한다(계정의 settled는 수령과 환불을 가리지 못한다)
    U.fill("s-rows", W.subs.length ? W.subs.map((s) => {
      const o = R.offerings.find((x) => x.round === s.round);
      const got = W.history.find((x) => x.type === "units" && x.round === s.round), back = W.history.find((x) => x.type === "refund" && x.round === s.round);
      const at = W.history.find((x) => x.type === "subscribe" && x.round === s.round);
      return h("tr", null, h("td", null, s.round + "회차"), h("td", { class: "n" }, U.usdc(s.amount, 2)),
        h("td", null, h("span", { class: "tag " + (o.status === 1 ? "ok" : "warn") }, o.status === 1 ? "성사" : o.status === 2 ? "무산" : "진행")),
        h("td", null, got ? U.int(got.units) + "단위 수령" : back ? "환불" + (back.self ? "" : "(대리 실행)") : s.settled ? "처리됨" : "미결"),
        h("td", null, at ? U.kst(at.time) : "–"), h("td", null, U.addr(s.account, 8)));
    }) : h("tr", null, h("td", { colspan: 6, class: "dim" }, "청약 없음")));
    U.fill("s-sum", W.subs.length + "건 · 미결 " + W.subs.filter((s) => !s.settled).length + "건");

    U.fill("a-rows", R.assets.map((a) => h("tr", null, h("td", null, a.id + "호"), h("td", null, h("span", { class: "nm" }, assetName(a, false)), h("span", { class: "chainname" }, a.name)), h("td", null, KIND[a.kind]), h("td", null, U.kstDate(a.addedAt)), h("td", null, U.addr(a.account)))));
  }

  function renderState() {
    const c = S.cfg, i = S.inv, due = U.claimable(i, c);
    U.fill("c-elig", h("span", { class: "tag " + (i.eligible ? "ok" : "no") }, i.eligible ? "승인" : "취소"));
    U.fill("c-jur", String(i.jurisdiction), JUR[i.jurisdiction] ? h("span", { class: "dim", style: "font-weight:400" }, " " + JUR[i.jurisdiction]) : null);
    U.fill("c-pledge", S.pledgeOpen ? [h("span", { class: "tag warn" }, "설정 중"), U.acct(W.pledge)] : "없음");
    U.fill("c-src", S.live ? "현재 상태 devnet 실시간 · 이력 " + U.kstDate(Date.parse(R.builtAt) / 1000) + " 기준" : "현재 상태·이력 " + U.kst(Date.parse(R.builtAt) / 1000) + " KST 기준");

    U.fill("k-units", U.int(i.units), h("small", null, "단위"));
    U.fill("k-units-s", "액면 " + U.usdcShort(i.units * c.unitPrice) + " USDC · 단가 " + U.usdcShort(c.unitPrice));
    U.fill("k-share", U.pct(i.units, c.issuedUnits, 2));
    U.fill("k-share-s", "발행 " + U.int(c.issuedUnits) + "단위 기준");
    U.fill("k-limit", U.int(i.units), h("small", null, "/ " + U.int(c.maxUnitsPerHolder) + "단위 · " + U.pct(i.units, c.maxUnitsPerHolder, 1)));
    const bar = document.getElementById("k-limit-bar");
    bar.className = "bar" + (i.units >= c.maxUnitsPerHolder ? " full" : "");
    bar.firstElementChild.style.width = Math.min(100, Number(i.units * 1000n / c.maxUnitsPerHolder) / 10) + "%";
    U.fill("k-pending", U.money(due), h("small", null, "USDC"));
    U.fill("k-pending-s", "분배 금고 ", U.acct(R.distVault));
    const paid = W.history.filter((x) => x.type === "payout");
    U.fill("k-claimed", U.money(i.claimed));
    U.fill("k-claimed-s", paid.length ? "수령 " + paid.length + "회 · 최근 " + U.kstDate(paid[0].time) : "수령 이력 없음");
    U.fill("k-usdc", S.usdc == null ? "–" : U.money(S.usdc));
    U.fill("k-usdc-s", "devnet 시험용 토큰 ", U.acct(W.usdcAta));
  }

  async function readLive() {
    try {
      const r = await U.readAccounts([R.configAddr, W.investor, W.usdcAta, W.pledge, R.check.report, R.check.record]);
      const [cfg, inv, usdc, pledge, rep, rec] = r.data;
      if (!cfg || !inv) throw new Error("계정 없음");
      S = { live: true, cfg: U.parseConfig(cfg), inv: U.parseInvestor(inv), usdc: usdc ? U.tokenAmount(usdc) : null, pledgeOpen: !!pledge, reportHash: rep ? U.hex(rep.subarray(16, 48)) : null, recordAmount: rec ? U.u64(rec, 16) : null };
      U.setConn("live", r.slot);
    } catch (e) { U.setConn("saved"); }
    renderState();
  }

  // 분배금 받기: 서명 없는 모의 실행
  let seq = 0;
  async function claim() {
    const my = ++seq, out = document.getElementById("claim-out"), btn = document.getElementById("claim");
    const show = (cls, ...kids) => { if (my !== seq) return; out.hidden = false; out.className = "out " + cls; out.replaceChildren(...kids.flat(Infinity).filter((k) => k != null)); };
    btn.disabled = true; show("", "분배금 수령 · 모의 실행 중");
    try {
      const r = await U.simulate("claim_distribution", new Uint8Array(0), { owner: W.wallet, config: R.configAddr, investor: W.investor, usdc_mint: R.config.usdcMint, owner_usdc: W.usdcAta, dist_vault: R.distVault, token_program: U.TOK }, W.wallet);
      if (r.ok) {
        const ev = r.events.DistributionClaimed, amt = ev ? U.u64(ev, 40) : null, calc = U.claimable(S.inv, S.cfg);
        show("ok", h("span", null, h("b", null, "통과"), amt == null ? " · 수령 승인" : [" · 수령 예정 ", h("b", null, U.usdc(amt, 6) + " USDC"), amt === calc ? " · 화면 값과 일치" : " · 화면 값 " + U.usdc(calc, 6) + "과 불일치"]),
          h("br"), h("span", { class: "dim" }, "프로그램 응답 · 모의 실행(전송 없음)"));
      } else show("no", h("span", null, h("b", null, "거절"), " · " + ((U.reasons && U.reasons[r.code]) || r.code || "거래 실패")),
          h("br"), h("span", { class: "dim" }, "프로그램 응답 " + (r.code || "") + " · 모의 실행(전송 없음)"));
    } catch (e) { show("no", h("b", null, "실행 못 함"), " · devnet 응답 없음 · 잠시 뒤 다시 시도 ", h("span", { class: "mono" }, String(e.message || e))); }
    if (my === seq) btn.disabled = false;
  }

  // 분배 근거 대조: 파일 해시와 산식 금액을 브라우저에서 계산해 체인 값과 견준다
  let fileBytes = U.bytes(R.check.b64), fileName = R.check.file.split("/").pop(), vseq = 0;
  function formulaOf(u) {
    const C = R.check, text = new TextDecoder("latin1").decode(u);
    const lines = text.split("\n"), kwh = lines.reduce((t, l) => t + Number(l.split(",")[2]), 0);
    const revenue = kwh * C.priceKrwPerKwh, opex = (C.kw * C.opexKrwPerKwYear) / 12, v = Math.round(((revenue - opex) / C.krwPerUsd) * 1e6);
    return { rows: lines.length, kwh, krw: Math.round(revenue - opex), usdc: Number.isFinite(v) ? BigInt(v) : null };
  }
  async function verify() {
    const my = ++vseq, C = R.check;
    const local = await U.sha256(fileBytes), f = formulaOf(fileBytes);
    if (my !== vseq) return;
    const sameHash = S.reportHash != null && local === S.reportHash, sameAmt = f.usdc != null && S.recordAmount != null && f.usdc === S.recordAmount;
    const two = (s) => (s ? [s.slice(0, 32), h("br"), s.slice(32)] : "읽지 못함");
    const verdict = (ok) => h("span", { class: "tag " + (ok ? "ok" : "no") }, ok ? "일치" : "불일치");
    U.fill("v-src", S.live ? "체인 값 devnet 실시간" : "체인 값 " + U.kstDate(Date.parse(R.builtAt) / 1000) + " 기준");
    U.fill("v-grid",
      h("div", { class: "hd" }, "자료 해시", h("span", { class: "dim", style: "font-weight:400" }, "보고 뒤 파일 변경 여부 · " + fileName + " · SHA-256"), verdict(sameHash)),
      h("div", { class: "k" }, "파일"), h("div", { class: "v", style: "white-space:normal" }, two(local)), h("div", null, U.link("../../" + C.file, "자료")),
      h("div", { class: "k" }, "체인 보고"), h("div", { class: "v", style: "white-space:normal" }, two(S.reportHash)), h("div", null, U.acct(C.report)),
      h("div", { class: "hd" }, "분배 금액", h("span", { class: "dim", style: "font-weight:400" }, "파일로 다시 계산한 값과 체인 기록 · USDC"), verdict(sameAmt)),
      h("div", { class: "k" }, "다시 계산"), h("div", { class: "v amt" }, f.usdc == null ? "계산 못 함" : U.usdc(f.usdc, 6)), h("div", null),
      h("div", { class: "k" }, "체인 기록"), h("div", { class: "v amt" }, S.recordAmount == null ? "읽지 못함" : U.usdc(S.recordAmount, 6)), h("div", null, U.acct(C.record)));
    const n = (x, dp) => x.toLocaleString("ko-KR", { minimumFractionDigits: dp, maximumFractionDigits: dp });
    U.fill("v-formula", f.usdc == null ? "이 파일에서 발전량 합계 읽기 실패" :
      ["1월 발전량 " + n(f.kwh, 2) + "kWh × 단가 " + C.priceKrwPerKwh + "원", h("br"), "− 운영비 " + C.kw + "kW × 연 " + n(C.opexKrwPerKwYear, 0) + "원 ÷ 12 = " + n(f.krw, 0) + "원", h("br"), "÷ 환율 " + n(C.krwPerUsd, 1) + "원/달러 = " + U.usdc(f.usdc, 6) + " USDC", h("br"), h("span", { class: "dim" }, "시범 분배 · 신항 기존 " + C.kw + "kW 발전소 1월 영업현금(세전)")]);
  }

  document.getElementById("claim").addEventListener("click", claim);
  document.getElementById("v-run").addEventListener("click", async () => { await readLive(); verify(); });
  document.getElementById("v-file").addEventListener("change", async (e) => {
    const f = e.target.files[0]; if (!f) return;
    fileBytes = new Uint8Array(await f.arrayBuffer()); fileName = f.name; verify();
  });

  renderStatic(); renderState(); U.setConn("wait");
  verify().then(readLive).then(verify).then(() => { if (location.hash === "#sim") claim(); }); // #sim: 열자마자 받기 단추를 누른다(확인·촬영용)
})();
