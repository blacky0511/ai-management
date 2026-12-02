//! Autopilot: the chain that runs by itself after the CEO hands Elvin a task (D-032).
//!
//! received task -> live council (Elvin and Levi independently, Hange only when they disagree,
//! Elvin's final decision) -> when the decision lets the work go ahead, Elvin hands it to the
//! project's assigned employee -> that employee's coding worker runs in an isolated worktree.
//!
//! Every gate that already exists still applies: the worker only starts on a task the council
//! left `ready`, its result is verified and kept on a work branch, and merging into the base
//! branch stays a human approval (`merge_queue`). Autopilot only removes the manual button
//! presses between those steps.
//!
//! Jobs run one at a time on a single background thread, so two tasks never spend the
//! subscription limits at once and never race on the same repository. Each stage is written to
//! the task's event stream (`autopilot_*`) so the UI and people can see where a task is and why
//! it stopped. A job left unfinished when the server stopped is marked `autopilot_stopped` at
//! the next start instead of being run again on its own.

use crate::core::{append_event, EmployeeRecord, Ledger};
use crate::council::{run_dynamic_live_council, CouncilDecision};
use crate::errors::{CoreError, CoreResult};
use crate::isolation::ProjectAssignmentRecord;
use crate::providers::resolve_provider_with_effort;
use crate::worker::{execute_single_worker_run, ProviderWorkerExecutor, WorkerRunRequest};
use rusqlite::params;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{mpsc, Mutex, OnceLock};

pub const ACTOR: &str = "v2-autopilot";

pub const EVENT_QUEUED: &str = "autopilot_queued";
pub const EVENT_COUNCIL_STARTED: &str = "autopilot_council_started";
pub const EVENT_COUNCIL_FINISHED: &str = "autopilot_council_finished";
pub const EVENT_DISPATCHED: &str = "autopilot_dispatched";
pub const EVENT_FINISHED: &str = "autopilot_finished";
pub const EVENT_STOPPED: &str = "autopilot_stopped";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutopilotJob {
    pub task_id: String,
    /// The CEO named an employee directly. `None` means Elvin hands it to the project's
    /// assigned employee.
    pub assign_to: Option<String>,
}

/// Where the runner is, for the screen. Kept in memory only; the ledger events are the record.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct AutopilotStatus {
    pub enabled: bool,
    pub current: Option<CurrentJob>,
    pub queued: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct CurrentJob {
    pub task_id: String,
    /// `council` or `work`.
    pub stage: String,
    pub employee_id: Option<String>,
}

/// Outcome of the council step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CouncilStep {
    pub session_id: Option<String>,
    /// `proceed`, `revise`, `ask_user`, `block`, or empty when no final decision was written.
    pub decision: String,
    /// The task is `ready` for a worker.
    pub proceed: bool,
    pub reason: Option<String>,
}

/// Outcome of the worker step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkStep {
    pub run_id: String,
    pub final_state: String,
    pub failure_reason: Option<String>,
    pub preserved_commit: Option<String>,
}

/// The two model-calling steps, separated so tests can run the chain without real models.
pub trait AutopilotSteps {
    fn council(&self, ledger: &mut Ledger, task_id: &str) -> CoreResult<CouncilStep>;
    fn work(
        &self,
        ledger: &mut Ledger,
        task_id: &str,
        employee: &EmployeeRecord,
        assignment: Option<&ProjectAssignmentRecord>,
    ) -> CoreResult<WorkStep>;
}

/// Real steps: the live three-person council and the employee's own CLI worker.
pub struct LiveSteps;

impl AutopilotSteps for LiveSteps {
    fn council(&self, ledger: &mut Ledger, task_id: &str) -> CoreResult<CouncilStep> {
        let (elvin, levi, hange) = crate::server::resolve_council_providers_from_ledger(ledger)?;
        let report = run_dynamic_live_council(
            ledger,
            task_id,
            elvin.as_ref(),
            levi.as_ref(),
            hange.as_ref(),
        )?;
        let decision = report
            .final_decision
            .as_ref()
            .map(|fd| decision_label(&fd.decision))
            .unwrap_or_default();
        let ready = ledger
            .get_task(task_id)?
            .map(|t| t.state == "ready")
            .unwrap_or(false);
        let reason = if ready {
            None
        } else {
            Some(match (&report.blocked_reason, &report.blocked_actor) {
                (Some(why), Some(who)) => format!("{who}: {why}"),
                (Some(why), None) => why.clone(),
                _ if !decision.is_empty() => format!("Elvin's final decision is {decision}"),
                _ => format!("council ended with status {}", report.status),
            })
        };
        Ok(CouncilStep {
            session_id: Some(report.session_id),
            decision,
            proceed: ready,
            reason,
        })
    }

