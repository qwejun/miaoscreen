# ADR 0101 — KuroCat 走旁路渲染通道，不进入模型目录

- 状态：已采纳
- 日期：2026-11-24

## 背景

产品的模型体系以 Live2D 包为单位：`CommittedModel` 来自 `resources/models/<id>/`，
`RuntimeRenderer` 的 `active` 持有一个加载好的 `Live2dModel` 与它的 motion/expression
层，`ModelOrigin` 只有 `Preset` 与 `Installed` 两个值。

KuroCat 是程序化模型：几何每帧由弹簧算出，唯一的资源是一行调色板像素。它没有
`cat.model3.json`，没有 moc3，也没有 motion 文件。

## 决定

在 `RuntimeRenderer` 里为它开一条旁路，而不是把它塞进 `ActiveRenderModel`：

- `RuntimeRenderer::procedural` / `procedural_pending` 与 `active` 互斥。
- 新命令 `RuntimeCommand::ActivateProceduralModel(Appearance)`。
- 首帧仍然带 `model_commit`，走同一套 overlay 握手——原因是同一个：纹理没进 GPU
  之前画出来的帧是黑的。
- `evaluate()` 在入口分流：有 procedural 就不走 Live2D 的参数/动效/物理路径。

选择项以字符串 id 表达：`kurocat` 与 `kurocat-<0..71>`（`Appearance::key()`）。
这样不需要给 `ModelSource` / `SettingsModelOrigin` 加第三个值，配置文件、模型页、
快捷键表都不必改类型。

## 后果

- 安卓小屏与桌面 overlay 零改动：帧仍然是 `vertices + indices + texture_id`。
- 模型页能列出并切换它：`settings_model_catalog` 注入一条 `BuiltIn` 伪条目，激活在
  `select_model` 里分流到 `select_procedural`。这一层的取舍见 ADR-0102。
- 皮肤切换 = 换 id 后缀，重新 `prepare_procedural`（纹理内容变了，必须重新握手）。
