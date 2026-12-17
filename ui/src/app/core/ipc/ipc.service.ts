import { Injectable } from '@angular/core';
import { invoke, isTauri, type InvokeArgs } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';

import type { AccountRepo } from './bindings/AccountRepo';
import type { AppError } from './bindings/AppError';
import type { AppInfo } from './bindings/AppInfo';
import type { Capabilities } from './bindings/Capabilities';
import type { AskpassRequest } from './bindings/AskpassRequest';
import type { CommitIdentity } from './bindings/CommitIdentity';
import type { CommitSettings } from './bindings/CommitSettings';
import type { ConfigEntry } from './bindings/ConfigEntry';
import type { GitSetup } from './bindings/GitSetup';
import type { GraphFilter } from './bindings/GraphFilter';
import type { NetInfo } from './bindings/NetInfo';
import type { NetProbe } from './bindings/NetProbe';
import type { CommitStat } from './bindings/CommitStat';
import type { DeviceCode } from './bindings/DeviceCode';
import type { CommitDetails } from './bindings/CommitDetails';
import type { ForgeAccount } from './bindings/ForgeAccount';
import type { ForgeRepo } from './bindings/ForgeRepo';
import type { Instance } from './bindings/Instance';
import type { Blame } from './bindings/Blame';
import type { FileCommit } from './bindings/FileCommit';
import type { FileDiff } from './bindings/FileDiff';
import type { HunkAction } from './bindings/HunkAction';
import type { Issue } from './bindings/Issue';
import type { MyWork } from './bindings/MyWork';
import type { RateLimit } from './bindings/RateLimit';
import type { Comparison } from './bindings/Comparison';
import type { CreatedPull } from './bindings/CreatedPull';
import type { MergeMethod } from './bindings/MergeMethod';
import type { MergePreview } from './bindings/MergePreview';
import type { NewPull } from './bindings/NewPull';
import type { NewReview } from './bindings/NewReview';
import type { PullOptions } from './bindings/PullOptions';
import type { PrHead } from './bindings/PrHead';
import type { PullRequest } from './bindings/PullRequest';
import type { PullView } from './bindings/PullView';
import type { ReviewEvent } from './bindings/ReviewEvent';
import type { ReviewThread } from './bindings/ReviewThread';
import type { IssueOptions } from './bindings/IssueOptions';
import type { IssueState } from './bindings/IssueState';
import type { NewIssue } from './bindings/NewIssue';
import type { JobEvent } from './bindings/JobEvent';
import type { JobLog } from './bindings/JobLog';
import type { PendingOp } from './bindings/PendingOp';
import type { PipelineJob } from './bindings/PipelineJob';
import type { PipelineRun } from './bindings/PipelineRun';
import type { PlanCommit } from './bindings/PlanCommit';
import type { PurgeBackup } from './bindings/PurgeBackup';
import type { PurgeCleanup } from './bindings/PurgeCleanup';
import type { PurgeOutcome } from './bindings/PurgeOutcome';
import type { PurgePreview } from './bindings/PurgePreview';
import type { RebaseStep } from './bindings/RebaseStep';
import type { RepoChanged } from './bindings/RepoChanged';
import type { RepoStatus } from './bindings/RepoStatus';
import type { RepoSummary } from './bindings/RepoSummary';
import type { ResetMode } from './bindings/ResetMode';
import type { SearchHit } from './bindings/SearchHit';
import type { StashAction } from './bindings/StashAction';
import type { Submodule } from './bindings/Submodule';
import type { UndoState } from './bindings/UndoState';
import type { Worktree } from './bindings/Worktree';

/**
 * Comandos do núcleo Rust: nome → argumentos e retorno. Toda chamada passa por
 * aqui; nenhum componente usa `invoke` direto.
 */
interface R {
  repo: number;
}
type None = Record<string, never>;