    fn work(
        &self,
        ledger: &mut Ledger,
        task_id: &str,
        employee: &EmployeeRecord,
        assignment: Option<&ProjectAssignmentRecord>,
    ) -> CoreResult<WorkStep> {
        let (provider_id, model_id, effort) = worker_route(employee, assignment);
        let adapter = resolve_provider_with_effort(&provider_id, &model_id, Some(&effort))
            .map_err(CoreError::InvalidState)?;
        if !adapter.capability().supports_tools {
            return Err(CoreError::InvalidState(format!(
                "{} uses {provider_id}/{model_id}, a text-only AI that cannot edit files; give this project to an employee on Claude, Gemini or Codex",
                employee.id
            )));
        }
        let mut req = WorkerRunRequest::for_task(task_id);
        req.employee_id = Some(employee.id.clone());
        req.provider_override = Some(provider_id);
        req.model_override = Some(model_id);
        req.reasoning_override = Some(effort);
        req.run_cargo_checks = true;
        req.cleanup_worktree = true;
        req.enqueue_merge_queue = true;
        // An empty instruction is filled in from the task, the goal and the council decision.
        let executor = ProviderWorkerExecutor::new(adapter.as_ref(), String::new());
        let report = execute_single_worker_run(ledger, &req, &executor)?;
        Ok(WorkStep {
            run_id: report.run.id,
            final_state: report.final_state,
            failure_reason: report.failure_reason,
            preserved_commit: report.preserved_commit,
        })
    }
}

/// Provider, model and effort for the worker: the assignment's overrides first, then the
/// employee's defaults.
fn worker_route(
    employee: &EmployeeRecord,
    assignment: Option<&ProjectAssignmentRecord>,
) -> (String, String, String) {
    let pick = |over: Option<&String>, default: &str| {
        over.filter(|s| !s.trim().is_empty())
            .cloned()
            .unwrap_or_else(|| default.to_string())
    };
    (
        pick(
            assignment.and_then(|a| a.provider_override.as_ref()),
            &employee.default_provider,
        ),
        pick(
            assignment.and_then(|a| a.model_override.as_ref()),
            &employee.default_model_id,
        ),
        pick(
            assignment.and_then(|a| a.reasoning_override.as_ref()),
            &employee.default_reasoning_effort,
        ),
    )
}

fn decision_label(decision: &CouncilDecision) -> String {
    match decision {
        CouncilDecision::Proceed => "proceed",
        CouncilDecision::Revise => "revise",
        CouncilDecision::AskUser => "ask_user",
        CouncilDecision::Block => "block",
    }
    .to_string()
}

/// Records one autopilot event on the task's stream.
pub fn record(
    ledger: &mut Ledger,
    task_id: &str,
    project_id: &str,
    run_id: Option<&str>,
    event_type: &str,
    payload: Value,
) -> CoreResult<()> {
    let tx = ledger.immediate_transaction()?;
    append_event(
        &tx,
        "task",
        task_id,
        Some(task_id),
        run_id,
        event_type,
        ACTOR,
        json!({ "project_id": project_id, "detail": payload }),
    )?;
    tx.commit()?;
    Ok(())
}

fn stop(
    ledger: &mut Ledger,
    task_id: &str,
    project_id: &str,
    stage: &str,
    reason: String,
) -> CoreResult<&'static str> {
    record(
        ledger,
        task_id,
        project_id,
        None,
        EVENT_STOPPED,
        json!({ "stage": stage, "reason": reason }),
    )?;
    Ok(EVENT_STOPPED)
}

