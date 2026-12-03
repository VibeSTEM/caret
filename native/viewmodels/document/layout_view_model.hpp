// 把 Rust 生成的只读页面快照转换为 QML 可绑定的值。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

#pragma once

#include <QByteArray>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QObject>
#include <QString>
#include <QThreadPool>
#include <QTimer>
#include <QVariantList>
#include <QVariantMap>
#include <QtCore/qtypes.h>
#include <QtQml/qqmlregistration.h>
#include <cstdint>
#include <memory>
#include <optional>

namespace caret {

#ifdef CARET_ENABLE_APP
namespace ffi {
enum class AutoSavePreferenceIntent : std::uint8_t;
struct AutoSavePreferenceResult;
} // namespace ffi
#endif

namespace layout_snapshot {
struct ParsedLayoutSnapshot;
}

namespace layout_view_model_support {
struct DocumentWriteBatch;
}

struct DocumentOpenTicketOwner;

struct DocumentOpenTaskResult final {
    qulonglong ticket = 0;
    bool layout_pending = false;
    std::shared_ptr<DocumentOpenTicketOwner> ticket_owner;
    std::shared_ptr<layout_snapshot::ParsedLayoutSnapshot> snapshot;
    QString error;
};

/// 在创建 QML 引擎前安装 Rust 返回的页面快照 JSON。
bool install_layout_snapshot(const QString& snapshot_json);

class LayoutViewModel final : public QObject {
    Q_OBJECT
    QML_ELEMENT
    QML_SINGLETON
    Q_PROPERTY(QVariantList pageSizesPt READ pageSizesPt NOTIFY layoutChanged)
    Q_PROPERTY(QVariantList pageGlyphRevisions READ pageGlyphRevisions NOTIFY layoutChanged)
    Q_PROPERTY(QVariantList pageLayouts READ pageLayouts NOTIFY layoutChanged)
    Q_PROPERTY(QVariantMap pageMarginsPt READ pageMarginsPt NOTIFY layoutChanged)
    Q_PROPERTY(QVariantMap mathFontDiagnostic READ mathFontDiagnostic NOTIFY layoutChanged)
    Q_PROPERTY(QVariantList textDiagnostics READ textDiagnostics NOTIFY layoutChanged)
    Q_PROPERTY(QVariantList selectionRects READ selectionRects NOTIFY interactionChanged)
    Q_PROPERTY(QVariantList compositionRects READ compositionRects NOTIFY layoutChanged)
    Q_PROPERTY(QVariantList paragraphLayouts READ paragraphLayouts NOTIFY layoutChanged)
    Q_PROPERTY(QVariantMap inputMethodContext READ inputMethodContext NOTIFY interactionChanged)
    Q_PROPERTY(QVariantMap commandLine READ commandLine NOTIFY interactionChanged)
    Q_PROPERTY(QVariantList currentStructure READ currentStructure NOTIFY interactionChanged)
    Q_PROPERTY(QVariantList blockHighlightRects READ blockHighlightRects NOTIFY interactionChanged)
    Q_PROPERTY(QVariantList tableGuidelines READ tableGuidelines NOTIFY interactionChanged)
    Q_PROPERTY(
        QVariantList inlineHighlightRects READ inlineHighlightRects NOTIFY interactionChanged)
    Q_PROPERTY(QString documentGeneration READ documentGeneration NOTIFY layoutChanged)
    Q_PROPERTY(QString fontGeneration READ fontGeneration NOTIFY layoutChanged)
    Q_PROPERTY(QString sessionId READ sessionId NOTIFY layoutChanged)
    Q_PROPERTY(qulonglong layoutRevision READ layoutRevision NOTIFY layoutChanged)
    Q_PROPERTY(QString error READ error CONSTANT)
    Q_PROPERTY(QString documentPath READ documentPath NOTIFY documentFileChanged)
    Q_PROPERTY(QString documentFileName READ documentFileName NOTIFY documentFileChanged)
    Q_PROPERTY(bool documentEdited READ documentEdited NOTIFY documentFileChanged)
    Q_PROPERTY(bool documentMathSourceDraftPending READ documentMathSourceDraftPending NOTIFY
                   documentFileChanged)
    Q_PROPERTY(bool documentFileBusy READ documentFileBusy NOTIFY documentFileChanged)
    Q_PROPERTY(bool autoSaveCanFlush READ autoSaveCanFlush NOTIFY autoSaveCanFlushChanged)
    Q_PROPERTY(bool documentOpening READ documentOpening NOTIFY documentFileChanged)
    Q_PROPERTY(QString documentSaveStatus READ documentSaveStatus NOTIFY documentFileChanged)
    Q_PROPERTY(bool saveConflictCanReplace READ saveConflictCanReplace NOTIFY documentFileChanged)
    Q_PROPERTY(QVariantList recoveryEntries READ recoveryEntries NOTIFY documentFileChanged)
    Q_PROPERTY(bool recoveryOperationBusy READ recoveryOperationBusy NOTIFY documentFileChanged)
    Q_PROPERTY(bool canUndo READ canUndo NOTIFY documentFileChanged)
    Q_PROPERTY(bool canRedo READ canRedo NOTIFY documentFileChanged)
    Q_PROPERTY(QVariantMap caretGeometry READ caretGeometry NOTIFY caretGeometryChanged)

