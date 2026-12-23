// Qt/QML Shell、设置和通用资源行为的集成测试入口。
#include "shell_load_test.hpp"

#include "document_units.hpp"
#include "icon_provider.hpp"
#include "platform_fonts.hpp"
#include "preferences_view_model.hpp"
#include "settings_dialog_controller.hpp"
#include "settings_view_model.hpp"
#include "shell_test_support.hpp"
#include "theme_view_model.hpp"
#include <cstddef>
#ifdef CARET_ENABLE_APP
#include "application_translator.hpp"
#include "caret_ffi.h"
#include "settings_runtime_bridge.hpp"
#include "theme_catalog.hpp"
#endif
#include <QByteArray>
#include <QChar>
#include <QColor>
#include <QCoreApplication>
#include <QDir>
#include <QElapsedTimer>
#include <QFile>
#include <QFontDatabase>
#include <QGuiApplication>
#include <QHash>
#include <QIODevice>
#include <QImage>
#include <QMetaObject>
#include <QObject>
#include <QPointF>
#include <QPointer>
#include <QQmlApplicationEngine>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQmlError>
#include <QQuickImageProvider>
#include <QQuickItem>
#include <QQuickWindow>
#include <QRectF>
#include <QRegularExpression>
#include <QSignalSpy>
#include <QString>
#include <QStringList>
#include <QTemporaryDir>
#include <QVariant>
#include <QtCore/Qt>
#include <QtCore/qtestsupport_core.h>
#include <QtGui/qtestsupport_gui.h>
#include <QtQml/qqmlextensionplugin.h>
#include <QtTest/QTest>
#include <QtTest/qtest.h>
#include <QtTest/qtestcase.h>
#include <QtTest/qtestkeyboard.h>
#include <QtTest/qtestmouse.h>
#include <limits>
#include <memory>
#include <optional>
#include <qcontainerfwd.h>
#include <utility>

namespace caret {
class SettingsViewModelTestProbe {
  public:
    static void failTheme(SettingsViewModel& settings, bool fail) {
        settings.m_fail_theme_projection_for_test = fail;
    }
    static void failTranslation(SettingsViewModel& settings, bool fail) {
        settings.m_fail_translation_install_for_test = fail;
    }
};
} // namespace caret

void ShellLoadTest::moduleImportsAndThemeBindingTracksSnapshot() {
    const QString theme =
        QString::fromUtf8(CARET_SOURCE_DIR) + QStringLiteral("/qml/Themes/Theme.qml");
    QHash<QString, QVariantMap> themes;
    themes.insert(QStringLiteral("light"), caret::shell_test::snapshot_from_theme_facade(
                                               theme, QColor(QStringLiteral("#ffffff")), 16));
    themes.insert(QStringLiteral("dark"), caret::shell_test::snapshot_from_theme_facade(
                                              theme, QColor(QStringLiteral("#111111")), 18));
    QVERIFY(themes.value(QStringLiteral("light")).contains(QStringLiteral("colorPanel")));
    caret::install_theme_snapshots(themes, QStringLiteral("light"));

    QQmlApplicationEngine engine;
    caret::install_icon_provider(engine);
    engine.addImportPath(QString::fromUtf8(CARET_QML_IMPORT_PATH));
    QQmlComponent component(&engine);
    component.setData(
        QByteArrayLiteral("import QtQuick\n"
                          "import Caret.Shell\n"
                          "Item {\n"
                          "    objectName: \"probe\"\n"
                          "    property color background: Theme.colorPanel\n"
                          "    property int body: Theme.fontBody\n"
                          "    ThemedLabel { objectName: \"label\"; text: \"Caret\" }\n"
                          "}\n"),
        QUrl());
    QVERIFY2(component.isReady(), qPrintable(component.errorString()));
    QObject* probe = component.create();
    QVERIFY(probe != nullptr);
    QCOMPARE(probe->property("background").value<QColor>(), QColor(QStringLiteral("#ffffff")));
    QCOMPARE(probe->property("body").toInt(), 16);

    auto* view_model =
        engine.singletonInstance<caret::ThemeViewModel*>("Caret.ViewModels", "ThemeViewModel");
    QVERIFY(view_model != nullptr);
    QCOMPARE(view_model->activeTheme(), QStringLiteral("light"));
    QVERIFY(view_model->availableThemes().contains(QStringLiteral("dark")));
    QCOMPARE(probe->property("background").value<QColor>(), QColor(QStringLiteral("#ffffff")));
    delete probe;
}

void ShellLoadTest::builtinCodeFontIsAvailableToQt() {
    caret::PlatformFonts fonts;
    QCOMPARE(fonts.codeFamily(), QStringLiteral("JetBrains Mono"));
    QVERIFY(fonts.containsFamily(fonts.codeFamily()));
    const QStringList styles = QFontDatabase().styles(fonts.codeFamily());
    QVERIFY(styles.contains(QStringLiteral("Regular")));
    QVERIFY(styles.contains(QStringLiteral("Bold")));
    QVERIFY(styles.contains(QStringLiteral("Italic")));
    QVERIFY(styles.contains(QStringLiteral("Bold Italic")));
}

void ShellLoadTest::autoScrollTextMovesOnlyWhenActiveAndOverflowing() {
    const QString theme =
        QString::fromUtf8(CARET_SOURCE_DIR) + QStringLiteral("/qml/Themes/Theme.qml");
    QHash<QString, QVariantMap> themes;
    themes.insert(QStringLiteral("light"), caret::shell_test::snapshot_from_theme_facade(
                                               theme, QColor(QStringLiteral("#ffffff")), 16));
    caret::install_theme_snapshots(std::move(themes), QStringLiteral("light"));

    QStringList candidate_warnings;
    QQmlApplicationEngine engine;
    caret::install_icon_provider(engine);
    engine.addImportPath(QString::fromUtf8(CARET_QML_IMPORT_PATH));
    QObject::connect(&engine, &QQmlEngine::warnings, &engine,
                     [&candidate_warnings](const QList<QQmlError>& warnings) {
                         for (const QQmlError& warning : warnings) {
                             candidate_warnings.push_back(warning.toString());
                         }
                     });
    QQmlComponent component(&engine);
    component.setData(
        QByteArrayLiteral("import QtQuick\n"
                          "import Caret.Shell\n"
                          "Item {\n"
                          "    width: 180; height: 40\n"
                          "    CommandCandidateItem {\n"
                          "        objectName: \"candidateRow\"\n"
                          "        width: 160; height: 28\n"
                          "        candidate: ({ commandId: \"struct.section.create\", "
                          "alias: \"\\\\section\", label: \"Section\", available: true, "
                          "value: null, hasChildren: false })\n"
                          "        displayAlias: \"\\\\section\"\n"
                          "        label: \"A long localized candidate label\"\n"
                          "        selected: false\n"
                          "        aliasColumnWidth: 40\n"
                          "        labelColumnWidth: 40\n"
                          "    }\n"
                          "}\n"),
        QUrl());
    QVERIFY2(component.isReady(), qPrintable(component.errorString()));
    std::unique_ptr<QObject> probe(component.create());
    QVERIFY2(probe != nullptr, qPrintable(component.errorString()));
    QQuickItem* candidate_row = probe->findChild<QQuickItem*>(QStringLiteral("candidateRow"));
    QVERIFY(candidate_row != nullptr);
    const QStringList text_roles{QStringLiteral("candidateAliasText"),
                                 QStringLiteral("candidateTitleText")};
    const QStringList rendered_values{QStringLiteral("\\section"),
                                      QStringLiteral("A long localized candidate label")};
    QList<QQuickItem*> scroll_texts;
    QList<QQuickItem*> rendered_texts;
    for (const QString& role : text_roles) {
        QQuickItem* text = candidate_row->findChild<QQuickItem*>(role);
        QVERIFY2(text != nullptr,
                 qPrintable(QStringLiteral("Missing candidate text role: %1").arg(role)));
        scroll_texts.push_back(text);
    }
    for (qsizetype index = 0; index < scroll_texts.size(); ++index) {
        QQuickItem* viewport = scroll_texts.at(index);
        QQuickItem* rendered_text =
            viewport->findChild<QQuickItem*>(QStringLiteral("renderedText"));
        QVERIFY2(
            rendered_text != nullptr,
            qPrintable(
                QStringLiteral("Missing rendered candidate text: %1").arg(text_roles.at(index))));
        QVERIFY2(
            rendered_text->isVisible(),
            qPrintable(QStringLiteral("Candidate text is hidden: %1").arg(text_roles.at(index))));
        QVERIFY2(rendered_text->property("text").toString() == rendered_values.at(index),
                 qPrintable(QStringLiteral("Candidate text role has unexpected value: %1")
                                .arg(text_roles.at(index))));
        QVERIFY2(
            rendered_text->implicitWidth() > viewport->width(),
            qPrintable(
                QStringLiteral("Candidate text does not overflow: %1").arg(text_roles.at(index))));
        rendered_texts.push_back(rendered_text);
    }

    const auto rendered_text_x = [&scroll_texts, &rendered_texts](qsizetype index) {
        return rendered_texts.at(index)->mapToItem(scroll_texts.at(index), QPointF()).x();
    };
    constexpr qreal position_tolerance = 0.5;
    const auto clips_to_column = [&](qsizetype index) {
        const QQuickItem* viewport = scroll_texts.at(index);
        // The clip may belong to the viewport or any enclosing item within the row.
        for (const QQuickItem* item = rendered_texts.at(index); item != nullptr;
             item = item->parentItem()) {
            if (item->clip()) {
                const QRectF bounds =
                    item->mapRectToItem(viewport, QRectF(0, 0, item->width(), item->height()));
                if (qAbs(bounds.left()) <= position_tolerance &&
                    qAbs(bounds.right() - viewport->width()) <= position_tolerance) {
                    return true;
                }
            }
            if (item == candidate_row) {
                break;
            }
        }
        return false;
    };
    QList<qreal> resting_positions;
    for (qsizetype index = 0; index < scroll_texts.size(); ++index) {
        QVERIFY2(clips_to_column(index), qPrintable(text_roles.at(index)));
        const qreal start = rendered_text_x(index);
        QVERIFY2(start >= -position_tolerance && start < scroll_texts.at(index)->width(),
                 qPrintable(text_roles.at(index)));
        resting_positions.push_back(start);
    }
    // Sample throughout the inactive interval to catch motion before a possible reset.
    QElapsedTimer unselected_time;
    unselected_time.start();
    while (unselected_time.elapsed() < 80) {
        QTest::qWait(10);
        for (qsizetype index = 0; index < scroll_texts.size(); ++index) {
            QVERIFY2(qAbs(rendered_text_x(index) - resting_positions.at(index)) <
                         position_tolerance,
                     qPrintable(text_roles.at(index)));
        }
    }

    QVERIFY(candidate_row->setProperty("selected", true));
    for (qsizetype index = 0; index < scroll_texts.size(); ++index) {
        QTRY_VERIFY_WITH_TIMEOUT(
            rendered_text_x(index) < resting_positions.at(index) - position_tolerance, 1500);
        QVERIFY2(clips_to_column(index), qPrintable(text_roles.at(index)));
    }

    QVERIFY(candidate_row->setProperty("selected", false));
    for (qsizetype index = 0; index < scroll_texts.size(); ++index) {
        QTRY_VERIFY_WITH_TIMEOUT(
            qAbs(rendered_text_x(index) - resting_positions.at(index)) < position_tolerance, 1000);
    }
    QVERIFY2(candidate_warnings.isEmpty(), qPrintable(candidate_warnings.join(QLatin1Char('\n'))));
}

