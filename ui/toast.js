/* 拦截通知窗：由 Rust 侧通过事件推送内容，窗口本身不做任何逻辑判断 */
(function () {
  const $ = (id) => document.getElementById(id);
  const card = $('card');
  let hideTimer = null;
  let raf = null;

  function esc(s) {
    return String(s == null ? '' : s).replace(/[&<>"']/g, (c) => ({
      '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;',
    }[c]));
  }

  // 后端发来的界面语言（"en" / "zh"）。页面里的兜底文案也跟着它走 ——
  // 以前这里写死中文，英文界面偶尔会闪一句"正在关闭…"。
  let LANG = 'zh';
  const zh = (a, b) => (LANG === 'en' ? b : a);

  function render(p) {
    if (p.lang) LANG = p.lang === 'en' ? 'en' : 'zh';
    // 后端会传 app / site / warn 三种。以前只认 site，其余一律当 app，
    // 于是"自律时段内禁止退出"这条警告会显示成"拦截了某个应用"。
    const kind = p.kind === 'warn' ? 'warn' : (p.kind === 'site' ? 'site' : 'app');
    $('ico').className = 'ico ' + kind;
    $('ico').textContent = kind === 'site' ? zh('网', 'W') : (kind === 'warn' ? '!' : '王');
    $('title').textContent = p.title || zh('已被拦截', 'Blocked');
    $('sub').innerHTML = p.body || zh('正在关闭…', 'Closing…');
    $('tag').textContent = p.tag
      || (kind === 'site'
        ? zh('网页自律规则', 'Website rule')
        : (kind === 'warn' ? zh('自律提醒', 'Discipline notice') : zh('应用自律规则', 'App rule')));
  }

  function play(secs) {
    card.classList.remove('in');
    // 强制回流，让动画能重放
    void card.offsetWidth;
    card.classList.add('in');

    const total = Math.max(1, secs || 4) * 1000;
    const start = performance.now();
    const bar = $('bar');
    cancelAnimationFrame(raf);
    const step = (t) => {
      const p = Math.min(1, (t - start) / total);
      bar.style.transform = `scaleX(${1 - p})`;
      if (p < 1) raf = requestAnimationFrame(step);
    };
    raf = requestAnimationFrame(step);

    clearTimeout(hideTimer);
    hideTimer = setTimeout(() => card.classList.remove('in'), Math.max(600, total - 260));
  }

  // Tauri 事件（如果注入了 withGlobalTauri）
  const api = window.__TAURI__;
  if (api && api.event && api.event.listen) {
    api.event.listen('kof-toast', (e) => {
      const p = e.payload || {};
      render(p);
      play(p.secs);
    });
  }

  // 兜底：URL 参数（万一事件通道不可用）
  const q = new URLSearchParams(location.search);
  if (q.get('title')) {
    render({ kind: q.get('kind'), title: q.get('title'), body: q.get('body'), tag: q.get('tag') });
    play(+(q.get('secs') || 4));
  }
})();
