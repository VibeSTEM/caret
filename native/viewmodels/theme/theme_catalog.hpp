// 提供启动阶段安装主题目录快照的内部入口。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

#pragma once

#include <QByteArray>

namespace caret {

/// 读取 Rust 已校验的内置主题，并在创建 QML 引擎之前写入快照。
/// 失败时向 stderr 写诊断并返回 false。不在这里保存第二份默认值。
bool install_theme_catalog(const QByteArray& payload);

#ifdef CARET_ENABLE_APP
namespace ffi {
struct ThemeCatalogResult;
}

/// 先检查 FFI 错误，再读取成功返回的主题目录。
bool install_theme_catalog(const ffi::ThemeCatalogResult& result);
#endif

} // namespace caret