void ShellLoadTest::autoScrollTextRepeatsWithTheDocumentedPauseCycle() {
    QQmlApplicationEngine engine;
    engine.addImportPath(QString::fromUtf8(CARET_QML_IMPORT_PATH));
    QQmlComponent component(&engine);
    component.setData(QByteArrayLiteral("import QtQuick\n"
                                        "import Caret.Shell\n"
                                        "Item {\n"
                                        "    width: 500; height: 32\n"
                                        "    AutoScrollText {\n"
                                        "        id: autoText\n"
                                        "        objectName: \"autoText\"\n"
                                        "        width: naturalTextWidth - 16\n"
                                        "        height: 24\n"
                                        "        text: \"Long scrolling text\"\n"
                                        "        textColor: \"black\"\n"
                                        "        fontPixelSize: 16\n"
                                        "        scrollActive: false\n"
                                        "    }\n"
                                        "}\n"),
                      QUrl());
    QVERIFY2(component.isReady(), qPrintable(component.errorString()));
    std::unique_ptr<QObject> probe(component.create());
    QVERIFY2(probe != nullptr, qPrintable(component.errorString()));
    QQuickItem* auto_text = probe->findChild<QQuickItem*>(QStringLiteral("autoText"));
    QVERIFY(auto_text != nullptr);
    QQuickItem* rendered_text = auto_text->findChild<QQuickItem*>(QStringLiteral("renderedText"));
    QVERIFY(rendered_text != nullptr);
    QTRY_VERIFY(auto_text->property("overflowDistance").toReal() > 15.0);
    constexpr qint64 pause_milliseconds = 1000;
    constexpr qint64 pause_tolerance_milliseconds = 200;
    const qreal overflow = auto_text->property("overflowDistance").toReal();
    std::optional<qint64> reached_end;
    std::optional<qint64> reset_to_start;
    std::optional<qint64> restarted;
    QElapsedTimer monotonic_clock;
    monotonic_clock.start();
    QVERIFY(auto_text->setProperty("scrollActive", true));

    // Observe the visible Text item's geometry relative to its clipped viewport. This is the
    // rendered behavior callers depend on and remains valid if Flickable's internal property
    // notification details change.
    const auto sample_rendered_position = [&] {
        const qreal x = rendered_text->mapToItem(auto_text, QPointF()).x();
        if (!reached_end.has_value() && x <= -overflow + 0.5) {
            reached_end = monotonic_clock.elapsed();
        } else if (reached_end.has_value() && !reset_to_start.has_value() && qAbs(x) <= 0.5) {
            reset_to_start = monotonic_clock.elapsed();
        } else if (reset_to_start.has_value() && !restarted.has_value() && x < -0.5) {
            restarted = monotonic_clock.elapsed();
        }
        return restarted.has_value();
    };
    QTRY_VERIFY_WITH_TIMEOUT(sample_rendered_position(), 5000);
    if (!reached_end.has_value() || !reset_to_start.has_value() || !restarted.has_value()) {
        QFAIL("Missing rendered text position transition");
    }

    const qint64 end_pause = *reset_to_start - *reached_end;
    const qint64 reset_pause = *restarted - *reset_to_start;
    QVERIFY2(qAbs(end_pause - pause_milliseconds) <= pause_tolerance_milliseconds,
             qPrintable(QStringLiteral("End pause: %1 ms").arg(end_pause)));
    QVERIFY2(qAbs(reset_pause - pause_milliseconds) <= pause_tolerance_milliseconds,
             qPrintable(QStringLiteral("Reset pause: %1 ms").arg(reset_pause)));
}

void ShellLoadTest::settingsDialogDuplicateActionsPreserveStateNotifications() {
    caret::SettingsDialogController controller;
    QSignalSpy state_changes(&controller, &caret::SettingsDialogController::stateChanged);
    QSignalSpy opened(&controller, &caret::SettingsDialogController::opened);
    QSignalSpy closed(&controller, &caret::SettingsDialogController::closed);
    QVERIFY(state_changes.isValid());
    QVERIFY(opened.isValid());
    QVERIFY(closed.isValid());

    controller.open();
    controller.open();
    QTRY_COMPARE(controller.state(), caret::SettingsDialogController::Editing);
    QCOMPARE(opened.size(), 1);
    QCOMPARE(state_changes.size(), 1);

    controller.cancel();
    controller.cancel();
    QTRY_COMPARE(controller.state(), caret::SettingsDialogController::Closed);
    QCOMPARE(state_changes.size(), 2);
    QCOMPARE(opened.size(), 1);
    QCOMPARE(closed.size(), 1);
}

void ShellLoadTest::settingsDialogOpenReadsDependenciesAtTransitionTime() {
#ifdef CARET_ENABLE_APP
    QTemporaryDir directory;
    QVERIFY(directory.isValid());
    const QByteArray path = directory.filePath(QStringLiteral("settings.json")).toUtf8();
    auto runtime = caret::ffi::new_settings_runtime(
        rust::String(path.constData(), static_cast<std::size_t>(path.size())));
    QVERIFY(caret::install_settings_runtime(std::move(runtime)));
#endif
    caret::SettingsDialogController controller;
    caret::PreferencesViewModel preferences;
#ifdef CARET_ENABLE_APP
    QVERIFY(preferences.setCaretBlinkEnabled(false));
#else
    QVERIFY(!preferences.refresh());
    QVERIFY(!preferences.error().isEmpty());
#endif
    controller.open();
    controller.setPreferences(&preferences);
    QTRY_COMPARE(controller.state(), caret::SettingsDialogController::Editing);
    QCOMPARE(controller.draftCaretBlinkEnabled(), preferences.caretBlinkEnabled());
    QCOMPARE(controller.error(), preferences.error());
    controller.cancel();
    QTRY_COMPARE(controller.state(), caret::SettingsDialogController::Closed);
#ifdef CARET_ENABLE_APP
    QVERIFY(preferences.setCaretBlinkEnabled(true));
#endif
}

void ShellLoadTest::settingsDialogDraftCancelAndFailure() {
    caret::PreferencesViewModel preferences;
    caret::SettingsDialogController controller;
    controller.setPreferences(&preferences);
    controller.open();
    QTRY_COMPARE(controller.state(), caret::SettingsDialogController::Editing);
    const bool original = preferences.caretBlinkEnabled();
    controller.editCaretBlinkEnabled(!original);
    QCOMPARE(controller.draftCaretBlinkEnabled(), !original);
    QCOMPARE(preferences.caretBlinkEnabled(), original);
    controller.cancel();
    QTRY_COMPARE(controller.state(), caret::SettingsDialogController::Closed);
    controller.open();
    QTRY_COMPARE(controller.state(), caret::SettingsDialogController::Editing);
    QCOMPARE(controller.draftCaretBlinkEnabled(), original);
    controller.cancel();
    QTRY_COMPARE(controller.state(), caret::SettingsDialogController::Closed);

    caret::SettingsDialogController unavailable;
    unavailable.open();
    QTRY_COMPARE(unavailable.state(), caret::SettingsDialogController::Editing);
    unavailable.editCaretBlinkEnabled(false);
    unavailable.apply();
    QTRY_COMPARE(unavailable.state(), caret::SettingsDialogController::Failed);
    QVERIFY(!unavailable.draftCaretBlinkEnabled());
    QVERIFY(!unavailable.error().isEmpty());
    unavailable.editCaretBlinkEnabled(true);
    QTRY_COMPARE(unavailable.state(), caret::SettingsDialogController::Editing);
    QVERIFY(unavailable.error().isEmpty());
    unavailable.cancel();
    QTRY_COMPARE(unavailable.state(), caret::SettingsDialogController::Closed);
}

