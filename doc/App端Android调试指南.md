# App 端 Android 调试指南

## 前置环境

- VSCode
- Node.js 和 npm
- Rust 工具链
- Android Studio
- Android SDK、Android SDK Platform、Android SDK Build-Tools
- Android SDK Command-line Tools
- Android Emulator 或开启 USB 调试的 Android 真机

确认 Android SDK 路径可被 Tauri CLI 识别。Windows 常见路径：

```powershell
$env:ANDROID_HOME="C:\Users\<你自己的用户名>\AppData\Local\Android\Sdk"
```

建议把 `ANDROID_HOME` 和 `%ANDROID_HOME%\platform-tools` 写入系统环境变量，然后重新打开 VSCode。

Windows 上还需要开启开发者模式，否则 Tauri Android 构建在创建 `.so` 符号链接时会失败：

```text
Settings -> System -> For developers -> Developer Mode
```

如果命令行默认 Java 版本过高或过低，使用 Android Studio 自带 JBR：

```powershell
$env:JAVA_HOME="C:\Program Files\Android\Android Studio\jbr"
$env:Path="$env:JAVA_HOME\bin;$env:Path"
```

如果 `app: android init` 报错找不到 command line tools，在 Android Studio 中打开：

```text
Settings -> Languages & Frameworks -> Android SDK -> SDK Tools
```

勾选并安装：

```text
Android SDK Command-line Tools (latest)
```

安装后应存在：

```text
%ANDROID_HOME%\cmdline-tools\latest\bin\sdkmanager.bat
```

首次拉取项目后，在仓库根目录打开 VSCode，先运行任务：

```powershell
Tasks: Run Task -> app: install dependencies
Tasks: Run Task -> app: android init
```

`app: android init` 只需要在 Android 工程目录未生成时执行一次。

## 模拟器调试

1. 在 Android Studio 的 Device Manager 中启动模拟器。
2. 在 VSCode 运行任务：

```powershell
Tasks: Run Task -> app: android dev emulator
```

该任务执行：

```powershell
npm run android:dev
```

Tauri CLI 会启动 Vite dev server，并把 App 安装到当前模拟器。

## 真机调试

1. 手机和开发电脑连接到同一个局域网。
2. 手机开启开发者选项和 USB 调试。
3. 用 USB 连接手机，确认授权弹窗。
4. 在 VSCode 运行任务：

```powershell
Tasks: Run Task -> app: android dev physical device
```

该任务执行：

```powershell
npm run android:dev:device
```

脚本使用 `tauri android dev --host`，Tauri CLI 会使用局域网地址暴露 dev server。登录页里的服务器地址不要用 `localhost`，真机需要填写开发机或服务器在手机可访问网络中的地址，例如：

```text
http://192.168.1.10:3000
```

## Android Studio 调试

需要原生断点、Gradle 配置或查看 Logcat 时，在 VSCode 运行：

```powershell
Tasks: Run Task -> app: open Android Studio
```

该任务执行：

```powershell
npm run android:studio
```

## 构建 Debug APK

```powershell
Tasks: Run Task -> app: android debug apk
```

对应命令：

```powershell
npm run android:build:debug
```