/// Runs one job to its end and records every stage. Returns the last event type written.
/// Errors from a step become `autopilot_stopped` with the reason; this only fails when the
/// ledger itself cannot be read or written.
pub fn run_job(
    ledger: &mut Ledger,
    job: &AutopilotJob,
    steps: &dyn AutopilotSteps,
    on_stage: &dyn Fn(&str, Option<&str>),
) -> CoreResult<&'static str> {
    let task = ledger
        .get_task(&job.task_id)?
        .ok_or_else(|| CoreError::NotFound(format!("task {}", job.task_id)))?;
    let task_id = task.id.as_str();
    let project_id = task.project_id.as_str();

    if task.policy_state != "auto_allowed" {
        return stop(
            ledger,
            task_id,
            project_id,
            "policy",
            format!(
                "the task's policy is {}, so it waits for a person",
                task.policy_state
            ),
        );
    }

    // 1. Council. A task the council already left ready (sent again after a stop) goes on.
    if task.state != "ready" {
        on_stage("council", None);
        record(
            ledger,
            task_id,
            project_id,
            None,
            EVENT_COUNCIL_STARTED,
            json!({}),
        )?;
        let step = match steps.council(ledger, task_id) {
            Ok(step) => step,
            Err(err) => return stop(ledger, task_id, project_id, "council", err.to_string()),
        };
        record(
            ledger,
            task_id,
            project_id,
            None,
            EVENT_COUNCIL_FINISHED,
            json!({
                "session_id": step.session_id,
                "decision": step.decision,
                "proceed": step.proceed
            }),
        )?;
        if !step.proceed {
            let reason = step
                .reason
                .unwrap_or_else(|| "the council did not let the work go ahead".to_string());
            return stop(ledger, task_id, project_id, "council", reason);
        }
    }

    // 2. Elvin hands it to an employee.
    let assignment = ledger.get_active_assignment(project_id, Some(task_id))?;
    let employee_id = match (&job.assign_to, &assignment) {
        (Some(direct), _) => direct.clone(),
        (None, Some(a)) => a.employee_id.clone(),
        (None, None) => {
            return stop(
                ledger,
                task_id,
                project_id,
                "dispatch",
                "this project has no assigned employee; assign one in the roster first".to_string(),
            )
        }
    };
    let Some(employee) = ledger.get_employee(&employee_id)? else {
        return stop(
            ledger,
            task_id,
            project_id,
            "dispatch",
            format!("employee {employee_id} is not in the roster"),
        );
    };
    // An override on the project's assignment belongs to its own employee only.
    let route_assignment = assignment.as_ref().filter(|a| a.employee_id == employee.id);
    let (provider_id, model_id, _) = worker_route(&employee, route_assignment);
    record(
        ledger,
        task_id,
        project_id,
        None,
        EVENT_DISPATCHED,
        json!({
            "employee_id": employee.id,
            "direct": job.assign_to.is_some(),
            "provider": provider_id,
            "model": model_id
        }),
    )?;

    // 3. The employee works.
    on_stage("work", Some(&employee.id));
    match steps.work(ledger, task_id, &employee, route_assignment) {
        Ok(work) => {
            // Link the Run column only to a Run the ledger holds (the column is a foreign key).
            let run_link = ledger.get_run(&work.run_id)?.map(|r| r.id);
            record(
                ledger,
                task_id,
                project_id,
                run_link.as_deref(),
                EVENT_FINISHED,
                json!({
                    "employee_id": employee.id,
                    "run_id": work.run_id,
                    "final_state": work.final_state,
                    "failure_reason": work.failure_reason,
                    "preserved_commit": work.preserved_commit
                }),
            )?;
            Ok(EVENT_FINISHED)
        }
        Err(err) => stop(ledger, task_id, project_id, "work", err.to_string()),
    }
}

/// Tasks whose last autopilot event says they were still moving: the server stopped mid-job.
pub fn unfinished_tasks(ledger: &Ledger) -> CoreResult<Vec<(String, String)>> {
    let mut statement = ledger.conn().prepare(
        "SELECT e.task_id, t.project_id, e.event_type FROM events e
         INNER JOIN tasks t ON t.id = e.task_id
         WHERE e.event_type LIKE 'autopilot_%'
         ORDER BY e.created_at, e.event_id",
    )?;
    let rows = statement.query_map(params![], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
        ))
    })?;
    let mut last: Vec<(String, String, String)> = Vec::new();
    for row in rows {
        let (task_id, project_id, event_type) = row?;
        if let Some(entry) = last.iter_mut().find(|(t, _, _)| *t == task_id) {
            entry.2 = event_type;
        } else {
            last.push((task_id, project_id, event_type));
        }
    }
    Ok(last
        .into_iter()
        .filter(|(_, _, ev)| ev != EVENT_FINISHED && ev != EVENT_STOPPED)
        .map(|(t, p, _)| (t, p))
        .collect())
}

