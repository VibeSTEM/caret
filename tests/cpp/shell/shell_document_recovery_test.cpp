// 验证恢复列表、恢复文档、导出外部版本与丢弃操作的用户可见结果。
#include "shell_document_recovery_test.hpp"

#ifdef CARET_ENABLE_APP
#include "caret_ffi.h"
#include "layout_view_model.hpp"
#include "shell_test_support.hpp"
#include <QByteArray>
#include <QDir>
#include <QFile>
#include <QMetaObject>
#include <QQmlApplicationEngine>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>
#include <QUrl>
#include <QVariantList>
#include <QVariantMap>
#include <QtCore/qglobal.h>
#include <QtCore/qiodevice.h>
#include <QtCore/qlist.h>
#include <QtCore/qnamespace.h>
#include <QtCore/qobject.h>
#include <QtCore/qstring.h>
#include <QtCore/qvariant.h>
#include <QtTest/qtestcase.h>
#include <cstddef>
#include <cstdint>

namespace {

rust::String to_rust_string(const QString& value) {
    const QByteArray bytes = value.toUtf8();
    return rust::String(bytes.constData(), static_cast<std::size_t>(bytes.size()));
}

rust::Vec<std::uint8_t> to_rust_bytes(const QByteArray& bytes) {
    rust::Vec<std::uint8_t> result;
    result.reserve(static_cast<std::size_t>(bytes.size()));
    for (const char byte : bytes) {
        result.push_back(static_cast<std::uint8_t>(byte));
    }
    return result;
}

QList<QVariant> wait_for_operation(QSignalSpy& spy) {
    if (spy.isEmpty() && !spy.wait(10000)) {
        return {};
    }
    return spy.takeFirst();
}

} // namespace

