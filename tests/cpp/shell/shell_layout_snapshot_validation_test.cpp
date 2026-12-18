// 验证无效布局快照被拒绝且不会替换当前页面。
#include "shell_layout_snapshot_validation_test.hpp"

#include "layout_snapshot_codec.hpp"
#ifdef CARET_ENABLE_APP
#include "caret_ffi.h"
#include "document_runtime_bridge.hpp"
#include "layout_view_model.hpp"
#include "shared/page_rect_validation.hpp"
#endif

#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QTest>
#include <QtCore/qcontainerfwd.h>
#include <QtCore/qglobal.h>
#include <QtCore/qstring.h>
#include <QtCore/qvariant.h>
#include <QtTest/qtestcase.h>
#include <string_view>
#include <utility>

void ShellLayoutSnapshotValidationTest::commandLineProtocolDescriptionMatchesCodecBehavior() {
    QVariantMap parsed;
    QString error;
    QVERIFY(caret::layout_snapshot::parse_command_line_state(QJsonValue(QJsonValue::Undefined),
                                                             parsed, error));
    QCOMPARE(parsed.value(QStringLiteral("mode")).toString(), QStringLiteral("command"));
    QCOMPARE(parsed.value(QStringLiteral("prefix")).toString(), QStringLiteral("\\"));
    QCOMPARE(parsed.value(QStringLiteral("cursorUtf16")).toInt(), 1);

    // 有效快照始终输出 mode、prefix、cursor 与 cursorUtf16；只有 commandLine
    // 整体缺省才使用默认结果。
    const auto command_line = [](const QString& mode, const QString& prefix) {
        return QJsonObject{{QStringLiteral("active"), true},
                           {QStringLiteral("mode"), mode},
                           {QStringLiteral("prefix"), prefix},
                           {QStringLiteral("query"), QString{}},
                           {QStringLiteral("cursor"), 0},
                           {QStringLiteral("cursorUtf16"), static_cast<qint64>(prefix.size())},
                           {QStringLiteral("selected"), 0},
                           {QStringLiteral("candidates"), QJsonArray{}}};
    };
    const auto parse = [&parsed, &error](const QJsonObject& value) {
        error.clear();
        return caret::layout_snapshot::parse_command_line_state(value, parsed, error);
    };
    const auto accepts = [&command_line, &parse](const QString& mode, const QString& prefix) {
        return parse(command_line(mode, prefix));
    };
    const QList<QPair<QString, QString>> valid_modes{
        {QStringLiteral("command"), QStringLiteral("\\")},
        {QStringLiteral("math"), QStringLiteral("\\")},
        {QStringLiteral("fontFamily"), QStringLiteral("\\font ")},
        {QStringLiteral("defaultFontTarget"), QStringLiteral("\\defaultfont ")},
        {QStringLiteral("defaultFontScope"), QStringLiteral("\\defaultfont Latin ")},
        {QStringLiteral("defaultFontLanguage"), QStringLiteral("\\defaultfont Latin: ")},
        {QStringLiteral("defaultFontFamily"), QStringLiteral("\\defaultfont Latin:zh-Hans ")}};
    for (const auto& [mode, prefix] : valid_modes) {
        QVERIFY2(accepts(mode, prefix), qPrintable(error));
    }
    QVERIFY(!accepts(QStringLiteral("unknown"), QStringLiteral("\\")));
    QCOMPARE(error, QStringLiteral("layout.invalid_command_line"));
    QVERIFY(accepts(QStringLiteral("defaultFontScope"), QStringLiteral("\\defaultfont ")));

    for (const QString& field : {QStringLiteral("mode"), QStringLiteral("prefix"),
                                 QStringLiteral("cursor"), QStringLiteral("cursorUtf16")}) {
        QJsonObject missing_required =
            command_line(QStringLiteral("command"), QStringLiteral("\\"));
        missing_required.remove(field);
        QVERIFY2(!parse(missing_required),
                 qPrintable(QStringLiteral("缺少必填字段 %1 仍被接受").arg(field)));
        QCOMPARE(error, QStringLiteral("layout.invalid_command_line"));
    }
    for (const QString& field : {QStringLiteral("mode"), QStringLiteral("prefix"),
                                 QStringLiteral("cursor"), QStringLiteral("cursorUtf16")}) {
        QJsonObject wrong_type = command_line(QStringLiteral("command"), QStringLiteral("\\"));
        wrong_type.insert(field, true);
        QVERIFY2(!parse(wrong_type),
                 qPrintable(QStringLiteral("必填字段 %1 类型错误仍被接受").arg(field)));
        QCOMPARE(error, QStringLiteral("layout.invalid_command_line"));
    }
    QJsonObject mismatched_cursor = command_line(QStringLiteral("math"), QStringLiteral("\\"));
    mismatched_cursor.insert(QStringLiteral("cursorUtf16"), 0);
    QVERIFY(!parse(mismatched_cursor));
    QCOMPARE(error, QStringLiteral("layout.invalid_command_line"));
    QJsonObject omitted_scope_prefix =
        command_line(QStringLiteral("defaultFontScope"), QStringLiteral("\\defaultfont Latin "));
    omitted_scope_prefix.remove(QStringLiteral("prefix"));
    QVERIFY(!parse(omitted_scope_prefix));
    QCOMPARE(error, QStringLiteral("layout.invalid_command_line"));
}

