# termctl —— 终端会话总控面板 设计文档

- 日期：2026-06-22
- 状态：已确认（待写实现计划）
- 暂定名：`termctl`（可改）

## 1. 背景与目标

用户在 X11 + GNOME（经 NX 远程桌面）环境下，跨 **kitty / gnome-terminal / terminator** 三种模拟器同时开着大量终端会话，其中 17+ 个在跑 **Claude Code**，另有若干空闲 shell。当前痛点：

1. **找不到**需要的那个终端（尤其是某个跑着 agent 的会话）。
2. **没用的空 shell 越攒越多**，想一键清理。

本工具是一个**旁挂式总控面板**（不替代任何终端），托盘常驻、全局热键唤出，提供两件核心能力：

- **找 + 跳**：列出全机所有终端会话，标注模拟器 / 工作目录 / 在跑什么（Claude / Codex / 空闲 shell）/ 已开多久；点一下尽力聚焦到对应窗口（kitty 可精准到标签页）。
- **批量关**：默认预勾"没跑 agent 的纯空 shell"，可手动改勾，二次确认后按 PID 关闭。

**明确不做**（YAGNI）：命令历史记录/回放、给 shell 装钩子、后台守护进程、空闲时长检测（选项 C）。这些是早期讨论中砍掉的方向。

## 2. 成功标准（可验证）

- 正确列出全部 claude / codex / shell 会话，cwd 与"在跑什么"标签准确，覆盖 kitty / gnome-terminal / terminator。
- "预选空 shell"只勾选前台进程是纯 shell（无 agent）的会话，不误勾 agent 会话。
- 点"关闭选中"后，所选会话首进程被关闭，刷新后从列表消失。
- 点某行：kitty（已开远程控制）精准聚焦到该标签页；terminator / gnome-terminal 聚焦到属主窗口。

## 3. 技术前提（环境实测结论）

- 显示服务器：X11，`DISPLAY=:1`，GNOME（经 NX）。`wmctrl` / `xdotool` / `gdbus` 均可用。
- 枚举可行：每个会话独占一个 pts，`/proc/<pid>/cwd` 反查工作目录精准；三种模拟器的子 shell 都是独立 PID。
- **跳转限制（已与用户确认接受）**：
  - **kitty**：有远程控制协议（`kitty @ ls` / `kitty @ focus-window`），可精准聚焦到标签页 —— 但**当前未开启**，需在 `kitty.conf` 加 `allow_remote_control yes` 并配置控制 socket（工具安装步骤会引导）。
  - **terminator / gnome-terminal**：无远程控制 API，`wmctrl` 中整窗只认一个属主 PID（如 terminator 的窗口 PID 5622），标题只反映当前活动标签。**只能把窗口提到前台，无法程序化切换到具体标签/分屏。**
  - 在 NX 远程 X 环境下，连窗口级聚焦也依赖 `wmctrl` 能看到该窗口。
- 结论：本工具**最硬的价值是"找 + 批量关"**；跳转是"kitty 精准、其余窗口级"的尽力而为，失败时优雅降级、不报错崩溃。

## 4. 架构

方案①：**无守护进程·纯快照扫描**。每次唤出/刷新时现扫 `/proc` 构建会话列表，配合 `wmctrl` + `kitty @ ls` 做窗口关联。完全无状态、无后台写入。

栈：**Rust + eframe/egui**（沿用 ask-ai / framestep），复用 ask-ai 的托盘（`tray-icon`）+ 全局热键（`global-hotkey`）模式。

### 模块划分

