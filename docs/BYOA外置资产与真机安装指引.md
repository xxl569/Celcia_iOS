# 《圣骑士塞尔西娅 ～恶毒的公主～》iOS 15/16 (TrollStore) 安装与 BYOA 外置资产指引

## 一、安装与覆盖更新（TrollStore）

1. 将生成的 `Celcia_iOS_TrollStore.ipa` 发送至 iPhone（隔空投送 / iCloud / 爱思助手等），使用 **TrollStore** 选择 `Install` 安装。
2. **后续版本更新铁律**：请直接用 TrollStore **覆盖安装**，严禁先卸载旧版再重装（卸载会连同沙盒 `Documents/` 里的 1.12 GiB 外置资产与存档一并清空）。

## 二、零转码 BYOA 外置资产拷贝清单（总计 ~1.12 GiB）

无需任何音视频转码，直接从原盘目录 `U:\anti\yz\raw_games\9\game\` 拷贝以下文件到 iPhone「文件」App → **我的 iPhone → Celcia iOS** 根目录（或爱思助手「应用游戏 → Celcia iOS → 浏览 → `Documents/`」）：

| 目标路径（相对 App `Documents/`） | 原盘来源 | 文件数 | 体积 | 说明 |
| :--- | :--- | :---: | :---: | :--- |
| `data00.odn` ～ `data08.odn` | `raw_games/9/game/data00~08.odn` | 9 | 780.54 MiB | 必需：背景/CG、立绘、脚本、SE、BGM、系统UI、名框 |
| `uif_config.json` | `raw_games/9/game/uif_config.json` | 1 | 6 KiB | 必需：897 对简中汉化字符映射表 |
| `snd/data00.odn` ～ `snd/data05.odn` | `raw_games/9/game/snd/data00~05.odn` | 6 | 367.37 MiB | 推荐：3,540 条角色语音与循环环境人声 |
| `data/Flag.odn` | `raw_games/9/game/data/Flag.odn`（或 `存档/data/Flag.odn`） | 1 | 64 KiB | 可选：只读导入原版 CG/回想解锁进度 |

- **无需拷贝**：`VAL-0034(DL).exe`、`winmm.dll`、`Uninstall.dat`、`system.ini`、`readme.txt`，以及 `snd/data06~10.odn`（5 段非主线 320×240 宣传片，49.15 MiB，默认跳过零报错）。
- **推荐目录结构**（放在 `Celcia iOS/` 根目录或 `Celcia iOS/game/` 子目录均可，APFS 大小写无关自动识别）：
  ```text
  Celcia iOS/
  ├── data00.odn ~ data08.odn
  ├── uif_config.json
  ├── snd/
  │   └── data00.odn ~ data05.odn
  └── data/
      └── Flag.odn          (可选)
  ```

## 三、首次启动与真机核心验收项

1. **首次缺包引导与自动重扫**：
   - 未拷资产时启动 App，应展示中文 BYOA 指引页；
   - 切到「文件」App 拷贝完毕后切回本 App，应自动触发重扫并进入游戏标题画面（也可点「重新扫描并挂载资产」手动触发）。
2. **3GB / 4GB 内存与切后台恢复**：
   - iPhone 8 Plus (iOS 15, 3GB) / iPhone SE3 (iOS 16, 4GB) 连续推进剧情、切换 CG/回想并退回桌面再切回，检查无 Jetsam 闪退；
   - 锁屏或切后台再切回时，BGM / BGSE / BGCV 5 轨循环音频应自动恢复播放。
3. **触控手势与交互边界**：
   - 单指轻触推进 1 句（不连跳两句），快进/自动播放时单指点画面立刻停止；
   - 双指轻触隐藏/恢复对话框（联动选项框）；上滑呼出履历与 Rollback；左右黑边区可折叠快捷栏不遮挡 4:3 原画且点击不穿透推进。

## 四、后续仅改脚本/UI 时的 Windows 本地 3 秒热打包

若后续仅修改 `project/scripts/`、`project/assets/` 或着色器而未改动 Rust 代码，无需再跑云端 CI：
- 双击工程根目录的 `打包TrollStore_PCK与IPA.bat`，3 秒即可基于 `build/ios/Celcia_iOS_Shell.zip` 产出最新 `build/ios/Celcia_iOS_TrollStore.ipa` 并自动完成 `ldid -e` 三权限与零泄漏硬检。