void ShellDocumentRecoveryTest::recoveryEntriesCanBeRestoredExportedAndDiscarded() {
    QTemporaryDir directory;
    QVERIFY(directory.isValid());
    QVERIFY(configureDocumentRecovery(directory.path()));

    const QString document_path = directory.filePath(QStringLiteral("recoverable.cdoc"));
    QString local_recovery_id;
    {
        QVERIFY(installBlankDocumentRuntime());
        caret::LayoutViewModel source_view_model;
        QSignalSpy operations(&source_view_model,
                              &caret::LayoutViewModel::documentFileOperationFinished);
        QVERIFY(operations.isValid());
        QVERIFY(source_view_model.insertText(QStringLiteral("恢复的正文"))
                    .value(QStringLiteral("valid"))
                    .toBool());
        QVERIFY(
            source_view_model.saveDocument(document_path).value(QStringLiteral("valid")).toBool());
        const QList<QVariant> saved = wait_for_operation(operations);
        QVERIFY(!saved.isEmpty());
        QVERIFY2(saved.at(0).toBool(), qPrintable(saved.at(1).toString()));

        QFile external_file(document_path);
        QVERIFY(external_file.open(QIODevice::WriteOnly | QIODevice::Truncate));
        QCOMPARE(external_file.write("external version"), qint64(16));
        external_file.close();
        QVERIFY(source_view_model.insertText(QStringLiteral(" 未保存编辑"))
                    .value(QStringLiteral("valid"))
                    .toBool());
        QVERIFY(source_view_model.saveDocument().value(QStringLiteral("valid")).toBool());
        const QList<QVariant> conflicted = wait_for_operation(operations);
        QVERIFY(!conflicted.isEmpty());
        QVERIFY(!conflicted.at(0).toBool());
        QVERIFY(conflicted.at(2).toBool());

        QVERIFY(source_view_model.insertText(QStringLiteral(" 后续恢复编辑"))
                    .value(QStringLiteral("valid"))
                    .toBool());
        const QList<QVariant> recovery_updated = wait_for_operation(operations);
        QVERIFY(!recovery_updated.isEmpty());
        QVERIFY2(recovery_updated.at(0).toBool(), qPrintable(recovery_updated.at(1).toString()));

        // 模拟应用重启：释放旧会话租约后，恢复列表才应向用户展示该条目。
        QVERIFY(installBlankDocumentRuntime());
        QVERIFY(
            source_view_model.refreshRecoveryEntries().value(QStringLiteral("pending")).toBool());
        const QList<QVariant> listed = wait_for_operation(operations);
        QVERIFY(!listed.isEmpty());
        QVERIFY2(listed.at(0).toBool(), qPrintable(listed.at(1).toString()));
        QCOMPARE(source_view_model.recoveryEntries().size(), 1);
        local_recovery_id = source_view_model.recoveryEntries()
                                .first()
                                .toMap()
                                .value(QStringLiteral("id"))
                                .toString();
        QVERIFY(!local_recovery_id.isEmpty());
    }

    QVERIFY(installBlankDocumentRuntime());
    caret::LayoutViewModel restored_view_model;
    QSignalSpy restored_operations(&restored_view_model,
                                   &caret::LayoutViewModel::documentFileOperationFinished);
    QVERIFY(restored_operations.isValid());

    // 恢复准备完成后、安装前文档发生变化，安装必须失败且不能泄露 Rust 的 error: 前缀。
    const QVariantMap stale_restore = restored_view_model.restoreRecovery(local_recovery_id);
    QVERIFY2(stale_restore.value(QStringLiteral("pending")).toBool(),
             qPrintable(stale_restore.value(QStringLiteral("error")).toString()));
    const QVariantMap concurrent_edit =
        restored_view_model.insertText(QStringLiteral("保留当前正文"));
    QVERIFY2(concurrent_edit.value(QStringLiteral("valid")).toBool(),
             qPrintable(concurrent_edit.value(QStringLiteral("error")).toString()));
    const QList<QVariant> stale_result = wait_for_operation(restored_operations);
    QVERIFY(!stale_result.isEmpty());
    QVERIFY(!stale_result.at(0).toBool());
    QCOMPARE(stale_result.at(1).toString(), QStringLiteral("document.open_stale_session"));
    QCOMPARE(restored_view_model.paragraphLayouts().size(), 1);
    QCOMPARE(restored_view_model.paragraphLayouts()
                 .first()
                 .toMap()
                 .value(QStringLiteral("text"))
                 .toString(),
             QStringLiteral("保留当前正文"));
    QTRY_COMPARE_WITH_TIMEOUT(restored_operations.size(), 1, 10000);
    const QList<QVariant> refreshed_after_stale = restored_operations.takeFirst();
    QVERIFY2(refreshed_after_stale.at(0).toBool(),
             qPrintable(refreshed_after_stale.at(1).toString()));
    QVERIFY(!restored_view_model.recoveryEntries().isEmpty());
    QVERIFY2(restored_view_model.undo().value(QStringLiteral("valid")).toBool(),
             "undo should restore the clean document before the successful recovery attempt");

    const QVariantMap restore = restored_view_model.restoreRecovery(local_recovery_id);
    QVERIFY2(restore.value(QStringLiteral("pending")).toBool(),
             qPrintable(restore.value(QStringLiteral("error")).toString()));
    const QList<QVariant> restored = wait_for_operation(restored_operations);
    QVERIFY(!restored.isEmpty());
    QVERIFY2(restored.at(0).toBool(), qPrintable(restored.at(1).toString()));
    QCOMPARE(restored_view_model.paragraphLayouts().size(), 1);
    QVERIFY(restored_view_model.paragraphLayouts()
                .first()
                .toMap()
                .value(QStringLiteral("text"))
                .toString()
                .contains(QStringLiteral("恢复的正文 未保存编辑 后续恢复编辑")));
    QVERIFY(restored_view_model.documentSaveStatus() == QStringLiteral("edited"));

    QVERIFY(restored_view_model.discardCurrentRecovery().value(QStringLiteral("valid")).toBool());
    QVERIFY(restored_view_model.refreshRecoveryEntries().value(QStringLiteral("pending")).toBool());
    const QList<QVariant> after_discard = wait_for_operation(restored_operations);
    QVERIFY(!after_discard.isEmpty());
    QVERIFY2(after_discard.at(0).toBool(), qPrintable(after_discard.at(1).toString()));
    QVERIFY(restored_view_model.recoveryEntries().isEmpty());

    const QByteArray external_bytes("original external bytes");
    QFile replacement_target(document_path);
    QVERIFY(replacement_target.open(QIODevice::WriteOnly | QIODevice::Truncate));
    QCOMPARE(replacement_target.write(external_bytes), qint64(external_bytes.size()));
    replacement_target.close();
    auto replacement_runtime = caret::ffi::new_blank_document_runtime();
    const caret::ffi::JsonResult layout_result =
        caret::ffi::layout_snapshot_json(*replacement_runtime);
    QVERIFY(layout_result.status.code.empty());
    const rust::String& snapshot_json = layout_result.json;
    QVERIFY(caret::install_layout_snapshot(
        QString::fromUtf8(snapshot_json.data(), static_cast<qsizetype>(snapshot_json.size()))));
    const auto replacement_snapshot = caret::ffi::document_save_snapshot(*replacement_runtime);
    QByteArray replacement_bytes;
    replacement_bytes.reserve(static_cast<qsizetype>(replacement_snapshot.bytes.size()));
    for (const std::uint8_t byte : replacement_snapshot.bytes) {
        replacement_bytes.append(static_cast<char>(byte));
    }
    const auto batch = caret::ffi::new_document_write_batch();
    QVERIFY(caret::ffi::write_document_file_replace_external(*batch, to_rust_string(document_path),
                                                             to_rust_bytes(replacement_bytes))
                .code.empty());

    QVERIFY(restored_view_model.refreshRecoveryEntries().value(QStringLiteral("pending")).toBool());
    const QList<QVariant> external_listed = wait_for_operation(restored_operations);
    QVERIFY(!external_listed.isEmpty());
    QVERIFY2(external_listed.at(0).toBool(), qPrintable(external_listed.at(1).toString()));
    QCOMPARE(restored_view_model.recoveryEntries().size(), 1);
    const QVariantMap external_entry = restored_view_model.recoveryEntries().first().toMap();
    QCOMPARE(external_entry.value(QStringLiteral("kind")).toString(),
             QStringLiteral("external_version"));
    const QString external_id = external_entry.value(QStringLiteral("id")).toString();
    const QString export_path = directory.filePath(QStringLiteral("exported-original.bin"));
    QVERIFY(restored_view_model.exportRecovery(external_id, export_path)
                .value(QStringLiteral("pending"))
                .toBool());
    const QList<QVariant> exported = wait_for_operation(restored_operations);
    QVERIFY(!exported.isEmpty());
    QVERIFY2(exported.at(0).toBool(), qPrintable(exported.at(1).toString()));
    QFile exported_file(export_path);
    QVERIFY(exported_file.open(QIODevice::ReadOnly));
    QCOMPARE(exported_file.readAll(), external_bytes);

    const QVariantList entries_before_failed_scan = restored_view_model.recoveryEntries();
    QCOMPARE(entries_before_failed_scan.size(), 1);
    const QString blocked_root = directory.filePath(QStringLiteral("blocked-scan"));
    QVERIFY(QDir().mkpath(blocked_root));
    QFile blocker(QDir(blocked_root).filePath(QStringLiteral("recovery")));
    QVERIFY(blocker.open(QIODevice::WriteOnly));
    blocker.close();
    QVERIFY(configureDocumentRecovery(blocked_root));
    QVERIFY(restored_view_model.refreshRecoveryEntries().value(QStringLiteral("pending")).toBool());
    const QList<QVariant> scan_failure = wait_for_operation(restored_operations);
    QVERIFY(configureDocumentRecovery(directory.path()));
    QVERIFY(!scan_failure.isEmpty());
    QVERIFY(!scan_failure.at(0).toBool());
    QVERIFY(scan_failure.at(1).toString().startsWith(QStringLiteral("recovery.io_error:")));
    QCOMPARE(scan_failure.at(5).toInt(), caret::LayoutViewModel::RecoveryScan);
    QCOMPARE(restored_view_model.recoveryEntries(), entries_before_failed_scan);

    const QVariantMap discarded = restored_view_model.discardRecovery(external_id);
    QVERIFY2(discarded.value(QStringLiteral("valid")).toBool(),
             qPrintable(discarded.value(QStringLiteral("error")).toString()));
    QCOMPARE(discarded.value(QStringLiteral("count")).toInt(), 0);
    QVERIFY(restored_view_model.recoveryEntries().isEmpty());
}