void ShellLoadTest::settingsDialogDuplicateFailedApplyCanBeCancelled() {
    caret::SettingsDialogController controller;
    QSignalSpy state_changes(&controller, &caret::SettingsDialogController::stateChanged);
    controller.open();
    QTRY_COMPARE(controller.state(), caret::SettingsDialogController::Editing);
    controller.editCaretBlinkEnabled(false);
    controller.apply();
    controller.apply();
    QVERIFY(QMetaObject::invokeMethod(&controller, "apply", Qt::QueuedConnection));
    QVERIFY(QMetaObject::invokeMethod(&controller, "apply", Qt::QueuedConnection));
    QTRY_COMPARE(controller.state(), caret::SettingsDialogController::Failed);
    QCOMPARE(state_changes.size(), 3);
    QVERIFY(!controller.error().isEmpty());
    controller.cancel();
    QTRY_COMPARE(controller.state(), caret::SettingsDialogController::Closed);
    QCOMPARE(state_changes.size(), 4);

    caret::SettingsDialogController queued_controller;
    QSignalSpy queued_state_changes(&queued_controller,
                                    &caret::SettingsDialogController::stateChanged);
    queued_controller.open();
    QTRY_COMPARE(queued_controller.state(), caret::SettingsDialogController::Editing);
    queued_controller.editCaretBlinkEnabled(false);
    QVERIFY(QMetaObject::invokeMethod(&queued_controller, "apply", Qt::QueuedConnection));
    QVERIFY(QMetaObject::invokeMethod(&queued_controller, "apply", Qt::QueuedConnection));
    QTRY_COMPARE(queued_controller.state(), caret::SettingsDialogController::Failed);
    QCOMPARE(queued_state_changes.size(), 3);
    queued_controller.cancel();
    QTRY_COMPARE(queued_controller.state(), caret::SettingsDialogController::Closed);
}

#ifdef CARET_ENABLE_APP
void ShellLoadTest::preferencesWithoutRuntimeRejectChangesAndKeepDefaults() {
    if (caret::settings_runtime() != nullptr) {
        QSKIP("该用例由独立进程运行，避免依赖共享测试进程的执行顺序");
    }
    caret::PreferencesViewModel preferences;
    QVERIFY(!preferences.refresh());
    QVERIFY(!preferences.setCaretBlinkEnabled(false));
    QVERIFY(!preferences.setAutoSaveEnabled(true));
    QVERIFY(preferences.caretBlinkEnabled());
    QVERIFY(preferences.commandSuggestionsEnabled());
    QVERIFY(!preferences.autoSaveEnabled());
}

void ShellLoadTest::settingsDialogCommitsPreferencesThroughRust() {
    QQmlApplicationEngine engine;
    engine.addImportPath(QString::fromUtf8(CARET_QML_IMPORT_PATH));
    QQmlComponent component(&engine);
    component.setData(QByteArrayLiteral("import QtQuick\nimport Caret.Shell\n"
                                        "PreferencesSettingsPage { width: 600; height: 400 }"),
                      QUrl());
    QVERIFY2(component.isReady(), qPrintable(component.errorString()));
    std::unique_ptr<QObject> page(component.create());
    QVERIFY2(page != nullptr, qPrintable(component.errorString()));
    auto* picker = page->findChild<QObject*>(QStringLiteral("layoutThreadsPreference"));
    QVERIFY(picker != nullptr);
    QVERIFY(page->setProperty("maxLayoutThreads", 4.0));
    QVERIFY(page->setProperty("autoLayoutThreads", 2.0));
    QVERIFY(page->setProperty("layoutCpuProfile", QStringLiteral("apple_silicon")));
    auto* platform_info = page->findChild<QObject*>(QStringLiteral("layoutThreadsPlatformInfo"));
    QVERIFY(platform_info != nullptr);
    QVERIFY(platform_info->property("text").toString().contains(QStringLiteral("Apple Silicon")));
    QVERIFY(platform_info->property("text").toString().contains(QStringLiteral("2")));
    QVERIFY(platform_info->property("text").toString().contains(QStringLiteral("4")));
    QCOMPARE(
        platform_info->property("text").toString(),
        QCoreApplication::translate("PreferencesSettingsPage", "Platform: %1")
                .arg(QStringLiteral("Apple Silicon")) +
            QStringLiteral("\n") +
            QCoreApplication::translate("PreferencesSettingsPage",
                                        "Automatic: %1 threads (at most %2). The maximum is CPU "
                                        "threads available to this process minus 1, at least 1.")
                .arg(2)
                .arg(4));
    QCOMPARE(picker->property("count").toInt(), 5);
    QCOMPARE(picker->property("currentIndex").toInt(), 0);
    QSignalSpy edited(page.get(), SIGNAL(layoutThreadsEdited(double)));
    QVERIFY(edited.isValid());
    QVERIFY(QMetaObject::invokeMethod(picker, "activated", Q_ARG(int, 2)));
    QCOMPARE(edited.size(), 1);
    QCOMPARE(edited.takeFirst().at(0).toDouble(), 2.0);
    QVERIFY(page->setProperty("savedLayoutThreads", 123.0));
    QVERIFY(page->setProperty("layoutThreads", 123.0));
    QVERIFY(picker->property("displayText").toString().contains(QStringLiteral("123")));
    QVERIFY(picker->property("displayText").toString().contains(QStringLiteral("4")));
    QCOMPARE(picker->property("count").toInt(), 6);
    QCOMPARE(picker->property("currentIndex").toInt(), 5);
    QVERIFY(page->setProperty("savedLayoutThreads", 0.0));
    QCOMPARE(picker->property("displayText").toString(),
             QCoreApplication::translate("PreferencesSettingsPage",
                                         "Not saved: %1 exceeds the maximum %2")
                 .arg(123)
                 .arg(4));
    QVERIFY(page->setProperty("layoutThreads", 4.0));
    QCOMPARE(picker->property("count").toInt(), 5);
    QCOMPARE(picker->property("currentIndex").toInt(), 4);
    QVERIFY(page->setProperty("maxLayoutThreads", 1024.0));
    QCOMPARE(picker->property("count").toInt(), 1025);
    QVERIFY(QMetaObject::invokeMethod(picker, "activated", Q_ARG(int, 1023)));
    QCOMPARE(edited.takeFirst().at(0).toDouble(), 1023.0);

    QTemporaryDir directory;
    QVERIFY(directory.isValid());
    const QByteArray path = directory.filePath(QStringLiteral("settings.json")).toUtf8();
    auto runtime = caret::ffi::new_settings_runtime(
        rust::String(path.constData(), static_cast<std::size_t>(path.size())));
    QVERIFY(caret::install_settings_runtime(std::move(runtime)));
    caret::PreferencesViewModel preferences;
    QVERIFY(preferences.error().isEmpty());
    caret::SettingsViewModel settings;
    QVERIFY(settings.error().isEmpty());
    caret::SettingsDialogController controller;
    controller.setPreferences(&preferences);
    controller.setSettingsObject(&settings);
    controller.open();
    QTRY_COMPARE(controller.state(), caret::SettingsDialogController::Editing);
    controller.editCaretBlinkEnabled(false);
    controller.editCommandSuggestionsEnabled(false);
    controller.apply();
    QTRY_COMPARE(controller.state(), caret::SettingsDialogController::Closed);
    QVERIFY(!preferences.caretBlinkEnabled());
    QVERIFY(!preferences.commandSuggestionsEnabled());
    QVERIFY(QFile::exists(QString::fromUtf8(path)));
    auto reloaded_runtime = caret::ffi::new_settings_runtime(
        rust::String(path.constData(), static_cast<std::size_t>(path.size())));
    QVERIFY(caret::install_settings_runtime(std::move(reloaded_runtime)));
    caret::PreferencesViewModel reloaded;
    QVERIFY(!reloaded.caretBlinkEnabled());
    QVERIFY(!reloaded.commandSuggestionsEnabled());
    // 模拟历史配置来自线程预算更高的设备；修改其他偏好不得覆盖原始值。
    QVERIFY(settings.applySettings(settings.activeTheme(), settings.language(), false, false, 123));
    QVERIFY(reloaded.refresh());
    caret::SettingsDialogController legacy_controller;
    legacy_controller.setPreferences(&reloaded);
    legacy_controller.setSettingsObject(&settings);
    legacy_controller.open();
    QTRY_COMPARE(legacy_controller.state(), caret::SettingsDialogController::Editing);
    QCOMPARE(legacy_controller.draftLayoutThreads(), 123u);
    legacy_controller.editCaretBlinkEnabled(true);
    legacy_controller.apply();
    QTRY_COMPARE(legacy_controller.state(), caret::SettingsDialogController::Closed);
    QCOMPARE(caret::ffi::settings_snapshot(*caret::settings_runtime()).layout_threads, 123u);
}

