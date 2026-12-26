#!/usr/bin/env bash
# Runs exactly one Ralph iteration as a *fresh* agent conversation on the local agent server.
#
# Why not the OpenHands CLI: `openhands --headless` refuses to start without
# `~/.openhands/agent_settings.json`, which this environment never writes (the Agent Canvas
# backend holds the settings instead). A fresh conversation on the server has no such problem
# and gives each iteration what the loop actually needs: no memory of the last one.
#
# The conversation is started with the **encrypted** api_key from `/api/settings` and
# `secrets_encrypted: true`, so no plaintext credential passes through this script.
#
# Environment:
#   RALPH_SERVER          agent server base URL (default http://localhost:18000)
#   RALPH_API_KEY_FILE    file holding the session key (default ~/.agent-canvas/session-key)
#   RALPH_MAX_ITERATIONS  max agent iterations for the conversation (default 400)
#   RALPH_TIMEOUT         seconds to wait for the conversation to finish (default 7200)

set -uo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
SERVER="${RALPH_SERVER:-http://localhost:18000}"
MAX_ITER="${RALPH_MAX_ITERATIONS:-400}"
TIMEOUT="${RALPH_TIMEOUT:-7200}"

fail() { printf '[ralph] %s\n' "$*" >&2; exit 1; }

# The key lives in the agent-server process's own environment; read it there rather than
# asking the user to copy it around.
KEY="${LOCAL_BACKEND_API_KEY:-}"
if [ -z "$KEY" ]; then
  PID="$(pgrep -f 'bin/agent-server' | head -1)"
  [ -n "$PID" ] && KEY="$(tr '\0' '\n' < "/proc/$PID/environ" 2>/dev/null | sed -n 's/^OH_SESSION_API_KEYS_0=//p')"
fi
[ -n "$KEY" ] || fail "no session API key: set LOCAL_BACKEND_API_KEY or run alongside the agent server"

curl -sS -H "X-Session-API-Key: $KEY" -H "X-Expose-Secrets: encrypted" \
  "$SERVER/api/settings" -o /tmp/ralph-settings.json -w '' || fail "cannot read $SERVER/api/settings"

# The model the user chose is on the ACTIVE AGENT PROFILE, not in `agent_settings.llm`.
# Those are two different objects and they disagree: `agent_settings.llm` is a flat snapshot
# last written by a different (older) profile -- on 2026-12-15 it held ...:1017-cloud while
# the active Coding_Agent profile referenced ..._1214_cloud. `agent_settings.llm` is what
# this script used to send, so every iteration ran on the model nobody had chosen any more.
#
# Resolve it here instead: active agent profile -> its llm_profile_ref -> the LLM profile's
# own `model` string. Both are served by the agent server, so this reads the same data the
# Agents page shows rather than guessing at a JSON file on disk.
curl -sS -H "X-Session-API-Key: $KEY" "$SERVER/api/agent-profiles" \
  -o /tmp/ralph-agent-profiles.json -w '' || fail "cannot read $SERVER/api/agent-profiles"
curl -sS -H "X-Session-API-Key: $KEY" "$SERVER/api/profiles" \
  -o /tmp/ralph-llm-profiles.json -w '' || fail "cannot read $SERVER/api/profiles"

PAYLOAD="$(RALPH_SERVER="$SERVER" RALPH_API_KEY="$KEY" python3 - "$REPO_ROOT" "$MAX_ITER" <<'PY'
import json, sys
repo, max_iter = sys.argv[1], int(sys.argv[2])
s = json.load(open("/tmp/ralph-settings.json"))
a = s["agent_settings"]

