//! 文档生命周期策略组合的回归测试。

use super::{
    AutoSavePreferenceIntent::{CancelPath, Disable, Enable, Startup, Sync},
    AutoSavePreferenceOutcome::{Changed, ChoosePath, Unchanged},
    DocumentLifecycleDeadline, DocumentLifecycleService,
};
use crate::document_session::DocumentSessionService;
use crate::settings::SettingsRuntime;
use std::path::Path;
use std::time::Duration;

#[cfg_attr(miri, ignore = "Miri 不支持 pest/stacker 使用的外部汇编栈指针")]
#[test]
fn only_the_current_path_save_can_enable_autosave() -> Result<(), String> {
    let path = std::env::temp_dir().join(format!(
        "caret-autosave-attempt-{}.json",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&path);
    let mut settings = SettingsRuntime::open(path.clone());
    let mut session = DocumentSessionService::new_blank()?;
    let mut lifecycle = DocumentLifecycleService::new(session.session_generation());
    assert_eq!(
        lifecycle.auto_save_preference(&session, &mut settings, Enable, Duration::ZERO)?,
        ChoosePath
    );
    assert_eq!(
        lifecycle.auto_save_preference(&session, &mut settings, Enable, Duration::ZERO)?,
        Unchanged
    );
    let first = lifecycle
        .begin_auto_save_path()
        .ok_or("missing first path attempt")?;
    assert!(lifecycle.begin_auto_save_path().is_none());
    assert_eq!(
        lifecycle.auto_save_preference(&session, &mut settings, Disable, Duration::ZERO)?,
        Unchanged
    );
    assert_eq!(
        lifecycle.auto_save_preference(&session, &mut settings, Enable, Duration::ZERO)?,
        ChoosePath
    );
    let current = lifecycle
        .begin_auto_save_path()
        .ok_or("missing current path attempt")?;

    let target = Path::new("selected.cdoc");
    assert!(session.mark_saved(
        session.session_generation(),
        session.document_generation(),
        session.history_state_id(),
        target,
        "digest"
    ));
    assert_eq!(
        lifecycle.finish_auto_save_path(
            &session,
            &mut settings,
            first,
            Some(target),
            Duration::ZERO
        )?,
        Unchanged
    );
    assert_eq!(
        lifecycle.auto_save_preference(&session, &mut settings, Sync, Duration::ZERO)?,
        Unchanged
    );
    assert!(!lifecycle.auto_save_can_flush(&session));
    assert!(!settings.snapshot()?.preferences.auto_save_enabled);
    assert_eq!(
        lifecycle.finish_auto_save_path(
            &session,
            &mut settings,
            current,
            Some(target),
            Duration::ZERO
        )?,
        Changed
    );
    assert!(lifecycle.auto_save_can_flush(&session));
    assert!(
        SettingsRuntime::open(path.clone())
            .snapshot()?
            .preferences
            .auto_save_enabled
    );
    std::fs::remove_file(path).map_err(|error| error.to_string())
}

#[cfg_attr(miri, ignore = "Miri 不支持 pest/stacker 使用的外部汇编栈指针")]
#[test]
fn cancelling_or_failing_startup_path_writes_the_disabled_preference() -> Result<(), String> {
    let path = std::env::temp_dir().join(format!(
        "caret-autosave-startup-{}.json",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&path);
    let mut settings = SettingsRuntime::open(path.clone());
    let session = DocumentSessionService::new_blank()?;
    let mut lifecycle = DocumentLifecycleService::new(session.session_generation());
    for cancel in [true, false] {
        settings.set_auto_save_enabled(true)?;
        assert_eq!(
            lifecycle.auto_save_preference(&session, &mut settings, Startup, Duration::ZERO)?,
            ChoosePath
        );
        let outcome = if cancel {
            lifecycle.auto_save_preference(&session, &mut settings, CancelPath, Duration::ZERO)?
        } else {
            let attempt = lifecycle
                .begin_auto_save_path()
                .ok_or("missing startup path attempt")?;
            lifecycle.finish_auto_save_path(
                &session,
                &mut settings,
                attempt,
                None,
                Duration::ZERO,
            )?
        };
        assert_eq!(outcome, Changed);
        assert!(
            !SettingsRuntime::open(path.clone())
                .snapshot()?
                .preferences
                .auto_save_enabled
        );
        assert!(!lifecycle.auto_save_can_flush(&session));
    }
    std::fs::remove_file(path).map_err(|error| error.to_string())
}

#[cfg_attr(miri, ignore = "Miri 不支持 pest/stacker 使用的外部汇编栈指针")]
#[test]
fn failed_preference_commit_leaves_the_saved_document_bound_and_unscheduled() -> Result<(), String>
{
    let target = Path::new("kept.cdoc");
    let mut session = DocumentSessionService::new_blank()?;
    let mut settings = SettingsRuntime::open(std::env::temp_dir());
    let mut lifecycle = DocumentLifecycleService::new(session.session_generation());
    assert_eq!(
        lifecycle.auto_save_preference(&session, &mut settings, Enable, Duration::ZERO)?,
        ChoosePath
    );
    let attempt = lifecycle
        .begin_auto_save_path()
        .ok_or("missing path attempt")?;
    assert!(session.mark_saved(
        session.session_generation(),
        session.document_generation(),
        session.history_state_id(),
        target,
        "digest"
    ));
    assert!(
        lifecycle
            .finish_auto_save_path(
                &session,
                &mut settings,
                attempt,
                Some(target),
                Duration::ZERO
            )
            .is_err()
    );
    assert_eq!(session.path(), Some(target));
    assert!(!settings.snapshot()?.preferences.auto_save_enabled);
    assert!(!lifecycle.auto_save_can_flush(&session));
    lifecycle.edited(1, false, Duration::ZERO);
    assert_eq!(lifecycle.next_deadline(Duration::ZERO), None);
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持 pest/stacker 使用的外部汇编栈指针")]
#[test]
fn session_replacement_invalidates_the_outstanding_path_attempt() -> Result<(), String> {
    let mut session = DocumentSessionService::new_blank()?;
    let mut settings = SettingsRuntime::open(std::env::temp_dir());
    let mut lifecycle = DocumentLifecycleService::new(session.session_generation());
    assert_eq!(
        lifecycle.auto_save_preference(&session, &mut settings, Enable, Duration::ZERO)?,
        ChoosePath
    );
    let attempt = lifecycle
        .begin_auto_save_path()
        .ok_or("missing save attempt")?;
    let generation = session
        .advance_session_generation()
        .ok_or("missing new session generation")?;
    lifecycle.set_session(generation, false);
    let target = Path::new("new-session.cdoc");
    assert!(session.mark_saved(
        generation,
        session.document_generation(),
        session.history_state_id(),
        target,
        "digest"
    ));
    assert_eq!(
        lifecycle.finish_auto_save_path(
            &session,
            &mut settings,
            attempt,
            Some(target),
            Duration::ZERO,
        )?,
        Unchanged
    );
    assert!(!settings.snapshot()?.preferences.auto_save_enabled);
    assert!(!lifecycle.auto_save_can_flush(&session));
    Ok(())
}

#[test]
fn autosave_wins_when_both_deadlines_match() {
    let mut lifecycle = DocumentLifecycleService::new(1);
    lifecycle.set_auto_save_enabled(true, None, Duration::ZERO);
    lifecycle.set_recovery_enabled(true);
    lifecycle.edited(1, true, Duration::ZERO);

    assert!(matches!(
        lifecycle.next_deadline(Duration::ZERO),
        Some(DocumentLifecycleDeadline::AutoSave(_))
    ));
}

#[test]
fn earlier_recovery_deadline_wins() {
    let mut lifecycle = DocumentLifecycleService::new(1);
    lifecycle.set_recovery_enabled(true);
    lifecycle.edited(1, true, Duration::ZERO);
    lifecycle.set_auto_save_enabled(true, Some(1), Duration::from_millis(500));

    assert!(matches!(
        lifecycle.next_deadline(Duration::from_millis(500)),
        Some(DocumentLifecycleDeadline::RecoveryUpdate(_))
    ));
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn edit_command_coordinates_revision_scheduling_after_the_operation() -> Result<(), String> {
    use std::cell::Cell;

    let mut session = DocumentSessionService::new_blank()?;
    let mut lifecycle = DocumentLifecycleService::new(session.session_generation());
    lifecycle.set_auto_save_enabled(true, None, Duration::ZERO);
    let before = session.document_generation();
    let operation_finished = Cell::new(false);
    let now_sampled = Cell::new(false);

    let result: Result<String, String> = lifecycle.run_edit_command(
        &mut session,
        None,
        |view| {
            view.insert_text_delta_json("a".to_owned())?;
            operation_finished.set(true);
            Err("projection failed after command commit".to_owned())
        },
        || {
            assert!(operation_finished.get());
            now_sampled.set(true);
            Duration::from_secs(7)
        },
    );

    assert_eq!(
        result,
        Err("projection failed after command commit".to_owned())
    );
    assert!(now_sampled.get());
    assert!(session.document_generation() > before);
    let deadline = lifecycle
        .next_deadline(Duration::from_secs(7))
        .ok_or("changed edit did not schedule AutoSave")?;
    assert_eq!(deadline.delay(), Duration::from_secs(1));
    Ok(())
}

#[cfg_attr(miri, ignore = "Miri 不支持文档视图初始化调用的系统字体 FFI")]
#[test]
fn no_op_command_does_not_sample_time_or_schedule_a_revision() -> Result<(), String> {
    let mut session = DocumentSessionService::new_blank()?;
    let mut lifecycle = DocumentLifecycleService::new(session.session_generation());
    lifecycle.set_auto_save_enabled(true, None, Duration::ZERO);

    let result = lifecycle.run_edit_command(
        &mut session,
        None,
        |_| Ok("unchanged".to_owned()),
        || panic!("clock should only be sampled for a changed revision"),
    );

    assert_eq!(result?, "unchanged");
    assert_eq!(lifecycle.next_deadline(Duration::ZERO), None);
    Ok(())
}

#[test]
fn session_replacement_invalidates_old_deadlines_and_keeps_autosave_enabled() {
    let mut lifecycle = DocumentLifecycleService::new(1);
    lifecycle.set_auto_save_enabled(true, None, Duration::ZERO);
    lifecycle.edited(1, false, Duration::ZERO);
    let old = lifecycle.next_deadline(Duration::ZERO);
    assert!(old.is_some());
    let Some(old) = old else { return };

    lifecycle.set_session(2, false);

    assert_eq!(
        lifecycle.auto_save_deadline_fired(
            old.session_generation(),
            old.generation(),
            Duration::from_secs(2),
        ),
        None
    );
}

#[test]
fn revision_epoch_rollover_rejects_old_deadlines_and_preserves_draft_state() {
    let mut lifecycle = DocumentLifecycleService::new(1);
    lifecycle.set_auto_save_enabled(true, None, Duration::ZERO);
    lifecycle.edited(u64::MAX, false, Duration::ZERO);
    let Some(old) = lifecycle.next_deadline(Duration::ZERO) else {
        panic!("old epoch should have an autosave deadline");
    };
    lifecycle.set_math_source_draft_pending(true, true);

    lifecycle.set_session_generation(2, false);
    lifecycle.edited(0, false, Duration::from_secs(2));

    assert_eq!(lifecycle.next_deadline(Duration::from_secs(2)), None);
    assert_eq!(
        lifecycle.auto_save_deadline_fired(
            old.session_generation(),
            old.generation(),
            Duration::from_secs(3),
        ),
        None
    );
    lifecycle.set_math_source_draft_pending(false, true);
    let Some(current) = lifecycle.next_deadline(Duration::from_secs(3)) else {
        panic!("zero revision should resume after the draft ends");
    };
    assert_eq!(current.session_generation(), 2);
    assert_eq!(
        lifecycle.auto_save_deadline_fired(
            current.session_generation(),
            current.generation(),
            Duration::from_secs(3),
        ),
        Some(0)
    );
}

#[test]
fn failed_write_does_not_schedule_automatic_retry() {
    let mut lifecycle = DocumentLifecycleService::new(1);
    lifecycle.set_auto_save_enabled(true, None, Duration::ZERO);
    lifecycle.edited(1, false, Duration::ZERO);
    let deadline = lifecycle.next_deadline(Duration::ZERO);
    assert!(deadline.is_some());
    let Some(deadline) = deadline else { return };
    let revision = lifecycle.auto_save_deadline_fired(
        deadline.session_generation(),
        deadline.generation(),
        Duration::from_secs(1),
    );
    assert_eq!(revision, Some(1));

    let next = lifecycle.auto_save_finished(1, false, Duration::from_secs(1));

    assert_eq!(next, None);
}

#[test]
fn math_source_draft_pauses_and_resumes_dirty_autosave_revision() {
    let mut lifecycle = DocumentLifecycleService::new(11);
    lifecycle.set_auto_save_enabled(true, None, Duration::ZERO);
    lifecycle.edited(7, false, Duration::ZERO);
    let Some(before_draft) = lifecycle.next_deadline(Duration::ZERO) else {
        panic!("dirty revision should have an autosave deadline");
    };

    lifecycle.set_math_source_draft_pending(true, true);

    assert_eq!(lifecycle.next_deadline(Duration::from_secs(2)), None);
    assert_eq!(
        lifecycle.auto_save_deadline_fired(
            before_draft.session_generation(),
            before_draft.generation(),
            Duration::from_secs(2),
        ),
        None
    );

    lifecycle.set_math_source_draft_pending(false, true);
    let Some(resumed) = lifecycle.next_deadline(Duration::from_secs(2)) else {
        panic!("cancelled draft should resume autosaving the retained dirty revision");
    };
    assert!(matches!(resumed, DocumentLifecycleDeadline::AutoSave(_)));
    assert_ne!(resumed.generation(), before_draft.generation());
    assert_eq!(
        lifecycle.auto_save_deadline_fired(
            before_draft.session_generation(),
            before_draft.generation(),
            Duration::from_secs(3),
        ),
        None
    );
    assert_eq!(
        lifecycle.auto_save_deadline_fired(
            resumed.session_generation(),
            resumed.generation(),
            Duration::from_secs(3),
        ),
        Some(7)
    );
}

#[test]
fn math_source_draft_pauses_and_resumes_recovery_revision() {
    let mut lifecycle = DocumentLifecycleService::new(12);
    lifecycle.set_recovery_enabled(true);
    lifecycle.edited(9, true, Duration::ZERO);
    let Some(before_draft) = lifecycle.next_deadline(Duration::ZERO) else {
        panic!("dirty recovery revision should have a deadline");
    };
    assert!(before_draft.is_recovery_update());

    lifecycle.set_math_source_draft_pending(true, true);
    assert_eq!(lifecycle.next_deadline(Duration::from_secs(2)), None);
    assert_eq!(
        lifecycle.recovery_deadline_fired(
            before_draft.session_generation(),
            before_draft.generation(),
            Duration::from_secs(2),
        ),
        None
    );

    lifecycle.set_math_source_draft_pending(false, false);
    let Some(resumed) = lifecycle.next_deadline(Duration::from_secs(2)) else {
        panic!("cancelled draft should resume the recovery revision");
    };
    assert!(resumed.is_recovery_update());
    assert_ne!(resumed.generation(), before_draft.generation());
    assert_eq!(
        lifecycle.recovery_deadline_fired(
            before_draft.session_generation(),
            before_draft.generation(),
            Duration::from_secs(3),
        ),
        None
    );
    assert_eq!(
        lifecycle.recovery_deadline_fired(
            resumed.session_generation(),
            resumed.generation(),
            Duration::from_secs(3),
        ),
        Some(9)
    );
}

#[test]
fn failed_inflight_autosave_is_not_retried_when_math_draft_is_cancelled() {
    let mut lifecycle = DocumentLifecycleService::new(14);
    lifecycle.set_auto_save_enabled(true, None, Duration::ZERO);
    lifecycle.edited(6, false, Duration::ZERO);
    let Some(deadline) = lifecycle.next_deadline(Duration::ZERO) else {
        panic!("dirty revision should have an autosave deadline");
    };
    assert_eq!(
        lifecycle.auto_save_deadline_fired(
            deadline.session_generation(),
            deadline.generation(),
            Duration::from_secs(1),
        ),
        Some(6)
    );
    lifecycle.set_math_source_draft_pending(true, true);
    assert_eq!(
        lifecycle.auto_save_finished(6, false, Duration::from_secs(2)),
        None
    );

    lifecycle.set_math_source_draft_pending(false, true);

    assert_eq!(lifecycle.next_deadline(Duration::from_secs(2)), None);
}

#[test]
fn cancelling_clean_math_draft_does_not_create_a_recovery_write() {
    let mut lifecycle = DocumentLifecycleService::new(15);
    lifecycle.set_recovery_enabled(true);
    lifecycle.set_math_source_draft_pending(true, true);

    lifecycle.set_math_source_draft_pending(false, false);

    assert_eq!(lifecycle.next_deadline(Duration::ZERO), None);
}

#[test]
fn enabling_lifecycle_while_math_draft_is_pending_hides_deadlines_until_resolution() {
    let mut lifecycle = DocumentLifecycleService::new(13);
    lifecycle.set_math_source_draft_pending(true, true);
    lifecycle.set_auto_save_enabled(true, Some(4), Duration::ZERO);
    lifecycle.set_recovery_enabled(true);
    lifecycle.edited(5, true, Duration::from_secs(1));

    assert_eq!(lifecycle.next_deadline(Duration::from_secs(2)), None);

    lifecycle.set_math_source_draft_pending(false, true);
    assert!(lifecycle.next_deadline(Duration::from_secs(2)).is_some());
}