  public:
    enum FileOperation : quint8 {
        FileOpen,
        FileSave,
        FileAutoSave,
        RecoveryScan,
        RecoveryRestore,
        RecoveryExport,
        RecoveryUpdate,
    };
    Q_ENUM(FileOperation)

    explicit LayoutViewModel(QObject* parent = nullptr);

    [[nodiscard]] const QVariantList& pageSizesPt() const { return m_page_sizes_pt; }
    [[nodiscard]] const QVariantList& pageGlyphRevisions() const { return m_page_glyph_revisions; }
    [[nodiscard]] QVariantList pageLayouts() const { return m_page_layouts.toVariantList(); }
    [[nodiscard]] const QVariantMap& pageMarginsPt() const { return m_page_margins_pt; }
    [[nodiscard]] const QVariantMap& mathFontDiagnostic() const { return m_math_font_diagnostic; }
    [[nodiscard]] const QVariantList& textDiagnostics() const { return m_text_diagnostics; }
    [[nodiscard]] const QVariantList& selectionRects() const { return m_selection_rects; }
    [[nodiscard]] const QVariantList& compositionRects() const { return m_composition_rects; }
    [[nodiscard]] QVariantList paragraphLayouts() const {
        return m_paragraph_layouts.toVariantList();
    }
    [[nodiscard]] const QVariantMap& inputMethodContext() const { return m_input_method_context; }
    [[nodiscard]] const QVariantMap& commandLine() const { return m_command_line; }
    [[nodiscard]] const QVariantList& currentStructure() const { return m_current_structure; }
    [[nodiscard]] QVariantList blockHighlightRects() const {
        QVariantList rectangles = m_block_environment_highlight_rects;
        rectangles.append(m_math_block_highlight_rects);
        return rectangles;
    }
    [[nodiscard]] const QVariantList& tableGuidelines() const { return m_table_guidelines; }
    [[nodiscard]] QVariantList inlineHighlightRects() const {
        QVariantList rectangles = m_inline_environment_highlight_rects;
        rectangles.append(m_math_text_highlight_rects);
        return rectangles;
    }
    [[nodiscard]] QString documentGeneration() const {
        return QString::number(m_document_generation);
    }
    [[nodiscard]] QString fontGeneration() const { return QString::number(m_font_generation); }
    [[nodiscard]] const QString& sessionId() const { return m_session_id; }
    [[nodiscard]] qulonglong layoutRevision() const { return m_layout_revision; }
    [[nodiscard]] const QString& error() const { return m_error; }
    [[nodiscard]] const QString& documentPath() const { return m_document_path; }
    [[nodiscard]] const QString& documentFileName() const { return m_document_file_name; }
    [[nodiscard]] bool documentEdited() const { return m_document_edited; }
    [[nodiscard]] bool documentMathSourceDraftPending() const {
        return m_document_math_source_draft_pending;
    }
    [[nodiscard]] bool documentFileBusy() const { return m_document_file_busy; }
    [[nodiscard]] bool autoSaveCanFlush() const { return m_auto_save_can_flush; }
    [[nodiscard]] bool documentOpening() const { return m_document_opening; }
    [[nodiscard]] QString documentSaveStatus() const {
        if (m_pending_save_operations != 0) {
            return QStringLiteral("saving");
        }
        return m_document_edited ? QStringLiteral("edited") : QStringLiteral("saved");
    }
    [[nodiscard]] bool saveConflictCanReplace() const { return m_conflict_can_replace; }
    [[nodiscard]] const QVariantList& recoveryEntries() const { return m_recovery_entries; }
    [[nodiscard]] bool recoveryOperationBusy() const { return m_recovery_operation_busy; }
    [[nodiscard]] bool canUndo() const { return m_can_undo; }
    [[nodiscard]] bool canRedo() const { return m_can_redo; }
    [[nodiscard]] const QVariantMap& caretGeometry() const { return m_caret_geometry; }

