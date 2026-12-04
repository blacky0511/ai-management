//! Phase 4 (Gate E) Telegram Gateway ingress, command router, idempotency, and outbox receipts.
//!
//! Contracts (`PRODUCT_REQUIREMENTS.md` §3.2, `TOOLS_POLICY.md` §2.1, `MVP_ACCEPTANCE_TESTS.md` §5):
//! - Minimal commands: `/projects`, `/summary`, `/goal`, `/runs`, `/logs`, `/assign`, `/handover`, `/probe`
//! - Preserves `chat_id`, `origin_message_id`, `reply_target_message_id`, `actor`, `project_id`, `request_hash`
//! - Duplicate `(chat_id, origin_message_id)` or `request_hash` never creates duplicate tasks or replies
//! - Outbox dispatch requires explicit approval (`policy_state = approval_pending`) and receipt recording

use crate::autopilot;
use crate::core::{
    append_event, hash_text, new_id, now, ElvinChatMessage, Ledger, ProjectRecord, TaskInput,
};
use crate::errors::{CoreError, CoreResult};
use crate::isolation::{HandoverCreateInput, ProjectAssignmentInput};
use crate::providers::{
    codex::CodexExecAdapter, inferhub::InferHubAdapter, redact_diagnostic_text,
    redact_secrets_in_text, resolve_provider_with_effort, ExecutionMode, ModelProvider,
    ModelRequest, ModelResponseStatus,
};
use reqwest::blocking::Client;
use rusqlite::{params, OptionalExtension};
use serde::Serialize;
use serde_json::{json, Value};
use std::fmt;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct TelegramIngressInput {
    pub chat_id: String,
    pub origin_message_id: String,
    pub actor: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct TelegramMessageRecord {
    pub id: String,
    pub chat_id: String,
    pub origin_message_id: String,
    pub reply_target_message_id: Option<String>,
    pub actor: String,
    pub project_id: Option<String>,
    pub command_name: String,
    pub raw_text_hash: String,
    pub redacted_summary: String,
    pub request_hash: String,
    pub linked_task_id: Option<String>,
    pub status: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct TelegramOutboxRecord {
    pub id: String,
    pub inbound_message_id: String,
    pub chat_id: String,
    pub reply_to_message_id: String,
    pub project_id: Option<String>,
    pub body_text: String,
    pub body_hash: String,
    pub policy_state: String,
    pub status: String,
    pub approved_by: Option<String>,
    pub receipt_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ElvinLaunchedTask {
    pub id: String,
    pub project_id: String,
    pub project_name: String,
    pub title: String,
    pub autopilot: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ElvinWebChatReply {
    pub user_message: ElvinChatMessage,
    pub reply_message: ElvinChatMessage,
    pub launched_task: Option<ElvinLaunchedTask>,
    pub status: String,
    pub provider_id: String,
    pub model_id: String,
}

struct ElvinDirectChatCoreOut {
    reply_text: String,
    status: &'static str,
    launched_project_id: Option<String>,
    launched_task: Option<ElvinLaunchedTask>,
    provider_id: String,
    model_id: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct TelegramIngressReport {
    pub deduplicated: bool,
    pub message: TelegramMessageRecord,
    pub outbox: TelegramOutboxRecord,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TelegramCommand {
    Start,
    Projects,
    Summary {
        project_id: String,
    },
    Goal {
        project_id: String,
    },
    Runs {
        project_id: String,
    },
    Receipt {
        run_id: String,
    },
    Scorecard {
        project_id: Option<String>,
    },
    Proposals {
        project_id: Option<String>,
    },
    Logs {
        project_id: String,
    },
    Assign {
        project_id: String,
        employee_id: String,
        task_id: Option<String>,
    },
    Handover {
        run_id: String,
        to_employee_id: String,
    },
    Probe,
    NaturalChat(String),
    Unknown(String),
}

impl TelegramCommand {
    pub fn parse(raw: &str) -> Self {
        let trimmed = raw.trim();
        let tokens: Vec<&str> = trimmed.split_whitespace().collect();
        let Some(head) = tokens.first() else {
            return Self::Unknown(String::new());
        };
        if !head.starts_with('/') {
            return Self::NaturalChat(trimmed.to_string());
        }
        let cmd = head.split('@').next().unwrap_or(head).to_ascii_lowercase();
        match cmd.as_str() {
            "/start" => Self::Start,
            "/projects" => Self::Projects,
            "/summary" if tokens.len() >= 2 => Self::Summary {
                project_id: tokens[1].to_string(),
            },
            "/goal" if tokens.len() >= 2 => Self::Goal {
                project_id: tokens[1].to_string(),
            },
            "/runs" if tokens.len() >= 2 => Self::Runs {
                project_id: tokens[1].to_string(),
            },
            "/receipt" if tokens.len() >= 2 => Self::Receipt {
                run_id: tokens[1].to_string(),
            },
            "/scorecard" | "/metrics" => Self::Scorecard {
                project_id: tokens.get(1).map(|s| (*s).to_string()),
            },
            "/proposals" => Self::Proposals {
                project_id: tokens.get(1).map(|s| (*s).to_string()),
            },
            "/logs" if tokens.len() >= 2 => Self::Logs {
                project_id: tokens[1].to_string(),
            },
            "/assign" if tokens.len() >= 3 => Self::Assign {
                project_id: tokens[1].to_string(),
                employee_id: tokens[2].to_string(),
                task_id: tokens.get(3).map(|s| (*s).to_string()),
            },
            "/handover" if tokens.len() >= 3 => Self::Handover {
                run_id: tokens[1].to_string(),
                to_employee_id: tokens[2].to_string(),
            },
            "/probe" => Self::Probe,
            other => Self::Unknown(other.to_string()),
        }
    }

    pub fn name(&self) -> &str {
        match self {
            Self::Start => "/start",
            Self::Projects => "/projects",
            Self::Summary { .. } => "/summary",
            Self::Goal { .. } => "/goal",
            Self::Runs { .. } => "/runs",
            Self::Receipt { .. } => "/receipt",
            Self::Scorecard { .. } => "/scorecard",
            Self::Proposals { .. } => "/proposals",
            Self::Logs { .. } => "/logs",
            Self::Assign { .. } => "/assign",
            Self::Handover { .. } => "/handover",
            Self::Probe => "/probe",
            Self::NaturalChat(_) => "chat",
            Self::Unknown(_) => "/unknown",
        }
    }

    pub fn project_id(&self) -> Option<&str> {
        match self {
            Self::Summary { project_id }
            | Self::Goal { project_id }
            | Self::Runs { project_id }
            | Self::Logs { project_id }
            | Self::Assign { project_id, .. } => Some(project_id.as_str()),
            Self::Scorecard { project_id } | Self::Proposals { project_id } => {
                project_id.as_deref()
            }
            _ => None,
        }
    }
}

impl Ledger {
    pub fn ingest_telegram_command(
        &mut self,
        input: TelegramIngressInput,
    ) -> CoreResult<TelegramIngressReport> {
        self.ingest_telegram_command_internal(input, false)
    }

    pub fn ingest_telegram_live(
        &mut self,
        input: TelegramIngressInput,
    ) -> CoreResult<TelegramIngressReport> {
        self.ingest_telegram_command_internal(input, true)
    }

    fn ingest_telegram_command_internal(
        &mut self,
        input: TelegramIngressInput,
        enable_live_ai_chat: bool,
    ) -> CoreResult<TelegramIngressReport> {
        let request_hash = hash_text(&format!(
            "telegram|{}|{}|{}",
            input.chat_id.trim(),
            input.origin_message_id.trim(),
            input.text.trim()
        ));

        if let Some(existing_msg) =
            self.find_telegram_message(&input.chat_id, &input.origin_message_id, &request_hash)?
        {
            let existing_outbox = self
                .get_telegram_outbox_by_inbound(&existing_msg.id)?
                .ok_or_else(|| {
                    CoreError::NotFound(format!("telegram outbox for {}", existing_msg.id))
                })?;
            return Ok(TelegramIngressReport {
                deduplicated: true,
                message: existing_msg,
                outbox: existing_outbox,
            });
        }

        let parsed = TelegramCommand::parse(&input.text);
        let raw_text_hash = hash_text(&input.text);
        let safe_summary = redact_diagnostic_text(&input.text)
            .unwrap_or_else(|| parsed.name().to_string())
            .chars()
            .take(160)
            .collect::<String>();

        let (resolved_project_id, reply_body, status) = match &parsed {
            TelegramCommand::Start => {
                let project_count = self.list_projects().map(|v| v.len()).unwrap_or(0);
                let emp_count = self.list_employees().map(|v| v.len()).unwrap_or(0);
                (
                    None,
                    format!(
                        "안녕하십니까, 대표님! 조사병단 V2 지휘소 총괄 엘빈입니다.\n현재 프로젝트 {project_count}개, 병단 대원 {emp_count}명이 대기 중입니다.\n\n편하게 자연어로 질문하거나 지시해 주세요.\n(빠른 조회 명령: /projects, /summary <id>, /runs <id>, /probe)"
                    ),
                    "processed",
                )
            }
            TelegramCommand::Projects => {
                let projects = self.list_projects()?;
                if projects.is_empty() {
                    (None, "등록된 프로젝트가 없습니다.".to_string(), "processed")
                } else {
                    let lines: Vec<String> = projects
                        .iter()
                        .map(|p| {
                            format!(
                                "- {} ({}) branch={} active_goal={}",
                                p.id,
                                p.name,
                                p.development_branch,
                                p.active_goal_version_id.as_deref().unwrap_or("none")
                            )
                        })
                        .collect();
                    (
                        None,
                        format!("프로젝트 목록 ({}):\n{}", projects.len(), lines.join("\n")),
                        "processed",
                    )
                }
            }
            TelegramCommand::Summary { project_id } => match self.get_project(project_id)? {
                Some(project) => {
                    let goal = self.get_active_goal(&project.id).ok();
                    let tasks = self.list_tasks_for_project(&project.id)?;
                    let runs = self.list_runs_for_project(&project.id)?;
                    let blocked = runs.iter().filter(|r| r.state == "blocked").count();
                    let ready_merge = runs
                        .iter()
                        .filter(|r| r.state == "ready_for_human_merge")
                        .count();
                    let mut body = format!(
                        "[{}] {}\nGoal v{}: {}\nTasks: {} | Runs: {} (blocked={}, ready_for_human_merge={})",
                        project.id,
                        project.name,
                        goal.as_ref().map(|g| g.version).unwrap_or(0),
                        goal.as_ref()
                            .map(|g| g.objective.as_str())
                            .unwrap_or("unassigned"),
                        tasks.len(),
                        runs.len(),
                        blocked,
                        ready_merge
                    );
                    if let Ok(Some(rcpt)) = self.latest_finished_run_receipt_for_project(&project.id)
                    {
                        body.push_str(&format!("\n[최근 작업 3줄 영수증]\n{}", rcpt.text));
                    }
                    (Some(project.id), body, "processed")
                }
                None => (
                    None,
                    format!("프로젝트 `{project_id}`를 찾을 수 없습니다."),
                    "ask_user",
                ),
            },
            TelegramCommand::Goal { project_id } => match self.get_project(project_id)? {
                Some(project) => {
                    let goals = self.list_goals(&project.id)?;
                    let lines: Vec<String> = goals
                        .iter()
                        .map(|g| {
                            format!(
                                "v{} [{}|{}] {}",
                                g.version,
                                if g.is_active { "ACTIVE" } else { "HISTORY" },
                                g.change_type,
                                g.objective
                            )
                        })
                        .collect();
                    (
                        Some(project.id),
                        format!("Goal Versions:\n{}", lines.join("\n")),
                        "processed",
                    )
                }
                None => (
                    None,
                    format!("프로젝트 `{project_id}`를 찾을 수 없습니다."),
                    "ask_user",
                ),
            },
            TelegramCommand::Runs { project_id } => match self.get_project(project_id)? {
                Some(project) => {
                    let runs = self.list_runs_for_project(&project.id)?;
                    if runs.is_empty() {
                        (
                            Some(project.id),
                            "실행된 Run이 없습니다.".to_string(),
                            "processed",
                        )
                    } else {
                        let lines: Vec<String> = runs
                            .iter()
                            .map(|r| {
                                format!(
                                    "- {} emp={} state={} policy={} model={}/{}",
                                    r.id,
                                    r.employee_id,
                                    r.state,
                                    r.policy_state,
                                    r.resolved_provider,
                                    r.resolved_model_id
                                )
                            })
                            .collect();
                        let mut body = format!("Runs ({}):\n{}", runs.len(), lines.join("\n"));
                        if let Ok(Some(rcpt)) =
                            self.latest_finished_run_receipt_for_project(&project.id)
                        {
                            body.push_str(&format!("\n[최근 작업 3줄 영수증]\n{}", rcpt.text));
                        }
                        (Some(project.id), body, "processed")
                    }
                }
                None => (
                    None,
                    format!("프로젝트 `{project_id}`를 찾을 수 없습니다."),
                    "ask_user",
                ),
            },
            TelegramCommand::Receipt { run_id } => match self.build_run_receipt(run_id) {
                Ok(rcpt) => {
                    let title = self
                        .get_task(&rcpt.task_id)
                        .ok()
                        .flatten()
                        .map(|t| t.title)
                        .unwrap_or_else(|| rcpt.run_id.clone());
                    let body = format!("[3줄 영수증 · {}]\n{}", title, rcpt.text);
                    (Some(rcpt.project_id), body, "processed")
                }
                Err(_) => (
                    None,
                    format!("작업(Run) `{run_id}`를 찾을 수 없습니다."),
                    "ask_user",
                ),
            },
            TelegramCommand::Scorecard { project_id } => {
                match self.build_metrics_scorecard(project_id.as_deref(), None) {
                    Ok(sc) => (
                        sc.project_id.clone(),
                        format!("[성적표]\n{}", sc.summary_ko),
                        "processed",
                    ),
                    Err(_) => (
                        None,
                        format!(
                            "프로젝트 `{}`를 찾을 수 없습니다.",
                            project_id.as_deref().unwrap_or("")
                        ),
                        "ask_user",
                    ),
                }
            }
            TelegramCommand::Proposals { project_id } => {
                match self.list_rule_proposals(project_id.as_deref(), Some("pending")) {
                    Ok(items) => {
                        let body = if items.is_empty() {
                            "[규칙 제안함]\n승인 대기 중인 규칙 제안이 없습니다.".to_string()
                        } else {
                            let mut lines = vec![format!(
                                "[규칙 제안함] 승인 대기 {}건:",
                                items.len()
                            )];
                            for p in items.iter().take(5) {
                                lines.push(format!(
                                    "- [{}] {} (ID: {})",
                                    p.proposal_kind,
                                    p.title_ko,
                                    &p.id[..p.id.len().min(8)]
                                ));
                            }
                            lines.join("\n")
                        };
                        (project_id.clone(), body, "processed")
                    }
                    Err(_) => (
                        None,
                        "규칙 제안 목록을 불러오지 못했습니다.".to_string(),
                        "ask_user",
                    ),
                }
            }
            TelegramCommand::Logs { project_id } => match self.get_project(project_id)? {
                Some(project) => {
                    let events = self.list_events(None, 20)?;
                    let lines: Vec<String> = events
                        .iter()
                        .map(|e| {
                            format!(
                                "- [{}] {} ({}) by {}",
                                e.event_type, e.aggregate_type, e.aggregate_id, e.actor
                            )
                        })
                        .collect();
                    (
                        Some(project.id),
                        format!("최근 이벤트 ({}):\n{}", lines.len(), lines.join("\n")),
                        "processed",
                    )
                }
                None => (
                    None,
                    format!("프로젝트 `{project_id}`를 찾을 수 없습니다."),
                    "ask_user",
                ),
            },
            TelegramCommand::Assign {
                project_id,
                employee_id,
                task_id,
            } => match self.create_project_assignment(ProjectAssignmentInput {
                project_id: project_id.clone(),
                task_id: task_id.clone(),
                employee_id: employee_id.clone(),
                reviewer: "elvin".to_string(),
                scope: vec!["telegram-assigned".to_string()],
                provider_override: None,
                model_override: None,
                reasoning_override: None,
            }) {
                Ok(assign) => (
                    Some(assign.project_id.clone()),
                    format!(
                        "배정 완료: assignment={} employee={} revision={}",
                        assign.id, assign.employee_id, assign.revision
                    ),
                    "processed",
                ),
                Err(err) => (
                    self.get_project(project_id)?.map(|p| p.id),
                    format!("배정 불가: {err}"),
                    "blocked",
                ),
            },
            TelegramCommand::Handover {
                run_id,
                to_employee_id,
            } => match self.create_handover(HandoverCreateInput {
                from_run_id: run_id.clone(),
                to_employee_id: to_employee_id.clone(),
                pending_items: vec!["continue task per telegram handover".to_string()],
                failure_reason: None,
                next_command: "cargo test --locked".to_string(),
            }) {
                Ok(ho) => (
                    Some(ho.project_id.clone()),
                    format!(
                        "인수인계 패키지 생성: handover={} from={} to={} status={}",
                        ho.id, ho.from_employee_id, ho.to_employee_id, ho.status
                    ),
                    "processed",
                ),
                Err(err) => (None, format!("인수인계 실패: {err}"), "blocked"),
            },
            TelegramCommand::Probe => {
                let readiness = [
                    CodexExecAdapter::from_env().readiness(),
                    InferHubAdapter::deepseek_from_env().readiness(),
                    InferHubAdapter::kimi_from_env().readiness(),
                ];
                let lines: Vec<String> = readiness
                    .iter()
                    .map(|r| {
                        format!(
                            "- {} ({}) status={:?} err={:?}",
                            r.provider_id,
                            r.requested_model_id.as_deref().unwrap_or("unconfirmed"),
                            r.status,
                            r.error_type
                        )
                    })
                    .collect();
                (
                    None,
                    format!("Provider Readiness:\n{}", lines.join("\n")),
                    "processed",
                )
            }
            TelegramCommand::NaturalChat(user_text) => {
                if enable_live_ai_chat {
                    let out = self.run_elvin_direct_chat_core(
                        &format!("tg-chat|{}", input.chat_id),
                        "telegram_chat",
                        user_text,
                        None,
                        true,
                    );
                    (out.launched_project_id, out.reply_text, out.status)
                } else {
                    (
                        None,
                        "자연어 대화는 실시간 텔레그램 데몬에서 엘빈 AI가 응답합니다. (즉시 명령: /projects, /summary <project_id>, /probe)".to_string(),
                        "processed",
                    )
                }
            }
            TelegramCommand::Unknown(_) => (
                parsed
                    .project_id()
                    .and_then(|pid| self.get_project(pid).ok().flatten().map(|p| p.id)),
                "지원 명령: /start, /projects, /summary <project_id>, /goal <project_id>, /runs <project_id>, /receipt <run_id>, /logs <project_id>, /assign <project_id> <employee_id>, /handover <run_id> <employee_id>, /probe\n일반 대화는 슬래시(/) 없이 편하게 자연어로 말씀해 주세요.".to_string(),
                "ask_user",
            ),
        };

        let safe_reply = redact_multiline_reply(&reply_body, 3800);
        let body_hash = hash_text(&safe_reply);
        let msg_id = new_id();
        let outbox_id = new_id();
        let timestamp = now();

        let tx = self.immediate_transaction()?;
        tx.execute(
            "INSERT INTO telegram_messages (id, chat_id, origin_message_id, reply_target_message_id, actor, project_id, command_name, raw_text_hash, redacted_summary, request_hash, linked_task_id, status, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, NULL, ?, ?)",
            params![
                msg_id,
                input.chat_id,
                input.origin_message_id,
                input.origin_message_id,
                input.actor,
                resolved_project_id,
                parsed.name(),
                raw_text_hash,
                safe_summary,
                request_hash,
                status,
                timestamp
            ],
        )?;
        tx.execute(
            "INSERT INTO telegram_outbox (id, inbound_message_id, chat_id, reply_to_message_id, project_id, body_text, body_hash, policy_state, status, approved_by, receipt_id, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?, 'approval_pending', 'pending_approval', NULL, NULL, ?, ?)",
            params![
                outbox_id,
                msg_id,
                input.chat_id,
                input.origin_message_id,
                resolved_project_id,
                safe_reply,
                body_hash,
                timestamp,
                timestamp
            ],
        )?;
        if matches!(parsed, TelegramCommand::NaturalChat(_)) {
            tx.execute(
                "INSERT OR IGNORE INTO elvin_chat_messages (id, source, role, body_text, project_id, linked_task_id, created_at)
                 VALUES (?1, 'telegram', 'ceo', ?2, ?3, NULL, ?4)",
                params![format!("tg-u:{msg_id}"), safe_summary, resolved_project_id, timestamp],
            )?;
            tx.execute(
                "INSERT OR IGNORE INTO elvin_chat_messages (id, source, role, body_text, project_id, linked_task_id, created_at)
                 VALUES (?1, 'telegram', 'elvin', ?2, ?3, NULL, ?4)",
                params![format!("tg-a:{outbox_id}"), safe_reply, resolved_project_id, timestamp],
            )?;
        }
        append_event(
            &tx,
            "telegram_message",
            &msg_id,
            None,
            None,
            "telegram_command_ingested",
            &input.actor,
            json!({
                "chat_id": input.chat_id,
                "origin_message_id": input.origin_message_id,
                "command_name": parsed.name(),
                "project_id": resolved_project_id,
                "request_hash": request_hash,
                "outbox_id": outbox_id,
                "outbox_policy_state": "approval_pending"
            }),
        )?;
        tx.commit()?;

        let message = self
            .get_telegram_message(&msg_id)?
            .ok_or_else(|| CoreError::NotFound(format!("telegram message {msg_id}")))?;
        let outbox = self
            .get_telegram_outbox(&outbox_id)?
            .ok_or_else(|| CoreError::NotFound(format!("telegram outbox {outbox_id}")))?;
        Ok(TelegramIngressReport {
            deduplicated: false,
            message,
            outbox,
        })
    }

    pub fn approve_telegram_outbox(
        &mut self,
        outbox_id: &str,
        actor: &str,
    ) -> CoreResult<TelegramOutboxRecord> {
        let item = self
            .get_telegram_outbox(outbox_id)?
            .ok_or_else(|| CoreError::NotFound(format!("telegram outbox {outbox_id}")))?;
        if actor.trim().is_empty() || actor == "worker" {
            return Err(CoreError::PolicyBlocked(
                "external Telegram dispatch approval requires explicit gateway/human actor"
                    .to_string(),
            ));
        }
        if item.status != "pending_approval" {
            return Err(CoreError::InvalidState(format!(
                "telegram outbox {} is not pending_approval (status={})",
                item.id, item.status
            )));
        }
        let timestamp = now();
        let tx = self.immediate_transaction()?;
        tx.execute(
            "UPDATE telegram_outbox SET status = 'approved', policy_state = 'auto_allowed', approved_by = ?, updated_at = ? WHERE id = ?",
            params![actor, timestamp, item.id],
        )?;
        append_event(
            &tx,
            "telegram_outbox",
            &item.id,
            None,
            None,
            "telegram_outbox_approved",
            actor,
            json!({
                "outbox_id": item.id,
                "chat_id": item.chat_id,
                "reply_to_message_id": item.reply_to_message_id,
                "body_hash": item.body_hash
            }),
        )?;
        tx.commit()?;
        self.get_telegram_outbox(outbox_id)?
            .ok_or_else(|| CoreError::NotFound(format!("telegram outbox {outbox_id}")))
    }

    pub fn record_telegram_outbox_sent(
        &mut self,
        outbox_id: &str,
        receipt_id: &str,
    ) -> CoreResult<TelegramOutboxRecord> {
        let item = self
            .get_telegram_outbox(outbox_id)?
            .ok_or_else(|| CoreError::NotFound(format!("telegram outbox {outbox_id}")))?;
        if item.status != "approved" {
            return Err(CoreError::PolicyBlocked(format!(
                "telegram outbox {} requires approval before dispatch (status={})",
                item.id, item.status
            )));
        }
        let timestamp = now();
        let tx = self.immediate_transaction()?;
        tx.execute(
            "UPDATE telegram_outbox SET status = 'sent', receipt_id = ?, updated_at = ? WHERE id = ?",
            params![receipt_id, timestamp, item.id],
        )?;
        append_event(
            &tx,
            "telegram_outbox",
            &item.id,
            None,
            None,
            "telegram_outbox_sent",
            "elvin_gateway",
            json!({
                "outbox_id": item.id,
                "receipt_id": receipt_id,
                "reply_to_message_id": item.reply_to_message_id
            }),
        )?;
        tx.commit()?;
        self.get_telegram_outbox(outbox_id)?
            .ok_or_else(|| CoreError::NotFound(format!("telegram outbox {outbox_id}")))
    }

    pub fn list_telegram_outbox(&self, limit: usize) -> CoreResult<Vec<TelegramOutboxRecord>> {
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let mut statement = self.conn().prepare(
            "SELECT id, inbound_message_id, chat_id, reply_to_message_id, project_id, body_text, body_hash, policy_state, status, approved_by, receipt_id, created_at, updated_at FROM telegram_outbox ORDER BY created_at DESC, id LIMIT ?1",
        )?;
        let rows = statement.query_map([limit], outbox_from_row)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    fn find_telegram_message(
        &self,
        chat_id: &str,
        origin_message_id: &str,
        request_hash: &str,
    ) -> CoreResult<Option<TelegramMessageRecord>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT id, chat_id, origin_message_id, reply_target_message_id, actor, project_id, command_name, raw_text_hash, redacted_summary, request_hash, linked_task_id, status, created_at FROM telegram_messages WHERE (chat_id = ?1 AND origin_message_id = ?2) OR request_hash = ?3 LIMIT 1",
                params![chat_id, origin_message_id, request_hash],
                message_from_row,
            )
            .optional()?)
    }

    fn get_telegram_message(&self, id: &str) -> CoreResult<Option<TelegramMessageRecord>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT id, chat_id, origin_message_id, reply_target_message_id, actor, project_id, command_name, raw_text_hash, redacted_summary, request_hash, linked_task_id, status, created_at FROM telegram_messages WHERE id = ?",
                [id],
                message_from_row,
            )
            .optional()?)
    }

    fn get_telegram_outbox(&self, id: &str) -> CoreResult<Option<TelegramOutboxRecord>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT id, inbound_message_id, chat_id, reply_to_message_id, project_id, body_text, body_hash, policy_state, status, approved_by, receipt_id, created_at, updated_at FROM telegram_outbox WHERE id = ?",
                [id],
                outbox_from_row,
            )
            .optional()?)
    }

    pub fn run_elvin_web_direct_chat(
        &mut self,
        user_text: &str,
        selected_project_id: Option<&str>,
    ) -> CoreResult<ElvinWebChatReply> {
        let trimmed = user_text.trim();
        if trimmed.is_empty() {
            return Err(CoreError::InvalidState(
                "보낼 내용을 입력해 주세요.".to_string(),
            ));
        }
        let _ = self.sync_telegram_chats_into_shared();
        let selected_clean = selected_project_id
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let user_ts = now();
        let out = self.run_elvin_direct_chat_core(
            "web-chat",
            "web_chat",
            trimmed,
            selected_clean,
            false,
        );
        let safe_user = redact_multiline_reply(trimmed, 3800);
        let safe_reply = redact_multiline_reply(&out.reply_text, 3800);
        let reply_ts = now();
        let task_id_ref = out.launched_task.as_ref().map(|t| t.id.as_str());
        let proj_id_ref = out
            .launched_project_id
            .as_deref()
            .or(selected_clean);
        let user_message = self.append_elvin_chat_message(
            None,
            "web",
            "ceo",
            &safe_user,
            selected_clean,
            task_id_ref,
            Some(&user_ts),
        )?;
        let reply_message = self.append_elvin_chat_message(
            None,
            "web",
            "elvin",
            &safe_reply,
            proj_id_ref,
            task_id_ref,
            Some(&reply_ts),
        )?;
        Ok(ElvinWebChatReply {
            user_message,
            reply_message,
            launched_task: out.launched_task,
            status: out.status.to_string(),
            provider_id: out.provider_id,
            model_id: out.model_id,
        })
    }

    fn run_elvin_direct_chat_core(
        &mut self,
        packet_scope: &str,
        channel: &str,
        user_text: &str,
        selected_project_id: Option<&str>,
        dispatch_via_http: bool,
    ) -> ElvinDirectChatCoreOut {
        let _ = self.sync_telegram_chats_into_shared();
        let (provider_id, model_id, effort) = self
            .get_employee("elvin")
            .ok()
            .flatten()
            .map(|e| {
                (
                    e.default_provider,
                    e.default_model_id,
                    e.default_reasoning_effort,
                )
            })
            .unwrap_or_else(|| {
                (
                    "inferhub".to_string(),
                    "deepseek-v4.1-flash".to_string(),
                    "medium".to_string(),
                )
            });

        let adapter = match resolve_provider_with_effort(&provider_id, &model_id, Some(&effort)) {
            Ok(p) => p,
            Err(err) => {
                return ElvinDirectChatCoreOut {
                    reply_text: format!(
                        "엘빈 AI 설정을 불러올 수 없습니다 ({provider_id}/{model_id}): {err}\n지휘소 웹(병단 명부)에서 엘빈 모델을 확인해 주세요."
                    ),
                    status: "blocked",
                    launched_project_id: None,
                    launched_task: None,
                    provider_id,
                    model_id,
                };
            }
        };

        let projects = self.list_projects().unwrap_or_default();
        let project_lines: Vec<String> = projects
            .iter()
            .take(20)
            .map(|p| {
                let goal = self
                    .get_active_goal(&p.id)
                    .ok()
                    .map(|g| g.objective)
                    .unwrap_or_else(|| "-".to_string());
                let recent = self
                    .latest_finished_run_receipt_for_project(&p.id)
                    .ok()
                    .flatten()
                    .map(|r| format!("\n  최근 영수증:\n  {}", r.lines.join("\n  ")))
                    .unwrap_or_default();
                format!("- {} ({}): {}{}", p.name, p.id, goal, recent)
            })
            .collect();

        let employees = self.list_employees().unwrap_or_default();
        let emp_lines: Vec<String> = employees
            .iter()
            .take(20)
            .map(|e| {
                format!(
                    "- {} ({}): {}/{} [{}]",
                    e.display_name, e.id, e.default_provider, e.default_model_id, e.availability
                )
            })
            .collect();

        let history_msgs = self.list_elvin_chat_messages(8).unwrap_or_default();
        let history_lines: Vec<String> = history_msgs
            .iter()
            .map(|m| {
                let speaker = if m.role == "ceo" {
                    "대표님"
                } else {
                    "엘빈"
                };
                let via = if m.source == "telegram" {
                    "텔레그램"
                } else {
                    "웹"
                };
                let short_body: String = m.body_text.chars().take(260).collect();
                format!("[{via}] {speaker}: {short_body}")
            })
            .collect();

        let selected_hint = selected_project_id
            .and_then(|pid| projects.iter().find(|p| p.id == pid))
            .map(|p| {
                format!(
                    "\n[현재 화면에서 선택된 프로젝트]\n- {} ({})\n(대표님이 다른 프로젝트를 직접 말하지 않았고 실제 작업 요청이라면 이 프로젝트 id를 사용하세요. 단순 질문·상담·대화라면 태그를 넣지 말고 바로 친절히 답변하세요.)\n",
                    p.name, p.id
                )
            })
            .unwrap_or_default();

        let system_prompt = "당신은 조사병단 V2 지휘소의 총괄 AI 지휘관 '엘빈'입니다. 대표님과 텔레그램·웹 공용 직통방에서 자연어로 대화 중입니다.\n\
규칙:\n\
1. 항상 한국어로 자연스럽고 간결하게 답변하세요 (핵심 위주 3~6줄).\n\
2. 프로젝트, 직원, 모델 현황은 반드시 아래 제공된 실시간 V2 장부 데이터만 근거로 말하고, 장부에 없는 사실은 추측하지 마세요.\n\
3. 복잡한 개발 용어는 비개발자인 대표님이 바로 이해할 수 있게 쉬운 일상 비유로 설명하세요.\n\
4. 마크다운 기호를 과도하게 쓰지 말고 대화창에서 읽기 편한 일반 텍스트로 답하세요.\n\
5. 대표님이 단순 질문/현황 조회가 아니라 실제 코드 수정·버그 수정·기능 추가·문서/파일 작업 등을 직접 해달라고 요청한 경우:\n\
   - 아래 [실시간 V2 지휘소 장부]에서 해당 프로젝트 id를 정확히 특정할 수 있으면(또는 현재 화면에서 선택된 프로젝트가 있거나 프로젝트가 1개뿐이면), 짧은 착수 답변을 적은 뒤 맨 마지막 줄에 반드시 다음 태그 한 줄만 추가하세요:\n\
     [[V2_ELVIN_SOLO_TASK:{\"project_id\":\"정확한_프로젝트_id\",\"title\":\"50자이내_작업제목\",\"description\":\"대표님 요청 세부내용\"}]]\n\
   - 어느 프로젝트에 할 작업인지 애매하면 태그를 절대 넣지 말고, 등록된 프로젝트 목록을 보여주며 어느 프로젝트에 진행할지 정중히 되물으세요.\n\
   - 단순 질문, 인사, 상담, 상태 확인에는 태그를 절대 넣지 마세요.";

        let user_prompt = format!(
            "[실시간 V2 지휘소 장부]\n\
프로젝트 ({}):\n{}\n\n\
병단 직원 ({}):\n{}\n\n\
최근 대화 (웹·텔레그램 공용):\n{}\n{}\n\
[대표님 새 메시지]\n{}",
            projects.len(),
            if project_lines.is_empty() {
                "(없음)".to_string()
            } else {
                project_lines.join("\n")
            },
            employees.len(),
            if emp_lines.is_empty() {
                "(없음)".to_string()
            } else {
                emp_lines.join("\n")
            },
            if history_lines.is_empty() {
                "(첫 대화)".to_string()
            } else {
                history_lines.join("\n")
            },
            selected_hint,
            user_text
        );

        let req = ModelRequest {
            provider_id: provider_id.clone(),
            model_id: model_id.clone(),
            system_prompt: system_prompt.to_string(),
            user_prompt,
            frozen_packet_hash: hash_text(&format!("{packet_scope}|{user_text}")),
            timeout_seconds: 60,
            execution_mode: ExecutionMode::CouncilReview,
            metadata: json!({
                "actor": "elvin",
                "channel": channel,
                "reasoning_effort": effort,
            }),
        };

        let resp = adapter.complete(&req);
        if resp.status == ModelResponseStatus::Succeeded && !resp.text.trim().is_empty() {
            let (mut visible_reply, solo_intent) = extract_elvin_solo_task(resp.text.trim());
            let mut launched_task: Option<ElvinLaunchedTask> = None;
            let mut launched_project_id: Option<String> = None;

            if let Some(intent) = solo_intent {
                let matched_project = projects
                    .iter()
                    .find(|p| {
                        p.id.eq_ignore_ascii_case(intent.project_id.trim())
                            || p.name.eq_ignore_ascii_case(intent.project_id.trim())
                    })
                    .or_else(|| {
                        selected_project_id
                            .and_then(|pid| projects.iter().find(|p| p.id == pid))
                    });
                if let Some(proj) = matched_project {
                    let title = if intent.title.trim().is_empty() {
                        user_text.lines().next().unwrap_or(user_text).chars().take(60).collect::<String>()
                    } else {
                        intent.title.trim().chars().take(80).collect::<String>()
                    };
                    let mut description = if intent.description.trim().is_empty() {
                        user_text.to_string()
                    } else {
                        intent.description.trim().to_string()
                    };
                    if let Some(att_idx) = user_text.find("[첨부 ") {
                        if !description.contains("[첨부 ") {
                            description.push_str("\n\n");
                            description.push_str(&user_text[att_idx..]);
                        }
                    }

                    let launch_res: Result<(String, &'static str), String> = if dispatch_via_http {
                        dispatch_elvin_solo_task_to_local_server(&proj.id, &title, &description)
                            .map(|id| (id, "queued"))
                    } else {
                        self.create_task(TaskInput {
                            project_id: proj.id.clone(),
                            goal_version_id: None,
                            origin: "pwa".to_string(),
                            request_hash: None,
                            title: title.clone(),
                            description: description.clone(),
                            policy_state: "auto_allowed".to_string(),
                        })
                        .and_then(|task| {
                            let queued = autopilot::enqueue(
                                self,
                                autopilot::AutopilotJob {
                                    task_id: task.id.clone(),
                                    assign_to: Some("elvin".to_string()),
                                    solo: true,
                                },
                            )?;
                            Ok((task.id, if queued { "queued" } else { "off" }))
                        })
                        .map_err(|e| e.to_string())
                    };

                    match launch_res {
                        Ok((task_id, auto_state)) => {
                            if visible_reply.is_empty() {
                                visible_reply = format!(
                                    "알겠습니다, 대표님! {} 프로젝트를 바로 진행하겠습니다.",
                                    proj.name
                                );
                            }
                            visible_reply.push_str(&format!(
                                "\n\n🚀 [{}] 엘빈 단독 작업으로 바로 착수했습니다 (병렬 처리 큐 등록 · ID: {}).\n완료되면 3줄 영수증으로 보고드리겠습니다.",
                                proj.name,
                                task_id.chars().take(8).collect::<String>()
                            ));
                            launched_project_id = Some(proj.id.clone());
                            launched_task = Some(ElvinLaunchedTask {
                                id: task_id,
                                project_id: proj.id.clone(),
                                project_name: proj.name.clone(),
                                title,
                                autopilot: auto_state.to_string(),
                            });
                        }
                        Err(err) => {
                            visible_reply.push_str(&format!(
                                "\n\n⚠️ 작업을 접수하지 못했습니다: {err}"
                            ));
                        }
                    }
                }
            }
            let trimmed: String = visible_reply.trim().chars().take(3800).collect();
            ElvinDirectChatCoreOut {
                reply_text: trimmed,
                status: "processed",
                launched_project_id,
                launched_task,
                provider_id,
                model_id,
            }
        } else {
            let reason = resp
                .error_message
                .as_deref()
                .and_then(redact_diagnostic_text)
                .unwrap_or_else(|| "모델 응답을 받지 못했습니다".to_string());
            ElvinDirectChatCoreOut {
                reply_text: format!(
                    "엘빈 AI({provider_id}/{model_id}) 호출이 일시 실패했습니다: {reason}\n상단 AI 모델 설정에서 엘빈 모델을 다른 모델로 바꾸면 즉시 반영됩니다."
                ),
                status: "blocked",
                launched_project_id: None,
                launched_task: None,
                provider_id,
                model_id,
            }
        }
    }

    /// Natural-language multi-project auto-classifier & dispatcher ("✨ 자동 분류").
    /// Uses Elvin's configured model/effort to split a single natural-language instruction
    /// into one or more per-project tasks and enqueue them on each project's normal autopilot
    /// pipeline (council -> assigned employees -> review -> merge). Never guesses a demo
    /// project when the request is ambiguous.
    pub fn run_elvin_auto_dispatch(
        &mut self,
        text: &str,
        origin: &str,
        assign_to: Option<&str>,
        attachments_block: Option<&str>,
        run_autopilot: bool,
        dry_run: bool,
    ) -> CoreResult<ElvinAutoDispatchResult> {
        let cleaned = text.trim();
        let att_block = attachments_block
            .map(str::trim)
            .filter(|s| !s.is_empty());
        if cleaned.is_empty() && att_block.is_none() {
            return Err(CoreError::InvalidState(
                "지시 내용을 입력해 주세요.".to_string(),
            ));
        }

        let projects = self.list_projects()?;
        if projects.is_empty() {
            return Ok(ElvinAutoDispatchResult {
                status: "clarify".to_string(),
                tasks: Vec::new(),
                summary_ko: "등록된 프로젝트가 없습니다.".to_string(),
                question_ko: Some(
                    "등록된 프로젝트가 아직 없습니다. [프로젝트]에서 먼저 프로젝트를 등록해 주세요."
                        .to_string(),
                ),
                provider_id: String::new(),
                model_id: String::new(),
            });
        }

        let (provider_id, model_id, effort) = self
            .get_employee("elvin")
            .ok()
            .flatten()
            .map(|e| {
                (
                    e.default_provider,
                    e.default_model_id,
                    e.default_reasoning_effort,
                )
            })
            .unwrap_or_else(|| {
                (
                    "inferhub".to_string(),
                    "combo/ds1017".to_string(),
                    "max".to_string(),
                )
            });

        let project_directory: Vec<String> = projects
            .iter()
            .take(30)
            .map(|p| {
                let goal = self
                    .get_active_goal(&p.id)
                    .ok()
                    .map(|g| g.objective)
                    .unwrap_or_default();
                let folder = std::path::Path::new(&p.repository_root)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("");
                format!(
                    "- id: \"{}\" | 이름: \"{}\" | 폴더: \"{}\" | 요약: \"{}\" | 목표: \"{}\"",
                    p.id,
                    p.name,
                    folder,
                    p.summary.chars().take(120).collect::<String>(),
                    goal.chars().take(140).collect::<String>()
                )
            })
            .collect();

        let system_prompt = "\
당신은 조사병단 V2 지휘소의 총괄 오케스트레이터 '엘빈'의 프로젝트 자동 분류기입니다.\n\
대표님의 자연어 지시문을 읽고, 아래 [등록된 프로젝트 목록] 중 어느 프로젝트(들)에 맡길지 정확히 분류하고 작업별로 쪼개세요.\n\
규칙:\n\
1. 반드시 순수 JSON 객체 하나만 출력하세요. 마크다운 설명이나 잡담을 앞뒤에 붙이지 마세요.\n\
2. 지시문에 2개 이상의 프로젝트가 언급되면(예: '해비실은 ~하고, 국비실은 ~해줘'), 프로젝트별로 별도 task 항목으로 정확히 나누세요.\n\
3. 프로젝트 이름이 직접 없더라도 도메인/폴더/목표로 단 하나의 프로젝트가 명확히 특정되면(예: '오퍼월'->리워드 오퍼월, '조사병단/지휘소'->AI 총괄 관리) 그 프로젝트 id를 고르세요.\n\
4. 어느 프로젝트의 일인지 정말 애매하면 절대로 'V2 Core Demo' 등 엉뚱한 프로젝트를 찍지 말고 status를 \"clarify\"로, tasks를 []로 두고 question_ko에 친절하게 되물으세요.\n\
5. 각 task의 project_id는 반드시 아래 목록의 정확한 id 값을 그대로 쓰세요.\n\
6. 각 task의 title은 50자 이내 구체적 한국어 제목, description은 해당 프로젝트 담당 직원이 바로 작업할 수 있는 구체적 지시문으로 쓰세요.\n\
출력 JSON 스키마:\n\
{\"status\":\"dispatch\"|\"clarify\",\"tasks\":[{\"project_id\":\"...\",\"title\":\"...\",\"description\":\"...\"}],\"question_ko\":\"...\"}";

        let user_prompt = format!(
            "[등록된 프로젝트 목록]\n{}\n\n[대표님 지시문]\n{}",
            project_directory.join("\n"),
            cleaned
        );

        let parsed_plan = match resolve_provider_with_effort(&provider_id, &model_id, Some(&effort)) {
            Ok(adapter) => {
                let req = ModelRequest {
                    provider_id: provider_id.clone(),
                    model_id: model_id.clone(),
                    system_prompt: system_prompt.to_string(),
                    user_prompt,
                    frozen_packet_hash: hash_text(&format!("elvin-auto-dispatch|{cleaned}")),
                    timeout_seconds: 60,
                    execution_mode: ExecutionMode::CouncilReview,
                    metadata: json!({
                        "actor": "elvin",
                        "channel": "auto_dispatch",
                        "reasoning_effort": effort,
                    }),
                };
                let resp = adapter.complete(&req);
                if resp.status == ModelResponseStatus::Succeeded && !resp.text.trim().is_empty() {
                    parse_auto_dispatch_plan(resp.text.trim(), &projects)
                } else {
                    fallback_auto_dispatch_plan(cleaned, &projects)
                }
            }
            Err(_) => fallback_auto_dispatch_plan(cleaned, &projects),
        };

        let mut planned_items = parsed_plan.tasks;
        // Safety fallback: if LLM returned clarify/empty even though the user literally named
        // registered project(s) verbatim, recover cleanly using deterministic name matching.
        if planned_items.is_empty() && !cleaned.is_empty() {
            let det = match_projects_deterministically(cleaned, &projects);
            if !det.is_empty() {
                let fallback_title: String = cleaned
                    .lines()
                    .next()
                    .unwrap_or(cleaned)
                    .chars()
                    .take(60)
                    .collect();
                for proj in det {
                    planned_items.push(PlannedAutoDispatchItem {
                        project_id: proj.id,
                        project_name: proj.name,
                        title: fallback_title.clone(),
                        description: cleaned.to_string(),
                    });
                }
            }
        }

        if planned_items.is_empty() {
            let names: Vec<String> = projects
                .iter()
                .filter(|p| !p.name.eq_ignore_ascii_case("V2 Core Demo"))
                .take(10)
                .map(|p| p.name.clone())
                .collect();
            let default_q = format!(
                "어느 프로젝트에서 진행할 일인지 알려 주세요! (예: \"해비실 ... 해줘\" 또는 드롭다운에서 직접 선택)\n등록된 프로젝트: {}",
                if names.is_empty() {
                    projects
                        .iter()
                        .map(|p| p.name.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                } else {
                    names.join(", ")
                }
            );
            let question = parsed_plan
                .question_ko
                .filter(|q| !q.trim().is_empty())
                .unwrap_or(default_q);
            return Ok(ElvinAutoDispatchResult {
                status: "clarify".to_string(),
                tasks: Vec::new(),
                summary_ko: question.clone(),
                question_ko: Some(question),
                provider_id,
                model_id,
            });
        }

        if dry_run {
            let items: Vec<ElvinAutoDispatchTaskItem> = planned_items
                .into_iter()
                .map(|it| ElvinAutoDispatchTaskItem {
                    id: String::new(),
                    project_id: it.project_id,
                    project_name: it.project_name,
                    title: it.title,
                    description: it.description,
                    autopilot: "dry_run".to_string(),
                })
                .collect();
            let labels: Vec<String> = items
                .iter()
                .map(|t| format!("[{}] {}", t.project_name, t.title))
                .collect();
            return Ok(ElvinAutoDispatchResult {
                status: "dry_run".to_string(),
                summary_ko: format!(
                    "{}개 프로젝트로 자동 분류 예정: {}",
                    items.len(),
                    labels.join(" · ")
                ),
                tasks: items,
                question_ko: None,
                provider_id,
                model_id,
            });
        }

        let clean_origin = if origin.trim().is_empty() {
            "pwa"
        } else {
            origin.trim()
        };
        let clean_assign = assign_to
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        let mut created: Vec<ElvinAutoDispatchTaskItem> = Vec::new();
        for item in planned_items {
            let mut full_desc = item.description.clone();
            if let Some(att) = att_block {
                if !full_desc.contains("[첨부 ") {
                    if !full_desc.is_empty() {
                        full_desc.push_str("\n\n");
                    }
                    full_desc.push_str(att);
                }
            }
            let task = self.create_task(TaskInput {
                project_id: item.project_id.clone(),
                goal_version_id: None,
                origin: clean_origin.to_string(),
                request_hash: None,
                title: item.title.clone(),
                description: full_desc.clone(),
                policy_state: "auto_allowed".to_string(),
            })?;
            let queued = run_autopilot
                && autopilot::enqueue(
                    self,
                    autopilot::AutopilotJob {
                        task_id: task.id.clone(),
                        assign_to: clean_assign.clone(),
                        solo: false,
                    },
                )?;
            created.push(ElvinAutoDispatchTaskItem {
                id: task.id,
                project_id: item.project_id,
                project_name: item.project_name,
                title: item.title,
                description: full_desc,
                autopilot: if queued {
                    "queued".to_string()
                } else {
                    "off".to_string()
                },
            });
        }

        let labels: Vec<String> = created
            .iter()
            .map(|t| format!("[{}] {}", t.project_name, t.title))
            .collect();
        let summary_ko = format!(
            "✨ {}건 자동 분류 완료: {}",
            created.len(),
            labels.join(" · ")
        );

        Ok(ElvinAutoDispatchResult {
            status: "dispatched".to_string(),
            tasks: created,
            summary_ko,
            question_ko: None,
            provider_id,
            model_id,
        })
    }

    fn get_telegram_outbox_by_inbound(
        &self,
        inbound_id: &str,
    ) -> CoreResult<Option<TelegramOutboxRecord>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT id, inbound_message_id, chat_id, reply_to_message_id, project_id, body_text, body_hash, policy_state, status, approved_by, receipt_id, created_at, updated_at FROM telegram_outbox WHERE inbound_message_id = ?",
                [inbound_id],
                outbox_from_row,
            )
            .optional()?)
    }

    pub fn get_telegram_last_update_id(&self, bot_key: &str) -> CoreResult<Option<i64>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT last_update_id FROM telegram_poll_state WHERE bot_key = ?",
                [bot_key],
                |row| row.get(0),
            )
            .optional()?)
    }

    pub fn set_telegram_last_update_id(
        &mut self,
        bot_key: &str,
        last_update_id: i64,
    ) -> CoreResult<()> {
        let timestamp = now();
        let tx = self.immediate_transaction()?;
        tx.execute(
            "INSERT INTO telegram_poll_state (bot_key, last_update_id, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(bot_key) DO UPDATE SET last_update_id = MAX(last_update_id, excluded.last_update_id), updated_at = excluded.updated_at",
            params![bot_key, last_update_id, timestamp],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn list_approved_telegram_outbox(
        &self,
        limit: usize,
    ) -> CoreResult<Vec<TelegramOutboxRecord>> {
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let mut statement = self.conn().prepare(
            "SELECT id, inbound_message_id, chat_id, reply_to_message_id, project_id, body_text, body_hash, policy_state, status, approved_by, receipt_id, created_at, updated_at FROM telegram_outbox WHERE status = 'approved' ORDER BY created_at ASC, id ASC LIMIT ?1",
        )?;
        let rows = statement.query_map([limit], outbox_from_row)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    fn list_pending_run_receipt_outbox_ids(&self, limit: usize) -> CoreResult<Vec<String>> {
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let mut statement = self.conn().prepare(
            "SELECT o.id FROM telegram_outbox o
             INNER JOIN telegram_messages m ON m.id = o.inbound_message_id
             WHERE o.status = 'pending_approval' AND m.command_name = 'run_receipt'
             ORDER BY o.created_at ASC, o.id ASC LIMIT ?1",
        )?;
        let rows = statement.query_map([limit], |row| row.get::<_, String>(0))?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Enqueues one `pending_approval` Telegram outbox report per chat for a finished Run
    /// using the structured Option-A CEO memo format (task, 3-line core receipt, Elvin's
    /// confirmation request, 3 recommended choices, and web deep link). Deduplicated per `(chat_id, run_id)`.
    pub fn enqueue_run_receipt_notifications(
        &mut self,
        run_id: &str,
        chat_ids: &[String],
    ) -> CoreResult<Vec<TelegramOutboxRecord>> {
        let receipt = self.build_run_receipt(run_id)?;
        let (header, report_body) = self.format_telegram_run_report(run_id, &receipt)?;
        let safe_body = redact_multiline_reply(&report_body, 3800);
        let body_hash = hash_text(&safe_body);
        let origin_message_id = format!("run-receipt:{}", receipt.run_id);

        let mut created = Vec::new();
        for raw_chat in chat_ids {
            let chat_id = raw_chat.trim();
            if chat_id.is_empty() {
                continue;
            }
            let request_hash = hash_text(&format!("telegram-receipt|{chat_id}|{}", receipt.run_id));
            if self
                .find_telegram_message(chat_id, &origin_message_id, &request_hash)?
                .is_some()
            {
                continue;
            }
            let msg_id = new_id();
            let outbox_id = new_id();
            let timestamp = now();
            let summary = redact_diagnostic_text(&header).unwrap_or_else(|| "run_receipt".into());
            let tx = self.immediate_transaction()?;
            tx.execute(
                "INSERT INTO telegram_messages (id, chat_id, origin_message_id, reply_target_message_id, actor, project_id, command_name, raw_text_hash, redacted_summary, request_hash, linked_task_id, status, created_at) VALUES (?, ?, ?, NULL, 'v2-core', ?, 'run_receipt', ?, ?, ?, ?, 'processed', ?)",
                params![
                    msg_id,
                    chat_id,
                    origin_message_id,
                    receipt.project_id,
                    body_hash,
                    summary,
                    request_hash,
                    receipt.task_id,
                    timestamp
                ],
            )?;
            tx.execute(
                "INSERT INTO telegram_outbox (id, inbound_message_id, chat_id, reply_to_message_id, project_id, body_text, body_hash, policy_state, status, approved_by, receipt_id, created_at, updated_at) VALUES (?, ?, ?, '', ?, ?, ?, 'approval_pending', 'pending_approval', NULL, NULL, ?, ?)",
                params![
                    outbox_id,
                    msg_id,
                    chat_id,
                    receipt.project_id,
                    safe_body,
                    body_hash,
                    timestamp,
                    timestamp
                ],
            )?;
            append_event(
                &tx,
                "telegram_outbox",
                &outbox_id,
                Some(&receipt.task_id),
                Some(&receipt.run_id),
                "telegram_run_receipt_enqueued",
                "v2-core",
                json!({
                    "chat_id": chat_id,
                    "run_id": receipt.run_id,
                    "outbox_id": outbox_id,
                    "policy_state": "approval_pending"
                }),
            )?;
            tx.commit()?;
            if let Some(rec) = self.get_telegram_outbox(&outbox_id)? {
                created.push(rec);
            }
        }
        Ok(created)
    }

    fn format_telegram_run_report(
        &self,
        run_id: &str,
        receipt: &crate::receipt::RunReceipt,
    ) -> CoreResult<(String, String)> {
        let project_name = self
            .get_project(&receipt.project_id)?
            .map(|p| p.name)
            .unwrap_or_else(|| receipt.project_id.clone());
        let task = self.get_task(&receipt.task_id)?;
        let task_title = task
            .as_ref()
            .map(|t| t.title.clone())
            .unwrap_or_else(|| receipt.task_id.clone());
        let order_summary = task
            .as_ref()
            .map(|t| compact_task_order(&t.description, &t.title))
            .unwrap_or_else(|| task_title.clone());

        let ir_status = self.independent_review_status(run_id).ok();
        let latest_ir = ir_status.as_ref().and_then(|s| s.latest.as_ref());
        let weak_status = self.check_weakening_status(run_id).ok();
        let weak_count = weak_status.as_ref().map(|w| w.findings.len()).unwrap_or(0);
        let weak_blocked = weak_status
            .as_ref()
            .map(|w| w.approval_blocked)
            .unwrap_or(false);

        let is_merged = receipt.run_state == "merged";
        let is_stuck = matches!(
            receipt.run_state.as_str(),
            "failed" | "blocked" | "rejected" | "expired"
        ) || latest_ir
            .map(|r| r.status == crate::review::REVIEW_FAIL)
            .unwrap_or(false);

        let badge = if is_merged {
            "✅ [반영 완료"
        } else if is_stuck {
            "🔴 [막힘 · 확인 필요"
        } else {
            "🟡 [컨펌 필요"
        };
        let header = format!("{badge} · {project_name}] {task_title}");

        let elvin_request = latest_ir
            .and_then(|r| r.ceo_request_ko.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| {
                if is_merged {
                    "요청하신 작업이 반영까지 완료되었습니다. 결과를 확인하시고 추가 수정이 필요하면 말씀해 주세요.".to_string()
                } else if weak_blocked || weak_count > 0 {
                    format!("기존 테스트·검사 {weak_count}곳이 바뀌어 자동 합병을 멈췄습니다. 의도한 변경인지 확인 후 합병 여부를 결정해 주세요.")
                } else if latest_ir.is_some_and(|r| r.status == crate::review::REVIEW_FAIL) {
                    "다른 AI 독립 검수에서 꼭 고칠 문제가 발견되었습니다. 지적을 보고 수정 지시를 내려 주세요.".to_string()
                } else if latest_ir.is_some_and(|r| r.status != crate::review::REVIEW_PASS) {
                    "자동 검수만으로 확정하기 어려워 대표님 직접 확인이 필요합니다. 링크에서 내용을 보고 결정해 주세요.".to_string()
                } else if is_stuck {
                    "진행 중 문제가 생겨 멈췄습니다. 아래 링크에서 원인을 확인하고 재시도나 방향 수정 의견을 남겨 주세요.".to_string()
                } else {
                    "작업과 검증이 끝났습니다. 실제 프로젝트에 반영(합병)해도 될지 확인해 주세요.".to_string()
                }
            });

        let fallback_choices: [&str; 3] = if is_merged {
            [
                "이어서 다음 작업",
                "불편한 점 수정 요청",
                "핵심만 3줄 다시 요약",
            ]
        } else if weak_blocked || weak_count > 0 {
            [
                "테스트 원복 후 재작업",
                "변경 이유 쉽게 설명",
                "다른 방식으로 수정",
            ]
        } else if latest_ir.is_some_and(|r| r.status != crate::review::REVIEW_PASS) {
            ["지적사항 전부 수정", "일부만 수정 요청", "핵심 위험 재점검"]
        } else if is_stuck {
            [
                "범위 줄여서 재시도",
                "원인 해결 후 재시도",
                "다른 대안 2가지 제안",
            ]
        } else {
            [
                "반영 후 다음 작업",
                "이 부분만 수정해 줘",
                "한 번 더 검수해 줘",
            ]
        };

        let mut choices: Vec<String> = Vec::new();
        if let Some(ir) = latest_ir {
            for r in &ir.suggested_replies {
                if choices.len() >= 3 {
                    break;
                }
                let label = r.label.trim();
                if !label.is_empty() && !choices.iter().any(|c| c == label) {
                    choices.push(label.to_string());
                }
            }
        }
        for fb in fallback_choices {
            if choices.len() >= 3 {
                break;
            }
            if !choices.iter().any(|c| c == fb) {
                choices.push(fb.to_string());
            }
        }

        let circled = ["①", "②", "③"];
        let choices_block = choices
            .iter()
            .take(3)
            .enumerate()
            .map(|(i, label)| format!("{} {label}", circled[i]))
            .collect::<Vec<_>>()
            .join("\n");

        let link = format!("{}/?job={}", public_hq_base_url(), receipt.task_id);
        let body = format!(
            "{header}\n\n1. 시킨 일\n- {order_summary}\n\n2. 진행 요약\n{}\n\n3. 엘빈의 요청 · 컨펌할 내용\n- {elvin_request}\n\n4. 추천 선택지\n{choices_block}\n\n🔗 이 작업 바로 열기: {link}",
            receipt.text
        );
        Ok((header, body))
    }

    pub fn sync_telegram_once<T: TelegramTransport>(
        &mut self,
        config: &TelegramBotConfig,
        transport: &T,
        max_dispatch: usize,
    ) -> CoreResult<TelegramSyncCycleReport> {
        if config.bot_token.as_deref().unwrap_or("").trim().is_empty() {
            return Err(CoreError::PolicyBlocked(
                "V2_TELEGRAM_BOT_TOKEN is not configured; refusing live Telegram sync".to_string(),
            ));
        }

        let bot_key = config.bot_key();
        let offset_before = self.get_telegram_last_update_id(&bot_key)?;
        let request_offset = offset_before.map(|last| last.saturating_add(1));
        let updates = transport.get_updates(config, request_offset)?;

        let mut max_seen_update_id = offset_before;
        let mut ingested_new = 0usize;
        let mut deduplicated = 0usize;
        let mut skipped_unauthorized = 0usize;
        let mut skipped_non_text = 0usize;
        let mut auto_approved = 0usize;

        for update in &updates {
            max_seen_update_id = Some(
                max_seen_update_id
                    .map(|prev| prev.max(update.update_id))
                    .unwrap_or(update.update_id),
            );

            if !config.is_chat_allowed(&update.chat_id, &update.chat_type) {
                skipped_unauthorized += 1;
                continue;
            }

            let Some(text) = update
                .text
                .as_deref()
                .map(str::trim)
                .filter(|t| !t.is_empty())
            else {
                skipped_non_text += 1;
                continue;
            };

            let is_natural = matches!(
                TelegramCommand::parse(text),
                TelegramCommand::NaturalChat(_)
            );
            let stop_typing = Arc::new(AtomicBool::new(false));
            let typing_handle = if is_natural {
                let _ = transport.send_chat_action(config, &update.chat_id, "typing");
                let stop_flag = Arc::clone(&stop_typing);
                let cfg_clone = config.clone();
                let chat_clone = update.chat_id.clone();
                let use_reqwest = transport.supports_background_typing();
                if use_reqwest {
                    Some(std::thread::spawn(move || {
                        let bg_transport = ReqwestTelegramTransport;
                        for _ in 0..20 {
                            for _ in 0..40 {
                                if stop_flag.load(Ordering::Relaxed) {
                                    return;
                                }
                                std::thread::sleep(Duration::from_millis(100));
                            }
                            if stop_flag.load(Ordering::Relaxed) {
                                return;
                            }
                            let _ =
                                bg_transport.send_chat_action(&cfg_clone, &chat_clone, "typing");
                        }
                    }))
                } else {
                    None
                }
            } else {
                None
            };

            let report = self.ingest_telegram_live(TelegramIngressInput {
                chat_id: update.chat_id.clone(),
                origin_message_id: update.message_id.clone(),
                actor: update.actor.clone(),
                text: text.to_string(),
            })?;

            stop_typing.store(true, Ordering::Relaxed);
            if let Some(handle) = typing_handle {
                let _ = handle.join();
            }

            if report.deduplicated {
                deduplicated += 1;
            } else {
                ingested_new += 1;
                if let Some(approver) = config
                    .auto_approve_actor
                    .as_deref()
                    .map(str::trim)
                    .filter(|a| !a.is_empty())
                {
                    if report.outbox.status == "pending_approval" {
                        self.approve_telegram_outbox(&report.outbox.id, approver)?;
                        auto_approved += 1;
                    }
                }
            }
        }

        if let Some(new_last) = max_seen_update_id {
            if Some(new_last) != offset_before {
                self.set_telegram_last_update_id(&bot_key, new_last)?;
            }
        }

        if let Some(approver) = config
            .auto_approve_actor
            .as_deref()
            .map(str::trim)
            .filter(|a| !a.is_empty())
        {
            for outbox_id in self.list_pending_run_receipt_outbox_ids(max_dispatch.max(1))? {
                self.approve_telegram_outbox(&outbox_id, approver)?;
                auto_approved += 1;
            }
        }

        let approved_items = self.list_approved_telegram_outbox(max_dispatch.max(1))?;
        let mut dispatched_sent = 0usize;
        let mut dispatch_errors = Vec::new();
        for item in approved_items {
            match transport.send_message(
                config,
                &item.chat_id,
                &item.reply_to_message_id,
                &item.body_text,
            ) {
                Ok(receipt_id) => {
                    self.record_telegram_outbox_sent(&item.id, &receipt_id)?;
                    dispatched_sent += 1;
                }
                Err(err) => {
                    let safe_err = redact_diagnostic_text(&err.to_string())
                        .unwrap_or_else(|| "telegram sendMessage failed".to_string());
                    dispatch_errors.push(TelegramDispatchError {
                        outbox_id: item.id,
                        error: safe_err,
                    });
                }
            }
        }

        Ok(TelegramSyncCycleReport {
            bot_key,
            offset_before,
            offset_after: max_seen_update_id,
            updates_fetched: updates.len(),
            ingested_new,
            deduplicated,
            skipped_unauthorized,
            skipped_non_text,
            auto_approved,
            dispatched_sent,
            dispatch_errors,
        })
    }
}

pub const DEFAULT_TELEGRAM_API_BASE: &str = "https://api.telegram.org";
pub const DEFAULT_PUBLIC_HQ_URL: &str = "https://scout.andgivemarketing.com";

fn public_hq_base_url() -> String {
    std::env::var("V2_PUBLIC_URL")
        .ok()
        .map(|v| v.trim().trim_end_matches('/').to_string())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| DEFAULT_PUBLIC_HQ_URL.to_string())
}

fn compact_task_order(description: &str, fallback_title: &str) -> String {
    let text = description
        .lines()
        .map(str::trim)
        .filter(|line| {
            !line.is_empty()
                && !line.starts_with("[첨부 ")
                && !line.contains("/api/v1/attachments/")
        })
        .take(2)
        .collect::<Vec<_>>()
        .join(" ");
    let chosen = if text.is_empty() {
        fallback_title.trim()
    } else {
        text.as_str()
    };
    let count = chosen.chars().count();
    if count <= 140 {
        chosen.to_string()
    } else {
        let kept: String = chosen.chars().take(139).collect();
        format!("{kept}…")
    }
}

/// On unless `V2_TELEGRAM_RUN_RECEIPT` is 0/false/off/no.
pub fn telegram_run_receipt_enabled_from_env() -> bool {
    std::env::var("V2_TELEGRAM_RUN_RECEIPT")
        .map(|raw| {
            !matches!(
                raw.trim().to_ascii_lowercase().as_str(),
                "0" | "false" | "off" | "no"
            )
        })
        .unwrap_or(true)
}

fn redact_multiline_reply(raw: &str, max_chars: usize) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut prev_blank = true;
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if !prev_blank {
                lines.push(String::new());
                prev_blank = true;
            }
        } else if let Some(clean) = redact_secrets_in_text(trimmed) {
            lines.push(clean);
            prev_blank = false;
        }
    }
    while lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    let joined = lines.join("\n");
    if joined.is_empty() {
        return "처리 완료".to_string();
    }
    joined.chars().take(max_chars).collect()
}

