---
status: accepted
date: 2026-11-16
---

# 文件对话框挪进子进程，第三方 shell 扩展不再进主进程

2026-11-15 21:08:29，用户报告「昨晚离开电脑后，待办软件自己关闭了」。查证结论：**不是程序自己退出，是被第三方 DLL 打死**。

## Context

- 同一台机器上，11/15 21:08 启动的那个实例（启动于 11/14 22:55:38，活了 22 小时）在 `Application Error 1000` 里留下：故障模块 `qingnse64.dll` 12.1.0.29670（`D:\WPS Office\12.1.0.29670\office6\`，FileDescription 写着 `qingbangong namespace shell extension`），异常代码 `0xc0000005`，偏移 `0x32c99f`。
- `widget.log` 停在 11/15 15:02:18，之后一行没有（11/16 09:16:59 才重新启动）。程序内每条退出路径都会写日志——`exit request`、`exit`、`force exit`、看门狗 `reload` / `restart:`——一条都没出现。**不是走任何退出分支，是被终止的。**
- 崩溃进程的 WER 模块清单有 137 个模块，含 `qingnse64.dll`、`kbaseconfigcenter64.dll`、OneDrive `FileSyncShell64.dll`、百度网盘 `YunShellExtV164.dll`、TortoiseGit 全套、`winfsp-x64.dll`、zspace `zsyncoi.dll`——全是 shell 扩展。而干净启动的实例只有 60 个模块，一个都没有。
- 差别来源是文件对话框：程序里唯一碰 shell 的地方就是 `rfd::FileDialog` 的 `pick_file()` / `save_file()`（`choose_file`、`new_md_file` 两个命令）。`IFileOpenDialog` 是 shell 的通用对话框，会把本机注册的第三方 shell 扩展**加载进调用者的地址空间**。11/15 14:20–14:25 用户正好用这两个对话框开过 `test.md`，扩展从此常驻，6 小时后在它自己的线程里崩了。
- **对照组实验**：在干净进程里只创建一个同样的「打开文件」对话框，进程立刻多出 `qingnse64.dll`、`kbaseconfigcenter64.dll`、`YunShellExtV164.dll`、`FileSyncShell64.dll`、TortoiseGit 全套、`winfsp`、`zsyncoi`——与崩溃报告一一对应。机制确认。

## Decision

1. **文件对话框在子进程里弹。** 子进程是本程序自己（同一个 exe，`--file-dialog <方言>` 参数），不额外塞 helper 可执行文件——部署目录里只有 exe、`config.json`、`udf/`，多一个文件就多一样会与主程序版本对不上的东西。
2. **协议只有一行。** 子进程把选中的绝对路径（或 `-` 表示取消）写到自己 stdout 的第一行，父进程读第一行。Windows 文件名不允许换行，`-` 也不是合法文件名，协议无歧义。
3. **子进程在 `app::run` 最前面分流。** 带 `DIALOG_ARG` 的进程不建窗口、不读 `config.json`、不写日志、不占单实例锁——它只弹一个框、写一行、退出。
4. **三种结局分得清。** `Picked` / `Cancelled` / `Died`。第三种（子进程没吐出任何一行就没了）正是 2026-11-15 那次事故的重演，只是现在只带走一个一次性子进程；父进程写一条日志 `file dialog process died (...); the app itself is fine`，然后当「这次没选上」处理，**不弹框**——对用户就是重新点一次，弹框反而像出了大事。
5. **`set_directory` 一并修好。** 以前 `rfd` 没设 parent，对话框不挂在主窗口下，可能被主窗口盖到后面；现在目录与标题都由父进程显式传入，子进程照办。

## Considered Options

- **搬走部署目录到内置盘**：用户明确拒绝（「我的目的就是放在E盘里」）。而且它治的是另一件事——E: 是 USB 外接 NVMe，日志里反复 `Ntfs 140 failed to flush data to the transaction log`，11/13 两次崩溃的 `0xc0000006` 就是「代码页读不回来」。那条腿另行处理，不混进这次修复。
- **改用 IFileOpenDialog 的 `FOS_` 选项避开扩展**：不行。加载 shell 扩展是通用对话框的固有行为，没有开关能只禁用第三方 namespace 扩展。
- **自己画一个文件选择框**：工作量大得多，而且用户要的是原生对话框的手感和路径补全。
- **把 rfd 换成 tauri-plugin-dialog**：它底层同样是 `IFileOpenDialog`，同样的地址空间问题，换汤不换药。
- **崩溃后自动重启**：能缓解但不能根治，而且这次崩溃无日志、无痕迹，重启了也不知道是为什么。先把「不让它崩」做掉。

## Consequences

- 点「打开文件…」「新建文件…」时会多一个约 0.1 秒的进程启动开销；对话框本身的手感不变。
- 子进程崩了，用户看到的是「点了没反应」。这是刻意的：主窗口、内存里的清单、未落盘的编辑全都毫发无损，重新点一次就好。日志里有痕迹可查。
- 主进程从此不再加载任何第三方 shell 扩展。**这条可以用 `Get-Process DesktopTodo | Select-Object -ExpandProperty Modules` 直接验证**——修复前后模块数从 137 降到 60 量级。
- `rfd` 现在只出现在 `filedialog::show` 一处，且只在子进程路径上。将来若有人把对话框挪回主进程，就是把这次的教训作废。
- 部署目录不变，仍在 `E:\桌面待办\DesktopTodo`，没有新增文件。
