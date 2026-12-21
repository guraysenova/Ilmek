#!/bin/zsh
set -e
export PATH="$HOME/.local/bin:$PATH"
unset GH_TOKEN GITHUB_TOKEN
cd "$HOME"
gh auth login --hostname github.com --git-protocol https --web --skip-ssh-key
gh auth setup-git --hostname github.com
gh auth status --hostname github.com --active
echo "GitHub sign-in complete. Click Refresh in Ilmek."
