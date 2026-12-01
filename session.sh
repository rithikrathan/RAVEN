#!/bin/bash

SESSION="[RAVEN]"
TARGET_DIR="$(pwd)"

tmux kill-session -t "$SESSION" 2>/dev/null

# editor window
tmux new-session -d -s "$SESSION" -n "editor" -c "$TARGET_DIR"
tmux send-keys -t "$SESSION:editor" "nvim" C-m

# lazygit window
tmux new-window -t "$SESSION" -n "lazygit" -c "$TARGET_DIR"
tmux send-keys -t "$SESSION:lazygit" "lazygit" C-m

# stats window
tmux new-window -t "$SESSION" -n "stats" -c "$TARGET_DIR"
tmux send-keys -t "$SESSION:stats" "watch voicy status" C-m

# agent window
tmux new-window -t "$SESSION" -n "agent" -c "$TARGET_DIR"
tmux send-keys -t "$SESSION:agent" "voicy target here && sleep 1 && opencode -s ses_dce343585ffeuMADf5Fp3m0pXo" C-m

# dumE_gent window
tmux new-window -t "$SESSION" -n "dumE_gent" -c "$TARGET_DIR"
tmux send-keys -t "$SESSION:dumE_gent" "voicy target here 8 && sleep 1 && opencode -s ses_dce35c63bffe98zB2e8XepddQ8 --prompt 'This is a new session. Act without previous knowledge. You are going to cooperate with testing agent-to-agent communication pipeline, specifically you will not be involved in building but you are here to test if it is working. Stay still, do not do anything until further instructions come. Your permissions need to be highly restricted, do not do any kind of activity, you need to have 0 knowledge about this codebase, do not do anything, strictly only follow instructions given to you.'" C-m

# agy window
tmux new-window -t "$SESSION" -n "Planning_agent" -c "$TARGET_DIR"
tmux send-keys -t "$SESSION:Planning_agent" "voicy target here 9 && sleep 1 && agy --resume 0b402560-fcfc-4464-aebf-9e66bfb0e6e7 --prompt-interactive 'This is a new session. Act without previous knowledge. You are going to cooperate with testing agent-to-agent communication pipeline, specifically you will not be involved in building but you are here to test if it is working. Stay still, do not do anything until further instructions come. Your permissions need to be highly restricted, do not do any kind of activity, you need to have 0 knowledge about this codebase, do not do anything, strictly only follow instructions given to you.'" C-m


# shell window
tmux new-window -t "$SESSION" -n "shell" -c "$TARGET_DIR"

tmux select-window -t "$SESSION:editor"
tmux attach-session -t "$SESSION"