interface Commands {
  app_info: { args: None; result: AppInfo };
  startup_repo: { args: None; result: string | null };
  repo_open: { args: { path: string }; result: RepoSummary };
  repo_close: { args: R; result: void };
  repo_refresh: { args: R; result: RepoSummary };
  trust_repo: { args: { path: string }; result: void };
  untrust_repo: { args: { path: string }; result: void };
  is_trusted: { args: { path: string }; result: boolean };
  trusted_repos: { args: None; result: string[] };
  repo_init: { args: { path: string; branch?: string }; result: RepoSummary };
  git_setup: { args: None; result: GitSetup };
  repo_config: { args: R; result: ConfigEntry[] };
  repo_config_set: { args: R & { key: string; value: string | null }; result: void };
  ssh_public_keys: { args: None; result: string[] };
  network_configure: {
    args: { mode: string; url: string; noProxy: string; timeoutSecs: number };
    result: NetInfo;
  };
  cert_add: { args: { path: string }; result: NetInfo };
  cert_remove: { args: { name: string }; result: NetInfo };
  network_test: { args: { hosts: string[] }; result: NetProbe[] };
  undo_state: { args: R; result: UndoState };
  undo: { args: R; result: UndoState };
  redo: { args: R; result: UndoState };
  job_cancel: { args: { id: number }; result: boolean };
  repo_clone: {
    args: {
      url: string;
      dest: string;
      submodules?: boolean;
      shallow?: boolean;
      branch?: string;
    };
    result: RepoSummary;
  };
  /** Bytes no formato de `arauto_repo::wire`; decodificar com `decodeWindow`. */
  graph_window: { args: R & { start: number; count: number }; result: ArrayBuffer };
  graph_search: { args: R & { query: string }; result: SearchHit[] };
  graph_index_of: { args: R & { id: string }; result: number | null };
  set_graph_filter: { args: R & { filter: GraphFilter }; result: RepoSummary };
  repo_status: { args: R; result: RepoStatus };
  file_diff: { args: R & { path: string; staged: boolean; untracked: boolean }; result: FileDiff };
  file_blob: { args: R & { rev: string; path: string }; result: ArrayBuffer };
  commit_diff: { args: R & { commit: string }; result: FileDiff[] };
  commit_stats: { args: R & { ids: string[] }; result: CommitStat[] };
  commit_details: { args: R & { commit: string }; result: CommitDetails };
  file_history: { args: R & { path: string; limit: number }; result: FileCommit[] };
  file_blame: { args: R & { path: string; commit?: string }; result: Blame };
  commit_file_diff: { args: R & { commit: string; path: string }; result: FileDiff | null };
  last_commit_message: { args: R; result: string };
  apply_lines: {
    args: R & { path: string; index: number; header: string; lines: number[]; action: HunkAction };
    result: void;
  };
  apply_hunk: {
    args: R & { path: string; index: number; header: string; action: HunkAction };
    result: void;
  };
  stage_paths: { args: R & { paths: string[] }; result: void };
  unstage_paths: { args: R & { paths: string[] }; result: void };
  discard_paths: { args: R & { tracked: string[]; untracked: string[] }; result: void };
  ignore_pattern: { args: R & { pattern: string }; result: void };
  commit: {
    args: R & {
      message: string;
      amend: boolean;
      sign: boolean | null;
      verify?: boolean;
      identity?: CommitIdentity;
    };
    result: void;
  };
  commit_settings: { args: R; result: CommitSettings };
  conflict_file: { args: R & { path: string }; result: string };
  merge_preview: { args: R & { ours: string; theirs: string }; result: MergePreview };
  read_worktree_file: { args: R & { path: string }; result: string };
  write_worktree_file: { args: R & { path: string; contents: string }; result: void };
  rebase_plan: { args: R & { onto: string }; result: PlanCommit[] };
  rebase_interactive: { args: R & { onto: string; steps: RebaseStep[] }; result: void };
  resolve_conflict: { args: R & { path: string; content: string }; result: void };
  checkout: { args: R & { branch: string }; result: void };
  checkout_remote: { args: R & { branch: string }; result: void };
  checkout_detached: { args: R & { rev: string }; result: void };
  worktrees: { args: R; result: Worktree[] };
  worktree_add: {
    args: R & { path: string; branch: string; new_branch: boolean };
    result: void;
  };
  worktree_remove: { args: R & { path: string; force: boolean }; result: void };
  worktree_prune: { args: R; result: void };
  create_branch: { args: R & { name: string; start: string; switch: boolean }; result: void };
  rename_branch: { args: R & { old: string; new: string }; result: void };
  delete_branch: { args: R & { name: string; force: boolean }; result: void };
  delete_remote_branch: { args: R & { name: string }; result: void };
  merge: { args: R & { rev: string }; result: void };
  repo_forge: { args: R; result: ForgeRepo | null };
  forge_account: { args: { host: string }; result: ForgeAccount | null };
  detect_instance: { args: { url: string }; result: Instance };
  forge_login: { args: { host: string; token: string }; result: ForgeAccount };
  forge_logout: { args: { host: string }; result: void };
  forge_repos: { args: { host: string }; result: AccountRepo[] };
  forge_device_start: { args: None; result: DeviceCode };
  forge_device_wait: { args: None; result: ForgeAccount };
  forge_device_cancel: { args: None; result: void };
  forge_issues: { args: R & { issueState: IssueState; mine: boolean }; result: Issue[] };
  forge_issue_options: { args: R; result: IssueOptions };
  forge_issue_assign: { args: R & { number: number }; result: Issue };
  forge_issue_create: { args: R & { issue: NewIssue }; result: Issue };
  forge_pulls: { args: R & { prState: IssueState }; result: PullRequest[] };
  forge_pr_heads: { args: R; result: PrHead[] };
  forge_pull: { args: R & { number: number }; result: PullView };
  forge_pull_options: { args: R; result: PullOptions };
  forge_pull_compare: { args: R & { base: string; head: string }; result: Comparison };
  forge_pull_create: { args: R & { pull: NewPull }; result: CreatedPull };
  forge_pull_comment: { args: R & { number: number; body: string }; result: void };
  forge_pull_review: {
    args: R & { number: number; event: ReviewEvent; body: string };
    result: void;
  };
  forge_runs: { args: R; result: PipelineRun[] };
  forge_run_jobs: { args: R & { run: number }; result: PipelineJob[] };
  forge_job_log: { args: R & { job: number }; result: JobLog };
  forge_run_cancel: { args: R & { run: number }; result: void };
  forge_run_rerun_failed: { args: R & { run: number }; result: void };
  forge_job_rerun: { args: R & { job: number }; result: void };
  forge_pull_merge: {
    args: R & { number: number; method: MergeMethod; deleteBranch: string | null };
    result: void;
  };
  forge_pull_threads: { args: R & { number: number }; result: ReviewThread[] };
  forge_pull_review_submit: { args: R & { number: number; review: NewReview }; result: void };
  forge_pull_reply: {
    args: R & { number: number; commentId: number; body: string };
    result: void;
  };
  forge_pull_resolve: { args: R & { threadId: string; resolved: boolean }; result: void };
  forge_pull_auto_merge: {
    args: R & { number: number; method: MergeMethod | null };
    result: void;
  };
  forge_my_work: { args: { host: string }; result: MyWork };
  forge_capabilities: { args: R; result: Capabilities };
  history_purge_preview: { args: R & { path: string }; result: PurgePreview };
  history_purge: { args: R & { path: string; confirm: string }; result: PurgeOutcome };
  history_purge_backups: { args: R; result: PurgeBackup[] };
  history_purge_undo: { args: R & { backup: string }; result: void };
  history_purge_cleanup: { args: R & { backup: string }; result: PurgeCleanup };
  history_purge_push: { args: R & { branch: string; remote: string }; result: void };
  history_purge_untrack: { args: R & { path: string }; result: void };
  fetch_pull: { args: R & { remote: string; number: number }; result: void };
  merge_into: {
    args: R & { target: string; source: string; noFf: boolean; push: boolean };
    result: void;
  };
  rebase: { args: R & { onto: string }; result: void };
  cherry_pick: { args: R & { rev: string }; result: void };
  revert: { args: R & { rev: string }; result: void };
  reset: { args: R & { rev: string; mode: ResetMode }; result: void };
  resolve_pending: { args: R & { op: PendingOp; abort: boolean }; result: void };
  stash_push: { args: R & { message: string; includeUntracked: boolean }; result: void };
  stash_action: { args: R & { index: number; action: StashAction }; result: void };
  create_tag: { args: R & { name: string; rev: string; message: string }; result: void };
  delete_tag: { args: R & { name: string }; result: void };
  push_tag: { args: R & { remote: string; name: string }; result: void };
  fetch: { args: R & { prune?: boolean }; result: void };
  pull: { args: R; result: void };
  submodules: { args: R; result: Submodule[] };
  submodule_update: { args: R & { paths: string[]; init: boolean }; result: void };
  lfs_file: { args: R & { path: string }; result: boolean };
  lfs_pull: { args: R; result: void };
  lfs_track: { args: R & { pattern: string }; result: void };
  push: { args: R & { forceWithLease: boolean }; result: void };
  paths_missing: { args: { paths: string[] }; result: string[] };
  askpass_reply: { args: { id: number; answer: string | null }; result: boolean };
}

/** Eventos emitidos pelo núcleo Rust: nome → carga. */
interface Events {
  'job://event': JobEvent;
  'repo://changed': RepoChanged;
  'forge://rate-limit': RateLimit;
  'askpass://request': AskpassRequest;
  'askpass://close': number;
}

export class IpcError extends Error {
  constructor(readonly error: AppError) {
    super(error.message);
  }
}

@Injectable({ providedIn: 'root' })
export class IpcService {
  /** `false` quando a interface roda num navegador comum (ng serve sem o Tauri). */
  readonly available = isTauri();

  async call<C extends keyof Commands>(
    command: C,
    args?: Commands[C]['args'] & InvokeArgs,
  ): Promise<Commands[C]['result']> {
    try {
      return await invoke<Commands[C]['result']>(command, args);
    } catch (e) {
      throw isAppError(e) ? new IpcError(e) : e;
    }
  }

  on<E extends keyof Events>(event: E, handler: (payload: Events[E]) => void): Promise<UnlistenFn> {
    return listen<Events[E]>(event, (e) => handler(e.payload));
  }
}

function isAppError(e: unknown): e is AppError {
  return typeof e === 'object' && e !== null && 'code' in e && 'message' in e;
}