// ---- background runner ---------------------------------------------------------------

type RunnerStatus = (Option<CurrentJob>, VecDeque<String>);

struct Runner {
    sender: Mutex<mpsc::Sender<AutopilotJob>>,
    status: Mutex<RunnerStatus>,
}

static RUNNER: OnceLock<Runner> = OnceLock::new();

fn switch_is_on(raw: &str) -> bool {
    !matches!(
        raw.trim().to_ascii_lowercase().as_str(),
        "0" | "false" | "off" | "no"
    )
}

/// Whether `serve` should start the runner: on unless `V2_AUTOPILOT` is 0/false/off/no.
pub fn enabled_from_env() -> bool {
    std::env::var("V2_AUTOPILOT")
        .map(|v| switch_is_on(&v))
        .unwrap_or(true)
}

/// Starts the single background runner for this process. Unfinished jobs from a previous run
/// are marked stopped (not run again). Calling it twice keeps the first runner.
pub fn start(db_path: PathBuf) -> CoreResult<()> {
    if RUNNER.get().is_some() {
        return Ok(());
    }
    let mut ledger = Ledger::open(&db_path)?;
    for (task_id, project_id) in unfinished_tasks(&ledger)? {
        stop(
            &mut ledger,
            &task_id,
            &project_id,
            "restart",
            "the server stopped while this task was in progress; send it to Elvin again to restart it"
                .to_string(),
        )?;
    }
    drop(ledger);

    let (sender, receiver) = mpsc::channel::<AutopilotJob>();
    let runner = Runner {
        sender: Mutex::new(sender),
        status: Mutex::new((None, VecDeque::new())),
    };
    if RUNNER.set(runner).is_err() {
        return Ok(());
    }
    std::thread::Builder::new()
        .name("v2-autopilot".to_string())
        .spawn(move || {
            for job in receiver {
                set_current(&job.task_id, "council", None);
                let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let mut ledger = Ledger::open(&db_path)?;
                    let result = run_job(&mut ledger, &job, &LiveSteps, &|stage, emp| {
                        set_current(&job.task_id, stage, emp)
                    });
                    if let Err(err) = &result {
                        stop_by_task(&mut ledger, &job.task_id, "ledger", err.to_string());
                    }
                    result
                }));
                if outcome.is_err() {
                    if let Ok(mut ledger) = Ledger::open(&db_path) {
                        stop_by_task(
                            &mut ledger,
                            &job.task_id,
                            "crash",
                            "autopilot stopped unexpectedly on this task".to_string(),
                        );
                    }
                }
                clear_current();
            }
        })?;
    Ok(())
}

/// Best-effort stop record when only the task id is at hand.
fn stop_by_task(ledger: &mut Ledger, task_id: &str, stage: &str, reason: String) {
    if let Ok(Some(task)) = ledger.get_task(task_id) {
        let _ = stop(ledger, task_id, &task.project_id, stage, reason);
    }
}

/// Queues a job when the runner is running. Records `autopilot_queued` first so a restart
/// can tell the job was accepted. Returns false (and records nothing) when autopilot is off.
pub fn enqueue(ledger: &mut Ledger, job: AutopilotJob) -> CoreResult<bool> {
    let Some(runner) = RUNNER.get() else {
        return Ok(false);
    };
    let task = ledger
        .get_task(&job.task_id)?
        .ok_or_else(|| CoreError::NotFound(format!("task {}", job.task_id)))?;
    record(
        ledger,
        &task.id,
        &task.project_id,
        None,
        EVENT_QUEUED,
        json!({ "assign_to": job.assign_to }),
    )?;
    if let Ok(mut status) = runner.status.lock() {
        status.1.push_back(job.task_id.clone());
    }
    let sent = runner
        .sender
        .lock()
        .map(|s| s.send(job.clone()).is_ok())
        .unwrap_or(false);
    if !sent {
        if let Ok(mut status) = runner.status.lock() {
            status.1.retain(|t| *t != job.task_id);
        }
        stop(
            ledger,
            &task.id,
            &task.project_id,
            "queue",
            "the autopilot runner is not accepting work".to_string(),
        )?;
    }
    Ok(sent)
}

