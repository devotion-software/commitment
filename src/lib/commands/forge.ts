import { invoke } from '@tauri-apps/api/core';
import type {
  CiStatus,
  FileDiff,
  MergeMethod,
  PullRequest,
  Review,
  ReviewComment,
} from '$lib/types';

export function hasForge(path: string): Promise<boolean> {
  return invoke<boolean>('has_forge', { path });
}

export function listPullRequests(path: string): Promise<PullRequest[]> {
  return invoke<PullRequest[]>('list_pull_requests', { path });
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