    /// 将页面局部 pt 坐标交给 Rust 布局快照，返回带文档位置的命中结果。
    Q_INVOKABLE QVariantMap hitTestDocument(int page_index, qreal x_pt, qreal y_pt);
    /// 在 Rust 会话中将页面命中位置设为当前插入点。
    Q_INVOKABLE QVariantMap placeCaretAtPage(int page_index, qreal x_pt, qreal y_pt);
    /// 将 Qt 键盘输入文本提交给 Rust 会话并安装新布局快照。
    Q_INVOKABLE QVariantMap insertText(const QString& text);
    /// 将命令面板状态和输入交给 Rust Session；查询更新只安装轻量交互快照。
    Q_INVOKABLE QVariantMap commandLineCommand(const QString& action, const QString& text = {});
    /// 将 Return 提交给 Rust，并安装拆分后的页面快照。
    Q_INVOKABLE QVariantMap splitParagraph();
    /// 将 Backspace 提交给 Rust，并安装删除后的页面快照。
    Q_INVOKABLE QVariantMap deleteBackward();
    /// 在 Rust Session 中撤销最近一次编辑。
    Q_INVOKABLE QVariantMap undo();
    /// 在 Rust Session 中重做当前分支上的编辑。
    Q_INVOKABLE QVariantMap redo();
    /// 将 Shift+Return 提交为段内软换行。
    Q_INVOKABLE QVariantMap insertSoftBreak();
    /// 按视觉顺序移动 caret，并由 Rust 更新布局快照。
    Q_INVOKABLE QVariantMap moveVisualCaret(bool forward, bool extend);
    /// 在上下视觉行移动 caret。
    Q_INVOKABLE QVariantMap moveVerticalCaret(int line_delta, bool extend);
    /// 移到当前视觉行首尾。
    Q_INVOKABLE QVariantMap moveToVisualLineEdge(bool end, bool extend);
    /// 在 Rust 结构索引中导航或按 Esc 语义跳出结构。
    Q_INVOKABLE QVariantMap moveStructure(const QString& action);
    /// 由 Rust 按当前编辑上下文处理 Qt 识别的编辑器按键意图。
    Q_INVOKABLE QVariantMap handleEditorKey(const QString& key);
    /// 将 Qt 输入法预编辑、提交及替换范围交给 Rust Session。
    Q_INVOKABLE QVariantMap inputMethodEvent(const QString& preedit, const QString& commit,
                                             int replacement_start, int replacement_length,
                                             int cursor_position_utf16);
    /// 按需提供当前页拖选缓存；指针移动过程只在 Qt/QML 内部命中。
    Q_INVOKABLE QVariantMap dragHitMap(int page_index);
    /// 按 Rust 页面命中规则解析拖选起点的文本域，不修改会话状态。
    Q_INVOKABLE QVariantMap dragStartDomain(int page_index, qreal x_pt, qreal y_pt);
    /// 鼠标释放时一次性提交本地预览锚点与焦点。
    Q_INVOKABLE QVariantMap setSelection(const QVariantMap& anchor, const QVariantMap& focus);
    /// 清除选区并保留现有焦点位置。
    Q_INVOKABLE QVariantMap clearSelection();
    /// 将 Rust 生成的 Caret 片段与纯文本回退写入系统剪贴板；空选区不覆盖剪贴板。
    Q_INVOKABLE QVariantMap copySelectionToClipboard();
    /// 读取系统剪贴板的 Caret 片段或纯文本，作为一次 Rust 粘贴事务提交。
    Q_INVOKABLE QVariantMap pasteFromClipboard();
    /// 在后台读取 `.cdoc`，再由 Rust 在 GUI 线程验证并安装新会话。
    Q_INVOKABLE QVariantMap openDocument(const QString& path);
    /// 读取本机恢复项元数据；正文在用户明确恢复后才加载。
    Q_INVOKABLE QVariantMap refreshRecoveryEntries();
    /// 在后台解析并安装选中的恢复项，原恢复项在另存成功前保留。
    Q_INVOKABLE QVariantMap restoreRecovery(const QString& id);
    /// 删除用户明确丢弃的恢复项。
    Q_INVOKABLE QVariantMap discardRecovery(const QString& id);
    Q_INVOKABLE QVariantMap exportRecovery(const QString& id, const QString& path);
    /// 关闭时丢弃文档并移除它绑定的恢复副本。
    Q_INVOKABLE QVariantMap discardCurrentRecovery();
    /// 捕获当前修订后在后台原子保存；空路径表示保存到当前文档路径。
    Q_INVOKABLE QVariantMap saveDocument(const QString& path = QString{});
    /// 将内部文档/恢复/设置错误码映射为当前语言的安全用户文案。
    Q_INVOKABLE QString documentOperationMessage(const QString& error) const;
    /// 提交用户开关意图；返回 true 时宿主需要打开 AutoSave 路径选择。
    Q_INVOKABLE bool requestAutoSave(bool enabled);
    /// 在启动窗口可显示对话框时处理保存的偏好；返回是否需要选择路径。
    Q_INVOKABLE bool requestStartupAutoSave();
    /// 仅放弃尚未确认的 AutoSave 路径选择。
    Q_INVOKABLE void cancelAutoSavePath();
    /// 消费 AutoSave 对话框选择，将该次写入结果交给 Rust 决定偏好。
    Q_INVOKABLE QVariantMap saveAutoSavePath(const QString& path);
    /// 单独配置文档运行开关，供脱离设置服务的测试使用。
    void setAutoSaveEnabled(bool enabled);
    /// 用户确认后备份外部版本并覆盖冲突文件。
    Q_INVOKABLE QVariantMap replaceExternalVersion();
    /// 只请求当前可见页的 glyph 栅格；图像像素以 QByteArray 二进制返回。
    Q_INVOKABLE QVariantMap rasterizePageGlyphs(int page_index, qreal px_per_pt,
                                                qreal page_origin_device_x_px,
                                                qreal page_origin_device_y_px, int foreground_red,
                                                int foreground_green, int foreground_blue,
                                                int foreground_alpha);

