#!/usr/bin/env python3
"""模块依赖图自检：`src-tauri/src/*.rs` 之间不许有环。

为什么需要这道闸
----------------
Rust 允许模块互相 `use`，所以循环依赖**编译得过**、测试也全绿，
它不会以任何方式报错 —— 代价全是人读代码时的：想改 A 必须先看懂 B，
想单测 B 又得先把 A 的状态造出来，最后谁也不敢动，文件越堆越大。

这一版之前就是这么烂掉的：47 个模块里有 29 个连成一个巨环，
`mask`（窗口遮罩）要依赖 `cmds`（命令层），`sleep`（锁屏）要依赖 `guard`（守护），
`focus`（专注）和 `distract`（分心）互相依赖。拆完之后加这道闸，防止长回去。

判定规则
--------
1. 不许有环（含自引用）。
2. `LEAVES` 里的模块出度必须为 0 —— 它们是地基，一旦开始依赖别人，
   下一个环就从它们身上长出来。

只看**生产代码**：`#[cfg(test)]` 之后的内容会被整段剥掉，
测试里 `use crate::cfg` 是正常的，不该算进依赖图。

跑法：`python tools/check_modules.py`（退出码 0 = 干净）
"""
import os
import re
import sys
from collections import defaultdict

ROOT = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'src-tauri', 'src'))

# 地基模块：必须保持"只被别人用，自己不依赖别人"
LEAVES = ['model', 'proc', 'paths', 'version']

USE_RE = re.compile(r'\buse\s+crate::([a-z0-9_]+)')
PATH_RE = re.compile(r'\bcrate::([a-z0-9_]+)::')


def build_graph():
    """节点名 = 相对路径去掉 .rs 并把 / 换成 ::（`cmds/app.rs` → `cmds::app`）。

    必须递归：只扫顶层的话，`cmds/*.rs` 这类子模块对闸门是隐形的 ——
    环可以整整齐齐地藏在里面，报告还是绿的。
    """
    files = []
    for dirpath, _dirs, names in os.walk(ROOT):
        for n in names:
            if n.endswith('.rs'):
                rel = os.path.relpath(os.path.join(dirpath, n), ROOT)
                files.append(rel.replace('\\', '/'))
    mods = {f[:-3].replace('/', '::') for f in files}

    # 最长前缀匹配：`crate::cmds::app::foo` 应该落到 `cmds::app` 而不是 `cmds`
    def resolve(parts):
        for k in range(len(parts), 0, -1):
            cand = '::'.join(parts[:k])
            if cand in mods:
                return cand
        return None

    edges = defaultdict(set)
    for rel in files:
        me = rel[:-3].replace('/', '::')
        txt = open(os.path.join(ROOT, rel), encoding='utf-8').read()
        # 先剥测试块：后面几步会改写字符串/注释，顺序反过来就剥不掉了
        txt = re.sub(r'#\[cfg\(test\)\][\s\S]*$', '', txt)
        txt = re.sub(r'//[^\n]*', '', txt)
        txt = re.sub(r'/\*.*?\*/', '', txt, flags=re.S)
        txt = re.sub(r'"(?:[^"\\]|\\.)*"', '""', txt)

        for m in re.finditer(r'\bcrate::([a-z0-9_:]+)', txt):
            t = resolve(m.group(1).split('::'))
            if t and t != me:
                edges[me].add(t)

        # `use super::*` 这类：子模块依赖它的父模块
        if '::' in me and re.search(r'\b(?:use|super::)', txt):
            if re.search(r'\buse\s+super::', txt) or re.search(r'\bsuper::', txt):
                parent = me.rsplit('::', 1)[0]
                if parent in mods and parent != me:
                    edges[me].add(parent)
    return mods, edges


def find_cycles(mods, edges):
    """Tarjan 强连通分量。返回 (环列表, 自引用列表)。"""
    index, low, onstack, stack = {}, {}, {}, []
    sccs, counter = [], [0]
    sys.setrecursionlimit(10000)

    def visit(v):
        index[v] = low[v] = counter[0]
        counter[0] += 1
        stack.append(v)
        onstack[v] = True
        for w in sorted(edges[v]):
            if w not in index:
                visit(w)
                low[v] = min(low[v], low[w])
            elif onstack.get(w):
                low[v] = min(low[v], index[w])
        if low[v] == index[v]:
            comp = []
            while True:
                w = stack.pop()
                onstack[w] = False
                comp.append(w)
                if w == v:
                    break
            sccs.append(comp)

    for m in sorted(mods):
        if m not in index:
            visit(m)

    cycles = [sorted(c) for c in sccs if len(c) > 1]
    selfloops = [c[0] for c in sccs if len(c) == 1 and c[0] in edges[c[0]]]
    return cycles, selfloops


def main():
    if not os.path.isdir(ROOT):
        print('找不到源码目录：%s' % ROOT)
        return 2

    mods, edges = build_graph()
    cycles, selfloops = find_cycles(mods, edges)

    problems = []

    for c in sorted(cycles, key=len, reverse=True):
        s = set(c)
        print('✗ 环（%d 个模块）：%s' % (len(c), ' ↔ '.join(sorted(c))))
        for a in sorted(c):
            outs = sorted(x for x in edges[a] if x in s)
            if outs:
                print('    %s → %s' % (a, ', '.join(outs)))
        print('    修法：把"被反向依赖"的那个纯函数挪到更底层的模块。')
        print('    例：sleep 需要 exit_blocked_at → 判定搬到 discipline；')
        print('        focus 需要 segment_bounds → 时间表计算搬到 sched。')
        problems.append('环 %s' % ' ↔ '.join(sorted(c)))

    for m in selfloops:
        print('✗ %s.rs 依赖了自己' % m)
        problems.append('自引用 %s' % m)

    for m in LEAVES:
        if m not in mods:
            continue
        if edges[m]:
            print('✗ 地基模块 %s 不该依赖别人，现在依赖了：%s' % (m, ', '.join(sorted(edges[m]))))
            problems.append('地基 %s 有出边' % m)

    total = sum(len(v) for v in edges.values())
    if problems:
        print('')
        print('模块依赖图：%d 个模块 / %d 条边，%d 个问题' % (len(mods), total, len(problems)))
        return 1

    print('模块依赖图：%d 个模块 / %d 条边 · 无环 · 地基模块干净' % (len(mods), total))
    print('✅ 模块依赖无环')
    return 0


if __name__ == '__main__':
    sys.exit(main())
