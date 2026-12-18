# Rust crate 分级

更新日期：2026-12-18。本文定义 Rust workspace crate 与上游 `yuki-kit`、`vibestem-kit` 的前缀约定、分级、允许依赖和职责边界；全局图见[依赖图](dependency-graphs.md)，跨语言约束见[分层索引](../layering.md)。

## 前缀与上游规则

- **`yuki-*`**：通用跨平台原语与工程工具，维护在独立上游仓库 `Yuki-Nagori/yuki-kit`。Caret 在根 `Cargo.toml` 中通过固定完整 Git `rev` 消费 `yuki-platform` 与 `yuki-xtask`。
- **`vibestem-*`**：面向 VibeSTEM 的通用领域能力（网格几何、`.vs` DSL），维护在独立上游仓库 `VibeSTEM/vibestem-kit`。Caret 在根 `Cargo.toml` 中通过固定完整 Git `rev` 消费 `vibestem-grid-layout` 与 `vibestem-dsl-core`。
- **`caret-*`**：编辑器专用的文档模型、编辑、排版、应用服务、构建策略与语言边界。

分层红线（由 `cargo lint layering --check` 与上游 kit CI 共同强制）：

1. `vibestem-*` 与 `yuki-*` 不得依赖任何 `caret-*`，按 Cargo 真实包名（含 `package =` 重命名）检查普通、构建、开发、可选和目标特定依赖。
2. `yuki-platform` 与 `vibestem-grid-layout` 不依赖其他 workspace crate；第三方系统绑定按 feature 和目标条件启用，默认不启用。
3. 每个上游 kit crate 自带 `version`、`edition`、`license`、`description` 和 lint，可脱离 Caret 独立测试。
4. 应用标识、工具目录、日志名、默认上下文/catalog、资源根类别由调用方传入，上游 kit 不内置 Caret 专有名称。
5. 窗口、Qt 标准目录和系统外观留在原生适配层。
6. Caret 引用的全部外部 `vibestem-*` 包必须来自 `https://github.com/VibeSTEM/vibestem-kit` 且锁定到同一个 40 位 `rev`；全部外部 `yuki-*` 包必须来自 `https://github.com/Yuki-Nagori/yuki-kit` 且锁定到同一个 40 位 `rev`。

## Rust 分级

下面列出每个 Caret workspace crate 的允许依赖（含上游 `yuki-*` / `vibestem-*` 边）；`{}` 表示不依赖其他 workspace 或 kit crate。依赖只能指向更低层，L3 内没有依赖边。

```text
上游 yuki-kit（固定 Git rev，不得依赖 caret-*）
├── yuki-platform: {}
└── yuki-xtask: {yuki-platform}

上游 vibestem-kit（固定 Git rev，不得依赖 caret-*）
├── vibestem-grid-layout: {}
└── vibestem-dsl-core: {}

L1 基础
├── caret-build: {yuki-platform}
└── caret-font-roles: {}

L2 叶子
└── caret-doc: {}

L3 派生
├── caret-layout: {caret-doc; caret-font-roles; vibestem-grid-layout}
├── caret-structure: {caret-doc}
└── caret-math: {caret-doc; caret-font-roles; vibestem-grid-layout}

L4 会话
└── caret-engine: {caret-doc; caret-layout; caret-structure; caret-math; caret-font-roles}

L5 应用
└── caret-app: {caret-engine; caret-doc; caret-font-roles; vibestem-dsl-core (仅构建与测试)}

L6 边界
└── caret-ffi: {caret-app; yuki-platform (crash-reporting); caret-build (仅 build script)}

L7 组合根
└── caret-launcher: {caret-ffi; caret-build; yuki-platform; vibestem-dsl-core (仅 build script)}
```

`caret-build` 只负责 Caret 自有工具供给与 `CARET_TOOLCHAIN_ROOT`；可执行文件名与平台 SDK 发现委托给 `yuki-platform`。`caret-ffi` 仅在 build script 中依赖 `caret-build`（定位托管 Clang），运行时通过 `yuki-platform` 的 `crash-reporting` feature 安装崩溃处理器并传入 `"caret-native"`。

`caret-font-roles` 是无依赖的 L1 crate，统一拥有 Body、Math、Code 语义角色、当前默认族名和仓库静态字体字节。`caret-layout`、`caret-math`、`caret-engine` 与 `caret-app` 需要字体数据时直接向下依赖它；用户偏好、脚本/语言覆盖、候选顺序和 Fontique 查询仍由 `caret-layout` 管理，OpenType MATH 度量仍由 `caret-math` 管理。

`vibestem-grid-layout` 只接收调用方测量好的单元格与行度量，计算共享行框、列宽、基线、单元格位置和网格线坐标。正文行距到通用几何输入的转换由 `caret-layout` 负责；`caret-math` 使用同一行框与网格定位算法，不反向依赖正文布局。

新增 workspace 成员或依赖边须同步登记到 Cargo、依赖图与 `crates/caret-xtask/src/layering.rs` 的允许边表，未登记成员会导致分层检查直接失败。
