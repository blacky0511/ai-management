use crate::channels::{
    run_telegram_daemon, ReqwestTelegramTransport, TelegramBotConfig, TelegramIngressInput,
};
use crate::core::{
    normalize_issue_key, ArtifactInput, EmployeeInput, FixtureMode, GoalChangeKind,
    GoalRevisionInput, InterventionInput, Ledger, ProjectInput, ReviewInput, RunInput, TaskInput,
};
use crate::council::run_live_council_dry_run;
use crate::errors::{CoreError, CoreResult};
use crate::isolation::{HandoverAcceptInput, HandoverCreateInput, ProjectAssignmentInput};
use crate::memory::{AutoMemoryInput, ExplicitMemoryInput, MemoryReviseInput};
use crate::probe::{run_all, run_selected, strict_exit_code, ProbeSelection};
use crate::providers::{
    cli_agents::{ClaudeCliAdapter, GeminiCliAdapter},
    codex::CodexExecAdapter,
    fixture::FixtureProvider,
    inferhub::InferHubAdapter,
    provider_catalog, resolve_provider_with_effort, ModelProvider,
};
use crate::review::{
    build_review_evidence, load_review_subject, run_independent_review, LiveReviewers,
};
use crate::server::{run_server, ServerConfig};
use crate::worker::{
    execute_single_worker_run, ProviderContractTestWorker, ProviderWorkerExecutor, WorkerRunRequest,
};
use clap::{Args, Parser, Subcommand, ValueEnum};
use serde_json::json;
use std::path::PathBuf;

#[derive(Debug, Parser)]
#[command(name = "v2-core", version, about = "Rust-first V2 Core MVP")]
pub struct Cli {
    #[arg(long, global = true, default_value = "v2-core.sqlite3")]
    pub db_path: PathBuf,
    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    Project {
        #[command(subcommand)]
        command: ProjectCommand,
    },
    Goal {
        #[command(subcommand)]
        command: GoalCommand,
    },
    Task {
        #[command(subcommand)]
        command: TaskCommand,
    },
    Council {
        #[command(subcommand)]
        command: CouncilCommand,
    },
    Run {
        #[command(subcommand)]
        command: RunCommand,
    },
    Employee {
        #[command(subcommand)]
        command: EmployeeCommand,
    },
    Worker {
        #[command(subcommand)]
        command: WorkerCommand,
    },
    Assign {
        #[command(subcommand)]
        command: AssignCommand,
    },
    Handover {
        #[command(subcommand)]
        command: HandoverCommand,
    },
    Merge {
        #[command(subcommand)]
        command: MergeCommand,
    },
    Telegram {
        #[command(subcommand)]
        command: TelegramCommand,
    },
    Memory {
        #[command(subcommand)]
        command: MemoryCommand,
    },
    Recovery {
        #[command(subcommand)]
        command: RecoveryCommand,
    },
    Artifact {
        #[command(subcommand)]
        command: ArtifactCommand,
    },
    Review {
        #[command(subcommand)]
        command: ReviewCommand,
    },
    Events {
        #[command(subcommand)]
        command: EventsCommand,
    },
    /// Rejection reasons, human interventions and defects, counted per issue key (D-027 step 3).
    Intervention {
        #[command(subcommand)]
        command: InterventionCommand,
    },
    /// Workcraft measurement: ledger scorecard, intervention trends, and A/B Run comparisons (D-039).
    Metrics {
        #[command(subcommand)]
        command: MetricsCommand,
    },
    /// Light self-improvement: analyze recurring ledger mistakes and manage human-approved rule proposals (D-040).
    Evolve {
        #[command(subcommand)]
        command: EvolveCommand,
    },
    Provider {
        #[command(subcommand)]
        command: ProviderCommand,
    },
    Serve(ServeArgs),
    Probe(ProbeArgs),
    Demo,
}

#[derive(Debug, Subcommand)]
pub enum ProjectCommand {
    Init(Box<ProjectInitArgs>),
    Show(ProjectIdArgs),
    /// Set the paths a Worker may change and the commands that verify its result (D-028).
    SetWorker(ProjectSetWorkerArgs),
    /// Show the project's Worker settings (or the v2/cargo default when none are set).
    ShowWorker(ProjectIdArgs),
    /// Correct the branch Worker Runs start from and humans merge into.
    SetBaseBranch(ProjectSetBaseBranchArgs),
    /// Set the working rules added to every Worker prompt of the project, from a UTF-8 file (D-029).
    SetWorkerGuide(ProjectSetWorkerGuideArgs),
    /// Remove the project's Worker guide.
    ClearWorkerGuide(ProjectActorArgs),
    /// Preview the verified memory, rejection, revert and handover context that will be
    /// reinjected into the next Worker Run for this project (D-038).
    ShowContext(ProjectContextArgs),
    /// Configure per-project diff guardrail payment/billing module paths (D-045 Stage 3).
    SetGuardrails(ProjectSetGuardrailsArgs),
    /// Show the project's diff guardrail payment/billing module paths (D-045 Stage 3).
    ShowGuardrails(ProjectIdArgs),
    /// Clear the project's custom diff guardrail settings so defaults apply (D-045 Stage 3).
    ClearGuardrails(ProjectActorArgs),
}

#[derive(Debug, Args)]
pub struct ProjectSetGuardrailsArgs {
    #[arg(long)]
    pub project_id: String,
    /// Repository-relative payment/billing file or directory prefix. Repeat for several.
    #[arg(long)]
    pub payment_path: Vec<String>,
    /// When set, disables built-in default payment path patterns so only `--payment-path` matches.
    #[arg(long, default_value_t = false)]
    pub no_default_payment_paths: bool,
    #[arg(long, default_value = "cli")]
    pub actor: String,
}

#[derive(Debug, Args)]
pub struct ProjectContextArgs {
    #[arg(long)]
    pub project_id: String,
    #[arg(long)]
    pub task_id: Option<String>,
}

#[derive(Debug, Args)]
pub struct ProjectSetWorkerGuideArgs {
    #[arg(long)]
    pub project_id: String,
    /// UTF-8 text file holding the guide (at most 4,000 characters).
    #[arg(long)]
    pub file: PathBuf,
    #[arg(long, default_value = "cli")]
    pub actor: String,
}

#[derive(Debug, Args)]
pub struct ProjectActorArgs {
    #[arg(long)]
    pub project_id: String,
    #[arg(long, default_value = "cli")]
    pub actor: String,
}

#[derive(Debug, Args)]
pub struct ProjectSetBaseBranchArgs {
    #[arg(long)]
    pub project_id: String,
    #[arg(long)]
    pub base_branch: String,
    #[arg(long, default_value = "cli")]
    pub actor: String,
}

#[derive(Debug, Args)]
pub struct ProjectSetWorkerArgs {
    #[arg(long)]
    pub project_id: String,
    /// Repository-relative file or directory the Worker may change. Repeat for several.
    #[arg(long, required = true)]
    pub allow_path: Vec<String>,
    /// JSON array of commands, each `[program, arg, ...]`, run in order in the worktree root.
    #[arg(long)]
    pub verify_json: String,
    #[arg(long, default_value = "cli")]
    pub actor: String,
}

#[derive(Debug, Args)]
pub struct ProjectInitArgs {
    #[arg(long)]
    pub project_id: Option<String>,
    #[arg(long)]
    pub name: String,
    #[arg(long, default_value = ".")]
    pub repository_root: String,
    #[arg(long, default_value = "main")]
    pub base_branch: String,
    #[arg(long, default_value = "development")]
    pub development_branch: String,
    #[arg(long, default_value = "development Core MVP")]
    pub summary: String,
    #[arg(long, default_value = "complete the project goal")]
    pub objective: String,
    #[arg(long, value_delimiter = ',')]
    pub scope: Vec<String>,
    #[arg(long, value_delimiter = ',')]
    pub prohibited_scope: Vec<String>,
    #[arg(long, value_delimiter = ',')]
    pub constraints: Vec<String>,
    #[arg(long, value_delimiter = ',')]
    pub acceptance: Vec<String>,
}

#[derive(Debug, Args)]
pub struct ProjectIdArgs {
    #[arg(long)]
    pub project_id: String,
}

#[derive(Debug, Subcommand)]
pub enum GoalCommand {
    Show(ProjectIdArgs),
    Revise(GoalReviseArgs),
}

#[derive(Debug, Clone, ValueEnum)]
pub enum GoalChangeArg {
    Compatible,
    Superseding,
    Ambiguous,
}

impl From<GoalChangeArg> for GoalChangeKind {
    fn from(value: GoalChangeArg) -> Self {
        match value {
            GoalChangeArg::Compatible => Self::Compatible,
            GoalChangeArg::Superseding => Self::Superseding,
            GoalChangeArg::Ambiguous => Self::Ambiguous,
        }
    }
}