void ShellLoadTest::settingsDialogSelectsThreadsOnMouseApply() {
    AppFixture fixture;
    QString error;
    QVERIFY2(fixture.directory.isValid(), "temporary directory unavailable");
    QVERIFY2(fixture.initialize(fixture.directory.path(), &error), qPrintable(error));
    QVERIFY(waitForStartupScan(fixture));
    QVERIFY(fixture.click(QStringLiteral("settingsButton")));
    auto* dialog = fixture.window->findChild<QQuickWindow*>(QStringLiteral("settingsDialog"));
    QVERIFY(dialog != nullptr);
    QTRY_VERIFY(dialog->isVisible());
    auto* picker = dialog->findChild<QQuickItem*>(QStringLiteral("layoutThreadsPreference"));
    auto* ok = dialog->findChild<QQuickItem*>(QStringLiteral("settingsOkButton"));
    QVERIFY(picker != nullptr);
    QVERIFY(ok != nullptr);
    const auto clickItem = [dialog](QQuickItem* item) {
        QTest::mouseClick(dialog, Qt::LeftButton, Qt::NoModifier,
                          item->mapToScene(item->boundingRect().center()).toPoint());
    };
    QQmlComponent unavailable_component(fixture.engine.get());
    unavailable_component.setData(
        QByteArrayLiteral("import QtQml\nQtObject { function refresh() { return false } }"),
        QUrl());
    QVERIFY2(unavailable_component.isReady(), qPrintable(unavailable_component.errorString()));
    std::unique_ptr<QObject> unavailable(unavailable_component.create());
    QVERIFY(unavailable != nullptr);
    const QVariant original_preferences = dialog->property("preferences");
    QVERIFY(dialog->setProperty("preferences", QVariant::fromValue(unavailable.get())));
    clickItem(ok);
    QTRY_VERIFY(dialog->property("settingsRefreshFailed").toBool());
    QVERIFY(!dialog->property("threadSelectionInvalid").toBool());
    QVERIFY(dialog->isVisible());
    QVERIFY(dialog->setProperty("preferences", original_preferences));
    clickItem(picker);
    QTest::keyClick(dialog, Qt::Key_Down);
    QTest::keyClick(dialog, Qt::Key_Return);
    clickItem(ok);
    QTRY_VERIFY(!dialog->isVisible());
    QCOMPARE(caret::ffi::settings_snapshot(*caret::settings_runtime()).layout_threads, 1u);
}

void ShellLoadTest::settingsDialogRetriesAfterPersistenceFailure() {
    QTemporaryDir directory;
    QVERIFY(directory.isValid());
    const QString settings_directory = directory.filePath(QStringLiteral("settings"));
    const QByteArray path = (settings_directory + QStringLiteral("/settings.json")).toUtf8();
    auto runtime = caret::ffi::new_settings_runtime(
        rust::String(path.constData(), static_cast<std::size_t>(path.size())));
    QVERIFY(caret::install_settings_runtime(std::move(runtime)));
    caret::PreferencesViewModel preferences;
    caret::SettingsViewModel settings;
    caret::SettingsDialogController controller;
    controller.setPreferences(&preferences);
    controller.setSettingsObject(&settings);
    controller.open();
    QTRY_COMPARE(controller.state(), caret::SettingsDialogController::Editing);
    controller.editCaretBlinkEnabled(false);
    controller.editLayoutThreads(2);
    QFile obstruction(settings_directory);
    QVERIFY(obstruction.open(QIODevice::WriteOnly));
    QCOMPARE(obstruction.write(QByteArrayLiteral("not-a-directory")),
             qsizetype(sizeof("not-a-directory") - 1));
    obstruction.close();
    controller.apply();
    QTRY_COMPARE(controller.state(), caret::SettingsDialogController::Failed);
    QVERIFY(!controller.error().isEmpty());
    QCOMPARE(preferences.layoutThreads(), 0u);
    QCOMPARE(caret::ffi::settings_snapshot(*caret::settings_runtime()).layout_threads, 0u);
    QVERIFY(QFile::remove(settings_directory));
    QVERIFY(QDir().mkpath(settings_directory));
    QCoreApplication::processEvents();

    controller.apply();
    QTRY_COMPARE(controller.state(), caret::SettingsDialogController::Closed);
    QVERIFY(!preferences.caretBlinkEnabled());
    QCOMPARE(preferences.layoutThreads(), 2u);
    QVERIFY(QFile::exists(QString::fromUtf8(path)));
}

void ShellLoadTest::preferencesPersistAndRefreshUserFacingSwitches() {
    QTemporaryDir directory;
    QVERIFY(directory.isValid());
    const QByteArray path = directory.filePath(QStringLiteral("settings.json")).toUtf8();
    auto runtime = caret::ffi::new_settings_runtime(
        rust::String(path.constData(), static_cast<std::size_t>(path.size())));
    QVERIFY(caret::install_settings_runtime(std::move(runtime)));
    caret::PreferencesViewModel preferences;
    QVERIFY(preferences.error().isEmpty());
    QVERIFY(!preferences.autoSaveEnabled());
    QVERIFY(preferences.caretBlinkEnabled());

    QSignalSpy snapshot_changes(&preferences, &caret::PreferencesViewModel::snapshotChanged);
    QVERIFY(snapshot_changes.isValid());
    QVERIFY(preferences.setAutoSaveEnabled(true));
    QVERIFY(preferences.autoSaveEnabled());
    QCOMPARE(snapshot_changes.size(), 1);
    QVERIFY(preferences.setCaretBlinkEnabled(false));
    QVERIFY(!preferences.caretBlinkEnabled());
    QCOMPARE(snapshot_changes.size(), 2);
    QVERIFY(preferences.refresh());
    QCOMPARE(snapshot_changes.size(), 3);

    auto reloaded_runtime = caret::ffi::new_settings_runtime(
        rust::String(path.constData(), static_cast<std::size_t>(path.size())));
    QVERIFY(caret::install_settings_runtime(std::move(reloaded_runtime)));
    caret::PreferencesViewModel reloaded;
    QVERIFY(reloaded.error().isEmpty());
    QVERIFY(reloaded.autoSaveEnabled());
    QVERIFY(!reloaded.caretBlinkEnabled());
}

void ShellLoadTest::preferencesKeepTheLastSnapshotWhenPersistenceIsUnavailable() {
    QTemporaryDir directory;
    QVERIFY(directory.isValid());
    const QString settings_parent = directory.filePath(QStringLiteral("settings-parent"));
    const QByteArray path = (settings_parent + QStringLiteral("/settings.json")).toUtf8();
    auto runtime = caret::ffi::new_settings_runtime(
        rust::String(path.constData(), static_cast<std::size_t>(path.size())));
    QVERIFY(caret::install_settings_runtime(std::move(runtime)));

    // Runtime 先在缺失配置目录上初始化为可用；再用普通文件占据父目录，保证写入跨平台失败。
    QFile blocker(settings_parent);
    QVERIFY(blocker.open(QIODevice::WriteOnly));
    QCOMPARE(blocker.write(QByteArrayLiteral("file")), qint64(4));
    blocker.close();

    caret::PreferencesViewModel preferences;
    QVERIFY(preferences.error().isEmpty());

    QVERIFY(!preferences.setCaretBlinkEnabled(false));
    QVERIFY(preferences.caretBlinkEnabled());
    QVERIFY(!preferences.error().isEmpty());
    QVERIFY(!preferences.setAutoSaveEnabled(true));
    QVERIFY(!preferences.autoSaveEnabled());
    QVERIFY(!preferences.error().isEmpty());
    QVERIFY(preferences.refresh());
    QVERIFY(preferences.error().isEmpty());
    QVERIFY(preferences.caretBlinkEnabled());
    QVERIFY(!preferences.autoSaveEnabled());
}

