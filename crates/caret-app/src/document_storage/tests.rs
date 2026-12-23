//! 验证文档存储、读写失败和原子替换。

use super::{DocumentStorage, DocumentStorageError, DocumentWriteBatch};
use caret_doc::{CdocFile, Document, DocumentError};
use std::fs;
use std::path::Path;

#[test]
fn open_failures_distinguish_file_access_from_invalid_document_contents()
-> Result<(), Box<dyn std::error::Error>> {
    let root = std::env::temp_dir().join(format!(
        "caret-document-storage-open-errors-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root)?;
    let path = root.join("document.cdoc");
    let Err(missing) = DocumentStorage.open_file(&path) else {
        panic!("missing file should not open");
    };
    assert!(matches!(missing, DocumentStorageError::Io(_)));
    assert!(
        missing
            .to_string()
            .starts_with("document.storage_access_error:")
    );

    fs::write(&path, b"not a document")?;
    let Err(invalid) = DocumentStorage.open_file(&path) else {
        panic!("invalid document contents should not open");
    };
    assert!(matches!(
        invalid,
        DocumentStorageError::Document(DocumentError::InvalidJson(_))
    ));
    assert!(invalid.to_string().starts_with("cdoc.invalid_json:"));
    assert_eq!(fs::read(&path)?, b"not a document");
    fs::remove_dir_all(root)?;
    Ok(())
}

#[test]
fn save_rejects_paths_without_a_target_filename_or_explicit_parent()
-> Result<(), Box<dyn std::error::Error>> {
    let file = CdocFile::new(Document::blank())?;
    let Err(missing_parent) = DocumentStorage.save_file(Path::new("document.cdoc"), &file) else {
        panic!("relative target without a parent should not save");
    };
    assert!(matches!(
        missing_parent,
        DocumentStorageError::MissingParent
    ));
    assert_eq!(
        missing_parent.to_string(),
        "document.storage_missing_parent"
    );

    let Err(missing_name) = DocumentStorage.save_file(Path::new("unused/.."), &file) else {
        panic!("target without a filename should not save");
    };
    assert!(matches!(
        missing_name,
        DocumentStorageError::MissingFileName
    ));
    assert_eq!(
        missing_name.to_string(),
        "document.storage_missing_filename"
    );
    Ok(())
}

#[test]
fn snapshot_write_validates_before_replacing_and_round_trips()
-> Result<(), Box<dyn std::error::Error>> {
    let root = std::env::temp_dir().join(format!(
        "caret-document-storage-snapshot-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root)?;
    let path = root.join("document.cdoc");
    let file = CdocFile::new(caret_doc::Document::blank())?;
    let bytes = file.to_bytes()?;

    DocumentStorage.save_snapshot(&path, &bytes)?;
    assert_eq!(DocumentStorage.read_file_bytes(&path)?, bytes);
    assert!(matches!(
        DocumentStorage.open_file(&path)?,
        caret_doc::OpenedDocument::Editable(_)
    ));

    let Err(invalid) = DocumentStorage.save_snapshot(&path, b"invalid") else {
        panic!("invalid bytes must not replace the existing document");
    };
    assert!(matches!(
        invalid,
        DocumentStorageError::Document(DocumentError::InvalidJson(_))
    ));
    assert_eq!(DocumentStorage.read_file_bytes(&path)?, bytes);
    let mut invalid_schema: serde_json::Value = serde_json::from_slice(&bytes)?;
    invalid_schema["document"]["body"][0]["vendorParagraph"] = serde_json::json!(true);
    let invalid_schema = serde_json::to_vec(&invalid_schema)?;
    assert!(matches!(
        DocumentStorage.save_snapshot(&path, &invalid_schema),
        Err(DocumentStorageError::Document(
            DocumentError::InvalidDocument(_)
        ))
    ));
    assert_eq!(DocumentStorage.read_file_bytes(&path)?, bytes);
    fs::remove_dir_all(root)?;
    Ok(())
}

#[test]
fn checked_snapshot_rejects_external_changes_and_preserves_local_bytes()
-> Result<(), Box<dyn std::error::Error>> {
    let root = std::env::temp_dir().join(format!(
        "caret-document-storage-conflict-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root)?;
    let path = root.join("document.cdoc");
    let initial = CdocFile::new(Document::blank())?.to_bytes()?;
    let local = CdocFile::new(Document::blank())?.to_bytes()?;
    DocumentStorage.save_snapshot(&path, &initial)?;
    let baseline = crate::document_session::content_digest(&initial);
    fs::write(&path, b"external edit")?;
    let Err(error) = DocumentStorage.save_snapshot_if_unchanged(&path, &local, &baseline) else {
        panic!("external bytes must not be overwritten");
    };
    assert!(matches!(error, DocumentStorageError::ExternalConflict));
    assert_eq!(fs::read(&path)?, b"external edit");
    fs::remove_dir_all(root)?;
    Ok(())
}

#[test]
fn batch_snapshot_accepts_the_previous_successful_app_write()
-> Result<(), Box<dyn std::error::Error>> {
    let root = std::env::temp_dir().join(format!(
        "caret-document-storage-queued-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root)?;
    let path = root.join("document.cdoc");
    let initial = CdocFile::new(Document::blank())?.to_bytes()?;
    let mut queued_document = Document::blank();
    queued_document.global_settings.default_language = Some("en".to_owned());
    let queued = CdocFile::new(queued_document)?.to_bytes()?;
    let local = CdocFile::new(Document::blank())?.to_bytes()?;
    let baseline = crate::document_session::content_digest(&initial);
    let batch = DocumentWriteBatch::default();

    fs::write(&path, &initial)?;
    DocumentStorage.save_snapshot_in_batch(&batch, &path, &queued, &baseline)?;
    DocumentStorage.save_snapshot_in_batch(&batch, &path, &local, &baseline)?;
    assert_eq!(fs::read(&path)?, local);
    fs::remove_dir_all(root)?;
    Ok(())
}

#[test]
fn save_batch_uses_last_success_after_an_intermediate_write_fails()
-> Result<(), Box<dyn std::error::Error>> {
    let root = std::env::temp_dir().join(format!(
        "caret-document-storage-batch-failure-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root)?;
    let path = root.join("document.cdoc");
    let initial = CdocFile::new(Document::blank())?.to_bytes()?;
    let mut b_document = Document::blank();
    b_document.global_settings.default_language = Some("en".to_owned());
    let b = CdocFile::new(b_document)?.to_bytes()?;
    let mut d_document = Document::blank();
    d_document.global_settings.default_language = Some("zh-Hans".to_owned());
    let d = CdocFile::new(d_document)?.to_bytes()?;
    let batch = DocumentWriteBatch::default();
    let baseline = crate::document_session::content_digest(&initial);

    fs::write(&path, &initial)?;
    DocumentStorage.save_snapshot_in_batch(&batch, &path, &b, &baseline)?;
    let failed = DocumentStorage.save_snapshot_in_batch(&batch, &path, b"invalid", &baseline);
    assert!(matches!(
        failed,
        Err(DocumentStorageError::Document(DocumentError::InvalidJson(
            _
        )))
    ));
    DocumentStorage.save_snapshot_in_batch(&batch, &path, &d, &baseline)?;
    assert_eq!(fs::read(&path)?, d);
    fs::remove_dir_all(root)?;
    Ok(())
}

#[test]
fn save_batch_rejects_external_reversion_to_the_opened_baseline()
-> Result<(), Box<dyn std::error::Error>> {
    let root = std::env::temp_dir().join(format!(
        "caret-document-storage-batch-external-reversion-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root)?;
    let path = root.join("document.cdoc");
    let initial = CdocFile::new(Document::blank())?.to_bytes()?;
    let mut b_document = Document::blank();
    b_document.global_settings.default_language = Some("en".to_owned());
    let b = CdocFile::new(b_document)?.to_bytes()?;
    let mut d_document = Document::blank();
    d_document.global_settings.default_language = Some("zh-Hans".to_owned());
    let d = CdocFile::new(d_document)?.to_bytes()?;
    let batch = DocumentWriteBatch::default();
    let baseline = crate::document_session::content_digest(&initial);

    fs::write(&path, &initial)?;
    DocumentStorage.save_snapshot_in_batch(&batch, &path, &b, &baseline)?;
    fs::write(&path, &initial)?;
    let error = match DocumentStorage.save_snapshot_in_batch(&batch, &path, &d, &baseline) {
        Ok(_) => return Err("external restoration was overwritten".into()),
        Err(error) => error,
    };
    assert!(matches!(error, DocumentStorageError::ExternalConflict));
    assert_eq!(fs::read(&path)?, initial);
    fs::remove_dir_all(root)?;
    Ok(())
}

#[test]
fn implicit_save_can_follow_a_successful_save_as_to_its_in_flight_target()
-> Result<(), Box<dyn std::error::Error>> {
    let root = std::env::temp_dir().join(format!(
        "caret-document-storage-save-as-batch-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root)?;
    let path = root.join("save-as.cdoc");
    let existing_target = CdocFile::new(Document::blank())?.to_bytes()?;
    let mut save_as_document = Document::blank();
    save_as_document.global_settings.default_language = Some("en".to_owned());
    let save_as = CdocFile::new(save_as_document)?.to_bytes()?;
    let mut implicit_document = Document::blank();
    implicit_document.global_settings.default_language = Some("zh-Hans".to_owned());
    let implicit = CdocFile::new(implicit_document)?.to_bytes()?;
    let batch = DocumentWriteBatch::default();
    let source_baseline = crate::document_session::content_digest(b"different source file");

    fs::write(&path, existing_target)?;
    DocumentStorage.save_snapshot_unconditionally_in_batch(&batch, &path, &save_as)?;
    DocumentStorage.save_snapshot_in_batch(&batch, &path, &implicit, &source_baseline)?;
    assert_eq!(fs::read(&path)?, implicit);
    fs::remove_dir_all(root)?;
    Ok(())
}

#[test]
fn checked_snapshot_distinguishes_missing_target_from_replaceable_conflict()
-> Result<(), Box<dyn std::error::Error>> {
    let root = std::env::temp_dir().join(format!(
        "caret-document-storage-missing-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root)?;
    let path = root.join("removed.cdoc");
    let bytes = CdocFile::new(Document::blank())?.to_bytes()?;
    let error = match DocumentStorage.save_snapshot_if_unchanged(&path, &bytes, "old-digest") {
        Ok(_) => return Err(std::io::Error::other("missing target was recreated").into()),
        Err(error) => error,
    };
    assert!(matches!(
        error,
        DocumentStorageError::ExternalTargetUnavailable(std::io::ErrorKind::NotFound)
    ));
    assert!(!path.exists());
    fs::remove_dir_all(root)?;
    Ok(())
}

#[test]
fn directory_sync_failure_commits_updates_batch_digest_and_reports_warning()
-> Result<(), Box<dyn std::error::Error>> {
    let root = std::env::temp_dir().join(format!(
        "caret-document-storage-sync-warning-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root)?;
    let path = root.join("document.cdoc");
    let initial = CdocFile::new(Document::blank())?.to_bytes()?;
    let mut updated_doc = Document::blank();
    updated_doc.global_settings.default_language = Some("en".to_owned());
    let updated = CdocFile::new(updated_doc)?.to_bytes()?;
    let mut followup_doc = Document::blank();
    followup_doc.global_settings.default_language = Some("zh-Hans".to_owned());
    let followup = CdocFile::new(followup_doc)?.to_bytes()?;
    let baseline = crate::document_session::content_digest(&initial);
    let batch = DocumentWriteBatch::default();

    fs::write(&path, &initial)?;
    let outcome = DocumentStorage.save_snapshot_in_batch_with(
        &batch,
        &path,
        &updated,
        &baseline,
        |p, b| {
            crate::storage::atomic_file::write_with(p, b, std::io::Write::write_all, |_| {
                Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "injected directory sync failure",
                ))
            })
        },
    )?;
    let warning = outcome
        .durability_warning
        .ok_or("expected durability warning after directory sync failure")?;
    assert!(warning.starts_with("document.storage_durability_warning:"));
    assert_eq!(fs::read(&path)?, updated);

    // 提交后的批次摘要已更新，后续保存不应误报外部冲突。
    let next = DocumentStorage.save_snapshot_in_batch(&batch, &path, &followup, &baseline)?;
    assert!(next.durability_warning.is_none());
    assert_eq!(fs::read(&path)?, followup);
    fs::remove_dir_all(root)?;
    Ok(())
}

#[test]
fn pre_rename_write_failure_preserves_target_and_batch_digest()
-> Result<(), Box<dyn std::error::Error>> {
    let root = std::env::temp_dir().join(format!(
        "caret-document-storage-pre-rename-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root)?;
    let path = root.join("document.cdoc");
    let initial = CdocFile::new(Document::blank())?.to_bytes()?;
    let mut failed_doc = Document::blank();
    failed_doc.global_settings.default_language = Some("en".to_owned());
    let failed_bytes = CdocFile::new(failed_doc)?.to_bytes()?;
    let mut followup_doc = Document::blank();
    followup_doc.global_settings.default_language = Some("zh-Hans".to_owned());
    let followup = CdocFile::new(followup_doc)?.to_bytes()?;
    let baseline = crate::document_session::content_digest(&initial);
    let batch = DocumentWriteBatch::default();

    fs::write(&path, &initial)?;
    let result = DocumentStorage.save_snapshot_in_batch_with(
        &batch,
        &path,
        &failed_bytes,
        &baseline,
        |p, b| {
            crate::storage::atomic_file::write_with(
                p,
                b,
                |file, payload| {
                    std::io::Write::write_all(file, &payload[..5])?;
                    Err(std::io::Error::new(
                        std::io::ErrorKind::WriteZero,
                        "injected write failure",
                    ))
                },
                |_| Ok(()),
            )
        },
    );
    assert!(matches!(result, Err(DocumentStorageError::Io(_))));
    assert_eq!(fs::read(&path)?, initial);

    // 替换前失败未推进批次摘要，后续基于原基线的保存仍可成功。
    let next = DocumentStorage.save_snapshot_in_batch(&batch, &path, &followup, &baseline)?;
    assert!(next.durability_warning.is_none());
    assert_eq!(fs::read(&path)?, followup);
    fs::remove_dir_all(root)?;
    Ok(())
}

#[test]
fn trusted_snapshot_batch_write_advances_digest_and_rejects_external_conflict()
-> Result<(), Box<dyn std::error::Error>> {
    let root = std::env::temp_dir().join(format!(
        "caret-document-storage-trusted-batch-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root)?;
    let path = root.join("document.cdoc");
    let mut service = crate::document_session::DocumentSessionService::new_blank()?;
    let first = service.prepare_save_snapshot()?;
    let baseline = first.content_digest().to_owned();
    DocumentStorage.save_trusted_snapshot(&path, first.payload())?;

    let batch = DocumentWriteBatch::default();
    service.view_mut().insert_text_json("v2".to_owned())?;
    let second = service.prepare_save_snapshot()?;
    assert_ne!(second.content_digest(), first.content_digest());
    DocumentStorage.save_trusted_snapshot_in_batch(&batch, &path, second.payload(), &baseline)?;
    assert_eq!(fs::read(&path)?, second.bytes());

    service.view_mut().insert_text_json("-v3".to_owned())?;
    let third = service.prepare_save_snapshot()?;
    assert_ne!(third.content_digest(), second.content_digest());
    // 外部修改目标后，受信写入仍须按批次基线拒绝覆盖。
    let external = b"external".to_vec();
    fs::write(&path, &external)?;
    assert!(matches!(
        DocumentStorage.save_trusted_snapshot_in_batch(&batch, &path, third.payload(), &baseline),
        Err(DocumentStorageError::ExternalConflict)
    ));
    assert_eq!(fs::read(&path)?, external);

    // 显式无条件覆盖会写入并记录预计算摘要作为新基线。
    DocumentStorage.save_trusted_snapshot_unconditionally_in_batch(
        &batch,
        &path,
        third.payload(),
    )?;
    assert_eq!(fs::read(&path)?, third.bytes());
    service.view_mut().insert_text_json("-v4".to_owned())?;
    let fourth = service.prepare_save_snapshot()?;
    assert_ne!(fourth.content_digest(), third.content_digest());
    DocumentStorage.save_trusted_snapshot_in_batch(&batch, &path, fourth.payload(), "stale")?;
    assert_eq!(fs::read(&path)?, fourth.bytes());

    fs::remove_dir_all(root)?;
    Ok(())
}

#[test]
fn trusted_snapshot_write_preserves_durability_warning() -> Result<(), Box<dyn std::error::Error>> {
    let root = std::env::temp_dir().join(format!(
        "caret-document-storage-trusted-durability-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root)?;
    let path = root.join("document.cdoc");
    let mut service = crate::document_session::DocumentSessionService::new_blank()?;
    let initial = service.prepare_save_snapshot()?;
    let baseline = initial.content_digest().to_owned();
    fs::write(&path, initial.bytes())?;

    let next = service.prepare_save_snapshot()?;
    let batch = DocumentWriteBatch::default();
    let outcome = DocumentStorage.save_trusted_snapshot_in_batch_with(
        &batch,
        &path,
        next.payload(),
        &baseline,
        |p, b| {
            crate::storage::atomic_file::write_with(p, b, std::io::Write::write_all, |_| {
                Err(std::io::Error::new(
                    std::io::ErrorKind::Unsupported,
                    "dir sync unsupported",
                ))
            })
        },
    )?;
    assert!(
        outcome
            .durability_warning
            .as_deref()
            .is_some_and(|w| w.contains("document.storage_durability_warning"))
    );
    assert_eq!(fs::read(&path)?, next.bytes());

    fs::remove_dir_all(root)?;
    Ok(())
}
