// 在禁用输入法的数学拉丁输入模式下，按用户当前拉丁键盘布局解析按键字符。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

#pragma once

#include <QString>
#include <QtGlobal>

namespace caret {

#if defined(Q_OS_MACOS)
// 当当前输入源不是 ASCII 兼容布局时，按同一键盘布局对应的拉丁布局将硬件虚拟键码与原生修饰键
// 转换为等效字符。当前输入源本身已是拉丁布局、或携带 Command 修饰键时返回空字符串，
// 调用方保持 Qt 的 event->text() 不变。必须在 GUI 主线程调用。
[[nodiscard]] QString latinTextForKey(quint32 native_virtual_key, quint32 native_modifiers);

// 供 macOS 回归测试按指定系统键盘布局 ID（如 com.apple.keylayout.British / German）直接验证
// 虚拟键码与 Cocoa 修饰键掩码的翻译结果，不切换用户当前输入源。
[[nodiscard]] QString latinTextForMacLayoutId(const QString& input_source_id,
                                              quint32 native_virtual_key, quint32 native_modifiers);
#else
// 非 macOS 平台尚无对应布局翻译实现，返回空字符串以保持 Qt 的 event->text() 不变。
[[nodiscard]] inline QString latinTextForKey(quint32 /*native_virtual_key*/,
                                             quint32 /*native_modifiers*/) {
    return {};
}
#endif

} // namespace caret
