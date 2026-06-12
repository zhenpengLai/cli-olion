# Codex CLI 与 xterm.js 光标/输入法漂移分析

日期：2026-06-12

## 背景

当前现象只在嵌入式 xterm.js 渲染 Codex CLI 时出现，原生命令行中运行 Codex 不出现漂移。表现包括：

- 删除字符时，视觉光标或输入法候选框会短暂漂到末尾或其他区域，然后跳回。
- `working` 状态刷新时，视觉光标可能在输入栏、`working` 行和尾部之间短暂漂移。
- 左右移动输入光标时，视觉光标可能短暂漂到尾部。
- 实际输入内容没有漂移，说明 PTY 输入数据本身大概率是正确的。
- 输入法附着在漂移位置一起移动，说明漂移对象很可能是 xterm.js 的隐藏 textarea/IME 锚点，而不是 Codex 的文本模型。

因此问题应优先按“Codex TUI 高频重绘 + xterm.js textarea/IME 锚点同步”方向分析，而不是把它视为普通输入框内容错位。

## 当前本地状态

当前被控端使用的 xterm 版本为：

- `@xterm/xterm`: `^5`
- lockfile 中实际版本：`5.5.0`
- `@xterm/addon-fit`: `^0.10`
- `@xterm/addon-web-links`: `^0.11`
- `@xterm/addon-webgl`: `^0.18`

此前为解决漂移尝试过的 host 侧过滤、xterm 6 升级、WebGL 禁用、resize 抑制、DEC 2026 批处理等改动已按维护性要求回退。后续不应继续叠加缺乏上游依据的 ANSI 过滤。

## xterm.js 侧可疑点

### 1. textarea/IME 锚点跟随当前 buffer 光标

源码位置：

- `xtermjs/xterm.js/src/browser/CoreBrowserTerminal.ts`
- `xtermjs/xterm.js/src/browser/input/CompositionHelper.ts`

xterm.js 使用隐藏的 `.xterm-helper-textarea` 捕获输入和承载 IME 锚点。其位置不是固定在应用输入框，而是根据 terminal buffer 中的当前光标计算：

- `cursorX = buffer.x`
- `cursorTop = buffer.y * cellHeight`
- `cursorLeft = cursorX * cellWidth`
- 然后设置 `textarea.style.left/top/width/height/lineHeight`

这意味着只要 VT 解析过程中当前 buffer 光标被移动到中间绘制位置，隐藏 textarea 和 IME 锚点就可能短暂移动。

### 2. onCursorMove 会触发 textarea 同步

源码位置：

- `CoreBrowserTerminal.ts`

xterm.js 在 cursor move 事件中调用 `_syncTextArea()`。这对普通 shell 没问题，但对高频全屏 TUI 有风险：

1. TUI 为了 diff 绘制，会频繁 `MoveTo` 到不同屏幕区域。
2. xterm.js 解析到每次光标移动后同步 textarea。
3. 浏览器 IME 可能捕捉到这些中间位置。
4. TUI 最后把光标放回真实输入位置，但 IME 或视觉锚点已经出现短暂漂移。

### 3. xterm.js master 已出现针对 agentic CLI 的相关修复线索

xterm.js 当前 master 的 `CoreBrowserTerminal.ts` 中，`compositionstart` 处理处已有非常相关的注释，大意是：

- 高频动态 TUI，例如 agentic CLI，会 aggressive reprint。
- 如果 IME 在 partial render 中触发，textarea 位置可能被锁定到错误位置。
- 因此在 `compositionstart` 前强制 `_syncTextArea()`，再启动 composition helper。

这条线索非常关键，因为它直接说明 xterm.js 上游已经把“agentic CLI 高频重绘导致 IME 位置错误”当作真实问题处理。

当前本地使用的是 xterm 5.5.0，已确认本地 bundled `lib/xterm.mjs` 的 compositionstart 逻辑没有这段新的同步补丁。

## Codex CLI 侧可疑点

源码位置：

- `openai/codex/codex-rs/tui/src/custom_terminal.rs`
- `openai/codex/codex-rs/tui/src/tui.rs`
- `openai/codex/codex-rs/tui/src/tui/frame_requester.rs`

### 1. 每帧先写 diff，再最终设置真实光标

`custom_terminal.rs` 的绘制流程大致是：

1. `try_draw()` 创建 frame。
2. render callback 填充 ratatui buffer。
3. `flush()` 输出当前 frame 与上一 frame 的 diff。
4. 根据 `frame.cursor_position` 显示光标并 `set_cursor_position(position)`。
5. 最后 flush backend。

也就是说，在一帧内，真正的输入光标位置是在 diff 输出完成后才设置的。

### 2. diff 绘制过程中会多次 MoveTo 到绘制区域

`draw()` 处理 diff command 时，如果当前写入位置不连续，会执行 `MoveTo(x, y)`。这些 `MoveTo` 是绘制用的中间光标位置，不一定是用户输入光标。

对原生终端来说，这通常只是不可感知的绘制过程。但在 xterm.js 中，每次 `MoveTo` 都可能更新 buffer cursor，并触发 textarea/IME 锚点同步。

这能解释以下现象：

- 删除字符时需要重绘输入区域和行尾，容易出现中间光标。
- `working` 状态刷新时会重绘状态行，光标可能短暂移动到 `working` 行。
- 左右移动光标时，Codex 仍会按 TUI 帧重绘，xterm 可能捕获到尾部或其他区域的中间态。
- 输入普通字符时不明显，可能是因为最终光标更新很快，或浏览器输入事件路径没有触发 composition/IME 锚定重算。

