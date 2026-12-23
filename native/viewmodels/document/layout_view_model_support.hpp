// 集中 ViewModel 文档命令的 GUI 线程、Rust 运行时与 FFI 字符串适配。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

#pragma once

#ifdef CARET_ENABLE_APP
#include "caret_ffi.h"
#include "document_runtime_bridge.hpp"
#include <QByteArray>
#include <QByteArrayView>
#include <QCoreApplication>
#include <QString>
#include <QThread>
#include <QVariantMap>
#include <memory>
#include <optional>
#include <string>
#include <utility>

namespace caret {

struct DocumentOpenTicketOwner final {
    qulonglong ticket = 0;
    bool armed = true;

    ~DocumentOpenTicketOwner() {
        if (armed && ticket != 0) {
            ffi::cancel_prepared_document(ticket);
        }
    }
};

namespace layout_view_model_support {

inline constexpr QByteArrayView kErrorDiscriminator("error:");

/// 保存批次在 GUI 回调和串行 worker 之间共享，最后一个任务释放时 Rust 状态随之销毁。
struct DocumentWriteBatch final {
    rust::Box<ffi::DocumentWriteBatch> handle = ffi::new_document_write_batch();
};

struct DocumentWriteResult final {
    bool conflict = false;
    bool replace_allowed = false;
    bool recovery_created = false;
    ffi::DocumentSaveRecoveryBinding recovery_binding{};
    QString error;
    ~DocumentWriteResult() noexcept {
        if (recovery_created && !recovery_binding.id.empty()) {
            ffi::cancel_pending_recovery_lease(std::move(recovery_binding.id));
        }
    }
};

/// 将失败状态转换为界面诊断文本；成功状态的 code 为空。
inline QString status_message(const ffi::FfiStatus& status) {
    const QString code =
        QString::fromUtf8(status.code.data(), static_cast<qsizetype>(status.code.size()));
    const QString detail =
        QString::fromUtf8(status.detail.data(), static_cast<qsizetype>(status.detail.size()));
    return detail.isEmpty() ? code : code + QStringLiteral(": ") + detail;
}

inline std::shared_ptr<DocumentWriteResult> from_write_result(ffi::DocumentWriteResult&& result) {
    auto value = std::make_shared<DocumentWriteResult>();
    value->conflict = result.conflict;
    value->replace_allowed = result.replace_allowed;
    value->recovery_created = result.recovery_created;
    value->recovery_binding = std::move(result.recovery_binding);
    value->error = status_message(result.status);
    return value;
}

inline ffi::DocumentSaveRecoveryBinding take_recovery_binding(ffi::DocumentSaveSnapshot& snapshot) {
    return {std::move(snapshot.recovery_id), std::move(snapshot.recovery_original_path),
            std::move(snapshot.recovery_baseline_digest), snapshot.recovery_binding_generation};
}

inline ffi::DocumentSaveRecoveryBinding
take_recovery_binding(ffi::DocumentTrustedSaveSnapshot& snapshot) {
    return {std::move(snapshot.recovery_id), std::move(snapshot.recovery_original_path),
            std::move(snapshot.recovery_baseline_digest), snapshot.recovery_binding_generation};
}

inline bool current_session(ffi::DocumentRuntime* runtime, quint64 generation) {
    return runtime != nullptr && ffi::document_session_generation(*runtime) == generation;
}

inline std::optional<QVariantMap> runtime_error(ffi::DocumentRuntime*& runtime,
                                                const QString& thread_error) {
    const QCoreApplication* application = QCoreApplication::instance();
    if (application == nullptr || QThread::currentThread() != application->thread()) {
        return QVariantMap{{QStringLiteral("valid"), false},
                           {QStringLiteral("error"), thread_error}};
    }
    runtime = document_runtime();
    if (runtime == nullptr) {
        return QVariantMap{{QStringLiteral("valid"), false},
                           {QStringLiteral("error"), QStringLiteral("layout.runtime_unavailable")}};
    }
    return std::nullopt;
}

inline QByteArray response_bytes(const rust::String& response) {
    return QByteArray(response.data(), static_cast<qsizetype>(response.size()));
}

/// 只解码原有 JSON 载荷，错误状态由调用方单独检查。
inline QByteArray response_bytes(const ffi::JsonResult& response) {
    return QByteArray(response.json.data(), static_cast<qsizetype>(response.json.size()));
}

/// 返回失败诊断；调用方不通过错误文本前缀判断状态。
inline std::optional<QString> status_error(const ffi::FfiStatus& status) {
    if (status.code.empty()) {
        return std::nullopt;
    }
    return status_message(status);
}

inline bool is_error_response(QByteArrayView response) {
    return response.startsWith(kErrorDiscriminator);
}

/// 解码 Rust 的 UTF-8 错误回复。已有公开接口返回完整回复时保留 `error:` 前缀。
inline std::optional<QString> response_error(QByteArrayView response,
                                             bool retain_discriminator = false) {
    if (!is_error_response(response)) {
        return std::nullopt;
    }
    const QByteArrayView payload =
        retain_discriminator ? response : response.sliced(kErrorDiscriminator.size());
    return QString::fromUtf8(payload.data(), payload.size());
}

/// 识别带特定错误码前缀的回复，允许错误码后附带诊断详情。
inline bool response_error_code_starts_with(QByteArrayView response, QByteArrayView code_prefix) {
    return is_error_response(response) &&
           response.sliced(kErrorDiscriminator.size()).startsWith(code_prefix);
}

inline rust::String to_rust_string(const QString& text) {
    const QByteArray utf8 = text.toUtf8();
    return rust::String(std::string(utf8.constData(), static_cast<std::size_t>(utf8.size())));
}

inline rust::String to_rust_string(const QByteArray& utf8) {
    return rust::String(std::string(utf8.constData(), static_cast<std::size_t>(utf8.size())));
}

} // namespace layout_view_model_support
} // namespace caret
#endif
