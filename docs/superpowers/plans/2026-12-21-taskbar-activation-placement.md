# 任务栏点击激活与显示器自适应实施计划

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans (recommended) to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 在 Rust/WinUI 3 版 WindowLockMaster 中，仅当用户点击某显示器任务栏并激活本程序时，把窗口放到该显示器，并按该屏幕分辨率、DPI 和工作区自动调整大小。

**Architecture:** 在现有 WinEvent/窗口控制线程之外增加只记录任务栏点击意图的鼠标钩子；UI 主线程联合判断点击意图、前台窗口和隐藏/最小化恢复状态后调用现有 `Placement`。尺寸计算保持纯函数，外框移动继续使用现有 Win32 位置验证和状态恢复逻辑。

**Tech Stack:** Rust 2021、Win32 API、Microsoft.UI.Xaml/WinUI 3、现有 naui 固定 Git revision、Cargo、Python 隔离测试脚本。

**Spec:** `docs/superpowers/specs/2026-12-21-taskbar-activation-placement-design.md`

## Global Constraints

- 仅接受 `Shell_TrayWnd` 和 `Shell_SecondaryTrayWnd` 左键任务栏点击。
- 任务栏意图有效期为 1500ms。
- 只有本程序成为前台窗口且从隐藏/最小化恢复时才消费意图。
- 鼠标移动、点击其他程序任务栏、普通拖动和已正常显示窗口不得触发移动。
- 同一显示器不得调用位置写入。
- 低分辨率时窗口缩小并保留滚动区域，不能移到另一显示器。
- 保留普通、最大化、最小化状态。
- 测试只使用专用 fixture、独立数据目录和隔离构建输出；不修改旧 Python 版或用户正式运行数据。
- 版本从 `2.0.2` 升到 `2.0.3`，旧 Release 和桌面包不覆盖。

## Review Focus

- 任务栏点击后其他程序抢到前台：意图必须保留或超时清除，不能移动 WindowLockMaster。
- 任务栏双击或右键：只处理左键按下，不能误产生移动意图。
- Shell_TrayWnd 与 Shell_SecondaryTrayWnd：两种任务栏都必须映射到正确显示器。
- 低分辨率/DPI 变化：尺寸必须在工作区内，内容区域仍可滚动。
- 本程序已经正常显示：激活事件不得重复 `SetWindowPos`；测试必须断言位置写入次数为 0。

---

### Task 1: 任务栏点击意图捕获

**Files:**
- Modify: `src/backend/platform.rs` 或新建 `src/taskbar_intent.rs`
- Modify: `src/backend.rs`
- Test: `src/backend.rs` 单元测试或 `scripts/verify-taskbar-activation.py`

**Interfaces:**
- Produces `TaskbarIntent { monitor: MonitorDevice, created_at: Instant, sequence: u64 }`。
- Produces `TaskbarIntentStore::record(point, root_hwnd)`、`TaskbarIntentStore::take_if_fresh(now) -> Option<TaskbarIntent>`。
- 使用 `Shell_TrayWnd`/`Shell_SecondaryTrayWnd` 类名过滤，TTL 固定 `Duration::from_millis(1500)`。

- [ ] **Step 1: Write failing deterministic tests**
  - 记录主任务栏点击返回对应 `DISPLAY1`。
  - 记录副任务栏点击返回对应 `DISPLAY2`。
  - 其他窗口点击不记录。
  - `now > created_at + 1500ms` 返回 `None`。
  - 消费一次后第二次返回 `None`。

- [ ] **Step 2: Run tests and verify failure**

Run: `cargo test --locked --lib taskbar_intent`
Expected: new tests fail because the store/filter is not implemented.

- [ ] **Step 3: Implement `TaskbarIntentStore`**
  - 低级鼠标钩子只处理左键按下。
  - 通过 `WindowFromPoint`、`GetAncestor`、`GetClassNameW` 判断任务栏根窗口。
  - 通过 `MonitorFromPoint` 和 `GetMonitorInfoW` 保存设备名，不在线程中操作 WinUI 或移动窗口。
  - 其他鼠标事件直接放行。

- [ ] **Step 4: Run tests**

Run: `cargo test --locked --lib taskbar_intent`
Expected: all new intent tests pass.

- [ ] **Step 5: Commit**

```bash
git add src/taskbar_intent.rs src/backend.rs
git commit -m "feat: record taskbar activation intent"
```

### Task 2: 激活联合判断与消费

**Files:**
- Modify: `src/ui.rs`
- Modify: `src/main.rs` if the hook lifecycle needs wiring
- Test: `scripts/verify-taskbar-activation.py`

**Interfaces:**
- Consumes `TaskbarIntentStore::take_if_fresh`。
- Adds `should_consume_taskbar_activation(hwnd, was_hidden, was_iconic, foreground, intent) -> bool`.
- Calls `Placement::move_to_monitor` only after the predicate returns true.

- [ ] **Step 1: Write failing tests**
  - foreground HWND 等于本程序、窗口从隐藏恢复、意图未过期 → `true`。
  - foreground 是其他 HWND → `false`。
  - 窗口已正常显示 → `false`。
  - 意图过期 → `false`。
  - 没有意图 → `false`。

- [ ] **Step 2: Run focused tests and verify failure**

Run: `cargo test --locked --lib taskbar_activation`
Expected: predicate tests fail before implementation.

- [ ] **Step 3: Implement activation path**
  - 在 UI 轮询中读取本程序 HWND、前台 HWND、可见/最小化状态和 intent。
  - 只在隐藏/最小化恢复边沿消费 intent；消费后立即清除。
  - 从托盘恢复也保留原有 `TrayAction::Open` 行为；如果有新鲜任务栏意图，优先把目标传给 Placement。
  - 失败只记录 `TASKBAR_MOVE_ERROR`，不重复重试或产生抽搐。

