# ADR-0099: 吸收 KuroCat 交互物理到 Live2D 渲染层

状态：提议
依赖：ADR-0042（输入不可见时不产生反馈）

## 背景

[KuroCat](https://github.com/chanke17/KuroCat)（MIT 协议）是一个全原生绘制的桌面猫，它的交互
手感（弹簧化转头、捕猎大眼、摸头互动、打瞌睡）集中在一个纯数学的 `CatPhysics.hpp`（628 行）里，
与渲染平台无关。喵屏的 Live2D 渲染层目前把指针坐标**线性**写进 `ParamAngleX/Y`、
`ParamEyeBallX/Y`（`rendering/model_input.rs`），没有平滑、没有速度感、没有状态机，
观感与 KuroCat 差距明显。

已核对四个预置模型的参数表（`cat.cdi3.json` / `demomodel*.cdi3.json`）：

| 模型 | 转头 | 眼球 | 眼睑/眯眼 | 腮红 | 身体 | 呼吸 |
|---|---|---|---|---|---|---|
| standard | AngleX/Y/Z | EyeBallX/Y | EyeLOpen/Smile, ROpen/Smile | Cheek | BodyAngleX/Y/Z | Breath |
| keyboard | 同上 | 同上 | 同上 | 同上 | 同上 | 同上 |
| gamepad | 同上（另有摇杆 CatParam 系列） | 同上 | 同上 | 同上 | 同上 | 同上 |
| crayon-shin-chan-keyboard | AngleX/Y（无 Z） | 无 EyeBall（用 MouseX/Y） | EyeLOpen/ROpen | 无 | 无 | Breath |

结论：转头、捕猎、摸头、瞌睡四个特性在全部模型上都有落点；**三键踩脚需要后脚美术，现有模型
都没有，推迟到下一个模型**。

## 决策

- 新增 `bongocat-runtime/src/rendering/cat_physics.rs`，把 KuroCat 的 `Spring1D`/`Spring2D`
  （临界阻尼弹簧）与状态机移植为纯 Rust、无依赖、可单测的模块。移植时保留其常数并注明出处，
  换算到 Live2D 参数区间（AngleX/Y ∈ [-30,30]，EyeBall ∈ [-1,1]，EyeLOpen ∈ [0,1]）。
- 状态机输出四类强度：`head`（yaw/pitch/tilt 弹簧）、`hunt`（捕猎）、`pet`（摸头）、
  `sleepy`（瞌睡）。接入点在 `rendering/evaluate.rs`：状态挂在 `active` 结构上
  （与 `last_evaluated_at` 同生命周期，模型切换即重置），以 `physics_delta` 步进。
- `apply_model_input` 中指针→Angle/EyeBall 的线性映射替换为物理输出；`mirror_pointer_tracking_*`
  设置继续生效（在物理输入端做镜像，而不是物理之后）。
- `rendering/automatic.rs` 的确定性眨眼/呼吸扩展为受强度调制：hunt > 0.35 期间锁定眨眼，
  pet > 0.45 或 sleepy > 0.5 时闭眼（`EyeLSmile` 权重），hunt 期间呼吸幅度收窄、瞌睡时放慢。
  该 ADR 原本的"同输入同输出"确定性由物理状态承接：物理是状态机，重放帧必须用相同的
  步进序列，测试全部用固定 dt 驱动。
- 摸头互动：桌面上以"指针在模型包围盒内的移动路程"近似 KuroCat 的划动计数；小屏设备端
  触摸划动天然等价，同一物理在两端生效。
- 关键常数（来自 KuroCat v1.3.3 `CatPhysics.hpp`，MIT）：hunt 进入阈值鼠标速度 460px/s、
  上升速率 0.45+boost×1.15、衰减 0.65/s、头部弹簧刚度 88+hunt×75；摸头每次划动
  +能量+0.08、衰减 1.4/s、惬意闭眼阈值 0.45。

## 依据与验证

- KuroCat 的物理与渲染分离干净（`CatPhysics` 不碰任何平台 API），移植风险集中在常数标定，
  不在架构。Live2D 模型的 `physics3.json` 继续负责头发/衣服的物理，两者互不覆盖
  （我们写的参数与它的输入参数集不相交）。
- 不引入新依赖、不改动输入采集层；`gamepad` 模型的摇杆参数路径不受影响。
- 验收：`cat_physics` 单测（弹簧收敛、hunt 进出、blink 锁定、模型切换重置）；
  四个模型逐一手动验证转头跟随、快速甩鼠标进捕猎、划动摸头、闲置瞌睡；
  `just check` 全绿。

## 后续

- 三键踩脚等带美术的特性等新模型（已记录参数需求：后脚 + `CatParamHindFoot` 系列）。
- 手柄摇杆驱动 hunt/视线（`CatParamStickLX/RY` 已存在，可接同一个弹簧）。