### 3. Codex 存在清屏和全屏重绘路径

`custom_terminal.rs` 中还有以下高影响操作：

- `clear_after_position()`
- `clear_visible_screen()`
- `clear_scrollback()`
- `clear_scrollback_and_visible_screen_ansi()`

其中硬清屏序列包含类似：

```text
ESC[r ESC[0m ESC[H ESC[2J ESC[3J ESC[H
```

这些操作会放大 xterm.js 的 viewport、scrollback、光标和 textarea 同步问题。它们不是漂移的唯一原因，但会增加漂移概率。

## 成因链路假设

当前最合理的链路是：

```text
Codex TUI 高频 diff 绘制
  -> 一帧内输出多个 MoveTo / Clear / Print
  -> xterm.js 解析每个中间 MoveTo，更新 buffer.x / buffer.y
  -> CoreBrowserTerminal._syncTextArea() 把隐藏 textarea 移到当前 buffer 光标
  -> 浏览器 IME/候选框跟随 textarea
  -> Codex 帧末尾再把真实光标放回输入位置
  -> 用户看到“短暂漂移然后跳回”
```

因此，“实际输入内容不漂，但输入法和视觉光标漂”是符合该链路的。

## 相关上游 Issue / PR 线索

需要继续跟踪的上游链接：

- xterm.js issue: `xtermjs/xterm.js#5801`
  - 涉及 DEC 2026 synchronized output 与 `ESC[2J`/ED2 对 viewport 的影响。
  - 明确提到 `claude-code`、`codex`、`copilot-cli` 等 agentic CLI。
- xterm.js issue: `xtermjs/xterm.js#5745`
  - 涉及 Codex 在 xterm.js host 中 scrollback/normal buffer 行为异常。
- OpenAI Codex issue: `openai/codex#14277`
  - `--no-alt-screen` 仍有 fullscreen redraw/clear 行为。
- OpenAI Codex issue: `openai/codex#10331`、`openai/codex#20063`
  - `--no-alt-screen` 不等同于真正 append-only 行模式。
- OpenAI Codex issue: `openai/codex#5439`、`openai/codex#4898`
  - 涉及 IME/backspace/视觉状态不一致。
- Pane PR: `dcouple/Pane#120`
  - 曾采用过滤 DEC 2026 同步块内 `ESC[2J` 的方向。
  - 本项目此前类似方向未彻底解决漂移，不建议直接照搬为主方案。

## 推荐验证方向

### 优先级 1：验证 xterm.js 上游 textarea/IME 修复

最小验证目标：

- 找到包含 `compositionstart` 前 `_syncTextArea()` 补丁的 xterm.js 版本或 commit。
- 只针对该变化做升级或 patch 试验。
- 不同时引入 DEC 过滤、WebGL 禁用、resize 抑制等其他变量。

验证观察点：

- 中文输入法候选框是否还会在删除/左右移动/working 刷新时漂移。
- 视觉光标是否仍短暂跳到 `working` 行或尾部。
- 输入内容是否仍正常。
- 大量输出和 resize 场景是否有回归。

### 优先级 2：让 textarea 同步避开 Codex 绘制中间态

如果上游版本不能直接解决，可考虑在 host 侧做更小的定向实验：

- 不改 PTY 字节流。
- 不过滤 Codex 输出。
- 只控制 xterm textarea/IME 锚点同步时机。

可能方向：

- 在 Codex 会话中延迟 textarea position 同步到一帧 render 后。
- 在短时间内收到大量 cursor move 时，只保留最后一次稳定位置。
- composition 开始前强制同步到当前最终 cursor，避免 IME 锚定 partial render 中间态。

风险：

- xterm.js 的 `_syncTextArea()` 是内部实现，不是稳定 public API。
- 直接 monkey patch 内部方法维护成本较高。
- 如果处理不当，可能影响普通 shell、复制粘贴、屏幕阅读器或 IME 输入。

### 优先级 3：长期架构替代

如果 xterm.js 与 Codex 高频 TUI 的兼容性持续不可控，可以评估更重的架构：

- headless terminal mirror：后端使用 headless VT parser 维护最终屏幕快照，前端只渲染稳定 snapshot/delta。
- Rust terminal parser + WebView renderer：用 Rust 侧解析 VT，前端只显示已合并后的稳定网格。
- libghostty / alacritty_terminal / ghostty-web 等替代方案。

这些方向维护成本明显更高，应作为长期方案，不建议作为当前小修入口。

## 不建议继续推进的方向

以下方向此前已经验证不够明确或维护成本偏高，不建议继续叠加：

- 对 Codex 输出做复杂 ANSI 字符串过滤。
- 按特定序列过滤 `ESC[2J`、DEC 2026 或清屏块。
- 为 Codex 单独禁用 WebGL 作为主修复。
- 大范围 resize 抑制或写入批处理。
- 修改 Codex CLI 输出协议，除非上游有明确修复方案。

## 结论

当前最可疑的问题点是 xterm.js 隐藏 textarea/IME 锚点在 Codex TUI 一帧绘制的中间光标位置上被同步。Codex 最终光标位置是正确的，所以真实输入内容不漂；但 xterm.js 的 textarea 和浏览器 IME 可能短暂绑定到中间态位置，导致用户看到光标和候选框漂移。

下一步应优先验证 xterm.js upstream 中针对 agentic CLI / compositionstart 的修复，而不是继续维护 host 侧 ANSI 过滤方案。
