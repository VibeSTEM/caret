// 根据文件完成事件和当前文档状态推进窗口关闭。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

pragma ComponentBehavior: Bound

import QtQml
import Caret.ViewModels

QtObject {
    id: root

    enum State {
        Ready,
        WaitingForFileOperation,
        Confirming,
        Saving,
        FlushingAutoSave,
        ChoosingPath,
        ResolvingConflict,
        SavedWaitingForActivity,
        Closing
    }

    required property bool fileBusy
    required property bool documentEdited
    required property bool mathSourceDraftPending
    required property bool autoSaveCanFlush

    property int state: WindowCloseFlow.Ready
    readonly property bool ready: state === WindowCloseFlow.Ready
    readonly property bool canShowSaveConflict: ready || state === WindowCloseFlow.ResolvingConflict

    signal confirmationRequested
    signal saveRequested
    signal closeRequested

    function requestClose(): bool {
        if (state === WindowCloseFlow.Closing)
            return true;
        if (!ready)
            return false;
        if (fileBusy) {
            state = WindowCloseFlow.WaitingForFileOperation;
            return false;
        }
        return decideCloseWhenIdle();
    }

    function decideCloseWhenIdle(): bool {
        if (mathSourceDraftPending) {
            confirm();
        } else if (documentEdited && autoSaveCanFlush) {
            state = WindowCloseFlow.FlushingAutoSave;
            saveRequested();
        } else if (documentEdited) {
            confirm();
        } else {
            state = WindowCloseFlow.Closing;
            return true;
        }
        return false;
    }

    function confirm() {
        state = WindowCloseFlow.Confirming;
        confirmationRequested();
    }

    function confirmationDismissed() {
        if (state === WindowCloseFlow.Confirming)
            state = WindowCloseFlow.Ready;
    }

    function saveForClose() {
        state = WindowCloseFlow.Saving;
        saveRequested();
    }

    function discardAccepted() {
        state = WindowCloseFlow.Closing;
    }

    function choosePath() {
        if (state === WindowCloseFlow.Saving || state === WindowCloseFlow.FlushingAutoSave || state === WindowCloseFlow.ResolvingConflict)
            state = WindowCloseFlow.ChoosingPath;
    }

    function rejectPath() {
        if (state === WindowCloseFlow.ChoosingPath)
            state = WindowCloseFlow.Ready;
    }

    function acceptPath() {
        if (state === WindowCloseFlow.ChoosingPath)
            state = WindowCloseFlow.Saving;
    }

    function replaceConflict() {
        if (state === WindowCloseFlow.ResolvingConflict)
            state = WindowCloseFlow.Saving;
    }

    function cancelConflict() {
        if (state === WindowCloseFlow.ResolvingConflict)
            confirm();
    }

    function saveRequestRejected() {
        if (state === WindowCloseFlow.Saving)
            state = WindowCloseFlow.Ready;
        else if (state === WindowCloseFlow.FlushingAutoSave)
            confirm();
    }

    // 返回 true 时，关闭流程已用确认框处理 flush 失败。
    function fileOperationFinished(operation: int, succeeded: bool, conflict: bool): bool {
        if (operation === LayoutViewModel.FileSave && state === WindowCloseFlow.FlushingAutoSave) {
            if (!succeeded) {
                confirm();
                return true;
            }
            state = WindowCloseFlow.SavedWaitingForActivity;
        } else if (operation === LayoutViewModel.FileSave && state === WindowCloseFlow.Saving) {
            state = succeeded ? WindowCloseFlow.SavedWaitingForActivity : (conflict ? WindowCloseFlow.ResolvingConflict : WindowCloseFlow.Ready);
        } else if (!succeeded && state === WindowCloseFlow.WaitingForFileOperation && (operation === LayoutViewModel.FileOpen || operation === LayoutViewModel.FileSave || operation === LayoutViewModel.FileAutoSave)) {
            state = WindowCloseFlow.Ready;
        }
        return false;
    }

    function fileActivitySuperseded(operation: int) {
        // 旧会话的保存回报不能关闭取代它的窗口文档。
        if ((operation === LayoutViewModel.FileSave || operation === LayoutViewModel.FileAutoSave) && (state === WindowCloseFlow.WaitingForFileOperation || state === WindowCloseFlow.Saving || state === WindowCloseFlow.FlushingAutoSave || state === WindowCloseFlow.SavedWaitingForActivity)) {
            state = WindowCloseFlow.Ready;
            return;
        }
        advanceWhenIdle();
    }

    function advanceWhenIdle() {
        if (fileBusy)
            return;
        if (state === WindowCloseFlow.WaitingForFileOperation) {
            // 首次关窗因文件活动延后，空闲后沿用同一套保存与确认规则。
            if (decideCloseWhenIdle())
                closeRequested();
            return;
        }
        if (state !== WindowCloseFlow.SavedWaitingForActivity)
            return;
        if (documentEdited || mathSourceDraftPending) {
            confirm();
        } else {
            state = WindowCloseFlow.Closing;
            closeRequested();
        }
    }
}
