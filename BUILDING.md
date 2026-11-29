# 构建指南（给人看，也给 AI 看）

这个项目（`D:\catscreen`）是 Rust + GPUI 的桌面应用，`desktop/Cargo.lock` 里有 **991 个依赖**。
构建本身不慢：**全量约 3 分钟，增量 1~7 秒**。如果一次编译跑了十几分钟甚至几小时，
一定是构建方式被改坏了，先读第 2 节，不要靠等。

本文只讲“怎么编译”。代码约束见 `desktop/AGENTS.md`。

---

## 1. 唯一构建入口

```text
D:\catscreen\build.cmd                       # 构建 app（默认，debug profile）
D:\catscreen\build.cmd --timings             # 额外生成 desktop\target\cargo-timings\ 报告
D:\catscreen\build.cmd -p bongocat-kurocat   # 只编某个 crate
```

`build.cmd` 只是绕过本机 `Restricted` 执行策略去调 `build.ps1`，实际固定了：

| 项 | 值 |
| --- | --- |
| target 目录 | `desktop\target`（默认，不要覆盖） |
| 并行度 | `-j 6`（本机 6 物理核 / 12 线程） |
| `BONGCAT_LIVE2D_STUB` | `1`（本机没有商业 Cubism Core，ADR 0103） |
| `RUSTFLAGS` / `CARGO_INCREMENTAL` | 清空，保持增量开启 |
| 输出 | cargo 的 stderr 在 `cmd.exe` 里并进 stdout；完整日志写到 `desktop\target\build-last.log` |

不要自己拼 `cargo build`，也不要改脚本里的这些值。

> **为什么要合并 stderr**：cargo 的进度和 warning 都走 stderr。有些 AI 执行器（以及包了一层
> 的 PowerShell）会把原生命令的 stderr 当成异常，于是构建跑到一半就被判定失败并 kill 掉，
> 看起来就像“编译了很久”。`build.cmd` 现在只会输出普通 stdout，最后一行一定是
> `EXIT=<code> elapsed=<秒>s log=<路径>`。

---

## 2. 绝对不要做的事

| 禁止 | 原因 |
| --- | --- |
| 设置 `RUSTFLAGS`（尤其 `-Csave-temps`） | 属于 cargo 配置指纹，改一次 = 991 个依赖全部重编 |
| 设置 `CARGO_INCREMENTAL=0` | 同上，等于每次都是全量；之前正是它把构建拖到 >60 分钟 |
| 设置 `CARGO_TARGET_DIR` 到另一个目录 | 缓存被劈成两份，两边互相看不见对方的编译结果 |
| 设置 `CC=gcc`（mingw） | `aws-lc-sys` / `libdeflate-sys` 会编出 MinGW 目标文件，最后 MSVC 链接一堆符号找不到 |
| 加 `-j 1` | 全量约 930 CPU-秒，串行就是 15 分钟/次 |
| `cargo clean` / 删除 `desktop\target` | 重建要 3 分钟，且会连带影响所有后续构建 |
| `cargo build --release` | fat LTO + 单 codegen unit，几分钟起步；需要优化构建用 `--profile fast` |
| `just check` 当日常编译 | 它是提交前门禁：fmt + 3 组 clippy + 全部测试 + release check |
| 在 `D:\catscreen` 根目录跑 cargo | 根目录是 publisher 的另一个 workspace，会编错东西 |
| 超时后 kill 掉重跑 | 重跑比等更慢；正常增量 1~7 秒，全量约 3 分钟 |

之前 `build-retry.ps1`、`build-st.ps1`、`build-app.ps1` 就是为了绕问题写的，结果反而最慢，
已改名为 `*.ps1.disabled`。不要恢复它们，也不要再写类似脚本。

---

## 3. 超时怎么设

| 场景 | 实际耗时 | 建议超时 |
| --- | --- | --- |
| 首次 / 全量构建 | 约 3 分钟 | 15 分钟 |
| 增量构建（改一个 crate） | 1~7 秒 | 2 分钟 |
| `cargo check` | 秒级 | 5 分钟 |

判断依据用脚本最后一行 `EXIT=0 elapsed=…s`，不要看“多久没输出”。

**如果要后台跑**：日志在 `desktop\target\build-last.log`，用 `Get-Content … -Tail 20` 轮询即可，
看到 `Finished` 或 `EXIT=` 就结束。不要因为暂时没输出就 kill 进程再重跑。

