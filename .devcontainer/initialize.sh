#!/usr/bin/env sh
# Runs on the HOST before the container starts (devcontainer initializeCommand).
# Ensures all optional bind-mount source paths exist without modifying existing ones.

# Claude Code config
mkdir -p "$HOME/.claude"

# Credentials — conditional touch preserves timestamp and content of existing file
[ -f "$HOME/.netrc_poc" ] || touch "$HOME/.netrc_poc"
