//! External setup migration uses the connected server's filesystem and tracks this client's import.

use super::*;
use codex_app_server_protocol::ExternalAgentConfigDetectParams;
use codex_app_server_protocol::ExternalAgentConfigDetectResponse;
use codex_app_server_protocol::ExternalAgentConfigImportParams;
use codex_app_server_protocol::ExternalAgentConfigImportResponse;
use codex_app_server_protocol::ExternalAgentConfigMigrationItem;
use codex_app_server_protocol::ExternalAgentConfigMigrationItemType;

impl AppServerSession {
    pub(crate) async fn external_agent_config_detect(
        &mut self,
        params: ExternalAgentConfigDetectParams,
    ) -> Result<ExternalAgentConfigDetectResponse> {
        let request_id = self.next_request_id();
        self.request_handle
            .request_typed(ClientRequest::ExternalAgentConfigDetect { request_id, params })
            .await
            .wrap_err("externalAgentConfig/detect failed during external agent import")
    }

    /// Imports Claude Code sessions for `cwd` that are new or moved on since the last sync.
    ///
    /// Waits briefly so the session list that opens next already includes them.
    pub(crate) async fn sync_claude_sessions(&mut self, cwd: &std::path::Path) -> Result<()> {
        const MIGRATION_SOURCE: &str = "claude-code";
        const WAIT_STEPS: usize = 40;
        if self.external_agent_config_import_in_progress() {
            return Ok(());
        }
        let items = self.pending_claude_sessions(cwd, MIGRATION_SOURCE).await?;
        if items.is_empty() {
            return Ok(());
        }
        self.external_agent_config_import(items, MIGRATION_SOURCE.to_string())
            .await?;
        for _ in 0..WAIT_STEPS {
            tokio::time::sleep(std::time::Duration::from_millis(150)).await;
            let pending = self.pending_claude_sessions(cwd, MIGRATION_SOURCE).await?;
            if pending.is_empty() {
                break;
            }
        }
        Ok(())
    }

    async fn pending_claude_sessions(
        &mut self,
        cwd: &std::path::Path,
        migration_source: &str,
    ) -> Result<Vec<ExternalAgentConfigMigrationItem>> {
        let response = self
            .external_agent_config_detect(ExternalAgentConfigDetectParams {
                include_home: true,
                cwds: None,
                max_session_age_days: Some(3650),
                max_sessions: Some(1000),
                source: None,
                migration_source: Some(migration_source.to_string()),
            })
            .await?;
        Ok(response
            .items
            .into_iter()
            .filter(|item| item.item_type == ExternalAgentConfigMigrationItemType::Sessions)
            .filter_map(|mut item| {
                let details = item.details.as_mut()?;
                details.sessions.retain(|session| session.cwd == cwd);
                (!details.sessions.is_empty()).then_some(item)
            })
            .collect())
    }

    pub(crate) async fn external_agent_config_import(
        &mut self,
        migration_items: Vec<ExternalAgentConfigMigrationItem>,
        migration_source: String,
    ) -> Result<()> {
        if self.external_agent_config_import_in_progress() {
            color_eyre::eyre::bail!(EXTERNAL_AGENT_CONFIG_IMPORT_IN_PROGRESS_MESSAGE);
        }
        let request_id = self.next_request_id();
        let response: ExternalAgentConfigImportResponse = self
            .request_handle
            .request_typed(ClientRequest::ExternalAgentConfigImport {
                request_id,
                params: ExternalAgentConfigImportParams {
                    migration_items,
                    source: Some("cli".to_string()),
                    provider_id: Some(migration_source.clone()),
                    migration_source: Some(migration_source),
                },
            })
            .await
            .wrap_err("externalAgentConfig/import failed during external agent import")?;
        // Notifications remain queued until the event loop regains this mutable session.
        // Shared daemons also broadcast completions for imports started by other clients.
        *self
            .external_agent_config_import_id
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(response.import_id);
        Ok(())
    }

    pub(crate) fn external_agent_config_import_in_progress(&self) -> bool {
        self.external_agent_config_import_id
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_some()
    }

    pub(crate) fn consume_external_agent_config_import_completion(&self, import_id: &str) -> bool {
        let mut pending = self
            .external_agent_config_import_id
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if pending.as_deref() != Some(import_id) {
            return false;
        }
        *pending = None;
        true
    }
}

#[cfg(test)]
#[path = "external_agent_config_tests.rs"]
mod tests;
