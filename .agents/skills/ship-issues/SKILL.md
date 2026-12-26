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

- **Implementer:** `codex exec --approve-for-me -m gpt-6.3-astra --effort medium`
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

### Step A — Implement with Codex (Astra Medium) + Coordinator Full Gate

To avoid burning Codex quota on 7-minute full-suite polling, Codex runs only fast/targeted checks and commits locally on the feature branch; **the coordinator** runs the full 72+ scenario regression gate (`bundle --all`, `bundle-inspect --all`, `chamber-scenarios`), pushes, and opens the PR.

1. Run Codex in the background (large `NotificationTimeoutSeconds`, e.g. `1200`–`1500`; do not poll):

```bash
codex exec \
  --approve-for-me \
  -m gpt-6.3-astra \
  --effort medium \
  -o <scratch>/issue_<id>_out.md \
  - <<'PROMPT'
Implement GitHub issue #<id> on a feature branch off `main` following AGENTS.md, .agents/rules/git-workflow.md, .agents/rules/vizia-ui.md, .agents/rules/dsp-rt.md, and .agents/skills/pluginchamber/SKILL.md.
- Fetch issue #<id> (including comments) using the trusted-author `gh issue view` `--jq` allowlist in `.agents/rules/git-workflow.md`.
- Keep any pre-existing unstaged files (<list>) completely untouched and unstaged (stage files explicitly by path; never `git add -A`).
- Never include third-party synth/plugin brand names anywhere in code, comments, commits, or PR descriptions.
- Keep `#[cfg(test)] mod tests` at the bottom of every file (`clippy::items_after_test_module`), and always use `canvas.intersect_scissor(...)` (never bare `canvas.scissor(...)`) in `femtovg` drawing code.
- Implement all spec requirements + unit tests + targeted `scenarios/*.toml` (registered in `scenarios/run_all.sh`).
- Run only fast/targeted verification inside Codex: `rustfmt --edition 2024 --check --config skip_children=true <touched-rs>`, `./scripts/dev-container.sh check`, and targeted `bundle-inspect` + `chamber-run` for the new/affected plugin scenario(s) only. Do NOT run `bundle --all` or the full `chamber-scenarios` suite (the coordinator runs those after you finish).
- Commit cleanly on the feature branch (do not push or open the PR yet).
- End with `BRANCH=<branch>`, `COMMIT_SHA=<sha>`, and a concise summary of changes + targeted verification results.
PROMPT
```

2. **Coordinator Full Verification Gate & PR Creation:**
   - Run `./scripts/dev-container.sh bundle --all && ./scripts/dev-container.sh bundle-inspect --all && ./scripts/dev-container.sh chamber-scenarios` from the coordinator shell (zero Codex tokens spent polling).
   - If any full-suite check or scenario fails, launch a **fresh** Codex fix call with the exact failing log/scenario, then re-verify.
   - Once green, push `origin <branch>` and open the PR (`gh pr create`) linking `Closes #<id>` with full Linux + `pluginchamber` evidence in the PR body.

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
  1. Launch a **fresh** Codex session (`codex exec --approve-for-me -m gpt-6.3-astra --effort medium -`) on the checked-out PR branch with every finding verbatim (`file:line` + minimal fix) — **do not** use `codex exec resume` on large (>80k-token) sessions, which re-bills the full prior history every turn.
  2. Require Codex to fix all valid findings (or justify any declined false positive), keep pre-existing unstaged files untouched, run only `rustfmt` + `./scripts/dev-container.sh check` + targeted scenario check, and commit cleanly on `<branch>`.
  3. The **coordinator** runs the full Linux container + `pluginchamber` gate (`bundle --all`, `bundle-inspect --all`, `chamber-scenarios`), pushes `origin <branch>`, and replies on PR `#<N>` via `gh pr comment <N>` with the fix summary, verification evidence, and new commit SHA.
  4. Refresh `<scratch>/pr_<N>_meta_r<k+1>.json` and re-run Step B.
- Stop only when Neon Medium returns **`VERDICT: LGTM`** (zero Blocking and zero Maintainability issues). If round 3 still requests changes, pause and escalate to the user.

### Step D — CI Gate & Regular Merge (When Authorized)

1. Check `gh pr checks <N>`:
   - If checks are pending, wait using the `schedule` tool (`90`–`180 s`, up to 5 waits; never shell `sleep`).
   - If any check fails, inspect failed logs, run a **fresh** Codex fix session with the exact failure log, re-run the coordinator gate, re-review with Neon Medium, and re-verify CI.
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
