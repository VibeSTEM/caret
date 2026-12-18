# 依赖图

更新日期：2026-12-18。本文集中展示 Rust crate、上游 `yuki-kit`、`vibestem-kit` 与 native 目标的允许依赖方向；层级规则和边界要求见[分层索引](../layering.md)和[Rust crate 分级](rust.md)。

```mermaid
flowchart TB
  subgraph L7["L7 组合根"]
    launcher["caret-launcher"]
  end
  subgraph L6["L6 边界"]
    ffi["caret-ffi"]
  end
  subgraph L5["L5 应用"]
    app["caret-app"]
  end
  subgraph L4["L4 会话"]
    engine["caret-engine"]
  end
  subgraph L3["L3 派生"]
    layout["caret-layout"]
    structure["caret-structure"]
    math["caret-math"]
  end
  subgraph L2["L2 叶子"]
    doc["caret-doc"]
  end
  subgraph L1["L1 基础"]
    build["caret-build"]
    fontroles["caret-font-roles"]
  end
  subgraph YUKI["上游 yuki-kit（yuki-* 不得依赖 caret-*）"]
    platform["yuki-platform"]
  end
  subgraph KIT["上游 vibestem-kit（vibestem-* 不得依赖 caret-*）"]
    grid["vibestem-grid-layout"]
    dslcore["vibestem-dsl-core"]
  end

  launcher --> ffi
  launcher --> build
  launcher --> platform
  launcher -. "build script" .-> dslcore
  ffi --> app
  ffi --> platform
  ffi -. "build script" .-> build
  build --> platform
  app --> engine
  app --> doc
  app --> fontroles
  app -. "build/dev" .-> dslcore
  engine --> doc
  engine --> layout
  engine --> structure
  engine --> math
  engine --> fontroles
  layout --> doc
  layout --> fontroles
  layout --> grid
  structure --> doc
  math --> doc
  math --> fontroles
  math --> grid
```

```mermaid
flowchart TB
  subgraph N4["N4 入口"]
    entry["native 入口"]
  end
  subgraph N3["N3 界面"]
    qml["QML"]
  end
  subgraph N2["N2 界面能力"]
    vm["ViewModel"]
    canvas["画布"]
  end
  subgraph N1["N1 适配"]
    adapter["caret::adapters"]
  end
  staticlib["caret-ffi staticlib"]

  entry --> qml
  entry --> vm
  entry --> canvas
  entry --> adapter
  entry --> staticlib
  qml --> vm
  qml --> canvas
  vm --> adapter
  vm --> staticlib
  canvas --> adapter
  vm ~~~ canvas
```

画布和 ViewModel 互不依赖，由 native 入口把它们接在一起。逐帧绘制、命中和输入留在画布里；跨到 Rust 的是命令和页面快照，不是每个指针事件。

Rust 图中的虚线箭头表示仅构建脚本或测试依赖；它不允许 crate 在运行时代码中调用目标 crate。
