/* 字号调整的纯逻辑与 DOM 落点（#24）。
   范围与默认值与 Rust 侧 font.rs 一致（8..=20pt，默认 10pt）。
   纯函数可直接在 node --test 下测：边界夹取、普通鼠标滚轮 / 高精触控板累积步进、
   操作屏蔽条件、轻提示文案、缩放快捷键识别。 */
'use strict';

export const FONT_MIN = 8;
export const FONT_MAX = 20;
export const FONT_DEFAULT = 10;
export const WHEEL_THRESHOLD = 90;   // 普通鼠标一格 100~120px 一次触发；触控板小增量累积达阈值进一档
export const WHEEL_IDLE_MS = 400;    // 停手超此时长清空残余累积，避免几分钟前的轻滑影响下一次
export const FONT_TOAST_MS = 1000;   // 调整/复位后的底部轻提示停留时长

/** 把输入夹回 [8, 20] 的整数 pt；非法类型回退默认 10。 */
export function clampFontSize(raw) {
  if (typeof raw !== 'number' || !Number.isFinite(raw)) return FONT_DEFAULT;
  const n = Math.round(raw);
  if (n < FONT_MIN) return FONT_MIN;
  if (n > FONT_MAX) return FONT_MAX;
  return n;
}

/** 按步进方向（+1 放大 / -1 缩小）计算下一档字号并夹回边界。 */
export function stepFontSize(current, delta) {
  return clampFontSize(clampFontSize(current) + delta);
}

/** 兼容普通鼠标滚轮与高精触控板的累积步进器。
    返回 +1（上滚放大）、-1（下滚缩小）或 0（尚未达阈值）。
    每次触发后清零累积，避免鼠标滚轮 ±120 留下残差在若干格后意外多跳一档。 */
export function createWheelStepper({ threshold = WHEEL_THRESHOLD, idleMs = WHEEL_IDLE_MS } = {}) {
  let acc = 0;
  let lastTime = 0;

  function reset() {
    acc = 0;
    lastTime = 0;
  }

  function feed(deltaY, deltaMode = 0, now = Date.now()) {
    if (typeof deltaY !== 'number' || !Number.isFinite(deltaY) || deltaY === 0) return 0;
    // deltaMode: 0=px, 1=line(~32px), 2=page(~100px)
    const dy = deltaMode === 1 ? deltaY * 32 : deltaMode === 2 ? deltaY * 100 : deltaY;
    if (lastTime && now - lastTime > idleMs) acc = 0;
    if (acc !== 0 && Math.sign(acc) !== Math.sign(dy)) acc = 0;
    lastTime = now;
    acc += dy;
    if (Math.abs(acc) < threshold) return 0;
    const step = acc < 0 ? 1 : -1;
    acc = 0;
    return step;
  }

  return { feed, reset };
}

/** 内联编辑、拖动排序或外部改动弹层打开时屏蔽字号调整。 */
export function canAdjustFont({ editing = false, dragging = false, conflict = false } = {}) {
  return !editing && !dragging && !conflict;
}

/** 底部轻提示文案：默认 10pt 附「（默认）」标记。 */
export function fontToastText(size) {
  const s = clampFontSize(size);
  return s === FONT_DEFAULT ? `字号 ${s}pt（默认）` : `字号 ${s}pt`;
}

/** 识别浏览器缩放快捷键：
    - Ctrl+0 / Numpad0 → 'reset'（主窗口复位字号，面板只拦截）
    - Ctrl++ / Ctrl+= / Ctrl+- → 'block'（两窗均拦截，避免触发原生页面缩放）
    - 其余 → null */
export function classifyZoomKey(e) {
  if (!e || !(e.ctrlKey || e.metaKey) || e.altKey) return null;
  if (e.key === '0' || e.code === 'Digit0' || e.code === 'Numpad0') return 'reset';
  if (
    e.key === '+' || e.key === '=' || e.key === '-' || e.key === '_'
    || e.code === 'Equal' || e.code === 'Minus' || e.code === 'NumpadAdd' || e.code === 'NumpadSubtract'
  ) {
    return 'block';
  }
  return null;
}

/** 把正文基准字号落到文档根元素（--fs-body），其余字阶与行高由 CSS 变量自动派生。 */
export function applyFontSize(doc, size) {
  const s = clampFontSize(size);
  if (doc && doc.documentElement) {
    doc.documentElement.style.setProperty('--fs-body', `${s}pt`);
  }
  return s;
}