void ShellLoadTest::settingsSelectionUpdatesThemeLanguageAndPersistsAtomically() {
    QTemporaryDir directory;
    QVERIFY(directory.isValid());
    const QByteArray path = directory.filePath(QStringLiteral("settings.json")).toUtf8();
    auto runtime = caret::ffi::new_settings_runtime(
        rust::String(path.constData(), static_cast<std::size_t>(path.size())));
    QVERIFY(caret::install_settings_runtime(std::move(runtime)));
    QVERIFY(caret::install_theme_catalog(
        caret::ffi::settings_theme_catalog(*caret::settings_runtime())));
    QVERIFY(caret::install_application_translator(
        caret::prepare_application_translator(QStringLiteral("en"))));

    QQmlEngine translation_engine;
    caret::set_application_qml_engine(&translation_engine);
    translation_engine.addImportPath(QString::fromUtf8(CARET_QML_IMPORT_PATH));
    QQmlComponent translation_component(&translation_engine);
    translation_component.setData(
        QByteArrayLiteral(
            "import QtQuick\n"
            "import Caret.Shell\n"
            "QtObject {\n"
            "    property color panelColor: Theme.colorPanel\n"
            "    property string settingsTitle: qsTranslate(\"SettingsDialog\", \"Settings\")\n"
            "    property string languageLabel: qsTranslate(\"SettingsLanguagePage\", "
            "\"Application language\")\n"
            "    property string cancelLabel: qsTranslate(\"DialogAction\", \"Cancel\")\n"
            "    property string untitledLabel: qsTranslate(\"WindowTitleBar\", \"Untitled\")\n"
            "    property string savingLabel: qsTranslate(\"WindowTitleBar\", \"Saving\")\n"
            "    property string editedLabel: qsTranslate(\"WindowTitleBar\", \"Edited\")\n"
            "    property string savedLabel: qsTranslate(\"WindowTitleBar\", \"Saved\")\n"
            "}\n"),
        QUrl());
    QVERIFY2(translation_component.isReady(), qPrintable(translation_component.errorString()));
    std::unique_ptr<QObject> translation_probe(translation_component.create());
    QVERIFY2(translation_probe != nullptr, qPrintable(translation_component.errorString()));
    QCOMPARE(translation_probe->property("settingsTitle").toString(), QStringLiteral("Settings"));
    QCOMPARE(translation_probe->property("languageLabel").toString(),
             QStringLiteral("Application language"));
    QCOMPARE(translation_probe->property("cancelLabel").toString(), QStringLiteral("Cancel"));
    QCOMPARE(translation_probe->property("untitledLabel").toString(), QStringLiteral("Untitled"));
    QCOMPARE(translation_probe->property("savingLabel").toString(), QStringLiteral("Saving"));
    QCOMPARE(translation_probe->property("editedLabel").toString(), QStringLiteral("Edited"));
    QCOMPARE(translation_probe->property("savedLabel").toString(), QStringLiteral("Saved"));

    QQmlComponent close_dialog_component(&translation_engine);
    close_dialog_component.setData(
        QByteArrayLiteral("import QtQuick\n"
                          "import Caret.Shell\n"
                          "UnsavedChangesDialog { objectName: \"closeDialogProbe\" }\n"),
        QUrl());
    QVERIFY2(close_dialog_component.isReady(), qPrintable(close_dialog_component.errorString()));
    std::unique_ptr<QObject> close_dialog(close_dialog_component.create());
    QVERIFY2(close_dialog != nullptr, qPrintable(close_dialog_component.errorString()));
    const qreal english_dialog_height = close_dialog->property("height").toReal();
    QObject* close_prompt = close_dialog->findChild<QObject*>(QStringLiteral("closePrompt"));
    QVERIFY(close_prompt != nullptr);
    QCOMPARE(close_prompt->property("text").toString(),
             QStringLiteral("Save your changes before closing this document?"));
    QQuickItem* close_save_button =
        close_dialog->findChild<QQuickItem*>(QStringLiteral("closeSaveButton"));
    QVERIFY(close_save_button != nullptr);
    QVERIFY(close_save_button->property("visible").toBool());
    close_dialog->setProperty("mathSourceDraftPending", true);
    QCOMPARE(close_prompt->property("text").toString(),
             QStringLiteral("This document contains an incomplete formula edit that cannot be "
                            "saved. Discard all changes and close?"));
    QCOMPARE(
        QCoreApplication::translate(
            "App", "Finish or cancel the incomplete formula edit before saving this document."),
        QStringLiteral(
            "Finish or cancel the incomplete formula edit before saving this document."));
    QCOMPARE(
        QCoreApplication::translate(
            "App", "Finish or cancel the incomplete formula edit before replacing this document."),
        QStringLiteral(
            "Finish or cancel the incomplete formula edit before replacing this document."));
    QVERIFY(!close_save_button->property("visible").toBool());
    const qreal draft_dialog_height = close_dialog->property("height").toReal();

    caret::SettingsViewModel settings;
    auto* theme_projection = translation_engine.singletonInstance<caret::ThemeViewModel*>(
        "Caret.ViewModels", "ThemeViewModel");
    QVERIFY(theme_projection != nullptr);
    QSignalSpy theme_changes(theme_projection, &caret::ThemeViewModel::tokensChanged);
    QVERIFY(theme_changes.isValid());
    QCOMPARE(translation_probe->property("panelColor").value<QColor>(),
             QColor(QStringLiteral("#ffffff")));

    QCOMPARE(settings.availableLanguages().size(), 4);
    QVERIFY(settings.availableThemes().contains(QStringLiteral("dark")));
    QVERIFY(settings.availableThemes().contains(QStringLiteral("light")));
    QCOMPARE(settings.activeTheme(), QStringLiteral("light"));
    QCOMPARE(settings.language(), QStringLiteral("en"));
    const QVariant initial_panel_color =
        theme_projection->tokens().value(QStringLiteral("colorPanel"));

    caret::PreferencesViewModel preferences;
    caret::SettingsDialogController controller;
    controller.setPreferences(&preferences);
    controller.setSettingsObject(&settings);
    controller.open();
    QTRY_COMPARE(controller.state(), caret::SettingsDialogController::Editing);
    controller.editThemeId(QStringLiteral("dark"));
    controller.editLanguage(QStringLiteral("ja"));
    controller.editCaretBlinkEnabled(false);
    controller.editLayoutThreads(2);
    controller.cancel();
    QTRY_COMPARE(controller.state(), caret::SettingsDialogController::Closed);
    QCOMPARE(settings.activeTheme(), QStringLiteral("light"));
    QCOMPARE(settings.language(), QStringLiteral("en"));
    QCOMPARE(translation_probe->property("panelColor").value<QColor>(),
             QColor(QStringLiteral("#ffffff")));
    QVERIFY(preferences.caretBlinkEnabled());
    QCOMPARE(preferences.layoutThreads(), 0u);

    controller.open();
    QTRY_COMPARE(controller.state(), caret::SettingsDialogController::Editing);
    controller.editThemeId(QStringLiteral("dark"));
    controller.editLanguage(QStringLiteral("ja"));
    controller.editCaretBlinkEnabled(false);
    controller.editLayoutThreads(4);
    controller.apply();
    QTRY_COMPARE(controller.state(), caret::SettingsDialogController::Closed);
    QCOMPARE(settings.activeTheme(), QStringLiteral("dark"));
    QCOMPARE(settings.language(), QStringLiteral("ja"));
    QTRY_COMPARE(translation_probe->property("panelColor").value<QColor>(),
                 QColor(QStringLiteral("#292a2d")));
    QCOMPARE(translation_probe->property("settingsTitle").toString(), QStringLiteral("設定"));
    QCOMPARE(translation_probe->property("languageLabel").toString(),
             QStringLiteral("アプリケーションの言語"));
    QCOMPARE(translation_probe->property("cancelLabel").toString(), QStringLiteral("キャンセル"));
    QCOMPARE(translation_probe->property("untitledLabel").toString(), QStringLiteral("無題"));
    QCOMPARE(translation_probe->property("savingLabel").toString(), QStringLiteral("保存中"));
    QCOMPARE(translation_probe->property("editedLabel").toString(), QStringLiteral("編集済み"));
    QCOMPARE(translation_probe->property("savedLabel").toString(), QStringLiteral("保存済み"));
    QCOMPARE(close_prompt->property("text").toString(),
             QStringLiteral("この文書には未完了で保存できない数式編集があります。すべての変更を破棄"
                            "して閉じますか？"));
    QCOMPARE(
        QCoreApplication::translate(
            "App", "Finish or cancel the incomplete formula edit before saving this document."),
        QStringLiteral(
            "この文書を保存する前に、未完了の数式編集を完了するかキャンセルしてください。"));
    QCOMPARE(
        QCoreApplication::translate(
            "App", "Finish or cancel the incomplete formula edit before replacing this document."),
        QStringLiteral(
            "この文書を置き換える前に、未完了の数式編集を完了するかキャンセルしてください。"));
    QVERIFY(!preferences.caretBlinkEnabled());
    QCOMPARE(preferences.layoutThreads(), 4u);
    QCOMPARE(theme_projection->activeTheme(), QStringLiteral("dark"));
    QVERIFY(theme_projection->tokens().value(QStringLiteral("colorPanel")) != initial_panel_color);
    QVERIFY(theme_changes.count() > 0);
    QCOMPARE(QCoreApplication::translate("SettingsDialog", "Settings"), QStringLiteral("設定"));
    const caret::ffi::SettingsSnapshot committed =
        caret::ffi::settings_snapshot(*caret::settings_runtime());
    QVERIFY(committed.status.code.empty());
    QVERIFY(!committed.caret_blink_enabled);
    QCOMPARE(committed.layout_threads, 4u);

    auto reopened = caret::ffi::new_settings_runtime(
        rust::String(path.constData(), static_cast<std::size_t>(path.size())));
    const caret::ffi::SettingsSnapshot restored = caret::ffi::settings_snapshot(*reopened);
    QCOMPARE(QString::fromUtf8(restored.theme_id.data(),
                               static_cast<qsizetype>(restored.theme_id.size())),
             QStringLiteral("dark"));
    QCOMPARE(QString::fromUtf8(restored.language.data(),
                               static_cast<qsizetype>(restored.language.size())),
             QStringLiteral("ja"));
    QVERIFY(!restored.caret_blink_enabled);
    QCOMPARE(restored.layout_threads, 4u);

    QVERIFY(
        settings.applySettings(QStringLiteral("dark"), QStringLiteral("zh-Hans"), false, true, 4));
    QCOMPARE(translation_probe->property("settingsTitle").toString(), QStringLiteral("设置"));
    QCOMPARE(translation_probe->property("languageLabel").toString(), QStringLiteral("应用语言"));
    QCOMPARE(translation_probe->property("cancelLabel").toString(), QStringLiteral("取消"));
    QCOMPARE(translation_probe->property("untitledLabel").toString(), QStringLiteral("未命名"));
    QCOMPARE(translation_probe->property("savingLabel").toString(), QStringLiteral("保存中"));
    QCOMPARE(translation_probe->property("editedLabel").toString(), QStringLiteral("已编辑"));
    QCOMPARE(translation_probe->property("savedLabel").toString(), QStringLiteral("已保存"));
    QCOMPARE(close_prompt->property("text").toString(),
             QStringLiteral("此文档包含尚未完成且无法保存的公式编辑。要放弃所有更改并关闭吗？"));
    QCOMPARE(
        QCoreApplication::translate(
            "App", "Finish or cancel the incomplete formula edit before saving this document."),
        QStringLiteral("保存此文档前，请完成或取消尚未完成的公式编辑。"));
    QCOMPARE(
        QCoreApplication::translate(
            "App", "Finish or cancel the incomplete formula edit before replacing this document."),
        QStringLiteral("替换此文档前，请完成或取消尚未完成的公式编辑。"));
    QVERIFY(
        settings.applySettings(QStringLiteral("dark"), QStringLiteral("zh-Hant"), false, true, 4));
    QCOMPARE(close_prompt->property("text").toString(),
             QStringLiteral("此文件包含尚未完成且無法儲存的公式編輯。要放棄所有變更並關閉嗎？"));
    QCOMPARE(
        QCoreApplication::translate(
            "App", "Finish or cancel the incomplete formula edit before saving this document."),
        QStringLiteral("儲存此文件前，請完成或取消尚未完成的公式編輯。"));
    QCOMPARE(
        QCoreApplication::translate(
            "App", "Finish or cancel the incomplete formula edit before replacing this document."),
        QStringLiteral("取代此文件前，請完成或取消尚未完成的公式編輯。"));
    QVERIFY(settings.applySettings(QStringLiteral("dark"), QStringLiteral("ja"), false, true, 4));
    close_dialog->setProperty("mathSourceDraftPending", false);
    QCOMPARE(close_prompt->property("text").toString(),
             QStringLiteral("この文書を閉じる前に変更を保存しますか？"));
    QVERIFY(close_save_button->property("visible").toBool());
    QVERIFY(draft_dialog_height > english_dialog_height);

    const qsizetype theme_change_count = theme_changes.count();
    controller.open();
    QTRY_COMPARE(controller.state(), caret::SettingsDialogController::Editing);
    controller.editLanguage(QStringLiteral("fr"));
    controller.apply();
    QTRY_COMPARE(controller.state(), caret::SettingsDialogController::Failed);
    QCOMPARE(theme_changes.count(), theme_change_count);
    QCOMPARE(settings.language(), QStringLiteral("ja"));
    QCOMPARE(QCoreApplication::translate("SettingsDialog", "Settings"), QStringLiteral("設定"));

    controller.editLanguage(QStringLiteral("zh-Hant"));
    QTRY_COMPARE(controller.state(), caret::SettingsDialogController::Editing);
    controller.editThemeId(QStringLiteral("unsupported"));
    controller.editLayoutThreads(2);
    controller.apply();
    QTRY_COMPARE(controller.state(), caret::SettingsDialogController::Failed);
    QCOMPARE(theme_changes.count(), theme_change_count);
    QCOMPARE(settings.language(), QStringLiteral("ja"));
    QCOMPARE(settings.activeTheme(), QStringLiteral("dark"));
    QCOMPARE(QCoreApplication::translate("SettingsDialog", "Settings"), QStringLiteral("設定"));
    QVERIFY(!controller.error().isEmpty());
    const caret::ffi::SettingsSnapshot after_failure =
        caret::ffi::settings_snapshot(*caret::settings_runtime());
    QCOMPARE(after_failure.layout_threads, 4u);
    QCOMPARE(QString::fromUtf8(after_failure.theme_id.data(),
                               static_cast<qsizetype>(after_failure.theme_id.size())),
             QStringLiteral("dark"));
    QCOMPARE(QString::fromUtf8(after_failure.language.data(),
                               static_cast<qsizetype>(after_failure.language.size())),
             QStringLiteral("ja"));

    controller.cancel();
    QTRY_COMPARE(controller.state(), caret::SettingsDialogController::Closed);
    controller.open();
    QTRY_COMPARE(controller.state(), caret::SettingsDialogController::Editing);
    controller.editLayoutThreads(2);
    controller.editThemeId(QStringLiteral("light"));
    controller.editLanguage(QStringLiteral("en"));
    caret::SettingsViewModelTestProbe::failTheme(settings, true);
    controller.apply();
    QTRY_COMPARE(controller.state(), caret::SettingsDialogController::Failed);
    QVERIFY(settings.lastApplyCommitted());
    QCOMPARE(controller.error(), QStringLiteral("settings.saved_projection_failed"));
    QCOMPARE(preferences.layoutThreads(), 2u);
    QCOMPARE(settings.activeTheme(), QStringLiteral("light"));
    QCOMPARE(settings.language(), QStringLiteral("en"));
    auto after_theme_failure = caret::ffi::new_settings_runtime(
        rust::String(path.constData(), static_cast<std::size_t>(path.size())));
    QCOMPARE(caret::ffi::settings_snapshot(*after_theme_failure).layout_threads, 2u);
    controller.cancel();
    QTRY_COMPARE(controller.state(), caret::SettingsDialogController::Closed);
    caret::SettingsViewModelTestProbe::failTheme(settings, false);
    controller.open();
    QTRY_COMPARE(controller.state(), caret::SettingsDialogController::Editing);
    QCOMPARE(controller.draftThemeId(), QStringLiteral("light"));
    QCOMPARE(controller.draftLanguage(), QStringLiteral("en"));
    controller.editLayoutThreads(1);
    controller.apply();
    QTRY_COMPARE(controller.state(), caret::SettingsDialogController::Closed);
    QCOMPARE(settings.activeTheme(), QStringLiteral("light"));
    QCOMPARE(settings.language(), QStringLiteral("en"));
    QCOMPARE(QCoreApplication::translate("SettingsDialog", "Settings"), QStringLiteral("Settings"));
    controller.open();
    QTRY_COMPARE(controller.state(), caret::SettingsDialogController::Editing);
    controller.editLanguage(QStringLiteral("ja"));
    caret::SettingsViewModelTestProbe::failTranslation(settings, true);
    controller.apply();
    QTRY_COMPARE(controller.state(), caret::SettingsDialogController::Failed);
    QVERIFY(settings.lastApplyCommitted());
    QCOMPARE(controller.error(), QStringLiteral("settings.saved_projection_failed"));
    QCOMPARE(settings.language(), QStringLiteral("ja"));
    QCOMPARE(preferences.layoutThreads(), 1u);
    QCOMPARE(QCoreApplication::translate("SettingsDialog", "Settings"), QStringLiteral("Settings"));
    caret::SettingsViewModelTestProbe::failTranslation(settings, false);
    controller.apply();
    QTRY_COMPARE(controller.state(), caret::SettingsDialogController::Closed);
    QCOMPARE(QCoreApplication::translate("SettingsDialog", "Settings"), QStringLiteral("設定"));

    const QByteArray reset_path =
        directory.filePath(QStringLiteral("reset-settings.json")).toUtf8();
    auto reset_runtime = caret::ffi::new_settings_runtime(
        rust::String(reset_path.constData(), static_cast<std::size_t>(reset_path.size())));
    QVERIFY(caret::install_settings_runtime(std::move(reset_runtime)));
    QVERIFY(caret::install_theme_catalog(
        caret::ffi::settings_theme_catalog(*caret::settings_runtime())));
    QVERIFY(caret::install_application_translator(
        caret::prepare_application_translator(QStringLiteral("en"))));
    caret::set_application_qml_engine(nullptr);
}

