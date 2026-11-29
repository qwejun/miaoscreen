# ADR 0104 — 圆屏背景图：用户选的文件，走模型资源

- 状态：已采纳
- 日期：2026-11-26

## 背景

小圆屏跑的是本仓库的 KuroCat（ADR-0100/0101），画面是透明的：屏幕上没有背景，猫直接
落在黑色面板上。用户希望「背景放在 PC 端，可以自己上传」。

协议里其实早就有背景这一路：`RenderResources.background` 是一个可选的
`BackgroundAsset`，`publisher` 会把文件字节、宽高写进场景，安卓端
（`CatRenderer`）把它当作纹理 `-1` 铺在画布矩形上，再画所有 drawable。这条路
在此之前只被 Live2D 包用到（包里的 `resources/background.png`）。也就是说：**像素链路
一行安卓代码都不用动。**

真正缺的是两件事：

1. 程序化模型没有包，也就没有地方放 `background.png`；`resources()` 永远返回 `None`。
2. 没有让用户选文件的界面。

还有一个几何问题：背景铺的是**画布矩形**，而 KuroCat 的画布是原版窗口的 360×320
（9:8）。9:8 的矩形投到正方形屏幕上会被「contain」进一条横带，上下留黑——圆屏里一条
照片带浮在黑圈中，不是任何人的本意。

## 决定

### 画布改成正方形，图案区不动

`canvas()` 从 360×320 改成 360×360，`origin_y = 20`。每个绘制坐标都不变：图案区仍是
参考实现的 360×320，画布只是在它上下各多出 20px。

算一下就能确认屏上位置逐像素不变：改前画布宽高比 1.125 > 视口 1.0，`scaleY` 被
`viewportAspect / modelAspect` 修正成和 `scaleX` 相等（都是 `2/360`），图案区因此居中成
一条 `320/360` 高的带；改后画布就是正方形，`scaleX = scaleY = 2/360`，图案区的 y 坐标
从 0..320 变成 20..340，乘上同一个比例后落点完全一致。离线预览实测：猫的包围盒
x 64–287 不变，y 75–287 → 95–317，正好是 +20。

### 文件由用户选，拟合在模型侧

- 用户在「设备」页点「选择图片…」，走 `bongocat-platform::pick_picture`
  （原生对话框，过滤 png/jpg/jpeg）。选完先用 `image::image_dimensions` 探一下文件头，
  不是图片就报 `DeviceBackgroundInvalid`、不落盘——否则面板那边什么都不会发生，
  而界面上却显示已设置。
- 拟合（按画布比例 cover 裁剪 + 长边缩到 512）在 `bongocat-kurocat` 里做，因为画布是
  模型的属性。**不做 letterbox**：留白会在圆屏上表现为四条边，而裁掉的边角本来也没人看。
- 路径存在 `device-screen.json`（`DeviceOverlayConfig.background`）而不是 `config.json`：
  它是这块屏的外观，和横幅、时钟同一类东西；`config.json` 是带严格 JSON Schema 和
  fixture 语料的共享契约，为一个本地路径去动它不划算。

### 背景是资源，不是帧

背景随 `RenderResources` 走，而资源是一代模型发一次。所以换背景要让运行时**重新
stage** 模型：`RuntimeCommand::SetModelBackground` 存下路径，如果当前是程序化模型就
用同一个 `Appearance` 再 `prepare_procedural` 一次（提交握手照旧，面板不会画到半套
资源）。Live2D 包不受影响——它们的背景仍来自包内文件。

## 后果

- 圆屏背景换图会有一次「猫回到静止姿态」的跳变，因为重新 stage 会重置弹簧状态。
  可以接受：换背景是低频操作。
- `bongocat-app` 多了 `image` 依赖，只为文件头探测；解码仍只发生在模型侧。
- 工作区的 `image` 特性从 `png` 扩到 `png + jpeg`。用户照片多数是 JPEG，只支持 PNG
  的上传等于让大多数人必须先转格式。
- 非方形画布（Live2D 包）上设置用户背景会被拉伸，因为拟合按画布比例做、包画布是
  1.72:1。当前没有这条使用路径；真要支持，拟合逻辑已经按画布比例写，改的是 UI 提示。
