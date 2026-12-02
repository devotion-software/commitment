import { invoke } from '@tauri-apps/api/core';
import type {
  CiStatus,
  FileDiff,
  MergeMethod,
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

export function requestPrReview(path: string, number: number, reviewers: string[]): Promise<void> {
  return invoke('request_pr_review', { path, number, reviewers });
}

export function rerunPrChecks(path: string, number: number, headRef: string): Promise<void> {
  return invoke('rerun_pr_checks', { path, number, headRef });
}

export function getPrDiff(path: string, number: number): Promise<FileDiff[]> {
  return invoke<FileDiff[]>('get_pr_diff', { path, number });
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
): Promise<PullRequest> {
  return invoke<PullRequest>('create_pr', { path, title, body, source, target });
}
