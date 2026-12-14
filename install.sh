#!/usr/bin/env bash
# Phoenix Connect installer: downloads the source for the version you pick and builds it on this machine.
#
#   curl -fsSL https://raw.githubusercontent.com/sylphiras/phoenix-connect/main/install.sh | sudo bash
#   curl -fsSL https://raw.githubusercontent.com/sylphiras/phoenix-connect/main/install.sh | sudo bash -s -- --domain chat.example.com
#
# Or download it, read it, then run it:
#   curl -fsSLO https://raw.githubusercontent.com/sylphiras/phoenix-connect/main/install.sh
#   less install.sh
#   sudo bash install.sh --version v1.0.0 --domain chat.example.com
#
# Run `bash install.sh --help` for every option. Every step is also documented in docs/self-hosting.md.

set -Eeuo pipefail

# ---------------------------------------------------------------------------
# Defaults
# ---------------------------------------------------------------------------
REPO="https://github.com/sylphiras/phoenix-connect.git"
VERSION=""          # release tag, e.g. v1.0.0
REF=""              # any branch, tag or commit
DOMAIN=""
PREFIX="/opt/phoenix"
CONFIG_DIR="/etc/phoenix"
LOG_DIR="/var/log/phoenix"
STORAGE="disk"
WITH_VOICE=1
WITH_SEARCH=1
WITH_TRANSCRIPTION=1
WHISPER_MODEL="base"
GIF_PROVIDER="klipy"
GIF_KEY="${PHOENIX_GIF_API_KEY:-}"   # free key for the GIF picker; also settable later with `phoenix gifs key`
DRY_RUN=0
MODE="install"      # install | update
SKIP_DEPS=0
SERVICE_USER="phoenix"
API_PORT=8080
WEB_PORT=3000
MIN_RUST="1.85.0"
MIN_NODE="20.9.0"
NODE_VERSION="22.12.0"   # used only when the system Node.js is missing or too old
LIVEKIT_VERSION="v1.14.0" # voice and video server, built from source with Go
GO_BOOTSTRAP="1.24.7"     # any Go 1.21+ works; Go fetches the exact toolchain LiveKit needs (checksum-verified)
WHISPER_VERSION="v1.9.6"  # speech-to-text (whisper.cpp), built from source
WHISPER_PORT=8178
VOICE_TCP_PORT=7881
VOICE_UDP_PORT=7882

# ---------------------------------------------------------------------------
# Output helpers
# ---------------------------------------------------------------------------
if [ -t 1 ]; then
  BOLD=$'\e[1m'; DIM=$'\e[2m'; RED=$'\e[31m'; GREEN=$'\e[32m'; YELLOW=$'\e[33m'; ORANGE=$'\e[38;5;208m'; RESET=$'\e[0m'
else
  BOLD=""; DIM=""; RED=""; GREEN=""; YELLOW=""; ORANGE=""; RESET=""
fi
STEP=0
CURRENT_STEP="Starting"
step() { STEP=$((STEP + 1)); CURRENT_STEP="$*"; printf '\n%s[%d] %s%s\n' "$ORANGE$BOLD" "$STEP" "$*" "$RESET"; }
info() { printf '    %s\n' "$*"; }
ok()   { printf '    %s✓%s %s\n' "$GREEN" "$RESET" "$*"; }
warn() { printf '    %s!%s %s\n' "$YELLOW" "$RESET" "$*" >&2; }
die()  { printf '\n%sError:%s %s\n' "$RED$BOLD" "$RESET" "$*" >&2; exit 1; }
# Say which step and which command failed, not just a line number.
on_error() {
  local code=$1 line=$2 cmd=$3 where=${4:-main}
  # Inside $(...) just pass the failure up, so the message prints once.
  if [ "$BASH_SUBSHELL" -gt 0 ]; then exit "$code"; fi
  die "$(printf '%s failed.\n       Command: %s\n       Exit code: %s (install.sh line %s, in %s)\n       Nothing was switched over; fix the problem and run it again.' \
    "$CURRENT_STEP" "$cmd" "$code" "$line" "$where")"
}
trap 'on_error $? $LINENO "$BASH_COMMAND" "${FUNCNAME[0]:-main}"' ERR

# Run a command, or just print it with --dry-run.
run() {
  if [ "$DRY_RUN" = 1 ]; then
    printf '    %s$ %s%s\n' "$DIM" "$*" "$RESET"
  else
    "$@"
  fi
}