---

## 3.1 不要杀进程、不要并发构建

- **不要** `Stop-Process cargo/rustc`、不要 `taskkill`。杀掉会留下半成品增量目录和锁，
  下一次可能直接 `os error 5` 或全量重编。
- 同一时间只允许一个构建。如果看到
  `Blocking waiting for file lock on build directory`，说明另一个构建还在跑：
  **等它结束**，不要杀它、也不要再起一个。
- 不要用“脱离沙箱 / Start-Process / 后台常驻”之类的方式绕执行器限制，那正是并发锁的来源。
  正常前台跑，给足超时即可。

---

## 4. 怎么判断它在正常编译

- **正常增量**：只出现改动的 crate 及其上层，例如改 `bongocat-kurocat` 后是
  `bongocat-kurocat → runtime → magneo → overlay → app`，几秒结束。
- **异常全量**：输出从 `Compiling proc-macro2` / `Compiling quote` 开始，说明配置被改了，
  正在重编全部 991 个依赖。**停下来检查环境变量**，不要傻等。

本机实测基线（2026-11-27）：

| 场景 | 耗时 |
| --- | --- |
| 全量（672 个 unit） | 2 分 52 秒 |
| 无改动 | 0.9 秒 |
| 改 `bongocat-kurocat` 后构建 app | 6.6 秒 |
| 产物 | exe 89 MB，PDB 361 MB |

耗时最高的 crate：`aws-lc-sys` 110 s、`windows 0.62` 94 s、`gpui-pre` 43 s、
`gpui-base` 36 s、`gpui-component` 29 s。看到这些名字在编是正常的，它们只在全量时出现。

---

## 5. 出错了怎么办

**`failed to remove …rcgu.o: 拒绝访问 (os error 5)`**

- 本机已给 `D:\catscreen`、`%USERPROFILE%\.cargo`、`%USERPROFILE%\.rustup` 加了 Defender 排除。
- 先原样重跑一次 `build.cmd`。
- 仍然失败再报告，**不要**用关增量、`-j 1`、`-Csave-temps` 去“解决”。

**链接报 `LNK2019` / `LNK2001` / `LNK1120`**

- 检查是不是设了 `CC=gcc`。删掉，让 `cc` crate 自己找 MSVC。

**找不到 Cubism Core**

- 本机没有商业 SDK，`build.cmd` 已设置 `BONGCAT_LIVE2D_STUB=1`，属正常。
- 以后真把 SDK 放进 `vendor/cubism/5-r.5/Core/`，需要先 `cargo clean -p bongocat-live2d` 一次。

**构建成功但很久没反应**

- 可能是在跑 release 打包或 `just check`。确认命令，不要重复启动第二个构建。

**`Blocking waiting for file lock on build directory`**

- 另一个 cargo 还在跑（可能来自别的终端或上一个 AI 会话）。等它结束即可。
- 确认有没有并发：`Get-Process cargo,rustc`。有就等，**不要杀**。

---

## 6. 改完代码的验证顺序

```text
cargo check -p <改动的 crate>      # 秒级，先过类型检查
D:\catscreen\build.cmd             # 需要产物时
desktop\target\debug\bongocat-app.exe   # 需要上机时才运行
```

不要每改一行就全量 build。分层验证：底层用 `-p` 单 crate，UI 层用 `cargo check`，
只有要上机时才构建整个 app。

---

## 7. 相关配置（已经调好，不要再动）

| 文件 | 内容 | 作用 |
| --- | --- | --- |
| `desktop/.cargo/config.toml` | `linker = "rust-lld"` | 并行链接，替代单线程写 PDB 的 `link.exe` |
| `desktop/Cargo.toml` | `[profile.dev] debug = 1` | 只产行号信息，PDB 从 731 MB 降到 361 MB |
| `desktop/crates/bongocat-live2d/build.rs` | 头文件存在时才 `rerun-if-changed` | 避免每次构建都重编 live2d 及其 5 个上层 crate |

这三项都会让**下一次构建变成全量**（约 3 分钟），属于一次性的账。改之前先确认值得。

---

## 8. 其它约定

- 没有明确要求，不要 commit / push / 打 tag。
- 不要提交 `desktop/target/`、构建日志、`.disabled` 脚本。
- 先读 `desktop/AGENTS.md`，里面有代码、依赖和测试的硬约束。
