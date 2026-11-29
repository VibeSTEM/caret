//! 协调 AutoSave 偏好提交与未命名文档的路径选择。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use super::DocumentLifecycleService;
use crate::document_session::DocumentSessionService;
use crate::settings::SettingsRuntime;
use std::path::Path;
use std::time::Duration;

/// 由宿主提交的 AutoSave 开关和文件对话框意图。
#[derive(Clone, Copy)]
pub enum AutoSavePreferenceIntent {
    /// 用户开启 AutoSave。
    Enable,
    /// 用户关闭 AutoSave，可撤销尚未完成的开启事务。
    Disable,
    /// 无恢复选择阻塞时处理已保存的开启偏好，可请求路径。
    Startup,
    /// 会话安装或普通保存后同步运行状态，无需显示对话框。
    Sync,
    /// 用户放弃正在显示的 AutoSave 路径选择。
    CancelPath,
}

/// 返回宿主需要执行的界面动作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoSavePreferenceOutcome {
    /// 持久偏好未变化。
    Unchanged,
    /// 为当前会话打开保存路径选择。
    ChoosePath,
    /// 重新投影已提交的偏好快照。
    Changed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AutoSavePathRequest {
    Choosing,
    Saving(u64),
}

impl DocumentLifecycleService {
    /// 处理当前会话的开关意图。持久化失败时返回诊断，并保留有效偏好。
    pub fn auto_save_preference(
        &mut self,
        session: &DocumentSessionService,
        settings: &mut SettingsRuntime,
        intent: AutoSavePreferenceIntent,
        now: Duration,
    ) -> Result<AutoSavePreferenceOutcome, String> {
        use AutoSavePreferenceIntent::{CancelPath, Disable, Enable, Startup, Sync};
        use AutoSavePreferenceOutcome::{ChoosePath, Unchanged};

        let stored = settings.snapshot()?.preferences.auto_save_enabled;
        match intent {
            Enable if session.path().is_some() && self.auto_save_path.is_none() => {
                self.commit_auto_save_preference(session, settings, stored, true, now)
            }
            Enable | Startup
                if (stored || matches!(intent, Enable)) && session.path().is_none() =>
            {
                if self.auto_save_path.is_some() {
                    return Ok(Unchanged);
                }
                self.set_auto_save_enabled(false, None, now);
                self.auto_save_path = Some(AutoSavePathRequest::Choosing);
                Ok(ChoosePath)
            }
            Disable => {
                self.auto_save_path = None;
                self.commit_auto_save_preference(session, settings, stored, false, now)
            }
            CancelPath if self.auto_save_path == Some(AutoSavePathRequest::Choosing) => {
                self.auto_save_path = None;
                self.commit_auto_save_preference(session, settings, stored, false, now)
            }
            Sync | Startup if self.auto_save_path.is_none() => {
                self.apply_auto_save_preference(session, stored, now);
                Ok(Unchanged)
            }
            _ => Ok(Unchanged),
        }
    }

    /// 消费显式确认的路径选择，返回只对本次异步保存有效的标记。
    pub fn begin_auto_save_path(&mut self) -> Option<u64> {
        if self.auto_save_path != Some(AutoSavePathRequest::Choosing) {
            return None;
        }
        self.auto_save_path_generation = self.auto_save_path_generation.checked_add(1)?;
        let attempt = self.auto_save_path_generation;
        self.auto_save_path = Some(AutoSavePathRequest::Saving(attempt));
        Some(attempt)
    }

    /// 只接收已确认选择的保存回报。`path` 是已写入且提交保存点的路径，失败时为空。
    pub fn finish_auto_save_path(
        &mut self,
        session: &DocumentSessionService,
        settings: &mut SettingsRuntime,
        attempt: u64,
        path: Option<&Path>,
        now: Duration,
    ) -> Result<AutoSavePreferenceOutcome, String> {
        if self.auto_save_path != Some(AutoSavePathRequest::Saving(attempt)) {
            return Ok(AutoSavePreferenceOutcome::Unchanged);
        }
        self.auto_save_path = None;
        let enabled = path.is_some() && path == session.path();
        let stored = settings.snapshot()?.preferences.auto_save_enabled;
        self.commit_auto_save_preference(session, settings, stored, enabled, now)
    }

    /// 当前会话可用已启用的 AutoSave 路径执行关窗保存。
    pub fn auto_save_can_flush(&self, session: &DocumentSessionService) -> bool {
        self.auto_save.is_enabled() && session.path().is_some()
    }

    fn commit_auto_save_preference(
        &mut self,
        session: &DocumentSessionService,
        settings: &mut SettingsRuntime,
        stored: bool,
        enabled: bool,
        now: Duration,
    ) -> Result<AutoSavePreferenceOutcome, String> {
        let changed = stored != enabled;
        if changed {
            settings.set_auto_save_enabled(enabled)?;
        }
        self.apply_auto_save_preference(session, enabled, now);
        Ok(if changed {
            AutoSavePreferenceOutcome::Changed
        } else {
            AutoSavePreferenceOutcome::Unchanged
        })
    }

    fn apply_auto_save_preference(
        &mut self,
        session: &DocumentSessionService,
        enabled: bool,
        now: Duration,
    ) {
        self.set_auto_save_enabled(
            enabled && session.path().is_some(),
            session.is_dirty().then(|| session.document_generation()),
            now,
        );
    }
}