void ShellLoadTest::dialogSizesTrackLocalizedAndOptionalContent() {
    const QString theme =
        QString::fromUtf8(CARET_SOURCE_DIR) + QStringLiteral("/qml/Themes/Theme.qml");
    QHash<QString, QVariantMap> themes;
    themes.insert(QStringLiteral("light"), caret::shell_test::snapshot_from_theme_facade(
                                               theme, QColor(QStringLiteral("#ffffff")), 13));
    caret::install_theme_snapshots(std::move(themes), QStringLiteral("light"));

    QQmlApplicationEngine engine;
    engine.addImportPath(QString::fromUtf8(CARET_QML_IMPORT_PATH));
    caret::install_icon_provider(engine);
    caret::set_application_qml_engine(&engine);
    QVERIFY(caret::install_application_translator(
        caret::prepare_application_translator(QStringLiteral("en"))));

    QQmlComponent unsaved_component(&engine);
    unsaved_component.setData(
        QByteArrayLiteral("import QtQuick\n"
                          "import Caret.Shell\n"
                          "UnsavedChangesDialog { objectName: \"localizedCloseDialog\" }\n"),
        QUrl());
    QVERIFY2(unsaved_component.isReady(), qPrintable(unsaved_component.errorString()));
    std::unique_ptr<QObject> unsaved_dialog(unsaved_component.create());
    QVERIFY2(unsaved_dialog != nullptr, qPrintable(unsaved_component.errorString()));
    auto* unsaved_window = qobject_cast<QQuickWindow*>(unsaved_dialog.get());
    QVERIFY(unsaved_window != nullptr);
    unsaved_window->show();
    QVERIFY(QTest::qWaitForWindowExposed(unsaved_window));
    auto* prompt = unsaved_dialog->findChild<QObject*>(QStringLiteral("closePrompt"));
    auto* close_prompt_item = qobject_cast<QQuickItem*>(prompt);
    auto* close_actions_item = qobject_cast<QQuickItem*>(
        unsaved_dialog->findChild<QObject*>(QStringLiteral("closeDialogActions")));
    auto* close_content_item = qobject_cast<QQuickItem*>(
        unsaved_dialog->findChild<QObject*>(QStringLiteral("closeDialogContent")));
    QVERIFY(close_prompt_item != nullptr);
    QVERIFY(close_actions_item != nullptr);
    QVERIFY(close_content_item != nullptr);
    QVERIFY(close_prompt_item->height() > 0);
    QVERIFY(close_prompt_item->height() + 0.5 >= close_prompt_item->implicitHeight());
    QVERIFY(close_actions_item->height() > 0);
    QTRY_VERIFY(close_prompt_item->y() + close_prompt_item->height() <= close_actions_item->y());
    QTRY_VERIFY(close_actions_item->y() + close_actions_item->height() <=
                close_content_item->height());
    QTRY_VERIFY(close_content_item->height() - close_actions_item->y() -
                    close_actions_item->height() <
                close_actions_item->y() - close_prompt_item->y() - close_prompt_item->height());
    const qreal english_height = unsaved_dialog->property("height").toReal();

    QQmlComponent conflict_component(&engine);
    conflict_component.setData(
        QByteArrayLiteral("import QtQuick\n"
                          "import Caret.Shell\n"
                          "SaveConflictDialog { conflictedFileName: \"draft.cdoc\" }\n"),
        QUrl());
    QVERIFY2(conflict_component.isReady(), qPrintable(conflict_component.errorString()));
    std::unique_ptr<QObject> conflict_dialog(conflict_component.create());
    QVERIFY2(conflict_dialog != nullptr, qPrintable(conflict_component.errorString()));
    auto* conflict_window = qobject_cast<QQuickWindow*>(conflict_dialog.get());
    QVERIFY(conflict_window != nullptr);
    conflict_window->show();
    QVERIFY(QTest::qWaitForWindowExposed(conflict_window));
    auto* conflict_message_item = qobject_cast<QQuickItem*>(
        conflict_dialog->findChild<QObject*>(QStringLiteral("saveConflictMessage")));
    auto* conflict_actions_item = qobject_cast<QQuickItem*>(
        conflict_dialog->findChild<QObject*>(QStringLiteral("saveConflictActions")));
    auto* conflict_content_item = qobject_cast<QQuickItem*>(
        conflict_dialog->findChild<QObject*>(QStringLiteral("saveConflictContent")));
    QVERIFY(conflict_message_item != nullptr);
    QVERIFY(conflict_actions_item != nullptr);
    QVERIFY(conflict_content_item != nullptr);
    QVERIFY(conflict_message_item->height() > 0);
    QVERIFY(conflict_message_item->height() + 0.5 >= conflict_message_item->implicitHeight());
    QVERIFY(conflict_actions_item->height() > 0);
    QTRY_VERIFY(conflict_message_item->y() + conflict_message_item->height() <=
                conflict_actions_item->y());
    QTRY_VERIFY(conflict_actions_item->y() + conflict_actions_item->height() <=
                conflict_content_item->height());
    QTRY_VERIFY(conflict_content_item->height() - conflict_actions_item->y() -
                    conflict_actions_item->height() <
                conflict_actions_item->y() - conflict_message_item->y() -
                    conflict_message_item->height());
    const qreal concise_conflict_height = conflict_dialog->property("height").toReal();
    conflict_dialog->setProperty("recoveryWriteFailed", true);
    conflict_dialog->setProperty("recoveryErrorDetail", QString(300, QLatin1Char('x')));
    QTRY_VERIFY(conflict_dialog->property("height").toReal() > concise_conflict_height);
    QTRY_VERIFY(conflict_message_item->y() + conflict_message_item->height() <=
                conflict_actions_item->y());
    QTRY_VERIFY(conflict_actions_item->y() + conflict_actions_item->height() <=
                conflict_content_item->height());
    QTRY_VERIFY(conflict_message_item->height() + 0.5 >= conflict_message_item->implicitHeight());
    QTRY_VERIFY(conflict_content_item->height() - conflict_actions_item->y() -
                    conflict_actions_item->height() <
                conflict_actions_item->y() - conflict_message_item->y() -
                    conflict_message_item->height());

    QVERIFY(caret::install_application_translator(
        caret::prepare_application_translator(QStringLiteral("zh-Hans"))));
    QCOMPARE(prompt->property("text").toString(), QStringLiteral("关闭文档前要保存更改吗？"));
    QTRY_VERIFY(unsaved_dialog->property("height").toReal() < english_height);
    QTRY_VERIFY(close_prompt_item->height() + 0.5 >= close_prompt_item->implicitHeight());
    QTRY_VERIFY(close_prompt_item->y() + close_prompt_item->height() <= close_actions_item->y());
    QTRY_VERIFY(close_actions_item->y() + close_actions_item->height() <=
                close_content_item->height());
    QTRY_VERIFY(close_content_item->height() - close_actions_item->y() -
                    close_actions_item->height() <
                close_actions_item->y() - close_prompt_item->y() - close_prompt_item->height());

    QVERIFY(caret::install_application_translator(
        caret::prepare_application_translator(QStringLiteral("en"))));
    unsaved_window->close();
    conflict_window->close();
    caret::set_application_qml_engine(nullptr);
}
#endif

