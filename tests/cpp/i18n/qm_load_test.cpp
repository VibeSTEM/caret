/// 验证语言 .vs 生成的 QM 能从构建树资源加载并按预期翻译核心文案。
#include <QByteArray>
#include <QFile>
#include <QObject>
#include <QString>
#include <QTranslator>
#include <QtTest/qtest.h>
#include <initializer_list>
#include <qtestcase.h>
#include <qtmetamacros.h>

namespace {

struct TranslationRow {
    const char* suffix;
    const char* context;
    const char* source;
    QString expected;
};

struct LocaleExpectations {
    const char* locale;
    std::initializer_list<TranslationRow> rows;
};

} // namespace

class QmLoadTest : public QObject {
    Q_OBJECT

  private slots:
    static void everySupportedDictionaryLoads_data();
    static void everySupportedDictionaryLoads();
    static void supportedDictionariesTranslateCoreStrings_data();
    static void supportedDictionariesTranslateCoreStrings();
};

void QmLoadTest::everySupportedDictionaryLoads_data() {
    QTest::addColumn<QString>("locale");
    QTest::newRow("en") << QStringLiteral("en");
    QTest::newRow("zh_Hans") << QStringLiteral("zh_Hans");
    QTest::newRow("zh_Hant") << QStringLiteral("zh_Hant");
    QTest::newRow("ja") << QStringLiteral("ja");
}

void QmLoadTest::everySupportedDictionaryLoads() {
    QFETCH(QString, locale);
    const QString resource = QStringLiteral(":/i18n/caret_%1.qm").arg(locale);
    QVERIFY2(QFile::exists(resource), qPrintable(resource));
    QTranslator translator;
    QVERIFY2(translator.load(resource), qPrintable(resource));
}

void QmLoadTest::supportedDictionariesTranslateCoreStrings_data() {
    QTest::addColumn<QString>("locale");
    QTest::addColumn<QByteArray>("context");
    QTest::addColumn<QByteArray>("source");
    QTest::addColumn<QString>("expected");

    const LocaleExpectations suites[] = {
        {"en",
         {{"cancel", "DialogAction", "Cancel", QStringLiteral("Cancel")},
          {"ok", "DialogAction", "OK", QStringLiteral("OK")},
          {"numbered_list", "CommandCompletion", "Numbered list", QStringLiteral("Numbered list")},
          {"operation_failed", "App", "The document operation could not be completed.",
           QStringLiteral("The document operation could not be completed.")}}},
        {"zh_Hans",
         {{"cancel", "DialogAction", "Cancel", QStringLiteral("取消")},
          {"ok", "DialogAction", "OK", QStringLiteral("确定")},
          {"untitled", "WindowTitleBar", "Untitled", QStringLiteral("未命名")},
          {"saving", "WindowTitleBar", "Saving", QStringLiteral("保存中")},
          {"edited", "WindowTitleBar", "Edited", QStringLiteral("已编辑")},
          {"saved", "WindowTitleBar", "Saved", QStringLiteral("已保存")},
          {"numbered_list", "CommandCompletion", "Numbered list", QStringLiteral("编号列表")},
          {"operation_failed", "App", "The document operation could not be completed.",
           QStringLiteral("文档操作未能完成。")}}},
        {"zh_Hant",
         {{"cancel", "DialogAction", "Cancel", QStringLiteral("取消")},
          {"ok", "DialogAction", "OK", QStringLiteral("確定")},
          {"untitled", "WindowTitleBar", "Untitled", QStringLiteral("未命名")},
          {"saving", "WindowTitleBar", "Saving", QStringLiteral("儲存中")},
          {"edited", "WindowTitleBar", "Edited", QStringLiteral("已編輯")},
          {"saved", "WindowTitleBar", "Saved", QStringLiteral("已儲存")},
          {"numbered_list", "CommandCompletion", "Numbered list", QStringLiteral("編號清單")},
          {"operation_failed", "App", "The document operation could not be completed.",
           QStringLiteral("文件操作無法完成。")}}},
        {"ja",
         {{"cancel", "DialogAction", "Cancel", QStringLiteral("キャンセル")},
          {"ok", "DialogAction", "OK", QStringLiteral("OK")},
          {"untitled", "WindowTitleBar", "Untitled", QStringLiteral("無題")},
          {"saving", "WindowTitleBar", "Saving", QStringLiteral("保存中")},
          {"edited", "WindowTitleBar", "Edited", QStringLiteral("編集済み")},
          {"saved", "WindowTitleBar", "Saved", QStringLiteral("保存済み")},
          {"numbered_list", "CommandCompletion", "Numbered list", QStringLiteral("番号付きリスト")},
          {"operation_failed", "App", "The document operation could not be completed.",
           QStringLiteral("文書の操作を完了できませんでした。")}}},
    };

    for (const LocaleExpectations& suite : suites) {
        const QString locale = QString::fromLatin1(suite.locale);
        for (const TranslationRow& row : suite.rows) {
            const QByteArray row_tag = QByteArray(suite.locale) + "/" + row.suffix;
            QTest::newRow(row_tag.constData())
                << locale << QByteArray(row.context) << QByteArray(row.source) << row.expected;
        }
    }
}

void QmLoadTest::supportedDictionariesTranslateCoreStrings() {
    QFETCH(QString, locale);
    QFETCH(QByteArray, context);
    QFETCH(QByteArray, source);
    QFETCH(QString, expected);

    const QString resource = QStringLiteral(":/i18n/caret_%1.qm").arg(locale);
    QTranslator translator;
    QVERIFY2(translator.load(resource), qPrintable(resource));
    QCOMPARE(translator.translate(context.constData(), source.constData()), expected);
}

QTEST_GUILESS_MAIN(QmLoadTest)
#include "qm_load_test.moc"
