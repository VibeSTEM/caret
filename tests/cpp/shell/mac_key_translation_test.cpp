// 独立进程验证系统键盘布局，隔离 Carbon 输入源初始化与文档窗口的生命周期。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

#include "document_canvas/latin_key_translation.hpp"
#include <QObject>
#include <QString>
#include <QtTest/qtest.h>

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

QTEST_MAIN(MacKeyTranslationTest)
#include "mac_key_translation_test.moc"
