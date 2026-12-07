//! 文件对话框：**在另一个进程里**弹原生窗口，父进程只收一行路径。
//!
//! 为什么不在自己家里弹（2026-11-15 事故，ADR 0009）：`IFileOpenDialog` 是 shell 的通用文件
//! 对话框，它会把本机注册的**第三方 shell 扩展**加载进调用者的地址空间。这台机器上装着 WPS
//! 的 `qingnse64.dll`、百度网盘、OneDrive、TortoiseGit 一整套；2026-11-15 21:08，`qingnse64.dll`
//! 就在「待办」进程自己的线程里访问违例（`c0000005`），把正在用的清单一起带走——用户看到的是
//! 「程序自己关了」。谁加载那些 DLL，谁就得替它们的崩溃买单；所以把加载它们的进程换成一次性的：
//! 崩了只崩那个子进程，父进程拿到的是「没有结果」，照常弹提示、照常干活。
//!
//! 子进程就是本程序自己（同一个 exe，`--file-dialog` 参数），不额外塞一个 helper 可执行文件：
//! 部署目录里只有 exe、config.json、udf/ 这几样，多一个文件就多一样会与主程序版本对不上的东西。
//!
//! 通信只有「一行」：子进程把选中的绝对路径（或 `-` 表示取消）写到自己 stdout 的第一行，
//! 父进程读第一行。路径里的换行 Windows 文件名本来就不允许，不必转义。

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::consts::{DIALOG_ARG, DIALOG_CANCELLED, DIALOG_PICK, DIALOG_SAVE};

/// 子进程要弹哪一种对话框。参数形态见 `consts` 里的说明。
#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    /// 选一个已有文件：「打开文件…」。
    Pick { title: String, dir: PathBuf },
    /// 另存一个文件（路径已存在也不覆盖，覆盖判断在 `files::create_with_template` 里）。
    Save { title: String, dir: PathBuf, file_name: String },
}

impl Kind {
    fn title(&self) -> &str {
        match self {
            Kind::Pick { title, .. } | Kind::Save { title, .. } => title,
        }
    }

    fn dir(&self) -> &Path {
        match self {
            Kind::Pick { dir, .. } | Kind::Save { dir, .. } => dir.as_path(),
        }
    }

    /// 拼成子进程的 argv（不含 exe 与 `DIALOG_ARG`）。
    fn args(&self) -> Vec<String> {
        match self {
            Kind::Pick { title, dir } => {
                vec![DIALOG_PICK.to_string(), title.clone(), dir.to_string_lossy().into_owned()]
            }
            Kind::Save { title, dir, file_name } => vec![
                DIALOG_SAVE.to_string(),
                title.clone(),
                dir.to_string_lossy().into_owned(),
                file_name.clone(),
            ],
        }
    }
}

/// 解析子进程拿到的 argv（`--file-dialog` 之后的部分）。认不出就返回 `None`，
/// 子进程据此直接退出、不弹任何窗口——这段 argv 只可能由我们自己拼出来，认不出即是版本对不上。
pub fn parse_kind(args: &[String]) -> Option<Kind> {
    match args.first().map(String::as_str) {
        Some(DIALOG_PICK) if args.len() == 3 => {
            Some(Kind::Pick { title: args[1].clone(), dir: PathBuf::from(&args[2]) })
        }
        Some(DIALOG_SAVE) if args.len() == 4 => Some(Kind::Save {
            title: args[1].clone(),
            dir: PathBuf::from(&args[2]),
            file_name: args[3].clone(),
        }),
        _ => None,
    }
}

/// 一次对话框的结局。三种情形对调用方是三件不同的事，不能糊成一个 `Option`：
/// 「没选」不该被当成故障，而「子进程死了」必须留下痕迹——它正是这次要防的那种崩溃，
/// 只是现在只崩了个一次性的子进程。
#[derive(Debug, PartialEq)]
pub enum Outcome {
    Picked(PathBuf),
    Cancelled,
    /// 子进程没吐出任何一行就没了（第三方 shell 扩展在它家里崩了）。带退出码说明。
    Died(String),
}

/// 父进程这一侧：起子进程、等它把那一行吐出来。
///
/// `Err` 只留给「连子进程都起不来」（exe 不在、权限、杀软拦截）；用户取消与子进程崩掉
/// 都走 `Outcome`，让调用方能把日志和界面分开处理。
pub fn run(kind: &Kind) -> Result<Outcome, String> {
    let exe = std::env::current_exe().map_err(|e| format!("找不到程序自身：{e}"))?;
    let mut cmd = Command::new(exe);
    cmd.arg(DIALOG_ARG).args(kind.args());
    // 对话框子进程不从我们这里继承任何东西；stdout 是唯一的回话通道，必须拿到手。
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    let mut child = cmd.spawn().map_err(|e| format!("文件对话框起不来：{e}"))?;
    let answer = read_answer(&mut child);
    // 不管读到什么，都要把它收干净：对话框关掉后它本来就该退，这里只是兜底。
    let status = child.wait();
    match answer {
        Some(line) if line == DIALOG_CANCELLED => Ok(Outcome::Cancelled),
        Some(line) => Ok(Outcome::Picked(PathBuf::from(line))),
        None => Ok(Outcome::Died(match status {
            Ok(s) => describe(&s),
            Err(e) => format!("收不到退出码：{e}"),
        })),
    }
}

