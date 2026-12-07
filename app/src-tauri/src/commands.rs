//! 命令层：前端能调的每一件事，这里只做参数适配。
//!
//! 命令里不出现 Win32 调用、也不直接拿共享状态的锁——需要动窗口就找 `dock` / `panel`，
//! 需要动文件就找 `files`，需要落盘就找 `persist`，需要状态就问 `Host`。
//! 这样「命令」与「实现」各自可读，也各自可测。

use serde::Serialize;
use std::path::Path;

use crate::dialog;
use crate::dock;
use crate::exit;
use crate::filedialog;
use crate::files::{self, FileIdentity, FileState, ReadOut};
use crate::font;
use crate::maintenance;
use crate::panel;
use crate::persist;
use crate::state::Host;
use crate::watchdog;

#[derive(Serialize)]
pub struct AppInfo {
    #[serde(flatten)]
    pub identity: FileIdentity,
    pub docked: bool,
    pub font_size: u8,
}

#[derive(Serialize)]
pub struct NewFileOut {
    #[serde(flatten)]
    pub identity: FileIdentity,
    pub created: bool,
}

#[tauri::command]
pub fn app_info(app: tauri::AppHandle) -> AppInfo {
    let host = Host::of(&app);
    AppInfo {
        identity: FileIdentity::of(&host.file()),
        docked: dock::is_docked(&host),
        font_size: font::current(&host),
    }
}

/// 调整或复位正文基准字号（#24）：夹回 `[8, 20]`、登记进 `font::State` 并标脏，
/// 由维护轮询合并落盘（测试模式下 `persist::save` 自己拦截不写盘）。
#[tauri::command]
pub fn set_font_size(app: tauri::AppHandle, size: u8) -> u8 {
    font::set(&Host::of(&app), size)
}

#[tauri::command]
pub async fn read_md(file: String) -> Result<ReadOut, String> {
    files::read(Path::new(&file))
}

/// 写失败时把原因**抛给前端**（不再只回一个 false）：界面上那条「保存失败」要说明
/// 为什么失败——磁盘满、文件被别的程序占着、目录只读，处置办法完全不同（#18）。
///
/// 返回 `Result<(), String>` 而不是 `Result<bool, String>`：成功就是 `Ok(())`，
/// 失败就是 `Err(原因)`，没有「成功但返回 false」这种第三种状态。
///
/// 「目录不可写」那类仍然弹一次原生框（`warn_readonly` 自己按 os error 号分类并去重），
/// 其余的失败只进提示条——以前它把任何写失败都判成这一类，磁盘满时会建议人去搬文件夹。
#[tauri::command]
pub async fn write_md(app: tauri::AppHandle, file: String, content: String, has_bom: bool) -> Result<(), String> {
    written(&app, files::write(Path::new(&file), &content, has_bom))
}

/// 两条写路径的收尾一模一样：成功回 `Ok(())`，失败先过 `warn_readonly`（只对权限类弹框并去重）
/// 再把原因原样交给前端。收在一处，免得将来只改到其中一条。
fn written(app: &tauri::AppHandle, res: Result<(), String>) -> Result<(), String> {
    res.inspect_err(|e| Host::of(app).warn_readonly(e))
}

#[tauri::command]
pub async fn file_state(file: String) -> Option<FileState> {
    maintenance::file_state(&file)
}

/// 删除已完成的兜底（#20）：删之前先把整份清单写到同目录的 `待办-bak.md`。
///
/// 与 `write_md` 同一条原子写路径、同一套 BOM/换行保留，失败原因也照样抛给前端——
/// 界面上要说清「为什么这次没能删」，而不是「删除失败」四个字。
/// 路径由 Rust 从源文件派生（`files::backup_path`），前端不拼文件名。
#[tauri::command]
pub async fn write_md_backup(app: tauri::AppHandle, file: String, content: String, has_bom: bool) -> Result<(), String> {
    written(&app, files::write_backup(Path::new(&file), &content, has_bom))
}

