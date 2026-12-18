// 使用 macOS Text Input Sources 与 UCKeyTranslate 按用户拉丁键盘布局解析数学按键。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

#include "latin_key_translation.hpp"
#include <Carbon/Carbon.h>
#include <CoreFoundation/CoreFoundation.h>
#include <QChar>
#include <QGuiApplication>
#include <QString>
#include <algorithm>
#include <array>
#include <memory>

namespace caret {
namespace {

constexpr quint32 kMaxMacVirtualKeyCode = 0x7Fu;
constexpr quint32 kCocoaCapsLockFlag = 1u << 16;
constexpr quint32 kCocoaShiftFlag = 1u << 17;
constexpr quint32 kCocoaControlFlag = 1u << 18;
constexpr quint32 kCocoaOptionFlag = 1u << 19;
constexpr quint32 kCocoaCommandFlag = 1u << 20;

struct CfReleaser {
    void operator()(CFTypeRef ref) const noexcept {
        if (ref != nullptr) {
            CFRelease(ref);
        }
    }
};

using ScopedCfRef = std::unique_ptr<const void, CfReleaser>;

[[nodiscard]] bool isAsciiCapable(TISInputSourceRef source) noexcept {
    if (source == nullptr) {
        return false;
    }
    const auto* value = static_cast<CFBooleanRef>(
        TISGetInputSourceProperty(source, kTISPropertyInputSourceIsASCIICapable));
    return value != nullptr && CFBooleanGetValue(value);
}

[[nodiscard]] UInt32 carbonModifierState(quint32 native_modifiers) noexcept {
    UInt32 carbon_flags = 0;
    if ((native_modifiers & kCocoaShiftFlag) != 0) {
        carbon_flags |= shiftKey;
    }
    if ((native_modifiers & kCocoaCapsLockFlag) != 0) {
        carbon_flags |= alphaLock;
    }
    if ((native_modifiers & kCocoaOptionFlag) != 0) {
        carbon_flags |= optionKey;
    }
    if ((native_modifiers & kCocoaControlFlag) != 0) {
        carbon_flags |= controlKey;
    }
    return (carbon_flags >> 8) & 0xFFu;
}

[[nodiscard]] bool containsControlCharacter(const QString& text) noexcept {
    return std::any_of(text.cbegin(), text.cend(), [](QChar character) {
        return character.category() == QChar::Other_Control;
    });
}

[[nodiscard]] QString translateWithLayoutSource(TISInputSourceRef layout_source,
                                                quint32 native_virtual_key,
                                                quint32 native_modifiers) {
    if (layout_source == nullptr || native_virtual_key > kMaxMacVirtualKeyCode) {
        return {};
    }
    const auto* layout_data = static_cast<CFDataRef>(
        TISGetInputSourceProperty(layout_source, kTISPropertyUnicodeKeyLayoutData));
    if (layout_data == nullptr) {
        return {};
    }
    const CFIndex byte_length = CFDataGetLength(layout_data);
    if (byte_length < static_cast<CFIndex>(sizeof(UCKeyboardLayout))) {
        return {};
    }
    const auto* keyboard_layout =
        reinterpret_cast<const UCKeyboardLayout*>(CFDataGetBytePtr(layout_data));
    if (keyboard_layout == nullptr) {
        return {};
    }

    UInt32 dead_key_state = 0;
    std::array<UniChar, 8> buffer{};
    UniCharCount actual_length = 0;
    // 禁用死键状态累积：数学结构输入中 ^ / ` / ´ 等符号应直接产出字符，不挂起组字状态。
    const OSStatus status = UCKeyTranslate(
        keyboard_layout, static_cast<UInt16>(native_virtual_key), kUCKeyActionDown,
        carbonModifierState(native_modifiers), LMGetKbdType(), kUCKeyTranslateNoDeadKeysMask,
        &dead_key_state, buffer.size(), &actual_length, buffer.data());
    if (status != noErr || actual_length == 0 || actual_length > buffer.size()) {
        return {};
    }

    const QString result = QString::fromUtf16(reinterpret_cast<const char16_t*>(buffer.data()),
                                              static_cast<qsizetype>(actual_length));
    if (result.isEmpty() || containsControlCharacter(result)) {
        return {};
    }
    return result;
}

} // namespace

QString latinTextForKey(quint32 native_virtual_key, quint32 native_modifiers) {
    if (QGuiApplication::platformName() != QStringLiteral("cocoa") ||
        native_virtual_key > kMaxMacVirtualKeyCode || (native_modifiers & kCocoaCommandFlag) != 0) {
        // Command 组合键不属于拉丁文本输入（例如 Cmd+Option+<key> 可能绕过 AltGr 判定）。
        return {};
    }
    const ScopedCfRef current_source(TISCopyCurrentKeyboardInputSource());
    auto* current = static_cast<TISInputSourceRef>(const_cast<void*>(current_source.get()));
    if (current == nullptr || isAsciiCapable(current)) {
        // 当前输入源本身已是 ASCII 兼容拉丁布局时，直接保留 Qt 的 event->text()，
        // 避免改变死键或布局自带的字符语义。
        return {};
    }

    // 优先使用当前输入法底层绑定的键盘布局；若不可用或不含 uchr，再退回系统最近使用的
    // ASCII 兼容布局。始终不回退到硬编码美式键位表。
    const ScopedCfRef layout_source(TISCopyCurrentKeyboardLayoutInputSource());
    auto* layout = static_cast<TISInputSourceRef>(const_cast<void*>(layout_source.get()));
    if (isAsciiCapable(layout)) {
        if (const QString translated =
                translateWithLayoutSource(layout, native_virtual_key, native_modifiers);
            !translated.isEmpty()) {
            return translated;
        }
    }

    const ScopedCfRef ascii_source(TISCopyCurrentASCIICapableKeyboardLayoutInputSource());
    auto* ascii_layout = static_cast<TISInputSourceRef>(const_cast<void*>(ascii_source.get()));
    return translateWithLayoutSource(ascii_layout, native_virtual_key, native_modifiers);
}

QString latinTextForMacLayoutId(const QString& input_source_id, quint32 native_virtual_key,
                                quint32 native_modifiers) {
    if (input_source_id.isEmpty() || native_virtual_key > kMaxMacVirtualKeyCode) {
        return {};
    }
    const ScopedCfRef target_id(CFStringCreateWithCharacters(
        kCFAllocatorDefault, reinterpret_cast<const UniChar*>(input_source_id.utf16()),
        input_source_id.size()));
    if (!target_id) {
        return {};
    }
    const void* keys[] = {kTISPropertyInputSourceID};
    const void* values[] = {target_id.get()};
    const ScopedCfRef filter(CFDictionaryCreate(kCFAllocatorDefault, keys, values, 1,
                                                &kCFTypeDictionaryKeyCallBacks,
                                                &kCFTypeDictionaryValueCallBacks));
    if (!filter) {
        return {};
    }
    const ScopedCfRef matches_ref(
        TISCreateInputSourceList(static_cast<CFDictionaryRef>(filter.get()), true));
    auto* matches = static_cast<CFArrayRef>(matches_ref.get());
    if (matches == nullptr || CFArrayGetCount(matches) == 0) {
        return {};
    }
    auto* source =
        static_cast<TISInputSourceRef>(const_cast<void*>(CFArrayGetValueAtIndex(matches, 0)));
    return translateWithLayoutSource(source, native_virtual_key, native_modifiers);
}

} // namespace caret