# Resolve the model from the ACTIVE AGENT PROFILE (see the comment above the curl calls).
# If any link is missing, keep what the settings blob says rather than inventing a model:
# a wrong model id fails the first LLM turn, and a loop that silently runs the default is
# worse than one that runs the configured value with a printed warning.
def _resolve_model():
    try:
        ap = json.load(open("/tmp/ralph-agent-profiles.json"))
        active_id = ap.get("active_agent_profile_id")
        prof = next((p for p in ap.get("profiles", []) if p.get("id") == active_id), None)
        if prof is None:
            sys.stderr.write("[ralph] WARNING: no agent profile matches the active id %r; "
                             "keeping agent_settings.llm\n" % (active_id,))
            return None, None
        ref = prof.get("llm_profile_ref")
        lp = json.load(open("/tmp/ralph-llm-profiles.json"))
        llm = next((p for p in lp.get("profiles", []) if p.get("name") == ref), None)
        if llm is None or not llm.get("model"):
            sys.stderr.write("[ralph] WARNING: agent profile %r names llm profile %r, which the "
                             "server does not list; keeping agent_settings.llm\n"
                             % (prof.get("name"), ref))
            return None, None
        return llm["model"], llm.get("base_url")
    except Exception as exc:  # a missing file must not take the iteration down
        sys.stderr.write("[ralph] WARNING: could not resolve the agent profile's model (%s); "
                         "keeping agent_settings.llm\n" % (exc,))
        return None, None

resolved_model, resolved_base = _resolve_model()
if resolved_model:
    a["llm"] = dict(a.get("llm") or {}, model=resolved_model)
    if resolved_base:
        a["llm"]["base_url"] = resolved_base

# The model id is only half of what the chosen LLM profile says. `agent_settings.llm` is a
# stale flat snapshot (2026-12-15: it held capability_overrides {supports_vision: True} only),
# so a suffixed id like `openai/deepseek-v4.1-flash:1214-cloud` misses the SDK's deepseek
# capability pattern, send_reasoning_content stays False, and reasoning-only replies hit the
# monologue STUCK after 3 turns (OpenHands #6085, DeepSeek #1673). Copy the profile's
# capability_overrides and reasoning_effort from the per-profile API, which returns the
# whole config.
def _profile_config():
    try:
        import os as _os
        import urllib.request
        ap = json.load(open("/tmp/ralph-agent-profiles.json"))
        active_id = ap.get("active_agent_profile_id")
        prof = next((p for p in ap.get("profiles", []) if p.get("id") == active_id), None)
        ref = prof.get("llm_profile_ref") if prof else None
        if not ref:
            return None
        req = urllib.request.Request(
            _os.environ["RALPH_SERVER"] + "/api/profiles/" + ref,
            headers={
                "X-Session-API-Key": _os.environ["RALPH_API_KEY"],
                "X-Expose-Secrets": "encrypted",
            },
        )
        with urllib.request.urlopen(req, timeout=20) as r:
            return json.load(r).get("config") or {}
    except Exception as exc:
        sys.stderr.write("[ralph] WARNING: could not read the LLM profile config (%s)\n" % (exc,))
        return None

_pc = _profile_config() or {}
# The key belongs to the profile too, not to the flat settings snapshot: switching the
# active agent profile to one on another provider (Deepseek) kept sending the old
# provider's key and failed with LLMAuthenticationError. The profile API returns the
# key encrypted (X-Expose-Secrets: encrypted), the same shape the payload already
# carries with secrets_encrypted: true.
if _pc.get("api_key"):
    a["llm"]["api_key"] = _pc["api_key"]
if _pc.get("capability_overrides"):
    a["llm"]["capability_overrides"] = dict(_pc["capability_overrides"])
if _pc.get("reasoning_effort"):
    a["llm"]["reasoning_effort"] = _pc["reasoning_effort"]

# schema_version is the settings-file format, not the conversation's; mcp_config can fail to
# connect at creation time and the loop needs no MCP servers.
a.pop("schema_version", None)
a.pop("mcp_config", None)
a["tools"] = [
    {"name": "terminal", "params": {}},
    {"name": "file_editor", "params": {}},
    {"name": "task_tracker", "params": {}},
]
a["agent_context"] = dict(
    a.get("agent_context") or {},
    load_public_skills=True,
    load_user_skills=True,
    load_project_skills=True,
)
prompt = open(f"{repo}/scripts/ralph/PROMPT.md").read()
print(json.dumps({
    "secrets_encrypted": True,
    "agent_settings": a,
    "workspace": {"kind": "LocalWorkspace", "working_dir": repo},
    "confirmation_policy": {"kind": "NeverConfirm"},
    "max_iterations": max_iter,
    "stuck_detection": True,
    "worktree": False,
    "initial_message": {
        "role": "user",
        "content": [{"type": "text", "text": prompt}],
        "run": True,
    },
}))
PY
)" || fail "could not build the conversation payload"

