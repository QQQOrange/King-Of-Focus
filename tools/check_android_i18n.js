#!/usr/bin/env node
/**
 * Android 侧国际化闸：找出「没走 Loc.p / Loc.t 的硬编码中文」。
 *
 * 桌面端有 `check_i18n.js` 管着 842 条文案，Android 端一直没人管 ——
 * 于是英文界面里时不时冒出一句中文，而所有测试都是绿的（因为没人测）。
 * 这道闸的作用不是"立刻清零"，而是**只减不增**：
 * 当前基线记在 BASELINE 里，新增一处硬编码中文就会红。
 * 每清掉一批就把 BASELINE 调小，数字就再也回不去了。
 *
 * 判定方式
 * --------
 * 按字符扫，维护括号深度。遇到 `Loc.p(` / `Loc.t(` 就记下它的深度，
 * 该调用内部的字符串一律豁免（**跨行也算** —— 逐行正则会把
 * `Loc.p(\n  "en",\n  "中文"\n)` 的第二行误报成硬编码）。
 *
 * 不算进计数：
 *   - 注释（`//`、`/* *\/`）
 *   - 日志调用里的字符串（`Log.` / `println`，用户看不到）
 *   - 只有标点符号的串（`"｜"`、`"·"`）
 *
 * 跑法：`node tools/check_android_i18n.js`（退出码 0 = 没有新增）
 */
'use strict';
const fs = require('fs');
const path = require('path');

const root = path.resolve(__dirname, '..');
const srcDir = path.join(root, 'android', 'app', 'src', 'main', 'java');

// 只减不增：清掉一批就把这个数字调小。
//
// 783 是 2026-12-08 实测出来的真实数字（不是目标值）。Android 端从来没有
// i18n 闸门，`Loc.p` 是后来才加的语言层，大量 core/ 里的提示语还是中文硬编码。
// 一次翻完 783 句不现实，但**不能再涨**是必须的 —— 这道闸管的就是这件事。
const BASELINE = 783;

const CJK = /[\u3400-\u9fff\uf900-\ufaff]/;
const ONLY_PUNCT = /^[\s\u3000-\u303f\uff00-\uffef·｜—…]+$/;

function walk(dir, out) {
  if (!fs.existsSync(dir)) return out;
  for (const ent of fs.readdirSync(dir, { withFileTypes: true })) {
    const p = path.join(dir, ent.name);
    if (ent.isDirectory()) walk(p, out);
    else if (ent.name.endsWith('.kt')) out.push(p);
  }
  return out;
}

/** 扫一个文件，返回 [{line, text}] */
function scan(text) {
  const hits = [];
  let depth = 0;
  const locDepths = []; // 进入 Loc.p/Loc.t 时的深度
  let line = 1;
  let i = 0;

  const bump = (s) => {
    for (const ch of s) if (ch === '\n') line++;
  };

  while (i < text.length) {
    const c = text[i];

    // 注释
    if (c === '/' && text[i + 1] === '/') {
      const j = text.indexOf('\n', i);
      const end = j < 0 ? text.length : j;
      i = end;
      continue;
    }
    if (c === '/' && text[i + 1] === '*') {
      const j = text.indexOf('*/', i + 2);
      const end = j < 0 ? text.length : j + 2;
      bump(text.slice(i, end));
      i = end;
      continue;
    }

    // 字符串
    if (c === '"') {
      const triple = text.startsWith('"""', i);
      const q = triple ? '"""' : '"';
      let j = i + q.length;
      while (j < text.length) {
        if (text[j] === '\\') { j += 2; continue; }
        if (text.startsWith(q, j)) { j += q.length; break; }
        j++;
      }
      const raw = text.slice(i, j);
      const insideLoc = locDepths.length > 0;
      const body = raw.slice(q.length, raw.length - q.length);
      if (!insideLoc && CJK.test(body) && !ONLY_PUNCT.test(body)) {
        // 日志里的中文不算：往回看同一行前缀
        const lineStart = text.lastIndexOf('\n', i) + 1;
        const prefix = text.slice(lineStart, i);
        if (!/\bLog\.[vdiew]\(|\bprintln\(|\bprintStackTrace\(/.test(prefix)) {
          hits.push({ line, text: raw.slice(0, 60) });
        }
      }
      bump(raw);
      i = j;
      continue;
    }

    // Loc.p( / Loc.t( —— 记下深度
    if (c === 'L' && /^Loc\.(p|t)\(/.test(text.slice(i, i + 8))) {
      locDepths.push(depth + 1);
      i += 6; // 跳过 "Loc.p("
      depth += 1;
      continue;
    }

    if (c === '(') depth++;
    else if (c === ')') {
      depth--;
      while (locDepths.length && depth < locDepths[locDepths.length - 1]) locDepths.pop();
    } else if (c === '\n') line++;

    i++;
  }
  return hits;
}

const files = walk(srcDir, []);
const hits = [];
for (const f of files) {
  const rel = path.relative(root, f).replace(/\\/g, '/');
  for (const h of scan(fs.readFileSync(f, 'utf8'))) hits.push({ file: rel, ...h });
}

const total = hits.length;
console.log('Android 硬编码中文：%d 处（基线 %d）', total, BASELINE);
if (total > BASELINE) {
  console.log('');
  console.log('新增了 %d 处没走 Loc.p 的中文，英文界面里会直接冒出来：', total - BASELINE);
  for (const h of hits.slice(0, 40)) console.log('  %s:%d  %s', h.file, h.line, h.text);
  if (total > 40) console.log('  … 还有 %d 处', total - 40);
  console.log('');
  console.log('修法：`Text("确定")` → `Text(Loc.p("OK", "确定"))`（英文在前，中文在后）。');
  process.exit(1);
}
if (total < BASELINE) {
  console.log('比基线少了 %d 处 —— 把 BASELINE 改成 %d，别让它涨回去。', BASELINE - total, total);
}
console.log('✅ Android 硬编码中文没有增加');
process.exit(0);
