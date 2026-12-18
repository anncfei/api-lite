# ADR-0004：统一弹窗、确认与焦点语义

- 状态：已接受（v0.2.7）
- 日期：2026-12-16

## 背景

业务弹窗各自实现遮罩、Escape 监听和宽度类；确认操作混用原生 `window.confirm`/`window.alert` 与自定义弹窗。原生确认框会阻塞 WebView、外观与主题不一致，并且容易在异步流程中把“发问”和“执行”拆开——历史清空曾在弹窗打开前清空记录。嵌套弹窗还可能出现 Escape 同时关闭多层、焦点丢失或滚动穿透。

## 决策

- 所有业务弹窗使用 `src/components/Modal.tsx`，通过 `size` 档位（`sm`–`2xl`）控制宽度，页脚使用 `footer` 插槽，视觉（圆角、边框、阴影、遮罩、头部/页脚分隔）只在此维护。
- `src/lib/dialogStack.ts` 维护弹窗层栈与 `body` 滚动锁计数。只有栈顶层响应 Escape、遮罩点击与 Tab 焦点循环；`dismissible=false` 的强制弹窗（旧历史处置）不响应关闭。
- `ConfirmProvider`/`useConfirm` 提供应用内 `confirm` 与 `notify`。确认请求用队列串行处理，确认按钮 resolve `true`，取消、X、Escape、遮罩或组件卸载 resolve `false`；只有确认后才执行清空、删除、恢复等操作。
- 危险操作使用 `tone: "danger"` 与 `.btn-danger`；重要备份删除保留两次确认；通知（`notify`）只提供“知道了”。
- `Modal` 打开时优先聚焦 `[data-autofocus]`，否则聚焦首个可聚焦控件；Tab 在弹窗内循环；关闭时恢复触发元素焦点。
- 命令面板也渲染在 `Modal` 中（`zLevel="palette"`），移除自建遮罩与 Escape 监听；确认层使用 `zLevel="confirm"`，保证始终位于业务弹窗与命令面板之上。

## 影响

- 新增/调整业务弹窗时只使用 `Modal` 与 `useConfirm`，禁止原生 `window.confirm`/`window.alert` 或自建 `fixed inset-0` 遮罩。
- 旧 E2E 依赖 `.z-50` 类名选择弹窗，现改为 `getByRole("dialog", { name })` 语义定位。
- 测试覆盖：`dialogStack` 单测（栈顶判定、幂等释放、滚动锁恢复）；E2E 覆盖历史清空取消不生效、确认后清空、嵌套确认 Escape 只关闭顶层与焦点恢复。

## v0.2.8 硬化

- 确认框主操作（确认/通知）在打开或切换到下一请求后有 300 ms 冷却，且忽略 `event.detail > 1` 的连点；`ConfirmDialogHost` 按 request id 重建，取消不受冷却限制。重要备份两步确认因此不会在双击下穿透。
- 全局快捷键在 `getDialogDepth() > 0` 时全部禁用（Ctrl+K/Ctrl+S/Ctrl+Enter/Ctrl+T/Ctrl+W）；命令面板不能在更高层弹窗上打开，只能从无弹窗状态进入。
- `Modal` 挂载时仅在 `isTopDialogLayer` 时才自动聚焦；卸载时若仍有更底层弹窗，把焦点交给最上层兄弟弹窗的 `[data-autofocus]`/首个可聚焦元素，否则恢复触发元素，触发元素不可聚焦时回退到 `main[data-app-main]`（此焦点策略在 v0.2.9 修正为优先恢复原触发元素，见下）。
- 破坏性动作在确认前设置 busy 标记并禁用入口，确认后的异步执行使用 `try/finally` 释放；store 对 `clearHistory`/`restoreBackup` 使用单飞，并发第二次调用被跳过（v0.2.9 起返回可区分的 skipped 结果，见下）。
- 测试覆盖：`Modal`/`ConfirmProvider` 组件测试（jsdom）、store 单飞与快捷键守卫单测，以及 E2E 的快捷键守卫、二次确认防双击、嵌套焦点恢复场景。

## v0.2.9 栈顶契约与结果语义

- `dialogStack` 按实际栈序动态计算 z-index 并通知订阅弹窗；普通弹窗以 50、命令面板 60、确认 70 为基准，任何时刻栈顶最高。不再仅依赖固定 z 常量。
- `Modal` 清理时优先恢复 `previousFocus`（即使原触发元素在父弹窗内部），`canRestoreFocus` 检查 connected、可见性（非零 clientRects/布局框）、未 disabled/aria-disabled、非 `body`；不可恢复时回退到剩余栈顶弹窗的面板焦点，再回退 `main[data-app-main]`。
- 所有弹窗打开入口（设置/环境/导入/旧历史/冲突/关闭未保存提示/toast“查看”）在已有弹窗层时拒绝打开；命令面板只能在无弹窗状态打开，确认队列仍由 `ConfirmProvider` 单独处理。
- 全局快捷键抽离为 `handleAppShortcut`：Ctrl+K/S/Enter/T/W 在任何弹窗打开时仍 `preventDefault`，但不执行应用动作。
- 破坏性 store 动作返回 `success`/`failed`/`skipped`；`clearHistory`、`deleteCollection`/`deleteRequest`/`deleteEnvironment`、`restoreBackup`/`deleteBackup`/`resetData`、旧历史处置使用单飞且备份恢复/删除/重置为全局互斥键；UI 仅在成功时清空草稿/选中，失败保留内容。
- 测试覆盖：Modal 嵌套焦点/回退/动态 z、Confirm 队列、EnvironmentDialog 失败保留草稿、singleFlight 并发、shortcuts、dialogStack、store 结果语义；E2E 覆盖弹窗内 Ctrl+T 守卫、嵌套弹窗 z-index 与焦点回到行内触发按钮。
