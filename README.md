# CLI Remote Manager

CLI Remote Manager 是一个多 CLI 远程管理系统，用于在桌面被控端运行本地终端和 AI CLI，并通过移动端或控制端进行远程会话控制。

> [!WARNING]
> 本软件仍处于开发阶段，尚未经过严格、完整的安全测试和稳定性测试。被控端具备启动本地命令行、访问本地目录、接收远程输入等较高权限，使用前请充分评估风险。若需要部署到长期运行或多人使用环境，必须严格限制网络暴露面、账号权限、设备绑定、命令执行范围和访问控制规则。

当前项目包含：

- `server`：公网/局域网中继服务，提供账号、设备绑定、WebSocket 转发和会话控制。
- `tauri-client`：被控端桌面应用，运行在开发电脑上，负责启动本地 Shell、Claude Code、Codex CLI、Gemini CLI 等会话。
- `tauri-app`：控制端应用，支持桌面/Android 调试，用于登录、绑定设备、选择目录、创建/恢复会话和远程发送指令。
- `shared`：服务端、被控端和控制端共享的协议与 RPC 类型。

## 功能

- 用户注册、登录和 JWT 鉴权
- 被控端设备注册、绑定和远程连接开关
- 控制端远程查看设备列表并进入终端
- 支持本地 Shell、Claude Code、Codex CLI、Gemini CLI
- 支持目录历史、目录下历史会话列表和会话恢复入口
- 支持终端实时输出、历史回放和多会话管理
- 被控端显示资源占用统计
- Android 模拟器默认连接宿主机 `10.0.2.2:3000`

## 技术栈

- Rust workspace
- Axum + Tokio + WebSocket
- SQLite + SQLx
- Tauri 2
- React + TypeScript + Vite
- xterm.js

## 环境要求

- Rust stable
- Node.js 和 npm
- Tauri 2 CLI
- Windows 上推荐安装 Visual Studio Build Tools
- Android 调试需要 Android Studio、SDK、NDK 和可用模拟器或真机
- 使用 AI CLI 前，需要先在宿主机安装并登录对应 CLI，例如 `claude`、`codex`、`gemini`

## 快速开始

安装前端依赖：

```powershell
cd tauri-client
npm install

cd ..\tauri-app
npm install
```

启动服务端：

```powershell
cargo run -p server
```

默认监听地址为 `127.0.0.1:3000`。如需修改：

```powershell
$env:BIND_ADDR = "0.0.0.0:3000"
cargo run -p server
```

启动被控端桌面应用：

```powershell
cd tauri-client
npm run tauri -- dev
```

启动控制端桌面调试：

```powershell
cd tauri-app
npm run tauri -- dev
```

Android 模拟器调试：

```powershell
cd tauri-app
npm run android:dev
```

在 Android 模拟器中访问宿主机服务时，服务器地址使用：

```text
http://10.0.2.2:3000
```

真机调试时，服务器地址应填写电脑在同一局域网中的 IP，例如：

```text
http://192.168.1.10:3000
```

## 打包

打包被控端桌面应用：

```powershell
cd tauri-client
npm run tauri -- build
```

生成的安装包通常位于：

```text
target/release/bundle/
```

打包 Android 调试 APK：

```powershell
cd tauri-app
npm run android:build:debug
```

## 常用配置

服务端环境变量：

| 变量 | 默认值 | 说明 |
| --- | --- | --- |
| `BIND_ADDR` | `127.0.0.1:3000` | 服务监听地址 |
| `DATABASE_URL` | `data/cli_remote.db` | SQLite 数据库路径 |
| `JWT_SECRET` | 开发默认值 | JWT 签名密钥，生产环境必须修改 |

被控端需要能在系统 PATH 中找到对应 CLI：

```powershell
claude --version
codex --version
gemini --version
```

## 待优化项

- Codex CLI 在被控端 xterm.js 中渲染时，仍存在低概率视觉光标/输入法候选框漂移问题；原生命令行中暂未复现。当前判断与 Codex TUI 高频重绘和 xterm.js textarea/IME 锚点同步有关，详见 [Codex CLI 与 xterm.js 光标/输入法漂移分析](./doc/codex-xterm-cursor-drift-analysis.md)。

## 开发命令

Rust 构建：

```powershell
cargo build
```

服务端构建：

```powershell
cargo build -p server
```

被控端构建：

```powershell
cargo build -p tauri-client
```

前端构建：

```powershell
cd tauri-client
npm run build

cd ..\tauri-app
npm run build
```

## 安全说明

本项目会在被控端启动本地命令行进程，并允许已登录、已绑定的控制端远程发送输入。部署时应注意：

- 当前版本仍在开发中，未经严格安全审计，不建议直接用于生产环境或不可信网络
- 生产环境必须修改 `JWT_SECRET`
- 不要把服务端直接暴露到不可信公网，除非已经配置好 HTTPS、访问控制和账号策略
- 只绑定可信控制端
- 被控端开启远程控制前，确认当前账号和设备绑定关系正确
- 不要在远程会话中输入不应被远端看到的敏感信息
- 如部署在服务器、办公电脑或共享设备上，应对服务监听地址、防火墙、反向代理、账号注册、设备绑定、命令执行权限和日志保留策略作严格限制

## 许可证

本项目基于 MIT License 开源，详见 [LICENSE](./LICENSE)。
