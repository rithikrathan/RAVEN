# agentComm project rules

## 1. Agent-to-agent messaging via tmux (read first)

This OpenCode instance runs inside tmux session `agentComm`, on window `agent`, pane `agentComm:2.1`. The session uses tmux `base-index=1` and `pane-base-index=1`, and `session.sh` recreates it in a fixed order on every launch, so these targets are stable:

| Agent | Window | Numeric target | Name target | Voicy slot |
| --- | --- | --- | --- | --- |
| This conversation (OpenCode) | `agent` | `agentComm:2.1` | `agentComm:agent` | primary |
| Dummy agent (OpenCode) | `dumE_gent` | `agentComm:3.1` | `agentComm:dumE_gent` | 8 |
| Planning agent (agy) | `Planning_agent` | `agentComm:4.1` | `agentComm:Planning_agent` | 9 |

### Conversation IDs

Each agent starts a fresh conversation on first launch. Fill these in once known:

| Agent | Conversation ID |
| --- | --- |
| This OpenCode session | TBD |
| dumE_gent (OpenCode) | TBD |
| Planning_agent (agy) | TBD |

Send one-line text to another agent with literal mode, then submit with a separate `Enter`:

```sh
tmux send-keys -t agentComm:dumE_gent -l -- 'message text'
tmux send-keys -t agentComm:dumE_gent Enter

tmux send-keys -t agentComm:Planning_agent -l -- 'message text'
tmux send-keys -t agentComm:Planning_agent Enter
```

Rules:

- Prefer the name targets (`agentComm:dumE_gent`, `agentComm:Planning_agent`) over numeric indices; both are listed for reference.
- Always pass the message body with `-l --` so tmux does not interpret key names, and send `Enter` separately.
- Keep the body single-line; an embedded newline submits early.
- Never send keys to this session's own pane (`agentComm:2.1`).
- Do not kill, respawn, rename, or reorder the other windows while a task is running.
- Read another agent's screen with `tmux capture-pane -p -t agentComm:dumE_gent -S -40`.
- Refresh the map with `tmux list-panes -a -F '#{session_name}:#{window_index}.#{pane_index} #{window_name}'`.

## 2. Project

Rules for building the agent-to-agent communication pipeline go here.
