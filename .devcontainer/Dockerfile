FROM node:24

ARG TZ
ENV TZ="$TZ"

ARG CLAUDE_CODE_VERSION=latest

# Install basic development tools and iptables/ipset
RUN apt-get update && apt-get install -y --no-install-recommends \
  less \
  git \
  procps \
  sudo \
  fzf \
  zsh \
  man-db \
  unzip \
  gnupg2 \
  gh \
  git-lfs \
  zstd \
  iptables \
  ipset \
  iproute2 \
  dnsutils \
  aggregate \
  bubblewrap \
  jq \
  nano \
  vim \
  sshpass \
  # Native build dependencies for Rust crates
  build-essential \
  pkg-config \
  && apt-get clean && rm -rf /var/lib/apt/lists/*

# Ensure default node user has access to /usr/local/share
RUN mkdir -p /usr/local/share/npm-global && \
  chown -R node:node /usr/local/share

ARG USERNAME=node

# Persist zsh history in the /commandhistory volume.
RUN mkdir /commandhistory \
  && touch /commandhistory/.zsh_history \
  && chown -R $USERNAME /commandhistory

# Set `DEVCONTAINER` environment variable to help with orientation
ENV DEVCONTAINER=true

# Create workspace and config directories and set permissions
RUN mkdir -p /workspace /home/node/.claude && \
  chown -R node:node /workspace /home/node/.claude

WORKDIR /workspace

ARG GIT_DELTA_VERSION=0.18.2
RUN ARCH=$(dpkg --print-architecture) && \
  wget "https://github.com/dandavison/delta/releases/download/${GIT_DELTA_VERSION}/git-delta_${GIT_DELTA_VERSION}_${ARCH}.deb" && \
  dpkg -i "git-delta_${GIT_DELTA_VERSION}_${ARCH}.deb" && \
  rm "git-delta_${GIT_DELTA_VERSION}_${ARCH}.deb"

# Set up non-root user
USER node

# Install global packages
ENV NPM_CONFIG_PREFIX=/usr/local/share/npm-global
ENV PATH=$PATH:/usr/local/share/npm-global/bin

# Set the default shell to zsh rather than sh
ENV SHELL=/bin/zsh

# Set the default editor and visual
ENV EDITOR=vim
ENV VISUAL=vim

# Install the Rust toolchain for the non-root user
ARG RUST_VERSION=stable
ENV PATH=/home/node/.cargo/bin:$PATH
RUN curl --proto '=https' --tlsv1.2 -fsSL https://sh.rustup.rs | \
  sh -s -- -y --no-modify-path --profile minimal \
    --default-toolchain "${RUST_VERSION}" \
    --component rustfmt,clippy,rust-analyzer,rust-src

# Install uv into ~/.local/bin (Python tool installer)
ENV PATH=/home/node/.local/bin:$PATH
RUN curl --proto '=https' --tlsv1.2 -fsSL https://astral.sh/uv/install.sh | \
  env UV_NO_MODIFY_PATH=1 sh

# Install Powerlevel10k (standalone, no Oh My Zsh required)
RUN git clone --depth=1 https://github.com/romkatv/powerlevel10k.git ~/powerlevel10k

# Write .zshrc
RUN printf '%s\n' \
    '# Source Powerlevel10k theme' \
    'source ~/powerlevel10k/powerlevel10k.zsh-theme' \
    '' \
    '# Load p10k config' \
    '[[ -f ~/.p10k.zsh ]] && source ~/.p10k.zsh' \
    '' \
    '# fzf: fuzzy Ctrl+R history search, Ctrl+T file picker, Alt+C cd' \
    '[[ -f /usr/share/doc/fzf/examples/key-bindings.zsh ]] && source /usr/share/doc/fzf/examples/key-bindings.zsh' \
    '[[ -f /usr/share/doc/fzf/examples/completion.zsh   ]] && source /usr/share/doc/fzf/examples/completion.zsh' \
    '' \
    '# Shell history: persisted in the /commandhistory volume, shared across shells' \
    'HISTFILE=/commandhistory/.zsh_history' \
    'HISTSIZE=50000' \
    'SAVEHIST=50000' \
    'setopt INC_APPEND_HISTORY HIST_IGNORE_DUPS' \
    '' \
    'export PATH="$HOME/.cargo/bin:$HOME/.local/bin:$PATH"' \
    > /home/node/.zshrc

# Write p10k config: two-line prompt, blank line before each prompt
RUN printf '%s\n' \
    '# Blank line before each prompt' \
    'typeset -g POWERLEVEL9K_PROMPT_ADD_NEWLINE=true' \
    '' \
    '# Two-line prompt: dir + git branch on line 1, cursor on line 2' \
    'typeset -g POWERLEVEL9K_LEFT_PROMPT_ELEMENTS=(' \
    '  dir         # current directory' \
    '  vcs         # git branch / status' \
    '  newline     # line break' \
    '  prompt_char # cursor (❯) on line 2' \
    ')' \
    '' \
    '# Right prompt: exit status + command duration + history number + time' \
    'typeset -g POWERLEVEL9K_RIGHT_PROMPT_ELEMENTS=(' \
    '  status                  # exit code of the last command' \
    '  command_execution_time  # how long the last command took' \
    '  history_number          # command history number' \
    '  time                    # current time' \
    ')' \
    '' \
    '# Show duration in human-readable form' \
    'typeset -g POWERLEVEL9K_COMMAND_EXECUTION_TIME_FORMAT=human' \
    '# Show for any command that takes longer than 0 seconds (i.e. all commands)' \
    'typeset -g POWERLEVEL9K_COMMAND_EXECUTION_TIME_THRESHOLD=0' \
    > /home/node/.p10k.zsh

# Install coding agents
RUN npm install -g \
  @anthropic-ai/claude-code@${CLAUDE_CODE_VERSION} \
  @github/copilot \
  opencode-ai \
  @mariozechner/pi-coding-agent \
  ccusage

# Install the Antigravity CLI (agy) into ~/.local/bin
RUN curl -fsSL https://antigravity.google/cli/install.sh | bash

# Copy and set up firewall script
COPY .devcontainer/init-firewall.sh /usr/local/bin/
USER root
RUN chmod +x /usr/local/bin/init-firewall.sh && \
  echo "node ALL=(root) NOPASSWD: /usr/local/bin/init-firewall.sh" > /etc/sudoers.d/node-firewall && \
  chmod 0440 /etc/sudoers.d/node-firewall
USER node