  private:
    // 测试直接验证失效交互快照对公开投影属性的影响，不把协议入口暴露给 QML。
    friend struct LayoutViewModelTestProbe;

    // 打开与恢复命令共享的异步准备来源；只影响忙碌标记、失败清理与安装语义。
    enum class PreparedDocumentSource : std::uint8_t { FilePath, RecoveryEntry };
    // 校验当前状态快照代际后，在 IO 池准备候选文档，再回到 GUI 线程安装。
    QVariantMap beginPreparedDocumentInstall(PreparedDocumentSource source,
                                             const QString& source_id);
    void pollOpenLayout(qulonglong session_generation);
    bool installSnapshot(const QString& snapshot_json, bool replace_document = false);
    bool installSnapshot(const QJsonDocument& snapshot_document, bool replace_document = false);
    bool installSnapshot(layout_snapshot::ParsedLayoutSnapshot parsed_snapshot);
    QVariantMap installEditResponse(const QByteArray& response_bytes);
    QVariantMap installEditResponse(const QJsonDocument& snapshot_document);
    QVariantMap installCommandLineResponse(const QByteArray& response_bytes);
    QVariantMap installInteractionResponse(const QByteArray& response_bytes);
    bool installInteraction(const QString& interaction_json);
    bool installInteraction(const QJsonObject& interaction_object);
    void installCaretGeometry(const QVariantMap& geometry);
    bool installDocumentFileStatus(const QJsonObject& status);
    void refreshDocumentFileStatus();
    void clearSaveConflict();
    void setDocumentFileBusy(bool busy);
    void reportFileOperation(FileOperation operation, bool succeeded, const QString& error,
                             bool conflict = false, bool recovery_write_failed = false,
                             const QString& recovery_error = {});
    QVariantMap saveDocument(const QString& requested_path, quint64 auto_save_attempt);
    void finishAutoSavePath(quint64 attempt, const QString& saved_path);
#ifdef CARET_ENABLE_APP
    bool runAutoSavePreference(ffi::AutoSavePreferenceIntent intent);
    bool applyAutoSavePreference(const ffi::AutoSavePreferenceResult& result);
    std::shared_ptr<layout_view_model_support::DocumentWriteBatch> queueDocumentWrite();
    void documentWriteFinished();
    bool finishDocumentSaveWrite(quint64 session_generation);
    void finishWrittenDocumentSave(const QString& path, quint64 session_generation,
                                   quint64 document_generation, quint64 history_state_id,
                                   const QString& content_digest,
                                   std::optional<quint64> manual_auto_save_attempt);
#endif
    void refreshAutoSaveDeadline();
    void runAutoSaveDeadline();