void ShellDocumentRecoveryTest::missingRecoveryEntryFailsWithoutReplacingTheOpenDocument() {
    QTemporaryDir directory;
    QVERIFY(directory.isValid());
    QVERIFY(configureDocumentRecovery(directory.path()));
    QVERIFY(installBlankDocumentRuntime());

    caret::LayoutViewModel view_model;
    QSignalSpy operations(&view_model, &caret::LayoutViewModel::documentFileOperationFinished);
    QVERIFY(operations.isValid());
    const QVariantMap missing = view_model.restoreRecovery(QStringLiteral("missing-entry"));
    QVERIFY2(missing.value(QStringLiteral("pending")).toBool(),
             qPrintable(missing.value(QStringLiteral("error")).toString()));
    const QVariantMap busy_refresh = view_model.refreshRecoveryEntries();
    QVERIFY(!busy_refresh.value(QStringLiteral("valid")).toBool());
    const QVariantMap empty_export = view_model.exportRecovery(QStringLiteral("missing-entry"), {});
    QVERIFY(!empty_export.value(QStringLiteral("valid")).toBool());
    const QVariantMap empty_discard = view_model.discardRecovery(QString{});
    QVERIFY(!empty_discard.value(QStringLiteral("valid")).toBool());
    const QVariantMap unknown_discard = view_model.discardRecovery(QStringLiteral("missing-entry"));
    QVERIFY(!unknown_discard.value(QStringLiteral("valid")).toBool());
    QVERIFY(!unknown_discard.value(QStringLiteral("error")).toString().isEmpty());

    const QList<QVariant> restore_failure = wait_for_operation(operations);
    QVERIFY(!restore_failure.isEmpty());
    QVERIFY(!restore_failure.at(0).toBool());
    QVERIFY(!restore_failure.at(1).toString().isEmpty());
    QTRY_COMPARE_WITH_TIMEOUT(operations.size(), 1, 10000);
    const QList<QVariant> refreshed = operations.takeFirst();
    QVERIFY2(refreshed.at(0).toBool(), qPrintable(refreshed.at(1).toString()));
    QVERIFY(view_model.recoveryEntries().isEmpty());
    const QString export_path = directory.filePath(QStringLiteral("missing-export.cdoc"));
    const QVariantMap failed_export =
        view_model.exportRecovery(QStringLiteral("missing-entry"), export_path);
    QVERIFY2(failed_export.value(QStringLiteral("pending")).toBool(),
             qPrintable(failed_export.value(QStringLiteral("error")).toString()));
    const QList<QVariant> export_failure = wait_for_operation(operations);
    QVERIFY(!export_failure.isEmpty());
    QVERIFY(!export_failure.at(0).toBool());
    QVERIFY(!export_failure.at(1).toString().isEmpty());
    QVERIFY(!QFile::exists(export_path));
    QCOMPARE(view_model.paragraphLayouts().size(), 1);
    QVERIFY(view_model.paragraphLayouts()
                .first()
                .toMap()
                .value(QStringLiteral("text"))
                .toString()
                .isEmpty());
}

