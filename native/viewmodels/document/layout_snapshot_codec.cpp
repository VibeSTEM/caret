// 校验 Rust 布局快照中的页面、文本范围、几何与代际。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

#include "layout_snapshot_codec.hpp"

#include "command_line_protocol_json.hpp"
#include "shared/page_rect_validation.hpp"
#include <QByteArray>
#include <QChar>
#include <QHash>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QJsonParseError>
#include <QSizeF>
#include <QString>
#include <QVariant>
#include <atomic>
#ifdef CARET_ENABLE_APP
#include <caret_ffi.h>
#endif
#include <cmath>
#include <cstddef>
#include <limits>
#include <qcontainerfwd.h>
#include <utility>

namespace caret::layout_snapshot {
namespace {
bool is_utf8_boundary(const QByteArray& text, qsizetype offset);

const QJsonObject& command_line_protocol() {
    static const QJsonObject protocol =
        QJsonDocument::fromJson(QByteArray(kCommandLineProtocolJson)).object();
    return protocol;
}

QString protocol_field(const QString& symbol) {
    return command_line_protocol()
        .value(QStringLiteral("fields"))
        .toObject()
        .value(symbol)
        .toString();
}

QString command_line_wire_default_mode() {
#ifdef CARET_ENABLE_APP
    const rust::String mode = caret::ffi::command_line_wire_default_mode();
    return QString::fromUtf8(mode.data(), static_cast<qsizetype>(mode.size()));
#else
    return command_line_protocol().value(QStringLiteral("defaultMode")).toString();
#endif
}

QString command_line_wire_default_prefix(const QString& mode) {
#ifdef CARET_ENABLE_APP
    const QByteArray mode_utf8 = mode.toUtf8();
    const rust::String prefix = caret::ffi::command_line_wire_default_prefix(
        rust::Str(mode_utf8.constData(), static_cast<std::size_t>(mode_utf8.size())));
    return QString::fromUtf8(prefix.data(), static_cast<qsizetype>(prefix.size()));
#else
    const QJsonArray modes = command_line_protocol().value(QStringLiteral("modes")).toArray();
    for (const QJsonValue value : modes) {
        const QJsonObject entry = value.toObject();
        if (entry.value(QStringLiteral("wireName")).toString() == mode) {
            return entry.value(QStringLiteral("defaultPrefix")).toString();
        }
    }
    return {};
#endif
}

bool command_line_wire_valid(const QString& mode, const QString& prefix) {
#ifdef CARET_ENABLE_APP
    const QByteArray mode_utf8 = mode.toUtf8();
    const QByteArray prefix_utf8 = prefix.toUtf8();
    return caret::ffi::command_line_wire_valid(
        rust::Str(mode_utf8.constData(), static_cast<std::size_t>(mode_utf8.size())),
        rust::Str(prefix_utf8.constData(), static_cast<std::size_t>(prefix_utf8.size())));
#else
    const QJsonArray modes = command_line_protocol().value(QStringLiteral("modes")).toArray();
    for (const QJsonValue value : modes) {
        const QJsonObject entry = value.toObject();
        if (entry.value(QStringLiteral("wireName")).toString() != mode) {
            continue;
        }
        const QString base_prefix = entry.value(QStringLiteral("defaultPrefix")).toString();
        const QJsonValue required_suffix = entry.value(QStringLiteral("requiredSuffix"));
        if (required_suffix.isNull() || required_suffix.isUndefined()) {
            return prefix == base_prefix;
        }
        return required_suffix.isString() && prefix.startsWith(base_prefix) &&
               prefix.endsWith(required_suffix.toString());
    }
    return false;
#endif
}

qulonglong next_page_glyph_revision() {
    static std::atomic<qulonglong> revision{1};
    return revision.fetch_add(1, std::memory_order_relaxed);
}

bool nonnegative_index(const QJsonValue& value, qsizetype& result) {
    if (!value.isDouble()) {
        return false;
    }
    const qint64 number = value.toInteger(-1);
    if (number < 0 || number > std::numeric_limits<qsizetype>::max()) {
        return false;
    }
    result = static_cast<qsizetype>(number);
    return true;
}

bool nonnegative_generation(const QJsonValue& value, qulonglong& result) {
    if (!value.isString()) {
        return false;
    }
    bool valid = false;
    const qulonglong number = value.toString().toULongLong(&valid);
    if (!valid) {
        return false;
    }
    result = number;
    return true;
}

bool finite_number(const QJsonValue& value, double& result) {
    if (!value.isDouble()) {
        return false;
    }
    result = value.toDouble();
    return std::isfinite(result);
}

bool parse_geometry_rectangles(const QJsonValue& value, const QVariantList& page_sizes,
                               const QString& field, QVariantList& result, QString& error) {
    const QString array_error = QStringLiteral("layout.invalid_%1_rects").arg(field);
    const QString item_error = QStringLiteral("layout.invalid_%1_rect").arg(field);
    if (!value.isUndefined() && !value.isArray()) {
        error = array_error;
        return false;
    }
    const QJsonArray rectangles = value.toArray();
    result.reserve(rectangles.size());
    for (const QJsonValue rectangle_value : rectangles) {
        if (!rectangle_value.isObject()) {
            error = item_error;
            return false;
        }
        const QJsonObject rectangle = rectangle_value.toObject();
        qsizetype page_index = 0;
        double x0 = 0.0;
        double y0 = 0.0;
        double x1 = 0.0;
        double y1 = 0.0;
        if (!nonnegative_index(rectangle.value(QStringLiteral("pageIndex")), page_index) ||
            page_index >= page_sizes.size() ||
            !finite_number(rectangle.value(QStringLiteral("x0Pt")), x0) ||
            !finite_number(rectangle.value(QStringLiteral("y0Pt")), y0) ||
            !finite_number(rectangle.value(QStringLiteral("x1Pt")), x1) ||
            !finite_number(rectangle.value(QStringLiteral("y1Pt")), y1) ||
            !page_rect_validation::valid_coordinates(x0, y0, x1, y1) ||
            !page_rect_validation::within_page(x1, y1, page_sizes.at(page_index).toSizeF().width(),
                                               page_sizes.at(page_index).toSizeF().height())) {
            error = item_error;
            return false;
        }
        result.push_back(rectangle.toVariantMap());
    }
    return true;
}

bool parse_command_line(const QJsonValue& value, QVariantMap& result, QString& error) {
    // commandLine 整体缺省是手写/测试快照表示「无活动命令行」的哨兵；Rust 生产快照
    // 始终包含 commandLine，这不是旧快照兼容路径。对象存在时 Mode/Prefix/CursorUtf16
    // 必填；Preedit 仅在活动分支输出，故保持可选；Cursor/CodeFontFamily 已由 Rust
    // 两端始终输出，后续如需彻底关闭缺省容忍可一并收紧。
    if (value.isUndefined()) {
        const QString default_mode_text = command_line_wire_default_mode();
        const QString default_prefix_text = command_line_wire_default_prefix(default_mode_text);
        result = {{protocol_field(QStringLiteral("Active")), false},
                  {protocol_field(QStringLiteral("Mode")), default_mode_text},
                  {protocol_field(QStringLiteral("Prefix")), default_prefix_text},
                  {protocol_field(QStringLiteral("Query")), QString{}},
                  {protocol_field(QStringLiteral("Cursor")), 0},
                  {protocol_field(QStringLiteral("CursorUtf16")), default_prefix_text.size()},
                  {protocol_field(QStringLiteral("Preedit")), QString{}},
                  {protocol_field(QStringLiteral("PreeditCursorUtf16")), 0},
                  {protocol_field(QStringLiteral("Selected")), 0},
                  {protocol_field(QStringLiteral("Candidates")), QVariantList{}}};
        return true;
    }
    if (!value.isObject()) {
        error = QStringLiteral("layout.invalid_command_line");
        return false;
    }
    const QJsonObject command_line = value.toObject();
    const QJsonValue active = command_line.value(protocol_field(QStringLiteral("Active")));
    const QJsonValue query = command_line.value(protocol_field(QStringLiteral("Query")));
    const QJsonValue cursor = command_line.value(protocol_field(QStringLiteral("Cursor")));
    const QJsonValue selected = command_line.value(protocol_field(QStringLiteral("Selected")));
    const QJsonValue candidates = command_line.value(protocol_field(QStringLiteral("Candidates")));
    const QJsonValue mode = command_line.value(protocol_field(QStringLiteral("Mode")));
    const QJsonValue prefix = command_line.value(protocol_field(QStringLiteral("Prefix")));
    const QJsonValue cursor_utf16 =
        command_line.value(protocol_field(QStringLiteral("CursorUtf16")));
    const QJsonValue preedit = command_line.value(protocol_field(QStringLiteral("Preedit")));
    const QJsonValue preedit_cursor_utf16 =
        command_line.value(protocol_field(QStringLiteral("PreeditCursorUtf16")));
    const QJsonValue code_font_family =
        command_line.value(protocol_field(QStringLiteral("CodeFontFamily")));
    qsizetype cursor_position = 0;
    qsizetype selected_index = 0;
    qsizetype cursor_position_utf16 = 0;
    qsizetype preedit_cursor_position_utf16 = 0;
    if (!active.isBool() || !query.isString() ||
        (!cursor.isUndefined() && !nonnegative_index(cursor, cursor_position)) ||
        !nonnegative_index(selected, selected_index) || !candidates.isArray() || !mode.isString() ||
        !prefix.isString() || !nonnegative_index(cursor_utf16, cursor_position_utf16) ||
        (!preedit.isUndefined() && !preedit.isString()) ||
        (!code_font_family.isUndefined() && !code_font_family.isString()) ||
        (!preedit_cursor_utf16.isUndefined() &&
         !nonnegative_index(preedit_cursor_utf16, preedit_cursor_position_utf16))) {
        error = QStringLiteral("layout.invalid_command_line");
        return false;
    }
    const QByteArray query_utf8 = query.toString().toUtf8();
    if (cursor_position > query_utf8.size() || !is_utf8_boundary(query_utf8, cursor_position)) {
        error = QStringLiteral("layout.invalid_command_line");
        return false;
    }
    const QString normalized_mode = mode.toString();
    const QString normalized_prefix = prefix.toString();
    if (!command_line_wire_valid(normalized_mode, normalized_prefix)) {
        error = QStringLiteral("layout.invalid_command_line");
        return false;
    }
    const QString normalized_preedit = preedit.toString();
    const qsizetype expected_cursor_utf16 =
        normalized_prefix.size() +
        QString::fromUtf8(query_utf8.constData(), cursor_position).size();
    if (cursor_position_utf16 != expected_cursor_utf16) {
        error = QStringLiteral("layout.invalid_command_line");
        return false;
    }
    if (preedit_cursor_position_utf16 > normalized_preedit.size()) {
        error = QStringLiteral("layout.invalid_command_line");
        return false;
    }
    const auto parse_candidates = [&error](const QJsonArray& values,
                                           QVariantList& parsed_candidates) {
        for (const QJsonValue candidate_value : values) {
            if (!candidate_value.isObject()) {
                error = QStringLiteral("layout.invalid_command_candidate");
                return false;
            }
            const QJsonObject candidate = candidate_value.toObject();
            if (!candidate.value(protocol_field(QStringLiteral("Alias"))).isString() ||
                !candidate.value(protocol_field(QStringLiteral("CommandId"))).isString() ||
                !candidate.value(protocol_field(QStringLiteral("Label"))).isString() ||
                !candidate.value(protocol_field(QStringLiteral("Available"))).isBool()) {
                error = QStringLiteral("layout.invalid_command_candidate");
                return false;
            }
            parsed_candidates.push_back(candidate.toVariantMap());
        }
        return true;
    };
    QVariantList parsed_candidates;
    if (!parse_candidates(candidates.toArray(), parsed_candidates)) {
        return false;
    }
    if (active.toBool() && !parsed_candidates.isEmpty() &&
        selected_index >= parsed_candidates.size()) {
        error = QStringLiteral("layout.invalid_command_selection");
        return false;
    }
    result = {{protocol_field(QStringLiteral("Active")), active.toBool()},
              {protocol_field(QStringLiteral("Mode")), normalized_mode},
              {protocol_field(QStringLiteral("Prefix")), normalized_prefix},
              {protocol_field(QStringLiteral("Query")), query.toString()},
              {protocol_field(QStringLiteral("Cursor")), cursor_position},
              {protocol_field(QStringLiteral("CursorUtf16")), cursor_position_utf16},
              {protocol_field(QStringLiteral("Preedit")), normalized_preedit},
              {protocol_field(QStringLiteral("PreeditCursorUtf16")), preedit_cursor_position_utf16},
              {protocol_field(QStringLiteral("CodeFontFamily")), code_font_family.toString()},
              {protocol_field(QStringLiteral("Selected")), selected_index},
              {protocol_field(QStringLiteral("Candidates")), parsed_candidates}};
    return true;
}

bool parse_current_structure_impl(const QJsonValue& value, QVariantList& result, QString& error) {
    if (value.isUndefined()) {
        result.clear();
        return true;
    }
    if (!value.isArray()) {
        error = QStringLiteral("layout.invalid_current_structure");
        return false;
    }
    QVariantList entries;
    for (const QJsonValue entry_value : value.toArray()) {
        if (!entry_value.isObject()) {
            error = QStringLiteral("layout.invalid_current_structure");
            return false;
        }
        const QJsonObject entry = entry_value.toObject();
        const QString id = entry.value(QStringLiteral("id")).toString();
        const QString kind = entry.value(QStringLiteral("kind")).toString();
        const QJsonValue level = entry.value(QStringLiteral("level"));
        const bool heading = kind == QStringLiteral("heading");
        const bool known_kind =
            kind == QStringLiteral("paragraph") || heading || kind == QStringLiteral("section") ||
            kind == QStringLiteral("custom") || kind == QStringLiteral("alignment") ||
            kind == QStringLiteral("equation") || kind == QStringLiteral("align") ||
            kind == QStringLiteral("table");
        const int heading_level = level.toInt(-1);
        const bool valid_level = heading
                                     ? level.isDouble() && heading_level >= 1 &&
                                           heading_level <= 9 && level.toDouble() == heading_level
                                     : level.isUndefined();
        if (id.isEmpty() || !known_kind || !valid_level ||
            entry.contains(QStringLiteral("label"))) {
            error = QStringLiteral("layout.invalid_current_structure");
            return false;
        }
        entries.push_back(entry.toVariantMap());
    }
    result = std::move(entries);
    return true;
}

bool is_utf8_boundary(const QByteArray& text, qsizetype offset) {
    if (offset < 0 || offset > text.size()) {
        return false;
    }
    if (offset == 0 || offset == text.size()) {
        return true;
    }
    return (static_cast<unsigned char>(text.at(offset)) & 0xC0U) != 0x80U;
}

} // namespace

QString protocol_field_name(const QString& symbol) { return protocol_field(symbol); }

QJsonValue command_line_snapshot_value(const QJsonObject& object) {
    return object.value(protocol_field(QStringLiteral("CommandLine")));
}

bool has_command_line_snapshot(const QJsonObject& object) {
    return object.contains(protocol_field(QStringLiteral("CommandLine")));
}

bool parse_command_line_state(const QJsonValue& value, QVariantMap& command_line, QString& error) {
    return parse_command_line(value, command_line, error);
}

bool parse_current_structure(const QJsonValue& value, QVariantList& current_structure,
                             QString& error) {
    return parse_current_structure_impl(value, current_structure, error);
}

bool parse_block_environment_highlight_rects(const QJsonValue& value,
                                             const QVariantList& page_sizes,
                                             QVariantList& rectangles, QString& error) {
    return parse_geometry_rectangles(
        value, page_sizes, QStringLiteral("block_environment_highlight"), rectangles, error);
}

bool parse_inline_environment_highlight_rects(const QJsonValue& value,
                                              const QVariantList& page_sizes,
                                              QVariantList& rectangles, QString& error) {
    return parse_geometry_rectangles(
        value, page_sizes, QStringLiteral("inline_environment_highlight"), rectangles, error);
}

bool parse_math_block_highlight_rects(const QJsonValue& value, const QVariantList& page_sizes,
                                      QVariantList& rectangles, QString& error) {
    return parse_geometry_rectangles(value, page_sizes, QStringLiteral("math_block_highlight"),
                                     rectangles, error);
}

bool parse_table_guidelines(const QJsonValue& value, const QVariantList& page_sizes,
                            QVariantList& rectangles, QString& error) {
    return parse_geometry_rectangles(value, page_sizes, QStringLiteral("table_guideline"),
                                     rectangles, error);
}

bool parse_math_text_highlight_rects(const QJsonValue& value, const QVariantList& page_sizes,
                                     QVariantList& rectangles, QString& error) {
    return parse_geometry_rectangles(value, page_sizes, QStringLiteral("math_text_highlight"),
                                     rectangles, error);
}

bool parse(const QString& snapshot_json, ParsedLayoutSnapshot& parsed_snapshot, QString& error,
           const ParsedLayoutSnapshot* previous_snapshot) {
    return parse(snapshot_json.toUtf8(), parsed_snapshot, error, previous_snapshot);
}

bool parse(const QByteArray& snapshot_json, ParsedLayoutSnapshot& parsed_snapshot, QString& error,
           const ParsedLayoutSnapshot* previous_snapshot) {
    QJsonParseError parse_error;
    const QJsonDocument document = QJsonDocument::fromJson(snapshot_json, &parse_error);
    if (parse_error.error != QJsonParseError::NoError) {
        error = QStringLiteral("layout.invalid_snapshot");
        return false;
    }
    return parse(document, parsed_snapshot, error, previous_snapshot);
}

bool parse(const QJsonDocument& document, ParsedLayoutSnapshot& parsed_snapshot, QString& error,
           const ParsedLayoutSnapshot* previous_snapshot) {
    if (!document.isObject()) {
        error = QStringLiteral("layout.invalid_snapshot");
        return false;
    }
    const QJsonObject root = document.object();
    QVariantMap parsed_math_font_diagnostic;
    QVariantList parsed_text_diagnostics;
    const QJsonValue math_font_diagnostic_value = root.value(QStringLiteral("mathFontDiagnostic"));
    if (!math_font_diagnostic_value.isUndefined() && !math_font_diagnostic_value.isNull()) {
        if (!math_font_diagnostic_value.isObject()) {
            error = QStringLiteral("layout.invalid_math_font_diagnostic");
            return false;
        }
        const QJsonObject diagnostic = math_font_diagnostic_value.toObject();
        const QJsonValue code = diagnostic.value(QStringLiteral("code"));
        const QJsonValue requested_family = diagnostic.value(QStringLiteral("requestedFamily"));
        if (!code.isString() || code.toString().isEmpty() || !requested_family.isString() ||
            requested_family.toString().isEmpty()) {
            error = QStringLiteral("layout.invalid_math_font_diagnostic");
            return false;
        }
        parsed_math_font_diagnostic = diagnostic.toVariantMap();
    }
    const QJsonValue text_diagnostics_value = root.value(QStringLiteral("textDiagnostics"));
    if (!text_diagnostics_value.isUndefined() && !text_diagnostics_value.isNull()) {
        if (!text_diagnostics_value.isArray()) {
            error = QStringLiteral("layout.invalid_text_diagnostics");
            return false;
        }
        const QJsonArray diagnostics = text_diagnostics_value.toArray();
        parsed_text_diagnostics.reserve(diagnostics.size());
        for (const QJsonValue value : diagnostics) {
            if (!value.isObject()) {
                error = QStringLiteral("layout.invalid_text_diagnostics");
                return false;
            }
            const QJsonObject diagnostic = value.toObject();
            const QJsonValue node_id = diagnostic.value(QStringLiteral("nodeId"));
            const QJsonValue node_kind = diagnostic.value(QStringLiteral("nodeKind"));
            const QJsonValue code = diagnostic.value(QStringLiteral("code"));
            const QJsonValue detail = diagnostic.value(QStringLiteral("detail"));
            if (!node_id.isString() || node_id.toString().isEmpty() || !node_kind.isString() ||
                (node_kind.toString() != QStringLiteral("paragraph") &&
                 node_kind.toString() != QStringLiteral("math")) ||
                !code.isString() || code.toString().isEmpty() || !detail.isString()) {
                error = QStringLiteral("layout.invalid_text_diagnostics");
                return false;
            }
            parsed_text_diagnostics.push_back(diagnostic.toVariantMap());
        }
    }
    const QJsonValue partial_value = root.value(QStringLiteral("partial"));
    const bool is_partial = partial_value.toBool(false);
    if (!partial_value.isUndefined() && !partial_value.isBool()) {
        error = QStringLiteral("layout.invalid_partial_snapshot");
        return false;
    }
    const QJsonValue composition_preview_value =
        root.value(protocol_field(QStringLiteral("CompositionPreview")));
    const bool is_composition_preview = composition_preview_value.toBool(false);
    if ((!composition_preview_value.isUndefined() && !composition_preview_value.isBool()) ||
        (is_composition_preview && !is_partial)) {
        error = QStringLiteral("layout.invalid_composition_preview");
        return false;
    }
    qulonglong parsed_document_generation = 0;
    qulonglong parsed_font_generation = 0;
    if (!nonnegative_generation(root.value(QStringLiteral("documentGeneration")),
                                parsed_document_generation) ||
        !nonnegative_generation(root.value(QStringLiteral("fontGeneration")),
                                parsed_font_generation)) {
        error = QStringLiteral("layout.invalid_generation");
        return false;
    }
    const QJsonValue session_value = root.value(QStringLiteral("sessionId"));
    const QString parsed_session_id =
        session_value.isString() ? session_value.toString() : QString();
    qulonglong base_document_generation = 0;
    if (is_partial &&
        (!nonnegative_generation(root.value(QStringLiteral("baseDocumentGeneration")),
                                 base_document_generation) ||
         previous_snapshot == nullptr ||
         base_document_generation != previous_snapshot->document_generation ||
         parsed_session_id.isEmpty() || parsed_session_id != previous_snapshot->session_id ||
         (is_composition_preview
              ? parsed_document_generation != previous_snapshot->document_generation
              : parsed_document_generation <= previous_snapshot->document_generation) ||
         parsed_font_generation != previous_snapshot->font_generation)) {
        error = QStringLiteral("layout.stale_partial_snapshot");
        return false;
    }

    const QJsonValue margins_value = root.value(QStringLiteral("marginsPt"));
    if (!margins_value.isObject()) {
        error = QStringLiteral("layout.invalid_page_margins");
        return false;
    }
    const QJsonObject margins = margins_value.toObject();
    QVariantMap parsed_margins;
    for (const QString& name : {QStringLiteral("top"), QStringLiteral("right"),
                                QStringLiteral("bottom"), QStringLiteral("left")}) {
        double value = -1.0;
        if (!finite_number(margins.value(name), value) || value < 0.0) {
            error = QStringLiteral("layout.invalid_page_margins");
            return false;
        }
        parsed_margins.insert(name, value);
    }

    const QJsonValue paragraphs_value = root.value(QStringLiteral("paragraphs"));
    if (!paragraphs_value.isArray()) {
        error = QStringLiteral("layout.invalid_paragraphs");
        return false;
    }
    const QJsonArray paragraphs = paragraphs_value.toArray();
    QJsonArray parsed_paragraphs = is_partial ? previous_snapshot->paragraph_layouts : paragraphs;
    QHash<QString, qsizetype> paragraph_line_counts;
    QHash<QString, bool> paragraph_ids;
    for (const auto& paragraph_value : paragraphs) {
        if (!paragraph_value.isObject()) {
            error = QStringLiteral("layout.invalid_paragraph");
            return false;
        }
        const QJsonObject paragraph = paragraph_value.toObject();
        const QJsonValue id_value = paragraph.value(QStringLiteral("paragraphId"));
        const QJsonValue text_value = paragraph.value(QStringLiteral("text"));
        const QJsonValue lines_value = paragraph.value(QStringLiteral("lines"));
        if (!id_value.isString() || id_value.toString().isEmpty() || !text_value.isString() ||
            !lines_value.isArray()) {
            error = QStringLiteral("layout.invalid_paragraph");
            return false;
        }
        const QString paragraph_id = id_value.toString();
        if (paragraph_ids.contains(paragraph_id)) {
            error = QStringLiteral("layout.duplicate_paragraph_id");
            return false;
        }
        paragraph_ids.insert(paragraph_id, true);
        const QByteArray utf8_text = text_value.toString().toUtf8();
        const qsizetype utf8_size = utf8_text.size();
        const QJsonArray lines = lines_value.toArray();
        if (lines.isEmpty()) {
            error = QStringLiteral("layout.invalid_paragraph");
            return false;
        }
        for (const auto& line_value : lines) {
            if (!line_value.isObject()) {
                error = QStringLiteral("layout.invalid_line");
                return false;
            }
            const QJsonObject line = line_value.toObject();
            qsizetype source_start = 0;
            qsizetype source_end = 0;
            qsizetype consumed_start = 0;
            qsizetype consumed_end = 0;
            double top_pt = 0.0;
            double baseline_pt = 0.0;
            double height_pt = 0.0;
            double advance_pt = 0.0;
            if (!nonnegative_index(line.value(QStringLiteral("sourceStart")), source_start) ||
                !nonnegative_index(line.value(QStringLiteral("sourceEnd")), source_end) ||
                !nonnegative_index(line.value(QStringLiteral("consumedStart")), consumed_start) ||
                !nonnegative_index(line.value(QStringLiteral("consumedEnd")), consumed_end) ||
                source_start > source_end || source_end > utf8_size ||
                consumed_start > consumed_end || consumed_end > utf8_size ||
                !is_utf8_boundary(utf8_text, source_start) ||
                !is_utf8_boundary(utf8_text, source_end) ||
                !is_utf8_boundary(utf8_text, consumed_start) ||
                !is_utf8_boundary(utf8_text, consumed_end) ||
                !finite_number(line.value(QStringLiteral("topPt")), top_pt) || top_pt < 0.0 ||
                !finite_number(line.value(QStringLiteral("baselinePt")), baseline_pt) ||
                !finite_number(line.value(QStringLiteral("heightPt")), height_pt) ||
                height_pt <= 0.0 ||
                !finite_number(line.value(QStringLiteral("advancePt")), advance_pt) ||
                advance_pt < 0.0 || !line.value(QStringLiteral("overflowsWidth")).isBool() ||
                !std::isfinite(top_pt + height_pt)) {
                error = QStringLiteral("layout.invalid_line");
                return false;
            }
        }
        paragraph_line_counts.insert(paragraph_id, lines.size());
    }

    if (is_partial) {
        QHash<QString, qsizetype> merged_line_counts = previous_snapshot->paragraph_line_counts;
        QHash<QString, qsizetype> paragraph_indices;
        for (qsizetype index = 0; index < parsed_paragraphs.size(); ++index) {
            const QString id = parsed_paragraphs.at(index)
                                   .toObject()
                                   .value(QStringLiteral("paragraphId"))
                                   .toString();
            paragraph_indices.insert(id, index);
        }
        for (auto iterator = paragraph_line_counts.cbegin();
             iterator != paragraph_line_counts.cend(); ++iterator) {
            const auto existing = paragraph_indices.constFind(iterator.key());
            if (existing == paragraph_indices.cend() ||
                !merged_line_counts.contains(iterator.key())) {
                error = QStringLiteral("layout.unknown_partial_paragraph");
                return false;
            }
            merged_line_counts.insert(iterator.key(), iterator.value());
        }
        paragraph_line_counts = std::move(merged_line_counts);
        for (const auto& updated : paragraphs) {
            const QString id = updated.toObject().value(QStringLiteral("paragraphId")).toString();
            parsed_paragraphs.replace(paragraph_indices.value(id), updated);
        }
    }

    const QJsonValue pages_value = root.value(QStringLiteral("pages"));
    if (!pages_value.isArray()) {
        error = QStringLiteral("layout.invalid_pages");
        return false;
    }
    QVariantList parsed_sizes;
    QVariantList parsed_page_glyph_revisions;
    QJsonArray parsed_page_layouts;
    const QJsonArray pages = pages_value.toArray();
    qsizetype page_start_index = 0;
    if (is_partial) {
        if (!nonnegative_index(root.value(QStringLiteral("pageStartIndex")), page_start_index) ||
            page_start_index > previous_snapshot->page_sizes.size() ||
            previous_snapshot->page_sizes.size() != previous_snapshot->page_layouts.size() ||
            previous_snapshot->page_sizes.size() !=
                previous_snapshot->page_glyph_revisions.size() ||
            previous_snapshot->page_margins != parsed_margins) {
            error = QStringLiteral("layout.invalid_partial_pages");
            return false;
        }
        parsed_sizes.reserve(page_start_index + pages.size());
        for (qsizetype index = 0; index < page_start_index; ++index) {
            parsed_sizes.push_back(previous_snapshot->page_sizes.at(index));
            parsed_page_layouts.push_back(previous_snapshot->page_layouts.at(index));
            parsed_page_glyph_revisions.push_back(
                previous_snapshot->page_glyph_revisions.at(index));
        }
    } else {
        parsed_sizes.reserve(pages.size());
    }
    parsed_page_glyph_revisions.reserve(parsed_sizes.size() + pages.size());
    for (const auto& page_value : pages) {
        if (!page_value.isObject()) {
            error = QStringLiteral("layout.invalid_page");
            return false;
        }
        const QJsonObject page = page_value.toObject();
        double width_pt = -1.0;
        double height_pt = -1.0;
        const QJsonValue fragments_value = page.value(QStringLiteral("fragments"));
        if (!finite_number(page.value(QStringLiteral("widthPt")), width_pt) ||
            !finite_number(page.value(QStringLiteral("heightPt")), height_pt) || width_pt <= 0.0 ||
            height_pt <= 0.0 || !fragments_value.isArray()) {
            error = QStringLiteral("layout.invalid_page_geometry");
            return false;
        }
        if (parsed_margins.value(QStringLiteral("left")).toDouble() +
                    parsed_margins.value(QStringLiteral("right")).toDouble() >=
                width_pt ||
            parsed_margins.value(QStringLiteral("top")).toDouble() +
                    parsed_margins.value(QStringLiteral("bottom")).toDouble() >=
                height_pt) {
            error = QStringLiteral("layout.invalid_page_margins");
            return false;
        }
        const double content_height = height_pt -
                                      parsed_margins.value(QStringLiteral("top")).toDouble() -
                                      parsed_margins.value(QStringLiteral("bottom")).toDouble();
        const QJsonArray fragments = fragments_value.toArray();
        for (const auto& fragment_value : fragments) {
            if (!fragment_value.isObject()) {
                error = QStringLiteral("layout.invalid_fragment");
                return false;
            }
            const QJsonObject fragment = fragment_value.toObject();
            const QString paragraph_id = fragment.value(QStringLiteral("paragraphId")).toString();
            qsizetype first_line = 0;
            qsizetype line_end = 0;
            double y_offset_pt = -1.0;
            const auto paragraph_line_count = paragraph_line_counts.constFind(paragraph_id);
            if (paragraph_id.isEmpty() || paragraph_line_count == paragraph_line_counts.cend() ||
                !nonnegative_index(fragment.value(QStringLiteral("firstLine")), first_line) ||
                !nonnegative_index(fragment.value(QStringLiteral("lineEnd")), line_end) ||
                first_line >= line_end || line_end > *paragraph_line_count ||
                !finite_number(fragment.value(QStringLiteral("yOffsetPt")), y_offset_pt) ||
                y_offset_pt < 0.0 || y_offset_pt > content_height) {
                error = QStringLiteral("layout.invalid_fragment");
                return false;
            }
        }
        parsed_sizes.push_back(QVariant::fromValue(QSizeF(width_pt, height_pt)));
        parsed_page_layouts.push_back(page_value);
        parsed_page_glyph_revisions.push_back(QString::number(next_page_glyph_revision()));
    }
    QVariantList parsed_selection_rects;
    if (!parse_geometry_rectangles(root.value(QStringLiteral("selectionRects")), parsed_sizes,
                                   QStringLiteral("selection"), parsed_selection_rects, error)) {
        return false;
    }
    QVariantList parsed_composition_rects;
    if (!parse_geometry_rectangles(root.value(QStringLiteral("compositionRects")), parsed_sizes,
                                   QStringLiteral("composition"), parsed_composition_rects,
                                   error)) {
        return false;
    }
    QVariantList parsed_table_guidelines;
    if (!parse_table_guidelines(root.value(QStringLiteral("tableGuidelines")), parsed_sizes,
                                parsed_table_guidelines, error)) {
        return false;
    }
    QVariantMap parsed_command_line;
    if (!parse_command_line(command_line_snapshot_value(root), parsed_command_line, error)) {
        return false;
    }
    QVariantList parsed_current_structure;
    if (!parse_current_structure(root.value(QStringLiteral("currentStructure")),
                                 parsed_current_structure, error)) {
        return false;
    }
    QVariantList parsed_block_environment_highlight_rects;
    if (!parse_block_environment_highlight_rects(
            root.value(QStringLiteral("blockEnvironmentHighlightRects")), parsed_sizes,
            parsed_block_environment_highlight_rects, error)) {
        return false;
    }
    QVariantList parsed_inline_environment_highlight_rects;
    if (!parse_inline_environment_highlight_rects(
            root.value(QStringLiteral("inlineEnvironmentHighlightRects")), parsed_sizes,
            parsed_inline_environment_highlight_rects, error)) {
        return false;
    }
    QVariantList parsed_math_block_highlight_rects;
    if (!parse_math_block_highlight_rects(root.value(QStringLiteral("mathBlockHighlightRects")),
                                          parsed_sizes, parsed_math_block_highlight_rects, error)) {
        return false;
    }
    QVariantList parsed_math_text_highlight_rects;
    if (!parse_math_text_highlight_rects(root.value(QStringLiteral("mathTextHighlightRects")),
                                         parsed_sizes, parsed_math_text_highlight_rects, error)) {
        return false;
    }
    parsed_snapshot.page_sizes = std::move(parsed_sizes);
    parsed_snapshot.page_layouts = std::move(parsed_page_layouts);
    parsed_snapshot.page_glyph_revisions = std::move(parsed_page_glyph_revisions);
    parsed_snapshot.page_margins = std::move(parsed_margins);
    parsed_snapshot.paragraph_layouts = std::move(parsed_paragraphs);
    parsed_snapshot.paragraph_line_counts = std::move(paragraph_line_counts);
    parsed_snapshot.selection_rects = std::move(parsed_selection_rects);
    parsed_snapshot.composition_rects = std::move(parsed_composition_rects);
    parsed_snapshot.table_guidelines = std::move(parsed_table_guidelines);
    parsed_snapshot.command_line = std::move(parsed_command_line);
    parsed_snapshot.current_structure = std::move(parsed_current_structure);
    parsed_snapshot.block_environment_highlight_rects =
        std::move(parsed_block_environment_highlight_rects);
    parsed_snapshot.inline_environment_highlight_rects =
        std::move(parsed_inline_environment_highlight_rects);
    parsed_snapshot.math_block_highlight_rects = std::move(parsed_math_block_highlight_rects);
    parsed_snapshot.math_text_highlight_rects = std::move(parsed_math_text_highlight_rects);
    const QJsonValue input_context_value = root.value(QStringLiteral("inputMethodContext"));
    if (!input_context_value.isObject()) {
        error = QStringLiteral("layout.invalid_input_method_context");
        return false;
    }
    const QJsonObject context = input_context_value.toObject();
    const QString surrounding_text = context.value(QStringLiteral("surroundingText")).toString();
    qsizetype cursor_position = 0;
    qsizetype anchor_position = 0;
    if (!context.value(QStringLiteral("surroundingText")).isString() ||
        !context.value(QStringLiteral("enabled")).isBool() ||
        !context.value(QStringLiteral("preferLatin")).isBool() ||
        !nonnegative_index(context.value(QStringLiteral("cursorPosition")), cursor_position) ||
        !nonnegative_index(context.value(QStringLiteral("anchorPosition")), anchor_position) ||
        cursor_position > surrounding_text.size() || anchor_position > surrounding_text.size()) {
        error = QStringLiteral("layout.invalid_input_method_context");
        return false;
    }
    parsed_snapshot.input_method_context = context.toVariantMap();
    parsed_snapshot.document_generation = parsed_document_generation;
    parsed_snapshot.font_generation = parsed_font_generation;
    parsed_snapshot.math_font_diagnostic = std::move(parsed_math_font_diagnostic);
    parsed_snapshot.text_diagnostics = std::move(parsed_text_diagnostics);
    parsed_snapshot.session_id = parsed_session_id;
    error.clear();
    return true;
}

} // namespace caret::layout_snapshot