  signals:
    void layoutChanged();
    void interactionChanged();
    void caretGeometryChanged();
    void documentFileChanged();
    void autoSaveCanFlushChanged();
    /// 已持久化的新偏好可供设置投影重新读取。
    void autoSavePreferenceChanged();
    void autoSavePreferenceFailed(const QString& error);
    void documentFileOperationFinished(bool succeeded, const QString& error, bool conflict,
                                       bool recovery_write_failed, const QString& recovery_error,
                                       FileOperation operation);
    /// 保存命令完成，在报告文件操作结果前通知 Qt 观察者。
    void documentSaveFinished(bool succeeded);
    /// 异步文件活动结束但不产生用户操作结果时，通知等待中的窗口关闭流程。
    void documentFileActivityFinished(FileOperation operation);

  private:
    QVariantList m_page_sizes_pt;
    QVariantList m_page_glyph_revisions;
    QJsonArray m_page_layouts;
    QVariantMap m_page_margins_pt;
    QVariantMap m_math_font_diagnostic;
    QVariantList m_text_diagnostics;
    QVariantList m_selection_rects;
    QVariantList m_composition_rects;
    QJsonArray m_paragraph_layouts;
    QVariantMap m_input_method_context;
    QVariantMap m_command_line;
    QVariantList m_current_structure;
    QVariantList m_block_environment_highlight_rects;
    QVariantList m_inline_environment_highlight_rects;
    QVariantList m_math_block_highlight_rects;
    QVariantList m_math_text_highlight_rects;
    QVariantList m_table_guidelines;
    qulonglong m_document_generation = 0;
    qulonglong m_font_generation = 0;
    qulonglong m_layout_revision = 0;
    QString m_session_id;
    QString m_error;
    QVariantMap m_caret_geometry;
    QString m_document_path;
    QString m_document_file_name = QStringLiteral("Untitled");
    bool m_document_edited = false;
    bool m_document_math_source_draft_pending = false;
    bool m_can_undo = false;
    bool m_can_redo = false;
    bool m_document_file_busy = false;
    bool m_document_opening = false;
    bool m_auto_save_can_flush = false;
    int m_pending_file_operations = 0;
    int m_pending_save_operations = 0;
    QString m_pending_save_target;
    std::shared_ptr<layout_view_model_support::DocumentWriteBatch> m_pending_save_batch;
    QTimer m_auto_save_timer;
    qulonglong m_auto_save_session_generation = 0;
    qulonglong m_auto_save_deadline_generation = 0;
    bool m_recovery_update_deadline = false;
    QString m_conflict_path;
    bool m_conflict_can_replace = false;
    quint64 m_conflict_session_generation = 0;
    QVariantList m_recovery_entries;
    bool m_recovery_operation_busy = false;
    QThreadPool m_document_io_pool;
};

} // namespace caret
