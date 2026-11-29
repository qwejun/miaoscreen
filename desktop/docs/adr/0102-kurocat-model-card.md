# ADR 0102 — 程序化模型以目录条目 + 皮肤行进入模型页

- 状态：已采纳
- 日期：2026-11-24

## 背景

ADR-0101 让 KuroCat 能渲染，但模型页的目录来自 `resources/models/` 的包扫描：一个
没有 `cat.model3.json` 的模型不会被扫描到，因此用户在 UI 里看不到它，只能手改配置
文件里的 `model.selected_model.id`。

KuroCat 还比一个包多一层：它有 72 种外观（4 毛色 × 3 键盘 × 6 眼睛）。把 72 种都做成
卡片会让目录被一个模型占满；只做一张卡又让那 71 种只能靠改配置访问。

## 决定

### 一张卡，一条皮肤行

`settings_model_catalog` 在包扫描结果前面插入一条伪条目：

- `id` 是**当前选中的那个 id**（`kurocat-<key>`），不是固定值。这样切换后卡片自己仍
  是"使用中"的那张，用户按下的卡不会变成另一张。
- `origin = BuiltIn`，`directory = None`。目录、删除、改名这些能力都从这两个字段派生，
  所以它自然没有"打开文件夹"，也不会被误当成可删除的包。
- `cover` 指向 `resources/kurocat/cover-<coat>.png`。图片不在 `resources/models/`
  下面：那个目录是逐包扫描的，一个不含包的子目录会被报成坏模型；`resources/kurocat`
  只有图片，没有扫描会看它。

协议是数据驱动的，UI 不认识 KuroCat：

```rust
pub struct SettingsModelEntry {
    // ...
    pub skins: Vec<SettingsModelSkin>,   // 空 = 这个模型只有一张图
}
pub struct SettingsModelSkin { pub id: String, pub title: String }
```

包模型的 `skins` 永远是空；程序化模型由 app 层填 4 项。卡片在 `skins` 非空时渲染一行
胶囊按钮，选中项用 accent 边框与文字标出。

### 点皮肤 = 选模型

皮肤按钮不做新命令，它构造 `SettingsModelKey { id: skin.id, origin }` 并调用
`select_model`——和点任意一张卡完全同一条路径。等待、失败上报、写配置、启动恢复全部
自动复用，`select_model` 里的 `procedural_appearance` 分流把它接到
`select_procedural`。

因此切换皮肤保留另外两个轴：id 由 `Appearance { coat, ..current }.key()` 生成，键盘
与眼睛不变。

### 手分配必须显式给出

`InputState::model_snapshot` 按 `InputBindings` 决定按键归属，**没有归属的按键在到达
渲染器之前就被丢弃**（ADR-0042：为看不见的图按下的爪是错误反馈）。包模型的手表来自它
自己 ship 的按键贴图；程序化模型没有贴图，如果沿用上一个模型的绑定，大半键盘都不会动。

所以激活时先发 `SetInputBindings`，内容由 `input_bindings_for_procedural_model()` 生成：
Keyboard/Keypad 页 `0x00..=0xE7` 里每一个 `keymap::from_hid` 认得的键都绑定，左右手取
`keymap::prefers_viewer_left_paw`。手柄一个都不绑——猫没有手柄图。

这条绑定表与画家画的 63 个键帽是同一张表，`settings::tests::kurocat_model` 断言两者相等。

## 后果

- 模型页第一张卡就是 KuroCat，可点、可换 4 种毛色；72 种外观仍可按 id 寻址
  （`kurocat-0` … `kurocat-71`），后续要暴露键盘/眼睛只需给 `skins` 填更多项。
- 皮肤行的按钮在 tab 序列之外（普通 `div` 上的 `on_click`），键盘用户仍可用卡片的
  激活按钮；这是本次交付里已知的可达性缺口。
- 没有目录 ⇒ 不能改名、不能换封面、不能删除。这是有意的：程序化模型没有可写的副本，
  给它一个假的编辑流程只会让用户改完发现没生效。
