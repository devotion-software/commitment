import { invoke } from './invoke';
import type {
  CiJob,
  CiRun,
  CiStatus,
  FileDiff,
  MergeMethod,
  MyPullRequests,
  PrDetails,
  PrState,
  PullRequest,
  Review,
  ReviewComment,
} from '$lib/types';

export function hasForge(path: string): Promise<boolean> {
  return invoke<boolean>('has_forge', { path });
}

export function listPullRequests(path: string, state: PrState = 'open'): Promise<PullRequest[]> {
  return invoke<PullRequest[]>('list_pull_requests', { path, state });
}

/** One page of pull requests, and where the next starts (null: no more). */
export interface PullRequestPage {
  items: PullRequest[];
  next: string | null;
}

/** One page of merged or closed pull requests, maybe searched on the forge;
 *  `cursor` is the previous page's `next`. */
export function listPullRequestPage(
  path: string,
  state: PrState,
  query = '',
  cursor: string | null = null,
): Promise<PullRequestPage> {
  return invoke<PullRequestPage>('list_pull_request_page', { path, state, query, cursor });
}

/** An image from a pull request's comments, as a `data:` URL (signed in where
 *  the forge needs it). */
export function fetchForgeImage(path: string, url: string): Promise<{ dataUrl: string }> {
  return invoke<{ dataUrl: string }>('fetch_forge_image', { path, url });
}

export function getPrDetails(path: string, number: number): Promise<PrDetails> {
  return invoke<PrDetails>('get_pr_details', { path, number });
}

export function resolvePrThread(
  path: string,
  number: number,
  threadId: string,
  resolved: boolean,
): Promise<void> {
  return invoke('resolve_pr_thread', { path, number, threadId, resolved });
}

export function replyPrThread(
  path: string,
  number: number,
  threadId: string,
  body: string,
): Promise<void> {
  return invoke('reply_pr_thread', { path, number, threadId, body });
}

/** Approve, request changes or comment, as a review. */
export function submitPrReview(
  path: string,
  number: number,
  verdict: import('$lib/types').ReviewVerdict,
  body: string,
): Promise<void> {
  return invoke('submit_review', { path, number, verdict, body });
}

/** Close a pull request without merging (`open` false), or reopen it. */
export function setPrOpen(path: string, number: number, open: boolean): Promise<void> {
  return invoke('set_pr_open', { path, number, open });
}

/** Take a pull request out of draft. */
export function markPrReady(path: string, number: number): Promise<void> {
  return invoke('mark_pr_ready', { path, number });
}

/** Merge a pull request by itself once its checks pass (`on`), or stop that. */
export function setPrAutoMerge(
  path: string,
  number: number,
  method: MergeMethod,
  on: boolean,
): Promise<void> {
  return invoke('set_pr_auto_merge', { path, number, method, on });
}

export function requestPrReview(path: string, number: number, reviewers: string[]): Promise<void> {
  return invoke('request_pr_review', { path, number, reviewers });
}

export function rerunPrChecks(path: string, number: number, headRef: string): Promise<void> {
  return invoke('rerun_pr_checks', { path, number, headRef });
}

export function getPrDiff(path: string, number: number): Promise<FileDiff[]> {
  return invoke<FileDiff[]>('get_pr_diff', { path, number });
}

/** Recent CI runs (GitHub Actions / GitLab pipelines), on `branch` if given. */
export function listCiRuns(path: string, branch: string | null): Promise<CiRun[]> {
  return invoke<CiRun[]>('list_ci_runs', { path, branch });
}

export function listCiJobs(path: string, runId: string): Promise<CiJob[]> {
  return invoke<CiJob[]>('list_ci_jobs', { path, runId });
}

/** A job's log as plain text (colours stripped). */
export function getCiJobLog(path: string, jobId: string): Promise<string> {
  return invoke<string>('get_ci_job_log', { path, jobId });
}

/** Run a CI run again: its failed jobs only, or all of it. */
export function rerunCiRun(path: string, runId: string, failedOnly: boolean): Promise<void> {
  return invoke('rerun_ci_run', { path, runId, failedOnly });
}

export function getCiStatus(path: string, gitRef: string): Promise<CiStatus> {
  return invoke<CiStatus>('get_ci_status', { path, gitRef });
}

export function getPrComments(path: string, number: number): Promise<ReviewComment[]> {
  return invoke<ReviewComment[]>('get_pr_comments', { path, number });
}

export function getPrReviews(path: string, number: number): Promise<Review[]> {
  return invoke<Review[]>('get_pr_reviews', { path, number });
}

export function postPrComment(path: string, number: number, body: string): Promise<void> {
  return invoke('post_pr_comment', { path, number, body });
}

export function mergePr(path: string, number: number, method: MergeMethod): Promise<void> {
  return invoke('merge_pr', { path, number, method });
}

export function createPr(
  path: string,
  title: string,
  body: string,
  source: string,
  target: string,
  draft = false,
): Promise<PullRequest> {
  return invoke<PullRequest>('create_pr', { path, title, body, source, target, draft });
}

/** Your open pull requests, and ones waiting for your review, across every
 *  saved repository — with your own ones' checks. */
export function myPullRequests(): Promise<MyPullRequests> {
  return invoke<MyPullRequests>('my_pull_requests');
}

/** A repository on a forge that one of your accounts can reach. */
export interface RemoteRepo {
  /** User, organisation, group (`group/sub`) or workspace. */
  owner: string;
  name: string;
  fullName: string;
  description: string | null;
  private: boolean;
  httpsUrl: string;
  sshUrl: string;
  webUrl: string;
  /** ISO-8601 time of its last push / activity. */
  updatedAt: string | null;
}

/** Every repository the account can reach, most recently active first. */
/** Make a new, empty repository on a linked GitHub account (Publish to
 *  GitHub…). */
export function createForgeRepo(input: {
  accountId: string;
  name: string;
  private: boolean;
  description: string | null;
}): Promise<RemoteRepo> {
  return invoke<RemoteRepo>('create_forge_repo', input);
}

export function listAccountRepos(accountId: string): Promise<RemoteRepo[]> {
  return invoke<RemoteRepo[]>('list_account_repos', { accountId });
}