/// 读回 `待办-bak.md`（Ctrl+Z 在内存撤销栈被整份重载清掉之后的兜底）。
/// 没有备份回 `None`——「不存在」与「存在但是空的」是两件事。
/// 读不动（被占用 / 没权限）把原因抛出去：文件被占着是暂时的，凭据要留着下次再试。
#[tauri::command]
pub async fn read_md_backup(file: String) -> Result<Option<files::BackupOut>, String> {
    files::read_backup(Path::new(&file))
}

/// 外部改动「撤回」（#22）：先把磁盘上那份抄进同目录的 `-out-bak`，成功之后才把内存里
/// 那份整份写回原文件。顺序在 `files::revert_external` 里，**写备份失败时原文件一个字节
/// 不动**——所以这里照 `write_md` 那样过 `warn_readonly` 并把原因抛给前端，界面要能说清
/// 为什么没撤回成，而不是留一个「点了没反应」。
///
/// 返回 `{ backup }`：备份落在哪儿由 Rust 从源文件派生，前端不拼文件名。
#[derive(Serialize)]
pub struct RevertOut {
    pub backup: String,
}

#[tauri::command]
pub async fn revert_md_external(
    app: tauri::AppHandle,
    file: String,
    content: String,
    has_bom: bool,
) -> Result<RevertOut, String> {
    let res = files::revert_external(Path::new(&file), &content, has_bom);
    let res = res.inspect_err(|e| Host::of(&app).warn_readonly(e))?;
    Ok(RevertOut { backup: res.to_string_lossy().into_owned() })
}

#[tauri::command]
pub fn save_config(app: tauri::AppHandle) {
    persist::save(&Host::of(&app));
}

#[tauri::command]
pub fn set_docked(app: tauri::AppHandle, docked: bool) {
    dock::switch(&Host::of(&app), docked);
}

/// 右下角 grip 拖拽缩放（对齐 Tk grip 的 resize 手势；系统原生手感，松手由 Moved/Resized 记账）。
#[tauri::command]
pub fn resize_start(window: tauri::Window) {
    let _ = window.start_resize_dragging(tauri_runtime::ResizeDirection::SouthEast);
}

/// 1s 维护轮询：五件事各自具名（见 `maintenance`），返回值只有文件状态。
#[tauri::command]
pub fn poll_tick(app: tauri::AppHandle, win: tauri::WebviewWindow, file: String) -> Option<FileState> {
    maintenance::tick(&Host::of(&app), &win, &file)
}

// 五件事各自也能单独触发：整轮轮询是常规路径，单步入口给探针与将来的按需维护用。
// 名字与 `maintenance` 里的步骤一一对应，不再另起一套叫法。

/// ① 保持贴在桌面层（Win+D 还原 / 被顶开后重新压底）。
#[tauri::command]
pub fn maintain_reanchor(app: tauri::AppHandle, win: tauri::WebviewWindow) {
    maintenance::reanchor(&Host::of(&app), &win);
}

/// ② 面板置顶自愈。
#[tauri::command]
pub fn maintain_heal_panel(app: tauri::AppHandle) {
    maintenance::heal_panel(&Host::of(&app));
}

/// ③ 离屏救援。
#[tauri::command]
pub fn maintain_rescue_offscreen(app: tauri::AppHandle, win: tauri::WebviewWindow) {
    maintenance::rescue_offscreen(&Host::of(&app), &win);
}

/// ④ 把攒下的几何改动落进 config.json。
#[tauri::command]
pub fn maintain_flush_config(app: tauri::AppHandle) {
    maintenance::flush_config(&Host::of(&app));
}

/// ⑤ 读文件状态。
#[tauri::command]
pub async fn maintain_file_state(file: String) -> Option<FileState> {
    maintenance::file_state(&file)
}

#[tauri::command]
pub fn panel_open(app: tauri::AppHandle, win: tauri::WebviewWindow) {
    panel::open(&Host::of(&app), &win);
}

#[tauri::command]
pub fn panel_close(app: tauri::AppHandle) {
    panel::close(&Host::of(&app));
}

