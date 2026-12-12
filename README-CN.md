# Z-ROX 修改器（GTA VI 单机增强版 · 简体中文汉化）

本项目基于 [x225franc/Z-ROX-Mod-Menu](https://github.com/x225franc/Z-ROX-Mod-Menu) 进行完整简体中文化改造，专为 **GTA VI** 离线单机环境（兼容 **VIctory** / **Larp** 运行环境）打造。

> **免责声明**：本仓库不包含任何游戏本体代码、资源、可执行文件或密钥。仅限用于你合法拥有的单机游戏副本，**严禁用于任何联机/线上模式**。使用前请做好存档备份，风险自负。

---

## 汉化特性

- **全界面简体中文化**：主菜单、子菜单、开关状态（`开` / `关`）、底部详细功能说明、游戏内 HUD 提示、`Z-ROX.exe` 注入器控制台提示与文件选择弹窗。
- **保留英文搜索兼容性**：游戏内「刷出载具」页面的搜索框仅支持英文按键输入，因此载具名称与厂商保持英文原名，确保在中文界面下依然能通过输入英文快速搜车；角色、武器套装、传送预设地点与保险箱密码表均已全面中文/双语化。
- **载具分类与拼音搜车**：**「刷出载具」** 新增「按载具类型分类」（跑车与超跑、肌肉与经典车、轿车、SUV越野、摩托、飞机、船只、警用军用、商用等）与「按载具品牌分类」浏览方式；搜索框内置 2 万+ 汉字全量拼音映射表，支持直接输入中文拼音首字母缩写（如 `ybn` / `cws` / `glbz`）或全拼（如 `yabanni` / `chawosi` / `gonglubazhe`）以及英文混合搜索。
- **金钱管理区分现金与银行**：**「金钱管理」** 拆分为「身上现金」（安全上限 `$20,000`，避免超出导致商店付款异常）与「银行账户 (BuckMe)」（上限 `$999,999,999`，支持自动刷银行存款、批量存入/扣除与快速重置为 `$100,000`），并实时显示两项余额。
- **无限专注（Focus）**：**「角色属性」** 新增「无限专注」开关，开启后启用专注模式时不消耗专注槽（不改上限、不影响正常充能，卸载修改器时自动恢复原入口）。
- **思源黑体全常用字嵌入**：通过 `crates/zrox/menu/sync_cn_font.py` 在源码字符基础上完整嵌入 GB2312 全部 6,763 个常用简体汉字及额外游戏高频用字，同步覆盖 `NotoSansSC-Regular` 与 `NotoSansSC-Bold`（Regular 正文与 Bold 右侧详情/厂商名均不再出现缺字方块 `▪`），并重新编译 Scaleform `menu.gfx`。
- **全兼容手柄与键盘防冲突拦截（含 500ms 自动失效保护）**：整合 `IGameInputReading::GetGamepadState`/`GetKeyCount`/`GetKeyState` COM 虚表拦截、宿主加载器键盘 IAT 过滤（仅拦截按键按下，始终放行 `RI_KEY_BREAK` 抬起事件防止卡键）以及 17 处手柄写入链式钩子；开启 **「菜单屏蔽游戏操作」** 时可彻底阻断方向键上打开手机、方向键下显示 HUD 及键盘搜索输入（如输入车名 `W/A/S/D` 字母）向游戏透传，`500ms` 超时自动失效看门狗与零关联禁用（`also_related = false`）确保关闭菜单或卸载后人物始终可立即移动。
- **低延迟响应与小键盘/连车传送支持**：改用 Win32 实时键盘轮询与紧急线程直通机制消除操作迟滞，支持方向键/小键盘按住连续滚动，支持连同当前载具一起传送（含地图标记点、预设地点、向前传送与保存点）。
- **Windows 控制台 UTF-8 修复**：注入器 `Z-ROX.exe` 启动时自动调用 `SetConsoleOutputCP(65001)`，解决简体中文 Windows 默认 GBK 控制台下的中文乱码问题。

---

## 使用方法

1. 先按平常方式启动游戏（支持任意 VIctory 或 Larp 构建版本）。
2. 双击运行编译好的 `Z-ROX.exe`（若无法自动识别游戏主程序路径，按弹窗提示选择你的游戏 `.exe` 即可）。
3. 提示注入成功后，进入游戏：
   - **打开/关闭菜单**：`F4` 或手柄 `RB + 方向键左`
   - **菜单操作**：
     - 方向键 / 小键盘：`↑`/`Numpad8` 上移，`↓`/`Numpad2` 下移，`Enter`/`Numpad5`/`→`/`Numpad6` 确认或进入，`Esc`/`Numpad0`/`←`/`Numpad4` 返回或关闭，`PageUp`/`Numpad9` 上翻页，`PageDown`/`Numpad3` 下翻页
     - 手柄：`十字键上/下` 移动，`A`/`十字键右` 确认，`B`/`十字键左` 返回，`LB`/`RB` 翻页（支持按住连发）
   - **常用快捷键**：
     - `F5`：刷出配置载具
     - `F6`：发放配置武器
     - `F7`：清除通缉
     - `F8`：切换永不通缉
     - `F9`：切换角色无敌
     - `F10`：生成随从
     - `F11`：放置物体
     - `F12`：实体探测器（`Shift+F12` 查看准星前方目标）
4. 如需在不重启游戏的情况下更新新版：先在菜单最底部点击 **「卸载 Z-ROX」**，再运行新版本 `Z-ROX.exe`。

---

## 编译方式

### 方式一：GitHub Actions 云端一键编译与自动发布 Release（推荐，无需本机安装环境）

1. 将本仓库推送到你自己的 GitHub 仓库（确保包含 `.github/workflows/build-cn.yml`）。
2. **仅编译下载**：打开 GitHub 仓库页面的 **Actions** -> **Build & Release Z-ROX CN**，点击 **Run workflow**（或推送至 `main` 分支），构建完成后在任务底部的 **Artifacts** 中下载 `Z-ROX-CN-win64`。
3. **自动发布 Release**：推送以 `v` 开头的版本标签（例如 `git tag v0.2.7-cn.1 && git push origin v0.2.7-cn.1`），或在手动点击 **Run workflow** 时勾选 **「同时创建/更新 GitHub Release」**，构建完成后会自动在仓库 **Releases** 页面发布压缩包、单文件 `.exe` 及 `SHA256SUMS.txt`。

### 方式二：Windows 本机编译

需要提前在本机安装：
- **Rust**（MSVC 工具链：`x86_64-pc-windows-msvc`）
- **Haxe 4**（如 4.3.7）
- **Python 3**

安装完成后在仓库根目录运行 PowerShell 脚本即可一键完成字体同步、`menu.gfx` 重编与最终 EXE 编译：

```powershell
.\build.ps1
```

编译产物位于：
- `target\release\Z-ROX.exe`
- `target\release\zrox-patch.exe`

---

## 修改中文文案后的字体同步

如果你后续增改了 `mods/examples/trainer/src/lib.rs`、`cheats.rs` 或 `Menu.hx` 中的中文文案，只需运行：

```powershell
python crates/zrox/menu/sync_cn_font.py --download-fonts --verify-fonts
```

脚本会自动重新提取所有非 ASCII 字符、压缩合并 Unicode 区间并更新 `crates/zrox/menu/Menu.hx`，同时校验 `NotoSansSC-Regular.ttf` 和 `NotoSansSC-Bold.ttf` 对全部字符 100% 覆盖。

---

## 开源协议

- 修改器代码遵循原仓库的 **GPL-3.0-or-later** 协议（见 [LICENSE](LICENSE)）。若分发编译后的二进制文件，请按 GPLv3 协议一并公开源码。
- 内嵌菜单字体使用 Google **Noto Sans SC**，遵循 **SIL Open Font License 1.1**（见 `crates/zrox/menu/NotoSansSC-OFL.txt`）。
