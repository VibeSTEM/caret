// 验证主题目录的类型化 token 安装、无效输入拒绝及失败原子性。
#include "shell_theme_catalog_test.hpp"

#ifdef CARET_ENABLE_APP
#include "caret_ffi.h"
#include "theme_catalog.hpp"
#include "theme_view_model.hpp"
#include <QByteArray>
#include <QColor>
#include <QTest>
#include <QtCore/qstring.h>
#include <QtCore/qvariant.h>
#include <QtTest/qtestcase.h>
#include <cstddef>
#include <gmock/gmock.h>
#include <string>
#include <vector>

namespace {

class BuiltinThemeRestorer final {
  public:
    ~BuiltinThemeRestorer() {
        (void)caret::install_theme_catalog(caret::ffi::builtin_theme_catalog());
    }
};

constexpr const char* kCustomValidCatalogJson = R"({
    "active":"custom",
    "themes":{"custom":{
        "accent":{"kind":"color","value":"#123456"},
        "count":{"kind":"int","value":3},
        "ratio":{"kind":"real","value":1.5},
        "enabled":{"kind":"bool","value":true}
    }}
})";

} // namespace

void ShellThemeCatalogTest::themeCatalogInstallsTypedTokensAndRejectsStructuredFailureAtomically() {
    const BuiltinThemeRestorer restore_builtin_theme;
    QVERIFY(caret::install_theme_catalog(QByteArray(kCustomValidCatalogJson)));

    const caret::ThemeViewModel view_model;
    const auto& tokens = view_model.tokens();
    std::vector<std::string> token_keys;
    token_keys.reserve(static_cast<std::size_t>(tokens.size()));
    for (auto it = tokens.cbegin(); it != tokens.cend(); ++it)
        token_keys.push_back(it.key().toStdString());

    testing::StringMatchResultListener key_mismatch;
    QVERIFY2(testing::ExplainMatchResult(
                 testing::UnorderedElementsAre("accent", "count", "ratio", "enabled"), token_keys,
                 &key_mismatch),
             key_mismatch.str().c_str());

    QCOMPARE(view_model.activeTheme(), QStringLiteral("custom"));
    QVERIFY(tokens.value(QStringLiteral("accent")).value<QColor>().isValid());
    QCOMPARE(tokens.value(QStringLiteral("accent")).value<QColor>(),
             QColor(QStringLiteral("#123456")));
    QCOMPARE(tokens.value(QStringLiteral("count")).toInt(), 3);
    QCOMPARE(tokens.value(QStringLiteral("ratio")).toDouble(), 1.5);
    QVERIFY(tokens.value(QStringLiteral("enabled")).toBool());

    auto failed_catalog = caret::ffi::builtin_theme_catalog();
    QVERIFY(failed_catalog.error_code.empty());
    failed_catalog.error_code = "theme.test_unavailable";
    failed_catalog.error_message = "structured failure";
    QVERIFY(!caret::install_theme_catalog(failed_catalog));
    QCOMPARE(view_model.activeTheme(), QStringLiteral("custom"));
    QCOMPARE(tokens.value(QStringLiteral("count")).toInt(), 3);
}

void ShellThemeCatalogTest::rejectsInvalidThemeSnapshotsAtomically_data() {
    QTest::addColumn<QByteArray>("invalid_snapshot");

    QTest::newRow("non_json") << QByteArrayLiteral("not json");
    QTest::newRow("array_root") << QByteArrayLiteral("[]");
    QTest::newRow("missing_active") << QByteArrayLiteral(R"({"themes":{}})");
    QTest::newRow("missing_active_theme")
        << QByteArrayLiteral(R"({"active":"missing","themes":{}})");
    QTest::newRow("null_theme") << QByteArrayLiteral(
        R"({"active":"custom","themes":{"custom":null}})");
    QTest::newRow("empty_theme") << QByteArrayLiteral(
        R"({"active":"custom","themes":{"custom":{}}})");
    QTest::newRow("unknown_kind") << QByteArrayLiteral(
        R"({"active":"custom","themes":{"custom":{"x":{"kind":"unknown","value":1}}}})");
    QTest::newRow("invalid_color") << QByteArrayLiteral(
        R"({"active":"custom","themes":{"custom":{"x":{"kind":"color","value":"bad"}}}})");
    QTest::newRow("wrong_int_type") << QByteArrayLiteral(
        R"({"active":"custom","themes":{"custom":{"x":{"kind":"int","value":"3"}}}})");
    QTest::newRow("wrong_bool_type") << QByteArrayLiteral(
        R"({"active":"custom","themes":{"custom":{"x":{"kind":"bool","value":1}}}})");
}

void ShellThemeCatalogTest::rejectsInvalidThemeSnapshotsAtomically() {
    const BuiltinThemeRestorer restore_builtin_theme;
    QVERIFY(caret::install_theme_catalog(QByteArray(kCustomValidCatalogJson)));

    QFETCH(QByteArray, invalid_snapshot);
    QVERIFY(!caret::install_theme_catalog(invalid_snapshot));
    const caret::ThemeViewModel current_theme;
    QCOMPARE(current_theme.activeTheme(), QStringLiteral("custom"));
    QCOMPARE(current_theme.tokens().value(QStringLiteral("count")).toInt(), 3);
    QCOMPARE(current_theme.tokens().value(QStringLiteral("ratio")).toDouble(), 1.5);
    QVERIFY(current_theme.tokens().value(QStringLiteral("enabled")).toBool());
}
#endif