#[tauri::command]
pub async fn choose_file(app: tauri::AppHandle) -> Option<FileIdentity> {
    let host = Host::of(&app);
    let dir = files::dialog_dir(&host.file(), &host.exe_dir());
    let kind = filedialog::Kind::Pick { title: "选择待办 Markdown 文件".into(), dir };
    // ADR 0009：对话框在子进程里弹，第三方 shell 扩展崩了也只崩它。
    let picked = match ask(&host, &kind) {
        Some(p) => p,
        None => return None,
    };
    // Tk choose_file(1493)：self.file = path —— 后续 save_config 都落新路径；
    // 读写类命令不读它，目标永远由调用方显式带路径
    Some(host.replace_file(picked))
}

/// ＋ 新建待办文件：原生「另存为」挑位置，只有路径不存在时才写入示例内容。
///
/// 指到已存在的文件一律不覆盖——那多半是用户想打开它，交给前端按「打开已有文件」处理。
#[tauri::command]
pub async fn new_md_file(app: tauri::AppHandle, content: String) -> Result<Option<NewFileOut>, String> {
    let host = Host::of(&app);
    let dir = files::dialog_dir(&host.file(), &host.exe_dir());
    let kind = filedialog::Kind::Save {
        title: "新建待办 Markdown 文件".into(),
        dir,
        file_name: "待办.md".into(),
    };
    let Some(p) = ask(&host, &kind) else {
        return Ok(None); // 取消，或者对话框子进程崩了：都没选，什么都不该发生
    };
    let created = files::create_with_template(&p, &content)?;
    Ok(Some(NewFileOut { identity: host.replace_file(p), created }))
}

/// 弹一次对话框并处理它的三种结局（ADR 0009）。
///
/// 「子进程崩了」这一条必须留痕：它正是 2026-11-15 那次事故的重演，只是现在只带走一个
/// 一次性的子进程。日志里写清楚，下次再出同样的事一眼能认出来。用户那边不弹框——
/// 对他而言就是「这次没选上」，重新点一次即可，弹框反而像出了大事。
fn ask(host: &Host, kind: &filedialog::Kind) -> Option<std::path::PathBuf> {
    match filedialog::run(kind) {
        Ok(filedialog::Outcome::Picked(p)) => Some(p),
        Ok(filedialog::Outcome::Cancelled) => None,
        Ok(filedialog::Outcome::Died(why)) => {
            host.log(&format!("file dialog process died ({}); the app itself is fine", why));
            None
        }
        Err(e) => {
            host.log(&format!("file dialog failed to start: {}", e));
            dialog::show(dialog::Level::Info, &format!("打不开文件选择框：{e}"));
            None
        }
    }
}

#[tauri::command]
pub async fn open_file_location(app: tauri::AppHandle, file: String) {
    let host = Host::of(&app);
    let path = Path::new(&file);
    match files::reveal(path) {
        Ok(target) => host.log(&format!("open location: {}", target)),
        Err(e) => {
            // 两个分支的失败文案不同：spawn 失败是「打开失败：…」，两者都不存在是路径提示
            let text = if path.exists() || path.parent().map(|d| d.is_dir()).unwrap_or(false) {
                format!("打开失败：{}", e)
            } else {
                e
            };
            dialog::show(dialog::Level::Info, &text);
            host.log(&format!("open location failed: {}", text));
        }
    }
}

#[tauri::command]
pub fn log_line(app: tauri::AppHandle, msg: String) {
    Host::of(&app).log(&msg);
}

/// 每秒一次的心跳：看门狗据此判断界面还活着（ADR 0008）。
#[tauri::command]
pub fn heartbeat(app: tauri::AppHandle, ready: Option<bool>) {
    watchdog::beat(&Host::of(&app), ready == Some(true));
}

/// JS 先提交编辑、写盘，再调这里：保存 config 后整体退出（对齐 todo.pyw on_close 收尾）。
#[tauri::command]
pub fn exit_app(app: tauri::AppHandle) {
    exit::finish(&Host::of(&app));
}
