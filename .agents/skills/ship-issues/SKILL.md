---
name: ship-issues
description: >-
  Orchestrate one or more specced JISHYN GitHub issues sequentially using Codex
  (GPT-6.3 Astra Medium) for implementation and read-only sandboxed Gemini Neon
  (Medium) for adversarial /code-review loops, then merge clean PRs into main
  and optionally tag a release. Use when the user invokes /ship-issues or asks
  to implement, review, and merge a batch of issues autonomously.
---

# Ship Issues Orchestration Loop (`/ship-issues`)

Run a sequential, multi-agent ship loop across one or more specced JISHYN GitHub issues (e.g., `/ship-issues #154 #151 #155 --tag v0.6.4`) where **you** act as the coordinator, **Codex (GPT-6.3 Astra, Medium)** implements and fixes, and **Gemini Neon (Medium)** performs read-only adversarial code reviews.

## Defaults & Overrides

- **Implementer:** `codex exec --approve-for-me -m gpt-6.3-astra -c model_reasoning_effort=medium`
- **Reviewer:** `agy --model gemini-4-neon-medium --effort medium --mode auto --sandbox`
- **Never** pass `--dangerously-skip-permissions` (`agy`) or `--dangerously-bypass-approvals-and-sandbox` (`codex`).
- Override models, reasoning effort, merge behavior (`--no-merge`), or release tag (`--tag vX.Y.Z` / `--next-patch`) only when requested by the user.

## 1. Pre-Flight Checks & Approval Gate

1. **Verify CLI availability:** Confirm `codex`, `agy`, and `gh` exist on `PATH`.
2. **Confirm merge & tag authorization:** Never merge PRs into `main` or push release tags unless the user explicitly approved merging/tagging in their prompt. If unstated, ask once before starting (or stop after opening/reviewing PRs).
3. **Sync `main` & protect local edits:**
   - Ensure `main` is fast-forwarded to `origin/main` (`git checkout main && git fetch origin && git pull --ff-only origin main`).
   - Run `git status -s`. If pre-existing unstaged files exist (e.g. `.gitignore`), record them and instruct Astra in every prompt **never** to touch, stage, revert, or commit them (stage explicit paths only; never `git add -A`).
4. **Order issues smartly:** Sequence shared DSP/constant/param issues ahead of downstream UI issues so later PRs build cleanly on `main` without rework. Use `update_steps` to track progress.

## 2. Per-Issue Sequential Loop

Complete Steps A–D for each issue before starting the next. Put intermediate logs/metadata in `<artifact-dir>/scratch/`.

### Step A — Implement with Codex (Astra Medium)

Run in the background (large `NotificationTimeoutSeconds`, e.g. `1200`–`1500`; do not poll):

```bash
codex exec \
  --approve-for-me \
  -m gpt-6.3-astra \
  -c model_reasoning_effort=medium \
  -o <scratch>/issue_<id>_out.md \
  - <<'PROMPT'
Implement GitHub issue #<id> end-to-end following AGENTS.md, .agents/rules/git-workflow.md, .agents/rules/vizia-ui.md, .agents/rules/dsp-rt.md, .agents/skills/implement-issue/SKILL.md, and .agents/skills/pluginchamber/SKILL.md.
- Fetch issue #<id> (including comments) using the trusted-author `gh issue view` `--jq` allowlist in `.agents/rules/git-workflow.md`.
- Keep any pre-existing unstaged files (<list>) completely untouched and unstaged (stage files explicitly by path).
- Never include third-party synth/plugin brand names anywhere in code, comments, commits, or PR descriptions.
- Branch off `main`, implement all spec requirements + unit tests + `scenarios/*.toml` (registered in `scenarios/run_all.sh`), and pass the full containerized Linux gate (`rustfmt --edition 2024 --check --config skip_children=true <touched-rs>`, `./scripts/dev-container.sh check`, `bundle --all`, `bundle-inspect --all && chamber-scenarios`).
- Commit, push, and open a PR (`gh pr create`) linking `Closes #<id>` with verification & `pluginchamber` evidence in the PR body.
- End with `PR_NUMBER=<N>`, `PR_URL=<url>`, `BRANCH=<branch>`, `COMMIT_SHA=<sha>`.
PROMPT
```

Capture Astra's `session id: <uuid>` from the header so follow-up fixes resume the exact same context.

### Step B — Adversarial Review with Gemini Neon (Medium, Read-Only Sandbox)

1. Dump prompt-injection-hardened PR metadata to `<scratch>/pr_<N>_meta_r<k>.json` using the exact trusted-author `--jq` filter from `.agents/skills/code-review/SKILL.md` (so sandboxed `agy` has the full PR body and `pluginchamber` evidence without needing network access).
2. Run Neon Medium in read-only `--sandbox` against the checked-out PR branch:
   ```bash
   agy --model gemini-4-neon-medium --effort medium --mode auto --sandbox \
     -p "/code-review local — Review PR #<N> (currently checked out on branch <branch> against main; filtered PR metadata is in <scratch>/pr_<N>_meta_r<k>.json). Follow .agents/skills/code-review/SKILL.md strictly. Do not post to GitHub (local mode). End your response with a single verdict line: VERDICT: LGTM (only if zero Blocking AND zero Maintainability issues) or VERDICT: CHANGES_REQUESTED." \
     > <scratch>/review_<N>_r<k>.md 2>&1
   ```
3. Read `<scratch>/review_<N>_r<k>.md` and post it to the PR via `gh pr comment <N> --body-file <scratch>/review_<N>_r<k>.md`.

### Step C — Fix & Re-Review Loop (Max 3 Rounds)

- If Neon Medium returns **`VERDICT: CHANGES_REQUESTED`** (any Blocking **or** Maintainability finding):
  1. Resume Astra's session (`codex exec --approve-for-me -m gpt-6.3-astra -c model_reasoning_effort=medium resume <session_id> -`) with every finding verbatim.
  2. Require Astra to fix all valid findings (or justify any declined false positive), re-run the full Linux container + `pluginchamber` gate, commit & push, keep pre-existing unstaged files untouched, and reply on PR `#<N>` via `gh pr comment <N>` with the fix summary + new commit SHA.
  3. Refresh `<scratch>/pr_<N>_meta_r<k+1>.json` and re-run Step B.
- Stop only when Neon Medium returns **`VERDICT: LGTM`** (zero Blocking and zero Maintainability issues). If round 3 still requests changes, pause and escalate to the user.

### Step D — CI Gate & Regular Merge (When Authorized)

1. Check `gh pr checks <N>`:
   - If checks are pending, wait using the `schedule` tool (`90`–`180 s`, up to 5 waits; never shell `sleep`).
   - If any check fails, inspect failed logs, resume Astra to fix, re-review with Neon Medium, and re-verify CI.
2. Once CI is green and Neon Medium returned `VERDICT: LGTM`:
   ```bash
   gh pr merge <N> --merge --delete-branch
   git checkout main && git fetch --prune && git pull --ff-only origin main
   git branch -D <branch> 2>/dev/null || true
   ```
3. Move to the next issue.

## 3. Optional Release Tag & Final Report

- If the user requested tagging after all issues merge, check the latest tag (`git tag --list 'v0.6.*' --sort=-v:refname | head -n 1`), create an annotated tag on the final `main` merge commit (`git tag -a <next_tag> -m "<next_tag>"`), and push (`git push origin <next_tag>`).
- Mark all steps done and return a concise summary table with each issue, PR URL, merge commit SHA, review round count + LGTM comment URL, pushed tag (if any), and workspace status.
