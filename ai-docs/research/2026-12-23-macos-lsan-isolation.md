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

## 2026-12-26 对照与所有权

同一 main `70f96050` 的三轮 macos-26-arm64 Nightly，Qml.DocumentInteraction 均 55/55。退出时 [51448002204](https://github.com/VibeSTEM/caret/actions/runs/51448002204) 和 [51674849335](https://github.com/VibeSTEM/caret/actions/runs/51674849335) 仅报告 CoreAnalytics 64 B，[51854084317](https://github.com/VibeSTEM/caret/actions/runs/51854084317/job/160313499410) 另有 SkyLight 1128 B。最新一轮镜像 20261215.0569.1。64 B 的分配链为系统退出处理器 → `CoreAnalytics::Client::sendExitBarrierWithTimeoutSync` → dispatch_async → continuation 分配。本机未复现，保留检测，待同 runner 独立取证。

本机环境同上，使用修改前 fixture 与同版 LLVM。两组系统探针均不链接 Qt 或 Caret。

- Carbon 探针将上文的枚举、读数量和释放循环 0、1、100 次，循环外等待 500 ms，每组启动五次。0 次全部干净，1 和 100 次每次都只有一笔设备更新的 1128 B，十次中另有四次出现 run loop 的 1128 B、三次出现 4096 B。前两条路径的分配均是工作线程内部调用 `__CFTSDGetTable`，分别从 SkyLight 的设备列表反序列化和 CoreFoundation 的 `____CFRunLoopSetOptionsReason_block_invoke_5` 进入。调用者持有并释放的唯一对象是枚举数组，两个异步栈都从 pthread 工作线程开始，其线程表没有通过 API 返回给调用者。
- 仅链接 CoreText、CoreGraphics、CoreFoundation。每轮创建 DeviceRGB、256×128 的 8 位 premultiplied-last 位图、24 pt Helvetica，取得 A 对应字形，在 (32,32) 调用 `CTFontDrawGlyphs`，依次释放字体、上下文和颜色空间。1 和 100 轮各运行三次，六次均有一至两笔 24 B，均由 CoreGraphics 在 `CGCMSConverterConvertColorComponents` 内部分配，绘制接口不返回转换缓冲区。省略绘制的 100 轮对照三次均无该栈。另见绘制组 8 B、对照组 112 B，未据此添加抑制。

首轮本机 Caret 完整测试只对上述三个系统路径添加匹配。不能由此推断系统退出时已释放这些对象。LSan 按栈帧子串匹配，无法限定字节数，也可能遮住以后经过同一函数的应用分配，731 B 对照只验证独立栈，系统或 LLVM 更新时移除新增规则重测。使用新 fixture，在 Carbon 枚举一次后另由 noinline 函数分配 731 B 并丢弃指针，等待 1 秒退出。LSan 列出设备回调命中一次，仍报告独立的 731 B，退出码 1。

### 同 runner 取证与测试进程隔离

macOS 26.7.3 arm64，镜像 20261215.0569.1，Qt 6.12.0 offscreen。[纯 Carbon 枚举](https://github.com/VibeSTEM/caret/actions/runs/51940750775/job/160590516228)与[独立 QtGui 三布局翻译](https://github.com/VibeSTEM/caret/actions/runs/51942365472/job/160595608657)都未出现应用报告中的 CoreAnalytics 退出栈。后者用 US、British、German 的输入源 ID 逐一获取布局，调用 UCKeyTranslate 后释放列表，运行 Qt 事件循环 0、2、15、15 秒，另测无 suppression 的 processEvents 版本。即便最后一组总数同为 1192 B，其中 64 B 也来自偏好读取的 dispatch_apply。不能按大小归因，保留 CoreAnalytics 检测。

将真实布局查询从窗口交互移到独立的 Qml.MacKeyTranslation，保留全部 10 条断言。此时本机完整测试 31/32，新增测试 3/3 通过（含初始化与清理），退出报告 4096 B。它与纯 Carbon 五轮中四轮的栈相同，均由 SkyLight 的 `__CPSNoticeNewConnection_block_invoke` 调用 objc_autoreleasePoolPush 分配页。五次单跑中三次报告另一路径，经 `devices_connection_change_handler` 的异步块调用 CGSGetMainConnectionMachPort；这一栈也见于纯 Carbon 剩下一轮与远端独立枚举。两者的池都由系统工作线程创建，调用者不持有池指针。最终用这两个具体回调匹配，设备连接块同时覆盖前述设备更新的线程表，移除重复的更新函数规则。不匹配通用自动释放池、线程表或 dispatch 分配器。

### 测试析构与进程退出之间的检查

[eb99228e 的 macOS 26.7.3 作业](https://github.com/VibeSTEM/caret/actions/runs/51945025550/job/160603941714)中，窗口测试通过，独立布局进程仍报告 1536 B / 24 笔。一个直接分配来自 CoreAnalytics 的 atExitHandler，另一个由 TISCreateInputSourceList 初始化输入源缓存时在 CFPasteboard 的 run loop 注册取消处理器。二者均为 64 B，不能归为同一路径。后者有应用调用帧，源中创建的目标 ID、过滤字典、返回数组由 ScopedCfRef 释放，布局对象和属性为借用，调用者没有获得系统回调的句柄。

LLVM 22.1.7 随附的 `sanitizer/lsan_interface.h` 说明 `__lsan_do_leak_check()` 将默认退出检查移到首次调用点，随后调用无效。只在独立布局测试的 ASan 构建使用。先退出持有 Qt 应用和测试对象的函数，再检查仍不可达的分配，保留 QtTest 返回码。它无法检测此后静态析构时产生或才失去引用的泄漏，不能证明系统释放了先前的对象。临时在该测试槽写入 `auto* lost = new volatile char[731]; lost[0] = 1;`，QtTest 3/3 通过，LSan 指向该槽并报告 731 B / 1 笔，CTest 退出 8。撤销注入后完整 32/32、该测试连续十次通过。

### 现有例外复核

本机 macOS 27.2.1 arm64、Qt 6.12.0 offscreen，沿用上文 LLVM 和构建。用以下命令保留足够长的失败栈，比较原始报告和候选规则。每轮使用同一套二进制，窗口时点实验单独重编并在实验后恢复。

```sh
unset LSAN_OPTIONS
ASAN_OPTIONS=detect_leaks=1 ctest --test-dir target/native/debug-sanitizer-address-undefined \
  --output-on-failure --test-output-size-failed 50000000 -j2
```

- 不加载任何规则时 29/32 失败。逐栈检查直接分配，未发现以 Caret 为直接分配者的证据，不能据此排除间接所有权问题。常见根路径包括 CoreFoundation 偏好读取、Objective-C 线程初始化、CoreText 字体注册、可变字体、图形颜色转换、FSEvents 和 SkyLight。布局进程提前检查仍有 9632 B / 10 笔。
- 临时对窗口入口实施同样时点调整，不加载规则，23 个窗口测试仍全部报错，还出现 QQmlMetaType 和 QQmlPropertyCache 的直接分配。放弃该变更。窗口、桌面入口及其他进程继续执行默认退出检查。
- 去掉整个对话框、目录模型和文件监视 API 的匹配，保留已复现的 FSEvents 回调。去掉重复覆盖的字体枚举、构造、字体表和字形函数等匹配。首组缩减规则仍有 19 项失败，直接分配经过 TCGFontCache 的光学尺寸变体或 QCoreTextFontEngine 初始化。恢复这两条，移除仅在间接分配中观察到的 boundingBox 和 loadAdvancesForGlyphs，14 条候选规则下 32/32。未命中的历史间歇栈仍可能复发，应保留失败并重新取证。
- Linux 单测曾在 [Qt 6.12 Nightly](https://github.com/VibeSTEM/caret/actions/runs/42446708689) 留下 320 B / 3 笔。按 [Fontconfig 初始化与清理说明](https://fontconfig.pages.freedesktop.org/fontconfig/fontconfig-devel/#FcFini)，仅在独立字体进程内的 Qt 对象全数析构后调用 FcFini。此后不能在未重新初始化时调用字体库。

### macOS 26 与本机差异

[第四轮纯 Carbon 对照](https://github.com/VibeSTEM/caret/actions/runs/51947560993/job/160611856161)在应用前执行，空对照正常，两次新进程按 US 布局过滤，均释放一个结果，各报 6048 B / 16 笔。两次均复现偏好读取和 CarbonCore 的 CacheFMMapData → CFPasteboardCopyData → CFRunLoop 注册取消处理器。处理器和 dispatch source 由系统创建并持有，外部只得到枚举数组。均未出现退出屏障，随后默认退出检查的布局测试仍有该屏障，合计 1792 B / 28 笔，不能靠预热消除。

[第五轮 macOS 26.7.3](https://github.com/VibeSTEM/caret/actions/runs/51948823524/job/160615871448)使用 14 条候选规则和析构后检查，未再报告 sendExitBarrierWithTimeoutSync，布局仍报 2560 B / 40 笔，包含内部取消处理器。32 项中 23 项失败。逐一核对 26 组直接泄漏栈：

- 17 组由 NSFont 类初始化在 CoreFoundation 注册通知，3 组由 CFPrefsSearchListSource 同步查询偏好，恢复前者并将后者限定到具体类和方法。
- 5 组来自 FSEvents 建立两个方向的端口时设置 dispatch source 回调，调用者通过 Qt 监视目录，不持有内部端口。只匹配 create_d2f_port_source、create_f2d_private_port_source，不恢复三个 Qt 层匹配。
- 1 组是独立 Carbon 对照复现的取消处理器。匹配 Carbon 的 CacheFMMapData，保留通用剪贴板、事件循环与 dispatch 分配器的检测。没有按分配大小、CoreAnalytics 或应用函数名匹配。

[同轮 Linux](https://github.com/VibeSTEM/caret/actions/runs/51948823524/job/160615871619)移除 FcInit 抑制后 ASan/UBSan 31/31、TSan 8/8，字体回滚用例在两组均通过。

[第六轮 macOS 26.7.3 arm64](https://github.com/VibeSTEM/caret/actions/runs/51949961782/job/160619443705)（e8c4f8f7，Qt 6.12.0）采用 19 条规则，ASan/UBSan 和 TSan 各 32/32，两个进程均正常退出。本机同规则 ASan/UBSan 32/32，独立 Carbon 负控命中一笔 1128 B 设备回调，仍只报告刻意泄漏的 731 B，退出 1。此前键盘测试槽内的负控验证了调整后的检查时点。这些结果支持将提前检查限于独立键盘测试，无法证明所有系统内部分配在进程退出前释放。

复验检查时点时，在干净工作树的 `MacKeyTranslationTest::latinKeyTranslationPreservesNonUsLayouts()` 函数体开头临时插入上文两句 731 B 分配和写入。使用调试构建，确认栈指向该测试槽。以下第一条应因该测试失败，第二条可单独核对报告。移除临时两句后再运行相同命令，两条都应成功。

```sh
cargo sanitize --profile asan-ubsan
cache=target/native/debug-sanitizer-address-undefined/CMakeCache.txt
compiler=$(sed -n 's/^CMAKE_CXX_COMPILER:[^=]*=//p' "$cache")
PATH="${compiler%/*}:$PATH" ASAN_OPTIONS=detect_leaks=1 \
  LSAN_OPTIONS="suppressions=$PWD/tests/fixtures/sanitizers/macos-system-frameworks-lsan.supp" \
  ctest --test-dir target/native/debug-sanitizer-address-undefined \
  -R '^Qml\.MacKeyTranslation$' --output-on-failure
```
