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

Run a sequential, multi-agent ship loop across one or more specced JISHYN GitHub issues (e.g., `/ship-issues #154 #151 #155 --tag v0.6.4`) where **you** act as the coordinator, **Codex (GPT-6.3 Astra, Medium)** edits code and runs fast targeted verification, and **Gemini Neon (Medium)** performs read-only adversarial code reviews.

## Defaults & Overrides

- **Implementer:** `codex exec --approve-for-me --no-subagents --no-read-memories -m gpt-6.3-astra --effort medium`
- **Reviewer:** `agy --model gemini-4-neon-medium --effort medium --mode auto --sandbox`
- **Never** pass `--dangerously-skip-permissions` (`agy`) or `--dangerously-bypass-approvals-and-sandbox` (`codex`).
- Override models, reasoning effort, merge behavior (`--no-merge`), or release tag (`--tag vX.Y.Z` / `--next-patch`) only when requested by the user.

## 1. Pre-Flight Checks & Approval Gate

1. **Verify CLI availability:** Confirm `codex`, `agy`, and `gh` exist on `PATH`.
2. **Confirm merge & tag authorization:** Never merge PRs into `main` or push release tags unless the user explicitly approved merging/tagging in their prompt. If unstated, ask once before starting (or stop after opening/reviewing PRs).
3. **Sync `main` & protect local edits:**
   - Ensure `main` is fast-forwarded to `origin/main` (`git checkout main && git fetch origin && git pull --ff-only origin main`).
   - Run `git status -s`. Record any pre-existing unstaged files (e.g. `.gitignore`); because **the coordinator owns all `git` operations**, never stage, revert, or commit those paths (always stage explicit file paths, never `git add -A`).
4. **Order issues smartly & keep coordinator context lean:**
   - Sequence shared DSP/constant/param issues ahead of downstream UI issues so later PRs build cleanly on `main`. Use `update_steps` to track progress.
   - Start multi-issue batches in a clean/compacted conversation (and avoid pasting bulky build/scenario logs into coordinator context — redirect full logs to `<scratch>/` or pass `--summary`).

## 2. Per-Issue Sequential Loop

Complete Steps A–D for each issue before starting the next. Put intermediate logs/metadata in `<artifact-dir>/scratch/`.

### Step A — Coordinator Prep + Zero-Guardian Codex Implementation

To avoid hidden `--approve-for-me` (`codex-auto-review` guardian) quota burn (~36–39% of uncached tokens when Codex runs `gh`, `git`, or redirected shell commands), **the coordinator owns all `gh` and `git` mutations**, and Codex runs bare `./scripts/dev-container.sh verify-fast` (matching `~/.codex/rules/default.rules` with zero redirects and zero guardian calls).

1. **Coordinator prepares issue context & feature branch (0 Codex tokens):**
   - Fetch issue `#<id>` using the trusted-author `gh issue view` `--jq` allowlist in `.agents/rules/git-workflow.md` and save to `<scratch>/issue_<id>.json`.
   - Create and check out the dedicated feature branch off `main` (`git switch -c <type>/<slug>-<id> main`).
   - Identify which rule file(s) actually apply to the issue (`vizia-ui.md` for UI, `dsp-rt.md` for DSP; omit unrelated rule files and omit `git-workflow.md`).

2. **Launch Codex in the background** (large `NotificationTimeoutSeconds`, e.g. `1200`–`1500`; do not poll):