void ShellDocumentRecoveryTest::
    startupRecoveryEntryIsVisibleAndRestoreReportsEditedThenSaved_data() {
    QTest::addColumn<bool>("cancel_close");
    QTest::newRow("normal-startup") << false;
    QTest::newRow("cancel-close-during-recovery-scan") << true;
}

void ShellDocumentRecoveryTest::startupRecoveryEntryIsVisibleAndRestoreReportsEditedThenSaved() {
    QFETCH(bool, cancel_close);
    QTemporaryDir directory;
    QVERIFY(directory.isValid());
    const QString recovery_root = directory.filePath(QStringLiteral("app-local-data"));
    QVERIFY(QDir().mkpath(recovery_root));
    const QString document_path = directory.filePath(QStringLiteral("crash-recovered.cdoc"));

    // 先制造一次手动保存冲突，让恢复区留下崩溃前会话的本地快照。
    {
        AppFixture source;
        QString error;
        if (!source.directory.isValid() || !source.initialize(recovery_root, &error)) {
            QFAIL(qPrintable(error.isEmpty() ? QStringLiteral("temporary directory is unavailable")
                                             : error));
            return;
        }
        QVERIFY(waitForStartupScan(source));
        QVERIFY(source.saveTo(document_path));
        QVERIFY(source.insert(QStringLiteral("恢复的未保存编辑")));
        QFile external(document_path);
        QVERIFY(external.open(QIODevice::WriteOnly | QIODevice::Truncate));
        QCOMPARE(external.write("external version"), qint64(16));
        external.close();
        QSignalSpy operations(source.view_model,
                              &caret::LayoutViewModel::documentFileOperationFinished);
        QVERIFY(operations.isValid());
        QVERIFY(source.view_model->saveDocument(QString{}).value(QStringLiteral("valid")).toBool());
        const QList<QVariant> conflict = wait_for_operation(operations);
        QVERIFY(!conflict.isEmpty());
        QVERIFY(!conflict.at(0).toBool());
        QVERIFY(conflict.at(2).toBool());
        QCOMPARE(QDir(recovery_root + QStringLiteral("/recovery"))
                     .entryList({QStringLiteral("*.json")}, QDir::Files)
                     .size(),
                 1);
    }
    // 模拟应用重启：替换文档运行时以释放旧会话对恢复项的租约。
    QVERIFY(installBlankDocumentRuntime());

    AppFixture fixture;
    QString error;
    if (!fixture.directory.isValid() || !fixture.initialize(recovery_root, &error, !cancel_close)) {
        QFAIL(qPrintable(error.isEmpty() ? QStringLiteral("temporary directory is unavailable")
                                         : error));
        return;
    }
    auto* dialog =
        qobject_cast<QQuickWindow*>(fixture.child(QStringLiteral("documentRecoveryDialog")));
    QVERIFY(dialog != nullptr);
    if (cancel_close) {
        QVERIFY(fixture.insert(QStringLiteral("Temporary edit")));
        fixture.window->show();
        QVERIFY(fixture.view_model->documentFileBusy());
        fixture.window->close();
        QObject* confirmation = fixture.child(QStringLiteral("closeDocumentConfirmation"));
        QVERIFY(confirmation != nullptr);
        QTRY_VERIFY(confirmation->property("visible").toBool());
        QVERIFY(!dialog->isVisible());
        QVERIFY(fixture.click(QStringLiteral("closeCancelButton")));
        QVERIFY(fixture.view_model->undo().value(QStringLiteral("valid")).toBool());
    }
    QVERIFY(waitForStartupScan(fixture));
    QTRY_VERIFY_WITH_TIMEOUT(dialog->isVisible(), 10000);
    QCOMPARE(fixture.view_model->recoveryEntries().size(), 1);
    const QVariantMap model_entry = fixture.view_model->recoveryEntries().first().toMap();
    QCOMPARE(model_entry.value(QStringLiteral("kind")).toString(),
             QStringLiteral("local_document"));
    QCOMPARE(model_entry.value(QStringLiteral("originalPath")).toString(), document_path);
    const QVariantList dialog_entries = dialog->property("entries").toList();
    QCOMPARE(dialog_entries.size(), 1);
    const QVariantMap dialog_entry = dialog_entries.first().toMap();
    QCOMPARE(dialog_entry.value(QStringLiteral("id")).toString(),
             model_entry.value(QStringLiteral("id")).toString());
    QCOMPARE(dialog_entry.value(QStringLiteral("originalPath")).toString(), document_path);

    QObject* restore_button = fixture.child(QStringLiteral("recoveryRestoreButton"));
    QVERIFY(restore_button != nullptr);
    QVERIFY(!restore_button->property("enabled").toBool());
    QVERIFY(dialog->setProperty("selectedId", model_entry.value(QStringLiteral("id"))));
    QTRY_VERIFY_WITH_TIMEOUT(restore_button->property("enabled").toBool(), 10000);
    QCOMPARE(
        dialog->property("selectedEntry").toMap().value(QStringLiteral("originalPath")).toString(),
        document_path);

    QSignalSpy restore_operations(fixture.view_model,
                                  &caret::LayoutViewModel::documentFileOperationFinished);
    QVERIFY(restore_operations.isValid());
    QVERIFY(QMetaObject::invokeMethod(restore_button, "clicked", Qt::DirectConnection));
    const QList<QVariant> restored = wait_for_operation(restore_operations);
    QVERIFY(!restored.isEmpty());
    QVERIFY2(restored.at(0).toBool(), qPrintable(restored.at(1).toString()));
    QTRY_VERIFY_WITH_TIMEOUT(!dialog->isVisible(), 10000);
    QCOMPARE(fixture.view_model->paragraphLayouts().size(), 1);
    QCOMPARE(fixture.view_model->paragraphLayouts()
                 .first()
                 .toMap()
                 .value(QStringLiteral("text"))
                 .toString(),
             QStringLiteral("恢复的未保存编辑"));
    QCOMPARE(fixture.view_model->documentSaveStatus(), QStringLiteral("edited"));
    QCOMPARE(fixture.window->property("documentStatusLabel").toString(), QStringLiteral("Edited"));
    // 恢复到临时会话仍保留恢复 envelope；只有另存成功才删除。
    QCOMPARE(QDir(recovery_root + QStringLiteral("/recovery"))
                 .entryList({QStringLiteral("*.json")}, QDir::Files)
                 .size(),
             1);

    const QString restored_path = directory.filePath(QStringLiteral("restored-copy.cdoc"));
    QVERIFY(fixture.saveTo(restored_path));
    QCOMPARE(fixture.view_model->documentSaveStatus(), QStringLiteral("saved"));
    QCOMPARE(fixture.window->property("documentStatusLabel").toString(), QStringLiteral("Saved"));
    QFile restored_file(restored_path);
    QVERIFY(restored_file.open(QIODevice::ReadOnly));
    QVERIFY(restored_file.readAll().contains("恢复的未保存编辑"));
    QCOMPARE(QDir(recovery_root + QStringLiteral("/recovery"))
                 .entryList({QStringLiteral("*.json")}, QDir::Files)
                 .size(),
             0);
    QSignalSpy refresh_operations(fixture.view_model,
                                  &caret::LayoutViewModel::documentFileOperationFinished);
    QVERIFY(refresh_operations.isValid());
    QVERIFY(fixture.view_model->refreshRecoveryEntries().value(QStringLiteral("pending")).toBool());
    const QList<QVariant> refreshed = wait_for_operation(refresh_operations);
    QVERIFY(!refreshed.isEmpty());
    QVERIFY2(refreshed.at(0).toBool(), qPrintable(refreshed.at(1).toString()));
    QVERIFY(fixture.view_model->recoveryEntries().isEmpty());
}
#endif
