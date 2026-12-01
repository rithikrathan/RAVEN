# [R.A.V.E.N] project rules

## 1. Agent-to-agent messaging via tmux (read first)

This OpenCode instance runs inside tmux session `[R.A.V.E.N]`, on window `agent`, pane `[R.A.V.E.N]:2.1`. The session uses tmux `base-index=1` and `pane-base-index=1`, and `session.sh` recreates it in a fixed order on every launch, so these targets are stable:

| Agent | Window | Numeric target | Name target | Voicy slot |
| --- | --- | --- | --- | --- |
| This conversation (OpenCode) | `agent` | `[R.A.V.E.N]:2.1` | `[R.A.V.E.N]:agent` | primary |
| Dummy agent (OpenCode) | `dumE_gent` | `[R.A.V.E.N]:3.1` | `[R.A.V.E.N]:dumE_gent` | 8 |
| Planning agent (agy) | `Planning_agent` | `[R.A.V.E.N]:4.1` | `[R.A.V.E.N]:Planning_agent` | 9 |

### Conversation IDs

Each agent starts a fresh conversation on first launch. Fill these in once known:

| Agent | Conversation ID |
| --- | --- |
| This OpenCode session | ses_dce343585ffeuMADf5Fp3m0pXo |
| dumE_gent (OpenCode) | ses_dce35c63bffe98zB2e8XepddQ8 |
| Planning_agent (agy) | 0b402560-fcfc-4464-aebf-9e66bfb0e6e7 |

Send one-line text to another agent with literal mode, then submit with a separate `Enter`:

```sh
tmux send-keys -t '[R.A.V.E.N]:dumE_gent' -l -- 'message text'
tmux send-keys -t '[R.A.V.E.N]:dumE_gent' Enter

tmux send-keys -t '[R.A.V.E.N]:Planning_agent' -l -- 'message text'
tmux send-keys -t '[R.A.V.E.N]:Planning_agent' Enter
```

Rules:

- Prefer the name targets (`[R.A.V.E.N]:dumE_gent`, `[R.A.V.E.N]:Planning_agent`) over numeric indices; both are listed for reference. Quote tmux targets because the session name contains brackets and dots.
- Always pass the message body with `-l --` so tmux does not interpret key names, and send `Enter` separately.
- Keep the body single-line; an embedded newline submits early.
- Never send keys to this session's own pane (`[R.A.V.E.N]:2.1`).
- Do not kill, respawn, rename, or reorder the other windows while a task is running.
- Read another agent's screen with `tmux capture-pane -p -t '[R.A.V.E.N]:dumE_gent' -S -40`.
- Refresh the map with `tmux list-panes -a -F '#{session_name}:#{window_index}.#{pane_index} #{window_name}'`.

## 2. Project

Rules for building the agent-to-agent communication pipeline go here.
