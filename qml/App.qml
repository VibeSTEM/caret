// 文档窗口外壳。页面、字数和语言是占位，设置齿轮打开已有的设置对话框。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

pragma ComponentBehavior: Bound

import QtQuick
import Caret.Adapters
import QtQuick.Layouts
import QtQuick.Dialogs
import Caret.Shell
import Caret.ViewModels

Window {
    id: rootWindow

    enum StartupDialog {
        NoStartupDialog,
        ShowStartupRecovery,
        ChooseStartupSavePath
    }

    objectName: "caretWindow"
    visible: true
    width: PreferencesViewModel.windowWidth
    height: PreferencesViewModel.windowHeight
    minimumWidth: PreferencesViewModel.minimumWindowWidth
    minimumHeight: PreferencesViewModel.minimumWindowHeight
    // Linux XCB 会把空标题换成应用名。零宽字符保留窗口按钮，同时不显示文字。
    title: Qt.platform.os === "linux" ? "\u200B" : ""
    color: Theme.colorChrome
    // Windows 隐藏系统标题但保留原生按钮。Linux 显式保留空标题和系统按钮提示。
    flags: Qt.Window | Qt.ExpandedClientAreaHint | Qt.NoTitleBarBackgroundHint | (Qt.platform.os === "windows" ? Qt.CustomizeWindowHint | Qt.WindowMinimizeButtonHint | Qt.WindowMaximizeButtonHint | Qt.WindowCloseButtonHint : Qt.platform.os === "linux" ? Qt.CustomizeWindowHint | Qt.WindowTitleHint | Qt.WindowMinimizeButtonHint | Qt.WindowMaximizeButtonHint | Qt.WindowCloseButtonHint : 0)

    readonly property string documentBaseName: LayoutViewModel.documentPath.length === 0 ? qsTranslate("WindowTitleBar", "Untitled") : LayoutViewModel.documentFileName
    readonly property string documentStatusLabel: LayoutViewModel.documentSaveStatus === "saving" ? qsTranslate("WindowTitleBar", "Saving") : LayoutViewModel.documentSaveStatus === "edited" ? qsTranslate("WindowTitleBar", "Edited") : qsTranslate("WindowTitleBar", "Saved")
    readonly property string documentName: documentBaseName + " — " + documentStatusLabel
    property url suggestedSaveFileUrl: ""
    property url suggestedRecoveryExportUrl: ""
    property string pendingRecoveryExportId: ""
    property bool pendingAutoSaveEnable: false
    property bool pendingRecoveryScan: false
    property bool startupWindowReady: false
    property int pendingStartupDialog: App.NoStartupDialog

    onClosing: close => {
        close.accepted = closeFlow.requestClose();
    }

    WindowCloseFlow {
        id: closeFlow

        fileBusy: LayoutViewModel.documentFileBusy
        documentEdited: LayoutViewModel.documentEdited
        mathSourceDraftPending: LayoutViewModel.documentMathSourceDraftPending
        autoSaveCanFlush: PreferencesViewModel.autoSaveEnabled && LayoutViewModel.documentPath.length > 0

        onReadyChanged: {
            if (closeFlow.ready && rootWindow.pendingStartupDialog !== App.NoStartupDialog)
                Qt.callLater(rootWindow.showPendingStartupDialog);
        }
        onConfirmationRequested: closeConfirmation.open()
        onSaveRequested: Qt.callLater(rootWindow.saveDocument)
        onCloseRequested: rootWindow.close()
    }

    Component.onCompleted: {
        WindowChromeMetrics.observeWindow(rootWindow);
        pendingRecoveryScan = true;
        const recovery = LayoutViewModel.refreshRecoveryEntries();
        if (!recovery.valid) {
            pendingRecoveryScan = false;
            console.warn("Recovery scan skipped:", recovery.error);
            Qt.callLater(rootWindow.requestStartupAutoSavePath);
        }
    }

    Connections {
        target: rootWindow
        enabled: !rootWindow.startupWindowReady

        // Qt 6.12 在曝光前打开另存为弹窗会遗留 QWindowExposedObserver。
        function onAfterAnimating() {
            rootWindow.startupWindowReady = true;
            if (rootWindow.pendingStartupDialog !== App.NoStartupDialog)
                Qt.callLater(rootWindow.showPendingStartupDialog);
        }
    }

    Item {
        id: root
        anchors.fill: parent

        ColumnLayout {
            anchors.fill: parent
            spacing: 0

            WindowTitleBar {
                Layout.fillWidth: true
                Layout.minimumHeight: Theme.titlebarHeight
                Layout.preferredHeight: Theme.titlebarHeight
                Layout.maximumHeight: Theme.titlebarHeight
                window: rootWindow
                saveEnabled: closeFlow.ready
                autoSaveControlEnabled: closeFlow.ready
                leftInset: WindowChromeMetrics.leadingSystemControlsInset
                rightInset: WindowChromeMetrics.trailingSystemControlsInset
                onSettingsRequested: settingsController.open()
                onOpenRequested: openDialog.open()
                documentName: rootWindow.documentName
                onSaveRequested: {
                    if (closeFlow.ready)
                        rootWindow.saveDocument();
                }
                onAutoSaveRequested: enabled => rootWindow.requestAutoSave(enabled)
                onUndoRequested: LayoutViewModel.undo()
                onRedoRequested: LayoutViewModel.redo()
            }

            WindowCommandBar {
                Layout.fillWidth: true
                Layout.minimumHeight: Theme.menubarHeight
                Layout.preferredHeight: Theme.menubarHeight
                Layout.maximumHeight: Theme.menubarHeight
            }

            PageSurface {
                id: pageSurface
                Layout.fillWidth: true
                Layout.fillHeight: true
                enabled: !LayoutViewModel.documentOpening
            }

            WindowStatusBar {
                id: windowStatusBar
                Layout.fillWidth: true
                Layout.minimumHeight: Theme.statusbarHeight
                Layout.preferredHeight: Theme.statusbarHeight
                Layout.maximumHeight: Theme.statusbarHeight
                onZoomEdited: value => pageSurface.setZoomAtViewportCenter(value)
            }
        }
    }

    SettingsDialogController {
        id: settingsController
        preferences: PreferencesViewModel
        settings: SettingsViewModel
        onOpened: settingsDialog.open()
        onClosed: settingsDialog.close()
    }

    SettingsDialog {
        id: settingsDialog
        objectName: "settingsDialog"
        ownerWindow: rootWindow
        controller: settingsController
        pages: [
            {
                routeId: "preferences",
                title: qsTranslate("SettingsDialog", "Preferences"),
                iconName: "settings",
                pageComponent: preferencesSettingsPage
            },
            {
                routeId: "theme",
                title: qsTranslate("SettingsDialog", "Theme"),
                iconName: "settings",
                pageComponent: themeSettingsPage
            },
            {
                routeId: "language",
                title: qsTranslate("SettingsDialog", "Language"),
                iconName: "settings",
                pageComponent: languageSettingsPage
            }
        ]
    }

    Component {
        id: preferencesSettingsPage

        PreferencesSettingsPage {
            caretBlinkEnabled: settingsController.draftCaretBlinkEnabled
            commandSuggestionsEnabled: settingsController.draftCommandSuggestionsEnabled
            errorText: settingsController.error.length > 0 ? LayoutViewModel.documentOperationMessage(settingsController.error) : ""
            enabled: !settingsController.busy
            onCaretBlinkEnabledEdited: enabled => settingsController.editCaretBlinkEnabled(enabled)
            onCommandSuggestionsEnabledEdited: enabled => settingsController.editCommandSuggestionsEnabled(enabled)
        }
    }

    Component {
        id: themeSettingsPage

        ThemeSettingsPage {
            availableThemes: SettingsViewModel.availableThemes
            selectedTheme: settingsController.draftThemeId
            errorText: settingsController.error.length > 0 ? LayoutViewModel.documentOperationMessage(settingsController.error) : ""
            enabled: !settingsController.busy
            onThemeSelected: themeId => settingsController.editThemeId(themeId)
        }
    }

    Component {
        id: languageSettingsPage

        LanguageSettingsPage {
            availableLanguages: SettingsViewModel.availableLanguages
            selectedLanguage: settingsController.draftLanguage
            errorText: settingsController.error.length > 0 ? LayoutViewModel.documentOperationMessage(settingsController.error) : ""
            enabled: !settingsController.busy
            onLanguageSelected: locale => settingsController.editLanguage(locale)
        }
    }

    FileDialog {
        id: openDialog
        objectName: "openDocumentDialog"
        title: qsTr("Open document")
        fileMode: FileDialog.OpenFile
        nameFilters: [qsTr("Caret documents (*.cdoc)")]
        acceptLabel: qsTr("Open")
        onAccepted: {
            const result = LayoutViewModel.openDocument(DocumentPathAdapter.localFilePath(selectedFile));
            if (!result.valid)
                documentOperationError.showError(result.error);
        }
    }

    FileDialog {
        id: recoveryExportDialog
        objectName: "recoveryExportDialog"
        title: qsTr("Save external backup copy")
        fileMode: FileDialog.SaveFile
        nameFilters: [qsTr("All files (*)")]
        selectedFile: rootWindow.suggestedRecoveryExportUrl
        acceptLabel: qsTr("Save copy")
        onAccepted: {
            const id = rootWindow.pendingRecoveryExportId;
            rootWindow.pendingRecoveryExportId = "";
            const result = LayoutViewModel.exportRecovery(id, DocumentPathAdapter.localFilePath(selectedFile));
            if (!result.valid)
                documentOperationError.showError(result.error);
        }
        onRejected: rootWindow.pendingRecoveryExportId = ""
    }

    FileDialog {
        id: saveDialog
        objectName: "saveDocumentDialog"
        title: qsTr("Save document as")
        fileMode: FileDialog.SaveFile
        nameFilters: [qsTr("Caret documents (*.cdoc)")]
        defaultSuffix: "cdoc"
        selectedFile: rootWindow.suggestedSaveFileUrl
        acceptLabel: qsTr("Save")
        onAccepted: {
            closeFlow.acceptPath();
            rootWindow.handleSaveRequest(LayoutViewModel.saveDocument(DocumentPathAdapter.localFilePath(selectedFile)));
        }
        onRejected: {
            closeFlow.rejectPath();
            if (rootWindow.pendingAutoSaveEnable)
                rootWindow.cancelAutoSaveEnable();
        }
    }

    UnsavedChangesDialog {
        id: closeConfirmation
        ownerWindow: rootWindow
        mathSourceDraftPending: LayoutViewModel.documentMathSourceDraftPending
        onSaveRequested: closeFlow.saveForClose()
        onDiscardRequested: {
            const result = LayoutViewModel.discardCurrentRecovery();
            if (!result.valid) {
                documentOperationError.showError(result.error);
                return;
            }
            closeFlow.discardAccepted();
            Qt.callLater(rootWindow.close);
        }
    }

    Connections {
        target: closeConfirmation

        function onVisibleChanged() {
            if (!closeConfirmation.visible)
                closeFlow.confirmationDismissed();
        }
    }

    SaveConflictDialog {
        id: saveConflictDialog
        ownerWindow: rootWindow
        conflictedFileName: LayoutViewModel.documentFileName
        replaceAllowed: LayoutViewModel.saveConflictCanReplace
        onSaveCopyRequested: rootWindow.requestSaveCopy()
        onReplaceRequested: {
            closeFlow.replaceConflict();
            rootWindow.handleSaveRequest(LayoutViewModel.replaceExternalVersion());
        }
        onCancelRequested: closeFlow.cancelConflict()
    }

    RecoveryDialog {
        id: recoveryDialog
        entries: LayoutViewModel.recoveryEntries
        busy: LayoutViewModel.documentFileBusy
        onRestoreRequested: id => {
            const result = LayoutViewModel.restoreRecovery(id);
            if (!result.valid)
                documentOperationError.showError(result.error);
        }
        onDiscardRequested: id => {
            const result = LayoutViewModel.discardRecovery(id);
            if (!result.valid) {
                documentOperationError.showError(result.error);
                return;
            }
            if (LayoutViewModel.recoveryEntries.length === 0) {
                recoveryDialog.close();
                rootWindow.requestStartupAutoSavePath();
            }
        }
        onExportRequested: id => rootWindow.requestRecoveryExport(id)
        onDismissRequested: rootWindow.requestStartupAutoSavePath()
    }

    MessageDialog {
        id: documentOperationError
        objectName: "documentOperationError"
        title: qsTr("Document operation failed")
        buttons: MessageDialog.Ok
        property string operationError: ""
        text: operationError

        function showError(error) {
            operationError = LayoutViewModel.documentOperationMessage(error || "");
            open();
        }
    }

    Connections {
        target: LayoutViewModel

        function onDocumentFileActivityFinished(operation) {
            closeFlow.fileActivitySuperseded(operation);
        }

        function onDocumentFileOperationFinished(succeeded, error, conflict, recoveryWriteFailed, recoveryError, operation) {
            const handled = closeFlow.fileOperationFinished(operation, succeeded, conflict);
            if (operation === LayoutViewModel.RecoveryScan && rootWindow.pendingRecoveryScan) {
                rootWindow.pendingRecoveryScan = false;
                if (!succeeded)
                    console.warn("Recovery scan failed:", error);
                if (succeeded && LayoutViewModel.recoveryEntries.length > 0)
                    rootWindow.queueStartupDialog(App.ShowStartupRecovery);
                else
                    rootWindow.requestStartupAutoSavePath();
            } else if (operation === LayoutViewModel.RecoveryRestore && succeeded) {
                recoveryDialog.close();
                rootWindow.requestStartupAutoSavePath();
            } else if (!succeeded) {
                if (operation === LayoutViewModel.FileSave && rootWindow.pendingAutoSaveEnable)
                    rootWindow.cancelAutoSaveEnable();
                if (!handled) {
                    if (conflict && closeFlow.canShowSaveConflict) {
                        saveConflictDialog.recoveryWriteFailed = recoveryWriteFailed;
                        saveConflictDialog.recoveryErrorDetail = recoveryError.length > 0 ? LayoutViewModel.documentOperationMessage(recoveryError) : "";
                        saveConflictDialog.open();
                    } else {
                        documentOperationError.showError(error.length > 0 ? error : recoveryError);
                    }
                }
            } else if (operation === LayoutViewModel.FileOpen || operation === LayoutViewModel.FileSave) {
                if (rootWindow.pendingAutoSaveEnable && operation === LayoutViewModel.FileSave && LayoutViewModel.documentPath.length > 0)
                    rootWindow.commitAutoSaveEnable();
                else if (PreferencesViewModel.autoSaveEnabled && LayoutViewModel.documentPath.length > 0)
                    LayoutViewModel.setAutoSaveEnabled(true);
            }
            closeFlow.advanceWhenIdle();
        }
    }

    Shortcut {
        sequences: [StandardKey.Open]
        enabled: !LayoutViewModel.documentEdited && !LayoutViewModel.documentFileBusy
        onActivated: openDialog.open()
    }

    Shortcut {
        sequences: [StandardKey.Save]
        enabled: closeFlow.ready
        onActivated: rootWindow.saveDocument()
    }

    Shortcut {
        sequences: [StandardKey.SaveAs]
        enabled: closeFlow.ready
        onActivated: rootWindow.requestSaveAs()
    }

    Shortcut {
        sequences: [StandardKey.Undo]
        enabled: pageSurface.canvasHasActiveFocus && LayoutViewModel.canUndo
        onActivated: LayoutViewModel.handleEditorKey("mod-z")
    }

    Shortcut {
        sequences: [StandardKey.Redo]
        enabled: pageSurface.canvasHasActiveFocus && LayoutViewModel.canRedo
        onActivated: LayoutViewModel.handleEditorKey("mod-shift-z")
    }

    Shortcut {
        sequences: [StandardKey.ZoomIn, "Ctrl+="]
        onActivated: windowStatusBar.zoomIn()
    }

    Shortcut {
        sequences: [StandardKey.ZoomOut]
        onActivated: windowStatusBar.zoomOut()
    }

    function saveDocument() {
        handleSaveRequest(LayoutViewModel.saveDocument(""));
    }

    function handleSaveRequest(result: var) {
        if (result.needsSaveAs) {
            requestSaveAs();
        } else if (!result.valid) {
            closeFlow.saveRequestRejected();
            if (pendingAutoSaveEnable)
                cancelAutoSaveEnable();
            documentOperationError.showError(result.error);
        }
    }

    function requestAutoSave(enabled) {
        if (!closeFlow.ready)
            return;
        if (!enabled) {
            pendingAutoSaveEnable = false;
            if (!PreferencesViewModel.setAutoSaveEnabled(false)) {
                documentOperationError.showError(PreferencesViewModel.error);
            } else {
                LayoutViewModel.setAutoSaveEnabled(false);
            }
            return;
        }
        if (LayoutViewModel.documentPath.length > 0) {
            if (PreferencesViewModel.setAutoSaveEnabled(true))
                LayoutViewModel.setAutoSaveEnabled(true);
            else {
                LayoutViewModel.setAutoSaveEnabled(false);
                documentOperationError.showError(PreferencesViewModel.error);
            }
            return;
        }
        pendingAutoSaveEnable = true;
        requestSaveAs();
    }

    function requestStartupAutoSavePath() {
        if (PreferencesViewModel.autoSaveEnabled)
            queueStartupDialog(App.ChooseStartupSavePath);
    }

    function queueStartupDialog(dialog) {
        pendingStartupDialog = dialog;
        Qt.callLater(rootWindow.showPendingStartupDialog);
    }

    function showPendingStartupDialog() {
        if (pendingStartupDialog === App.NoStartupDialog || !startupWindowReady || !closeFlow.ready)
            return;
        const dialog = pendingStartupDialog;
        pendingStartupDialog = App.NoStartupDialog;
        if (dialog === App.ShowStartupRecovery && LayoutViewModel.recoveryEntries.length > 0) {
            recoveryDialog.open();
            return;
        }
        if (!PreferencesViewModel.autoSaveEnabled || LayoutViewModel.documentPath.length > 0 || pendingAutoSaveEnable)
            return;
        pendingAutoSaveEnable = true;
        requestSaveAs();
    }

    function commitAutoSaveEnable() {
        pendingAutoSaveEnable = false;
        if (PreferencesViewModel.setAutoSaveEnabled(true))
            LayoutViewModel.setAutoSaveEnabled(true);
        else {
            LayoutViewModel.setAutoSaveEnabled(false);
            documentOperationError.showError(PreferencesViewModel.error);
        }
    }

    function cancelAutoSaveEnable() {
        pendingAutoSaveEnable = false;
        LayoutViewModel.setAutoSaveEnabled(false);
        if (PreferencesViewModel.autoSaveEnabled && !PreferencesViewModel.setAutoSaveEnabled(false))
            documentOperationError.showError(PreferencesViewModel.error);
    }

    function requestSaveAs() {
        closeFlow.choosePath();
        suggestedSaveFileUrl = LayoutViewModel.documentPath.length > 0 ? DocumentPathAdapter.localFileUrl(LayoutViewModel.documentPath) : DocumentPathAdapter.defaultSaveFileUrl();
        if (suggestedSaveFileUrl.toString().length === 0) {
            closeFlow.rejectPath();
            if (pendingAutoSaveEnable)
                cancelAutoSaveEnable();
            documentOperationError.showError("document.folder_unavailable");
            return;
        }
        saveDialog.open();
    }

    function requestSaveCopy() {
        closeFlow.choosePath();
        suggestedSaveFileUrl = DocumentPathAdapter.defaultSaveFileUrl();
        if (suggestedSaveFileUrl.toString().length === 0) {
            closeFlow.rejectPath();
            documentOperationError.showError("document.folder_unavailable");
            return;
        }
        saveDialog.open();
    }

    function requestRecoveryExport(id) {
        const entry = LayoutViewModel.recoveryEntries.find(item => item.id === id);
        if (!entry)
            return;
        suggestedRecoveryExportUrl = DocumentPathAdapter.recoveryExportFileUrl(String(entry.originalPath));
        if (suggestedRecoveryExportUrl.toString().length === 0) {
            documentOperationError.showError("document.folder_unavailable");
            return;
        }
        pendingRecoveryExportId = id;
        recoveryExportDialog.open();
    }
}
