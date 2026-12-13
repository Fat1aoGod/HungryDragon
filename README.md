# 好能吃的大肥龙 · HungryDragon

一个住在 Windows 任务栏里的内存小助手。悬停看占用，双击给后台程序腾腾地方，点时钟还能看到两分钟后究竟省下了多少。

**免费使用，源码公开。原版和改版都禁止商用。** 如果有人向你收取下载费，请直接从这里获取原版。

**[下载 Windows x64 便携版](https://github.com/Fat1aoGod/HungryDragon/releases/latest/download/HungryDragon-Windows-x64.zip)**  ·  [所有版本与校验值](https://github.com/Fat1aoGod/HungryDragon/releases)  ·  [使用说明](使用说明.md)  ·  [非商业许可](LICENSE)

<p align="center">
  <img src="docs/panel.png" width="342" alt="大肥龙的内存面板和按应用勾选的回收清单">
  <img src="docs/history.png" width="342" alt="自动回收和两分钟后的占用复测">
</p>

<p align="center"><sub>界面演示使用虚构数据，实际回收效果因应用而异。</sub></p>

## 第一次使用

1. 下载上面的便携版，解压后双击 `Qingzhou.exe`。这是程序沿用的文件名。无需安装 Rust 或 .NET，发布包未做数字签名。
2. 在任务栏右下角找到小龙。默认强力档只回收内存，双击即可运行。右键可以选普通、游戏或强力档，也可以关闭自动回收。
3. 点面板右上角的时钟看「加速记录」。程序切回前台时会重新用到部分数据，刚释放的数字可能会回升。

## 小龙什么时候会动手

| 触发条件 | 自动回收策略 |
| --- | --- |
| 日常内存占用达到 82% | 挑至少空闲 45 秒的后台，每批最多 2 个进程 |
| 识别到前台游戏，内存占用达到 72% | 每批最多 1 个，优先考虑后台启动器的网页组件 |
| 内存占用达到 90% | 优先采用这一档，每批最多 3 个 |

上述条件要持续约 10 秒。自动回收默认开启，只从当前档位勾选的受支持应用里挑选，跳过前台、全屏和忙碌的进程。回收后约两分钟复测。同一进程至少有三次有效记录、加权平均回升达到 70% 时，会暂停对它自动回收半小时。

自动回收不会关闭程序。手动普通档可能请求退出勾选的空闲程序。「可选关闭」和「整机回收」需要另行确认。整机回收会影响前台和游戏，切换应用时可能短暂变慢。操作前请保存工作。

## 还有哪些功能

- 任务栏内嵌图标、桌面悬浮球、加速动画和小报告。
- CPU、内存、GPU、温度和网速读数。硬件未提供的读数可能为空。
- 可选的 Clash Verge 节点用量统计，按本机观察到的连接增量计算。短连接可能漏计，服务商账单以服务商记录为准。
- 断网诊断、系统工具入口、随登录启动和按档位记忆勾选。

## 数据放在哪里

偏好和可选流量统计保存在本机 `%LOCALAPPDATA%\Qingzhou`。流量功能从本地管道读取连接计数，账本含节点名、日期和汇总字节数。进程回升记录只留在内存里。手动运行网络诊断时会进行联网检查。

**反馈问题时，请勿上传整个数据目录、流量账本、订阅链接、密钥或未打码的截图。** 有问题时建议附上系统版本、程序版本、使用档位和复现步骤。

## 从源码构建

使用 Windows x64、PowerShell 7、Rust stable 的 MSVC 工具链、Visual Studio C++ Build Tools 和 Windows SDK。项目只使用 Rust 标准库和 Windows 接口，构建无需下载第三方 crate。

```powershell
rustup override set stable-x86_64-pc-windows-msvc
.\build.ps1 -Test
```

生成的程序在 `target\release\Qingzhou.exe`。传入 `--ball` 仅启动任务栏，`--preview` 在当前目录生成演示图，`--fixture` 用独立测试子进程验证回收及数据完整性。

## 许可与参考

源码、程序、文档、立绘和图标按本项目的[非商业使用许可](LICENSE)提供。允许非商业使用、修改和免费分享。分享时须保留版权声明与许可，改版须标明已修改。禁止出售、捆绑收费或用于商业服务。

回升观察参考 [MemWise](https://github.com/dowa2013/MemWise/blob/main/core/rebound.py)，分批调整与缺页反馈参考 [RamPilot](https://github.com/ilkerprdal/RamPilot/blob/main/src/RamPilot.Core/Controller.cs)，游戏期间优先处理启动器网页的思路参考 [Steam EcoSystem Optimizer](https://github.com/nikita-yr/Steam-EcoSystem-Optimizer)。大肥龙独立实现这些策略。