void ShellLoadTest::unknownIconRefusesColoring() {
    QQmlEngine engine;
    caret::install_icon_provider(engine);
    auto* provider = dynamic_cast<QQuickImageProvider*>(engine.imageProvider("caret-icons"));
    QVERIFY(provider != nullptr);
    QSize size;
    const QImage known =
        provider->requestImage(QStringLiteral("close/ff112233"), &size, QSize(16, 16));
    QVERIFY(!known.isNull());
    const QImage zoom_out =
        provider->requestImage(QStringLiteral("zoom-out/ff112233"), &size, QSize(16, 16));
    QVERIFY(!zoom_out.isNull());
    const QImage zoom_in =
        provider->requestImage(QStringLiteral("zoom-in/ff112233"), &size, QSize(16, 16));
    QVERIFY(!zoom_in.isNull());
    const QImage unknown =
        provider->requestImage(QStringLiteral("mesh-gate/ff112233"), &size, QSize(16, 16));
    QVERIFY(unknown.isNull());
}

void ShellLoadTest::documentModeSelectorTracksLocalChoice() {
    const QString theme =
        QString::fromUtf8(CARET_SOURCE_DIR) + QStringLiteral("/qml/Themes/Theme.qml");
    QHash<QString, QVariantMap> themes;
    themes.insert(QStringLiteral("light"), caret::shell_test::snapshot_from_theme_facade(
                                               theme, QColor(QStringLiteral("#ffffff")), 16));
    caret::install_theme_snapshots(themes, QStringLiteral("light"));

    QQmlApplicationEngine engine;
    caret::install_icon_provider(engine);
    engine.addImportPath(QString::fromUtf8(CARET_QML_IMPORT_PATH));
    QQmlComponent component(&engine);
    component.setData(QByteArrayLiteral("import QtQuick\n"
                                        "import Caret.Shell\n"
                                        "Item {\n"
                                        "    width: 800; height: 600; focus: true\n"
                                        "    property int bubbledEscapeCount: 0\n"
                                        "    Keys.onEscapePressed: event => {\n"
                                        "        bubbledEscapeCount += 1; event.accepted = true;\n"
                                        "    }\n"
                                        "    DocumentModeSelector {\n"
                                        "        objectName: \"modeSelector\"\n"
                                        "    }\n"
                                        "}\n"),
                      QUrl());
    QVERIFY2(component.isReady(), qPrintable(component.errorString()));
    QObject* probe = component.create();
    QVERIFY2(probe != nullptr, qPrintable(component.errorString()));
    QObject* selector = probe->findChild<QObject*>(QStringLiteral("modeSelector"));
    QVERIFY(selector != nullptr);
    QQuickWindow window;
    auto* probe_item = qobject_cast<QQuickItem*>(probe);
    QVERIFY(probe_item != nullptr);
    probe_item->setParentItem(window.contentItem());
    window.resize(800, 600);
    window.show();
    QVERIFY(QTest::qWaitForWindowExposed(&window));
    QCOMPARE(selector->property("mode").toString(), QStringLiteral("editing"));
    auto* button = selector->findChild<QObject*>(QStringLiteral("documentModeButton"));
    QVERIFY(button != nullptr);
    QCOMPARE(button->property("text").toString(), QStringLiteral("Edit"));

    auto* button_item = qobject_cast<QQuickItem*>(button);
    QVERIFY(button_item != nullptr);
    const qreal button_width = button_item->width();
    QCOMPARE(button->property("iconName").toString(), QStringLiteral("mode-edit"));
    QCOMPARE(button->property("showCaret").toBool(), true);
    QTRY_VERIFY(!button->property("iconBounds").toRectF().isEmpty());
    QTRY_VERIFY(!button->property("caretBounds").toRectF().isEmpty());
    const QRectF icon_bounds = button->property("iconBounds").toRectF();
    const QRectF caret_bounds = button->property("caretBounds").toRectF();
    QVERIFY(icon_bounds.right() < caret_bounds.left());
    const auto button_center =
        button_item->mapToScene(button_item->boundingRect().center()).toPoint();
    QTest::mouseClick(&window, Qt::LeftButton, Qt::NoModifier, button_center);
    auto* mode_menu = selector->findChild<QObject*>(QStringLiteral("documentModeMenu"));
    QVERIFY(mode_menu != nullptr);
    QTRY_VERIFY(mode_menu->property("visible").toBool());
    QTest::keyClick(&window, Qt::Key_Escape);
    QTRY_VERIFY(!mode_menu->property("visible").toBool());
    QCOMPARE(probe->property("bubbledEscapeCount").toInt(), 0);
    QCOMPARE(selector->property("mode").toString(), QStringLiteral("editing"));
    button_item->forceActiveFocus();
    QTest::keyClick(&window, Qt::Key_Escape);
    QTRY_COMPARE(probe->property("bubbledEscapeCount").toInt(), 1);
    probe->setProperty("bubbledEscapeCount", 0);
    QTest::mouseClick(&window, Qt::LeftButton, Qt::NoModifier, button_center);
    QTRY_VERIFY(mode_menu->property("visible").toBool());
    const qreal menu_x = mode_menu->property("x").toReal();
    const qreal menu_y = mode_menu->property("y").toReal();
    QVERIFY(menu_x >= 0);
    QVERIFY(menu_y >= 0);
    QVERIFY(menu_x + mode_menu->property("width").toReal() <= window.width());
    QVERIFY(menu_y + mode_menu->property("height").toReal() <= window.height());
    auto* button_background = button->property("background").value<QQuickItem*>();
    QVERIFY(button_background != nullptr);
    QTest::mousePress(&window, Qt::LeftButton, Qt::NoModifier, button_center);
    QTRY_VERIFY(button->property("pressed").toBool());
    QCOMPARE(button_background->property("color").value<QColor>().alpha(), 0);
    QTest::mouseRelease(&window, Qt::LeftButton, Qt::NoModifier, button_center);
    QTRY_VERIFY(!mode_menu->property("visible").toBool());
    QTest::mouseClick(&window, Qt::LeftButton, Qt::NoModifier, button_center);
    QTRY_VERIFY(mode_menu->property("visible").toBool());
    QTest::mouseClick(&window, Qt::LeftButton, Qt::NoModifier,
                      QPoint(window.width() - 8, window.height() - 8));
    QTRY_VERIFY(!mode_menu->property("visible").toBool());

    for (int attempt = 0; attempt < 8; ++attempt) {
        QTest::mouseClick(&window, Qt::LeftButton, Qt::NoModifier, button_center);
        QTRY_VERIFY(mode_menu->property("visible").toBool());
        QTest::mouseClick(&window, Qt::LeftButton, Qt::NoModifier, button_center);
        QTRY_VERIFY(!mode_menu->property("visible").toBool());
    }

    button_item->forceActiveFocus();
    QTest::keyClick(&window, Qt::Key_Space);
    QTRY_VERIFY(mode_menu->property("visible").toBool());
    QTest::keyClick(&window, Qt::Key_Down);
    QTest::keyClick(&window, Qt::Key_Enter);
    QCOMPARE(selector->property("mode").toString(), QStringLiteral("review"));
    QCOMPARE(button_item->width(), button_width);
    QCOMPARE(button->property("iconName").toString(), QStringLiteral("mode-review"));
    QCOMPARE(button->property("iconBounds").toRectF(), icon_bounds);
    QCOMPARE(button->property("caretBounds").toRectF(), caret_bounds);
    QTest::keyClick(&window, Qt::Key_Space);
    QTRY_VERIFY(mode_menu->property("visible").toBool());
    QTest::keyClick(&window, Qt::Key_Down);
    QTest::keyClick(&window, Qt::Key_Enter);
    QCOMPARE(selector->property("mode").toString(), QStringLiteral("view"));
    QCOMPARE(button_item->width(), button_width);
    QCOMPARE(button->property("iconName").toString(), QStringLiteral("mode-view"));
    QCOMPARE(button->property("iconBounds").toRectF(), icon_bounds);
    QCOMPARE(button->property("caretBounds").toRectF(), caret_bounds);

    QVERIFY(QMetaObject::invokeMethod(selector, "modeSelected", Qt::DirectConnection,
                                      Q_ARG(QString, QStringLiteral("review"))));
    QCOMPARE(selector->property("mode").toString(), QStringLiteral("review"));
    QCOMPARE(button->property("text").toString(), QStringLiteral("Review"));

    QVERIFY(QMetaObject::invokeMethod(selector, "modeSelected", Qt::DirectConnection,
                                      Q_ARG(QString, QStringLiteral("view"))));
    QCOMPARE(selector->property("mode").toString(), QStringLiteral("view"));
    QCOMPARE(button->property("text").toString(), QStringLiteral("View"));
    delete probe;
}