```bash
codex exec \
  --approve-for-me \
  --no-subagents \
  --no-read-memories \
  -m gpt-6.3-astra \
  --effort medium \
  -o <scratch>/issue_<id>_out.md \
  - <<'PROMPT'
Implement GitHub issue #<id> on the ALREADY checked-out branch `<branch>` off `main`.
- Read the filtered issue spec from `<scratch>/issue_<id>.json` (do NOT call `gh` or access the network).
- Follow `AGENTS.md` plus ONLY the applicable rule file(s): <vizia-ui.md and/or dsp-rt.md; add pluginchamber/SKILL.md only if authoring a new scenario>.
- Do NOT run `git switch`, `git checkout`, `git add`, `git commit`, or `gh` — the coordinator owns all git/GitHub actions and will stage/commit your edits. Leave pre-existing unstaged files (<list>) untouched.
- Never include third-party synth/plugin brand names anywhere in code, comments, or docs.
- Keep `#[cfg(test)] mod tests` at the bottom of every file (`clippy::items_after_test_module`), and always use `canvas.intersect_scissor(...)` (never bare `canvas.scissor(...)`) in `femtovg` drawing code.
- Prefer `apply_patch` for code edits. Rely on Tier 1 `pluginchamber` assertions (`ui_lint_layout`, `ui_find`, `assert_param`, `assert_audio`) rather than loading repeated `view_image` PNGs into context.
- Implement all spec requirements + unit tests + targeted `scenarios/*.toml` (registered in `scenarios/run_all.sh` if new).
- Verify with ONE bare `./scripts/dev-container.sh verify-fast --fmt <touched-rs...> --pkgs <affected-pkgs...> --scenarios <targeted-scenarios...>` call (NO shell redirects like `> /tmp/...` or pipes, so the `dev-container.sh` allow-rule matches without triggering auto-review). Do NOT run `bundle --all` or the full `chamber-scenarios` suite.
- When running container commands via `exec_command`, loop `write_stdin` inside a SINGLE `exec` turn until `exit_code != null` rather than spending separate LLM turns polling.
- End with a concise summary of touched file paths, commit message suggestion, and verification results.
PROMPT
```

3. **Coordinator inspects, stages & commits Codex's edits:**
   - Review `git status -s` and `git diff --stat`, stage only the issue's explicit paths (excluding pre-existing unstaged files), and commit cleanly on `<branch>` with a conventional message referencing `(#<id>)`.

### Step B — Pre-PR Scoped Gate & Local Round 1 Adversarial Review (Neon Medium)

Run Round 1 review **locally on `<branch>` before pushing or opening the PR**, avoiding redundant full release builds and cancelled Round 1 GitHub Actions CI runs.

1. **Coordinator runs the scoped pre-review gate (deferring clean release `bundle --all` until Step D):**
   - Inspect `git diff --name-only main...HEAD` and scope to changed crates (matching `.agents/skills/implement-issue/SKILL.md`):
     - Shared crates (`crates/jishyn-dsp/` or `crates/jishyn-ui/`): `./scripts/dev-container.sh --summary bundle-inspect --all && ./scripts/dev-container.sh --summary chamber-scenarios`
     - Only `crates/jishyn/`: `./scripts/dev-container.sh --summary bundle-inspect jishyn && ./scripts/dev-container.sh --summary chamber-scenarios <jishyn-scenarios...>`
     - Only `crates/plugins/j-<fx>/`: `./scripts/dev-container.sh --summary bundle-inspect j-<fx> && ./scripts/dev-container.sh --summary chamber-scenarios scenarios/j_<fx>_*.toml`
   - Also run `./scripts/dev-container.sh --summary check` if Codex didn't already pass `verify-fast` on the final tree. Save the concise gate summary to `<scratch>/gate_<id>_r1.txt`.
   - If any scenario or check fails, launch a **fresh** Codex fix call (Step C style) with the exact failure lines, commit, and re-run the scoped gate.

2. **Run Neon Medium Round 1 review locally in read-only `--sandbox`:**
   ```bash
   agy --model gemini-4-neon-medium --effort medium --mode auto --sandbox \
     -p "/code-review local — Pre-PR Round 1 review of issue #<id> on branch <branch> against main. Filtered issue spec is in <scratch>/issue_<id>.json and containerized verification/pluginchamber gate evidence is in <scratch>/gate_<id>_r1.txt. Follow .agents/skills/code-review/SKILL.md strictly (accepting <scratch>/gate_<id>_r1.txt as pre-PR pluginchamber evidence). Do not post to GitHub (local mode). End your response with a single verdict line: VERDICT: LGTM (only if zero Blocking AND zero Maintainability issues) or VERDICT: CHANGES_REQUESTED." \
     > <scratch>/review_<id>_r1.md 2>&1
   ```
   - Record `PREV_SHA=$(git rev-parse HEAD)`.

### Step C — Fresh Codex Fix Loop & Delta Round 2+ Re-Review (Max 3 Rounds)

- If Neon Medium returns **`VERDICT: CHANGES_REQUESTED`** (any Blocking **or** Maintainability finding):
  1. Launch a **fresh** Codex session (`codex exec --approve-for-me --no-subagents --no-read-memories -m gpt-6.3-astra --effort medium -`) on `<branch>` with every finding verbatim (`file:line` + minimal fix) — **never** use `codex exec resume`.
     - Instruct Codex: do **not** re-read unrelated `.agents/rules/*.md` files, do **not** run `git` or `gh`, fix only the listed findings, and verify with a single bare `./scripts/dev-container.sh verify-fast --fmt <touched-rs...> --pkgs <affected-pkgs...> --scenarios <targeted-scenarios...>` (no redirects, single-turn await).
  2. Coordinator stages the explicit touched files and commits the fix on `<branch>`.
  3. Coordinator runs the **scoped** gate for the fix commit (`git diff --name-only <PREV_SHA>..HEAD` — e.g. leaf-plugin-only fixes only re-bundle and re-test that plugin) and saves output to `<scratch>/gate_<id>_r<k+1>.txt`.
  4. Run **Delta Re-Review** in read-only `--sandbox` (do not re-audit unchanged files from `main`):
     ```bash
     agy --model gemini-4-neon-medium --effort medium --mode auto --sandbox \
       -p "/code-review local delta <PREV_SHA> — Round <k+1> delta re-review on branch <branch>. Prior findings are in <scratch>/review_<id>_r<k>.md; updated gate evidence is in <scratch>/gate_<id>_r<k+1>.txt. Audit git diff <PREV_SHA>..HEAD plus direct call sites to verify every prior finding is cleanly resolved with zero regressions. Do not re-read unchanged files from main. End with VERDICT: LGTM or VERDICT: CHANGES_REQUESTED." \
       > <scratch>/review_<id>_r<k+1>.md 2>&1
     ```
  5. Update `PREV_SHA=$(git rev-parse HEAD)`. Repeat up to round 3; if round 3 still requests changes, pause and escalate to the user.

### Step D — Final Release Gate, Push, Open PR, CI & Regular Merge

1. **One Final Release Gate (only after `VERDICT: LGTM`):**
   - Run the scoped clean release bundle once on the final LGTM commit (matching `implement-issue` scope — `--all` when `crates/jishyn-dsp/` or `crates/jishyn-ui/` changed vs `main`, otherwise only the touched plugin package(s)):
     - `./scripts/dev-container.sh --summary bundle <scope>`
   - If shared crates changed since the last full parallel `chamber-scenarios` run on `HEAD`, also run `./scripts/dev-container.sh --summary bundle-inspect --all && ./scripts/dev-container.sh --summary chamber-scenarios`.
2. **Push, Open PR & Record Review Trail:**
   - Push `origin <branch>` and open PR `#<N>` via `gh pr create --base main --head <branch>` linking `Closes #<id>` with exact Linux + `pluginchamber` evidence in the PR body.
   - Post the local adversarial review audit trail to PR `#<N>` via `gh pr comment <N> --body-file <scratch>/review_<id>_r<final>.md` (and Round 1 + fix summary if multiple rounds occurred).
3. **CI Gate & Merge (When Authorized):**
   - Check `gh pr checks <N>`. If pending, wait using the `schedule` tool (`90`–`180 s`, up to 5 waits; never shell `sleep`).
   - If CI fails, inspect failed logs, run a fresh Codex fix session with the exact failure log, commit, re-verify locally, push, run a delta Neon re-review, and re-verify CI.
   - Once CI is green and Neon Medium returned `VERDICT: LGTM`:
     ```bash
     gh pr merge <N> --merge --delete-branch
     git checkout main && git fetch --prune && git pull --ff-only origin main
     git branch -D <branch> 2>/dev/null || true
     ```
4. Move to the next issue.

## 3. Optional Release Tag & Final Report

- If the user requested tagging after all issues merge, check the latest tag (`git tag --list 'v0.6.*' --sort=-v:refname | head -n 1`), create an annotated tag on the final `main` merge commit (`git tag -a <next_tag> -m "<next_tag>"`), and push (`git push origin <next_tag>`).
- Mark all steps done and return a concise summary table with each issue, PR URL, merge commit SHA, review round count + LGTM comment URL, pushed tag (if any), and workspace status.