CID="$(curl -sS -X POST "$SERVER/api/conversations" \
  -H "Content-Type: application/json" -H "X-Session-API-Key: $KEY" \
  --data-binary "$PAYLOAD" | python3 -c 'import json,sys; print(json.load(sys.stdin).get("id",""))')"
[ -n "$CID" ] || fail "conversation creation returned no id"

printf '[ralph] iteration conversation %s\n' "$CID"

DEADLINE=$(( $(date +%s) + TIMEOUT ))
while :; do
  STATUS="$(curl -sS -H "X-Session-API-Key: $KEY" "$SERVER/api/conversations/$CID" \
    | python3 -c 'import json,sys; print(json.load(sys.stdin).get("execution_status",""))')"
  case "$STATUS" in
    finished|error|stopped|stuck) break ;;
  esac
  if [ "$(date +%s)" -ge "$DEADLINE" ]; then
    # A runaway iteration must not keep editing the repo while the shell moves on to the gate.
    printf '[ralph] timeout after %ss; pausing the conversation\n' "$TIMEOUT" >&2
    curl -sS -o /dev/null -X POST -H "X-Session-API-Key: $KEY" \
      "$SERVER/api/conversations/$CID/pause" || true
    STATUS=timeout
    break
  fi
  sleep 10
done

# The iteration's own verdict line is part of the contract; surface it, and fail the run when
# the agent never produced one (a truncated conversation must not look like a completed task).
#
# Events come back as {"items": [{kind, source, llm_message: {role, content: [{type, text}]}}]}
# — not {"events": [{kind, content}]}. `limit` is capped server-side (2000 silently yields zero
# items) and `page_id` is only a valid cursor together with sort_order=TIMESTAMP_DESC, so walk
# backwards from the newest event and stop at the first verdict instead of paging the whole,
# multi-megabyte history forwards. The key travels via the environment so it stays out of `ps`.
VERDICT="$(RALPH_SERVER="$SERVER" RALPH_CID="$CID" RALPH_API_KEY="$KEY" python3 - <<'PY'
import json, os, sys, urllib.request

server, cid, key = (os.environ[k] for k in ("RALPH_SERVER", "RALPH_CID", "RALPH_API_KEY"))


def page(page_id=None):
    url = f"{server}/api/conversations/{cid}/events/search?limit=100&sort_order=TIMESTAMP_DESC"
    if page_id:
        url += f"&page_id={page_id}"
    request = urllib.request.Request(url, headers={"X-Session-API-Key": key})
    with urllib.request.urlopen(request) as response:
        return json.load(response)


cursor = None
for _ in range(100):  # 10k events is far past any real iteration
    events = page(cursor)
    for event in events.get("items", []):
        text = ""
        if event.get("kind") == "ActionEvent" and event.get("tool_name") == "finish":
            # The finish tool's message is where a reasoning-only model puts its
            # verdict: when the LLM emits no text content at all (reasoning_content
            # only, the DeepSeek #1673 shape), the ITERATION line can only arrive
            # here. Without this the iteration is complete and green yet the loop
            # calls it truncated (iteration 85, 2026-12-17).
            action = event.get("action") or {}
            if isinstance(action, dict):
                text = str(action.get("message") or "")
        elif event.get("kind") == "MessageEvent" and event.get("source") == "agent":
            message = event.get("llm_message") or {}
            if message.get("role") != "assistant":
                continue
            text = "\n".join(
                part.get("text", "")
                for part in (message.get("content") or [])
                if isinstance(part, dict) and part.get("type") == "text"
            )
        else:
            continue
        for line in text.splitlines():
            if line.strip().startswith("ITERATION "):
                print(line.strip())
                sys.exit(0)
    cursor = events.get("next_page_id")
    if not cursor:
        break
sys.exit(1)
PY
)"

if [ -n "$VERDICT" ]; then
  printf '[ralph] %s\n' "$VERDICT"
else
  printf '[ralph] the iteration produced no ITERATION verdict line\n' >&2
fi

printf '[ralph] iteration ended with status %s\n' "$STATUS"
[ "$STATUS" = "finished" ] && [ -n "$VERDICT" ]
