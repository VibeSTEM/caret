// 负责文档文件的后台读取、顺序原子写入和 Rust 会话状态投影。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

#include "layout_view_model.hpp"
// 独立 QML 测试目标不链接 Rust 应用库；桌面应用构建才启用文件会话转发。
#ifdef CARET_ENABLE_APP
#include "caret_ffi.h"
#include "document_runtime_bridge.hpp"
#include "layout_snapshot_codec.hpp"
#include "layout_view_model_support.hpp"
#endif

#include <QCborError>
#include <QCborParserError>
#include <QCborValue>
#include <QDebug>
#include <QFutureWatcher>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QJsonParseError>
#include <QJsonValue>
#include <QObject>
#include <QString>
#include <QTimer>
#include <QtConcurrent/qtconcurrentrun.h>
#include <cstddef>
#include <cstdint>
#include <memory>
#include <optional>
#include <qcontainerfwd.h>
#include <qtmetamacros.h>
#include <utility>

namespace caret {

#ifdef CARET_ENABLE_APP
namespace {

/// 单个帧必须恰好包含一个 CBOR 项；仍由既有布局验证器检查结构和代际。
std::optional<QJsonValue> decodeLayoutFrame(const rust::Vec<std::uint8_t>& frame) {
    const auto size = static_cast<qsizetype>(frame.size());
    const QByteArray bytes =
        QByteArray::fromRawData(reinterpret_cast<const char*>(frame.data()), size);
    QCborParserError parse_error;
    const auto value = QCborValue::fromCbor(bytes, &parse_error);
    if (parse_error.error != QCborError::NoError || parse_error.offset != size) {
        return std::nullopt;
    }
    return value.toJsonValue();
}

bool parsePreparedFrames(const ffi::PreparedDocumentFrames& frames,
                         layout_snapshot::ParsedLayoutSnapshot& snapshot, QString& error) {
    const auto metadata = decodeLayoutFrame(frames.metadata);
    if (!metadata.has_value() || !metadata->isObject()) {
        error = QStringLiteral("layout.invalid_snapshot");
        return false;
    }
    QJsonArray pages;
    for (const auto& frame : frames.pages) {
        const auto page = decodeLayoutFrame(frame.data);
        if (!page.has_value() || !page->isObject()) {
            error = QStringLiteral("layout.invalid_snapshot");
            return false;
        }
        pages.append(*page);
    }
    QJsonArray paragraphs;
    for (const auto& frame : frames.paragraphs) {
        const auto batch = decodeLayoutFrame(frame.data);
        if (!batch.has_value() || !batch->isArray()) {
            error = QStringLiteral("layout.invalid_snapshot");
            return false;
        }
        for (const auto& paragraph : batch->toArray()) {
            paragraphs.append(paragraph);
        }
    }
    auto root = metadata->toObject();
    root.insert(QStringLiteral("pages"), pages);
    root.insert(QStringLiteral("paragraphs"), paragraphs);
    return layout_snapshot::parse(QJsonDocument(root), snapshot, error);
}

} // namespace
#endif

// openDocument 与 restoreRecovery 共用的异步安装骨架：在 GUI 线程读取并校验
// session/document 代际，在 IO 池准备候选文档，再回到 GUI 线程重新核对代际后安装。
// 两个命令只在忙碌标记、安装错误解释、失败清理与成功后续动作上不同。
QVariantMap LayoutViewModel::beginPreparedDocumentInstall(PreparedDocumentSource source,
                                                          const QString& source_id) {
#ifdef CARET_ENABLE_APP
    const bool restoring_recovery = source == PreparedDocumentSource::RecoveryEntry;
    ffi::DocumentRuntime* runtime = document_runtime();
    if (runtime == nullptr) {
        return {{QStringLiteral("valid"), false},
                {QStringLiteral("error"), QStringLiteral("layout.runtime_unavailable")}};
    }
    const rust::String status_response = ffi::document_status_json(*runtime);
    const QByteArray status_bytes = layout_view_model_support::response_bytes(status_response);
    QJsonParseError status_parse_error;
    const QJsonDocument status_document =
        QJsonDocument::fromJson(status_bytes, &status_parse_error);
    if (status_parse_error.error != QJsonParseError::NoError || !status_document.isObject()) {
        return {{QStringLiteral("valid"), false},
                {QStringLiteral("error"), QStringLiteral("document.invalid_status_snapshot")}};
    }
    // 解析失败时 fromJson 必得非对象文档，两个命令共用同一道状态快照校验。
    const QJsonObject status = status_document.object();
    bool session_generation_ok = false;
    bool document_generation_ok = false;
    const quint64 expected_session_generation = status.value(QStringLiteral("sessionGeneration"))
                                                    .toString()
                                                    .toULongLong(&session_generation_ok);
    const quint64 expected_document_generation = status.value(QStringLiteral("documentGeneration"))
                                                     .toString()
                                                     .toULongLong(&document_generation_ok);
    if (!session_generation_ok || !document_generation_ok) {
        return {{QStringLiteral("valid"), false},
                {QStringLiteral("error"), QStringLiteral("document.invalid_revision")}};
    }

    if (restoring_recovery) {
        m_recovery_operation_busy = true;
    } else {
        m_document_opening = true;
    }
    ++m_pending_file_operations;
    setDocumentFileBusy(true);
    emit documentFileChanged();
    auto* watcher = new QFutureWatcher<DocumentOpenTaskResult>(this);
    connect(
        watcher, &QFutureWatcher<DocumentOpenTaskResult>::finished, this,
        [this, watcher, restoring_recovery] {
            const auto operation = restoring_recovery ? RecoveryRestore : FileOpen;
            const DocumentOpenTaskResult result = watcher->result();
            watcher->deleteLater();
            if (restoring_recovery) {
                m_recovery_operation_busy = false;
            } else {
                m_document_opening = false;
            }
            --m_pending_file_operations;
            setDocumentFileBusy(m_pending_file_operations != 0);
            emit documentFileChanged();
            // 恢复命令失败后重新读取条目，让列表与恢复区保持一致。
            const auto refresh_recovery_after_failure = [this, restoring_recovery] {
                if (restoring_recovery) {
                    (void)refreshRecoveryEntries();
                }
            };
            if (!result.error.isEmpty()) {
                reportFileOperation(operation, false, result.error);
                refresh_recovery_after_failure();
                return;
            }
            if (result.snapshot == nullptr) {
                reportFileOperation(operation, false, QStringLiteral("layout.invalid_snapshot"));
                refresh_recovery_after_failure();
                return;
            }

            ffi::DocumentRuntime* active_runtime = document_runtime();
            if (active_runtime == nullptr) {
                reportFileOperation(operation, false, QStringLiteral("layout.runtime_unavailable"));
                refresh_recovery_after_failure();
                return;
            }
            const rust::String install_response =
                ffi::install_prepared_document(*active_runtime, result.ticket);
            const QByteArray install_bytes =
                layout_view_model_support::response_bytes(install_response);
            if (!install_bytes.isEmpty()) {
                // Rust 使用 error: 标记失败响应；打开和恢复向 UI 暴露相同的错误文本。
                const auto error = layout_view_model_support::response_error(install_bytes);
                reportFileOperation(operation, false,
                                    error.value_or(QString::fromUtf8(install_bytes)));
                refresh_recovery_after_failure();
                return;
            }
            if (result.ticket_owner != nullptr) {
                result.ticket_owner->armed = false;
            }
            if (!installSnapshot(std::move(*result.snapshot))) {
                reportFileOperation(operation, false, m_error);
                return;
            }
            if (!restoring_recovery) {
                clearSaveConflict();
            }
            const rust::String caret_response = ffi::current_caret_json(*active_runtime);
            const QByteArray caret_bytes =
                layout_view_model_support::response_bytes(caret_response);
            // 解析失败时 fromJson 必得非对象文档，两个命令共用同一道 caret 校验。
            QJsonParseError caret_parse_error;
            const QJsonDocument caret_document =
                QJsonDocument::fromJson(caret_bytes, &caret_parse_error);
            if (caret_parse_error.error != QJsonParseError::NoError || !caret_document.isObject()) {
                reportFileOperation(operation, false,
                                    QStringLiteral("layout.invalid_caret_geometry"));
                return;
            }
            installCaretGeometry(caret_document.object().toVariantMap());
            refreshDocumentFileStatus();
            runAutoSavePreference(ffi::AutoSavePreferenceIntent::Sync);
            reportFileOperation(operation, true, QString{});
            if (result.layout_pending) {
                const auto generation = ffi::document_session_generation(*active_runtime);
                QTimer::singleShot(30, this, [this, generation] { pollOpenLayout(generation); });
            }
        });
    watcher->setFuture(QtConcurrent::run(&m_document_io_pool, [source, source_id,
                                                               expected_session_generation,
                                                               expected_document_generation] {
        DocumentOpenTaskResult result;
        result.snapshot = std::make_shared<layout_snapshot::ParsedLayoutSnapshot>();
        bool valid_snapshot = false;
        if (source == PreparedDocumentSource::RecoveryEntry) {
            const auto prepared = ffi::prepare_recovery_document(
                layout_view_model_support::to_rust_string(source_id), expected_session_generation,
                expected_document_generation);
            result.ticket = prepared.ticket;
            if (prepared.error.empty()) {
                const QByteArray snapshot_json =
                    QByteArray::fromRawData(prepared.snapshot_json.data(),
                                            static_cast<qsizetype>(prepared.snapshot_json.size()));
                valid_snapshot =
                    layout_snapshot::parse(snapshot_json, *result.snapshot, result.error);
            } else {
                result.error = QString::fromUtf8(prepared.error.data(),
                                                 static_cast<qsizetype>(prepared.error.size()));
            }
        } else {
            const auto prepared = ffi::prepare_document_file_frames(
                layout_view_model_support::to_rust_string(source_id), expected_session_generation,
                expected_document_generation);
            result.ticket = prepared.ticket;
            result.layout_pending = prepared.layout_pending;
            if (prepared.error.empty()) {
                valid_snapshot = parsePreparedFrames(prepared, *result.snapshot, result.error);
            } else {
                result.error = QString::fromUtf8(prepared.error.data(),
                                                 static_cast<qsizetype>(prepared.error.size()));
            }
        }
        if (!valid_snapshot) {
            ffi::cancel_prepared_document(result.ticket);
            result.ticket = 0;
            result.snapshot.reset();
            return result;
        }
        result.ticket_owner = std::make_shared<DocumentOpenTicketOwner>();
        result.ticket_owner->ticket = result.ticket;
        return result;
    }));
    return {{QStringLiteral("valid"), true}, {QStringLiteral("pending"), true}};
#else
    Q_UNUSED(source)
    Q_UNUSED(source_id)
    return {{QStringLiteral("valid"), false},
            {QStringLiteral("error"), QStringLiteral("layout.runtime_unavailable")}};
#endif
}

void LayoutViewModel::pollOpenLayout(qulonglong session_generation) {
#ifdef CARET_ENABLE_APP
    ffi::DocumentRuntime* runtime = document_runtime();
    if (runtime == nullptr || ffi::document_session_generation(*runtime) != session_generation) {
        return;
    }
    const auto frames = ffi::poll_document_layout_frames(*runtime);
    if (!frames.error.empty()) {
        reportFileOperation(
            FileOpen, false,
            QString::fromUtf8(frames.error.data(), static_cast<qsizetype>(frames.error.size())));
        return;
    }
    if (frames.layout_pending) {
        QTimer::singleShot(30, this,
                           [this, session_generation] { pollOpenLayout(session_generation); });
        return;
    }
    if (frames.metadata.empty()) {
        return;
    }
    layout_snapshot::ParsedLayoutSnapshot snapshot;
    QString error;
    if (!parsePreparedFrames(frames, snapshot, error)) {
        reportFileOperation(FileOpen, false, error);
        return;
    }
    if (snapshot.session_id == m_session_id &&
        snapshot.document_generation == m_document_generation &&
        snapshot.font_generation >= m_font_generation) {
        (void)installSnapshot(std::move(snapshot));
    }
#else
    Q_UNUSED(session_generation)
#endif
}

QVariantMap LayoutViewModel::openDocument(const QString& path) {
#ifdef CARET_ENABLE_APP
    ffi::DocumentRuntime* runtime = nullptr;
    if (auto error = layout_view_model_support::runtime_error(
            runtime, QStringLiteral("document.open_wrong_thread"))) {
        return *error;
    }
    if (path.isEmpty()) {
        return {{QStringLiteral("valid"), false},
                {QStringLiteral("error"), QStringLiteral("document.open_missing_path")}};
    }
    if (m_document_file_busy) {
        return {{QStringLiteral("valid"), false},
                {QStringLiteral("error"), QStringLiteral("document.file_operation_busy")}};
    }
    if (m_document_edited) {
        return {{QStringLiteral("valid"), false},
                {QStringLiteral("error"), QStringLiteral("document.unsaved_changes")}};
    }
    return beginPreparedDocumentInstall(PreparedDocumentSource::FilePath, path);
#else
    Q_UNUSED(path)
    return {{QStringLiteral("valid"), false},
            {QStringLiteral("error"), QStringLiteral("layout.runtime_unavailable")}};
#endif
}

QVariantMap LayoutViewModel::saveDocument(const QString& requested_path) {
    return saveDocument(requested_path, 0);
}

#ifdef CARET_ENABLE_APP
std::shared_ptr<layout_view_model_support::DocumentWriteBatch>
LayoutViewModel::queueDocumentWrite() {
    if (m_pending_save_batch == nullptr) {
        m_pending_save_batch = std::make_shared<layout_view_model_support::DocumentWriteBatch>();
    }
    ++m_pending_file_operations;
    ++m_pending_save_operations;
    setDocumentFileBusy(true);
    emit documentFileChanged();
    return m_pending_save_batch;
}

void LayoutViewModel::documentWriteFinished() {
    --m_pending_file_operations;
    --m_pending_save_operations;
    if (m_pending_save_operations == 0) {
        m_pending_save_target.clear();
        m_pending_save_batch.reset();
        refreshAutoSaveDeadline();
    }
    setDocumentFileBusy(m_pending_file_operations != 0);
    emit documentFileChanged();
}

bool LayoutViewModel::finishDocumentSaveWrite(quint64 session_generation) {
    documentWriteFinished();
    if (layout_view_model_support::current_session(document_runtime(), session_generation)) {
        return true;
    }
    emit documentSaveFinished(false);
    emit documentFileActivityFinished(FileSave);
    return false;
}

namespace {
std::optional<QString> mark_document_save_snapshot(quint64 session_generation,
                                                   quint64 document_generation,
                                                   quint64 history_state_id, const QString& path,
                                                   const QString& content_digest) {
    ffi::DocumentRuntime* runtime = document_runtime();
    if (runtime == nullptr) {
        return QStringLiteral("layout.runtime_unavailable");
    }
    const rust::String status = ffi::mark_document_saved_json(
        *runtime, session_generation, document_generation, history_state_id,
        layout_view_model_support::to_rust_string(path),
        layout_view_model_support::to_rust_string(content_digest));
    const QByteArray status_bytes = layout_view_model_support::response_bytes(status);
    return layout_view_model_support::response_error(status_bytes);
}
} // namespace

void LayoutViewModel::finishWrittenDocumentSave(const QString& path, quint64 session_generation,
                                                quint64 document_generation,
                                                quint64 history_state_id,
                                                const QString& content_digest,
                                                std::optional<quint64> manual_auto_save_attempt) {
    // 手动保存用 0 表示无需完成另存路径事务，确认替换不推进 AutoSave 偏好。
    const quint64 auto_save_attempt = manual_auto_save_attempt.value_or(0);
    if (const auto error = mark_document_save_snapshot(session_generation, document_generation,
                                                       history_state_id, path, content_digest)) {
        if (auto_save_attempt != 0) {
            finishAutoSavePath(auto_save_attempt, {});
        }
        emit documentSaveFinished(false);
        reportFileOperation(FileSave, false, *error);
        return;
    }
    clearSaveConflict();
    refreshDocumentFileStatus();
    if (auto_save_attempt != 0) {
        finishAutoSavePath(auto_save_attempt, path);
    } else if (manual_auto_save_attempt.has_value()) {
        runAutoSavePreference(ffi::AutoSavePreferenceIntent::Sync);
    }
    emit documentSaveFinished(true);
    reportFileOperation(FileSave, true, QString{});
}
#endif

QVariantMap LayoutViewModel::saveDocument(const QString& requested_path,
                                          quint64 auto_save_attempt) {
#ifdef CARET_ENABLE_APP
    ffi::DocumentRuntime* runtime = nullptr;
    if (auto error = layout_view_model_support::runtime_error(
            runtime, QStringLiteral("document.save_wrong_thread"))) {
        emit documentSaveFinished(false);
        return *error;
    }
    if (m_document_opening) {
        emit documentSaveFinished(false);
        return {{QStringLiteral("valid"), false},
                {QStringLiteral("error"), QStringLiteral("document.file_operation_busy")}};
    }
    if (m_document_math_source_draft_pending) {
        const QString error = QStringLiteral("document.save_incomplete_math_source_draft");
        emit documentSaveFinished(false);
        reportFileOperation(FileSave, false, error);
        return {{QStringLiteral("valid"), false}, {QStringLiteral("error"), error}};
    }
    const QString path =
        requested_path.isEmpty()
            ? (m_pending_save_target.isEmpty() ? m_document_path : m_pending_save_target)
            : requested_path;
    if (path.isEmpty()) {
        emit documentSaveFinished(false);
        return {{QStringLiteral("valid"), false}, {QStringLiteral("needsSaveAs"), true}};
    }

    ffi::DocumentSaveSnapshot snapshot = ffi::document_save_snapshot(*runtime);
    if (!snapshot.error.empty()) {
        const QString error =
            QString::fromUtf8(snapshot.error.data(), static_cast<qsizetype>(snapshot.error.size()));
        emit documentSaveFinished(false);
        reportFileOperation(FileSave, false, error);
        return {{QStringLiteral("valid"), false}, {QStringLiteral("error"), error}};
    }
    QByteArray bytes;
    bytes.reserve(static_cast<qsizetype>(snapshot.bytes.size()));
    for (const std::uint8_t byte : snapshot.bytes) {
        bytes.append(static_cast<char>(byte));
    }
    const quint64 session_generation = snapshot.session_generation;
    const quint64 document_generation = snapshot.document_generation;
    const quint64 history_state_id = snapshot.history_state_id;
    const QString content_digest = QString::fromUtf8(
        snapshot.content_digest.data(), static_cast<qsizetype>(snapshot.content_digest.size()));
    const bool saving_current_path = path == m_document_path;
    const bool explicit_target = !requested_path.isEmpty();
    const bool checked_target =
        saving_current_path || (!explicit_target && path == m_pending_save_target);
    // 未绑定的目标只有在批次内成功写入后才有可校验的基线。
    const QString baseline_digest =
        saving_current_path
            ? QString::fromUtf8(snapshot.baseline_digest.data(),
                                static_cast<qsizetype>(snapshot.baseline_digest.size()))
            : QString{};
    m_pending_save_target = path;
    const auto save_batch = queueDocumentWrite();
    auto* watcher =
        new QFutureWatcher<std::shared_ptr<layout_view_model_support::DocumentWriteResult>>();
    watcher->setParent(this);
    connect(
        watcher,
        &QFutureWatcher<std::shared_ptr<layout_view_model_support::DocumentWriteResult>>::finished,
        this,
        [this, watcher, path, session_generation, document_generation, history_state_id,
         content_digest, auto_save_attempt] {
            const auto result = watcher->result();
            QString error = result->error;
            watcher->deleteLater();
            if (!finishDocumentSaveWrite(session_generation)) {
                return;
            }
            const auto finish_failed_path = [this, auto_save_attempt] {
                if (auto_save_attempt != 0) {
                    finishAutoSavePath(auto_save_attempt, {});
                }
            };
            if (result->conflict) {
                QString binding_error;
                const auto& recovery = result->recovery_binding;
                if (!recovery.id.empty()) {
                    const rust::String binding = ffi::set_document_recovery_id(
                        *document_runtime(), session_generation, document_generation,
                        recovery.generation, recovery.id, recovery.original_path,
                        recovery.baseline_digest);
                    binding_error =
                        QString::fromUtf8(binding.data(), static_cast<qsizetype>(binding.size()));
                }
                m_conflict_path = path;
                m_conflict_session_generation = session_generation;
                m_conflict_can_replace =
                    path == m_document_path && result->replace_allowed && binding_error.isEmpty();
                emit documentFileChanged();
                refreshDocumentFileStatus();
                refreshAutoSaveDeadline();
                finish_failed_path();
                emit documentSaveFinished(false);
                reportFileOperation(FileSave, false, {}, true, !error.isEmpty(),
                                    error.isEmpty() ? binding_error : error);
                return;
            }
            if (!error.isEmpty()) {
                finish_failed_path();
                emit documentSaveFinished(false);
                reportFileOperation(FileSave, false, error);
                return;
            }
            finishWrittenDocumentSave(path, session_generation, document_generation,
                                      history_state_id, content_digest, auto_save_attempt);
        });
    watcher->setFuture(QtConcurrent::run(
        &m_document_io_pool,
        [path, bytes = std::move(bytes), baseline_digest, checked_target, save_batch,
         recovery = layout_view_model_support::take_recovery_binding(snapshot),
         document_generation]() mutable {
            rust::Vec<std::uint8_t> payload;
            payload.reserve(static_cast<std::size_t>(bytes.size()));
            for (const char byte : bytes) {
                payload.push_back(static_cast<std::uint8_t>(byte));
            }
            if (checked_target) {
                return layout_view_model_support::from_write_result(
                    ffi::write_document_file_checked_in_batch(
                        *save_batch->handle, layout_view_model_support::to_rust_string(path),
                        std::move(payload),
                        layout_view_model_support::to_rust_string(baseline_digest),
                        std::move(recovery), document_generation));
            }
            const rust::String error = ffi::write_document_file_in_batch(
                *save_batch->handle, layout_view_model_support::to_rust_string(path),
                std::move(payload));
            auto result = std::make_shared<layout_view_model_support::DocumentWriteResult>();
            result->error = QString::fromUtf8(error.data(), static_cast<qsizetype>(error.size()));
            return result;
        }));
    return {{QStringLiteral("valid"), true}, {QStringLiteral("pending"), true}};
#else
    Q_UNUSED(requested_path)
    Q_UNUSED(auto_save_attempt)
    return {{QStringLiteral("valid"), false},
            {QStringLiteral("error"), QStringLiteral("layout.runtime_unavailable")}};
#endif
}

void LayoutViewModel::clearSaveConflict() {
    if (m_conflict_path.isEmpty() && !m_conflict_can_replace &&
        m_conflict_session_generation == 0) {
        return;
    }
    m_conflict_path.clear();
    m_conflict_can_replace = false;
    m_conflict_session_generation = 0;
    emit documentFileChanged();
}

void LayoutViewModel::refreshDocumentFileStatus() {
#ifdef CARET_ENABLE_APP
    ffi::DocumentRuntime* runtime = document_runtime();
    if (runtime == nullptr) {
        return;
    }
    const rust::String response = ffi::document_status_json(*runtime);
    const QByteArray bytes = layout_view_model_support::response_bytes(response);
    QJsonParseError parse_error;
    const QJsonDocument document = QJsonDocument::fromJson(bytes, &parse_error);
    if (parse_error.error != QJsonParseError::NoError || !document.isObject()) {
        return;
    }
    installDocumentFileStatus(document.object());
#endif
}

bool LayoutViewModel::installDocumentFileStatus(const QJsonObject& status) {
    const QJsonValue path_value = status.value(QStringLiteral("path"));
    const QJsonValue file_name_value = status.value(QStringLiteral("fileName"));
    const QJsonValue edited_value = status.value(QStringLiteral("dirty"));
    const QJsonValue math_source_draft_pending_value =
        status.value(QStringLiteral("mathSourceDraftPending"));
    const QJsonValue can_undo_value = status.value(QStringLiteral("canUndo"));
    const QJsonValue can_redo_value = status.value(QStringLiteral("canRedo"));
    if (!path_value.isString() || !file_name_value.isString() || !edited_value.isBool() ||
        !math_source_draft_pending_value.isBool() || !can_undo_value.isBool() ||
        !can_redo_value.isBool()) {
        return false;
    }
    const QString path = path_value.toString();
    const QString file_name = file_name_value.toString();
    const bool edited = edited_value.toBool();
    const bool math_source_draft_pending = math_source_draft_pending_value.toBool();
    const bool can_undo = can_undo_value.toBool();
    const bool can_redo = can_redo_value.toBool();
    if (m_document_path == path && m_document_file_name == file_name &&
        m_document_edited == edited &&
        m_document_math_source_draft_pending == math_source_draft_pending &&
        m_can_undo == can_undo && m_can_redo == can_redo) {
        return true;
    }
    m_document_path = path;
    m_document_file_name = file_name.isEmpty() ? QStringLiteral("Untitled") : file_name;
    m_document_edited = edited;
    m_document_math_source_draft_pending = math_source_draft_pending;
    m_can_undo = can_undo;
    m_can_redo = can_redo;
    emit documentFileChanged();
    return true;
}

void LayoutViewModel::setDocumentFileBusy(bool busy) {
    if (m_document_file_busy == busy) {
        return;
    }
    m_document_file_busy = busy;
    emit documentFileChanged();
}

void LayoutViewModel::reportFileOperation(FileOperation operation, bool succeeded,
                                          const QString& error, bool conflict,
                                          bool recovery_write_failed,
                                          const QString& recovery_error) {
    emit documentFileOperationFinished(succeeded, error, conflict, recovery_write_failed,
                                       recovery_error, operation);
}

QVariantMap LayoutViewModel::replaceExternalVersion() {
#ifdef CARET_ENABLE_APP
    ffi::DocumentRuntime* runtime = nullptr;
    if (auto error = layout_view_model_support::runtime_error(
            runtime, QStringLiteral("document.save_wrong_thread"))) {
        emit documentSaveFinished(false);
        return *error;
    }
    if (m_conflict_path.isEmpty() || m_conflict_path != m_document_path ||
        !m_conflict_can_replace) {
        emit documentSaveFinished(false);
        return {{QStringLiteral("valid"), false},
                {QStringLiteral("error"), QStringLiteral("document.no_pending_conflict")}};
    }
    ffi::DocumentSaveSnapshot snapshot = ffi::document_save_snapshot(*runtime);
    if (!snapshot.error.empty() || snapshot.session_generation != m_conflict_session_generation) {
        emit documentSaveFinished(false);
        return {{QStringLiteral("valid"), false},
                {QStringLiteral("error"), QStringLiteral("document.stale_conflict")}};
    }
    QByteArray bytes;
    bytes.reserve(static_cast<qsizetype>(snapshot.bytes.size()));
    for (const std::uint8_t byte : snapshot.bytes) {
        bytes.append(static_cast<char>(byte));
    }
    const QString path = m_conflict_path;
    const QString digest = QString::fromUtf8(
        snapshot.content_digest.data(), static_cast<qsizetype>(snapshot.content_digest.size()));
    const quint64 session_generation = snapshot.session_generation;
    const quint64 document_generation = snapshot.document_generation;
    const quint64 history_state_id = snapshot.history_state_id;
    const auto save_batch = queueDocumentWrite();
    auto* watcher = new QFutureWatcher<QString>();
    watcher->setParent(this);
    connect(
        watcher, &QFutureWatcher<QString>::finished, this,
        [this, watcher, path, digest, session_generation, document_generation, history_state_id] {
            const QString error = watcher->result();
            watcher->deleteLater();
            if (!finishDocumentSaveWrite(session_generation)) {
                return;
            }
            if (!error.isEmpty()) {
                emit documentSaveFinished(false);
                reportFileOperation(FileSave, false, error);
                return;
            }
            finishWrittenDocumentSave(path, session_generation, document_generation,
                                      history_state_id, digest, std::nullopt);
        });
    watcher->setFuture(
        QtConcurrent::run(&m_document_io_pool, [save_batch, path, bytes = std::move(bytes)] {
            rust::Vec<std::uint8_t> payload;
            payload.reserve(static_cast<std::size_t>(bytes.size()));
            for (const char byte : bytes) {
                payload.push_back(static_cast<std::uint8_t>(byte));
            }
            const rust::String result = ffi::write_document_file_replace_external(
                *save_batch->handle, layout_view_model_support::to_rust_string(path),
                std::move(payload));
            return QString::fromUtf8(result.data(), static_cast<qsizetype>(result.size()));
        }));
    return {{QStringLiteral("valid"), true}, {QStringLiteral("pending"), true}};
#else
    return {{QStringLiteral("valid"), false},
            {QStringLiteral("error"), QStringLiteral("layout.runtime_unavailable")}};
#endif
}

} // namespace caret
