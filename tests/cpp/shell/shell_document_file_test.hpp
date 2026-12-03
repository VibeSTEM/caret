// ShellDocumentFileTest 负责对应 Shell 测试领域的可观察行为。
#pragma once

#include "shell_test_support.hpp"

class ShellDocumentFileTest final : public ShellTestBase {
    Q_OBJECT

  private slots:
#ifdef CARET_ENABLE_APP
    void documentFileFlowPreservesSaveStateAndReopens();
    void largeDocumentPublishesItsFirstPagesBeforeTheRest();
    void implicitSaveFollowsTheQueuedSaveAsTarget();
    void saveConflictCannotReplaceAPreviousDocumentAfterSaveAs();
    void confirmedConflictReplacementWritesCurrentDocument();
    void documentHistoryUndoRedoTracksRustSession();
    void manualSaveConflictCanSaveACopyWithoutReplacingTheExternalFile();
    void manualSaveConflictReplaceBacksUpExternalBytesBeforeWriting();
    void manualSaveConflictReplaceBackupFailureKeepsExternalAndLocalEdits();
    void manualSaveConflictCancelKeepsExternalFileAndLocalEdits();
    void manualSaveConflictWithoutRecoveryBackupForbidsReplace();
#endif
};
