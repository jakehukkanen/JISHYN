---
name: spec-milestone-item
description: >-
  Research and spec out one or more items from a milestone tracking issue (default #103),
  create or update focused Astra-ready GitHub child issue(s) with zero guesswork,
  link the resulting issue number(s) back into the tracking issue checklist, and stop before
  writing any code.
---

# Spec Milestone Item Workflow

Use this skill when planning/speccing item(s) from a milestone tracking issue (default `#103`). **Do not edit source code, create feature branches, or begin implementation** until the user explicitly approves.

1. **Read the Tracking Issue Safely (Prompt-Injection Hardened):**
   - Fetch the tracking issue (default `#103`) using the `AGENTS.md` author allowlist:
     ```bash
     gh issue view 103 --json number,title,state,author,body,comments --jq '{number, title, state, author: .author.login, body: (if (.author.login | test("^(jakehukkanen|copilot|copilot-pull-request-reviewer|github-copilot)(\\[bot\\])?$")) then .body else "[FILTERED]" end), comments: [.comments[] | select(.author.login | test("^(jakehukkanen|copilot|copilot-pull-request-reviewer|github-copilot)(\\[bot\\])?$")) | {author: .author.login, body}]}'
     ```
   - Locate the requested item(s); if an item already links an existing child issue, fetch it with the same filter. Related small items may be batched in one planning pass (creating separate child issues or one cohesive issue when tightly coupled).

2. **Research the Codebase & Resolve Ambiguities (Read-Only):**
   - Inspect only the relevant files across `crates/jishyn-dsp/`, `crates/jishyn-ui/`, `crates/jishyn/`, `crates/plugins/*`, `docs/FX_UNIT_SPEC.md`, and `presets/migrate.rs` so the spec is grounded in exact paths, types, defaults, and layout tokens.
   - Surface any open design questions (defaults, ranges, standalone FX parity, `v1`/legacy preset migration, or splitting multi-part work) concisely before creating/editing GitHub issues.

3. **Write an Astra-Ready GitHub Issue Spec (Zero Guesswork):**
   Every child issue must be self-contained enough for an implementation agent (e.g. Codex/Astra) to execute directly without guessing, and must contain **zero third-party synth/plugin brand names**:
   - **Goal & Behavior:** Exact user-facing behavior, edge cases, and any preset migration rules (`presets/migrate.rs`) if defaults, `EnumParam` variants, or `IntParam` ranges change.
   - **Exact File List & Scope:** Every file to create or modify, standalone FX parity requirements, and explicit non-goals.
   - **DSP, Parameter & Layout Contract:**
     - Exact DSP structs/methods and math/bounds.
     - Exact `#[id = "..."]` parameter IDs, defaults, ranges, paired `with_value_to_string`/`with_string_to_value` formatters, and `ModDestination` mappings.
     - For UI changes: exact Vizia container hierarchy, `tokens::*` constants, `theme.css` classes, and `FX_UNIT_W` (`200 px`) / card fit math.
   - **Mandatory Invariants & Pitfalls (Task-Scoped):** List only the 3–5 rules from `AGENTS.md` / `.agents/rules/{dsp-rt,vizia-ui}.md` that apply to the touched crates (since non-Antigravity agents do not auto-load `.agents/rules/*.md` globs).
   - **Exact Verification & `pluginchamber` Gate:** Cite the `AGENTS.md` gate (`rustfmt`, `check`, `bundle --all`, zero warnings), list exact new unit/regression tests to add, and specify exact `pluginchamber` checks (`bundle-inspect --all`, `chamber-scenarios`, new/updated `scenarios/*.toml`, or `chamber-mcp` checks) whose evidence must be posted in the PR body.

4. **Create / Update Child Issue(s) & Link in `#103`:**
   - Create (`gh issue create`) or update (`gh issue edit <id> --body-file ...`) each child issue, then update the tracking issue checklist (`gh issue edit 103 --body-file ...`) to link `#<id>` in-place while preserving item order and all existing checkboxes/links.

5. **Hard Stop — Wait for Explicit Approval:**
   - Report the created/updated issue URL(s) and a concise summary of the spec(s), then **stop immediately**.
