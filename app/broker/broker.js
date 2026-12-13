(function () {
  var N = 5, cur = 1;
  var stage = document.getElementById('stage');
  var dots = document.querySelectorAll('#dots a');

  function fit() {
    var s = Math.min(1, window.innerHeight / 900, window.innerWidth / 410);
    stage.style.transform = 'scale(' + s + ')';
    stage.style.top = Math.max(0, (window.innerHeight - 896 * s) / 2) + 'px';
  }

  function show(n, y) {
    cur = Math.max(1, Math.min(N, n));
    for (var i = 1; i <= N; i++) {
      document.getElementById('v' + i).classList.toggle('on', i === cur);
      dots[i - 1].classList.toggle('on', i === cur);
    }
    var sc = document.querySelector('#v' + cur + ' .scroll');
    if (sc) sc.scrollTop = y || 0;
    if (cur === 5) document.getElementById('doneamt').textContent = (val() ? val().toLocaleString('ko-KR') : '0') + '원';
  }

  function fromHash() {
    var m = /^#(\d)(?:\/(\d+))?/.exec(location.hash);
    show(m ? +m[1] : 1, m && m[2] ? +m[2] : 0);
  }

  function go(n) {
    if (n < 1 || n > N) return;
    if (location.hash === '#' + n) show(n); else location.hash = '#' + n;
  }

  document.addEventListener('click', function (e) {
    var t = e.target.closest('[data-go]');
    if (t) { e.stopPropagation(); go(+t.getAttribute('data-go')); }
  });
  document.addEventListener('keydown', function (e) {
    if (e.target.tagName === 'INPUT' && e.target.type !== 'checkbox') return;
    if (e.key === 'ArrowRight') go(cur + 1);
    else if (e.key === 'ArrowLeft') go(cur - 1);
    else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      var sc = document.querySelector('#v' + cur + ' .scroll');
      if (sc) sc.scrollBy({ top: e.key === 'ArrowDown' ? 220 : -220, behavior: 'smooth' });
      e.preventDefault();
    }
  });
  window.addEventListener('hashchange', fromHash);
  window.addEventListener('resize', fit);

  /* 기초자산 실적 차트: docs/결선발표.html 4쪽 차트의 막대 값 */
  var years = [2013, 2014, 2015, 2016, 2017, 2018, 2019, 2020, 2021, 2022, 2023, 2024, 2025];
  var mwh = [122.5, 115.7, 116.9, 111.8, 122.3, 105.3, 117.8, 107.2, 109.8, 102.8, 84.1, 110.7, 112.4];
  var label = { 2013: '122.5', 2023: '84.1', 2025: '112.4' };
  var W = 358, H = 178, x0 = 26, base = 140, top = 22, bw = 15, step = (W - x0 - 4) / years.length;
  var k = (base - top) / 130;
  var s = '<svg viewBox="0 0 ' + W + ' ' + H + '" font-family="Pretendard, Apple SD Gothic Neo, sans-serif">';
  [0, 40, 80, 120].forEach(function (v) {
    var y = base - v * k;
    s += '<line x1="' + x0 + '" x2="' + W + '" y1="' + y + '" y2="' + y + '" stroke="' + (v ? '#eceef0' : '#3d434a') + '" stroke-width="' + (v ? 1 : 1) + '"/>';
    s += '<text x="' + (x0 - 5) + '" y="' + (y + 3.5) + '" font-size="10" fill="#767d86" text-anchor="end">' + v + '</text>';
  });
  years.forEach(function (yr, i) {
    var x = x0 + step * i + (step - bw) / 2, h = mwh[i] * k, cx = x + bw / 2;
    var fill = yr === 2023 ? '#c8541c' : yr === 2022 ? '#e6b199' : '#00854a';
    s += '<rect x="' + x.toFixed(1) + '" y="' + (base - h).toFixed(1) + '" width="' + bw + '" height="' + h.toFixed(1) + '" fill="' + fill + '"/>';
    if (label[yr]) s += '<text x="' + cx.toFixed(1) + '" y="' + (base - h - 5).toFixed(1) + '" font-size="10.5" font-weight="700" fill="#191c20" text-anchor="middle">' + label[yr] + '</text>';
    s += '<text x="' + cx.toFixed(1) + '" y="' + (base + 14) + '" font-size="10" fill="#767d86" text-anchor="middle">' + (i % 3 === 0 ? yr : '’' + String(yr).slice(2)) + '</text>';
  });
  s += '<text x="' + W + '" y="' + (H - 3) + '" font-size="10" fill="#c8541c" text-anchor="end">2022.7~2023.10 출력 약 2할 저하</text>';
  s += '</svg>';
  document.getElementById('chart').innerHTML = s;

  /* 상세 탭 */
  var s3 = document.getElementById('s3'), tabs = document.querySelectorAll('#dtabs a');
  tabs.forEach(function (a) {
    a.addEventListener('click', function () {
      var sec = document.getElementById(a.getAttribute('data-sec'));
      s3.scrollTo({ top: sec.offsetTop - 50, behavior: 'smooth' });
    });
  });
  s3.addEventListener('scroll', function () {
    var on = 0;
    tabs.forEach(function (a, i) {
      if (document.getElementById(a.getAttribute('data-sec')).offsetTop - 60 <= s3.scrollTop) on = i;
    });
    if (s3.scrollTop + s3.clientHeight >= s3.scrollHeight - 2) on = tabs.length - 1;
    tabs.forEach(function (a, i) { a.classList.toggle('on', i === on); });
  });

  /* 청약 */
  var amt = document.getElementById('amt'), amtko = document.getElementById('amtko');
  function val() { return parseInt(amt.value.replace(/[^\d]/g, ''), 10) || 0; }
  function ko(n) {
    if (!n) return '0원';
    var eok = Math.floor(n / 1e8), man = Math.floor((n % 1e8) / 1e4), won = n % 1e4, p = [];
    if (eok) p.push(eok.toLocaleString('ko-KR') + '억');
    if (man) p.push(man.toLocaleString('ko-KR') + '만');
    if (won) p.push(won.toLocaleString('ko-KR'));
    return p.join(' ') + ' 원';
  }
  function setAmt(n) { amt.value = n ? n.toLocaleString('ko-KR') : ''; amtko.textContent = ko(n); }
  amt.addEventListener('input', function () { setAmt(Math.min(val(), 999999999999)); });
  document.querySelectorAll('.quick button').forEach(function (b) {
    b.addEventListener('click', function () {
      var add = +b.getAttribute('data-add');
      setAmt(add ? val() + add : 0);
    });
  });
  var cks = document.querySelectorAll('.agree .ck'), all = document.getElementById('ckall');
  all.addEventListener('change', function () { cks.forEach(function (c) { c.checked = all.checked; }); });
  cks.forEach(function (c) {
    c.addEventListener('change', function () {
      all.checked = Array.prototype.every.call(cks, function (x) { return x.checked; });
    });
  });
  var toast = document.getElementById('toast'), tt;
  function say(msg) {
    toast.textContent = msg; toast.classList.add('on');
    clearTimeout(tt); tt = setTimeout(function () { toast.classList.remove('on'); }, 1800);
  }
  document.getElementById('submit').addEventListener('click', function () {
    if (!val()) return say('가입 금액을 입력해 주세요');
    if (!all.checked) return say('필수 확인 항목을 모두 체크해 주세요');
    go(5);
  });
  document.getElementById('hist').addEventListener('click', function () { say('발표용 예시 화면입니다'); });

  /* 목록 거르기 */
  var chips = document.querySelectorAll('#chips a'), cards = document.querySelectorAll('#v2 .pcard');
  chips.forEach(function (c) {
    c.addEventListener('click', function () {
      var f = c.getAttribute('data-f'), n = 0;
      chips.forEach(function (x) { x.classList.toggle('on', x === c); });
      cards.forEach(function (p) {
        var ok = f === 'all' || p.getAttribute('data-type') === f;
        p.style.display = ok ? '' : 'none'; if (ok) n++;
      });
      document.getElementById('cnt').textContent = n;
    });
  });

  fit();
  fromHash();
})();