#[derive(Debug, Args)]
pub struct GoalReviseArgs {
    #[arg(long)]
    pub project_id: String,
    #[arg(long, value_enum)]
    pub change_type: GoalChangeArg,
    #[arg(long)]
    pub objective: Option<String>,
    #[arg(long, value_delimiter = ',')]
    pub scope: Vec<String>,
    #[arg(long, value_delimiter = ',')]
    pub prohibited_scope: Vec<String>,
    #[arg(long, value_delimiter = ',')]
    pub constraints: Vec<String>,
    #[arg(long, value_delimiter = ',')]
    pub acceptance: Vec<String>,
}

#[derive(Debug, Subcommand)]
pub enum TaskCommand {
    Create(TaskCreateArgs),
}

#[derive(Debug, Args)]
pub struct TaskCreateArgs {
    #[arg(long)]
    pub project_id: String,
    #[arg(long)]
    pub title: String,
    #[arg(long, default_value = "")]
    pub description: String,
    #[arg(long, default_value = "cli")]
    pub origin: String,
    #[arg(long)]
    pub request_hash: Option<String>,
    #[arg(long)]
    pub goal_version_id: Option<String>,
    #[arg(long, default_value = "auto_allowed")]
    pub policy_state: String,
}

#[derive(Debug, Clone, ValueEnum)]
pub enum CouncilModeArg {
    Agree,
    Disagree,
    Unresolved,
}

impl From<CouncilModeArg> for FixtureMode {
    fn from(value: CouncilModeArg) -> Self {
        match value {
            CouncilModeArg::Agree => Self::Agree,
            CouncilModeArg::Disagree => Self::Disagree,
            CouncilModeArg::Unresolved => Self::Unresolved,
        }
    }
}

#[derive(Debug, Subcommand)]
pub enum CouncilCommand {
    Run(CouncilRunArgs),
    DryRun(CouncilDryRunArgs),
}

#[derive(Debug, Args)]
pub struct CouncilRunArgs {
    #[arg(long)]
    pub task_id: String,
    #[arg(long, value_enum, default_value = "agree")]
    pub mode: CouncilModeArg,
}

#[derive(Debug, Args)]
pub struct CouncilDryRunArgs {
    #[arg(long)]
    pub task_id: String,
}

#[derive(Debug, Subcommand)]
pub enum RunCommand {
    Create(RunCreateArgs),
    /// Show the 3-line plain-Korean receipt built from core evidence for a Run (D-037).
    Receipt(RunIdArgs),
}

#[derive(Debug, Args)]
pub struct RunIdArgs {
    #[arg(long)]
    pub run_id: String,
}

#[derive(Debug, Args)]
pub struct RunCreateArgs {
    #[arg(long)]
    pub task_id: String,
    #[arg(long, default_value = "unassigned-dev")]
    pub employee_id: String,
    #[arg(long)]
    pub parent_run_id: Option<String>,
    #[arg(long)]
    pub provider: Option<String>,
    #[arg(long)]
    pub model: Option<String>,
    #[arg(long)]
    pub reasoning: Option<String>,
}

#[derive(Debug, Subcommand)]
pub enum EmployeeCommand {
    Seed(EmployeeSeedArgs),
    SeedCouncil,
    /// Seed all 23 practical seats of the finalized Survey Corps V2 organization roster (D-042).
    SeedRoster,
}

#[derive(Debug, Args)]
pub struct EmployeeSeedArgs {
    #[arg(long)]
    pub employee_id: String,
    #[arg(long)]
    pub display_name: String,
    #[arg(long, default_value = "openai-codex")]
    pub default_provider: String,
    #[arg(long, default_value = "gpt-6.1-sol")]
    pub default_model_id: String,
    #[arg(long, default_value = "medium")]
    pub default_reasoning_effort: String,
    #[arg(long, value_delimiter = ',')]
    pub capabilities: Vec<String>,
    #[arg(long, default_value = "available")]
    pub availability: String,
}

#[derive(Debug, Subcommand)]
pub enum WorkerCommand {
    Execute(WorkerExecuteArgs),
    /// Set the working rules added to the Worker prompt of every project, from a UTF-8 file (D-030).
    SetCommonGuide(WorkerSetCommonGuideArgs),
    /// Remove the common Worker guide.
    ClearCommonGuide(ActorArgs),
    /// Show the common Worker guide.
    ShowCommonGuide,
}

#[derive(Debug, Args)]
pub struct WorkerSetCommonGuideArgs {
    /// UTF-8 text file holding the guide (at most 2,000 characters).
    #[arg(long)]
    pub file: PathBuf,
    #[arg(long, default_value = "cli")]
    pub actor: String,
}

