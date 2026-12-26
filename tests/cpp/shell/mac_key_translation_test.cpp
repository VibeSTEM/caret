// 独立进程验证系统键盘布局，隔离 Carbon 输入源初始化与文档窗口的生命周期。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

#include "document_canvas/latin_key_translation.hpp"
#include <QCoreApplication>
#include <QGuiApplication>
#include <QObject>
#include <QString>
#include <QtCore/qnamespace.h>
#include <QtTest/qtest.h>
#include <QtTest/qtestcase.h>
#if __has_feature(address_sanitizer)
#include <sanitizer/lsan_interface.h>
#endif

class MacKeyTranslationTest final : public QObject {
    Q_OBJECT

  private slots:
    void latinKeyTranslationPreservesNonUsLayouts();
};

void MacKeyTranslationTest::latinKeyTranslationPreservesNonUsLayouts() {
    constexpr quint32 kCocoaCapsLockFlag = 1u << 16;
    constexpr quint32 kCocoaShiftFlag = 1u << 17;
    constexpr quint32 kCocoaOptionFlag = 1u << 19;
    // 验证不同真实系统键盘布局下同一硬件键码的输出；不切换用户当前输入源，也不硬编码 US 键位。
    QCOMPARE(caret::latinTextForMacLayoutId(QStringLiteral("com.apple.keylayout.US"), 0x2Au, 0u),
             QStringLiteral("\\"));
    QCOMPARE(caret::latinTextForMacLayoutId(QStringLiteral("com.apple.keylayout.US"), 0x14u,
                                            kCocoaShiftFlag),
             QStringLiteral("#"));
    QCOMPARE(
        caret::latinTextForMacLayoutId(QStringLiteral("com.apple.keylayout.British"), 0x2Au, 0u),
        QStringLiteral("\\"));
    QCOMPARE(caret::latinTextForMacLayoutId(QStringLiteral("com.apple.keylayout.British"), 0x14u,
                                            kCocoaShiftFlag),
             QStringLiteral("£"));
    QCOMPARE(
        caret::latinTextForMacLayoutId(QStringLiteral("com.apple.keylayout.German"), 0x2Au, 0u),
        QStringLiteral("#"));
    QCOMPARE(
        caret::latinTextForMacLayoutId(QStringLiteral("com.apple.keylayout.German"), 0x06u, 0u),
        QStringLiteral("y"));
    QCOMPARE(
        caret::latinTextForMacLayoutId(QStringLiteral("com.apple.keylayout.German"), 0x10u, 0u),
        QStringLiteral("z"));
    QCOMPARE(caret::latinTextForMacLayoutId(QStringLiteral("com.apple.keylayout.German"), 0x1Au,
                                            kCocoaOptionFlag | kCocoaShiftFlag),
             QStringLiteral("\\"));
    QCOMPARE(caret::latinTextForMacLayoutId(QStringLiteral("com.apple.keylayout.US"), 0x00u,
                                            kCocoaCapsLockFlag),
             QStringLiteral("A"));
    constexpr quint32 kCocoaCommandFlag = 1u << 20;
    QVERIFY(caret::latinTextForKey(0x2Au, kCocoaCommandFlag).isEmpty());
}

static int runLayoutTests(int argc, char** argv) {
    QGuiApplication app(argc, argv);
    QCoreApplication::setAttribute(Qt::AA_Use96Dpi);
    MacKeyTranslationTest test;
    QTEST_SET_MAIN_SOURCE_PATH
    return QTest::qExec(&test, argc, argv);
}

int main(int argc, char** argv) {
    const int result = runLayoutTests(argc, argv);
#if __has_feature(address_sanitizer)
    // 在测试和 Qt 应用析构后检查一次，避免把后续 CoreAnalytics 退出回调的分配归到布局测试。
    __lsan_do_leak_check();
#endif
    return result;
}

#include "mac_key_translation_test.moc"