```
src/
  scan/
    procfs.rs   读 /proc/*/{stat,cwd,cmdline}、controlling tty、前台 pgid（tpgid）
    classify.rs 给会话打标签：Claude | Codex | IdleShell | Other
    mod.rs      enumerate() -> Vec<Session>（纯函数，可注入假 /proc 根做单测）
  windows/
    wmctrl.rs   解析 `wmctrl -lp`：window-id ↔ 属主 PID ↔ 标题
    kitty.rs    `kitty @ ls` 解析 / `kitty @ focus-window`（若远程控制可用）
    mod.rs      correlate(session) -> FocusTarget；focus(target)
  actions.rs    close(pids)：对会话首进程 SIGTERM →（2s 宽限）→ 对残留 SIGKILL
  app.rs        egui 面板：列表 / 筛选 / 搜索 / 勾选 / 按钮 / 刷新循环
  main.rs       托盘图标、全局热键、窗口显隐（ask-ai 模式）
```

每个模块单一职责、通过明确接口通信：`scan` 不依赖 GUI、可独立测试；`windows` 只负责"会话↔窗口"映射与聚焦；`actions` 只负责关闭；`app`/`main` 是装配层。

### 数据模型

```rust
struct Session {
    pts: String,        // "pts/4"
    leader_pid: i32,    // 会话首（session leader，即该 pts 上的 shell；pid == sid）
    fg_pid: i32,        // 当前前台进程组 leader（tpgid 指向的进程）
    cwd: PathBuf,       // 取自前台/会话首的 /proc/<pid>/cwd
    emulator: Emulator, // Kitty | GnomeTerminal | Terminator | Other
    emu_pid: i32,       // 属主模拟器进程 PID（沿父链上溯得到，用于窗口映射）
    kind: Kind,         // ClaudeCode | Codex | IdleShell | OtherProc
    cmdline: String,    // 展示用，如 "claude --resume <id>"
    age: Duration,      // 会话存活时长（由会话首进程 starttime 推算）
}
```

分类规则（`classify`）：

- 前台进程 `comm == "claude"` 或 cmdline 含 `/claude` → `ClaudeCode`
- 前台进程 cmdline 含 `codex`（或 comm == `codex`）→ `Codex`
- 前台进程 == 会话首 shell 本身（bash/zsh/fish，无其他前台程序）→ `IdleShell`
- 其余 → `OtherProc`（如在跑 vim、node 等）

## 5. 数据流

1. 热键唤出 / 点刷新 → `scan::enumerate()`：
   - 遍历 `/proc`，筛出 controlling tty 为 pts 的进程。
   - 按 tty 归组成会话；定**会话首**（该 tty 上 `pid == sid` 的进程，即 shell）与**前台进程**（`stat` 的 `tpgid` 字段所指）。
   - 读 `/proc/<pid>/cwd` 得工作目录；`classify` 打标签。
   - 沿父链（`ppid`）上溯，命中 kitty / gnome-terminal-server / terminator 进程 → 定 `emulator` 与 `emu_pid`。
2. `windows::correlate()` 给每个会话附一个聚焦目标：
   - kitty 且远程控制可用：`kitty @ ls` 按 pts/cwd 匹配到 window-id。
   - 否则：`wmctrl -lp` 按 `emu_pid` 找属主 X 窗口（窗口级）。
3. `app` 渲染会话列表（分组/排序），对 `IdleShell` 行**预勾选**。
4. 用户点行 → `windows::focus(target)`；点"关闭选中" → 二次确认 → `actions::close(selected_leader_pids)` → 刷新。

## 6. 界面（egui）

- **顶栏**：标题 + 统计摘要（如 `17 claude · 0 codex · 8 空 shell`）；筛选 chip（全部 / Agent / 空闲）；搜索框（匹配 cwd + cmdline）；刷新按钮。
- **列表**：每会话一行
  `[☐] ✳ Claude   pts/4   ~/jszr_perception_uwb   kitty   12m   [跳转]`
  - `IdleShell` 行 `[☑]` 预勾、灰显。
  - 行按模拟器或按 kind 分组排序（实现时定，默认 agent 在上、空闲在下）。
- **底栏**：`已选 N 个` + **关闭选中**（红色，二次确认）+ "全选空 shell" 开关。
- kitty 远程控制未开启时：顶部一行非阻断提示，附上需要加入 `kitty.conf` 的确切配置行。

