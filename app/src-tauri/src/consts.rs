//! 全局常量：进程级参数、退出与看门狗的宽限、托盘菜单 id。
//!
//! 全部集中在这里，避免同一个数字（如退出宽限）在判定与执行两处各写一遍后各改一半。

use std::time::Duration;

pub const APP_NAME: &str = "桌面待办";

/// #5777 workaround 参数（Win11 Build 26200 GPU/AudioService 沙箱崩溃循环）。
/// additional_browser_args 会覆盖 wry 默认值，故 msWebOOUI 等常规禁用项也要自带。
pub const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,AudioServiceSandbox --no-sandbox --disable-gpu-sandbox";

/// 自动重启专用参数：新实例要等老进程把单实例锁放掉再接管。
pub const RESTART_ARG: &str = "--wait-mutex";

/// 文件对话框子进程参数（ADR 0009）：带它的进程只弹一个原生文件对话框、把结果写一行到
/// stdout，然后退出——不碰窗口、不碰 config、不碰单实例锁。第三方 shell 扩展只进它家。
pub const DIALOG_ARG: &str = "--file-dialog";

/// 子进程 argv 里的方言（`DIALOG_ARG` 之后的部分，逐项传，不拼命令行）：
/// * `pick <标题> <目录>`
/// * `save <标题> <目录> <文件名>`
pub const DIALOG_PICK: &str = "pick";
pub const DIALOG_SAVE: &str = "save";

/// 子进程用 stdout 回一句话：选中的绝对路径，或这个「没选」标记。
/// Windows 文件名不可能只有一个 `-` 且没有扩展名，与真实路径不会撞。
pub const DIALOG_CANCELLED: &str = "-";

/// 退出宽限（ADR 0008）：JS 收到 app-exit-request 后要提交编辑、写盘再调 exit_app。
/// 写盘是 tmp+rename 的原子替换，所以到点强退不会写坏文件；等不到 JS 也必须退。
pub const EXIT_GRACE: Duration = Duration::from_millis(2500);

/// 看门狗阈值（ADR 0008）：页面连加载都没完成 → 12s；JS 起过但心跳停了 → 20s。
/// 正常启动慢盘/大文件也就几秒，取够宽松，宁可晚点救也不要误 reload 丢未提交编辑。
pub const WATCHDOG_LOAD_LIMIT: Duration = Duration::from_secs(12);
pub const WATCHDOG_BEAT_LIMIT: Duration = Duration::from_secs(20);
pub const WATCHDOG_MAX_RELOADS: u32 = 3;

/// 托盘菜单项 id（菜单构建与事件匹配共用，避免字符串两处各写一遍）。
pub const TRAY_SHOW: &str = "tray-show";
pub const TRAY_DOCK: &str = "tray-dock";
pub const TRAY_QUIT: &str = "tray-quit";

/// 「主题色」子菜单的三项（#23）。三项共用一个前缀，事件匹配时按前缀分派，
/// 这样将来加第四档只需加一个常量，不必再改 match 的分支结构。
pub const TRAY_THEME_PREFIX: &str = "tray-theme-";
pub const TRAY_THEME_LIGHT: &str = "tray-theme-light";
pub const TRAY_THEME_DARK: &str = "tray-theme-dark";
pub const TRAY_THEME_SYSTEM: &str = "tray-theme-system";

/// 长跑日志封顶：启动时超过这个字节数就清空，只留本次运行。
pub const LOG_MAX_BYTES: u64 = 200_000;

#[cfg(test)]
mod tray_id_tests {
    use super::*;

    #[test]
    fn every_theme_id_carries_the_shared_prefix() {
        // tray.rs 靠前缀认「这是主题项」，id 少了前缀这条菜单点了就没反应
        for id in [TRAY_THEME_LIGHT, TRAY_THEME_DARK, TRAY_THEME_SYSTEM] {
            assert!(id.starts_with(TRAY_THEME_PREFIX), "{} 必须以 {} 开头", id, TRAY_THEME_PREFIX);
        }
    }

    #[test]
    fn theme_ids_do_not_collide_with_the_other_tray_items() {
        let themes = [TRAY_THEME_LIGHT, TRAY_THEME_DARK, TRAY_THEME_SYSTEM];
        for other in [TRAY_SHOW, TRAY_DOCK, TRAY_QUIT] {
            assert!(!themes.contains(&other), "{} 与主题项撞了", other);
        }
        assert_eq!(themes.len(), 3, "三项互斥勾选：多一个少一个都不对");
    }
}