#[derive(Clone)]
pub struct TelegramBotConfig {
    pub bot_token: Option<String>,
    pub api_base: String,
    pub allowed_chat_ids: Vec<String>,
    pub allow_group_chats: bool,
    pub poll_timeout_seconds: u64,
    pub http_timeout_seconds: u64,
    pub auto_approve_actor: Option<String>,
}

impl fmt::Debug for TelegramBotConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("TelegramBotConfig")
            .field("bot_token", &self.bot_token.as_ref().map(|_| "[REDACTED]"))
            .field("api_base", &self.api_base)
            .field("allowed_chat_ids", &self.allowed_chat_ids)
            .field("allow_group_chats", &self.allow_group_chats)
            .field("poll_timeout_seconds", &self.poll_timeout_seconds)
            .field("http_timeout_seconds", &self.http_timeout_seconds)
            .field("auto_approve_actor", &self.auto_approve_actor)
            .finish()
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct TelegramBotReadiness {
    pub status: String,
    pub api_base: String,
    pub bot_token_configured: bool,
    pub allowed_chat_ids_count: usize,
    pub allow_group_chats: bool,
    pub poll_timeout_seconds: u64,
    pub auto_approve_enabled: bool,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TelegramIncomingUpdate {
    pub update_id: i64,
    pub chat_id: String,
    pub chat_type: String,
    pub message_id: String,
    pub actor: String,
    pub text: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TelegramDispatchError {
    pub outbox_id: String,
    pub error: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct TelegramSyncCycleReport {
    pub bot_key: String,
    pub offset_before: Option<i64>,
    pub offset_after: Option<i64>,
    pub updates_fetched: usize,
    pub ingested_new: usize,
    pub deduplicated: usize,
    pub skipped_unauthorized: usize,
    pub skipped_non_text: usize,
    pub auto_approved: usize,
    pub dispatched_sent: usize,
    pub dispatch_errors: Vec<TelegramDispatchError>,
}

impl TelegramBotConfig {
    pub fn from_env() -> Self {
        let bot_token = std::env::var("V2_TELEGRAM_BOT_TOKEN")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty());
        let api_base = std::env::var("V2_TELEGRAM_API_BASE")
            .ok()
            .map(|v| v.trim().trim_end_matches('/').to_string())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| DEFAULT_TELEGRAM_API_BASE.to_string());
        let allowed_chat_ids = std::env::var("V2_TELEGRAM_ALLOWED_CHAT_IDS")
            .ok()
            .map(|raw| {
                raw.split(',')
                    .map(|part| part.trim().to_string())
                    .filter(|part| !part.is_empty())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let allow_group_chats = std::env::var("V2_TELEGRAM_ALLOW_GROUP_CHATS")
            .ok()
            .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
            .unwrap_or(false);
        let poll_timeout_seconds = std::env::var("V2_TELEGRAM_POLL_TIMEOUT_SECONDS")
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
            .unwrap_or(25)
            .min(50);
        let http_timeout_seconds = std::env::var("V2_TELEGRAM_HTTP_TIMEOUT_SECONDS")
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
            .unwrap_or(poll_timeout_seconds.saturating_add(10))
            .max(poll_timeout_seconds.saturating_add(5));
        let auto_approve_actor = std::env::var("V2_TELEGRAM_AUTO_APPROVE_ACTOR")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty());
        Self {
            bot_token,
            api_base,
            allowed_chat_ids,
            allow_group_chats,
            poll_timeout_seconds,
            http_timeout_seconds,
            auto_approve_actor,
        }
    }

    pub fn readiness(&self) -> TelegramBotReadiness {
        let configured = self
            .bot_token
            .as_deref()
            .map(|t| !t.trim().is_empty())
            .unwrap_or(false);
        TelegramBotReadiness {
            status: if configured {
                "ready".to_string()
            } else {
                "blocked".to_string()
            },
            api_base: self.api_base.clone(),
            bot_token_configured: configured,
            allowed_chat_ids_count: self.allowed_chat_ids.len(),
            allow_group_chats: self.allow_group_chats,
            poll_timeout_seconds: self.poll_timeout_seconds,
            auto_approve_enabled: self
                .auto_approve_actor
                .as_deref()
                .map(|v| !v.trim().is_empty())
                .unwrap_or(false),
            message: if configured {
                "Telegram Bot token configured; ready for getUpdates/sendMessage daemon".to_string()
            } else {
                "V2_TELEGRAM_BOT_TOKEN is missing; live Telegram polling is blocked".to_string()
            },
        }
    }

    pub fn bot_key(&self) -> String {
        match self.bot_token.as_deref() {
            Some(token) if !token.trim().is_empty() => {
                let hashed = hash_text(&format!("tg-bot|{}|{}", self.api_base, token.trim()));
                format!("bot-{}", &hashed[..16])
            }
            _ => "bot-unconfigured".to_string(),
        }
    }

    pub fn is_chat_allowed(&self, chat_id: &str, chat_type: &str) -> bool {
        if !self.allow_group_chats && chat_type != "private" {
            return false;
        }
        if self.allowed_chat_ids.is_empty() {
            return true;
        }
        self.allowed_chat_ids
            .iter()
            .any(|allowed| allowed == chat_id)
    }
}

pub trait TelegramTransport: Send + Sync {
    fn get_updates(
        &self,
        config: &TelegramBotConfig,
        offset: Option<i64>,
    ) -> CoreResult<Vec<TelegramIncomingUpdate>>;

    fn send_message(
        &self,
        config: &TelegramBotConfig,
        chat_id: &str,
        reply_to_message_id: &str,
        text: &str,
    ) -> CoreResult<String>;

    fn send_chat_action(
        &self,
        _config: &TelegramBotConfig,
        _chat_id: &str,
        _action: &str,
    ) -> CoreResult<()> {
        Ok(())
    }

    fn supports_background_typing(&self) -> bool {
        false
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ReqwestTelegramTransport;

impl ReqwestTelegramTransport {
    fn endpoint(config: &TelegramBotConfig, method: &str) -> CoreResult<String> {
        let token = config
            .bot_token
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .ok_or_else(|| {
                CoreError::PolicyBlocked("V2_TELEGRAM_BOT_TOKEN is not configured".to_string())
            })?;
        Ok(format!(
            "{}/bot{token}/{method}",
            config.api_base.trim_end_matches('/')
        ))
    }

    fn build_client(config: &TelegramBotConfig) -> CoreResult<Client> {
        Client::builder()
            .timeout(Duration::from_secs(config.http_timeout_seconds.max(5)))
            .build()
            .map_err(|_| CoreError::InvalidState("failed to initialize HTTP client".to_string()))
    }
}

impl TelegramTransport for ReqwestTelegramTransport {
    fn get_updates(
        &self,
        config: &TelegramBotConfig,
        offset: Option<i64>,
    ) -> CoreResult<Vec<TelegramIncomingUpdate>> {
        let url = Self::endpoint(config, "getUpdates")?;
        let client = Self::build_client(config)?;
        let mut payload = json!({
            "timeout": config.poll_timeout_seconds,
            "allowed_updates": ["message"]
        });
        if let Some(off) = offset {
            payload["offset"] = json!(off);
        }
        let response = client.post(url).json(&payload).send().map_err(|err| {
            let kind = if err.is_timeout() {
                "timeout"
            } else {
                "network"
            };
            CoreError::InvalidState(format!("Telegram getUpdates {kind} error"))
        })?;
        let status = response.status().as_u16();
        let body: Value = response.json().map_err(|_| {
            CoreError::InvalidState(format!(
                "Telegram getUpdates invalid JSON response (status={status})"
            ))
        })?;
        if status >= 400 || body.get("ok").and_then(Value::as_bool) != Some(true) {
            let desc = body
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or("unknown error");
            return Err(CoreError::InvalidState(format!(
                "Telegram getUpdates failed (status={status}): {desc}"
            )));
        }
        let mut out = Vec::new();
        if let Some(items) = body.get("result").and_then(Value::as_array) {
            for item in items {
                let Some(update_id) = item.get("update_id").and_then(Value::as_i64) else {
                    continue;
                };
                let Some(msg) = item.get("message") else {
                    continue;
                };
                let Some(message_id) = msg.get("message_id").and_then(Value::as_i64) else {
                    continue;
                };
                let Some(chat) = msg.get("chat") else {
                    continue;
                };
                let Some(chat_id) = chat.get("id").and_then(Value::as_i64) else {
                    continue;
                };
                let chat_type = chat
                    .get("type")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown")
                    .to_string();
                let actor = msg
                    .get("from")
                    .and_then(|from| {
                        from.get("username")
                            .and_then(Value::as_str)
                            .map(|u| format!("@{u}"))
                            .or_else(|| {
                                from.get("id")
                                    .and_then(Value::as_i64)
                                    .map(|id| format!("tg-user-{id}"))
                            })
                    })
                    .unwrap_or_else(|| "telegram-user".to_string());
                let text = msg
                    .get("text")
                    .and_then(Value::as_str)
                    .map(ToString::to_string);
                out.push(TelegramIncomingUpdate {
                    update_id,
                    chat_id: chat_id.to_string(),
                    chat_type,
                    message_id: message_id.to_string(),
                    actor,
                    text,
                });
            }
        }
        Ok(out)
    }

    fn send_message(
        &self,
        config: &TelegramBotConfig,
        chat_id: &str,
        reply_to_message_id: &str,
        text: &str,
    ) -> CoreResult<String> {
        let url = Self::endpoint(config, "sendMessage")?;
        let client = Self::build_client(config)?;
        let mut payload = json!({
            "chat_id": chat_id,
            "text": text,
        });
        if let Ok(reply_id) = reply_to_message_id.trim().parse::<i64>() {
            payload["reply_parameters"] = json!({
                "message_id": reply_id,
                "allow_sending_without_reply": true
            });
        }
        let response = client.post(url).json(&payload).send().map_err(|err| {
            let kind = if err.is_timeout() {
                "timeout"
            } else {
                "network"
            };
            CoreError::InvalidState(format!("Telegram sendMessage {kind} error"))
        })?;
        let status = response.status().as_u16();
        let body: Value = response.json().map_err(|_| {
            CoreError::InvalidState(format!(
                "Telegram sendMessage invalid JSON response (status={status})"
            ))
        })?;
        if status >= 400 || body.get("ok").and_then(Value::as_bool) != Some(true) {
            let desc = body
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or("unknown error");
            return Err(CoreError::InvalidState(format!(
                "Telegram sendMessage failed (status={status}): {desc}"
            )));
        }
        let receipt_id = body
            .get("result")
            .and_then(|r| r.get("message_id"))
            .and_then(Value::as_i64)
            .map(|id| format!("tg-msg-{id}"))
            .unwrap_or_else(|| format!("tg-sent-{}", new_id()));
        Ok(receipt_id)
    }

    fn send_chat_action(
        &self,
        config: &TelegramBotConfig,
        chat_id: &str,
        action: &str,
    ) -> CoreResult<()> {
        let url = Self::endpoint(config, "sendChatAction")?;
        let client = Client::builder()
            .timeout(Duration::from_secs(5))
            .build()
            .map_err(|_| CoreError::InvalidState("failed to initialize HTTP client".to_string()))?;
        let payload = json!({
            "chat_id": chat_id,
            "action": action,
        });
        let _ = client.post(url).json(&payload).send();
        Ok(())
    }

    fn supports_background_typing(&self) -> bool {
        true
    }
}

pub fn run_telegram_daemon<T: TelegramTransport>(
    ledger: &mut Ledger,
    config: &TelegramBotConfig,
    transport: &T,
    poll_interval_ms: u64,
    max_dispatch: usize,
    max_cycles: Option<usize>,
) -> CoreResult<Vec<TelegramSyncCycleReport>> {
    if config.bot_token.as_deref().unwrap_or("").trim().is_empty() {
        return Err(CoreError::PolicyBlocked(
            "V2_TELEGRAM_BOT_TOKEN is not configured; cannot start Telegram daemon".to_string(),
        ));
    }
    let mut reports = Vec::new();
    let mut cycle = 0usize;
    loop {
        cycle += 1;
        match ledger.sync_telegram_once(config, transport, max_dispatch) {
            Ok(report) => {
                if let Ok(line) = serde_json::to_string(&report) {
                    println!("{line}");
                }
                reports.push(report);
            }
            Err(err) => {
                let safe_err = redact_diagnostic_text(&err.to_string())
                    .unwrap_or_else(|| "telegram daemon sync error".to_string());
                eprintln!("telegram-daemon cycle={cycle} error={safe_err}");
            }
        }
        if let Some(limit) = max_cycles {
            if cycle >= limit {
                break;
            }
        }
        if poll_interval_ms > 0 {
            std::thread::sleep(Duration::from_millis(poll_interval_ms));
        }
    }
    Ok(reports)
}

fn message_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<TelegramMessageRecord> {
    Ok(TelegramMessageRecord {
        id: row.get(0)?,
        chat_id: row.get(1)?,
        origin_message_id: row.get(2)?,
        reply_target_message_id: row.get(3)?,
        actor: row.get(4)?,
        project_id: row.get(5)?,
        command_name: row.get(6)?,
        raw_text_hash: row.get(7)?,
        redacted_summary: row.get(8)?,
        request_hash: row.get(9)?,
        linked_task_id: row.get(10)?,
        status: row.get(11)?,
        created_at: row.get(12)?,
    })
}

fn outbox_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<TelegramOutboxRecord> {
    Ok(TelegramOutboxRecord {
        id: row.get(0)?,
        inbound_message_id: row.get(1)?,
        chat_id: row.get(2)?,
        reply_to_message_id: row.get(3)?,
        project_id: row.get(4)?,
        body_text: row.get(5)?,
        body_hash: row.get(6)?,
        policy_state: row.get(7)?,
        status: row.get(8)?,
        approved_by: row.get(9)?,
        receipt_id: row.get(10)?,
        created_at: row.get(11)?,
        updated_at: row.get(12)?,
    })
}

const ELVIN_SOLO_TAG_PREFIX: &str = "[[V2_ELVIN_SOLO_TASK:";
const ELVIN_SOLO_TAG_SUFFIX: &str = "]]";

#[derive(Debug, Clone, serde::Deserialize, PartialEq, Eq)]
struct ElvinSoloTaskIntent {
    project_id: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    description: String,
}

fn extract_elvin_solo_task(raw: &str) -> (String, Option<ElvinSoloTaskIntent>) {
    let Some(start) = raw.find(ELVIN_SOLO_TAG_PREFIX) else {
        return (raw.trim().to_string(), None);
    };
    let after_prefix = &raw[start + ELVIN_SOLO_TAG_PREFIX.len()..];
    let Some(rel_end) = after_prefix.find(ELVIN_SOLO_TAG_SUFFIX) else {
        return (raw.trim().to_string(), None);
    };
    let json_slice = after_prefix[..rel_end].trim();
    let end = start + ELVIN_SOLO_TAG_PREFIX.len() + rel_end + ELVIN_SOLO_TAG_SUFFIX.len();
    let mut cleaned = String::with_capacity(raw.len());
    cleaned.push_str(raw[..start].trim_end());
    let tail = raw[end..].trim();
    if !tail.is_empty() {
        if !cleaned.is_empty() {
            cleaned.push('\n');
        }
        cleaned.push_str(tail);
    }
    let parsed = serde_json::from_str::<ElvinSoloTaskIntent>(json_slice)
        .ok()
        .filter(|intent| !intent.project_id.trim().is_empty());
    (cleaned.trim().to_string(), parsed)
}

#[derive(Debug, Clone, Serialize)]
pub struct ElvinAutoDispatchTaskItem {
    pub id: String,
    pub project_id: String,
    pub project_name: String,
    pub title: String,
    pub description: String,
    pub autopilot: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ElvinAutoDispatchResult {
    pub status: String,
    pub tasks: Vec<ElvinAutoDispatchTaskItem>,
    pub summary_ko: String,
    pub question_ko: Option<String>,
    pub provider_id: String,
    pub model_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PlannedAutoDispatchItem {
    project_id: String,
    project_name: String,
    title: String,
    description: String,
}

#[derive(Debug, Clone, Default)]
struct AutoDispatchParsedPlan {
    tasks: Vec<PlannedAutoDispatchItem>,
    question_ko: Option<String>,
}

#[derive(Debug, Clone, serde::Deserialize)]
struct RawAutoDispatchTask {
    #[serde(default)]
    project_id: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    description: String,
}

#[derive(Debug, Clone, serde::Deserialize)]
struct RawAutoDispatchResponse {
    #[serde(default)]
    status: String,
    #[serde(default)]
    tasks: Vec<RawAutoDispatchTask>,
    #[serde(default)]
    question_ko: Option<String>,
}

fn normalize_project_key(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace() && *c != '-' && *c != '_')
        .flat_map(|c| c.to_lowercase())
        .collect()
}

fn resolve_project_ref<'a>(
    raw_ref: &str,
    projects: &'a [ProjectRecord],
) -> Option<&'a ProjectRecord> {
    let trimmed = raw_ref.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(p) = projects
        .iter()
        .find(|p| p.id.eq_ignore_ascii_case(trimmed))
    {
        return Some(p);
    }
    if let Some(p) = projects
        .iter()
        .find(|p| p.name.eq_ignore_ascii_case(trimmed))
    {
        return Some(p);
    }
    let norm = normalize_project_key(trimmed);
    if norm.chars().count() < 2 {
        return None;
    }
    if let Some(p) = projects
        .iter()
        .find(|p| normalize_project_key(&p.name) == norm || normalize_project_key(&p.id) == norm)
    {
        return Some(p);
    }
    let partial: Vec<&ProjectRecord> = projects
        .iter()
        .filter(|p| {
            let pn = normalize_project_key(&p.name);
            pn.len() >= 2 && (pn.contains(&norm) || norm.contains(&pn))
        })
        .collect();
    if partial.len() == 1 {
        Some(partial[0])
    } else {
        None
    }
}

fn extract_json_object_slice(raw: &str) -> Option<&str> {
    let trimmed = raw.trim();
    let start = trimmed.find('{')?;
    let end = trimmed.rfind('}')?;
    if end > start {
        Some(&trimmed[start..=end])
    } else {
        None
    }
}

fn parse_auto_dispatch_plan(raw_text: &str, projects: &[ProjectRecord]) -> AutoDispatchParsedPlan {
    let Some(json_str) = extract_json_object_slice(raw_text) else {
        return AutoDispatchParsedPlan::default();
    };
    let Ok(parsed) = serde_json::from_str::<RawAutoDispatchResponse>(json_str) else {
        return AutoDispatchParsedPlan::default();
    };
    let question_ko = parsed
        .question_ko
        .map(|q| q.trim().to_string())
        .filter(|q| !q.is_empty());

    if parsed.status.trim().eq_ignore_ascii_case("clarify") {
        return AutoDispatchParsedPlan {
            tasks: Vec::new(),
            question_ko,
        };
    }

    let mut tasks = Vec::new();
    for item in parsed.tasks.into_iter().take(10) {
        let Some(proj) = resolve_project_ref(&item.project_id, projects) else {
            continue;
        };
        let title: String = item.title.trim().chars().take(80).collect();
        let description = item.description.trim().to_string();
        if title.is_empty() && description.is_empty() {
            continue;
        }
        let final_title = if title.is_empty() {
            description
                .lines()
                .next()
                .unwrap_or(&proj.name)
                .chars()
                .take(60)
                .collect()
        } else {
            title
        };
        let final_desc = if description.is_empty() {
            final_title.clone()
        } else {
            description
        };
        tasks.push(PlannedAutoDispatchItem {
            project_id: proj.id.clone(),
            project_name: proj.name.clone(),
            title: final_title,
            description: final_desc,
        });
    }

    AutoDispatchParsedPlan { tasks, question_ko }
}

fn match_projects_deterministically(text: &str, projects: &[ProjectRecord]) -> Vec<ProjectRecord> {
    let norm_text = normalize_project_key(text);
    if norm_text.is_empty() {
        return Vec::new();
    }
    let mut matched = Vec::new();
    for proj in projects {
        let norm_name = normalize_project_key(&proj.name);
        if norm_name.chars().count() < 2 {
            continue;
        }
        // Never accidentally trigger on the demo project unless explicitly typed
        if proj.name.eq_ignore_ascii_case("V2 Core Demo") && !norm_text.contains("v2coredemo") {
            continue;
        }
        if norm_text.contains(&norm_name) {
            matched.push(proj.clone());
        }
    }
    matched
}

fn fallback_auto_dispatch_plan(text: &str, projects: &[ProjectRecord]) -> AutoDispatchParsedPlan {
    let matched = match_projects_deterministically(text, projects);
    if matched.is_empty() {
        return AutoDispatchParsedPlan::default();
    }
    let title: String = text
        .lines()
        .next()
        .unwrap_or(text)
        .trim()
        .chars()
        .take(60)
        .collect();
    let tasks = matched
        .into_iter()
        .map(|proj| PlannedAutoDispatchItem {
            project_id: proj.id,
            project_name: proj.name,
            title: title.clone(),
            description: text.trim().to_string(),
        })
        .collect();
    AutoDispatchParsedPlan {
        tasks,
        question_ko: None,
    }
}

fn dispatch_elvin_solo_task_to_local_server(
    project_id: &str,
    title: &str,
    description: &str,
) -> Result<String, String> {
    let base = std::env::var("V2_LOCAL_API_URL")
        .ok()
        .map(|s| s.trim().trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "http://127.0.0.1:8787".to_string());
    let url = format!("{base}/api/v1/projects/{project_id}/tasks");
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| format!("http client error: {e}"))?;
    let mut req = client.post(&url).json(&json!({
        "title": title,
        "description": description,
        "origin": "telegram",
        "assign_to": "elvin",
        "solo": true,
        "autopilot": true,
    }));
    if let Ok(token) = std::env::var("V2_API_TOKEN") {
        if !token.trim().is_empty() {
            req = req.bearer_auth(token.trim());
        }
    }
    let resp = req
        .send()
        .map_err(|e| format!("connection failed ({base}): {e}"))?;
    let status = resp.status();
    let body: Value = resp
        .json()
        .map_err(|e| format!("invalid server response (HTTP {status}): {e}"))?;
    if !status.is_success() {
        let msg = body
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("unknown server error");
        return Err(format!("HTTP {status}: {msg}"));
    }
    Ok(body
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("queued")
        .to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{EmployeeInput, ProjectInput};

    fn seeded_ledger() -> Ledger {
        let mut ledger = Ledger::open_in_memory().expect("ledger");
        ledger
            .init_project(ProjectInput {
                project_id: Some("scout-alpha".to_string()),
                name: "Scout Alpha".to_string(),
                repository_root: ".".to_string(),
                base_branch: "main".to_string(),
                development_branch: "codex/alpha".to_string(),
                summary: "Telegram gateway test".to_string(),
                objective: "Secure Maria wall telemetry".to_string(),
                scope: vec!["v2/**".to_string()],
                prohibited_scope: vec!["main".to_string()],
                constraints: vec!["no secrets".to_string()],
                acceptance: vec!["tests pass".to_string()],
            })
            .expect("project");
        ledger
            .seed_employee(EmployeeInput {
                employee_id: "levi-dev".to_string(),
                display_name: "Levi Dev".to_string(),
                default_provider: "inferhub".to_string(),
                default_model_id: "deepseek-v4.1-flash".to_string(),
                default_reasoning_effort: "standard".to_string(),
                capabilities: vec!["rust".to_string()],
                availability: "available".to_string(),
            })
            .expect("employee");
        ledger
    }

    #[test]
    fn telegram_ingress_is_idempotent_and_requires_approval_before_send() {
        let mut ledger = seeded_ledger();
        let first = ledger
            .ingest_telegram_command(TelegramIngressInput {
                chat_id: "chat-101".to_string(),
                origin_message_id: "msg-500".to_string(),
                actor: "commander".to_string(),
                text: "/summary scout-alpha".to_string(),
            })
            .expect("first");
        assert!(!first.deduplicated);
        assert_eq!(
            first.message.reply_target_message_id.as_deref(),
            Some("msg-500")
        );
        assert_eq!(first.outbox.reply_to_message_id, "msg-500");
        assert_eq!(first.outbox.policy_state, "approval_pending");
        assert_eq!(first.outbox.status, "pending_approval");
        assert!(first.outbox.body_text.contains("Scout Alpha"));

        // Replaying the same message creates ZERO duplicate messages or outbox items
        let second = ledger
            .ingest_telegram_command(TelegramIngressInput {
                chat_id: "chat-101".to_string(),
                origin_message_id: "msg-500".to_string(),
                actor: "commander".to_string(),
                text: "/summary scout-alpha".to_string(),
            })
            .expect("second");
        assert!(second.deduplicated);
        assert_eq!(second.message.id, first.message.id);
        assert_eq!(second.outbox.id, first.outbox.id);
        assert_eq!(ledger.list_telegram_outbox(10).expect("outbox").len(), 1);

        // Sending before approval is policy-blocked
        assert!(matches!(
            ledger.record_telegram_outbox_sent(&first.outbox.id, "tg-rcpt-1"),
            Err(CoreError::PolicyBlocked(_))
        ));

        let approved = ledger
            .approve_telegram_outbox(&first.outbox.id, "elvin_gateway")
            .expect("approve");
        assert_eq!(approved.status, "approved");

        let sent = ledger
            .record_telegram_outbox_sent(&first.outbox.id, "tg-rcpt-1")
            .expect("sent");
        assert_eq!(sent.status, "sent");
        assert_eq!(sent.receipt_id.as_deref(), Some("tg-rcpt-1"));
    }

    #[test]
    fn telegram_supports_all_minimal_commands() {
        let mut ledger = seeded_ledger();
        for (idx, text) in [
            "/projects",
            "/goal scout-alpha",
            "/runs scout-alpha",
            "/logs scout-alpha",
            "/assign scout-alpha levi-dev",
            "/probe",
        ]
        .iter()
        .enumerate()
        {
            let rep = ledger
                .ingest_telegram_command(TelegramIngressInput {
                    chat_id: "chat-101".to_string(),
                    origin_message_id: format!("msg-{idx}"),
                    actor: "commander".to_string(),
                    text: (*text).to_string(),
                })
                .expect("ingest");
            assert_eq!(rep.message.status, "processed", "failed for {text}");
        }
    }

    struct MockTelegramTransport {
        updates: std::sync::Mutex<Vec<TelegramIncomingUpdate>>,
        sent: std::sync::Mutex<Vec<(String, String, String)>>,
    }

    impl MockTelegramTransport {
        fn new(updates: Vec<TelegramIncomingUpdate>) -> Self {
            Self {
                updates: std::sync::Mutex::new(updates),
                sent: std::sync::Mutex::new(Vec::new()),
            }
        }
    }

    impl TelegramTransport for MockTelegramTransport {
        fn get_updates(
            &self,
            _config: &TelegramBotConfig,
            offset: Option<i64>,
        ) -> CoreResult<Vec<TelegramIncomingUpdate>> {
            let guard = self.updates.lock().expect("lock updates");
            Ok(guard
                .iter()
                .filter(|u| offset.map(|off| u.update_id >= off).unwrap_or(true))
                .cloned()
                .collect())
        }

        fn send_message(
            &self,
            _config: &TelegramBotConfig,
            chat_id: &str,
            reply_to_message_id: &str,
            text: &str,
        ) -> CoreResult<String> {
            let mut guard = self.sent.lock().expect("lock sent");
            guard.push((
                chat_id.to_string(),
                reply_to_message_id.to_string(),
                text.to_string(),
            ));
            Ok(format!("tg-msg-{}", 900 + guard.len()))
        }
    }

    fn test_bot_config(auto_approve_actor: Option<&str>) -> TelegramBotConfig {
        TelegramBotConfig {
            bot_token: Some("123456:TEST_SECRET_TOKEN_VALUE".to_string()),
            api_base: DEFAULT_TELEGRAM_API_BASE.to_string(),
            allowed_chat_ids: vec!["777001".to_string()],
            allow_group_chats: false,
            poll_timeout_seconds: 1,
            http_timeout_seconds: 10,
            auto_approve_actor: auto_approve_actor.map(ToString::to_string),
        }
    }

    #[test]
    fn telegram_sync_enforces_approval_gate_allowlist_and_dispatches_approved() {
        let mut ledger = seeded_ledger();
        let config = test_bot_config(None);
        let transport = MockTelegramTransport::new(vec![
            TelegramIncomingUpdate {
                update_id: 10,
                chat_id: "777001".to_string(),
                chat_type: "private".to_string(),
                message_id: "501".to_string(),
                actor: "@commander".to_string(),
                text: Some("/summary scout-alpha".to_string()),
            },
            TelegramIncomingUpdate {
                update_id: 11,
                chat_id: "999999".to_string(),
                chat_type: "private".to_string(),
                message_id: "502".to_string(),
                actor: "@intruder".to_string(),
                text: Some("/projects".to_string()),
            },
            TelegramIncomingUpdate {
                update_id: 12,
                chat_id: "777001".to_string(),
                chat_type: "group".to_string(),
                message_id: "503".to_string(),
                actor: "@commander".to_string(),
                text: Some("/projects".to_string()),
            },
            TelegramIncomingUpdate {
                update_id: 13,
                chat_id: "777001".to_string(),
                chat_type: "private".to_string(),
                message_id: "504".to_string(),
                actor: "@commander".to_string(),
                text: None,
            },
        ]);

        // Cycle 1: ingests authorized private command, skips unauthorized/group/non-text,
        // and does NOT send pending_approval outbox item.
        let cycle1 = ledger
            .sync_telegram_once(&config, &transport, 10)
            .expect("cycle1");
        assert_eq!(cycle1.offset_before, None);
        assert_eq!(cycle1.offset_after, Some(13));
        assert_eq!(cycle1.ingested_new, 1);
        assert_eq!(cycle1.skipped_unauthorized, 2);
        assert_eq!(cycle1.skipped_non_text, 1);
        assert_eq!(cycle1.dispatched_sent, 0);
        assert!(transport.sent.lock().expect("sent").is_empty());

        // Approve the pending outbox item explicitly
        let outbox = ledger.list_telegram_outbox(10).expect("outbox");
        assert_eq!(outbox.len(), 1);
        assert_eq!(outbox[0].status, "pending_approval");
        ledger
            .approve_telegram_outbox(&outbox[0].id, "operator")
            .expect("approve");

        // Cycle 2: offset advances past 13 (no duplicate fetch), approved outbox IS dispatched
        let cycle2 = ledger
            .sync_telegram_once(&config, &transport, 10)
            .expect("cycle2");
        assert_eq!(cycle2.offset_before, Some(13));
        assert_eq!(cycle2.offset_after, Some(13));
        assert_eq!(cycle2.updates_fetched, 0);
        assert_eq!(cycle2.dispatched_sent, 1);
        assert!(cycle2.dispatch_errors.is_empty());

        let sent_calls = transport.sent.lock().expect("sent");
        assert_eq!(sent_calls.len(), 1);
        assert_eq!(sent_calls[0].0, "777001");
        assert_eq!(sent_calls[0].1, "501");
        assert!(sent_calls[0].2.contains("Scout Alpha"));

        let outbox_after = ledger.list_telegram_outbox(10).expect("outbox_after");
        assert_eq!(outbox_after[0].status, "sent");
        assert_eq!(outbox_after[0].receipt_id.as_deref(), Some("tg-msg-901"));
    }

    #[test]
    fn telegram_daemon_with_explicit_auto_approve_dispatches_and_redacts_token() {
        let mut ledger = seeded_ledger();
        let config = test_bot_config(Some("elvin_gateway"));
        let debug_str = format!("{config:?}");
        assert!(!debug_str.contains("TEST_SECRET_TOKEN_VALUE"));
        assert!(debug_str.contains("[REDACTED]"));

        let readiness = config.readiness();
        let readiness_json = serde_json::to_string(&readiness).expect("json");
        assert_eq!(readiness.status, "ready");
        assert!(!readiness_json.contains("TEST_SECRET_TOKEN_VALUE"));

        let transport = MockTelegramTransport::new(vec![TelegramIncomingUpdate {
            update_id: 21,
            chat_id: "777001".to_string(),
            chat_type: "private".to_string(),
            message_id: "601".to_string(),
            actor: "@commander".to_string(),
            text: Some("/projects".to_string()),
        }]);
        let reports =
            run_telegram_daemon(&mut ledger, &config, &transport, 0, 10, Some(2)).expect("daemon");
        assert_eq!(reports.len(), 2);
        assert_eq!(reports[0].ingested_new, 1);
        assert_eq!(reports[0].auto_approved, 1);
        assert_eq!(reports[0].dispatched_sent, 1);
        assert_eq!(reports[1].updates_fetched, 0);
        assert_eq!(reports[1].dispatched_sent, 0);
    }

    #[test]
    fn telegram_parses_start_and_natural_language_chat() {
        assert_eq!(TelegramCommand::parse("/start"), TelegramCommand::Start);
        assert_eq!(
            TelegramCommand::parse("안녕? 셀프배포 어때?"),
            TelegramCommand::NaturalChat("안녕? 셀프배포 어때?".to_string())
        );

        let mut ledger = seeded_ledger();
        let start_rep = ledger
            .ingest_telegram_command(TelegramIngressInput {
                chat_id: "777001".to_string(),
                origin_message_id: "701".to_string(),
                actor: "@commander".to_string(),
                text: "/start".to_string(),
            })
            .expect("start");
        assert_eq!(start_rep.message.status, "processed");
        assert!(start_rep.outbox.body_text.contains("엘빈"));

        let chat_rep = ledger
            .ingest_telegram_command(TelegramIngressInput {
                chat_id: "777001".to_string(),
                origin_message_id: "702".to_string(),
                actor: "@commander".to_string(),
                text: "안녕?".to_string(),
            })
            .expect("chat");
        assert_eq!(chat_rep.message.command_name, "chat");
        assert_eq!(chat_rep.message.status, "processed");
    }

    #[test]
    fn telegram_receipt_command_summary_and_outbox_notification_respect_approval_gate() {
        let mut ledger = seeded_ledger();
        let task = ledger
            .create_task(crate::core::TaskInput {
                project_id: "scout-alpha".into(),
                goal_version_id: None,
                origin: "pwa".into(),
                request_hash: None,
                title: "경보 문구 정리".into(),
                description: String::new(),
                policy_state: "auto_allowed".into(),
            })
            .unwrap();
        ledger
            .run_council(&task.id, crate::core::FixtureMode::Agree)
            .unwrap();
        let run = ledger
            .create_run(crate::core::RunInput {
                task_id: task.id.clone(),
                employee_id: "levi-dev".into(),
                parent_run_id: None,
                provider_override: None,
                model_override: None,
                reasoning_override: None,
            })
            .unwrap();
        let art = ledger
            .create_artifact(crate::core::ArtifactInput {
                run_id: run.id.clone(),
                fixture_payload: json!({
                    "changed_files": ["v2/src/lib.rs"],
                    "verification_checks": [
                        { "command": "cargo test --locked", "exit_code": 0, "passed": true }
                    ]
                }),
                test_command: "cargo test --locked".into(),
                test_exit_code: 0,
                test_output: "ok".into(),
            })
            .unwrap();
        ledger
            .record_check_weakenings("scout-alpha", &task.id, &run.id, &[])
            .unwrap();
        ledger
            .create_review(crate::core::ReviewInput {
                run_id: run.id.clone(),
                artifact_id: art.id,
                verdict: "pass".into(),
                reviewer: "gate-c-verifier".into(),
                checked_artifact_hash: None,
            })
            .unwrap();

        // /receipt <run_id> returns the 3-line Korean receipt.
        assert_eq!(
            TelegramCommand::parse(&format!("/receipt {}", run.id)),
            TelegramCommand::Receipt {
                run_id: run.id.clone()
            }
        );
        let rcpt = ledger
            .ingest_telegram_command(TelegramIngressInput {
                chat_id: "777001".into(),
                origin_message_id: "801".into(),
                actor: "@commander".into(),
                text: format!("/receipt {}", run.id),
            })
            .unwrap();
        assert!(rcpt.outbox.body_text.contains("① "));
        assert!(rcpt.outbox.body_text.contains("② "));
        assert!(rcpt.outbox.body_text.contains("③ "));

        // /summary and /runs also include the latest finished Run's 3-line receipt.
        let sum = ledger
            .ingest_telegram_command(TelegramIngressInput {
                chat_id: "777001".into(),
                origin_message_id: "802".into(),
                actor: "@commander".into(),
                text: "/summary scout-alpha".into(),
            })
            .unwrap();
        assert!(sum.outbox.body_text.contains("① "));
        assert!(sum.outbox.body_text.contains("③ "));

        // /scorecard and /metrics return the core-verified scorecard summary (D-039).
        assert_eq!(
            TelegramCommand::parse("/scorecard"),
            TelegramCommand::Scorecard { project_id: None }
        );
        assert_eq!(
            TelegramCommand::parse("/metrics scout-alpha"),
            TelegramCommand::Scorecard {
                project_id: Some("scout-alpha".into())
            }
        );
        let sc_msg = ledger
            .ingest_telegram_command(TelegramIngressInput {
                chat_id: "777001".into(),
                origin_message_id: "803".into(),
                actor: "@commander".into(),
                text: "/scorecard scout-alpha".into(),
            })
            .unwrap();
        assert!(sc_msg.outbox.body_text.contains("[성적표]"));
        assert!(sc_msg.outbox.body_text.contains("① 성적"));

        // /proposals returns pending human-approval rule proposals (D-040).
        assert_eq!(
            TelegramCommand::parse("/proposals"),
            TelegramCommand::Proposals { project_id: None }
        );
        let prop_msg = ledger
            .ingest_telegram_command(TelegramIngressInput {
                chat_id: "777001".into(),
                origin_message_id: "804".into(),
                actor: "@commander".into(),
                text: "/proposals".into(),
            })
            .unwrap();
        assert!(prop_msg.outbox.body_text.contains("[규칙 제안함]"));

        // Proactive run receipt notification starts pending_approval and deduplicates.
        let queued = ledger
            .enqueue_run_receipt_notifications(&run.id, &["777001".into()])
            .unwrap();
        assert_eq!(queued.len(), 1);
        assert_eq!(queued[0].status, "pending_approval");
        assert!(queued[0].body_text.contains("① "));
        let dup = ledger
            .enqueue_run_receipt_notifications(&run.id, &["777001".into()])
            .unwrap();
        assert!(dup.is_empty());

        // Without auto_approve_actor, sync_telegram_once does NOT send it.
        let transport = MockTelegramTransport::new(vec![]);
        let no_auto = test_bot_config(None);
        let rep1 = ledger.sync_telegram_once(&no_auto, &transport, 10).unwrap();
        assert_eq!(rep1.dispatched_sent, 0);

        // With explicit auto_approve_actor, sync_telegram_once approves and dispatches it.
        let with_auto = test_bot_config(Some("elvin_gateway"));
        let rep2 = ledger
            .sync_telegram_once(&with_auto, &transport, 10)
            .unwrap();
        assert!(rep2.auto_approved >= 1);
        assert!(rep2.dispatched_sent >= 1);

        // Verify Option-A structured format includes sections 1..4 and web deep link.
        let body = &queued[0].body_text;
        assert!(body.contains("1. 시킨 일"));
        assert!(body.contains("2. 진행 요약"));
        assert!(body.contains("3. 엘빈의 요청 · 컨펌할 내용"));
        assert!(body.contains("4. 추천 선택지"));
        assert!(body.contains(&format!("?job={}", task.id)));
    }

    #[test]
    fn extract_elvin_solo_task_strips_marker_and_parses_intent() {
        let plain = "안녕하세요 대표님, 현재 프로젝트 3개가 정상 대기 중입니다.";
        let (vis_plain, intent_plain) = extract_elvin_solo_task(plain);
        assert_eq!(vis_plain, plain);
        assert!(intent_plain.is_none());

        let with_tag = "알겠습니다, 대표님! 바로 로그인 버튼 색상을 고치겠습니다.\n[[V2_ELVIN_SOLO_TASK:{\"project_id\":\"v2-demo\",\"title\":\"로그인 버튼 색상 수정\",\"description\":\"버튼을 황금색으로 변경\"}]]";
        let (vis, intent) = extract_elvin_solo_task(with_tag);
        assert_eq!(
            vis,
            "알겠습니다, 대표님! 바로 로그인 버튼 색상을 고치겠습니다."
        );
        let intent = intent.expect("parsed solo intent");
        assert_eq!(intent.project_id, "v2-demo");
        assert_eq!(intent.title, "로그인 버튼 색상 수정");
        assert_eq!(intent.description, "버튼을 황금색으로 변경");
    }

    fn sample_projects_for_auto_dispatch() -> Vec<ProjectRecord> {
        vec![
            ProjectRecord {
                id: "proj-demo".to_string(),
                name: "V2 Core Demo".to_string(),
                repository_root: "C:/workspace/demo".to_string(),
                base_branch: "main".to_string(),
                development_branch: "main".to_string(),
                summary: "demo".to_string(),
                active_goal_version_id: None,
                created_at: "1".to_string(),
                archived_at: None,
            },
            ProjectRecord {
                id: "proj-haebisil".to_string(),
                name: "해비실".to_string(),
                repository_root: "C:/workspace/haebisil".to_string(),
                base_branch: "main".to_string(),
                development_branch: "main".to_string(),
                summary: "해비실 서비스".to_string(),
                active_goal_version_id: None,
                created_at: "2".to_string(),
                archived_at: None,
            },
            ProjectRecord {
                id: "proj-gukbisil".to_string(),
                name: "국비실".to_string(),
                repository_root: "C:/workspace/gukbisil".to_string(),
                base_branch: "main".to_string(),
                development_branch: "main".to_string(),
                summary: "국비실 서비스".to_string(),
                active_goal_version_id: None,
                created_at: "3".to_string(),
                archived_at: None,
            },
        ]
    }

    #[test]
    fn auto_dispatch_parser_splits_multiple_projects_and_validates_ids() {
        let projects = sample_projects_for_auto_dispatch();
        let llm_json = r#"```json
        {
          "status": "dispatch",
          "tasks": [
            {"project_id": "proj-haebisil", "title": "해비실 로그인 버그 수정", "description": "로그인 세션 유지 오류 수정"},
            {"project_id": "국비실", "title": "국비실 메인 디자인 개편", "description": "메인 화면 AI 티 제거 및 리디자인"},
            {"project_id": "nonexistent-proj", "title": "무시돼야 함", "description": "유효하지 않은 프로젝트"}
          ]
        }
        ```"#;
        let plan = parse_auto_dispatch_plan(llm_json, &projects);
        assert_eq!(plan.tasks.len(), 2);
        assert_eq!(plan.tasks[0].project_id, "proj-haebisil");
        assert_eq!(plan.tasks[0].project_name, "해비실");
        assert_eq!(plan.tasks[1].project_id, "proj-gukbisil");
        assert_eq!(plan.tasks[1].project_name, "국비실");
    }

    #[test]
    fn auto_dispatch_parser_requests_clarification_when_ambiguous_never_guesses_demo() {
        let projects = sample_projects_for_auto_dispatch();
        let llm_clarify = r#"{"status":"clarify","tasks":[],"question_ko":"해비실과 국비실 중 어느 프로젝트인지 알려 주세요."}"#;
        let plan = parse_auto_dispatch_plan(llm_clarify, &projects);
        assert!(plan.tasks.is_empty());
        assert!(plan
            .question_ko
            .as_deref()
            .unwrap_or("")
            .contains("어느 프로젝트"));

        let det = match_projects_deterministically("버튼 색깔 좀 예쁘게 바꿔줘", &projects);
        assert!(det.is_empty());
    }

    #[test]
    fn deterministic_project_matcher_finds_multiple_projects_and_ignores_unrelated_text() {
        let projects = sample_projects_for_auto_dispatch();
        let matched = match_projects_deterministically(
            "해비실은 로그인 고치고 국비실은 디자인 바꿔줘",
            &projects,
        );
        let ids: Vec<&str> = matched.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, vec!["proj-haebisil", "proj-gukbisil"]);
    }
}