void ShellLoadTest::newDocumentDialogHasNoProcessFields() {
    const QString root = QString::fromUtf8(CARET_SOURCE_DIR);
    QDir dialogs(root + QStringLiteral("/qml/Dialogs"));
    QFile source(dialogs.filePath(QStringLiteral("NewProjectDialog.qml")));
    QVERIFY(source.open(QIODevice::ReadOnly));
    const QString text = QString::fromUtf8(source.readAll());
    QVERIFY(!text.contains(QStringLiteral("mold")));
    QVERIFY(!text.contains(QStringLiteral("gate")));
    QVERIFY(!text.contains(QStringLiteral("material")));
    QVERIFY(!text.contains(QStringLiteral("panta")));
    QVERIFY(!text.contains(QStringLiteral("Bridge")));
    QVERIFY(text.contains(QStringLiteral("document.empty_name")));

    const QString theme = root + QStringLiteral("/qml/Themes/Theme.qml");
    QHash<QString, QVariantMap> themes;
    themes.insert(QStringLiteral("light"), caret::shell_test::snapshot_from_theme_facade(
                                               theme, QColor(QStringLiteral("#ffffff")), 16));
    caret::install_theme_snapshots(themes, QStringLiteral("light"));
    QQmlApplicationEngine engine;
    caret::install_icon_provider(engine);
    engine.addImportPath(QString::fromUtf8(CARET_QML_IMPORT_PATH));
    QQmlComponent component(&engine);
    component.setData(QByteArrayLiteral("import QtQuick\n"
                                        "import Caret.Shell\n"
                                        "NewProjectDialog { objectName: \"newDocument\" }\n"),
                      QUrl());
    QVERIFY2(component.isReady(), qPrintable(component.errorString()));
    QObject* dialog = component.create();
    QVERIFY(dialog != nullptr);
    QVERIFY(!dialog->property("moldTemperature").isValid());
    QVERIFY(QMetaObject::invokeMethod(dialog, "open"));
    QVERIFY(QMetaObject::invokeMethod(dialog, "submit"));
    QCOMPARE(dialog->property("errorCode").toString(), QStringLiteral("document.empty_name"));
    delete dialog;
}

void ShellLoadTest::documentUnitsConvertThroughIntegerCentipixels() {
    caret::DocumentUnits units;
    QCOMPARE(units.pointsToLogicalCentipixels(72.0, 100), qint64{9600});
    QCOMPARE(units.centipixelsToLogicalPixels(125), qreal{1.25});
    QCOMPARE(units.percentToFactor(125), qreal{1.25});
    QCOMPARE(units.factorToPercent(1.25), 125);
    QCOMPARE(units.pointsToLogicalCentipixels(-1.0, 100), qint64{0});
    QCOMPARE(units.pointsToLogicalCentipixels(12.0, -1), qint64{0});
    QCOMPARE(units.pointsToLogicalCentipixels(std::numeric_limits<qreal>::infinity(), 100),
             qint64{0});
    QCOMPARE(units.pointsToLogicalCentipixels(std::numeric_limits<qreal>::max(), 100),
             std::numeric_limits<qint64>::max());
    QCOMPARE(units.factorToPercent(std::numeric_limits<qreal>::infinity()), 0);
    QCOMPARE(units.factorToPercent(std::numeric_limits<qreal>::max()), 0);
}
