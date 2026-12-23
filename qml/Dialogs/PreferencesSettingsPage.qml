// Settings 窗口中的 Rust 用户偏好草稿。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import QtQuick.Controls

Item {
    id: page

    objectName: "preferencesSettingsPage"
    property bool caretBlinkEnabled: true
    property bool commandSuggestionsEnabled: true
    property double layoutThreads: 0
    property double savedLayoutThreads: 0
    property double maxLayoutThreads: 1
    property double autoLayoutThreads: 1
    property string layoutCpuProfile: "generic"
    property bool threadSelectionInvalid: false
    readonly property bool hasLegacyThreadCount: layoutThreads > maxLayoutThreads
    function layoutThreadLabel(value) {
        if (value === 0)
            return qsTranslate("PreferencesSettingsPage", "Automatic");
        if (value > maxLayoutThreads) {
            if (value === savedLayoutThreads)
                return qsTranslate("PreferencesSettingsPage", "Saved %1 (effective %2)").arg(value).arg(maxLayoutThreads);
            return qsTranslate("PreferencesSettingsPage", "Not saved: %1 exceeds the maximum %2").arg(value).arg(maxLayoutThreads);
        }
        return String(value);
    }
    function layoutPlatformName(profile) {
        if (profile === "apple_silicon")
            return "Apple Silicon";
        if (profile === "amd")
            return "AMD";
        if (profile === "intel")
            return "Intel";
        return qsTranslate("PreferencesSettingsPage", "Other");
    }
    property string errorText: ""

    signal caretBlinkEnabledEdited(bool enabled)
    signal commandSuggestionsEnabledEdited(bool enabled)
    signal layoutThreadsEdited(double threads)

    ColumnLayout {
        anchors.fill: parent
        spacing: Theme.spacingMedium

        ThemedLabel {
            Layout.fillWidth: true
            text: qsTranslate("PreferencesSettingsPage", "Control editing behavior and other user preferences.")
            textColor: Theme.colorTextMuted
            textSize: Theme.fontBody
            wrapMode: Text.WordWrap
        }

        ThemedSwitch {
            objectName: "caretBlinkPreference"
            text: qsTranslate("PreferencesSettingsPage", "Blink the insertion point")
            checked: page.caretBlinkEnabled
            onToggled: page.caretBlinkEnabledEdited(checked)
        }

        ThemedSwitch {
            objectName: "commandSuggestionsPreference"
            text: qsTranslate("PreferencesSettingsPage", "Show command suggestions")
            checked: page.commandSuggestionsEnabled
            onToggled: page.commandSuggestionsEnabledEdited(checked)
        }

        RowLayout {
            Layout.fillWidth: true
            spacing: Theme.spacingMedium
            ThemedLabel {
                text: qsTranslate("PreferencesSettingsPage", "Layout threads")
                textSize: Theme.fontBody
            }
            ThemedComboBox {
                id: threadPicker
                objectName: "layoutThreadsPreference"
                Layout.fillWidth: true
                model: page.maxLayoutThreads + 1 + (page.hasLegacyThreadCount ? 1 : 0)
                currentIndex: page.hasLegacyThreadCount ? page.maxLayoutThreads + 1 : page.layoutThreads
                displayText: page.layoutThreadLabel(page.layoutThreads)
                Accessible.name: qsTranslate("PreferencesSettingsPage", "Layout threads")
                delegate: ItemDelegate {
                    required property int index
                    width: threadPicker.width
                    text: page.layoutThreadLabel(index <= page.maxLayoutThreads ? index : page.layoutThreads)
                    enabled: index <= page.maxLayoutThreads
                    highlighted: threadPicker.highlightedIndex === index
                }
                onActivated: index => {
                    if (index <= page.maxLayoutThreads)
                        page.layoutThreadsEdited(index);
                }
            }
        }

        ThemedLabel {
            objectName: "layoutThreadsSelectionError"
            Layout.fillWidth: true
            visible: page.threadSelectionInvalid
            text: qsTranslate("PreferencesSettingsPage", "Choose automatic or a thread count from 1 to %1.").arg(page.maxLayoutThreads)
            textColor: Theme.colorError
            textSize: Theme.fontSmall
            wrapMode: Text.WordWrap
        }

        ThemedLabel {
            objectName: "layoutThreadsPlatformInfo"
            Layout.fillWidth: true
            text: qsTranslate("PreferencesSettingsPage", "Platform: %1").arg(page.layoutPlatformName(page.layoutCpuProfile)) + "\n" + qsTranslate("PreferencesSettingsPage", "Automatic: %1 threads (at most %2). The maximum is CPU threads available to this process minus 1, at least 1.").arg(page.autoLayoutThreads).arg(page.maxLayoutThreads)
            textColor: Theme.colorTextMuted
            textSize: Theme.fontSmall
            wrapMode: Text.WordWrap
        }

        ThemedLabel {
            objectName: "preferencesSettingsError"
            Layout.fillWidth: true
            visible: page.errorText.length > 0
            text: page.errorText
            textColor: Theme.colorError
            textSize: Theme.fontSmall
            wrapMode: Text.WordWrap
        }

        Item {
            Layout.fillHeight: true
        }
    }
}