#[derive(Debug, Args)]
pub struct ActorArgs {
    #[arg(long, default_value = "cli")]
    pub actor: String,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum WorkerExecutorArg {
    Deterministic,
    Codex,
    /// The employee's default provider/model, or `--provider` / `--model` when given
    /// (openai-codex, claude-cli, gemini-cli). Same resolution as the HTTP worker route.
    Provider,
}

#[derive(Debug, Args)]
pub struct WorkerExecuteArgs {
    #[arg(long)]
    pub task_id: String,
    #[arg(long)]
    pub employee_id: Option<String>,
    #[arg(long)]
    pub provider: Option<String>,
    #[arg(long)]
    pub model: Option<String>,
    #[arg(long)]
    pub reasoning: Option<String>,
    #[arg(long, default_value = "gate-c-verifier")]
    pub reviewer: String,
    #[arg(long, value_enum, default_value = "deterministic")]
    pub executor: WorkerExecutorArg,
    #[arg(long, default_value = "")]
    pub instruction: String,
    #[arg(long)]
    pub cargo_target_dir: Option<PathBuf>,
    #[arg(long, default_value_t = false)]
    pub keep_worktree: bool,
    #[arg(long, default_value_t = false)]
    pub enqueue_merge: bool,
    /// Disable the project Worker guide for this Run only (A/B measurement, D-039).
    #[arg(long, default_value_t = false)]
    pub no_project_guide: bool,
    /// Disable the common Worker guide for this Run only (A/B measurement, D-039).
    #[arg(long, default_value_t = false)]
    pub no_common_guide: bool,
    /// Disable verified memory/rejection/handover reinjection for this Run only (D-039).
    #[arg(long, default_value_t = false)]
    pub no_reinject: bool,
}

#[derive(Debug, Subcommand)]
pub enum AssignCommand {
    Create(AssignCreateArgs),
    List(OptionalProjectIdArgs),
}

#[derive(Debug, Args)]
pub struct AssignCreateArgs {
    #[arg(long)]
    pub project_id: String,
    #[arg(long)]
    pub task_id: Option<String>,
    #[arg(long)]
    pub employee_id: String,
    #[arg(long, default_value = "elvin")]
    pub reviewer: String,
    #[arg(long, value_delimiter = ',')]
    pub scope: Vec<String>,
    #[arg(long)]
    pub provider: Option<String>,
    #[arg(long)]
    pub model: Option<String>,
    #[arg(long)]
    pub reasoning: Option<String>,
}

#[derive(Debug, Args)]
pub struct OptionalProjectIdArgs {
    #[arg(long)]
    pub project_id: Option<String>,
}

#[derive(Debug, Subcommand)]
pub enum HandoverCommand {
    Create(HandoverCreateArgs),
    Accept(HandoverAcceptArgs),
    List(OptionalProjectIdArgs),
}

#[derive(Debug, Args)]
pub struct HandoverCreateArgs {
    #[arg(long)]
    pub from_run_id: String,
    #[arg(long)]
    pub to_employee_id: String,
    #[arg(long, value_delimiter = ',')]
    pub pending_items: Vec<String>,
    #[arg(long)]
    pub failure_reason: Option<String>,
    #[arg(long, default_value = "cargo test --locked")]
    pub next_command: String,
}

#[derive(Debug, Args)]
pub struct HandoverAcceptArgs {
    #[arg(long)]
    pub handover_id: String,
    #[arg(long)]
    pub actor: String,
    #[arg(long, default_value = "handover package verified and accepted")]
    pub note: String,
    #[arg(long)]
    pub provider: Option<String>,
    #[arg(long)]
    pub model: Option<String>,
    #[arg(long)]
    pub reasoning: Option<String>,
}

#[derive(Debug, Subcommand)]
pub enum MergeCommand {
    Enqueue(MergeEnqueueArgs),
    Approve(MergeApproveArgs),
    RecordMerged(MergeRecordMergedArgs),
    List(OptionalProjectIdArgs),
    /// List the test and check weakening findings of a Run and who acknowledged them (D-031).
    Weakenings(MergeEnqueueArgs),
    /// Record that a person looked at a Run's weakening findings and why the change is
    /// acceptable. Until then the merge of that Run cannot be approved (D-031).
    AcknowledgeWeakening(MergeAcknowledgeWeakeningArgs),
    /// Compare two commits of a repository for weakened tests or checks without recording
    /// anything: the same scan a Worker Run gets (D-031).
    ScanWeakening(MergeScanWeakeningArgs),
    /// Revert one merged queue item by creating a new `git revert` commit on the base branch
    /// (D-037). Requires a person actor; never resets, forces or pushes.
    Revert(MergeRevertArgs),
    /// List diff-based guardrail findings of a Run and who confirmed them (D-045 Stage 3).
    DiffGuardrails(MergeEnqueueArgs),
    /// Record that a person looked at a Run's diff guardrail findings and why they are safe to
    /// merge (D-045 Stage 3).
    AcknowledgeDiffGuardrail(MergeAcknowledgeWeakeningArgs),
    /// Compare two commits of a repository for diff guardrail risk findings without recording
    /// anything (D-045 Stage 3).
    ScanDiffGuardrail(MergeScanWeakeningArgs),
}

#[derive(Debug, Args)]
pub struct MergeRevertArgs {
    #[arg(long)]
    pub queue_id: String,
    /// The person requesting the revert.
    #[arg(long)]
    pub actor: String,
    /// Optional short reason (at most 1,000 characters).
    #[arg(long)]
    pub reason: Option<String>,
}

#[derive(Debug, Args)]
pub struct MergeAcknowledgeWeakeningArgs {
    #[arg(long)]
    pub run_id: String,
    /// The person acknowledging the findings.
    #[arg(long)]
    pub actor: String,
    /// Why the change to the tests or checks is acceptable (at most 1,000 characters).
    #[arg(long)]
    pub note: String,
}

#[derive(Debug, Args)]
pub struct MergeScanWeakeningArgs {
    /// Repository (or worktree) directory to read the commits from.
    #[arg(long)]
    pub repo: PathBuf,
    /// Base commit or branch.
    #[arg(long)]
    pub base: String,
    /// Commit or branch to compare with the base.
    #[arg(long)]
    pub commit: String,
    /// Project whose verification commands name the files the gate runs. Optional.
    #[arg(long)]
    pub project_id: Option<String>,
}

#[derive(Debug, Args)]
pub struct MergeEnqueueArgs {
    #[arg(long)]
    pub run_id: String,
}

#[derive(Debug, Args)]
pub struct MergeApproveArgs {
    #[arg(long)]
    pub queue_id: String,
    #[arg(long)]
    pub actor: String,
}

#[derive(Debug, Args)]
pub struct MergeRecordMergedArgs {
    #[arg(long)]
    pub queue_id: String,
    #[arg(long)]
    pub merge_commit: String,
    #[arg(long)]
    pub actor: String,
}

#[derive(Debug, Subcommand)]
pub enum TelegramCommand {
    Ingest(TelegramIngestArgs),
    ApproveOutbox(TelegramApproveArgs),
    RecordSent(TelegramSentArgs),
    Outbox(TelegramOutboxListArgs),
    Readiness,
    SyncOnce(TelegramSyncArgs),
    Daemon(TelegramDaemonArgs),
}

#[derive(Debug, Args)]
pub struct TelegramSyncArgs {
    #[arg(long, default_value_t = 20)]
    pub max_dispatch: usize,
    #[arg(long)]
    pub auto_approve_actor: Option<String>,
    #[arg(long)]
    pub poll_timeout_secs: Option<u64>,
}

#[derive(Debug, Args)]
pub struct TelegramDaemonArgs {
    #[arg(long, default_value_t = 1500)]
    pub poll_interval_ms: u64,
    #[arg(long, default_value_t = 20)]
    pub max_dispatch: usize,
    #[arg(long)]
    pub poll_timeout_secs: Option<u64>,
    #[arg(long)]
    pub auto_approve_actor: Option<String>,
    #[arg(long)]
    pub max_cycles: Option<usize>,
}

#[derive(Debug, Args)]
pub struct TelegramIngestArgs {
    #[arg(long)]
    pub chat_id: String,
    #[arg(long)]
    pub message_id: String,
    #[arg(long, default_value = "commander")]
    pub actor: String,
    #[arg(long)]
    pub text: String,
}

#[derive(Debug, Args)]
pub struct TelegramApproveArgs {
    #[arg(long)]
    pub outbox_id: String,
    #[arg(long, default_value = "elvin_gateway")]
    pub actor: String,
}

#[derive(Debug, Args)]
pub struct TelegramSentArgs {
    #[arg(long)]
    pub outbox_id: String,
    #[arg(long)]
    pub receipt_id: String,
}

#[derive(Debug, Args)]
pub struct TelegramOutboxListArgs {
    #[arg(long, default_value_t = 50)]
    pub limit: usize,
}

#[derive(Debug, Subcommand)]
pub enum MemoryCommand {
    Remember(MemoryRememberArgs),
    Promote(MemoryPromoteArgs),
    Revise(MemoryReviseArgs),
    Query(MemoryQueryArgs),
}

#[derive(Debug, Args)]
pub struct MemoryRememberArgs {
    #[arg(long)]
    pub content: String,
    #[arg(long, default_value = "global")]
    pub scope: String,
    #[arg(long)]
    pub project_id: Option<String>,
    #[arg(long, default_value = "operator")]
    pub actor: String,
    #[arg(long)]
    pub source_message: Option<String>,
    #[arg(long)]
    pub expires_at: Option<String>,
}

#[derive(Debug, Args)]
pub struct MemoryPromoteArgs {
    #[arg(long)]
    pub source_event_id: String,
    #[arg(long, default_value = "project_memory")]
    pub kind: String,
    #[arg(long)]
    pub content: String,
    #[arg(long)]
    pub scope: String,
    #[arg(long)]
    pub project_id: Option<String>,
    #[arg(long, default_value = "high")]
    pub confidence: String,
    #[arg(long, default_value = "elvin")]
    pub verified_by: String,
}

#[derive(Debug, Args)]
pub struct MemoryReviseArgs {
    #[arg(long)]
    pub supersedes_memory_id: String,
    #[arg(long)]
    pub content: String,
    #[arg(long, default_value = "operator")]
    pub actor: String,
    #[arg(long, default_value = "confirmed")]
    pub verification_status: String,
}

#[derive(Debug, Args)]
pub struct MemoryQueryArgs {
    #[arg(long)]
    pub scope: Option<String>,
    #[arg(long)]
    pub project_id: Option<String>,
    #[arg(long, default_value_t = false)]
    pub include_stale: bool,
}

#[derive(Debug, Subcommand)]
pub enum RecoveryCommand {
    AcquireLease(LeaseAcquireArgs),
    RenewLease(LeaseRenewArgs),
    ReleaseLease(LeaseReleaseArgs),
    ReapExpired,
    RecoverRun(RecoverRunArgs),
}

#[derive(Debug, Args)]
pub struct LeaseAcquireArgs {
    #[arg(long)]
    pub run_id: String,
    #[arg(long)]
    pub holder_id: String,
    #[arg(long, default_value_t = 90)]
    pub ttl_seconds: u64,
}

#[derive(Debug, Args)]
pub struct LeaseRenewArgs {
    #[arg(long)]
    pub run_id: String,
    #[arg(long)]
    pub lease_token: String,
    #[arg(long, default_value_t = 90)]
    pub ttl_seconds: u64,
}

#[derive(Debug, Args)]
pub struct LeaseReleaseArgs {
    #[arg(long)]
    pub run_id: String,
    #[arg(long)]
    pub lease_token: String,
}

#[derive(Debug, Args)]
pub struct RecoverRunArgs {
    #[arg(long)]
    pub run_id: String,
    #[arg(long, default_value = "elvin")]
    pub actor: String,
}

#[derive(Debug, Subcommand)]
pub enum ArtifactCommand {
    Create(ArtifactCreateArgs),
}

#[derive(Debug, Args)]
pub struct ArtifactCreateArgs {
    #[arg(long)]
    pub run_id: String,
    #[arg(long, default_value = "fixture artifact")]
    pub fixture_payload: String,
    #[arg(long, default_value = "fixture-test")]
    pub test_command: String,
    #[arg(long, default_value_t = 0)]
    pub test_exit_code: i64,
    #[arg(long, default_value = "fixture test passed")]
    pub test_output: String,
}

#[derive(Debug, Subcommand)]
pub enum ReviewCommand {
    Create(ReviewCreateArgs),
    /// Ask a reviewer of another model family to review a verified Run that waits for its
    /// merge, and record the outcome (D-036). Calls a real model.
    Independent(ReviewIndependentArgs),
    /// The independent reviews recorded for a Run and whether they keep automatic approval
    /// away.
    Show(ReviewRunArgs),
    /// Print the evidence a reviewer of the Run would be given. Calls no model.
    Evidence(ReviewRunArgs),
}

#[derive(Debug, Args)]
pub struct ReviewIndependentArgs {
    #[arg(long)]
    pub run_id: String,
    /// Employee to ask first. Without it: the reviewer of the project's assignment, then the
    /// council leads. A reviewer of the author's own model family is passed over.
    #[arg(long)]
    pub reviewer: Option<String>,
}

#[derive(Debug, Args)]
pub struct ReviewRunArgs {
    #[arg(long)]
    pub run_id: String,
}

#[derive(Debug, Args)]
pub struct ReviewCreateArgs {
    #[arg(long)]
    pub run_id: String,
    #[arg(long)]
    pub artifact_id: String,
    #[arg(long, default_value = "pass")]
    pub verdict: String,
    #[arg(long, default_value = "fixture-reviewer")]
    pub reviewer: String,
    #[arg(long)]
    pub checked_artifact_hash: Option<String>,
    /// Why the result was rejected. Required with `--verdict reject`; recorded as a
    /// `rejection` intervention so repeated rejection reasons can be counted.
    #[arg(long)]
    pub reason: Option<String>,
    /// Issue key for the rejection (e.g. `worker.out_of_scope_change`). Required with reject.
    #[arg(long)]
    pub issue_key: Option<String>,
}

#[derive(Debug, Subcommand)]
pub enum InterventionCommand {
    Record(InterventionRecordArgs),
    List(OptionalProjectIdArgs),
    Summary(OptionalProjectIdArgs),
}

#[derive(Debug, Subcommand)]
pub enum MetricsCommand {
    /// Core-verified scorecard, guide/reinjection cohort comparison, and intervention trend (D-039).
    Scorecard(MetricsScorecardArgs),
    /// Compare two Runs in the same project by objective core-verified outcomes (D-039).
    Compare(MetricsCompareArgs),
    /// List recorded A/B Run comparisons with win/loss/tie totals (D-039).
    Comparisons(OptionalProjectIdArgs),
    /// Objective per-employee/model performance scorecard (Stage 1 model feedback).
    Models(MetricsModelsArgs),
}

#[derive(Debug, Args)]
pub struct MetricsModelsArgs {
    #[arg(long)]
    pub project_id: Option<String>,
    #[arg(long)]
    pub employee_id: Option<String>,
    #[arg(long)]
    pub days: Option<u32>,
}

#[derive(Debug, Args)]
pub struct MetricsScorecardArgs {
    #[arg(long)]
    pub project_id: Option<String>,
    #[arg(long)]
    pub days: Option<u32>,
}

#[derive(Debug, Args)]
pub struct MetricsCompareArgs {
    #[arg(long)]
    pub baseline_run: String,
    #[arg(long)]
    pub candidate_run: String,
    #[arg(long)]
    pub label: Option<String>,
    /// Persist the comparison into append-only `measurement_comparisons`.
    #[arg(long, default_value_t = false)]
    pub record: bool,
    #[arg(long, default_value = "cli")]
    pub actor: String,
}

#[derive(Debug, Subcommand)]
pub enum EvolveCommand {
    /// Analyze recurring ledger mistakes; read-only by default, or pass `--create` to save proposals (D-040).
    Analyze(EvolveAnalyzeArgs),
    /// List recorded rule proposals and their latest human decision status (D-040).
    List(EvolveListArgs),
    /// Record a person-only `approved` or `rejected` decision on a rule proposal (D-040).
    Decide(EvolveDecideArgs),
    /// Explicitly apply a person-approved guide rule proposal to project/common Worker guides (D-040).
    Apply(EvolveApplyArgs),
    /// Analyze model performance and propose replacements; pass `--create` to save proposals.
    ModelAnalyze(EvolveModelAnalyzeArgs),
    /// List recorded model change proposals and their latest human decision status.
    ModelList(EvolveModelListArgs),
    /// Person-only 1-click approval and application of a model change proposal.
    ModelApproveApply(EvolveModelDecisionArgs),
    /// Person-only rejection of a pending model change proposal.
    ModelReject(EvolveModelDecisionArgs),
    /// Person-only rollback of an applied model change proposal back to the previous model.
    ModelRollback(EvolveModelDecisionArgs),
}

#[derive(Debug, Args)]
pub struct EvolveModelAnalyzeArgs {
    #[arg(long)]
    pub project_id: Option<String>,
    #[arg(long)]
    pub employee_id: Option<String>,
    #[arg(long)]
    pub days: Option<u32>,
    #[arg(long, default_value_t = 5)]
    pub min_samples: usize,
    #[arg(long, default_value_t = false)]
    pub include_council_leads: bool,
    #[arg(long, default_value_t = false)]
    pub create: bool,
    #[arg(long, default_value = "cli")]
    pub actor: String,
}

#[derive(Debug, Args)]
pub struct EvolveModelListArgs {
    /// Optional status filter: pending, applied, rejected, or rolled_back.
    #[arg(long)]
    pub status: Option<String>,
    #[arg(long)]
    pub employee_id: Option<String>,
}

#[derive(Debug, Args)]
pub struct EvolveModelDecisionArgs {
    /// Target model change proposal ID.
    pub proposal_id: String,
    /// Human actor name (AI/worker actors are refused).
    #[arg(long)]
    pub actor: String,
    #[arg(long)]
    pub note: Option<String>,
}

#[derive(Debug, Args)]
pub struct EvolveAnalyzeArgs {
    #[arg(long)]
    pub project_id: Option<String>,
    #[arg(long, default_value_t = 2)]
    pub min_count: usize,
    /// Save actionable new candidates into append-only `rule_proposals` (never modifies guides).
    #[arg(long, default_value_t = false)]
    pub create: bool,
    #[arg(long, default_value = "cli")]
    pub actor: String,
}

#[derive(Debug, Args)]
pub struct EvolveListArgs {
    #[arg(long)]
    pub project_id: Option<String>,
    /// Optional status filter: pending, approved, rejected, or applied.
    #[arg(long)]
    pub status: Option<String>,
}

#[derive(Debug, Args)]
pub struct EvolveDecideArgs {
    #[arg(long)]
    pub proposal_id: String,
    /// `approved` or `rejected`.
    #[arg(long)]
    pub decision: String,
    /// Human actor name (AI/worker actors are refused).
    #[arg(long)]
    pub actor: String,
    #[arg(long)]
    pub note: Option<String>,
}

#[derive(Debug, Args)]
pub struct EvolveApplyArgs {
    #[arg(long)]
    pub proposal_id: String,
    /// Human actor name (AI/worker actors are refused).
    #[arg(long)]
    pub actor: String,
}

#[derive(Debug, Args)]
pub struct InterventionRecordArgs {
    #[arg(long)]
    pub project_id: String,
    #[arg(long)]
    pub task_id: Option<String>,
    #[arg(long)]
    pub run_id: Option<String>,
    /// rejection, human_intervention or defect.
    #[arg(long)]
    pub kind: String,
    /// Stable dotted key such as `worker.shell_command_refused`.
    #[arg(long)]
    pub issue_key: String,
    #[arg(long)]
    pub reason: String,
    #[arg(long, default_value = "cli")]
    pub actor: String,
}

#[derive(Debug, Subcommand)]
pub enum EventsCommand {
    List(EventsListArgs),
}

#[derive(Debug, Args)]
pub struct EventsListArgs {
    #[arg(long)]
    pub aggregate_id: Option<String>,
    #[arg(long, default_value_t = 100)]
    pub limit: usize,
}

#[derive(Debug, Subcommand)]
pub enum ProviderCommand {
    Readiness(ProviderReadinessArgs),
    Catalog,
}

#[derive(Debug, Args)]
pub struct ProviderReadinessArgs {
    #[arg(long, value_enum, default_value = "all")]
    pub only: ProviderSelectionArg,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum ProviderSelectionArg {
    All,
    Fixture,
    Codex,
    Claude,
    Gemini,
    Deepseek,
    Kimi,
}

#[derive(Debug, Args)]
pub struct ServeArgs {
    #[arg(long, default_value = "127.0.0.1:8787")]
    pub bind: String,
    #[arg(long)]
    pub api_token: Option<String>,
}

#[derive(Debug, Args)]
pub struct ProbeArgs {
    #[arg(long, default_value = "all")]
    pub only: String,
    #[arg(long)]
    pub strict_exit: bool,
}

pub fn run(cli: Cli) -> CoreResult<i32> {
    if let Commands::Probe(args) = &cli.command {
        return run_probe(args);
    }
    if let Commands::Provider { command } = &cli.command {
        return run_provider(command);
    }
    if let Commands::Serve(args) = &cli.command {
        let config = ServerConfig::from_args(
            args.bind.clone(),
            cli.db_path.clone(),
            args.api_token.clone(),
        );
        run_server(config)?;
        return Ok(0);
    }

    let mut ledger = Ledger::open(&cli.db_path)?;
    match cli.command {
        Commands::Project { command } => match command {
            ProjectCommand::Init(args) => {
                let args = *args;
                let record = ledger.init_project(ProjectInput {
                    project_id: args.project_id,
                    name: args.name,
                    repository_root: args.repository_root,
                    base_branch: args.base_branch,
                    development_branch: args.development_branch,
                    summary: args.summary,
                    objective: args.objective,
                    scope: args.scope,
                    prohibited_scope: args.prohibited_scope,
                    constraints: args.constraints,
                    acceptance: args.acceptance,
                })?;
                print_json(&record)?;
            }
            ProjectCommand::Show(args) => {
                let record = ledger
                    .get_project(&args.project_id)?
                    .ok_or_else(|| CoreError::NotFound(format!("project {}", args.project_id)))?;
                print_json(&record)?;
            }
            ProjectCommand::SetWorker(args) => {
                let commands: Vec<Vec<String>> = serde_json::from_str(&args.verify_json)
                    .map_err(|err| {
                        CoreError::InvalidState(format!(
                            "--verify-json must be a JSON array of [program, arg, ...] arrays: {err}"
                        ))
                    })?;
                let settings = ledger.set_project_worker_settings(
                    &args.project_id,
                    &args.allow_path,
                    &commands,
                    &args.actor,
                )?;
                print_json(&settings)?;
            }
            ProjectCommand::SetBaseBranch(args) => {
                let record = ledger.set_project_base_branch(
                    &args.project_id,
                    &args.base_branch,
                    &args.actor,
                )?;
                print_json(&record)?;
            }
            ProjectCommand::ShowWorker(args) => {
                let settings = ledger.get_project_worker_settings(&args.project_id)?;
                let guide = ledger.get_project_worker_guide(&args.project_id)?;
                print_json(&json!({
                    "project_id": args.project_id,
                    "settings": settings,
                    "default_when_unset": "allowed path v2, cargo fmt/check/test/clippy in v2/",
                    "guide": guide,
                    "common_guide": ledger.get_worker_common_guide()?
                }))?;
            }
            ProjectCommand::SetWorkerGuide(args) => {
                let text = read_guide_file(&args.file)?;
                let guide =
                    ledger.set_project_worker_guide(&args.project_id, &text, &args.actor)?;
                print_json(&guide)?;
            }
            ProjectCommand::ClearWorkerGuide(args) => {
                let removed = ledger.clear_project_worker_guide(&args.project_id, &args.actor)?;
                print_json(&json!({ "project_id": args.project_id, "removed": removed }))?;
            }
            ProjectCommand::ShowContext(args) => {
                let packet = ledger.build_worker_reinjection_packet(
                    &args.project_id,
                    args.task_id.as_deref(),
                    None,
                )?;
                print_json(&packet)?;
            }
            ProjectCommand::SetGuardrails(args) => {
                let settings = ledger.set_project_guardrail_settings(
                    &args.project_id,
                    &args.payment_path,
                    !args.no_default_payment_paths,
                    &args.actor,
                )?;
                print_json(&settings)?;
            }
            ProjectCommand::ShowGuardrails(args) => {
                let settings = ledger.get_project_guardrail_settings(&args.project_id)?;
                print_json(&json!({
                    "project_id": args.project_id,
                    "guardrails": settings,
                    "default_when_unset": "built-in payment/billing path patterns enabled"
                }))?;
            }
            ProjectCommand::ClearGuardrails(args) => {
                let removed =
                    ledger.clear_project_guardrail_settings(&args.project_id, &args.actor)?;
                print_json(&json!({ "project_id": args.project_id, "removed": removed }))?;
            }
        },
        Commands::Goal { command } => match command {
            GoalCommand::Show(args) => {
                let active = ledger.get_active_goal(&args.project_id)?;
                let versions = ledger.list_goals(&args.project_id)?;
                print_json(&json!({ "active": active, "versions": versions }))?;
            }
            GoalCommand::Revise(args) => {
                let record = ledger.revise_goal(GoalRevisionInput {
                    project_id: args.project_id,
                    change_type: args.change_type.into(),
                    objective: args.objective,
                    scope: optional_values(args.scope),
                    prohibited_scope: optional_values(args.prohibited_scope),
                    constraints: optional_values(args.constraints),
                    acceptance: optional_values(args.acceptance),
                })?;
                print_json(&record)?;
            }
        },
        Commands::Task { command } => match command {
            TaskCommand::Create(args) => {
                let record = ledger.create_task(TaskInput {
                    project_id: args.project_id,
                    goal_version_id: args.goal_version_id,
                    origin: args.origin,
                    request_hash: args.request_hash,
                    title: args.title,
                    description: args.description,
                    policy_state: args.policy_state,
                })?;
                print_json(&record)?;
            }
        },
        Commands::Council { command } => match command {
            CouncilCommand::Run(args) => {
                let record = ledger.run_council(&args.task_id, args.mode.into())?;
                print_json(&record)?;
            }
            CouncilCommand::DryRun(args) => {
                let elvin = CodexExecAdapter::from_env();
                let levi = InferHubAdapter::deepseek_from_env();
                let hange = InferHubAdapter::kimi_from_env();
                let report =
                    run_live_council_dry_run(&mut ledger, &args.task_id, &elvin, &levi, &hange)?;
                print_json(&report)?;
            }
        },
        Commands::Run { command } => match command {
            RunCommand::Create(args) => {
                let record = ledger.create_run(RunInput {
                    task_id: args.task_id,
                    employee_id: args.employee_id,
                    parent_run_id: args.parent_run_id,
                    provider_override: args.provider,
                    model_override: args.model,
                    reasoning_override: args.reasoning,
                })?;
                print_json(&record)?;
            }
            RunCommand::Receipt(args) => {
                print_json(&ledger.build_run_receipt(&args.run_id)?)?;
            }
        },
        Commands::Employee { command } => match command {
            EmployeeCommand::Seed(args) => {
                let record = ledger.seed_employee(EmployeeInput {
                    employee_id: args.employee_id,
                    display_name: args.display_name,
                    default_provider: args.default_provider,
                    default_model_id: args.default_model_id,
                    default_reasoning_effort: args.default_reasoning_effort,
                    capabilities: args.capabilities,
                    availability: args.availability,
                })?;
                print_json(&record)?;
            }
            EmployeeCommand::SeedCouncil => {
                let leads = ledger.ensure_council_leads_seeded()?;
                print_json(&leads)?;
            }
            EmployeeCommand::SeedRoster => {
                let seats = ledger.ensure_final_roster_seeded()?;
                print_json(&seats)?;
            }
        },
        Commands::Worker { command } => match command {
            WorkerCommand::SetCommonGuide(args) => {
                let text = read_guide_file(&args.file)?;
                let guide = ledger.set_worker_common_guide(&text, &args.actor)?;
                print_json(&guide)?;
            }
            WorkerCommand::ClearCommonGuide(args) => {
                let removed = ledger.clear_worker_common_guide(&args.actor)?;
                print_json(&json!({ "removed": removed }))?;
            }
            WorkerCommand::ShowCommonGuide => {
                print_json(&json!({ "common_guide": ledger.get_worker_common_guide()? }))?;
            }
            WorkerCommand::Execute(args) => {
                let mut req = WorkerRunRequest::for_task(args.task_id);
                req.employee_id = args.employee_id;
                req.provider_override = args.provider;
                req.model_override = args.model;
                req.reasoning_override = args.reasoning;
                req.reviewer = args.reviewer;
                req.cargo_target_dir = args.cargo_target_dir;
                req.cleanup_worktree = !args.keep_worktree;
                req.enqueue_merge_queue = args.enqueue_merge;
                if args.no_project_guide {
                    req.include_project_guide = false;
                }
                if args.no_common_guide {
                    req.include_common_guide = false;
                }
                if args.no_reinject {
                    req.include_reinjection = false;
                }
                let report = match args.executor {
                    WorkerExecutorArg::Deterministic => {
                        execute_single_worker_run(&mut ledger, &req, &ProviderContractTestWorker)?
                    }
                    WorkerExecutorArg::Codex => {
                        let codex = CodexExecAdapter::from_env();
                        // An empty instruction is filled in by `build_worker_prompts`. The
                        // default used to name `v2/**`, which contradicts the allowed paths of
                        // every project that has its own Worker settings (D-028).
                        let executor = ProviderWorkerExecutor::new(&codex, args.instruction);
                        execute_single_worker_run(&mut ledger, &req, &executor)?
                    }
                    WorkerExecutorArg::Provider => {
                        let employee =
                            match req.employee_id.as_deref() {
                                Some(id) => Some(ledger.get_employee(id)?.ok_or_else(|| {
                                    CoreError::NotFound(format!("employee {id}"))
                                })?),
                                None => None,
                            };
                        let provider_id = req
                            .provider_override
                            .clone()
                            .or_else(|| employee.as_ref().map(|e| e.default_provider.clone()))
                            .ok_or_else(|| {
                                CoreError::InvalidState(
                                    "--executor provider needs --employee-id or --provider"
                                        .to_string(),
                                )
                            })?;
                        let model_id = req
                            .model_override
                            .clone()
                            .or_else(|| employee.as_ref().map(|e| e.default_model_id.clone()))
                            .ok_or_else(|| {
                                CoreError::InvalidState(
                                    "--executor provider needs --employee-id or --model"
                                        .to_string(),
                                )
                            })?;
                        let effort = req.reasoning_override.clone().or_else(|| {
                            employee
                                .as_ref()
                                .map(|e| e.default_reasoning_effort.clone())
                        });
                        let adapter = resolve_provider_with_effort(
                            &provider_id,
                            &model_id,
                            effort.as_deref(),
                        )
                        .map_err(CoreError::InvalidState)?;
                        if !adapter.capability().supports_tools {
                            return Err(CoreError::InvalidState(format!(
                                "provider {provider_id} is text-only and cannot run as a coding worker (use codex, claude, or gemini)"
                            )));
                        }
                        let executor =
                            ProviderWorkerExecutor::new(adapter.as_ref(), args.instruction);
                        execute_single_worker_run(&mut ledger, &req, &executor)?
                    }
                };
                print_json(&report)?;
                if report.final_state != "ready_for_human_merge" {
                    return Ok(1);
                }
            }
        },
        Commands::Assign { command } => match command {
            AssignCommand::Create(args) => {
                let record = ledger.create_project_assignment(ProjectAssignmentInput {
                    project_id: args.project_id,
                    task_id: args.task_id,
                    employee_id: args.employee_id,
                    reviewer: args.reviewer,
                    scope: args.scope,
                    provider_override: args.provider,
                    model_override: args.model,
                    reasoning_override: args.reasoning,
                })?;
                print_json(&record)?;
            }
            AssignCommand::List(args) => {
                print_json(&ledger.list_project_assignments(args.project_id.as_deref())?)?;
            }
        },
        Commands::Handover { command } => match command {
            HandoverCommand::Create(args) => {
                let record = ledger.create_handover(HandoverCreateInput {
                    from_run_id: args.from_run_id,
                    to_employee_id: args.to_employee_id,
                    pending_items: args.pending_items,
                    failure_reason: args.failure_reason,
                    next_command: args.next_command,
                })?;
                print_json(&record)?;
            }
            HandoverCommand::Accept(args) => {
                let record = ledger.accept_handover(HandoverAcceptInput {
                    handover_id: args.handover_id,
                    actor: args.actor,
                    acceptance_note: args.note,
                    provider_override: args.provider,
                    model_override: args.model,
                    reasoning_override: args.reasoning,
                })?;
                print_json(&record)?;
            }
            HandoverCommand::List(args) => {
                print_json(&ledger.list_handovers(args.project_id.as_deref())?)?;
            }
        },
        Commands::Merge { command } => match command {
            MergeCommand::Enqueue(args) => {
                print_json(&ledger.enqueue_for_merge(&args.run_id)?)?;
            }
            MergeCommand::Approve(args) => {
                print_json(&ledger.approve_merge_queue_item(&args.queue_id, &args.actor)?)?;
            }
            MergeCommand::RecordMerged(args) => {
                print_json(&ledger.record_human_merge(
                    &args.queue_id,
                    &args.merge_commit,
                    &args.actor,
                )?)?;
            }
            MergeCommand::List(args) => {
                print_json(&ledger.list_merge_queue(args.project_id.as_deref())?)?;
            }
            MergeCommand::Weakenings(args) => {
                print_json(&ledger.check_weakening_status(&args.run_id)?)?;
            }
            MergeCommand::AcknowledgeWeakening(args) => {
                print_json(&ledger.acknowledge_check_weakenings(
                    &args.run_id,
                    &args.actor,
                    &args.note,
                )?)?;
            }
            MergeCommand::ScanWeakening(args) => {
                let commands = match args.project_id.as_deref() {
                    Some(project_id) => ledger
                        .get_project_worker_settings(project_id)?
                        .map(|settings| settings.verification_commands)
                        .unwrap_or_default(),
                    None => Vec::new(),
                };
                let findings =
                    crate::weakening::scan_commit(&args.repo, &args.base, &args.commit, &commands);
                print_json(&json!({
                    "repo": args.repo.display().to_string(),
                    "base": args.base,
                    "commit": args.commit,
                    "finding_count": findings.len(),
                    "findings": findings
                }))?;
            }
            MergeCommand::Revert(args) => {
                let outcome = crate::merge::revert_merge(
                    &mut ledger,
                    &args.queue_id,
                    &args.actor,
                    args.reason.as_deref(),
                )?;
                print_json(&outcome)?;
            }
            MergeCommand::DiffGuardrails(args) => {
                print_json(&ledger.diff_guardrail_status(&args.run_id)?)?;
            }
            MergeCommand::AcknowledgeDiffGuardrail(args) => {
                print_json(&ledger.acknowledge_diff_guardrails(
                    &args.run_id,
                    &args.actor,
                    &args.note,
                )?)?;
            }
            MergeCommand::ScanDiffGuardrail(args) => {
                let settings = match args.project_id.as_deref() {
                    Some(project_id) => ledger.get_project_guardrail_settings(project_id)?,
                    None => None,
                };
                let findings = crate::diff_guardrail::scan_commit_diff_guardrails(
                    &args.repo,
                    &args.base,
                    &args.commit,
                    settings.as_ref(),
                );
                print_json(&json!({
                    "repo": args.repo.display().to_string(),
                    "base": args.base,
                    "commit": args.commit,
                    "finding_count": findings.len(),
                    "findings": findings
                }))?;
            }
        },
        Commands::Telegram { command } => match command {
            TelegramCommand::Ingest(args) => {
                print_json(&ledger.ingest_telegram_command(TelegramIngressInput {
                    chat_id: args.chat_id,
                    origin_message_id: args.message_id,
                    actor: args.actor,
                    text: args.text,
                })?)?;
            }
            TelegramCommand::ApproveOutbox(args) => {
                print_json(&ledger.approve_telegram_outbox(&args.outbox_id, &args.actor)?)?;
            }
            TelegramCommand::RecordSent(args) => {
                print_json(
                    &ledger.record_telegram_outbox_sent(&args.outbox_id, &args.receipt_id)?,
                )?;
            }
            TelegramCommand::Outbox(args) => {
                print_json(&ledger.list_telegram_outbox(args.limit)?)?;
            }
            TelegramCommand::Readiness => {
                let cfg = TelegramBotConfig::from_env();
                let cursor = ledger.get_telegram_last_update_id(&cfg.bot_key())?;
                print_json(&json!({
                    "readiness": cfg.readiness(),
                    "last_update_id": cursor
                }))?;
            }
            TelegramCommand::SyncOnce(args) => {
                let mut cfg = TelegramBotConfig::from_env();
                if let Some(actor) = args.auto_approve_actor {
                    cfg.auto_approve_actor = Some(actor);
                }
                if let Some(timeout) = args.poll_timeout_secs {
                    cfg.poll_timeout_seconds = timeout.min(50);
                    cfg.http_timeout_seconds = cfg
                        .http_timeout_seconds
                        .max(cfg.poll_timeout_seconds.saturating_add(5));
                }
                let report = ledger.sync_telegram_once(
                    &cfg,
                    &ReqwestTelegramTransport,
                    args.max_dispatch,
                )?;
                print_json(&report)?;
            }
            TelegramCommand::Daemon(args) => {
                let mut cfg = TelegramBotConfig::from_env();
                if let Some(actor) = args.auto_approve_actor {
                    cfg.auto_approve_actor = Some(actor);
                }
                if let Some(timeout) = args.poll_timeout_secs {
                    cfg.poll_timeout_seconds = timeout.min(50);
                    cfg.http_timeout_seconds = cfg
                        .http_timeout_seconds
                        .max(cfg.poll_timeout_seconds.saturating_add(5));
                }
                let _ = run_telegram_daemon(
                    &mut ledger,
                    &cfg,
                    &ReqwestTelegramTransport,
                    args.poll_interval_ms,
                    args.max_dispatch,
                    args.max_cycles,
                )?;
            }
        },
        Commands::Memory { command } => match command {
            MemoryCommand::Remember(args) => {
                let source_message = args
                    .source_message
                    .unwrap_or_else(|| format!("기억해: {}", args.content));
                print_json(&ledger.remember_explicit(ExplicitMemoryInput {
                    content: args.content,
                    scope: args.scope,
                    project_id: args.project_id,
                    actor: args.actor,
                    source_message,
                    expires_at: args.expires_at,
                })?)?;
            }
            MemoryCommand::Promote(args) => {
                print_json(&ledger.promote_event_memory(AutoMemoryInput {
                    source_event_id: args.source_event_id,
                    kind: args.kind,
                    content: args.content,
                    scope: args.scope,
                    project_id: args.project_id,
                    confidence: args.confidence,
                    verified_by: args.verified_by,
                })?)?;
            }
            MemoryCommand::Revise(args) => {
                print_json(&ledger.revise_memory(MemoryReviseInput {
                    supersedes_memory_id: args.supersedes_memory_id,
                    new_content: args.content,
                    actor: args.actor,
                    verification_status: args.verification_status,
                })?)?;
            }
            MemoryCommand::Query(args) => {
                print_json(&ledger.query_memory(
                    args.scope.as_deref(),
                    args.project_id.as_deref(),
                    args.include_stale,
                )?)?;
            }
        },
        Commands::Recovery { command } => match command {
            RecoveryCommand::AcquireLease(args) => {
                print_json(&ledger.acquire_run_lease(
                    &args.run_id,
                    &args.holder_id,
                    args.ttl_seconds,
                )?)?;
            }
            RecoveryCommand::RenewLease(args) => {
                print_json(&ledger.renew_run_lease(
                    &args.run_id,
                    &args.lease_token,
                    args.ttl_seconds,
                )?)?;
            }
            RecoveryCommand::ReleaseLease(args) => {
                print_json(&ledger.release_run_lease(&args.run_id, &args.lease_token)?)?;
            }
            RecoveryCommand::ReapExpired => {
                print_json(&ledger.reap_expired_leases()?)?;
            }
            RecoveryCommand::RecoverRun(args) => {
                print_json(&ledger.recover_run(&args.run_id, &args.actor)?)?;
            }
        },
        Commands::Artifact { command } => match command {
            ArtifactCommand::Create(args) => {
                let record = ledger.create_artifact(ArtifactInput {
                    run_id: args.run_id,
                    fixture_payload: json!({ "fixture": args.fixture_payload }),
                    test_command: args.test_command,
                    test_exit_code: args.test_exit_code,
                    test_output: args.test_output,
                })?;
                print_json(&record)?;
            }
        },
        Commands::Review { command } => match command {
            ReviewCommand::Create(args) => {
                let rejecting = args.verdict.trim().eq_ignore_ascii_case("reject");
                let rejection = if rejecting {
                    let reason = args
                        .reason
                        .clone()
                        .filter(|r| !r.trim().is_empty())
                        .ok_or_else(|| {
                            CoreError::InvalidState(
                                "--verdict reject needs --reason (D-027 step 3)".to_string(),
                            )
                        })?;
                    let issue_key = args
                        .issue_key
                        .clone()
                        .filter(|k| !k.trim().is_empty())
                        .ok_or_else(|| {
                            CoreError::InvalidState(
                                "--verdict reject needs --issue-key (D-027 step 3)".to_string(),
                            )
                        })?;
                    // Checked before the review is written so a rejection never lands
                    // without its reason.
                    let issue_key = normalize_issue_key(&issue_key)?;
                    Some((reason, issue_key))
                } else {
                    None
                };
                let run = ledger
                    .get_run(&args.run_id)?
                    .ok_or_else(|| CoreError::NotFound(format!("run {}", args.run_id)))?;
                let reviewer = args.reviewer.clone();
                let record = ledger.create_review(ReviewInput {
                    run_id: args.run_id,
                    artifact_id: args.artifact_id,
                    verdict: args.verdict,
                    reviewer: args.reviewer,
                    checked_artifact_hash: args.checked_artifact_hash,
                })?;
                let intervention = match rejection {
                    Some((reason, issue_key)) => {
                        let task = ledger
                            .get_task(&run.task_id)?
                            .ok_or_else(|| CoreError::NotFound(format!("task {}", run.task_id)))?;
                        Some(ledger.record_intervention(InterventionInput {
                            project_id: task.project_id,
                            task_id: Some(run.task_id.clone()),
                            run_id: Some(run.id.clone()),
                            kind: "rejection".to_string(),
                            issue_key,
                            reason,
                            actor: reviewer,
                        })?)
                    }
                    None => None,
                };
                print_json(&json!({ "review": record, "intervention": intervention }))?;
            }
            ReviewCommand::Independent(args) => {
                let record = run_independent_review(
                    &mut ledger,
                    &args.run_id,
                    &LiveReviewers,
                    args.reviewer.as_deref(),
                )?;
                print_json(&record)?;
            }
            ReviewCommand::Show(args) => {
                ledger
                    .get_run(&args.run_id)?
                    .ok_or_else(|| CoreError::NotFound(format!("run {}", args.run_id)))?;
                print_json(&ledger.independent_review_status(&args.run_id)?)?;
            }
            ReviewCommand::Evidence(args) => {
                let subject = load_review_subject(&ledger, &args.run_id)?;
                if let Some(err) = subject.diff_error.as_deref() {
                    return Err(CoreError::InvalidState(format!(
                        "the diff of the recorded commit could not be read from git: {err}"
                    )));
                }
                let evidence = build_review_evidence(&subject.input, "preview", "preview-end");
                println!("{}", evidence.text);
            }
        },
        Commands::Events { command } => match command {
            EventsCommand::List(args) => {
                print_json(&ledger.list_events(args.aggregate_id.as_deref(), args.limit)?)?;
            }
        },
        Commands::Intervention { command } => match command {
            InterventionCommand::Record(args) => {
                let record = ledger.record_intervention(InterventionInput {
                    project_id: args.project_id,
                    task_id: args.task_id,
                    run_id: args.run_id,
                    kind: args.kind,
                    issue_key: args.issue_key,
                    reason: args.reason,
                    actor: args.actor,
                })?;
                print_json(&record)?;
            }
            InterventionCommand::List(args) => {
                print_json(&ledger.list_interventions(args.project_id.as_deref())?)?;
            }
            InterventionCommand::Summary(args) => {
                print_json(&ledger.summarize_interventions(args.project_id.as_deref())?)?;
            }
        },
        Commands::Metrics { command } => match command {
            MetricsCommand::Scorecard(args) => {
                print_json(
                    &ledger.build_metrics_scorecard(args.project_id.as_deref(), args.days)?,
                )?;
            }
            MetricsCommand::Compare(args) => {
                if args.record {
                    print_json(&ledger.record_measurement_comparison(
                        &args.baseline_run,
                        &args.candidate_run,
                        args.label.as_deref(),
                        &args.actor,
                    )?)?;
                } else {
                    print_json(&ledger.compare_runs(
                        &args.baseline_run,
                        &args.candidate_run,
                        args.label.as_deref(),
                    )?)?;
                }
            }
            MetricsCommand::Comparisons(args) => {
                print_json(&ledger.list_measurement_comparisons(args.project_id.as_deref())?)?;
            }
            MetricsCommand::Models(args) => {
                print_json(&ledger.build_model_performance_scorecard(
                    args.project_id.as_deref(),
                    args.employee_id.as_deref(),
                    args.days,
                )?)?;
            }
        },
        Commands::Evolve { command } => match command {
            EvolveCommand::Analyze(args) => {
                if args.create {
                    print_json(&ledger.create_rule_proposals_from_analysis(
                        args.project_id.as_deref(),
                        Some(args.min_count),
                        &args.actor,
                    )?)?;
                } else {
                    print_json(&ledger.analyze_rule_proposals(
                        args.project_id.as_deref(),
                        Some(args.min_count),
                    )?)?;
                }
            }
            EvolveCommand::List(args) => {
                print_json(
                    &ledger
                        .list_rule_proposals(args.project_id.as_deref(), args.status.as_deref())?,
                )?;
            }
            EvolveCommand::Decide(args) => {
                print_json(&ledger.decide_rule_proposal(
                    &args.proposal_id,
                    &args.decision,
                    &args.actor,
                    args.note.as_deref(),
                )?)?;
            }
            EvolveCommand::Apply(args) => {
                print_json(&ledger.apply_rule_proposal(&args.proposal_id, &args.actor)?)?;
            }
            EvolveCommand::ModelAnalyze(args) => {
                let opts = crate::model_feedback::ModelProposalAnalysisOptions {
                    project_id: args.project_id.clone(),
                    employee_id: args.employee_id.clone(),
                    days: args.days,
                    min_samples: Some(args.min_samples),
                    include_council_leads: args.include_council_leads,
                };
                if args.create {
                    print_json(
                        &ledger.create_model_change_proposals_from_analysis(&opts, &args.actor)?,
                    )?;
                } else {
                    print_json(&ledger.analyze_model_change_proposals(&opts)?)?;
                }
            }
            EvolveCommand::ModelList(args) => {
                print_json(&ledger.list_model_change_proposals(
                    args.status.as_deref(),
                    args.employee_id.as_deref(),
                )?)?;
            }
            EvolveCommand::ModelApproveApply(args) => {
                print_json(&ledger.approve_and_apply_model_change_proposal(
                    &args.proposal_id,
                    &args.actor,
                    args.note.as_deref(),
                )?)?;
            }
            EvolveCommand::ModelReject(args) => {
                print_json(&ledger.reject_model_change_proposal(
                    &args.proposal_id,
                    &args.actor,
                    args.note.as_deref(),
                )?)?;
            }
            EvolveCommand::ModelRollback(args) => {
                print_json(&ledger.rollback_model_change_proposal(
                    &args.proposal_id,
                    &args.actor,
                    args.note.as_deref(),
                )?)?;
            }
        },
        Commands::Provider { .. } => unreachable!("provider is handled before opening the ledger"),
        Commands::Serve(_) => unreachable!("serve is handled before opening the ledger"),
        Commands::Demo => run_demo(&mut ledger)?,
        Commands::Probe(_) => unreachable!("probe is handled before opening the ledger"),
    }
    Ok(0)
}

fn run_probe(args: &ProbeArgs) -> CoreResult<i32> {
    let selection = ProbeSelection::parse(&args.only)
        .ok_or_else(|| CoreError::InvalidState(format!("unknown probe selection {}", args.only)))?;
    let results = if selection == ProbeSelection::All {
        run_all()
    } else {
        vec![run_selected(selection)]
    };
    let exit_code = strict_exit_code(results.iter().map(|result| result.status));
    for result in results {
        println!("{}", result.to_json());
    }
    Ok(if args.strict_exit { exit_code } else { 0 })
}

fn run_provider(command: &ProviderCommand) -> CoreResult<i32> {
    match command {
        ProviderCommand::Readiness(args) => {
            let mut readiness = Vec::new();
            let all = matches!(args.only, ProviderSelectionArg::All);
            if all || matches!(args.only, ProviderSelectionArg::Fixture) {
                readiness.push(FixtureProvider.readiness());
            }
            if all || matches!(args.only, ProviderSelectionArg::Codex) {
                readiness.push(CodexExecAdapter::from_env_with_model("gpt-6.1-sol").readiness());
            }
            if all || matches!(args.only, ProviderSelectionArg::Claude) {
                readiness.push(ClaudeCliAdapter::claude_from_env().readiness());
            }
            if all || matches!(args.only, ProviderSelectionArg::Gemini) {
                readiness.push(GeminiCliAdapter::gemini_from_env().readiness());
            }
            if all || matches!(args.only, ProviderSelectionArg::Deepseek) {
                readiness.push(InferHubAdapter::deepseek_from_env().readiness());
            }
            if all || matches!(args.only, ProviderSelectionArg::Kimi) {
                readiness.push(InferHubAdapter::kimi_from_env().readiness());
            }
            print_json(&readiness)?;
        }
        ProviderCommand::Catalog => {
            print_json(&provider_catalog())?;
        }
    }
    Ok(0)
}

fn run_demo(ledger: &mut Ledger) -> CoreResult<()> {
    let project = ledger.init_project(ProjectInput {
        project_id: Some("demo-project".to_string()),
        name: "V2 Core Demo".to_string(),
        repository_root: ".".to_string(),
        base_branch: "main".to_string(),
        development_branch: "codex/v2-demo".to_string(),
        summary: "deterministic Gate A flow".to_string(),
        objective: "validate the local development workflow".to_string(),
        scope: vec!["Rust CLI".to_string(), "SQLite ledger".to_string()],
        prohibited_scope: vec!["main merge".to_string(), "external provider".to_string()],
        constraints: vec!["single PC".to_string(), "fixture Council".to_string()],
        acceptance: vec!["cargo test".to_string(), "review passes".to_string()],
    })?;
    ledger.seed_employee(EmployeeInput {
        employee_id: "unassigned-dev".to_string(),
        display_name: "미배정 개발 직원".to_string(),
        default_provider: "fixture".to_string(),
        default_model_id: "fixture-model".to_string(),
        default_reasoning_effort: "standard".to_string(),
        capabilities: vec!["development".to_string(), "testing".to_string()],
        availability: "available".to_string(),
    })?;
    let task = ledger.create_task(TaskInput {
        project_id: project.id.clone(),
        goal_version_id: None,
        origin: "demo".to_string(),
        request_hash: Some("demo-request-v1".to_string()),
        title: "Run the Gate A fixture flow".to_string(),
        description: "Exercise Council, Run, Artifact, Review and Goal Version".to_string(),
        policy_state: "auto_allowed".to_string(),
    })?;
    let agree = ledger.run_council(&task.id, FixtureMode::Agree)?;
    let disagree = ledger.run_council(&task.id, FixtureMode::Disagree)?;
    let run = ledger.create_run(RunInput {
        task_id: task.id.clone(),
        employee_id: "unassigned-dev".to_string(),
        parent_run_id: None,
        provider_override: Some("fixture".to_string()),
        model_override: Some("fixture-model".to_string()),
        reasoning_override: Some("standard".to_string()),
    })?;
    let artifact = ledger.create_artifact(ArtifactInput {
        run_id: run.id.clone(),
        fixture_payload: json!({ "task_id": task.id, "changed_files": ["v2/fixture-artifact.json"] }),
        test_command: "fixture-test".to_string(),
        test_exit_code: 0,
        test_output: "fixture test passed".to_string(),
    })?;
    let review = ledger.create_review(ReviewInput {
        run_id: run.id,
        artifact_id: artifact.id,
        verdict: "pass".to_string(),
        reviewer: "fixture-reviewer".to_string(),
        checked_artifact_hash: None,
    })?;
    let goal_v2 = ledger.revise_goal(GoalRevisionInput {
        project_id: project.id.clone(),
        change_type: GoalChangeKind::Superseding,
        objective: Some("validate the revised local workflow".to_string()),
        scope: None,
        prohibited_scope: None,
        constraints: None,
        acceptance: None,
    })?;
    let events = ledger.list_events(None, 200)?;
    println!("demo project={}", project.id);
    println!(
        "demo goal_v1={}",
        project.active_goal_version_id.unwrap_or_default()
    );
    println!("demo council_agree={}", agree.id);
    println!("demo council_disagree={}", disagree.id);
    println!("demo review={} verdict={}", review.id, review.verdict);
    println!("demo goal_v2={} active={}", goal_v2.id, goal_v2.is_active);
    for event in events {
        println!("event {} {}", event.event_type, event.event_id);
    }
    Ok(())
}

fn optional_values(values: Vec<String>) -> Option<Vec<String>> {
    (!values.is_empty()).then_some(values)
}

/// Reads a Worker guide file as UTF-8, without a leading byte-order mark.
fn read_guide_file(path: &std::path::Path) -> CoreResult<String> {
    let text = std::fs::read_to_string(path).map_err(|err| {
        CoreError::InvalidState(format!(
            "could not read guide file {}: {err}",
            path.display()
        ))
    })?;
    Ok(text.trim_start_matches('\u{feff}').to_string())
}

fn print_json<T: serde::Serialize>(value: &T) -> CoreResult<()> {
    println!("{}", serde_json::to_string_pretty(value)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guide_file_is_read_as_utf8_without_its_byte_order_mark() {
        let directory = tempfile::tempdir().expect("temp directory");
        let path = directory.path().join("guide.md");
        std::fs::write(&path, "\u{feff}- 규칙 하나\n").expect("write");
        assert_eq!(read_guide_file(&path).expect("read"), "- 규칙 하나\n");

        let missing = read_guide_file(&directory.path().join("none.md")).expect_err("missing");
        assert!(missing.to_string().contains("could not read guide file"));
    }
}
