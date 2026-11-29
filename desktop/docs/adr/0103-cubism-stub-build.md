# ADR 0103 — 缺 Cubism Core 时可显式降级构建

- 状态：已采纳
- 日期：2026-11-24

## 背景

`vendor/cubism/5-r.5/` 是 gitignore 的商业 SDK：新克隆的仓库里没有它。
`bongocat-live2d/build.rs` 直接往链接器传 `-l Live2DCubismCore_MD`，于是失败发生在
**整条依赖链都编译完之后**，报错是一行 `could not find native static library`，看不出
该做什么。

而产品里有整整一个模型不需要这个库：程序化猫的几何是算出来的，唯一的资源是自己生成的
调色板 PNG。只为了它而必须有商业 SDK，是没必要的门槛。

## 决定

`build.rs` 先探测本平台期望的归档是否存在（macOS `libLive2DCubismCore*.a`、
Windows `Live2DCubismCore*.lib`，按前缀匹配，不硬编码平台后缀）：

- **存在** → `cargo:rustc-cfg=cubism_core_present`，照常链接。
- **不存在且未设 `BONGCAT_LIVE2D_STUB`** → `cargo::error=` 给出修复指引并 `exit(1)`。
- **不存在且设了 `BONGCAT_LIVE2D_STUB=1`** → `cargo:warning=` 说明本次构建不含 Live2D，
  不链接，`sys/mod.rs` 改为 `include!("stub.rs")`。

### 为什么默认是失败，而不是自动降级

一个静默链接了空绑定的发布包，会是一个**装得上、但一个自带模型都加载不了**的包，而
构建日志里的一行 warning 拦不住它。默认失败 + 一个 CI 永远不会设置的环境变量，才是
"这个包有没有 Live2D"的唯一判据。

### stub 为什么返回零值，而不是 panic

`sys/stub.rs` 由 `windows.rs` 生成：类型与常量原样保留，每个入口返回其签名允许的空值
（指针 `null`、整数 `0`、无返回则空体）。

`CoreModel::load` 的第一件事是比较 `csmGetVersion()` 与 `CUBISM_CORE_VERSION`；零版本
必然不等，于是返回 `CoreVersionMismatch`。**没有任何指针会被解引用**，所以空值足以让
加载路径干净地失败——而 panic 会把"缺少一个库"变成"启动后某一帧崩溃"，那是最难读的
故障形态。

### 依赖 Core 的测试早退

`bongocat_live2d::CUBISM_CORE_LINKED` 是 `cfg!` 常量。加载真实模型的测试开头
`if !CUBISM_CORE_LINKED { return; }`（live2d 14 项、runtime 35 项、app 13 项）。
它们在没有 SDK 的机器上不产出结论，而不是产出"失败"——缺 SDK 是关于构建的事实，
不是每跑一个测试就报一次的缺陷。

## 后果

- 没有 SDK 也能 `cargo test --workspace`：除模型加载外全部通过，程序化猫的链路可验证。
- CI 与发布构建不设该变量，缺少 SDK 时立刻失败并说明怎么修。
- `sys/stub.rs` 是从 `windows.rs` 生成的派生物，改动绑定时要重新生成；它不参与发布
  配置，`cubism_core_present` 为真时整个文件不会被编译。