usage() {
  cat <<EOF
${BOLD}Phoenix Connect installer${RESET} (builds from source)

Usage: install.sh [options]

  --version <tag>        Build a specific release (for example v1.2.0). Default: latest release, or main if none.
  --ref <branch|commit>  Build any branch or commit, including your own fork.
  --repo <url>           Build from a different Git repo (your fork).
  --domain <name>        Your server's domain. Caddy gets HTTPS certificates for it automatically.
                         Without it, Phoenix is served over plain HTTP on port 80.
  --prefix <path>        Install location (default /opt/phoenix).
  --no-voice             Skip voice and video (LiveKit). Recorded for when voice lands in phase 2.
  --no-search            Skip Meilisearch and use basic database search.
  --no-transcription     Skip local speech-to-text (whisper.cpp) for voice messages and live captions.
  --whisper-model <name> Whisper model to download (default base). tiny is fastest; small and medium
                         are more accurate but need more memory and CPU. Add .en for English-only models.
  --storage <disk|s3>    Where uploads are stored (default disk).
  --gif-key <key>        Free API key for the GIF picker, from https://partner.klipy.com (the GIF
                         service Discord uses). You can also add it later: phoenix gifs key <key>
  --gif-provider <name>  klipy (default) or giphy (key from https://developers.giphy.com).
  --skip-deps            Don't install system packages (you installed them yourself).
  --dry-run              Show what would happen without changing anything.
  --update               Used by \`phoenix update\`: rebuild an existing install at a new version.
  -h, --help             Show this help.

Private repository? Set GITHUB_TOKEN to a token that can read it:
  curl -fsSL -H "Authorization: token \$GITHUB_TOKEN" https://raw.githubusercontent.com/sylphiras/phoenix-connect/main/install.sh \\
    | sudo GITHUB_TOKEN=\$GITHUB_TOKEN bash
EOF
}

while [ $# -gt 0 ]; do
  case "$1" in
    --version) VERSION="${2:?--version needs a value}"; shift 2 ;;
    --ref) REF="${2:?--ref needs a value}"; shift 2 ;;
    --repo) REPO="${2:?--repo needs a value}"; shift 2 ;;
    --domain) DOMAIN="${2:?--domain needs a value}"; shift 2 ;;
    --prefix) PREFIX="${2:?--prefix needs a value}"; shift 2 ;;
    --no-voice) WITH_VOICE=0; shift ;;
    --no-search) WITH_SEARCH=0; shift ;;
    --no-transcription) WITH_TRANSCRIPTION=0; shift ;;
    --whisper-model) WHISPER_MODEL="${2:?--whisper-model needs a value}"; shift 2 ;;
    --storage) STORAGE="${2:?--storage needs a value}"; shift 2 ;;
    --gif-key) GIF_KEY="${2:?--gif-key needs a value}"; shift 2 ;;
    --gif-provider) GIF_PROVIDER="${2:?--gif-provider needs a value}"; shift 2 ;;
    --skip-deps) SKIP_DEPS=1; shift ;;
    --dry-run) DRY_RUN=1; shift ;;
    --update) MODE="update"; shift ;;
    -h|--help) usage; exit 0 ;;
    *) die "Unknown option $1 (see --help)" ;;
  esac
done

case "$STORAGE" in disk|s3) ;; *) die "--storage must be disk or s3" ;; esac
case "$GIF_PROVIDER" in klipy|giphy) ;; *) die "--gif-provider must be klipy or giphy" ;; esac
if ! [[ "$GIF_KEY" =~ ^[A-Za-z0-9_-]*$ ]]; then die "--gif-key should be the key exactly as the GIF service shows it (letters and numbers)"; fi
if ! [[ "$WHISPER_MODEL" =~ ^[a-z0-9.-]+$ ]]; then die "--whisper-model should be a name like base, small or base.en"; fi
[ -n "$VERSION" ] && [ -n "$REF" ] && die "Use --version or --ref, not both."
if [ -n "$DOMAIN" ] && ! [[ "$DOMAIN" =~ ^[A-Za-z0-9.-]+$ ]]; then die "--domain should look like chat.example.com"; fi

INSTALL_ENV="$CONFIG_DIR/install.env"

# In update mode, reuse the choices made at install time.
if [ "$MODE" = update ] && [ -f "$INSTALL_ENV" ]; then
  _v="$VERSION"; _r="$REF"; _repo="$REPO"
  # shellcheck disable=SC1090
  . "$INSTALL_ENV"
  VERSION="$_v"; REF="$_r"
  [ "$_repo" != "https://github.com/sylphiras/phoenix-connect.git" ] && REPO="$_repo"
fi

SRC_DIR="$PREFIX/src"
RELEASES="$PREFIX/releases"
TOOLS="$PREFIX/tools"
CONFIG="$CONFIG_DIR/phoenix.toml"

version_ge() { [ "$(printf '%s\n%s\n' "$2" "$1" | sort -V | head -n1)" = "$2" ]; }

# Git with an optional token for private repos. The token is never written to disk.
git_auth() {
  if [ -n "${GITHUB_TOKEN:-}" ]; then
    local basic
    basic=$(printf 'x-access-token:%s' "$GITHUB_TOKEN" | base64 | tr -d '\n')
    git -c "http.https://github.com/.extraheader=AUTHORIZATION: basic $basic" "$@"
  else
    git "$@"
  fi
}

has_systemd() { [ -d /run/systemd/system ]; }

# ---------------------------------------------------------------------------
# 1. Check the machine
# ---------------------------------------------------------------------------
check_system() {
  step "Checking this machine"
  if [ "$(id -u)" -ne 0 ] && [ "$DRY_RUN" = 0 ]; then
    die "Please run as root, for example: curl -fsSL <url>/install.sh | sudo bash"
  fi
  local os; os=$(uname -s)
  if [ "$os" = Darwin ]; then
    die "macOS is supported for development only. See docs/development.md (cargo run + npm run dev)."
  fi
  [ "$os" = Linux ] || die "Unsupported OS: $os. Use Linux, or Windows through WSL2."
  if [ -r /etc/os-release ]; then
    # Read in subshells: os-release defines VERSION, which would clobber --version.
    DISTRO_ID=$(. /etc/os-release && echo "${ID:-unknown}")
    DISTRO_LIKE=$(. /etc/os-release && echo "${ID_LIKE:-}")
    ok "OS: $(. /etc/os-release && echo "${PRETTY_NAME:-$DISTRO_ID}")"
  else
    DISTRO_ID=unknown; DISTRO_LIKE=""
    warn "Can't read /etc/os-release"
  fi
  if grep -qi microsoft /proc/version 2>/dev/null; then info "Running inside WSL2."; fi

  local cpus ram_mb disk_gb
  cpus=$(nproc 2>/dev/null || echo 1)
  ram_mb=$(awk '/MemTotal/ {print int($2/1024)}' /proc/meminfo 2>/dev/null || echo 0)
  local probe="$PREFIX"
  while [ ! -d "$probe" ]; do probe=$(dirname "$probe"); done
  disk_gb=$(df -Pk "$probe" | awk 'NR==2 {print int($4/1024/1024)}')
  ok "CPU: $cpus cores, RAM: $((ram_mb / 1024)) GB, free disk: ${disk_gb} GB"
  [ "$cpus" -lt 2 ] && warn "2 CPU cores is the minimum; building will be slow."
  [ "$ram_mb" -lt 3500 ] && warn "4 GB RAM is the minimum. With less, add swap or the Rust build may fail."
  [ "$disk_gb" -lt 10 ] && die "At least 10 GB of free disk is needed to build (40 GB recommended)."
  [ "$disk_gb" -lt 40 ] && warn "40 GB of disk is recommended for a real community."
  # About 1.5 GB of RAM per parallel Rust job, at least 1 and at most one per core.
  BUILD_JOBS=$(( ram_mb / 1500 ))
  if [ "$BUILD_JOBS" -lt 1 ]; then BUILD_JOBS=1; fi
  if [ "$BUILD_JOBS" -gt "$cpus" ]; then BUILD_JOBS=$cpus; fi
}

# ---------------------------------------------------------------------------
# 2. Build tools and services
# ---------------------------------------------------------------------------
pkg_family() {
  case " $DISTRO_ID $DISTRO_LIKE " in
    *" debian "*|*" ubuntu "*) echo apt ;;
    *" fedora "*|*" rhel "*|*" centos "*) echo dnf ;;
    *" arch "*) echo pacman ;;
    *) echo unknown ;;
  esac
}

install_packages() {
  step "Installing build tools and services"
  if [ "$SKIP_DEPS" = 1 ]; then info "Skipped (--skip-deps)."; return; fi
  local fam; fam=$(pkg_family)
  case "$fam" in
    apt)
      export DEBIAN_FRONTEND=noninteractive
      run apt-get update -qq
      run apt-get install -y -qq git curl ca-certificates build-essential pkg-config mariadb-server mariadb-client gzip tar
      if [ "$WITH_TRANSCRIPTION" = 1 ]; then run apt-get install -y -qq cmake ffmpeg; fi
      if apt-cache show caddy >/dev/null 2>&1; then
        run apt-get install -y -qq caddy
      else
        info "Adding the official Caddy apt repository"
        run apt-get install -y -qq debian-keyring debian-archive-keyring apt-transport-https gnupg
        if [ "$DRY_RUN" = 0 ]; then
          curl -fsSL 'https://dl.cloudsmith.io/public/caddy/stable/gpg.key' | gpg --dearmor --yes -o /usr/share/keyrings/caddy-stable-archive-keyring.gpg
          curl -fsSL 'https://dl.cloudsmith.io/public/caddy/stable/debian.deb.txt' > /etc/apt/sources.list.d/caddy-stable.list
        fi
        run apt-get update -qq
        run apt-get install -y -qq caddy
      fi
      ;;
    dnf)
      run dnf install -y -q git curl ca-certificates gcc gcc-c++ make pkgconf-pkg-config mariadb-server mariadb gzip tar caddy
      if [ "$WITH_TRANSCRIPTION" = 1 ]; then run dnf install -y -q cmake ffmpeg-free; fi
      ;;
    pacman)
      run pacman -Sy --needed --noconfirm git curl ca-certificates base-devel mariadb caddy gzip tar
      if [ "$WITH_TRANSCRIPTION" = 1 ]; then run pacman -S --needed --noconfirm cmake ffmpeg; fi
      if [ "$DRY_RUN" = 0 ] && [ ! -d /var/lib/mysql/mysql ]; then
        mariadb-install-db --user=mysql --basedir=/usr --datadir=/var/lib/mysql >/dev/null
      fi
      ;;
    *)
      warn "Unknown distro. Please install: git, curl, a C compiler, MariaDB 10.6+, and Caddy 2. Then rerun with --skip-deps."
      [ "$WITH_TRANSCRIPTION" = 1 ] && warn "For transcription also install cmake and ffmpeg, or use --no-transcription."
      for c in git curl cc mariadb caddy; do command -v "$c" >/dev/null || die "Missing $c"; done
      ;;
  esac
  ok "System packages ready"
  if [ "$WITH_SEARCH" = 1 ]; then info "Meilisearch search arrives in a later phase; using database search for now."; fi
  install_rust
  install_node
}

install_rust() {
  local have=""
  if command -v cargo >/dev/null 2>&1; then have=$(rustc --version | awk '{print $2}'); fi
  if [ -x "$TOOLS/cargo/bin/cargo" ]; then
    export CARGO_HOME="$TOOLS/cargo" RUSTUP_HOME="$TOOLS/rustup" PATH="$TOOLS/cargo/bin:$PATH"
    have=$(rustc --version | awk '{print $2}')
  fi
  if [ -n "$have" ] && version_ge "$have" "$MIN_RUST"; then
    ok "Rust $have"
    return
  fi
  info "Installing Rust (stable) into $TOOLS"
  export CARGO_HOME="$TOOLS/cargo" RUSTUP_HOME="$TOOLS/rustup" PATH="$TOOLS/cargo/bin:$PATH"
  run mkdir -p "$TOOLS"
  if [ "$DRY_RUN" = 0 ]; then
    curl --proto '=https' --tlsv1.2 -fsSL https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable --no-modify-path >/dev/null
    ok "Rust $(rustc --version | awk '{print $2}')"
  fi
}

install_go() {
  local have=""
  if [ -x "$TOOLS/go/bin/go" ]; then export PATH="$TOOLS/go/bin:$PATH"; fi
  if command -v go >/dev/null 2>&1; then have=$(go env GOVERSION 2>/dev/null | sed 's/^go//'); fi
  if [ -n "$have" ] && version_ge "$have" "1.21"; then
    ok "Go $have"
    return
  fi
  local arch
  case "$(uname -m)" in
    x86_64) arch=amd64 ;;
    aarch64|arm64) arch=arm64 ;;
    *) die "No Go build for $(uname -m). Install Go 1.21+ yourself, or use --no-voice." ;;
  esac
  info "Installing Go $GO_BOOTSTRAP into $TOOLS/go (needed to build the voice server)"
  [ "$DRY_RUN" = 1 ] && return
  local tmp; tmp=$(mktemp -d)
  local name="go$GO_BOOTSTRAP.linux-$arch.tar.gz"
  curl -fsSL "https://go.dev/dl/$name" -o "$tmp/$name"
  local want
  want=$(curl -fsSL "https://go.dev/dl/?mode=json&include=all" \
    | "${NODE_BIN:-node}" -e 'let d="";process.stdin.on("data",c=>d+=c).on("end",()=>{for(const r of JSON.parse(d))for(const f of r.files)if(f.filename===process.argv[1])console.log(f.sha256)})' "$name")
  [ -n "$want" ] && echo "$want  $tmp/$name" | sha256sum -c - >/dev/null || die "Go download failed its checksum"
  rm -rf "$TOOLS/go" && mkdir -p "$TOOLS" && tar -xzf "$tmp/$name" -C "$TOOLS"
  rm -rf "$tmp"
  export PATH="$TOOLS/go/bin:$PATH"
  ok "Go $GO_BOOTSTRAP (checksum verified)"
}

# LiveKit (the open-source WebRTC media server) is built from source like everything else.
# Go checks every downloaded module against its public checksum database.
build_livekit() {
  [ "$WITH_VOICE" = 1 ] || return 0
  step "Building the voice and video server (LiveKit $LIVEKIT_VERSION)"
  local out="$TOOLS/livekit/livekit-server-$LIVEKIT_VERSION"
  if [ -x "$out" ]; then
    ok "Already built"
  else
    install_go
    if [ "$DRY_RUN" = 1 ]; then run go build github.com/livekit/livekit-server@"$LIVEKIT_VERSION"; return; fi
    mkdir -p "$TOOLS/livekit"
    export GOPATH="$TOOLS/gopath" GOTOOLCHAIN=auto GOFLAGS=-mod=mod
    local dir
    dir=$(go mod download -json "github.com/livekit/livekit-server@$LIVEKIT_VERSION" \
      | "${NODE_BIN:-node}" -e 'let d="";process.stdin.on("data",c=>d+=c).on("end",()=>console.log(JSON.parse(d).Dir))')
    [ -d "$dir" ] || die "Couldn't download LiveKit $LIVEKIT_VERSION"
    (cd "$dir" && go build -trimpath -o "$out" ./cmd/server)
    ok "LiveKit built"
  fi
  [ "$DRY_RUN" = 1 ] || ln -sfn "$out" "$TOOLS/livekit/livekit-server"
}

# Speech-to-text for voice messages and live captions: whisper.cpp, built from source,
# runs on this machine only. Audio never leaves the server.
build_whisper() {
  [ "$WITH_TRANSCRIPTION" = 1 ] || return 0
  step "Building speech-to-text (whisper.cpp $WHISPER_VERSION, model $WHISPER_MODEL)"
  local dir="$TOOLS/whisper/src-$WHISPER_VERSION" models="$PREFIX/data/whisper"
  local out="$TOOLS/whisper/whisper-server-$WHISPER_VERSION"
  if ! command -v cmake >/dev/null 2>&1 || ! command -v ffmpeg >/dev/null 2>&1; then
    if [ "$SKIP_DEPS" = 0 ]; then
      case "$(pkg_family)" in
        apt) run apt-get install -y -qq cmake ffmpeg ;;
        dnf) run dnf install -y -q cmake ffmpeg-free ;;
        pacman) run pacman -S --needed --noconfirm cmake ffmpeg ;;
      esac
    fi
    if [ "$DRY_RUN" = 0 ] && { ! command -v cmake >/dev/null 2>&1 || ! command -v ffmpeg >/dev/null 2>&1; }; then
      warn "cmake and ffmpeg are needed for transcription. Install them and run \`phoenix update\`. Skipping for now."
      WITH_TRANSCRIPTION=0; return 0
    fi
  fi
  if [ -x "$out" ]; then
    ok "Already built"
  else
    run mkdir -p "$TOOLS/whisper"
    [ -d "$dir/.git" ] || run git clone --quiet --depth 1 --branch "$WHISPER_VERSION" https://github.com/ggml-org/whisper.cpp "$dir"
    if [ "$DRY_RUN" = 0 ]; then
      (cd "$dir" \
        && cmake -B build -DCMAKE_BUILD_TYPE=Release -DBUILD_SHARED_LIBS=OFF -DWHISPER_BUILD_TESTS=OFF -DWHISPER_BUILD_EXAMPLES=ON -DWHISPER_SDL2=OFF >/dev/null \
        && cmake --build build -j "$(nproc 2>/dev/null || echo 2)" --config Release --target whisper-server >/dev/null) \
        || die "Couldn't build whisper.cpp. Rerun with --no-transcription to skip it."
      cp "$dir/build/bin/whisper-server" "$out"
    fi
    ok "whisper.cpp built"
  fi
  [ "$DRY_RUN" = 1 ] || ln -sfn "$out" "$TOOLS/whisper/whisper-server"
  run mkdir -p "$models"
  if [ -f "$models/ggml-$WHISPER_MODEL.bin" ]; then
    ok "Model $WHISPER_MODEL already downloaded"
  else
    info "Downloading the $WHISPER_MODEL model (free, from Hugging Face)"
    if [ "$DRY_RUN" = 0 ]; then
      sh "$dir/models/download-ggml-model.sh" "$WHISPER_MODEL" "$models" >/dev/null \
        || [ -f "$models/ggml-$WHISPER_MODEL.bin" ] \
        || die "Couldn't download the Whisper model $WHISPER_MODEL. Check the name, or use --no-transcription."
    fi
    ok "Model ready"
  fi
  [ "$DRY_RUN" = 1 ] || ln -sfn "$models/ggml-$WHISPER_MODEL.bin" "$models/model.bin"
}

install_node() {
  local have=""
  if [ -x "$TOOLS/node/bin/node" ]; then export PATH="$TOOLS/node/bin:$PATH"; fi
  if command -v node >/dev/null 2>&1; then have=$(node --version | tr -d v); fi
  if [ -n "$have" ] && version_ge "$have" "$MIN_NODE" && command -v npm >/dev/null 2>&1; then
    ok "Node.js $have"
    NODE_BIN=$(command -v node)
    return
  fi
  local arch
  case "$(uname -m)" in
    x86_64) arch=x64 ;;
    aarch64|arm64) arch=arm64 ;;
    *) die "No Node.js build for $(uname -m). Install Node.js $MIN_NODE+ yourself and rerun." ;;
  esac
  info "Installing Node.js $NODE_VERSION into $TOOLS/node"
  if [ "$DRY_RUN" = 0 ]; then
    local tmp; tmp=$(mktemp -d)
    local name="node-v$NODE_VERSION-linux-$arch"
    curl -fsSL "https://nodejs.org/dist/v$NODE_VERSION/$name.tar.xz" -o "$tmp/node.tar.xz"
    curl -fsSL "https://nodejs.org/dist/v$NODE_VERSION/SHASUMS256.txt" -o "$tmp/SHASUMS256.txt"
    (cd "$tmp" && grep " $name.tar.xz\$" SHASUMS256.txt | sed "s/$name.tar.xz/node.tar.xz/" | sha256sum -c - >/dev/null) \
      || die "Node.js download failed its checksum"
    rm -rf "$TOOLS/node" && mkdir -p "$TOOLS/node"
    tar -xJf "$tmp/node.tar.xz" -C "$TOOLS/node" --strip-components=1
    rm -rf "$tmp"
    export PATH="$TOOLS/node/bin:$PATH"
    ok "Node.js $(node --version) (checksum verified)"
  fi
  NODE_BIN="$TOOLS/node/bin/node"
}

# ---------------------------------------------------------------------------
# 3. Source code
# ---------------------------------------------------------------------------
fetch_source() {
  step "Downloading the source code"
  run mkdir -p "$PREFIX"
  if [ -d "$SRC_DIR/.git" ]; then
    run git -C "$SRC_DIR" remote set-url origin "$REPO"
    if [ "$DRY_RUN" = 0 ]; then git_auth -C "$SRC_DIR" fetch --quiet --tags --force origin '+refs/heads/*:refs/remotes/origin/*'; fi
  else
    if [ "$DRY_RUN" = 0 ]; then git_auth clone --quiet "$REPO" "$SRC_DIR"; else run git clone "$REPO" "$SRC_DIR"; fi
  fi

  local target
  if [ -n "$REF" ]; then
    target="$REF"
  elif [ -n "$VERSION" ]; then
    target="$VERSION"
  else
    target=""
    if [ "$DRY_RUN" = 0 ]; then
      target=$(git -C "$SRC_DIR" tag --list 'v*' --sort=-v:refname | grep -v -- '-' | head -n1 || true)
    fi
    if [ -z "$target" ]; then target=main; info "No releases yet, building the main branch."; fi
  fi

  if [ "$DRY_RUN" = 1 ]; then
    info "Would build $target from $REPO"
    BUILD_REF="$target"; COMMIT="(dry-run)"; return
  fi

  # Resolve branches to the remote copy so updates pick up new commits.
  local resolved=""
  for cand in "refs/tags/$target" "refs/remotes/origin/$target" "$target"; do
    if resolved=$(git -C "$SRC_DIR" rev-parse --verify --quiet "$cand^{commit}"); then break; fi
    resolved=""
  done
  [ -n "$resolved" ] || die "Can't find version '$target' in $REPO"
  git -C "$SRC_DIR" -c advice.detachedHead=false checkout --quiet --force "$resolved"
  git -C "$SRC_DIR" clean -fdxq -e web/node_modules -e server/target
  BUILD_REF="$target"
  COMMIT=$(git -C "$SRC_DIR" rev-parse HEAD)
  ok "Checked out $target at ${COMMIT:0:12}"

  # Git checks every object against its hash, so the tree matches the commit id exactly.
  # Release tags can also be signed; verify when the tag is signed and gpg knows the key.
  if git -C "$SRC_DIR" cat-file -t "refs/tags/$target" 2>/dev/null | grep -q tag; then
    if git -C "$SRC_DIR" tag -v "$target" >/dev/null 2>&1; then
      ok "Tag signature verified"
    elif git -C "$SRC_DIR" cat-file tag "$target" | grep -q 'BEGIN PGP SIGNATURE'; then
      warn "Tag $target is signed, but the signing key isn't in your keyring. Import it to verify."
    else
      info "Tag $target is not signed. The commit hash above identifies the exact source."
    fi
  fi
}

# ---------------------------------------------------------------------------
# 4. Build
# ---------------------------------------------------------------------------
build() {
  step "Building from source (this takes a while the first time)"
  local short="${COMMIT:0:12}"
  local safe_ref; safe_ref=$(printf '%s' "$BUILD_REF" | tr -c 'A-Za-z0-9._-' '-')
  RELEASE_DIR="$RELEASES/$safe_ref-$short"
  if [ "$DRY_RUN" = 1 ]; then
    run cargo build --release --locked
    run npm ci && run npm run build
    RELEASE_DIR="$RELEASES/$safe_ref-dryrun"
    return
  fi
  if [ -x "$RELEASE_DIR/bin/phoenix-server" ] && [ -f "$RELEASE_DIR/web/server.js" ]; then
    ok "Already built: $RELEASE_DIR"
    return
  fi

  info "API and gateway (Rust, $BUILD_JOBS parallel jobs)"
  (cd "$SRC_DIR/server" && CARGO_BUILD_JOBS="$BUILD_JOBS" cargo build --release --locked --quiet)
  ok "phoenix-server built"

  info "Web app (Next.js)"
  (cd "$SRC_DIR/web" && npm ci --no-audit --no-fund --silent && NEXT_TELEMETRY_DISABLED=1 npm run build --silent >/dev/null)
  ok "Web app built"

  local tmp="$RELEASE_DIR.partial"
  rm -rf "$tmp" && mkdir -p "$tmp/bin" "$tmp/web"
  cp "$SRC_DIR/server/target/release/phoenix-server" "$tmp/bin/"
  cp -r "$SRC_DIR/web/.next/standalone/." "$tmp/web/"
  mkdir -p "$tmp/web/.next" && cp -r "$SRC_DIR/web/.next/static" "$tmp/web/.next/static"
  cp -r "$SRC_DIR/web/public" "$tmp/web/public"
  cp -r "$SRC_DIR/locales" "$tmp/locales"
  cp "$SRC_DIR/install.sh" "$tmp/install.sh"
  cp "$SRC_DIR/scripts/phoenix" "$tmp/bin/phoenix"
  printf '%s\n' "$BUILD_REF" > "$tmp/VERSION"
  printf '%s\n' "$COMMIT" > "$tmp/COMMIT"
  date -u +%Y-%m-%dT%H:%M:%SZ > "$tmp/BUILT_AT"
  rm -rf "$RELEASE_DIR" && mv "$tmp" "$RELEASE_DIR"
  ok "Release ready: $RELEASE_DIR"
}

# ---------------------------------------------------------------------------
# 5. Database
# ---------------------------------------------------------------------------
start_mariadb() {
  if has_systemd; then
    local unit=mariadb
    systemctl list-unit-files mariadb.service >/dev/null 2>&1 || unit=mysql
    run systemctl enable --now "$unit" >/dev/null 2>&1 || run systemctl start "$unit"
  elif command -v service >/dev/null 2>&1; then
    run service mariadb start >/dev/null 2>&1 || run service mysql start >/dev/null
  fi
  if [ "$DRY_RUN" = 0 ]; then
    for _ in $(seq 1 30); do mariadb -e 'SELECT 1' >/dev/null 2>&1 && return; sleep 1; done
    die "MariaDB didn't start. Check its logs (journalctl -u mariadb)."
  fi
}

setup_database() {
  step "Setting up the MariaDB database"
  start_mariadb
  if [ -f "$CONFIG" ]; then
    ok "Keeping the existing database settings in $CONFIG"
    return
  fi
  DB_PASSWORD=$(head -c 24 /dev/urandom | od -An -tx1 | tr -d ' \n')
  if [ "$DRY_RUN" = 0 ]; then
    mariadb <<SQL
CREATE DATABASE IF NOT EXISTS phoenix CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;
CREATE USER IF NOT EXISTS 'phoenix'@'localhost' IDENTIFIED BY '$DB_PASSWORD';
ALTER USER 'phoenix'@'localhost' IDENTIFIED BY '$DB_PASSWORD';
GRANT ALL PRIVILEGES ON phoenix.* TO 'phoenix'@'localhost';
FLUSH PRIVILEGES;
SQL
  else
    run mariadb -e "CREATE DATABASE phoenix; CREATE USER 'phoenix'@'localhost' ..."
  fi
  ok "Database 'phoenix' and user 'phoenix' ready"
}

# ---------------------------------------------------------------------------
# 6. Config
# ---------------------------------------------------------------------------
write_config() {
  step "Writing config"
  run mkdir -p "$CONFIG_DIR" "$PREFIX/data/uploads" "$PREFIX/backups" "$LOG_DIR" "$PREFIX/run"
  if [ -f "$CONFIG" ]; then
    ok "Keeping $CONFIG"
  else
    local public_url
    public_url="http://$(hostname -f 2>/dev/null || hostname)"
    [ -n "$DOMAIN" ] && public_url="https://$DOMAIN"
    if [ "$DRY_RUN" = 0 ]; then
      umask 077
      cat > "$CONFIG" <<EOF
# Phoenix Connect config. Edit with \`phoenix config\`, then \`phoenix restart\`.

[server]
bind = "127.0.0.1:$API_PORT"
public_url = "$public_url"
instance_name = "Phoenix Connect"
# "open" lets anyone sign up, "closed" turns sign-up off (the first account can always register).
registration = "open"

[database]
url = "mysql://phoenix:$DB_PASSWORD@localhost:3306/phoenix"
max_connections = 20

[limits]
message_length = 2000
max_servers_per_user = 100

EOF
      umask 022
    fi
    ok "Created $CONFIG with a random database password"
  fi
  if [ "$DRY_RUN" = 0 ]; then
    upgrade_config
    cat > "$INSTALL_ENV" <<EOF
# Written by install.sh; read by the phoenix command. Safe to edit.
PREFIX="$PREFIX"
REPO="$REPO"
DOMAIN="$DOMAIN"
STORAGE="$STORAGE"
WITH_VOICE=$WITH_VOICE
WITH_SEARCH=$WITH_SEARCH
WITH_TRANSCRIPTION=$WITH_TRANSCRIPTION
WHISPER_MODEL="$WHISPER_MODEL"
API_PORT=$API_PORT
WEB_PORT=$WEB_PORT
NODE_BIN="${NODE_BIN:-$(command -v node)}"
SERVICE_USER="$SERVICE_USER"
EOF
    write_caddyfile
  fi
}

# Add sections that newer versions need to an existing config, without touching what's there.
upgrade_config() {
  [ -f "$CONFIG" ] || return 0
  if ! grep -q '^\[storage\]' "$CONFIG"; then
    printf '\n[storage]\nkind = "%s"\npath = "%s"\nmax_upload_mb = 25\n' "$STORAGE" "$PREFIX/data/uploads" >> "$CONFIG"
    info "Added [storage] to $CONFIG"
  fi
  if ! grep -q '^\[safety\]' "$CONFIG"; then
    printf '%s\n' '' '[safety]' \
      '# Files of known child-abuse-material hashes (hex SHA-256 or MD5, one per line), such as the' \
      '# lists NCMEC shares with service providers. Matching uploads are blocked and reported.' \
      'hash_lists = []' >> "$CONFIG"
  fi
  if ! grep -q '^\[embeds\]' "$CONFIG"; then
    printf '%s\n' '' '[embeds]' \
      "# Link previews. Their images load through this server so other sites never see users' IPs." \
      'enabled = true' 'proxy_images = true' >> "$CONFIG"
  fi
  if ! grep -q '^\[gifs\]' "$CONFIG"; then
    printf '%s\n' '' '[gifs]' \
      '# The GIF picker. KLIPY is the free GIF service Discord uses (Tenor closed in 2026).' \
      '# Get a free key at https://partner.klipy.com (API Keys > create a platform), paste it below,' \
      '# then run `phoenix restart`. Or run: phoenix gifs key <your-key>' \
      "provider = \"$GIF_PROVIDER\"" "api_key = \"$GIF_KEY\"" \
      '# How strict GIF search is: off, low, medium or high.' 'content_filter = "medium"' >> "$CONFIG"
    if [ -n "$GIF_KEY" ]; then info "Added [gifs] to $CONFIG"; else info "Added [gifs] to $CONFIG (add a free key to turn on the GIF picker: phoenix gifs key <key>)"; fi
  elif [ -n "$GIF_KEY" ]; then
    sed -i "/^\[gifs\]/,/^\[/ s|^api_key *=.*|api_key = \"$GIF_KEY\"|; /^\[gifs\]/,/^\[/ s|^provider *=.*|provider = \"$GIF_PROVIDER\"|" "$CONFIG"
    info "Set the GIF picker key in $CONFIG"
  fi
  if [ "$WITH_VOICE" = 1 ] && ! grep -q '^\[voice\]' "$CONFIG"; then
    local key secret
    key="phx$(head -c 8 /dev/urandom | od -An -tx1 | tr -d ' \n')"
    secret=$(head -c 32 /dev/urandom | od -An -tx1 | tr -d ' \n')
    printf '\n[voice]\nenabled = true\nurl = "/livekit"\napi_key = "%s"\napi_secret = "%s"\n' "$key" "$secret" >> "$CONFIG"
    info "Added [voice] to $CONFIG"
  fi
  if [ "$WITH_VOICE" = 1 ]; then write_livekit_config; fi
  if [ "$WITH_TRANSCRIPTION" = 1 ] && ! grep -q '^\[transcription\]' "$CONFIG"; then
    printf '%s\n' '' '[transcription]' \
      '# Voice message transcripts and live captions, made on this server by whisper.cpp.' \
      'enabled = true' "url = \"http://127.0.0.1:$WHISPER_PORT/inference\"" 'live_captions = true' >> "$CONFIG"
    info "Added [transcription] to $CONFIG"
  fi
  mkdir -p "$PREFIX/data/uploads"
  if id "$SERVICE_USER" >/dev/null 2>&1; then chown -R "$SERVICE_USER:$SERVICE_USER" "$PREFIX/data"; fi
}

toml_value() { sed -n "/^\[$1\]/,/^\[/ s/^$2 *= *\"\(.*\)\"/\1/p" "$CONFIG" | head -n1; }

write_livekit_config() {
  local key secret external=false
  key=$(toml_value voice api_key); secret=$(toml_value voice api_secret)
  [ -n "$key" ] && [ -n "$secret" ] || return 0
  # Behind a domain the server is reachable from the internet, so ask a STUN server for the public IP.
  [ -n "$DOMAIN" ] && external=true
  umask 077
  cat > "$CONFIG_DIR/livekit.yaml" <<EOF
# LiveKit voice and video server, managed by install.sh. Keys must match [voice] in phoenix.toml.
port: 7880
bind_addresses: ["127.0.0.1"]
rtc:
  tcp_port: $VOICE_TCP_PORT
  udp_port: $VOICE_UDP_PORT
  use_external_ip: $external
keys:
  $key: $secret
room:
  auto_create: true
  empty_timeout: 300
logging:
  level: info
EOF
  umask 022
  if id "$SERVICE_USER" >/dev/null 2>&1; then chown root:"$SERVICE_USER" "$CONFIG_DIR/livekit.yaml"; chmod 640 "$CONFIG_DIR/livekit.yaml"; fi
}

write_caddyfile() {
  local site=":80"
  [ -n "$DOMAIN" ] && site="$DOMAIN"
  cat > "$CONFIG_DIR/Caddyfile" <<EOF
# Phoenix Connect reverse proxy. With a domain, Caddy gets and renews HTTPS certificates automatically.
$site {
	encode zstd gzip
	handle_path /livekit/* {
		reverse_proxy 127.0.0.1:7880
	}
	@api path /api/* /gateway /discord-gateway
	reverse_proxy @api 127.0.0.1:$API_PORT
	reverse_proxy 127.0.0.1:$WEB_PORT
	header {
		Strict-Transport-Security "max-age=31536000"
		X-Content-Type-Options nosniff
		Referrer-Policy strict-origin-when-cross-origin
		-Server
	}
}
EOF
}

# ---------------------------------------------------------------------------
# 7. Services
# ---------------------------------------------------------------------------
setup_user() {
  if ! id "$SERVICE_USER" >/dev/null 2>&1; then
    run useradd --system --home-dir "$PREFIX" --shell /usr/sbin/nologin "$SERVICE_USER"
  fi
  run chown -R "$SERVICE_USER:$SERVICE_USER" "$PREFIX/data" "$LOG_DIR" "$PREFIX/run"
  run chown root:"$SERVICE_USER" "$CONFIG"
  run chmod 640 "$CONFIG"
}

install_services() {
  step "Setting up services"
  setup_user
  if ! has_systemd; then
    info "No systemd here (container or WSL without systemd): \`phoenix start\` runs the services directly."
    return
  fi
  local node="${NODE_BIN:-$(command -v node)}"
  [ "$DRY_RUN" = 1 ] && { info "Would write phoenix-api, phoenix-web and phoenix-proxy systemd units"; return; }
  cat > /etc/systemd/system/phoenix-api.service <<EOF
[Unit]
Description=Phoenix Connect API and gateway
After=network-online.target mariadb.service
Wants=network-online.target

[Service]
User=$SERVICE_USER
Environment=PHOENIX_CONFIG=$CONFIG
ExecStart=$PREFIX/current/bin/phoenix-server serve
Restart=on-failure
RestartSec=3
NoNewPrivileges=true
ProtectSystem=strict
ReadWritePaths=$PREFIX/data
ProtectHome=true
PrivateTmp=true

[Install]
WantedBy=multi-user.target
EOF
  cat > /etc/systemd/system/phoenix-web.service <<EOF
[Unit]
Description=Phoenix Connect web app
After=network-online.target phoenix-api.service

[Service]
User=$SERVICE_USER
WorkingDirectory=$PREFIX/current/web
Environment=NODE_ENV=production PORT=$WEB_PORT HOSTNAME=127.0.0.1 NEXT_TELEMETRY_DISABLED=1 PHOENIX_API_ORIGIN=http://127.0.0.1:$API_PORT
ExecStart=$node $PREFIX/current/web/server.js
Restart=on-failure
RestartSec=3
NoNewPrivileges=true
ProtectSystem=strict
ProtectHome=true
PrivateTmp=true

[Install]
WantedBy=multi-user.target
EOF
  cat > /etc/systemd/system/phoenix-proxy.service <<EOF
[Unit]
Description=Phoenix Connect HTTPS proxy (Caddy)
After=network-online.target
Wants=network-online.target

[Service]
Environment=XDG_DATA_HOME=$PREFIX/data/caddy XDG_CONFIG_HOME=$PREFIX/data/caddy
ExecStart=$(command -v caddy) run --config $CONFIG_DIR/Caddyfile --adapter caddyfile
ExecReload=$(command -v caddy) reload --config $CONFIG_DIR/Caddyfile --adapter caddyfile
Restart=on-failure
AmbientCapabilities=CAP_NET_BIND_SERVICE

[Install]
WantedBy=multi-user.target
EOF
  local units="phoenix-api phoenix-web phoenix-proxy"
  if [ "$WITH_VOICE" = 1 ]; then
    cat > /etc/systemd/system/phoenix-voice.service <<EOF
[Unit]
Description=Phoenix Connect voice and video (LiveKit)
After=network-online.target
Wants=network-online.target

[Service]
User=$SERVICE_USER
ExecStart=$TOOLS/livekit/livekit-server --config $CONFIG_DIR/livekit.yaml
Restart=on-failure
RestartSec=3
LimitNOFILE=65536
NoNewPrivileges=true
ProtectSystem=strict
ProtectHome=true
PrivateTmp=true

[Install]
WantedBy=multi-user.target
EOF
    units="$units phoenix-voice"
  fi
  if [ "$WITH_TRANSCRIPTION" = 1 ]; then
    cat > /etc/systemd/system/phoenix-whisper.service <<EOF
[Unit]
Description=Phoenix Connect speech-to-text (whisper.cpp)
After=network-online.target

[Service]
User=$SERVICE_USER
WorkingDirectory=$PREFIX/data/whisper
ExecStart=$TOOLS/whisper/whisper-server --host 127.0.0.1 --port $WHISPER_PORT -m $PREFIX/data/whisper/model.bin --convert -l auto -t $(( $(nproc 2>/dev/null || echo 2) > 4 ? 4 : $(nproc 2>/dev/null || echo 2) ))
Restart=on-failure
RestartSec=3
Nice=5
NoNewPrivileges=true
ProtectSystem=strict
ReadWritePaths=$PREFIX/data/whisper
ProtectHome=true
PrivateTmp=true

[Install]
WantedBy=multi-user.target
EOF
    units="$units phoenix-whisper"
  fi
  # The distro's own caddy.service serves a placeholder page on :80; Phoenix runs its own Caddy instead.
  if systemctl is-enabled caddy >/dev/null 2>&1 && grep -q '/usr/share/caddy' /etc/caddy/Caddyfile 2>/dev/null; then
    systemctl disable --now caddy >/dev/null 2>&1 || true
    info "Turned off the default caddy service (it only served a placeholder page)."
  fi
  systemctl daemon-reload
  # shellcheck disable=SC2086
  systemctl enable $units >/dev/null 2>&1
  ok "systemd services: $units"
}

# ---------------------------------------------------------------------------
# 8. Switch over, migrate, start
# ---------------------------------------------------------------------------
activate() {
  step "Switching to the new build"
  if [ "$DRY_RUN" = 1 ]; then run ln -sfn "$RELEASE_DIR" "$PREFIX/current"; return; fi
  PHOENIX_CONFIG="$CONFIG" "$RELEASE_DIR/bin/phoenix-server" migrate
  ok "Database migrations applied"
  local old=""
  [ -L "$PREFIX/current" ] && old=$(readlink -f "$PREFIX/current")
  if [ -n "$old" ] && [ "$old" != "$(readlink -f "$RELEASE_DIR")" ]; then
    ln -sfn "$old" "$PREFIX/previous"
  fi
  ln -sfn "$RELEASE_DIR" "$PREFIX/current.new" && mv -Tf "$PREFIX/current.new" "$PREFIX/current"
  install -m 755 "$RELEASE_DIR/bin/phoenix" /usr/local/bin/phoenix
  ok "Installed the phoenix command at /usr/local/bin/phoenix"
  # Keep the three newest releases (plus current and previous).
  local keep; keep=$( (readlink -f "$PREFIX/current"; readlink -f "$PREFIX/previous" 2>/dev/null) | sort -u)
  ls -1dt "$RELEASES"/*/ 2>/dev/null | tail -n +4 | while read -r d; do
    d=${d%/}
    if ! grep -qx "$(readlink -f "$d")" <<<"$keep"; then rm -rf "$d"; fi
  done
  /usr/local/bin/phoenix restart
}

backup_before_update() {
  if [ "$MODE" = update ] && [ "$DRY_RUN" = 0 ] && [ -x /usr/local/bin/phoenix ]; then
    step "Backing up before updating"
    /usr/local/bin/phoenix backup
  fi
}

finish() {
  local url
  url="http://$(hostname -I 2>/dev/null | awk '{print $1}')"
  [ -n "$DOMAIN" ] && url="https://$DOMAIN"
  printf '\n%sPhoenix Connect is %s.%s\n\n' "$GREEN$BOLD" "$([ "$MODE" = update ] && echo updated || echo installed)" "$RESET"
  printf '  Version:  %s (%s)\n' "$BUILD_REF" "${COMMIT:0:12}"
  printf '  Open:     %s\n' "$url"
  if [ "$MODE" = install ]; then
    printf '\n  The first account you create becomes the %sOwner%s of this server.\n' "$BOLD" "$RESET"
  fi
  if [ "$WITH_VOICE" = 1 ]; then
    printf '\n  Voice and video need these ports open in your firewall: TCP 80, 443, %s and UDP %s.\n' "$VOICE_TCP_PORT" "$VOICE_UDP_PORT"
  fi
  if [ "$WITH_TRANSCRIPTION" = 1 ]; then
    printf '\n  Voice messages and live captions are transcribed on this server (whisper.cpp, model %s).\n' "$WHISPER_MODEL"
  fi
  printf '\n  Useful commands:  phoenix status   phoenix logs   phoenix update   phoenix help\n\n'
}

main() {
  printf '%sPhoenix Connect %s%s\n' "$ORANGE$BOLD" "$([ "$MODE" = update ] && echo updater || echo installer)" "$RESET"
  [ "$DRY_RUN" = 1 ] && printf '%s   Dry run: nothing will be changed.%s\n' "$YELLOW" "$RESET"
  check_system
  if [ "$MODE" = install ]; then install_packages; else install_rust; install_node; fi
  backup_before_update
  fetch_source
  build
  build_livekit
  build_whisper
  if [ "$MODE" = install ]; then
    setup_database
    write_config
    install_services
  else
    start_mariadb
    if [ "$DRY_RUN" = 0 ]; then upgrade_config; write_caddyfile; fi
    install_services
  fi
  activate
  finish
}

main