- [ ] **Step 4: Run focused and full unit tests**

Run: `cargo test --locked --lib`
Expected: all tests pass, including existing 13 regression tests.

- [ ] **Step 5: Commit**

```bash
git add src/ui.rs src/main.rs src/taskbar_intent.rs
 git commit -m "feat: move manager on taskbar activation"
```

### Task 3: 分辨率/DPI 自适应尺寸

**Files:**
- Modify: `src/placement.rs`
- Modify: `src/presentation.rs`
- Test: `src/placement.rs`

**Interfaces:**
- Adds `content_size_for_work_area(work: RECT, dpi: u32) -> (f64, f64)`。
- Adds/uses `fit_frame(frame, work, center)` to clamp outer frame fully inside work area.
- `Placement::move_to_monitor(window, device)` uses target work area and DPI before final verification.

- [ ] **Step 1: Add failing pure tests**
  - 2048×1104 at 96 DPI returns the normal capped content size.
  - 800×520 at 96 DPI returns content bounded by the work area.
  - 640×440 at 144 DPI still returns positive DIP dimensions and frame containment.
  - Target monitor with negative coordinates keeps frame inside its own work area.
  - Same target monitor does not call `SetWindowPos`.

- [ ] **Step 2: Run tests and verify failure**

Run: `cargo test --locked --lib placement`
Expected: new size tests fail before the helper is implemented.

- [ ] **Step 3: Implement adaptive sizing**
  - Convert physical work-area size to DIP using `dpi / 96.0`.
  - Reserve title bar, frame, padding and status footer before clamping.
  - Use a normal maximum, a low-resolution minimum, and never exceed the work area.
  - Keep list `ScrollViewer` enabled; do not increase window size by crossing monitors.
  - Call `Window::set_size` before the final outer-frame clamp.

- [ ] **Step 4: Run tests**

Run: `cargo test --locked --lib placement`
Expected: all placement tests pass.

- [ ] **Step 5: Commit**

```bash
git add src/placement.rs src/presentation.rs
 git commit -m "fix: adapt manager size to target work area"
```

### Task 4: Real isolated taskbar/activation integration test

**Files:**
- Create: `scripts/verify-taskbar-activation.py`
- Modify: `scripts/verify-tray-monitor.py` if shared HWND helpers are extracted
- Test: dedicated fixture process and package EXE only

**Interfaces:**
- Launches `WindowLockMasterRust.exe --readonly --data-dir <fresh-dir>`.
- Uses only the owned PID/HWND and real taskbar HWNDs.
- Reads `ui.log` and exact final window monitor/bounds/state.

- [ ] **Step 1: Add the failing integration harness**
  - Use `Shell_TrayWnd` and `Shell_SecondaryTrayWnd` bounds to click their taskbar button area.
  - Activate the app through the real taskbar click path.
  - Assert target monitor equals taskbar monitor.
  - Add negative case with mouse movement only and another taskbar button.

- [ ] **Step 2: Run against the current implementation**

Run: `python scripts/verify-taskbar-activation.py`
Expected: the new positive assertion fails before taskbar intent handling exists.

- [ ] **Step 3: Run after implementation**

Run: `python scripts/verify-taskbar-activation.py`
Expected:
- taskbar click + activation moves once to the clicked monitor;
- mouse-only and other-program taskbar cases do not move;
- same-monitor activation has zero position writes;
- hidden/minimized/maximized states are preserved;
- log contains one `TASKBAR_MOVE` and no repeated move loop.

- [ ] **Step 4: Commit**

```bash
git add scripts/verify-taskbar-activation.py scripts/verify-tray-monitor.py
 git commit -m "test: verify taskbar activation placement"
```

### Task 5: Version, package, and release verification

**Files:**
- Modify: `Cargo.toml` to `2.0.3`
- Modify: `README.md`
- Modify: `docs/verification-2.0.0.md` or create `docs/verification-2.0.3.md`
- Modify: `.github/workflows/rust-release.yml` only if package version is hard-coded
- Test: existing `scripts/package-manager.py` and CI workflow

- [ ] **Step 1: Update version and documentation**
  - Document taskbar-click + activation behavior and DPI/work-area resizing.
  - Preserve the full extracted app-local runtime requirement.

- [ ] **Step 2: Run the full local gates**

Run:
```bash
cargo test --locked --lib
cargo build --locked --release --features portable --bin WindowLockMasterRust --bin WindowLockMasterTrayProbe --bin WindowLockMasterOwnedMoveTest
python scripts/package-manager.py
python scripts/verify-taskbar-activation.py
python scripts/verify-compact-window.py
python scripts/verify-tray-monitor.py <owned-pid> <fresh-log>
```

Expected: tests pass, package smoke exits 0, both low-resolution cases stay on the target monitor, taskbar activation produces one move, tray monitor menu remains functional, and ZIP integrity/checksum readback pass.

- [ ] **Step 3: Inspect staged files**

Run: `git diff --cached --check` and `git status --short`
Expected: no credentials, no `target/`, `toolchain/`, `research/`, `artifacts/`, runtime data, or old desktop bundles.

- [ ] **Step 4: Commit and push**

```bash
git add Cargo.toml Cargo.lock README.md docs scripts src .github
 git commit -m "feat: place manager on taskbar activation"
 git push origin HEAD:main
```

- [ ] **Step 5: Tag and verify CI/Release**

```bash
git tag -a v2.0.3 -m "WindowLockMaster Rust v2.0.3"
git push origin v2.0.3
```

Read back `refs/heads/main`, the peeled tag, the tag-triggered workflow, the published Release, ZIP size, and SHA-256 asset content. Do not claim release completion until all gates are successful.
