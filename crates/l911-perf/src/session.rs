//! PLAY hook (SYSTEM.md 1.5 step 7): applies the enabled session tweaks, each journaled **before**
//! it happens. Core reverts the PLAY scope after `GameExited` (and on the next start after a crash)
//! through [`crate::service::SessionUndo`].
//!
//! `proc.priority` needs the game process, so it is applied on `GameStarted` instead (journaled in
//! the manual scope, reverted by perf on `GameExited`).

use std::sync::{Arc, Weak};

use l911_core::preflight::order;
use l911_core::{async_trait, ErrorPayload, PreflightCtx, PreflightStep, StepOutcome};

use crate::service::PerfService;

pub const STEP_ID: &str = "perf.session_tweaks";

pub struct PerfSessionStep(pub Weak<PerfService>);

#[async_trait]
impl PreflightStep for PerfSessionStep {
    fn id(&self) -> &str {
        STEP_ID
    }

    fn order(&self) -> u16 {
        order::PERF
    }

    async fn run(&self, ctx: &PreflightCtx) -> Result<StepOutcome, ErrorPayload> {
        let Some(svc) = self.0.upgrade() else { return Ok(StepOutcome::Skipped("perf not ready".into())) };
        run_session_tweaks(&svc, &ctx.session_id).await
    }
}

/// Applies every enabled session tweak in `scope`; failures are reported, never fatal.
pub async fn run_session_tweaks(svc: &Arc<PerfService>, scope: &str) -> Result<StepOutcome, ErrorPayload> {
    let enabled: Vec<String> = svc.settings().session_tweaks.into_iter().filter(|t| t != "proc.priority" && t != "nv.profile").collect();
    if enabled.is_empty() {
        return Ok(StepOutcome::Skipped("no session tweaks".into()));
    }
    let mut ok = Vec::new();
    let mut failed = Vec::new();
    for id in &enabled {
        match svc.apply_session_now(id, scope, Some(STEP_ID)).await {
            Ok(()) => ok.push(id.clone()),
            Err(e) => failed.push(format!("{id}: {e}")),
        }
    }
    if failed.is_empty() {
        Ok(StepOutcome::Ok(Some(ok.join(", "))))
    } else {
        Ok(StepOutcome::Warning(failed.join("; ")))
    }
}
