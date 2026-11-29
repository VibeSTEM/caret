// 将文档保存路径转换为 Qt 文件对话框使用的路径。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

#include "document_path_adapter.hpp"

#include <QDir>
#include <QFileInfo>
#include <QObject>
#include <QStandardPaths>
#include <QString>
#include <QUrl>
#include <qstringliteral.h>

namespace caret {
namespace {

QString prepare_save_directory(const QString& documents_directory) {
    if (documents_directory.isEmpty()) {
        return {};
    }
    const QString directory = QDir(documents_directory).filePath(QStringLiteral("caret"));
    return QDir().mkpath(directory) ? directory : QString{};
}

} // namespace

DocumentPathAdapter::DocumentPathAdapter(QObject* parent) : QObject(parent) {}

QUrl DocumentPathAdapter::defaultSaveFileUrl() const {
    const QString documents = QStandardPaths::writableLocation(QStandardPaths::DocumentsLocation);
    return defaultSaveFileUrlIn(documents);
}

QUrl DocumentPathAdapter::defaultSaveFileUrlIn(const QString& documents_directory) const {
    const QString directory = prepare_save_directory(documents_directory);
    if (directory.isEmpty()) {
        return {};
    }
    const QDir save_directory(directory);
    const QString base_name = QStringLiteral("Untitled");
    const QString suffix = QStringLiteral("cdoc");
    QString candidate = save_directory.filePath(base_name + u'.' + suffix);
    for (quint64 index = 1; QFileInfo::exists(candidate); ++index) {
        candidate =
            save_directory.filePath(base_name + u'-' + QString::number(index) + u'.' + suffix);
    }
    return QUrl::fromLocalFile(candidate);
}

QUrl DocumentPathAdapter::recoveryExportFileUrl(const QString& original_path) const {
    const QString documents = QStandardPaths::writableLocation(QStandardPaths::DocumentsLocation);
    return recoveryExportFileUrlIn(documents, QFileInfo(original_path));
}

QUrl DocumentPathAdapter::recoveryExportFileUrlIn(const QString& documents_directory,
                                                  const QFileInfo& original_file) const {
    const QString directory = prepare_save_directory(documents_directory);
    if (directory.isEmpty()) {
        return {};
    }
    const QString original_name = original_file.fileName();
    const QString backup_name = original_name.isEmpty() ? QStringLiteral("Caret.backup")
                                                        : original_name + QStringLiteral(".backup");
    return QUrl::fromLocalFile(QDir(directory).filePath(backup_name));
}

QUrl DocumentPathAdapter::localFileUrl(const QString& path) const {
    return path.isEmpty() ? QUrl{} : QUrl::fromLocalFile(path);
}

QString DocumentPathAdapter::localFilePath(const QUrl& url) const {
    return url.isLocalFile() ? url.toLocalFile() : QString{};
}

} // namespace caret