## 7. 关闭语义

- 关闭 = 杀**会话首 shell** 进程（其子进程 claude 收到 SIGHUP，整个 tab/会话关闭）。
- 先对该会话首进程（或其进程组）发 **SIGTERM**，给 claude 留时间保存会话；约 2 秒后对仍存活者发 **SIGKILL**。
- 关闭前弹二次确认，列出将要关闭的会话清单。

## 8. 错误处理

- `/proc` 扫描竞态（进程在扫描途中退出）：静默跳过该条 —— 快照本就允许瞬时不一致。
- 权限：目标 PID 均为用户自有；若 `kill` 返回 EPERM，在该行内联报错，不影响其他操作。
- `wmctrl` / `kitty` 缺失或聚焦失败：该行 `跳转` 给 tooltip "无法定位窗口"，绝不 panic。
- kitty 远程控制未开：启动时探测一次，展示一行提示 + 配置指引。
- 全程不因外部命令失败而崩溃；外部命令输出解析失败时降级为"该能力不可用"。

## 9. 测试策略

- `scan`（纯函数）：用 fixture 假 `/proc` 目录跑单测 —— 解析 stat/cwd/cmdline、claude vs codex vs idle 分类、父链识别模拟器。
- `actions::close`：拿 spawn 出来的假 `sleep` 进程测 SIGTERM→宽限→SIGKILL 路径。
- `windows` 解析：喂 `wmctrl -lp` / `kitty @ ls` 的样本字符串测解析逻辑。
- GUI：egui 难做单测，对着真实 17 会话环境手动冒烟验证成功标准四条。

## 10. 安装/分发

- `cargo build --release` 产单二进制（profile 可参考 ask-ai 的体积优化或 framestep 的速度取向，实现时定）。
- 安装脚本（参考 framestep 的 `install.sh`）：放二进制、装 .desktop/托盘自启、并引导用户给 kitty 开启 `allow_remote_control`。

## 11. 已知限制（再次明示）

- 精准"跳到具体标签页"仅在 **kitty 且开启远程控制**时可用；terminator / gnome-terminal 仅窗口级聚焦，无法切到具体 tab/分屏。
- NX 远程 X 环境下窗口级聚焦也依赖 wmctrl 能见到该窗口。
- 工具核心价值因此落在"**找（富信息列表 + 搜索）+ 批量关**"，跳转为尽力而为的便利功能。

## 12. 分期范围（先做初版，再逐步优化）

用户目标：先出一个最小可用版本（MVP），跑通核心闭环，再迭代打磨。

### v0.1（初版 / MVP）—— 必须有

- `scan`：扫 /proc 枚举全部 pts 会话，得到 cwd / emulator / kind / age。
- `classify`：区分 Claude / Codex / 空闲 Shell / 其他。
- egui 单窗口：会话列表 + 搜索（匹配 cwd+cmdline）+ 筛选 chip（全部/Agent/空闲）+ 刷新按钮。
- 空闲 shell 预勾选；**关闭选中**（二次确认 → SIGTERM→2s→SIGKILL）。
- 跳转：窗口级（`wmctrl` 按 emu_pid 提窗）；kitty 若已开远程控制则精准到标签页（开不了就降级，不阻塞 MVP）。
- `scan` 与 `actions` 的单元测试。

**MVP 验收**：对着真实的 17+ claude 会话，能正确列出、搜到、预勾空 shell、一键关掉、点行能把对应窗口提到前台。

### v0.2+（迭代优化）—— 暂不做

- 托盘常驻 + 全局热键唤出（初版先用命令行直接启动窗口）。
- kitty 远程控制的安装引导 / 自动配置、`install.sh`。
- 更精细的分组排序、忙/闲指示、空闲时长（选项 C）。
- 体积/性能 profile 调优、.desktop 自启。

初版刻意把"托盘+热键"推迟到 v0.2：它不影响核心闭环，先让"找+关"跑起来最重要。
