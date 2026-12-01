// 转发 AutoSave 开关意图、单次唤醒和异步快照写入结果。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

#include "layout_view_model.hpp"
#ifdef CARET_ENABLE_APP
#include "caret_ffi.h"
#include "document_runtime_bridge.hpp"
#include "layout_view_model_support.hpp"
#include "settings_runtime_bridge.hpp"
#endif

#include <QByteArray>
#include <QDebug>
#include <QFutureWatcher>
#include <QJsonDocument>
#include <QJsonObject>
#include <QObject>
#include <QString>
#include <QVariantMap>
#include <QtConcurrent/qtconcurrentrun.h>
#include <QtCore/qlogging.h>
#include <algorithm>
#include <climits>
#include <cstddef>
#include <cstdint>
#include <memory>
#include <qcontainerfwd.h>
#include <qtmetamacros.h>
#include <utility>

namespace caret {
bool LayoutViewModel::requestAutoSave(bool enabled) {
#ifdef CARET_ENABLE_APP
    return runAutoSavePreference(enabled ? ffi::AutoSavePreferenceIntent::Enable
                                         : ffi::AutoSavePreferenceIntent::Disable);
#else
    Q_UNUSED(enabled)
    return false;
#endif
}

bool LayoutViewModel::requestStartupAutoSave() {
#ifdef CARET_ENABLE_APP
    return runAutoSavePreference(ffi::AutoSavePreferenceIntent::Startup);
#else
    return false;
#endif
}

void LayoutViewModel::cancelAutoSavePath() {
#ifdef CARET_ENABLE_APP
    runAutoSavePreference(ffi::AutoSavePreferenceIntent::CancelPath);
#endif
}

QVariantMap LayoutViewModel::saveAutoSavePath(const QString& path) {
#ifdef CARET_ENABLE_APP
    ffi::DocumentRuntime* runtime = document_runtime();
    if (path.isEmpty() || runtime == nullptr) {
        cancelAutoSavePath();
        return {{QStringLiteral("valid"), false},
                {QStringLiteral("error"), QStringLiteral("document.folder_unavailable")}};
    }
    const quint64 attempt = ffi::begin_auto_save_path(*runtime);
    if (attempt == 0) {
        return {{QStringLiteral("valid"), false},
                {QStringLiteral("error"), QStringLiteral("document.stale_save_completion")}};
    }
    const QVariantMap result = saveDocument(path, attempt);
    if (!result.value(QStringLiteral("valid")).toBool()) {
        finishAutoSavePath(attempt, {});
    }
    return result;
#else
    Q_UNUSED(path)
    return {{QStringLiteral("valid"), false},
            {QStringLiteral("error"), QStringLiteral("layout.runtime_unavailable")}};
#endif
}

void LayoutViewModel::finishAutoSavePath(quint64 attempt, const QString& saved_path) {
#ifdef CARET_ENABLE_APP
    ffi::DocumentRuntime* runtime = document_runtime();
    ffi::SettingsRuntime* settings = settings_runtime();
    if (runtime == nullptr || settings == nullptr) {
        return;
    }
    const QByteArray path_utf8 = saved_path.toUtf8();
    applyAutoSavePreference(ffi::finish_auto_save_path(
        *runtime, *settings, attempt,
        rust::Str(path_utf8.constData(), static_cast<std::size_t>(path_utf8.size()))));
#else
    Q_UNUSED(attempt)
    Q_UNUSED(saved_path)
#endif
}

#ifdef CARET_ENABLE_APP
bool LayoutViewModel::runAutoSavePreference(ffi::AutoSavePreferenceIntent intent) {
    ffi::DocumentRuntime* runtime = document_runtime();
    ffi::SettingsRuntime* settings = settings_runtime();
    if (runtime == nullptr || settings == nullptr) {
        refreshAutoSaveDeadline();
        if (intent == ffi::AutoSavePreferenceIntent::Enable ||
            intent == ffi::AutoSavePreferenceIntent::Disable) {
            emit autoSavePreferenceFailed(runtime == nullptr
                                              ? QStringLiteral("layout.runtime_unavailable")
                                              : QStringLiteral("settings.runtime_unavailable"));
        }
        return false;
    }
    const ffi::AutoSavePreferenceResult result =
        ffi::auto_save_preference(*runtime, *settings, intent);
    if (intent == ffi::AutoSavePreferenceIntent::Sync && !result.error.empty()) {
        refreshAutoSaveDeadline();
        return false;
    }
    return applyAutoSavePreference(result);
}

bool LayoutViewModel::applyAutoSavePreference(const ffi::AutoSavePreferenceResult& result) {
    refreshAutoSaveDeadline();
    if (!result.warning.empty()) {
        qWarning().noquote() << QStringLiteral("settings.persistence_warning:")
                             << QString::fromUtf8(result.warning.data(),
                                                  static_cast<qsizetype>(result.warning.size()));
    }
    if (result.changed) {
        emit autoSavePreferenceChanged();
    }
    if (!result.error.empty()) {
        emit autoSavePreferenceFailed(
            QString::fromUtf8(result.error.data(), static_cast<qsizetype>(result.error.size())));
    }
    return result.needs_path;
}
#endif

void LayoutViewModel::setAutoSaveEnabled(bool enabled) {
#ifdef CARET_ENABLE_APP
    ffi::DocumentRuntime* runtime = nullptr;
    if (layout_view_model_support::runtime_error(runtime,
                                                 QStringLiteral("autosave.runtime_unavailable"))) {
        return;
    }
    ffi::set_document_auto_save_enabled(*runtime, enabled);
    refreshAutoSaveDeadline();
#else
    Q_UNUSED(enabled)
#endif
}

void LayoutViewModel::refreshAutoSaveDeadline() {
#ifdef CARET_ENABLE_APP
    ffi::DocumentRuntime* runtime = document_runtime();
    const bool can_flush = runtime != nullptr && ffi::auto_save_can_flush(*runtime);
    if (m_auto_save_can_flush != can_flush) {
        m_auto_save_can_flush = can_flush;
        emit autoSaveCanFlushChanged();
    }
    if (runtime == nullptr) {
        m_auto_save_timer.stop();
        return;
    }
    const rust::String response = ffi::auto_save_deadline_json(*runtime);
    const QByteArray bytes(response.data(), static_cast<qsizetype>(response.size()));
    if (bytes.isEmpty()) {
        m_auto_save_timer.stop();
        return;
    }
    const QJsonDocument document = QJsonDocument::fromJson(bytes);
    if (!document.isObject()) {
        m_auto_save_timer.stop();
        return;
    }
    const QJsonObject object = document.object();
    bool session_ok = false;
    bool generation_ok = false;
    const qulonglong session =
        object.value(QStringLiteral("sessionGeneration")).toString().toULongLong(&session_ok);
    const qulonglong generation =
        object.value(QStringLiteral("generation")).toString().toULongLong(&generation_ok);
    if (!session_ok || !generation_ok) {
        m_auto_save_timer.stop();
        return;
    }
    m_auto_save_session_generation = session;
    m_auto_save_deadline_generation = generation;
    m_recovery_update_deadline = object.value(QStringLiteral("recovery")).toBool();
    const qint64 delay_ms = object.value(QStringLiteral("delayMs")).toInteger();
    m_auto_save_timer.start(static_cast<int>(std::clamp<qint64>(delay_ms, 0, INT_MAX)));
#endif
}

void LayoutViewModel::runAutoSaveDeadline() {
#ifdef CARET_ENABLE_APP
    if (!m_recovery_update_deadline && m_pending_save_operations > 0 &&
        !m_pending_save_target.isEmpty() && m_pending_save_target != m_document_path) {
        // Save As 尚未完成时不消费原路径的 AutoSave 到期项；批次排空后再按安装后的路径重设定时器。
        m_auto_save_timer.stop();
        return;
    }
    ffi::DocumentRuntime* runtime = nullptr;
    if (layout_view_model_support::runtime_error(runtime,
                                                 QStringLiteral("autosave.runtime_unavailable"))) {
        return;
    }
    ffi::DocumentSaveSnapshot snapshot =
        m_recovery_update_deadline
            ? ffi::recovery_update_deadline_fired(*runtime, m_auto_save_session_generation,
                                                  m_auto_save_deadline_generation)
            : ffi::auto_save_deadline_fired(*runtime, m_auto_save_session_generation,
                                            m_auto_save_deadline_generation);
    if (snapshot.stale_deadline) {
        refreshAutoSaveDeadline();
        return;
    }
    if (!snapshot.error.empty()) {
        const QString error =
            QString::fromUtf8(snapshot.error.data(), static_cast<qsizetype>(snapshot.error.size()));
        qWarning().noquote() << QStringLiteral("autosave.deadline_failed:") << error;
        reportFileOperation(m_recovery_update_deadline ? RecoveryUpdate : FileAutoSave, false,
                            error);
        refreshAutoSaveDeadline();
        return;
    }
    QByteArray bytes;
    bytes.reserve(static_cast<qsizetype>(snapshot.bytes.size()));
    for (const std::uint8_t byte : snapshot.bytes) {
        bytes.append(static_cast<char>(byte));
    }
    const quint64 session_generation = snapshot.session_generation;
    const quint64 document_generation = snapshot.document_generation;
    const quint64 recovery_binding_generation = snapshot.recovery_binding_generation;
    const quint64 history_state_id = snapshot.history_state_id;
    const QString content_digest = QString::fromUtf8(
        snapshot.content_digest.data(), static_cast<qsizetype>(snapshot.content_digest.size()));
    const QString baseline_digest = QString::fromUtf8(
        snapshot.baseline_digest.data(), static_cast<qsizetype>(snapshot.baseline_digest.size()));
    if (m_recovery_update_deadline) {
        const QString recovery_id = QString::fromUtf8(
            snapshot.recovery_id.data(), static_cast<qsizetype>(snapshot.recovery_id.size()));
        const QString original_path =
            QString::fromUtf8(snapshot.recovery_original_path.data(),
                              static_cast<qsizetype>(snapshot.recovery_original_path.size()));
        const QString recovery_baseline =
            QString::fromUtf8(snapshot.recovery_baseline_digest.data(),
                              static_cast<qsizetype>(snapshot.recovery_baseline_digest.size()));
        if (recovery_id.isEmpty() || original_path.isEmpty()) {
            (void)ffi::recovery_update_write_finished_with_binding(
                *runtime, session_generation, document_generation,
                layout_view_model_support::to_rust_string(recovery_id), recovery_binding_generation,
                recovery_binding_generation, false);
            refreshAutoSaveDeadline();
            return;
        }
        ++m_pending_file_operations;
        setDocumentFileBusy(true);
        emit documentFileChanged();
        auto* watcher = new QFutureWatcher<ffi::RecoveryUpdateResult>(this);
        connect(
            watcher, &QFutureWatcher<ffi::RecoveryUpdateResult>::finished, this,
            [this, watcher, session_generation, document_generation, recovery_id,
             recovery_binding_generation] {
                const ffi::RecoveryUpdateResult worker_result = watcher->result();
                const QString error = QString::fromUtf8(
                    worker_result.error.data(), static_cast<qsizetype>(worker_result.error.size()));
                watcher->deleteLater();
                --m_pending_file_operations;
                setDocumentFileBusy(m_pending_file_operations != 0);
                ffi::DocumentRuntime* active_runtime = document_runtime();
                if (!layout_view_model_support::current_session(active_runtime,
                                                                session_generation)) {
                    refreshAutoSaveDeadline();
                    emit documentFileActivityFinished(RecoveryUpdate);
                    return;
                }
                const rust::String completion = ffi::recovery_update_write_finished_with_binding(
                    *active_runtime, session_generation, document_generation,
                    layout_view_model_support::to_rust_string(recovery_id),
                    recovery_binding_generation, worker_result.binding_generation, error.isEmpty());
                const QByteArray completion_bytes =
                    layout_view_model_support::response_bytes(completion);
                refreshAutoSaveDeadline();
                if (worker_result.superseded ||
                    layout_view_model_support::response_error_code_starts_with(
                        completion_bytes,
                        QByteArrayLiteral("document.stale_recovery_completion"))) {
                    emit documentFileActivityFinished(RecoveryUpdate);
                    return;
                }
                if (!error.isEmpty()) {
                    qWarning().noquote() << QStringLiteral("recovery.update_failed:") << error;
                    reportFileOperation(RecoveryUpdate, false, error);
                } else {
                    reportFileOperation(RecoveryUpdate, true, QString{});
                }
            });
        watcher->setFuture(QtConcurrent::run(
            &m_document_io_pool,
            [recovery_id, original_path, recovery_baseline, recovery_binding_generation,
             document_generation, rebind_pending = snapshot.recovery_rebind_pending,
             bytes = std::move(bytes)] {
                rust::Vec<std::uint8_t> payload;
                payload.reserve(static_cast<std::size_t>(bytes.size()));
                for (const char byte : bytes) {
                    payload.push_back(static_cast<std::uint8_t>(byte));
                }
                return ffi::update_recovery_document_for_snapshot(
                    layout_view_model_support::to_rust_string(recovery_id),
                    layout_view_model_support::to_rust_string(original_path),
                    layout_view_model_support::to_rust_string(recovery_baseline),
                    recovery_binding_generation, document_generation, rebind_pending,
                    std::move(payload));
            }));
        return;
    }
    if (m_document_path.isEmpty()) {
        (void)ffi::auto_save_write_finished(
            *runtime, session_generation, document_generation, history_state_id,
            layout_view_model_support::to_rust_string(m_document_path),
            layout_view_model_support::to_rust_string(content_digest), false);
        refreshAutoSaveDeadline();
        reportFileOperation(FileAutoSave, false, QStringLiteral("autosave.path_required"));
        return;
    }
    const QString path = m_document_path;
    const auto save_batch = queueDocumentWrite();
    auto* watcher =
        new QFutureWatcher<std::shared_ptr<layout_view_model_support::DocumentWriteResult>>(this);
    connect(
        watcher,
        &QFutureWatcher<std::shared_ptr<layout_view_model_support::DocumentWriteResult>>::finished,
        this,
        [this, watcher, path, session_generation, document_generation, history_state_id,
         content_digest] {
            const auto result = watcher->result();
            QString error = result->error;
            watcher->deleteLater();
            documentWriteFinished();
            ffi::DocumentRuntime* active_runtime = document_runtime();
            if (!layout_view_model_support::current_session(active_runtime, session_generation)) {
                emit documentFileActivityFinished(FileAutoSave);
                return;
            }
            QString binding_error;
            if (active_runtime != nullptr) {
                if (result->conflict) {
                    m_conflict_path = path;
                    m_conflict_session_generation = session_generation;
                    m_conflict_can_replace = false;
                    emit documentFileChanged();
                    const auto& recovery = result->recovery_binding;
                    if (!recovery.id.empty()) {
                        const rust::String binding = ffi::set_document_recovery_id(
                            *active_runtime, session_generation, document_generation,
                            recovery.generation, recovery.id, recovery.original_path,
                            recovery.baseline_digest);
                        binding_error = QString::fromUtf8(binding.data(),
                                                          static_cast<qsizetype>(binding.size()));
                    }
                }
                (void)ffi::auto_save_write_finished(
                    *active_runtime, session_generation, document_generation, history_state_id,
                    layout_view_model_support::to_rust_string(path),
                    layout_view_model_support::to_rust_string(content_digest),
                    error.isEmpty() && !result->conflict);
            }
            refreshDocumentFileStatus();
            refreshAutoSaveDeadline();
            if (result->conflict) {
                reportFileOperation(FileAutoSave, false, {}, true, !error.isEmpty(),
                                    error.isEmpty() ? binding_error : error);
            } else if (!error.isEmpty()) {
                qWarning().noquote() << QStringLiteral("autosave.write_failed:") << error;
                reportFileOperation(FileAutoSave, false, error);
            } else {
                reportFileOperation(FileAutoSave, true, QString{});
            }
        });
    watcher->setFuture(QtConcurrent::run(
        &m_document_io_pool, [path, bytes = std::move(bytes), baseline_digest, save_batch,
                              recovery = layout_view_model_support::take_recovery_binding(snapshot),
                              document_generation]() mutable {
            rust::Vec<std::uint8_t> payload;
            payload.reserve(static_cast<std::size_t>(bytes.size()));
            for (const char byte : bytes) {
                payload.push_back(static_cast<std::uint8_t>(byte));
            }
            return layout_view_model_support::from_write_result(
                ffi::write_document_file_checked_in_batch(
                    *save_batch->handle, layout_view_model_support::to_rust_string(path),
                    std::move(payload), layout_view_model_support::to_rust_string(baseline_digest),
                    std::move(recovery), document_generation));
        }));
#endif
}

} // namespace caret