#ifdef CARET_ENABLE_APP
void ShellLayoutSnapshotValidationTest::
    invalidLayoutSnapshotsAreRejectedWithoutReplacingPublishedPages() {
    auto runtime = caret::ffi::new_blank_document_runtime();
    const caret::ffi::JsonResult empty_result = caret::ffi::layout_snapshot_json(*runtime);
    QVERIFY(empty_result.status.code.empty());
    const rust::String& empty_snapshot = empty_result.json;
    QVERIFY(caret::install_layout_snapshot(
        QString::fromUtf8(empty_snapshot.data(), static_cast<qsizetype>(empty_snapshot.size()))));
    QVERIFY(caret::install_document_runtime(std::move(runtime)));

    caret::LayoutViewModel view_model;
    const QVariantMap inserted = view_model.insertText(QStringLiteral("snapshot validation"));
    QVERIFY2(inserted.value(QStringLiteral("valid")).toBool(),
             qPrintable(inserted.value(QStringLiteral("error")).toString()));
    const QVariantMap multibyte_text = view_model.insertText(QStringLiteral("中"));
    QVERIFY2(multibyte_text.value(QStringLiteral("valid")).toBool(),
             qPrintable(multibyte_text.value(QStringLiteral("error")).toString()));
    const caret::ffi::JsonResult current_result =
        caret::ffi::layout_snapshot_json(*caret::document_runtime());
    QVERIFY(current_result.status.code.empty());
    const rust::String& current_snapshot = current_result.json;
    const QJsonObject root =
        QJsonDocument::fromJson(
            QByteArray(current_snapshot.data(), static_cast<qsizetype>(current_snapshot.size())))
            .object();
    QVERIFY(!root.isEmpty());
    const QVariantList published_pages = view_model.pageLayouts();
    QVERIFY(!published_pages.isEmpty());

    const auto reject = [](const QJsonObject& invalid) {
        return !caret::install_layout_snapshot(
            QString::fromUtf8(QJsonDocument(invalid).toJson(QJsonDocument::Compact)));
    };
    QVERIFY(!caret::install_layout_snapshot(QStringLiteral("{invalid json")));
    QVERIFY(!caret::install_layout_snapshot(QStringLiteral("[]")));

    QVariantList structures;
    QString structure_error;
    const auto parse_structure = [&](const QJsonObject& entry) {
        return caret::layout_snapshot::parse_current_structure(QJsonArray{entry}, structures,
                                                               structure_error);
    };
    QJsonObject heading{{QStringLiteral("id"), QStringLiteral("heading-id")},
                        {QStringLiteral("kind"), QStringLiteral("heading")},
                        {QStringLiteral("level"), 2}};
    QVERIFY(parse_structure(heading));
    QCOMPARE(structures.first().toMap().value(QStringLiteral("level")).toInt(), 2);
    heading.remove(QStringLiteral("level"));
    QVERIFY(!parse_structure(heading));
    heading.insert(QStringLiteral("level"), 10);
    QVERIFY(!parse_structure(heading));
    heading.insert(QStringLiteral("level"), 1.5);
    QVERIFY(!parse_structure(heading));
    heading.insert(QStringLiteral("kind"), QStringLiteral("section"));
    QVERIFY(!parse_structure(heading));
    heading.remove(QStringLiteral("level"));
    QVERIFY(parse_structure(heading));
    heading.insert(QStringLiteral("label"), QStringLiteral("Section"));
    QVERIFY(!parse_structure(heading));

    QVariantMap parsed_command_line;
    QString command_line_error;
    const QJsonObject unicode_command_line{{QStringLiteral("active"), true},
                                           {QStringLiteral("mode"), QStringLiteral("fontFamily")},
                                           {QStringLiteral("prefix"), QStringLiteral("\\font ")},
                                           {QStringLiteral("query"), QStringLiteral("字")},
                                           {QStringLiteral("cursor"), 3},
                                           {QStringLiteral("cursorUtf16"), 7},
                                           {QStringLiteral("selected"), 0},
                                           {QStringLiteral("candidates"), QJsonArray{}}};
    QVERIFY(caret::layout_snapshot::parse_command_line_state(
        unicode_command_line, parsed_command_line, command_line_error));
    const QJsonObject math_command_line{{QStringLiteral("active"), true},
                                        {QStringLiteral("mode"), QStringLiteral("math")},
                                        {QStringLiteral("prefix"), QStringLiteral("\\")},
                                        {QStringLiteral("query"), QStringLiteral("alpha")},
                                        {QStringLiteral("cursor"), 5},
                                        {QStringLiteral("cursorUtf16"), 6},
                                        {QStringLiteral("selected"), 0},
                                        {QStringLiteral("candidates"), QJsonArray{}}};
    QVERIFY(caret::layout_snapshot::parse_command_line_state(math_command_line, parsed_command_line,
                                                             command_line_error));
    QCOMPARE(parsed_command_line.value(QStringLiteral("mode")).toString(), QStringLiteral("math"));
    for (const auto& [mode, prefix] :
         {std::pair{std::string_view("command"), std::string_view("\\")},
          std::pair{std::string_view("math"), std::string_view("\\")},
          std::pair{std::string_view("fontFamily"), std::string_view("\\font ")},
          std::pair{std::string_view("defaultFontTarget"), std::string_view("\\defaultfont ")},
          std::pair{std::string_view("defaultFontScope"), std::string_view("\\defaultfont Latin ")},
          std::pair{std::string_view("defaultFontLanguage"),
                    std::string_view("\\defaultfont Latin: ")},
          std::pair{std::string_view("defaultFontFamily"),
                    std::string_view("\\defaultfont Latin:zh-Hans ")}}) {
        QVERIFY(caret::ffi::command_line_wire_valid(rust::Str(mode.data(), mode.size()),
                                                    rust::Str(prefix.data(), prefix.size())));
    }
    QVERIFY(!caret::ffi::command_line_wire_valid(rust::Str("unknown", 7), rust::Str("\\", 1)));
    QVERIFY(caret::page_rect_validation::valid_coordinates(90.0, 10.0, 120.0, 30.0));
    QVERIFY(!caret::page_rect_validation::within_page(120.0, 30.0, 100.0, 100.0));
    QVERIFY(caret::page_rect_validation::within_page(90.0, 30.0, 100.0, 100.0));
    QJsonObject invalid_command_prefix = unicode_command_line;
    invalid_command_prefix.insert(QStringLiteral("prefix"), QStringLiteral("\\"));
    QVERIFY(!caret::layout_snapshot::parse_command_line_state(
        invalid_command_prefix, parsed_command_line, command_line_error));
    QJsonObject invalid_command_cursor = unicode_command_line;
    invalid_command_cursor.insert(QStringLiteral("cursorUtf16"), 6);
    QVERIFY(!caret::layout_snapshot::parse_command_line_state(
        invalid_command_cursor, parsed_command_line, command_line_error));
    for (const QString& field : {QStringLiteral("mode"), QStringLiteral("prefix"),
                                 QStringLiteral("cursor"), QStringLiteral("cursorUtf16")}) {
        QJsonObject missing_command_line_field = root;
        QJsonObject command_line = root.value(QStringLiteral("commandLine")).toObject();
        command_line.remove(field);
        missing_command_line_field.insert(QStringLiteral("commandLine"), command_line);
        QVERIFY2(reject(missing_command_line_field), qPrintable(field));
    }
    QJsonObject snapshot_without_command_line = root;
    snapshot_without_command_line.remove(QStringLiteral("commandLine"));
    caret::layout_snapshot::ParsedLayoutSnapshot parsed_without_command_line;
    QString without_command_line_error;
    QVERIFY(caret::layout_snapshot::parse(QJsonDocument(snapshot_without_command_line),
                                          parsed_without_command_line, without_command_line_error));
    QCOMPARE(parsed_without_command_line.command_line.value(QStringLiteral("mode")).toString(),
             QStringLiteral("command"));
    QCOMPARE(parsed_without_command_line.command_line.value(QStringLiteral("prefix")).toString(),
             QStringLiteral("\\"));
    QCOMPARE(parsed_without_command_line.command_line.value(QStringLiteral("cursorUtf16")).toInt(),
             1);

    QJsonObject invalid_partial = root;
    invalid_partial.insert(QStringLiteral("partial"), QStringLiteral("yes"));
    QVERIFY(reject(invalid_partial));

    QJsonObject invalid_preview = root;
    invalid_preview.insert(QStringLiteral("compositionPreview"), true);
    QVERIFY(reject(invalid_preview));

    QJsonObject invalid_generation = root;
    invalid_generation.insert(QStringLiteral("documentGeneration"), 3);
    QVERIFY(reject(invalid_generation));
    QJsonObject invalid_font_generation = root;
    invalid_font_generation.insert(QStringLiteral("fontGeneration"), QStringLiteral("invalid"));
    QVERIFY(reject(invalid_font_generation));

    QJsonObject math_font_warning = root;
    math_font_warning.insert(
        QStringLiteral("mathFontDiagnostic"),
        QJsonObject{
            {QStringLiteral("code"), QStringLiteral("math.font.family_missing")},
            {QStringLiteral("requestedFamily"), QStringLiteral("Unavailable Math Family")}});
    QJsonObject invalid_math_font_warning = root;
    invalid_math_font_warning.insert(QStringLiteral("mathFontDiagnostic"), QStringLiteral("bad"));
    QVERIFY(reject(invalid_math_font_warning));
    QJsonObject invalid_text_diagnostics = root;
    invalid_text_diagnostics.insert(QStringLiteral("textDiagnostics"),
                                    QJsonArray{QJsonObject{{QStringLiteral("nodeId"), 1}}});
    QVERIFY(reject(invalid_text_diagnostics));

    QJsonObject invalid_margins = root;
    QJsonObject margins = root.value(QStringLiteral("marginsPt")).toObject();
    margins.insert(QStringLiteral("top"), -1.0);
    invalid_margins.insert(QStringLiteral("marginsPt"), margins);
    QVERIFY(reject(invalid_margins));

    QJsonObject invalid_paragraph = root;
    QJsonArray paragraphs = root.value(QStringLiteral("paragraphs")).toArray();
    QJsonObject paragraph = paragraphs.first().toObject();
    paragraph.insert(QStringLiteral("lines"), QJsonArray{});
    paragraphs.replace(0, paragraph);
    invalid_paragraph.insert(QStringLiteral("paragraphs"), paragraphs);
    QVERIFY(reject(invalid_paragraph));

    QJsonObject invalid_paragraph_item = root;
    invalid_paragraph_item.insert(QStringLiteral("paragraphs"), QJsonArray{QStringLiteral("bad")});
    QVERIFY(reject(invalid_paragraph_item));
    QJsonObject invalid_paragraph_list = root;
    invalid_paragraph_list.insert(QStringLiteral("paragraphs"), QStringLiteral("bad"));
    QVERIFY(reject(invalid_paragraph_list));

    QJsonObject duplicate_paragraph = root;
    const QJsonObject valid_paragraph =
        root.value(QStringLiteral("paragraphs")).toArray().first().toObject();
    duplicate_paragraph.insert(QStringLiteral("paragraphs"),
                               QJsonArray{valid_paragraph, valid_paragraph});
    QVERIFY(reject(duplicate_paragraph));

    QJsonObject invalid_line = root;
    paragraphs = root.value(QStringLiteral("paragraphs")).toArray();
    paragraph = paragraphs.first().toObject();
    paragraph.insert(QStringLiteral("lines"), QJsonArray{QStringLiteral("bad")});
    paragraphs.replace(0, paragraph);
    invalid_line.insert(QStringLiteral("paragraphs"), paragraphs);
    QVERIFY(reject(invalid_line));

    QJsonObject producer_line_ranges = root;
    paragraphs = root.value(QStringLiteral("paragraphs")).toArray();
    paragraph = paragraphs.first().toObject();
    QJsonArray lines = paragraph.value(QStringLiteral("lines")).toArray();
    QJsonObject line = lines.first().toObject();
    line.insert(QStringLiteral("sourceStart"), 1);
    line.insert(QStringLiteral("consumedStart"), 1);
    lines.replace(0, line);
    paragraph.insert(QStringLiteral("lines"), lines);
    paragraphs.replace(0, paragraph);
    producer_line_ranges.insert(QStringLiteral("paragraphs"), paragraphs);
    caret::layout_snapshot::ParsedLayoutSnapshot parsed_layout;
    QString layout_error;
    QVERIFY(caret::layout_snapshot::parse(QJsonDocument(producer_line_ranges), parsed_layout,
                                          layout_error));

    QJsonObject invalid_utf8_boundary = root;
    paragraphs = root.value(QStringLiteral("paragraphs")).toArray();
    paragraph = paragraphs.first().toObject();
    lines = paragraph.value(QStringLiteral("lines")).toArray();
    line = lines.first().toObject();
    const qsizetype utf8_size = paragraph.value(QStringLiteral("text")).toString().toUtf8().size();
    line.insert(QStringLiteral("sourceEnd"), static_cast<qint64>(utf8_size - 1));
    lines.replace(0, line);
    paragraph.insert(QStringLiteral("lines"), lines);
    paragraphs.replace(0, paragraph);
    invalid_utf8_boundary.insert(QStringLiteral("paragraphs"), paragraphs);
    QVERIFY(reject(invalid_utf8_boundary));

    QJsonObject producer_line_geometry = root;
    paragraphs = root.value(QStringLiteral("paragraphs")).toArray();
    paragraph = paragraphs.first().toObject();
    lines = paragraph.value(QStringLiteral("lines")).toArray();
    line = lines.first().toObject();
    line.insert(QStringLiteral("topPt"), 1.0);
    lines.replace(0, line);
    paragraph.insert(QStringLiteral("lines"), lines);
    paragraphs.replace(0, paragraph);
    producer_line_geometry.insert(QStringLiteral("paragraphs"), paragraphs);
    QVERIFY(caret::layout_snapshot::parse(QJsonDocument(producer_line_geometry), parsed_layout,
                                          layout_error));

    QJsonObject invalid_page = root;
    QJsonArray pages = root.value(QStringLiteral("pages")).toArray();
    QJsonObject page = pages.first().toObject();
    page.insert(QStringLiteral("widthPt"), 0.0);
    pages.replace(0, page);
    invalid_page.insert(QStringLiteral("pages"), pages);
    QVERIFY(reject(invalid_page));

    QJsonObject invalid_pages = root;
    invalid_pages.insert(QStringLiteral("pages"), QStringLiteral("bad"));
    QVERIFY(reject(invalid_pages));

    QJsonObject invalid_page_item = root;
    invalid_page_item.insert(QStringLiteral("pages"), QJsonArray{QStringLiteral("bad")});
    QVERIFY(reject(invalid_page_item));

    QJsonObject invalid_fragment = root;
    pages = root.value(QStringLiteral("pages")).toArray();
    page = pages.first().toObject();
    page.insert(QStringLiteral("fragments"), QJsonArray{QJsonObject{}});
    pages.replace(0, page);
    invalid_fragment.insert(QStringLiteral("pages"), pages);
    QVERIFY(reject(invalid_fragment));

    QJsonObject invalid_content_margins = root;
    pages = root.value(QStringLiteral("pages")).toArray();
    page = pages.first().toObject();
    page.insert(QStringLiteral("widthPt"), 100.0);
    pages.replace(0, page);
    invalid_content_margins.insert(QStringLiteral("pages"), pages);
    QVERIFY(reject(invalid_content_margins));

    QJsonObject invalid_selection = root;
    invalid_selection.insert(QStringLiteral("selectionRects"),
                             QJsonArray{QJsonObject{{QStringLiteral("pageIndex"), 99}}});
    QVERIFY(reject(invalid_selection));
    QJsonObject invalid_selection_list = root;
    invalid_selection_list.insert(QStringLiteral("selectionRects"), QStringLiteral("bad"));
    QVERIFY(reject(invalid_selection_list));
    QJsonObject invalid_table_guidelines = root;
    invalid_table_guidelines.insert(QStringLiteral("tableGuidelines"),
                                    QJsonArray{QJsonObject{{QStringLiteral("pageIndex"), 0},
                                                           {QStringLiteral("x0Pt"), 10.0},
                                                           {QStringLiteral("y0Pt"), 10.0},
                                                           {QStringLiteral("x1Pt"), 5.0},
                                                           {QStringLiteral("y1Pt"), 20.0}}});
    QVERIFY(reject(invalid_table_guidelines));
    QJsonObject invalid_table_guideline_list = root;
    invalid_table_guideline_list.insert(QStringLiteral("tableGuidelines"), QStringLiteral("bad"));
    QVERIFY(reject(invalid_table_guideline_list));
    QJsonObject valid_table_guidelines = root;
    valid_table_guidelines.insert(QStringLiteral("tableGuidelines"),
                                  QJsonArray{QJsonObject{{QStringLiteral("pageIndex"), 0},
                                                         {QStringLiteral("x0Pt"), 10.0},
                                                         {QStringLiteral("y0Pt"), 10.0},
                                                         {QStringLiteral("x1Pt"), 20.0},
                                                         {QStringLiteral("y1Pt"), 20.0}}});
    QVERIFY(!reject(valid_table_guidelines));
    QJsonObject invalid_composition_rectangles = root;
    invalid_composition_rectangles.insert(QStringLiteral("compositionRects"),
                                          QJsonArray{QStringLiteral("bad")});
    QVERIFY(reject(invalid_composition_rectangles));

    QJsonObject missing_input_context = root;
    missing_input_context.remove(QStringLiteral("inputMethodContext"));
    QVERIFY(reject(missing_input_context));
    QJsonObject invalid_input_context = root;
    invalid_input_context.insert(
        QStringLiteral("inputMethodContext"),
        QJsonObject{{QStringLiteral("surroundingText"), QStringLiteral("a")},
                    {QStringLiteral("cursorPosition"), 2},
                    {QStringLiteral("anchorPosition"), 0},
                    {QStringLiteral("enabled"), true}});
    QVERIFY(reject(invalid_input_context));
    QJsonObject invalid_input_context_enabled = root;
    invalid_input_context_enabled.insert(
        QStringLiteral("inputMethodContext"),
        QJsonObject{{QStringLiteral("surroundingText"), QStringLiteral("a")},
                    {QStringLiteral("cursorPosition"), 0},
                    {QStringLiteral("anchorPosition"), 0},
                    {QStringLiteral("enabled"), QStringLiteral("true")}});
    QVERIFY(reject(invalid_input_context_enabled));
    QJsonObject missing_input_context_enabled = root;
    missing_input_context_enabled.insert(
        QStringLiteral("inputMethodContext"),
        QJsonObject{{QStringLiteral("surroundingText"), QStringLiteral("a")},
                    {QStringLiteral("cursorPosition"), 0},
                    {QStringLiteral("anchorPosition"), 0}});
    QVERIFY(reject(missing_input_context_enabled));
    QJsonObject invalid_input_context_prefer_latin = root;
    QJsonObject invalid_prefer_latin_context =
        root.value(QStringLiteral("inputMethodContext")).toObject();
    invalid_prefer_latin_context.insert(QStringLiteral("preferLatin"), QStringLiteral("true"));
    invalid_input_context_prefer_latin.insert(QStringLiteral("inputMethodContext"),
                                              invalid_prefer_latin_context);
    QVERIFY(reject(invalid_input_context_prefer_latin));
    QJsonObject missing_input_context_prefer_latin = root;
    QJsonObject missing_prefer_latin_context =
        root.value(QStringLiteral("inputMethodContext")).toObject();
    missing_prefer_latin_context.remove(QStringLiteral("preferLatin"));
    missing_input_context_prefer_latin.insert(QStringLiteral("inputMethodContext"),
                                              missing_prefer_latin_context);
    QVERIFY(reject(missing_input_context_prefer_latin));
    QJsonObject invalid_input_context_latin_only = root;
    QJsonObject invalid_latin_only_context =
        root.value(QStringLiteral("inputMethodContext")).toObject();
    invalid_latin_only_context.insert(QStringLiteral("latinOnly"), QStringLiteral("true"));
    invalid_input_context_latin_only.insert(QStringLiteral("inputMethodContext"),
                                            invalid_latin_only_context);
    QVERIFY(reject(invalid_input_context_latin_only));
    QJsonObject missing_input_context_latin_only = root;
    QJsonObject missing_latin_only_context =
        root.value(QStringLiteral("inputMethodContext")).toObject();
    missing_latin_only_context.remove(QStringLiteral("latinOnly"));
    missing_input_context_latin_only.insert(QStringLiteral("inputMethodContext"),
                                            missing_latin_only_context);
    QVERIFY(reject(missing_input_context_latin_only));
    const caret::LayoutViewModel after_rejections;
    QCOMPARE(after_rejections.pageLayouts(), published_pages);
    QCOMPARE(after_rejections.paragraphLayouts(), view_model.paragraphLayouts());
}
#endif