/// 退出码 → 一句人话。0xC0000005 这类 NTSTATUS 用十六进制写出来才好搜。
fn describe(status: &std::process::ExitStatus) -> String {
    match status.code() {
        Some(code) => format!("退出码 {code}"),
        // 被异常终止时 Rust 给不出 code（Windows 上 code 仍会返回，这里只是兜底）
        None => format!("异常终止（{status}）"),
    }
}

/// 读子进程的第一行。读不到（含它中途崩掉、管道断开）就是 `None`。
fn read_answer(child: &mut std::process::Child) -> Option<String> {
    let stdout = child.stdout.take()?;
    let mut line = String::new();
    if BufReader::new(stdout).read_line(&mut line).is_err() {
        return None;
    }
    if line.is_empty() {
        return None; // EOF：它一个字都没说就走了
    }
    Some(line.trim_end_matches(['\r', '\n']).to_string())
}

/// 子进程这一侧：弹对话框，把结果写成一行，然后**立刻走人**。
///
/// 用 `exit` 而不是正常返回：结果已经交付完毕，不需要再跑任何收尾；而且 shell 扩展可能留下了
/// 我们控制不了的线程，干净退出比留在那儿收拾它们更可靠。
pub fn serve(args: &[String]) -> ! {
    let answer = match parse_kind(args) {
        Some(kind) => show(kind),
        None => None,
    };
    use std::io::Write;
    match answer {
        Some(p) => println!("{}", p.to_string_lossy()),
        None => println!("{}", DIALOG_CANCELLED),
    }
    // stdout 是管道时 println! 走块缓冲；不显式刷一次，父进程要等进程退出才读得到。
    let _ = std::io::stdout().flush();
    std::process::exit(0);
}

/// 真正弹窗。全程序**唯一**碰 rfd 文件对话框的地方——它就是「会把第三方 shell 扩展拉进来」
/// 的那个调用，所以它只能出现在子进程里。
fn show(kind: Kind) -> Option<PathBuf> {
    let dialog = rfd::FileDialog::new().set_title(kind.title()).set_directory(kind.dir());
    match &kind {
        Kind::Pick { .. } => {
            dialog.add_filter("Markdown 文件", &["md"]).add_filter("所有文件", &["*"]).pick_file()
        }
        Kind::Save { file_name, .. } => {
            dialog.set_file_name(file_name).add_filter("Markdown 文件", &["md"]).save_file()
        }
    }
}

#[cfg(test)]
mod dialog_tests {
    use super::*;

    /// 父进程拼的 argv 必须能被子进程原样认回来——这是唯一的协议，
    /// 两侧各写一份拼装/解析，就是它永远对不上的开始。
    #[test]
    fn every_kind_survives_a_round_trip() {
        let cases = [
            Kind::Pick { title: "选择待办 Markdown 文件".into(), dir: PathBuf::from("E:\\项目") },
            Kind::Save {
                title: "新建待办 Markdown 文件".into(),
                dir: PathBuf::from("E:\\项目"),
                file_name: "待办.md".into(),
            },
        ];
        for kind in cases {
            assert_eq!(parse_kind(&kind.args()), Some(kind.clone()), "拼出来的 argv 必须能认回来");
        }
    }

    /// 空格、中文、反斜杠都不该影响协议：argv 是逐项传的，不是拼成一条命令行。
    #[test]
    fn paths_with_spaces_and_backslashes_survive() {
        let kind = Kind::Save {
            title: "新建".into(),
            dir: PathBuf::from("E:\\我的 项目\\桌面 待办"),
            file_name: "新的 待办.md".into(),
        };
        assert_eq!(parse_kind(&kind.args()), Some(kind));
    }

    /// 认不出就认不出，绝不猜：版本对不上时宁可什么都不弹，也不能随手弹一个写到别处的框。
    #[test]
    fn unknown_or_misshapen_argv_is_rejected() {
        assert_eq!(parse_kind(&[]), None);
        assert_eq!(parse_kind(&["pick".into()]), None, "少了标题和目录");
        assert_eq!(parse_kind(&["pick".into(), "t".into()]), None);
        assert_eq!(parse_kind(&["nonsense".into(), "t".into(), "d".into()]), None);
        assert_eq!(
            parse_kind(&["pick".into(), "t".into(), "d".into(), "extra".into()]),
            None,
            "多一项也不认，免得把文件名错当目录"
        );
    }

    /// 三个常量是协议的字面量：改一个就得两边一起改，写成断言把它钉住。
    #[test]
    fn the_wire_words_are_pinned() {
        assert_eq!(DIALOG_PICK, "pick");
        assert_eq!(DIALOG_SAVE, "save");
        // 「取消」不能是一个合法路径：Windows 文件名里不可能只有一个 `-` 且没有扩展名
        assert_eq!(DIALOG_CANCELLED, "-");
    }
}
