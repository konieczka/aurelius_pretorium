// The Forum's GitHub side: what the backend's gh_forum returns (GraphQL nodes, as GitHub names them), and the actions,
// each a fixed gh argument list. Text a person typed only ever goes to gh on stdin.
import { invoke } from "@tauri-apps/api/core";

export type GhLabel = { name: string; color: string };
type Nodes<T> = { nodes: T[] };
/** A list GitHub cut at a page: `totalCount` says how many there are in all. */
type Page<T> = Nodes<T> & { totalCount: number };
export type GhPull = {
  number: number;
  title: string;
  state: "OPEN" | "CLOSED" | "MERGED";
  isDraft: boolean;
  url: string;
  createdAt: string;
  updatedAt: string;
  mergedAt: string | null;
  author: { login: string } | null;
  headRefName: string;
  baseRefName: string;
  headRefOid: string;
  mergeable: "MERGEABLE" | "CONFLICTING" | "UNKNOWN";
  reviewDecision: "APPROVED" | "CHANGES_REQUESTED" | "REVIEW_REQUIRED" | null;
  additions: number;
  deletions: number;
  changedFiles: number;
  labels: Nodes<GhLabel>;
  comments: { totalCount: number };
  commits: Nodes<{ commit: { statusCheckRollup: { state: string } | null } }>;
};
export type GhIssue = {
  number: number;
  title: string;
  state: "OPEN" | "CLOSED";
  stateReason: "COMPLETED" | "NOT_PLANNED" | "REOPENED" | null;
  url: string;
  createdAt: string;
  updatedAt: string;
  author: { login: string } | null;
  labels: Nodes<GhLabel>;
  assignees: Nodes<{ login: string }>;
  comments: { totalCount: number };
};
export type GhRepo = {
  nameWithOwner: string;
  url: string;
  viewerPermission: string;
  defaultBranchRef: { name: string } | null;
  open: Page<GhPull>;
  done: Page<GhPull>;
  openIssues: Page<GhIssue>;
  doneIssues: Page<GhIssue>;
};
/** The backend's SyncState (github.rs). */
export type GhState = "live" | "stale" | "noauth" | "nogh" | "none" | "limited";
export type GhView = { state: GhState; message: string; remote: { name: string; host: string; slug: string } | null; data: GhRepo | null; fetchedAt: number; limitedUntil: number };

/** Whether GitHub can be written to now: not while offline, signed out or without gh. */
export const writable = (v: GhView | null) => v?.state === "live" || v?.state === "limited";
/** Why writing is off, for a disabled button's title. */
export const whyReadOnly = (v: GhView | null) => (writable(v) ? "" : "Offline or signed out: GitHub is read-only until it's back");

export const ghForum = (repo: string, force = false) => invoke<GhView>("gh_forum", { repo, force, background: !document.hasFocus() });
export const gh = (repo: string, args: string[], input?: string) => invoke<string>("gh", { repo, args, input: input ?? null });

/** The sync line under the tabs. */
export function syncLine(v: GhView | null, now = Date.now()): { tone: "ok" | "warn" | "bad"; text: string } {
  if (!v) return { tone: "warn", text: "Connecting to GitHub…" };
  const where = v.remote ? (v.remote.host === "github.com" ? v.remote.slug : `${v.remote.host}/${v.remote.slug}`) : "";
  const at = v.fetchedAt ? new Date(v.fetchedAt).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" }) : "";
  switch (v.state) {
    case "live": {
      const s = Math.max(0, Math.round((now - v.fetchedAt) / 1000));
      return { tone: "ok", text: `${where} · ${v.fetchedAt ? (s < 60 ? "up to date" : `changed ${ago(v.fetchedAt, now)} ago`) : "up to date"}` };
    }
    case "limited": {
      const until = v.limitedUntil > now ? ` until ${new Date(v.limitedUntil).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}` : "";
      return { tone: "warn", text: `${where} · GitHub's rate limit is low: checking every 2 minutes${until}` };
    }
    case "stale":
      return { tone: "warn", text: `${where} · offline${at ? `, showing what was there at ${at}` : ""}${v.message ? ` (${v.message})` : ""}` };
    case "noauth":
      return { tone: "bad", text: "gh isn't signed in: click to sign in" };
    case "nogh":
      return { tone: "bad", text: "gh isn't installed: brew install gh. Local still works." };
    case "none":
      return { tone: "warn", text: "No GitHub remote: only Local is available" };
  }
}

export function ago(t: string | number, now = Date.now()) {
  const s = Math.max(0, (now - (typeof t === "number" ? t : Date.parse(t))) / 1000);
  if (s < 60) return "just now";
  if (s < 3600) return `${Math.floor(s / 60)} min`;
  if (s < 86400) return `${Math.floor(s / 3600)} h`;
  return `${Math.floor(s / 86400)} d`;
}

/** A PR's checks, as one word: from the head commit's rollup. */
export function checksOf(p: GhPull): { state: "passed" | "failed" | "running"; label: string } | null {
  const s = p.commits.nodes[0]?.commit.statusCheckRollup?.state;
  if (!s) return null;
  if (s === "SUCCESS") return { state: "passed", label: "Checks passed" };
  if (s === "PENDING" || s === "EXPECTED") return { state: "running", label: "Checks running" };
  return { state: "failed", label: "Checks failed" };
}

export function reviewOf(p: GhPull): string | null {
  if (p.isDraft) return "Draft";
  return p.reviewDecision === "APPROVED" ? "Approved" : p.reviewDecision === "CHANGES_REQUESTED" ? "Changes requested" : p.reviewDecision === "REVIEW_REQUIRED" ? "Review required" : null;
}

