//! 字号：正文基准字号（8..=20pt，默认 10pt）的唯一所有者（#24）。
//!
//! 职责与 `theme` 同款：
//! - 常量范围与 JSON 解析/夹取只在这里定义一次，`config` 只做字段适配。
//! - 运行期状态留在 `State` 里，谁的状态谁上锁；`persist::save` 落盘时问 `current`。
//! - 前端调 `set_font_size` 时先夹取再写入，并标记 `dirty_config` 交给 1s 维护轮询合并落盘
//!   （退出时 `exit::finish` 会立刻 `persist::save`，不会丢最后一次调整）。

use std::sync::Mutex;

use crate::state::Host;

pub const MIN: u8 = 8;
pub const MAX: u8 = 20;
pub const DEFAULT: u8 = 10;

/// 把任意整数夹回有效字号范围 `[8, 20]`。
pub fn clamp(v: i64) -> u8 {
    v.clamp(MIN as i64, MAX as i64) as u8
}

/// 解析 config.json 里的 `font_size` 字段：
/// - 合法数值（整数或有限浮点数）：四舍五入后夹回 `[8, 20]`；
/// - 缺字段 / `null` / 非数字（字符串、布尔、数组、对象）：回退默认 `10pt`，不判死整份配置。
pub fn from_json(raw: Option<&serde_json::Value>) -> u8 {
    let Some(v) = raw else { return DEFAULT };
    if let Some(n) = v.as_i64() {
        return clamp(n);
    }
    if let Some(n) = v.as_u64() {
        return clamp(n.min(MAX as u64) as i64);
    }
    if let Some(f) = v.as_f64() {
        if f.is_finite() {
            return f.round().clamp(MIN as f64, MAX as f64) as u8;
        }
    }
    DEFAULT
}

/// 当前字号的唯一存放处。
pub struct State {
    size: Mutex<u8>,
}

impl Default for State {
    fn default() -> Self {
        Self { size: Mutex::new(DEFAULT) }
    }
}

/// 当前正文基准字号（`persist` 落盘与 `app_info` 启动回报都问它）。
pub fn current(host: &Host) -> u8 {
    *host.state::<State>().size.lock().unwrap()
}

/// 启动时把 config 读到的字号登记进来，不触发落盘。
pub fn register(host: &Host, size: u8) {
    *host.state::<State>().size.lock().unwrap() = clamp(size as i64);
}

/// 前端调整或复位字号：夹取后更新状态并标脏，由维护轮询合并落盘。
pub fn set(host: &Host, size: u8) -> u8 {
    let next = clamp(size as i64);
    let changed = {
        let state = host.state::<State>();
        let mut guard = state.size.lock().unwrap();
        if *guard != next {
            *guard = next;
            true
        } else {
            false
        }
    };
    if changed {
        host.mark_config_dirty();
    }
    next
}

#[cfg(test)]
mod font_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn default_and_bounds_match_spec() {
        assert_eq!(MIN, 8);
        assert_eq!(MAX, 20);
        assert_eq!(DEFAULT, 10);
    }

    #[test]
    fn clamp_keeps_in_range_and_caps_extremes() {
        assert_eq!(clamp(8), 8);
        assert_eq!(clamp(10), 10);
        assert_eq!(clamp(20), 20);
        assert_eq!(clamp(7), 8);
        assert_eq!(clamp(0), 8);
        assert_eq!(clamp(-50), 8);
        assert_eq!(clamp(21), 20);
        assert_eq!(clamp(999), 20);
    }

    #[test]
    fn from_json_parses_numbers_and_clamps_out_of_range() {
        assert_eq!(from_json(Some(&json!(14))), 14);
        assert_eq!(from_json(Some(&json!(3))), 8);
        assert_eq!(from_json(Some(&json!(-10))), 8);
        assert_eq!(from_json(Some(&json!(42))), 20);
        assert_eq!(from_json(Some(&json!(12.6))), 13);
        assert_eq!(from_json(Some(&json!(100.2))), 20);
    }

    #[test]
    fn from_json_falls_back_to_default_on_missing_or_wrong_type() {
        assert_eq!(from_json(None), DEFAULT);
        for bad in [json!(null), json!("12"), json!("10pt"), json!(true), json!(false), json!([]), json!({})] {
            assert_eq!(from_json(Some(&bad)), DEFAULT, "font_size={} 应回退默认 10", bad);
        }
    }
}
