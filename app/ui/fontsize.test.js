// fontsize.js 的行为测试（#24）：
// 覆盖边界夹取、普通鼠标滚轮与高精触控板累积步进、操作屏蔽条件、轻提示文案与缩放快捷键识别。
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";
import {
  FONT_MIN,
  FONT_MAX,
  FONT_DEFAULT,
  clampFontSize,
  stepFontSize,
  createWheelStepper,
  canAdjustFont,
  fontToastText,
  classifyZoomKey,
} from "./fontsize.js";

const here = dirname(fileURLToPath(import.meta.url));
const styleCss = readFileSync(join(here, "style.css"), "utf8")
  .replace(/\/\*[\s\S]*?\*\//g, (m) => m.replace(/[^\n]/g, " "));

function ruleBody(css, selector) {
  const escaped = selector.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const m = css.match(new RegExp(`(?:^|\\n)\\s*${escaped}\\s*\\{([^}]*)\\}`));
  return m ? m[1] : null;
}

test("字号范围与默认值符合规格（8..=20，默认 10）", () => {
  assert.equal(FONT_MIN, 8);
  assert.equal(FONT_MAX, 20);
  assert.equal(FONT_DEFAULT, 10);
});

test("clampFontSize：范围内四舍五入，越界夹取，非法类型回退默认 10", () => {
  assert.equal(clampFontSize(8), 8);
  assert.equal(clampFontSize(10), 10);
  assert.equal(clampFontSize(20), 20);
  assert.equal(clampFontSize(12.6), 13);
  assert.equal(clampFontSize(3), 8);
  assert.equal(clampFontSize(-20), 8);
  assert.equal(clampFontSize(21), 20);
  assert.equal(clampFontSize(999), 20);
  for (const bad of [null, undefined, "12", true, NaN, Infinity, -Infinity, {}]) {
    assert.equal(clampFontSize(bad), 10, `非法值 ${String(bad)} 应回退默认 10`);
  }
});

test("stepFontSize：按 1pt 步进并在边界停止", () => {
  assert.equal(stepFontSize(10, 1), 11);
  assert.equal(stepFontSize(10, -1), 9);
  assert.equal(stepFontSize(20, 1), 20);
  assert.equal(stepFontSize(8, -1), 8);
});

test("普通鼠标滚轮：上滚放大(+1)、下滚缩小(-1)，每格只进一档不留残差", () => {
  const w = createWheelStepper();
  // Windows 鼠标滚轮一格常见 deltaY = ±100 或 ±120
  assert.equal(w.feed(-100, 0, 1000), 1);
  assert.equal(w.feed(-120, 0, 1050), 1);
  assert.equal(w.feed(100, 0, 1100), -1);
  assert.equal(w.feed(120, 0, 1150), -1);
  // 连续 5 格 ±120 不该因为残差 20*5=100 冒出额外第 6 档
  let steps = 0;
  for (let i = 0; i < 5; i += 1) steps += w.feed(-120, 0, 2000 + i * 30);
  assert.equal(steps, 5);
});

test("行模式(deltaMode=1)与页模式(deltaMode=2)滚轮也能按档触发", () => {
  const w = createWheelStepper();
  assert.equal(w.feed(-3, 1, 1000), 1, "3 行上滚 = 放大一档");
  assert.equal(w.feed(3, 1, 1050), -1, "3 行下滚 = 缩小一档");
  assert.equal(w.feed(-1, 2, 1100), 1, "1 页上滚 = 放大一档");
});

test("高精触控板：细碎增量累积达阈值才进一档，不瞬间冲顶", () => {
  const w = createWheelStepper({ threshold: 90, idleMs: 400 });
  // 连续 8 次 -10（合计 -80 < 90）都不触发
  for (let i = 0; i < 8; i += 1) {
    assert.equal(w.feed(-10, 0, 1000 + i * 16), 0);
  }
  // 第 9 次 -10 达 -90 → 放大 1 档，随后清零重新累积
  assert.equal(w.feed(-10, 0, 1144), 1);
  assert.equal(w.feed(-10, 0, 1160), 0);
});

test("触控板反向或停顿超时后重置累积，不留死区或历史残量", () => {
  const w = createWheelStepper({ threshold: 90, idleMs: 400 });
  assert.equal(w.feed(-80, 0, 1000), 0);
  // 立刻反向：先清掉 -80 再记 +90，一格即触发缩小
  assert.equal(w.feed(90, 0, 1020), -1);
  // 停顿超过 idleMs：旧的 -80 作废，新来的 -20 不会叠加到 -100
  assert.equal(w.feed(-80, 0, 2000), 0);
  assert.equal(w.feed(-20, 0, 2500), 0);
});

test("canAdjustFont：内联编辑、拖动排序、外部改动弹层任一为真时屏蔽", () => {
  assert.equal(canAdjustFont({ editing: false, dragging: false, conflict: false }), true);
  assert.equal(canAdjustFont({ editing: true, dragging: false, conflict: false }), false);
  assert.equal(canAdjustFont({ editing: false, dragging: true, conflict: false }), false);
  assert.equal(canAdjustFont({ editing: false, dragging: false, conflict: true }), false);
});

test("fontToastText：默认 10pt 带（默认）标记，其余只报字号", () => {
  assert.equal(fontToastText(10), "字号 10pt（默认）");
  assert.equal(fontToastText(12), "字号 12pt");
  assert.equal(fontToastText(8), "字号 8pt");
  assert.equal(fontToastText(20), "字号 20pt");
});

test("classifyZoomKey：识别 Ctrl+0 复位与 Ctrl+± 原生缩放拦截", () => {
  assert.equal(classifyZoomKey({ ctrlKey: true, key: "0", code: "Digit0" }), "reset");
  assert.equal(classifyZoomKey({ ctrlKey: true, key: "0", code: "Numpad0" }), "reset");
  assert.equal(classifyZoomKey({ ctrlKey: true, key: "=", code: "Equal" }), "block");
  assert.equal(classifyZoomKey({ ctrlKey: true, key: "+", code: "NumpadAdd" }), "block");
  assert.equal(classifyZoomKey({ ctrlKey: true, key: "-", code: "Minus" }), "block");
  assert.equal(classifyZoomKey({ ctrlKey: true, key: "-", code: "NumpadSubtract" }), "block");
  assert.equal(classifyZoomKey({ ctrlKey: false, key: "0", code: "Digit0" }), null);
  assert.equal(classifyZoomKey({ ctrlKey: true, altKey: true, key: "0", code: "Digit0" }), null);
  assert.equal(classifyZoomKey({ ctrlKey: true, key: "z", code: "KeyZ" }), null);
});

test("样式表静态检查：字阶变量定义在 html 上（不污染深色主题 :root 配色块）", () => {
  const htmlBlock = ruleBody(styleCss, "html");
  assert.ok(htmlBlock, "style.css 应有独立的 html { ... } 字阶变量块");
  assert.match(htmlBlock, /--fs-body\s*:\s*10pt\s*;/);
  assert.match(htmlBlock, /--fs-header\s*:\s*calc\(var\(--fs-body\)\s*\+\s*1pt\)\s*;/);
  assert.match(htmlBlock, /--fs-sm\s*:\s*max\(8pt,\s*calc\(var\(--fs-body\)\s*-\s*1pt\)\)\s*;/);
  assert.match(htmlBlock, /--fs-sub\s*:\s*max\(8pt,\s*calc\(var\(--fs-body\)\s*-\s*1\.5pt\)\)\s*;/);
  assert.match(htmlBlock, /--lh-row\s*:/);
  assert.match(htmlBlock, /--lh-header\s*:/);
  assert.match(htmlBlock, /--box-size\s*:/);
});

test("样式表静态检查：主窗口与详情面板 34px 顶栏保持固定不随字号缩放", () => {
  const hdr = ruleBody(styleCss, "#hdr");
  assert.ok(hdr && /height:\s*34px/.test(hdr), "#hdr 高度必须保持 34px");
  for (const sel of ["#title", "#panel-title", "#panel-title-edit", "#panel-x", ".hbtn", ".hbtn svg"]) {
    const body = ruleBody(styleCss, sel);
    assert.ok(body, `找不到 ${sel} 规则`);
    assert.doesNotMatch(body, /var\(--fs-/, `${sel} 位于 34px 顶栏内，不应随字号缩放`);
  }
});

test("样式表静态检查：正文、分组、辅助界面按约定字阶联动，勾选框与把手自适应", () => {
  for (const sel of ["body", ".row-edit", ".drag-ghost", ".missing", ".empty-hint", "#conflict-title"]) {
    const body = ruleBody(styleCss, sel);
    assert.ok(body && /font-size:\s*var\(--fs-body\)/.test(body), `${sel} 应使用 var(--fs-body)`);
  }
  for (const sel of [".row.row-header .label", ".row-header .row-edit", ".drag-ghost-header"]) {
    const body = ruleBody(styleCss, sel);
    assert.ok(body && /font-size:\s*var\(--fs-header\)/.test(body), `${sel} 应使用 var(--fs-header)`);
  }
  for (const sel of [
    ".badge", ".drag-ghost-count", ".menu-item", "#notice",
    "#conflict-text", "#conflict-reason", "#conflict-btns button", ".pane-add", "#toast",
  ]) {
    const body = ruleBody(styleCss, sel);
    assert.ok(body && /font-size:\s*var\(--fs-sm\)/.test(body), `${sel} 应使用 var(--fs-sm)`);
  }
  assert.match(ruleBody(styleCss, "#toast .toast-sub") || "", /font-size:\s*var\(--fs-sub\)/);
  assert.match(ruleBody(styleCss, ".box") || "", /width:\s*var\(--box-size\)/);
  assert.match(ruleBody(styleCss, ".row .label") || "", /line-height:\s*var\(--lh-row\)/);
  assert.match(ruleBody(styleCss, ".badge") || "", /height:\s*var\(--lh-row\)/);
  assert.match(ruleBody(styleCss, ".drag-handle") || "", /top:\s*calc\(/);
  assert.match(ruleBody(styleCss, ".plus-add") || "", /top:\s*calc\(/);
});