/** A label's text color on its own GitHub color: dark on light labels, light on dark. */
export function labelInk(hex: string) {
  const n = parseInt(hex, 16);
  const [r, g, b] = [(n >> 16) & 255, (n >> 8) & 255, n & 255];
  return 0.299 * r + 0.587 * g + 0.114 * b > 150 ? "#1f2328" : "#ffffff";
}

export type MergeHow = "merge" | "squash" | "rebase";

// ---- actions: every one a fixed argv; bodies on stdin ----
export const act = {
  issueCreate: (repo: string, title: string, body: string) => gh(repo, ["issue", "create", "--title", title, "--body-file", "-"], body),
  pullCreate: (repo: string, head: string, base: string, title: string, body: string, draft: boolean) =>
    gh(repo, ["pr", "create", "--head", head, "--base", base, "--title", title, "--body-file", "-", ...(draft ? ["--draft"] : [])], body),
  comment: (repo: string, kind: "issue" | "pr", n: number, body: string) => gh(repo, [kind, "comment", String(n), "--body-file", "-"], body),
  close: (repo: string, kind: "issue" | "pr", n: number, notPlanned = false) =>
    gh(repo, [kind, "close", String(n), ...(kind === "issue" ? ["--reason", notPlanned ? "not planned" : "completed"] : [])]),
  reopen: (repo: string, kind: "issue" | "pr", n: number) => gh(repo, [kind, "reopen", String(n)]),
  review: (repo: string, n: number, how: "approve" | "request-changes" | "comment", body: string) => gh(repo, ["pr", "review", String(n), `--${how}`, "--body-file", "-"], body),
  ready: (repo: string, n: number, undo = false) => gh(repo, ["pr", "ready", String(n), ...(undo ? ["--undo"] : [])]),
  merge: (repo: string, n: number, how: MergeHow, deleteBranch: boolean, auto = false) =>
    gh(repo, ["pr", "merge", String(n), `--${how}`, ...(deleteBranch ? ["--delete-branch"] : []), ...(auto ? ["--auto"] : [])]),
  /** Labels and assignees: each change one flag, so only what moved is sent. */
  edit: (repo: string, kind: "issue" | "pr", n: number, change: { addLabels?: string[]; removeLabels?: string[]; addAssignees?: string[]; removeAssignees?: string[] }) =>
    gh(repo, [
      kind,
      "edit",
      String(n),
      ...(change.addLabels ?? []).flatMap((l) => ["--add-label", l]),
      ...(change.removeLabels ?? []).flatMap((l) => ["--remove-label", l]),
      ...(change.addAssignees ?? []).flatMap((a) => ["--add-assignee", a]),
      ...(change.removeAssignees ?? []).flatMap((a) => ["--remove-assignee", a]),
    ]),
  /** A comment on one line of a PR's diff: gh has no subcommand, so one review through the API, its JSON on stdin. */
  lineComment: (repo: string, slug: string, n: number, commit: string, path: string, line: number, body: string) =>
    gh(repo, ["api", "--method", "POST", `repos/${slug}/pulls/${n}/reviews`, "--input", "-"], JSON.stringify({ commit_id: commit, event: "COMMENT", comments: [{ path, line, side: "RIGHT", body }] })),
  develop: (repo: string, n: number, name: string, base: string) => gh(repo, ["issue", "develop", String(n), "--name", name, "--base", base]),
  rerunFailed: (repo: string, runId: string) => gh(repo, ["run", "rerun", runId, "--failed"]),
};

/** One item's page: body, comments, reviews and checks, read when it's opened. */
export type GhComment = { author: { login: string } | null; body: string; createdAt: string; state?: string };
export type GhCheck = { name?: string; context?: string; status?: string; conclusion?: string; state?: string; detailsUrl?: string; targetUrl?: string; workflowName?: string };
export type GhDetail = { number: number; title: string; body: string; state: string; url: string; author: { login: string } | null; createdAt: string; comments: GhComment[]; reviews?: GhComment[]; statusCheckRollup?: GhCheck[]; files?: { path: string; additions: number; deletions: number }[]; headRefName?: string; headRefOid?: string; baseRefName?: string; isDraft?: boolean; mergeable?: string; reviewDecision?: string; labels?: GhLabel[]; assignees?: { login: string }[] };

export function detail(repo: string, kind: "issue" | "pr", n: number) {
  const fields = kind === "issue" ? "number,title,body,state,url,author,createdAt,comments,labels,assignees" : "number,title,body,state,url,author,createdAt,comments,reviews,statusCheckRollup,files,headRefName,headRefOid,baseRefName,isDraft,mergeable,reviewDecision,labels,assignees";
  return gh(repo, [kind, "view", String(n), "--json", fields]).then((t) => JSON.parse(t) as GhDetail);
}

/** A check's outcome, as one word, from either kind GitHub reports (check runs and commit statuses). */
export function checkOutcome(c: GhCheck): "passed" | "failed" | "running" | "skipped" {
  const v = (c.conclusion || c.state || c.status || "").toUpperCase();
  if (v === "SUCCESS" || v === "NEUTRAL") return "passed";
  if (v === "SKIPPED" || v === "CANCELLED" || v === "STALE") return "skipped";
  if (v === "FAILURE" || v === "ERROR" || v === "TIMED_OUT" || v === "ACTION_REQUIRED" || v === "STARTUP_FAILURE") return "failed";
  return "running";
}

/** The run id in a GitHub Actions check's details link, for rerunning it. */
export const runIdOf = (url: string | undefined) => url?.match(/\/actions\/runs\/(\d+)/)?.[1] ?? null;
