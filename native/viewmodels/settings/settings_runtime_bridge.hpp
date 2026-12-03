// Settings 总运行时的唯一 Qt 所有权桥接，分类投影不互相持有。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

#pragma once

#ifdef CARET_ENABLE_APP
#include "caret_ffi.h"
#include <QString>

namespace caret {

/// 应用入口在创建 QML 引擎前注入唯一 Rust SettingsRuntime。
bool install_settings_runtime(rust::Box<ffi::SettingsRuntime> runtime);
/// 返回 GUI 线程使用的设置运行时；未安装时返回空指针。
ffi::SettingsRuntime* settings_runtime();
/// 将 Rust 状态码与可选诊断详情转换为设置页错误文本。
inline QString settings_status_message(const ffi::FfiStatus& status) {
    const QString code =
        QString::fromUtf8(status.code.data(), static_cast<qsizetype>(status.code.size()));
    const QString detail =
        QString::fromUtf8(status.detail.data(), static_cast<qsizetype>(status.detail.size()));
    return detail.isEmpty() ? code : code + QStringLiteral(": ") + detail;
}

} // namespace caret
#endif