pub fn status() -> AutopilotStatus {
    match RUNNER.get() {
        None => AutopilotStatus {
            enabled: false,
            current: None,
            queued: Vec::new(),
        },
        Some(runner) => {
            let (current, queued) = runner
                .status
                .lock()
                .map(|s| (s.0.clone(), s.1.iter().cloned().collect()))
                .unwrap_or_default();
            AutopilotStatus {
                enabled: true,
                current,
                queued,
            }
        }
    }
}

fn set_current(task_id: &str, stage: &str, employee_id: Option<&str>) {
    if let Some(runner) = RUNNER.get() {
        if let Ok(mut status) = runner.status.lock() {
            status.1.retain(|t| t != task_id);
            status.0 = Some(CurrentJob {
                task_id: task_id.to_string(),
                stage: stage.to_string(),
                employee_id: employee_id.map(str::to_string),
            });
        }
    }
}

fn clear_current() {
    if let Some(runner) = RUNNER.get() {
        if let Ok(mut status) = runner.status.lock() {
            status.0 = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{EmployeeInput, FixtureMode, ProjectInput, TaskInput};
    use crate::isolation::ProjectAssignmentInput;
    use std::cell::RefCell;
    use tempfile::tempdir;

    /// Fixture council (no models) and a worker that only reports who it was given.
    struct FakeSteps {
        mode: FixtureMode,
        worked: RefCell<Vec<(String, String)>>,
        work_error: Option<String>,
    }

    impl FakeSteps {
        fn new(mode: FixtureMode) -> Self {
            Self {
                mode,
                worked: RefCell::new(Vec::new()),
                work_error: None,
            }
        }
    }

    impl AutopilotSteps for FakeSteps {
        fn council(&self, ledger: &mut Ledger, task_id: &str) -> CoreResult<CouncilStep> {
            let session = ledger.run_council(task_id, self.mode)?;
            let ready = ledger
                .get_task(task_id)?
                .map(|t| t.state == "ready")
                .unwrap_or(false);
            Ok(CouncilStep {
                session_id: Some(session.id),
                decision: if ready { "proceed" } else { "ask_user" }.to_string(),
                proceed: ready,
                reason: (!ready).then(|| "fixture council did not resolve".to_string()),
            })
        }

        fn work(
            &self,
            _ledger: &mut Ledger,
            task_id: &str,
            employee: &EmployeeRecord,
            assignment: Option<&ProjectAssignmentRecord>,
        ) -> CoreResult<WorkStep> {
            if let Some(err) = &self.work_error {
                return Err(CoreError::InvalidState(err.clone()));
            }
            let (provider, _, _) = worker_route(employee, assignment);
            self.worked
                .borrow_mut()
                .push((employee.id.clone(), provider));
            Ok(WorkStep {
                run_id: format!("run-for-{task_id}"),
                final_state: "ready_for_human_merge".to_string(),
                failure_reason: None,
                preserved_commit: Some("abc123".to_string()),
            })
        }
    }

    fn setup() -> (tempfile::TempDir, Ledger, String) {
        let dir = tempdir().expect("dir");
        let mut ledger = Ledger::open(dir.path().join("ledger.sqlite3")).expect("ledger");
        ledger
            .init_project(ProjectInput {
                project_id: Some("proj".to_string()),
                name: "Project".to_string(),
                repository_root: ".".to_string(),
                base_branch: "main".to_string(),
                development_branch: "dev".to_string(),
                summary: String::new(),
                objective: "Keep it working".to_string(),
                scope: vec!["src".to_string()],
                prohibited_scope: Vec::new(),
                constraints: Vec::new(),
                acceptance: vec!["tests pass".to_string()],
            })
            .expect("project");
        for (id, provider) in [("jean", "claude-cli"), ("sasha", "gemini-cli")] {
            ledger
                .seed_employee(EmployeeInput {
                    employee_id: id.to_string(),
                    display_name: id.to_string(),
                    default_provider: provider.to_string(),
                    default_model_id: "model".to_string(),
                    default_reasoning_effort: "medium".to_string(),
                    capabilities: Vec::new(),
                    availability: "available".to_string(),
                })
                .expect("employee");
        }
        let task = new_task(&mut ledger, "Fix the thing", "auto_allowed");
        (dir, ledger, task)
    }

    fn new_task(ledger: &mut Ledger, title: &str, policy: &str) -> String {
        ledger
            .create_task(TaskInput {
                project_id: "proj".to_string(),
                goal_version_id: None,
                origin: "pwa".to_string(),
                request_hash: None,
                title: title.to_string(),
                description: "details".to_string(),
                policy_state: policy.to_string(),
            })
            .expect("task")
            .id
    }

    fn assign(ledger: &mut Ledger, employee: &str, provider_override: Option<&str>) {
        ledger
            .create_project_assignment(ProjectAssignmentInput {
                project_id: "proj".to_string(),
                task_id: None,
                employee_id: employee.to_string(),
                reviewer: "levi".to_string(),
                scope: Vec::new(),
                provider_override: provider_override.map(str::to_string),
                model_override: None,
                reasoning_override: None,
            })
            .expect("assignment");
    }

    fn events(ledger: &Ledger, task_id: &str) -> Vec<(String, Value)> {
        ledger
            .list_events(Some(task_id), 500)
            .expect("events")
            .into_iter()
            .filter(|e| e.event_type.starts_with("autopilot_"))
            .map(|e| {
                let payload: Value = serde_json::from_str(&e.payload_json).expect("payload");
                (e.event_type, payload["detail"].clone())
            })
            .collect()
    }

    fn last_detail(ledger: &Ledger, task_id: &str) -> Value {
        events(ledger, task_id).pop().expect("event").1
    }

    fn job(task_id: &str, assign_to: Option<&str>) -> AutopilotJob {
        AutopilotJob {
            task_id: task_id.to_string(),
            assign_to: assign_to.map(str::to_string),
        }
    }

    #[test]
    fn agreed_council_hands_the_task_to_the_project_employee() {
        let (_dir, mut ledger, task_id) = setup();
        assign(&mut ledger, "jean", None);
        let steps = FakeSteps::new(FixtureMode::Agree);
        let stages = RefCell::new(Vec::new());
        let last = run_job(&mut ledger, &job(&task_id, None), &steps, &|s, e| {
            stages
                .borrow_mut()
                .push((s.to_string(), e.map(str::to_string)))
        })
        .expect("job");
        assert_eq!(last, EVENT_FINISHED);
        assert_eq!(
            *steps.worked.borrow(),
            vec![("jean".to_string(), "claude-cli".to_string())]
        );
        assert_eq!(
            *stages.borrow(),
            vec![
                ("council".to_string(), None),
                ("work".to_string(), Some("jean".to_string()))
            ]
        );
        let kinds: Vec<String> = events(&ledger, &task_id).into_iter().map(|e| e.0).collect();
        assert_eq!(
            kinds,
            vec![
                EVENT_COUNCIL_STARTED,
                EVENT_COUNCIL_FINISHED,
                EVENT_DISPATCHED,
                EVENT_FINISHED
            ]
        );
        let finished = last_detail(&ledger, &task_id);
        assert_eq!(finished["final_state"], "ready_for_human_merge");
        assert_eq!(finished["employee_id"], "jean");
    }

    #[test]
    fn disagreement_resolved_by_hange_still_dispatches() {
        let (_dir, mut ledger, task_id) = setup();
        assign(&mut ledger, "jean", None);
        let steps = FakeSteps::new(FixtureMode::Disagree);
        let last = run_job(&mut ledger, &job(&task_id, None), &steps, &|_, _| {}).expect("job");
        assert_eq!(last, EVENT_FINISHED);
        assert_eq!(steps.worked.borrow().len(), 1);
    }

    #[test]
    fn unresolved_council_stops_before_any_worker() {
        let (_dir, mut ledger, task_id) = setup();
        assign(&mut ledger, "jean", None);
        let steps = FakeSteps::new(FixtureMode::Unresolved);
        let last = run_job(&mut ledger, &job(&task_id, None), &steps, &|_, _| {}).expect("job");
        assert_eq!(last, EVENT_STOPPED);
        assert!(steps.worked.borrow().is_empty());
        assert_eq!(last_detail(&ledger, &task_id)["stage"], "council");
    }

    #[test]
    fn no_assigned_employee_stops_with_a_reason() {
        let (_dir, mut ledger, task_id) = setup();
        let steps = FakeSteps::new(FixtureMode::Agree);
        let last = run_job(&mut ledger, &job(&task_id, None), &steps, &|_, _| {}).expect("job");
        assert_eq!(last, EVENT_STOPPED);
        assert!(steps.worked.borrow().is_empty());
        let stopped = last_detail(&ledger, &task_id);
        assert_eq!(stopped["stage"], "dispatch");
        assert!(stopped["reason"]
            .as_str()
            .unwrap()
            .contains("no assigned employee"));
    }

    #[test]
    fn the_owners_assignment_override_routes_the_worker() {
        let (_dir, mut ledger, task_id) = setup();
        assign(&mut ledger, "jean", Some("gemini-cli"));
        let steps = FakeSteps::new(FixtureMode::Agree);
        run_job(&mut ledger, &job(&task_id, None), &steps, &|_, _| {}).expect("job");
        assert_eq!(
            *steps.worked.borrow(),
            vec![("jean".to_string(), "gemini-cli".to_string())]
        );
    }

    #[test]
    fn a_directly_named_employee_takes_the_task_without_the_owners_overrides() {
        let (_dir, mut ledger, task_id) = setup();
        assign(&mut ledger, "jean", Some("openai-codex"));
        let steps = FakeSteps::new(FixtureMode::Agree);
        run_job(
            &mut ledger,
            &job(&task_id, Some("sasha")),
            &steps,
            &|_, _| {},
        )
        .expect("job");
        assert_eq!(
            *steps.worked.borrow(),
            vec![("sasha".to_string(), "gemini-cli".to_string())]
        );
        let dispatched = events(&ledger, &task_id)
            .into_iter()
            .find(|e| e.0 == EVENT_DISPATCHED)
            .expect("dispatched")
            .1;
        assert_eq!(dispatched["direct"], true);
        assert_eq!(dispatched["employee_id"], "sasha");
    }

    #[test]
    fn worker_error_and_unknown_employee_become_stops() {
        let (_dir, mut ledger, task_id) = setup();
        assign(&mut ledger, "jean", None);
        let mut steps = FakeSteps::new(FixtureMode::Agree);
        steps.work_error = Some("text-only".to_string());
        assert_eq!(
            run_job(&mut ledger, &job(&task_id, None), &steps, &|_, _| {}).expect("job"),
            EVENT_STOPPED
        );
        assert_eq!(last_detail(&ledger, &task_id)["stage"], "work");

        // Sent again: the council already left it ready, so it is not held a second time.
        let steps = FakeSteps::new(FixtureMode::Agree);
        assert_eq!(
            run_job(
                &mut ledger,
                &job(&task_id, Some("nobody")),
                &steps,
                &|_, _| {}
            )
            .expect("job"),
            EVENT_STOPPED
        );
        let kinds: Vec<String> = events(&ledger, &task_id).into_iter().map(|e| e.0).collect();
        assert_eq!(
            kinds
                .iter()
                .filter(|k| k.as_str() == EVENT_COUNCIL_STARTED)
                .count(),
            1
        );
        assert_eq!(last_detail(&ledger, &task_id)["stage"], "dispatch");
    }

    #[test]
    fn a_task_that_waits_for_approval_is_not_run() {
        let (_dir, mut ledger, _) = setup();
        let task_id = new_task(&mut ledger, "Needs approval", "approval_pending");
        let steps = FakeSteps::new(FixtureMode::Agree);
        assert_eq!(
            run_job(&mut ledger, &job(&task_id, None), &steps, &|_, _| {}).expect("job"),
            EVENT_STOPPED
        );
        assert!(steps.worked.borrow().is_empty());
        assert!(ledger
            .get_latest_council_session_for_task(&task_id)
            .expect("session")
            .is_none());
    }

    #[test]
    fn unfinished_jobs_are_found_after_a_restart() {
        let (_dir, mut ledger, task_id) = setup();
        record(&mut ledger, &task_id, "proj", None, EVENT_QUEUED, json!({})).expect("q");
        record(
            &mut ledger,
            &task_id,
            "proj",
            None,
            EVENT_COUNCIL_STARTED,
            json!({}),
        )
        .expect("c");
        assert_eq!(
            unfinished_tasks(&ledger).expect("unfinished"),
            vec![(task_id.clone(), "proj".to_string())]
        );
        record(
            &mut ledger,
            &task_id,
            "proj",
            None,
            EVENT_STOPPED,
            json!({}),
        )
        .expect("s");
        assert!(unfinished_tasks(&ledger).expect("unfinished").is_empty());
    }

    #[test]
    fn switch_defaults_on_and_turns_off_by_word() {
        assert!(switch_is_on("1"));
        assert!(switch_is_on("yes"));
        assert!(!switch_is_on("off"));
        assert!(!switch_is_on(" 0 "));
        assert!(!switch_is_on("FALSE"));
    }
}
