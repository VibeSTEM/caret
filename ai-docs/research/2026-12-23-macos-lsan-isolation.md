# macOS LSan 分配隔离记录

2026-12-23；跟踪 [#303](https://github.com/VibeSTEM/caret/issues/303)。Caret 测试构建来自 `fd97eba`（基于 `ed1aaaab`，含 #305 的局部 `const` 修复），本机 macOS 27.2.1 (26B131)、Apple Silicon、Xcode 27.3、Qt 6.12.0、仓库 LLVM 22.1.7，`asan-ubsan` 构建，Qt offscreen。以下是本机观察，不替代 macOS Nightly runner 的验收。

## Caret 定向测试

构建并执行 `cargo sanitize --profile asan-ubsan`；本机沙箱内外部 symbolizer 启动失败，31 项中 26 项失败，该环境不适合归因。用生成的 `target/native/debug-sanitizer-address-undefined` 构建，在宿主机以相同的 `ASAN_OPTIONS=detect_leaks=1` 和 `LSAN_OPTIONS=suppressions=<仓库>/tests/fixtures/sanitizers/macos-system-frameworks-lsan.supp` 定向执行：

```sh
ASAN_OPTIONS=detect_leaks=1 \
  LSAN_OPTIONS="suppressions=$PWD/tests/fixtures/sanitizers/macos-system-frameworks-lsan.supp" \
  ctest --test-dir target/native/debug-sanitizer-address-undefined \
  -R '^Qml\.DocumentInteraction$' --output-on-failure
```

四次测试函数均为 55/55 通过，CTest 均因 LSan 失败。四次均报告 24 bytes / 1 allocation，栈为 `CGCMSConverterConvertColorComponents` → CoreGraphics glyph rendering → CoreText → Qt CoreText 字形绘制；其中三次还各报告 1128 bytes / 1 allocation：两次栈为 `__CFTSDGetTable` → CoreFoundation → SkyLight `update_devices_from_data_internal` → libdispatch，另一次经过 `CFBundleCopyBundleURL` 与 CoreFoundation run loop。SkyLight 栈与 [Nightly 51182785609](https://github.com/VibeSTEM/caret/actions/runs/51182785609/job/158081370873) 的 1128 字节栈相似；Nightly 另一笔 64 字节 CoreAnalytics 分配本轮未出现。本机与 runner 的 OS 和运行环境不同，不能计算 runner 上的发生率。

进一步在相同宿主配置下直接运行 `target/native/debug-sanitizer-address-undefined/qml/caret_shell_load_test --caret-test-class 4 latinKeyTranslationPreservesNonUsLayouts` 三次：每次 Qt Test 均为 3/3（含初始化和清理）通过，LSan 每次均报告 1128 字节 SkyLight 设备回调栈和 4096 字节 SkyLight 自动释放池栈（一次经过 `__CPSNoticeNewConnection_block_invoke`，两次经过 `CGSGetMainConnectionMachPort` 和设备连接回调）；第三次另有一笔 1128 字节 CoreFoundation bundle/run-loop 栈。这缩小了运行范围，但该可执行文件仍含 Caret，不能作为独立所有权证据。

## 独立 Qt 探针

以下不链接 Caret，仅创建 Qt Quick 场景并绘制文本。相同工具链和 suppression 下，宿主机连续三次均报告上述 24 字节 CoreGraphics 栈；仅显示空白 `QQuickWindow` 的变体连续五次未报告泄漏，亦未复现 1128 字节栈。此结果支持 24 字节报告可以不依赖 Caret 代码出现，但不证明对象所有权或长期泄漏。

`probe.cpp`：

```cpp
#include <QtGui/QGuiApplication>
#include <QtQuick/QQuickView>
#include <QtCore/QTimer>
#include <QtCore/QUrl>
int main(int argc, char **argv) {
    QGuiApplication app(argc, argv);
    QQuickView window;
    window.setSource(QUrl::fromLocalFile(QStringLiteral("/private/tmp/caret-303-text.qml")));
    if (window.status() != QQuickView::Ready) return 2;
    window.show();
    QTimer::singleShot(2000, &app, &QGuiApplication::quit);
    return app.exec();
}
```

`/private/tmp/caret-303-text.qml`：

```qml
import QtQuick
Rectangle { width: 640; height: 480; color: "white"; Text { text: "Caret 公式 text 测试 ∑"; font.pixelSize: 24 } }
```

在仓库根目录，将 `probe.cpp` 保存至 `/private/tmp/caret-303-qt-text-probe.cpp`，再运行（SDK 路径按本机 Xcode 版本调整）：

```sh
llvm=.toolchain/tools/llvm/22.1.7-4177245188b0a30a6539c96b361dea56f253485756bfd8927a6a59e7301e7806/LLVM-22.1.7-macOS-ARM64/bin
qt="$PWD/.toolchain/qt/staging"
"$llvm/clang++" -std=c++17 -isysroot /Applications/Xcode.app/Contents/Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX27.3.sdk \
  -fsanitize=address,undefined -I "$qt/include" -F "$qt/lib" -Wl,-rpath,"$qt/lib" \
  /private/tmp/caret-303-qt-text-probe.cpp -framework QtQuick -framework QtQml \
  -framework QtGui -framework QtCore -o /private/tmp/caret-303-qt-text-probe
QT_QPA_PLATFORM=offscreen QT_PLUGIN_PATH="$qt/plugins" QML_IMPORT_PATH="$qt/qml" \
  ASAN_OPTIONS=detect_leaks=1 \
  LSAN_OPTIONS="suppressions=$PWD/tests/fixtures/sanitizers/macos-system-frameworks-lsan.supp" \
  /private/tmp/caret-303-qt-text-probe
```

另一个独立探针只构造 `QGuiApplication`（offscreen），调用 `TISCreateInputSourceList(nullptr, true)`，读取数量、释放返回的 CFArray 并退出；不链接 Caret。宿主机连续五次均报告 1128 字节 `__CFTSDGetTable` → `update_devices_from_data_internal` 栈，以及 4096 字节自动释放池分配。探针使用上面的编译选项，将源文件替换为下列内容、链接 `-framework Carbon -framework QtGui -framework QtCore`，并保留相同 sanitizer 环境变量：

```cpp
#include <QtGui/QGuiApplication>
#include <Carbon/Carbon.h>
int main(int argc, char **argv) {
    QGuiApplication app(argc, argv);
    CFArrayRef sources = TISCreateInputSourceList(nullptr, true);
    if (!sources) return 2;
    CFIndex count = CFArrayGetCount(sources);
    CFRelease(sources);
    return count > 0 ? 0 : 3;
}
```

进一步删除 Qt，单独编译 Carbon 探针（从上例删除 Qt 头和 `QGuiApplication`，并将 `main` 改为无参数），使用相同 Clang、SDK、sanitizer、LSan 配置并只链接 `-framework Carbon`：五次均有 1128 字节 SkyLight 设备回调栈及 4096 字节自动释放池分配；其中两次还多一笔 1128 字节分配。该结果支持此设备回调栈不依赖 Qt 或 Caret，但尚未证明系统线程退出时对象生命周期或泄漏归属，不能单凭此结果添加 suppression。后续需调查退出期回调与所有权，并重新运行 #294 之后的实际三平台 Nightly。不得仅凭系统栈、一次成功或此探针的 24 字节结果认定 #303 已解决，也不全局关闭 LSan。
