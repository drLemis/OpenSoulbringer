#!/usr/bin/env bash
# Build the OpenSoulbringer Linux or macOS release distribution folder.
#
# Creates dist/opensoulbringer-<version>-<platform>/ with the engine and
# launcher binaries, example config, release docs, LICENSE, version.json, and
# SHA256SUMS.txt. The distribution never contains original Soulbringer game
# data.
set -euo pipefail

usage() {
    cat <<'EOF'
Usage: scripts/build_dist.sh [OPTIONS]

Options:
  --platform <LABEL>     Distribution platform label:
                         linux-x64, linux-arm64, macos-x64, macos-arm64,
                         or macos-universal.
  --target <TRIPLE>      Rust target triple for the cargo build.
  --target-dir <DIR>     Cargo target directory (default: target).
  --zigbuild-glibc <VER> Build Linux glibc binaries with cargo-zigbuild and
                         Zig for the given glibc version (for example 2.31).
                         Requires the Zig compiler on PATH and cargo-zigbuild.
  --binary-dir <DIR>     Use prebuilt binaries from this directory instead of
                         a cargo build. Required for macos-universal.
  --skip-build           Reuse existing release binaries from the computed
                         target directory.
  --skip-archive         Do not create the tar.gz archive.
  -h, --help             Show this help.

Examples:
  scripts/build_dist.sh --target x86_64-unknown-linux-gnu --platform linux-x64 --zigbuild-glibc 2.31

  scripts/build_dist.sh --skip-build --binary-dir stage --platform macos-universal
EOF
}

platform=""
target=""
target_dir="target"
zigbuild_glibc=""
binary_dir=""
skip_build=0
skip_archive=0

while [[ $# -gt 0 ]]; do
    case "$1" in
        --platform)
            platform="${2:-}"
            shift 2
            ;;
        --target)
            target="${2:-}"
            shift 2
            ;;
        --target-dir)
            target_dir="${2:-}"
            shift 2
            ;;
        --zigbuild-glibc)
            zigbuild_glibc="${2:-}"
            shift 2
            ;;
        --binary-dir)
            binary_dir="${2:-}"
            shift 2
            ;;
        --skip-build)
            skip_build=1
            shift
            ;;
        --skip-archive)
            skip_archive=1
            shift
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            echo "error: unknown argument: $1" >&2
            usage >&2
            exit 2
            ;;
    esac
done

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$repo_root"

if [[ ! -f Cargo.toml ]]; then
    echo "error: cannot find Cargo.toml at repo root '$repo_root'" >&2
    exit 1
fi

version="$(awk -F '"' '/^version[[:space:]]*=/ { print $2; exit }' Cargo.toml)"
if [[ -z "$version" ]]; then
    echo "error: cannot read package version from Cargo.toml" >&2
    exit 1
fi

schema_version="$(sed -n 's/.*pub const CURRENT_SCHEMA_VERSION: u32 = \([0-9][0-9]*\).*/\1/p' src/config/mod.rs | head -n 1)"
if [[ -z "$schema_version" ]]; then
    echo "error: cannot read CURRENT_SCHEMA_VERSION from src/config/mod.rs" >&2
    exit 1
fi

if [[ -z "$platform" ]]; then
    os_name="$(uname -s)"
    arch_name="$(uname -m)"
    if [[ -n "$target" ]]; then
        case "$target" in
            x86_64-unknown-linux-*) platform="linux-x64" ;;
            aarch64-unknown-linux-*) platform="linux-arm64" ;;
            x86_64-apple-darwin) platform="macos-x64" ;;
            aarch64-apple-darwin) platform="macos-arm64" ;;
            *)
                echo "error: cannot infer platform from target '$target'; pass --platform" >&2
                exit 2
                ;;
        esac
    else
        case "$os_name:$arch_name" in
            Linux:x86_64) platform="linux-x64" ;;
            Linux:aarch64|Linux:arm64) platform="linux-arm64" ;;
            Darwin:x86_64) platform="macos-x64" ;;
            Darwin:arm64) platform="macos-arm64" ;;
            *)
                echo "error: unsupported host '$os_name:$arch_name'; pass --platform" >&2
                exit 2
                ;;
        esac
    fi
fi

if [[ -n "$zigbuild_glibc" ]]; then
    case "$platform" in
        linux-x64) target="${target:-x86_64-unknown-linux-gnu}" ;;
        linux-arm64) target="${target:-aarch64-unknown-linux-gnu}" ;;
        *)
            echo "error: --zigbuild-glibc is supported only for linux-x64 and linux-arm64" >&2
            exit 2
            ;;
    esac
    case "$target" in
        *-linux-gnu) ;;
        *)
            echo "error: --zigbuild-glibc requires a *-linux-gnu target, got '$target'" >&2
            exit 2
            ;;
    esac
fi

case "$platform" in
    linux-x64)
        platform_title="Linux x64"
        graphics_requirement="- Vulkan graphics adapter for windowed play."
        platform_notes="This archive contains the Linux x64 engine and launcher binaries. Windowed play uses X11 or Wayland. Real audio output is not enabled in 0.2.0, so the engine uses a silent Null audio backend."
        runtime_kind="native-glibc"
        runtime_label="Linux x64 glibc binary"
        if [[ -n "$zigbuild_glibc" ]]; then
            platform_requirement="- Linux x64 with glibc $zigbuild_glibc or newer, a Vulkan loader, and a Vulkan driver."
            platform_notes="This archive contains the Linux x64 engine and launcher binaries. The binary targets glibc $zigbuild_glibc or newer. Windowed play uses X11 or Wayland. Real audio output is not enabled in 0.2.0, so the engine uses a silent Null audio backend."
            runtime_kind="glibc-$zigbuild_glibc"
            runtime_label="GNU/Linux binary targeting glibc $zigbuild_glibc"
            runtime_requirement="- GNU/Linux x86_64 with glibc $zigbuild_glibc or newer."
        fi
        launcher_command="     ./opensoulbringer-launcher"
        launcher_checks=$'     ./opensoulbringer-launcher --validate-root "/path/to/Soulbringer"\n     ./opensoulbringer-launcher --print-command --config config.example.toml --data-root "/path/to/Soulbringer"\n     ./opensoulbringer-launcher --help'
        engine_commands=$'     ./opensoulbringer --version\n     ./opensoulbringer --help\n     ./opensoulbringer play --data-root "/path/to/Soulbringer" --map eriv\n     ./opensoulbringer play --data-root "/path/to/Soulbringer" --map eriv --seed 0 --headless --auto-quit-after-ticks 2 --save-dir "/tmp/opensb-save"\n     ./opensoulbringer replay --data-root "/path/to/Soulbringer" --map eriv --seed 0 --ticks 2 --checkpoint-ticks 2 --checkpoint-dir "/tmp/opensb-check" --frames-dir "/tmp/opensb-check" --parity --quiet\n     ./opensoulbringer inspect --help'
        quick_start_commands=$'```bash\n./opensoulbringer-launcher --data-root "/path/to/Soulbringer"\n./opensoulbringer play --data-root "/path/to/Soulbringer" --save-dir "$HOME/opensoulbringer-save"\n```'
        engine_command_examples=$'```bash\n./opensoulbringer --version\n./opensoulbringer --help\n./opensoulbringer play --data-root "/path/to/Soulbringer" --map eriv\n./opensoulbringer play --data-root "/path/to/Soulbringer" --map eriv --seed 0 --headless --auto-quit-after-ticks 2 --save-dir "/tmp/opensb-save"\n./opensoulbringer replay --data-root "/path/to/Soulbringer" --map eriv --seed 0 --ticks 2 --checkpoint-ticks 2 --checkpoint-dir "/tmp/opensb-check" --frames-dir "/tmp/opensb-check" --parity --quiet\n./opensoulbringer inspect --help\n```'
        verification_examples=$'```bash\nsha256sum opensoulbringer opensoulbringer-launcher\ncat SHA256SUMS.txt\n```'
        if [[ -z "$zigbuild_glibc" ]]; then
            if [[ "$target" == *musl* ]]; then
                platform_requirement="- Linux x64 with a Vulkan loader and driver."
                runtime_kind="musl-static"
                runtime_label="Statically linked musl binary"
                runtime_requirement="- Statically linked musl binary. No specific glibc version is required."
            else
                platform_requirement="- Linux x64 with a Vulkan loader and driver."
                runtime_requirement="- Native Linux binary built for this system. It may require a compatible glibc and system libraries."
            fi
        fi
        ;;
    linux-arm64)
        platform_title="Linux ARM64"
        platform_requirement="- Linux ARM64 with a Vulkan loader and driver."
        graphics_requirement="- Vulkan graphics adapter for windowed play."
        platform_notes="This archive contains the Linux ARM64 engine and launcher binaries. Windowed play uses X11 or Wayland. Real audio output is not enabled in 0.2.0, so the engine uses a silent Null audio backend."
        runtime_kind="native-glibc"
        runtime_label="Linux ARM64 glibc binary"
        runtime_requirement="- GNU/Linux ARM64 with a compatible glibc, Vulkan loader, and Vulkan driver."
        if [[ -n "$zigbuild_glibc" ]]; then
            platform_requirement="- Linux ARM64 with glibc $zigbuild_glibc or newer, a Vulkan loader, and a Vulkan driver."
            runtime_kind="glibc-$zigbuild_glibc"
            runtime_label="GNU/Linux ARM64 binary targeting glibc $zigbuild_glibc"
            runtime_requirement="- GNU/Linux ARM64 with glibc $zigbuild_glibc or newer."
        fi
        launcher_command="     ./opensoulbringer-launcher"
        launcher_checks=$'     ./opensoulbringer-launcher --validate-root "/path/to/Soulbringer"\n     ./opensoulbringer-launcher --print-command --config config.example.toml --data-root "/path/to/Soulbringer"\n     ./opensoulbringer-launcher --help'
        engine_commands=$'     ./opensoulbringer --version\n     ./opensoulbringer --help\n     ./opensoulbringer play --data-root "/path/to/Soulbringer" --map eriv\n     ./opensoulbringer play --data-root "/path/to/Soulbringer" --map eriv --seed 0 --headless --auto-quit-after-ticks 2 --save-dir "/tmp/opensb-save"\n     ./opensoulbringer replay --data-root "/path/to/Soulbringer" --map eriv --seed 0 --ticks 2 --checkpoint-ticks 2 --checkpoint-dir "/tmp/opensb-check" --frames-dir "/tmp/opensb-check" --parity --quiet\n     ./opensoulbringer inspect --help'
        quick_start_commands=$'```bash\n./opensoulbringer-launcher --data-root "/path/to/Soulbringer"\n./opensoulbringer play --data-root "/path/to/Soulbringer" --save-dir "$HOME/opensoulbringer-save"\n```'
        engine_command_examples=$'```bash\n./opensoulbringer --version\n./opensoulbringer --help\n./opensoulbringer play --data-root "/path/to/Soulbringer" --map eriv\n./opensoulbringer play --data-root "/path/to/Soulbringer" --map eriv --seed 0 --headless --auto-quit-after-ticks 2 --save-dir "/tmp/opensb-save"\n./opensoulbringer replay --data-root "/path/to/Soulbringer" --map eriv --seed 0 --ticks 2 --checkpoint-ticks 2 --checkpoint-dir "/tmp/opensb-check" --frames-dir "/tmp/opensb-check" --parity --quiet\n./opensoulbringer inspect --help\n```'
        verification_examples=$'```bash\nsha256sum opensoulbringer opensoulbringer-launcher\ncat SHA256SUMS.txt\n```'
        runtime_requirement="- Statically linked musl binary. No specific glibc version is required."
        ;;
    macos-x64|macos-arm64|macos-universal)
        if [[ "$platform" == "macos-universal" ]]; then
            platform_title="macOS universal (Intel and Apple Silicon)"
            runtime_kind="universal"
            runtime_label="Universal binary (x86_64 and arm64)"
            runtime_requirement="- Universal binary for macOS 12 or newer on Intel and Apple Silicon."
        elif [[ "$platform" == "macos-x64" ]]; then
            platform_title="macOS x64"
            runtime_kind="x86_64"
            runtime_label="macOS x86_64 binary"
            runtime_requirement="- macOS 12 or newer on Intel."
        else
            platform_title="macOS ARM64"
            runtime_kind="arm64"
            runtime_label="macOS arm64 binary"
            runtime_requirement="- macOS 12 or newer on Apple Silicon."
        fi
        platform_requirement="- macOS desktop session with a Metal-capable graphics adapter."
        graphics_requirement="- Metal graphics adapter for windowed play."
        platform_notes="This archive contains the macOS engine and launcher binaries. Windowed play uses Cocoa and Metal. Real audio output is not enabled in 0.2.0, so the engine uses a silent Null audio backend."
        launcher_command="     ./opensoulbringer-launcher"
        launcher_checks=$'     ./opensoulbringer-launcher --validate-root "/path/to/Soulbringer"\n     ./opensoulbringer-launcher --print-command --config config.example.toml --data-root "/path/to/Soulbringer"\n     ./opensoulbringer-launcher --help'
        engine_commands=$'     ./opensoulbringer --version\n     ./opensoulbringer --help\n     ./opensoulbringer play --data-root "/path/to/Soulbringer" --map eriv\n     ./opensoulbringer play --data-root "/path/to/Soulbringer" --map eriv --seed 0 --headless --auto-quit-after-ticks 2 --save-dir "/tmp/opensb-save"\n     ./opensoulbringer replay --data-root "/path/to/Soulbringer" --map eriv --seed 0 --ticks 2 --checkpoint-ticks 2 --checkpoint-dir "/tmp/opensb-check" --frames-dir "/tmp/opensb-check" --parity --quiet\n     ./opensoulbringer inspect --help'
        quick_start_commands=$'```bash\n./opensoulbringer-launcher --data-root "/path/to/Soulbringer"\n./opensoulbringer play --data-root "/path/to/Soulbringer" --save-dir "$HOME/opensoulbringer-save"\n```'
        engine_command_examples=$'```bash\n./opensoulbringer --version\n./opensoulbringer --help\n./opensoulbringer play --data-root "/path/to/Soulbringer" --map eriv\n./opensoulbringer play --data-root "/path/to/Soulbringer" --map eriv --seed 0 --headless --auto-quit-after-ticks 2 --save-dir "/tmp/opensb-save"\n./opensoulbringer replay --data-root "/path/to/Soulbringer" --map eriv --seed 0 --ticks 2 --checkpoint-ticks 2 --checkpoint-dir "/tmp/opensb-check" --frames-dir "/tmp/opensb-check" --parity --quiet\n./opensoulbringer inspect --help\n```'
        verification_examples=$'```bash\nshasum -a 256 opensoulbringer opensoulbringer-launcher\ncat SHA256SUMS.txt\n```'
        ;;
    *)
        echo "error: unsupported platform '$platform'; expected linux-x64, linux-arm64, macos-x64, macos-arm64, or macos-universal" >&2
        exit 2
        ;;
esac

if [[ "$platform" == "macos-universal" && -z "$binary_dir" ]]; then
    echo "error: macos-universal requires --binary-dir with lipo-combined binaries" >&2
    exit 2
fi

if [[ -n "$binary_dir" ]]; then
    binary_dir="$(cd "$binary_dir" && pwd)"
    engine_source="$binary_dir/opensoulbringer"
    launcher_source="$binary_dir/opensoulbringer-launcher"
    skip_build=1
    release_dir=""
else
    if [[ "$target_dir" != /* ]]; then
        target_dir="$repo_root/$target_dir"
    fi
    if [[ -n "$target" ]]; then
        release_dir="$target_dir/$target/release"
    else
        release_dir="$target_dir/release"
    fi
    engine_source="$release_dir/opensoulbringer"
    launcher_source="$release_dir/opensoulbringer-launcher"
fi

if [[ $skip_build -eq 0 ]]; then
    if [[ -n "$zigbuild_glibc" ]]; then
        if ! command -v zig >/dev/null 2>&1; then
            echo "error: --zigbuild-glibc requires zig on PATH" >&2
            exit 1
        fi
        if ! command -v cargo-zigbuild >/dev/null 2>&1; then
            echo "error: --zigbuild-glibc requires cargo-zigbuild (cargo install cargo-zigbuild)" >&2
            exit 1
        fi
        echo "Building OpenSoulbringer $version for $platform (cargo zigbuild glibc $zigbuild_glibc)..."
        CARGO_TARGET_DIR="$target_dir" cargo zigbuild --locked --release --features launcher \
            --bin opensoulbringer --bin opensoulbringer-launcher \
            --target "$target.$zigbuild_glibc"
    else
        echo "Building OpenSoulbringer $version for $platform..."
        build_args=(build --locked --release --features launcher --bin opensoulbringer --bin opensoulbringer-launcher)
        if [[ -n "$target" ]]; then
            build_args+=(--target "$target")
        fi
        CARGO_TARGET_DIR="$target_dir" cargo "${build_args[@]}"
    fi
fi

for path in "$engine_source" "$launcher_source"; do
    if [[ ! -f "$path" ]]; then
        echo "error: expected release binary not found: $path" >&2
        exit 1
    fi
done

dist_root="$repo_root/dist"
dist_name="opensoulbringer-$version-$platform"
dist_dir="$dist_root/$dist_name"
archive_path="$dist_root/$dist_name.tar.gz"

rm -rf "$dist_dir"
rm -f "$archive_path"
mkdir -p "$dist_dir"
cp "$engine_source" "$dist_dir/opensoulbringer"
cp "$launcher_source" "$dist_dir/opensoulbringer-launcher"
chmod +x "$dist_dir/opensoulbringer" "$dist_dir/opensoulbringer-launcher"

cp "$repo_root/config.example.toml" "$dist_dir/config.example.toml"
cp "$repo_root/LICENSE" "$dist_dir/LICENSE"
for doc in PLAY_GUIDE.md FEATURE_MATRIX.md PARITY_MATRIX.md DATA_POLICY.md THIRD_PARTY_NOTICES.md RELEASE_CHECKLIST.md; do
    cp "$repo_root/docs/$doc" "$dist_dir/$doc"
done

render_template() {
    local template="$1"
    local output="$2"
    OSB_VERSION="$version" \
    OSB_PLATFORM_TITLE="$platform_title" \
    OSB_PLATFORM_REQUIREMENT="$platform_requirement" \
    OSB_GRAPHICS_REQUIREMENT="$graphics_requirement" \
    OSB_RUNTIME_REQUIREMENT="$runtime_requirement" \
    OSB_PLATFORM_NOTES="$platform_notes" \
    OSB_EXE_SUFFIX="" \
    OSB_QUICK_START_COMMANDS="$quick_start_commands" \
    OSB_ENGINE_COMMAND_EXAMPLES="$engine_command_examples" \
    OSB_VERIFICATION_EXAMPLES="$verification_examples" \
    OSB_LAUNCHER_COMMAND="$launcher_command" \
    OSB_LAUNCHER_CHECKS="$launcher_checks" \
    OSB_ENGINE_COMMANDS="$engine_commands" \
    awk '
        function replace_all(text, token, value,   out, pos) {
            out = ""
            while ((pos = index(text, token)) > 0) {
                out = out substr(text, 1, pos - 1) value
                text = substr(text, pos + length(token))
            }
            return out text
        }
        {
            line = $0
            line = replace_all(line, "{{VERSION}}", ENVIRON["OSB_VERSION"])
            line = replace_all(line, "{{PLATFORM_TITLE}}", ENVIRON["OSB_PLATFORM_TITLE"])
            line = replace_all(line, "{{PLATFORM_REQUIREMENT}}", ENVIRON["OSB_PLATFORM_REQUIREMENT"])
            line = replace_all(line, "{{GRAPHICS_REQUIREMENT}}", ENVIRON["OSB_GRAPHICS_REQUIREMENT"])
            line = replace_all(line, "{{RUNTIME_REQUIREMENT}}", ENVIRON["OSB_RUNTIME_REQUIREMENT"])
            line = replace_all(line, "{{PLATFORM_NOTES}}", ENVIRON["OSB_PLATFORM_NOTES"])
            line = replace_all(line, "{{EXE_SUFFIX}}", ENVIRON["OSB_EXE_SUFFIX"])
            line = replace_all(line, "{{QUICK_START_COMMANDS}}", ENVIRON["OSB_QUICK_START_COMMANDS"])
            line = replace_all(line, "{{ENGINE_COMMAND_EXAMPLES}}", ENVIRON["OSB_ENGINE_COMMAND_EXAMPLES"])
            line = replace_all(line, "{{VERIFICATION_EXAMPLES}}", ENVIRON["OSB_VERIFICATION_EXAMPLES"])
            line = replace_all(line, "{{LAUNCHER_COMMAND}}", ENVIRON["OSB_LAUNCHER_COMMAND"])
            line = replace_all(line, "{{LAUNCHER_CHECKS}}", ENVIRON["OSB_LAUNCHER_CHECKS"])
            line = replace_all(line, "{{ENGINE_COMMANDS}}", ENVIRON["OSB_ENGINE_COMMANDS"])
            print line
        }
    ' "$template" > "$output"
}

render_template "$repo_root/docs/release/README.template.md" "$dist_dir/README.md"
render_template "$repo_root/docs/release/QUICKSTART.template.txt" "$dist_dir/QUICKSTART.txt"

can_execute=0
case "$platform" in
    linux-*)
        if [[ "$(uname -s)" == "Linux" ]]; then
            host_arch="$(uname -m)"
            case "$platform:$host_arch" in
                linux-x64:x86_64|linux-arm64:aarch64|linux-arm64:arm64) can_execute=1 ;;
            esac
        fi
        ;;
    macos-*)
        if [[ "$(uname -s)" == "Darwin" ]]; then
            can_execute=1
        fi
        ;;
esac

if [[ $can_execute -eq 1 ]]; then
    expected_engine="opensoulbringer $version"
    expected_launcher="opensoulbringer-launcher $version"
    actual_engine="$("$dist_dir/opensoulbringer" --version)"
    if [[ "$actual_engine" != "$expected_engine" ]]; then
        echo "error: engine version mismatch: got '$actual_engine', expected '$expected_engine'" >&2
        exit 1
    fi
    actual_launcher="$("$dist_dir/opensoulbringer-launcher" --version)"
    if [[ "$actual_launcher" != "$expected_launcher" ]]; then
        echo "error: launcher version mismatch: got '$actual_launcher', expected '$expected_launcher'" >&2
        exit 1
    fi
else
    echo "Skipping binary --version checks: target architecture does not match this host."
fi

if command -v git >/dev/null 2>&1; then
    git_commit="$(git rev-parse HEAD)"
    dirty_count="$(git status --porcelain | sed '/^$/d' | wc -l | tr -d ' ')"
    if [[ "$dirty_count" -gt 0 ]]; then
        git_dirty="true"
    else
        git_dirty="false"
    fi
else
    echo "error: git was not found on PATH" >&2
    exit 1
fi

sha256_file() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | awk '{ print $1 }'
    else
        shasum -a 256 "$1" | awk '{ print $1 }'
    fi
}

engine_size="$(wc -c < "$dist_dir/opensoulbringer" | tr -d ' ')"
launcher_size="$(wc -c < "$dist_dir/opensoulbringer-launcher" | tr -d ' ')"
engine_sha="$(sha256_file "$dist_dir/opensoulbringer")"
launcher_sha="$(sha256_file "$dist_dir/opensoulbringer-launcher")"

cat > "$dist_dir/version.json" <<EOF
{
  "manifest_version": 1,
  "package": "opensoulbringer",
  "package_version": "$version",
  "config_schema_version": $schema_version,
  "target": "$platform",
  "runtime": "$runtime_kind",
  "runtime_label": "$runtime_label",
  "git_commit": "$git_commit",
  "git_dirty": $git_dirty,
  "git_dirty_file_count": $dirty_count,
  "engine": {
    "file": "opensoulbringer",
    "size_bytes": $engine_size,
    "sha256": "$engine_sha"
  },
  "launcher": {
    "file": "opensoulbringer-launcher",
    "size_bytes": $launcher_size,
    "sha256": "$launcher_sha"
  }
}
EOF

expected_files=(
    opensoulbringer
    opensoulbringer-launcher
    config.example.toml
    README.md
    QUICKSTART.txt
    PLAY_GUIDE.md
    FEATURE_MATRIX.md
    PARITY_MATRIX.md
    DATA_POLICY.md
    THIRD_PARTY_NOTICES.md
    RELEASE_CHECKLIST.md
    LICENSE
    version.json
    SHA256SUMS.txt
)
for name in "${expected_files[@]}"; do
    if [[ "$name" == "SHA256SUMS.txt" ]]; then
        continue
    fi
    if [[ ! -f "$dist_dir/$name" ]]; then
        echo "error: missing expected dist file: $dist_dir/$name" >&2
        exit 1
    fi
done

unexpected=""
for path in "$dist_dir"/*; do
    name="$(basename "$path")"
    found=0
    for expected in "${expected_files[@]}"; do
        if [[ "$name" == "$expected" ]]; then
            found=1
            break
        fi
    done
    if [[ $found -eq 0 ]]; then
        unexpected="$unexpected $name"
    fi
done
if [[ -n "$unexpected" ]]; then
    echo "error: unexpected file(s) in dist folder:$unexpected" >&2
    exit 1
fi

sum_path="$dist_dir/SHA256SUMS.txt"
: > "$sum_path"
while IFS= read -r path; do
    name="$(basename "$path")"
    if [[ "$name" == "SHA256SUMS.txt" ]]; then
        continue
    fi
    hash="$(sha256_file "$path" | tr '[:upper:]' '[:lower:]')"
    size="$(wc -c < "$path" | tr -d ' ')"
    printf '%s  %s  %s\n' "$hash" "$size" "$name" >> "$sum_path"
done < <(find "$dist_dir" -maxdepth 1 -type f | LC_ALL=C sort)

# Verify every checksum line against the staged files.
while IFS= read -r line; do
    if [[ ! "$line" =~ ^([0-9a-f]{64})\ \ ([0-9]+)\ \ (.+)$ ]]; then
        echo "error: malformed SHA256SUMS.txt line: $line" >&2
        exit 1
    fi
    expected_hash="${BASH_REMATCH[1]}"
    expected_size="${BASH_REMATCH[2]}"
    file_name="${BASH_REMATCH[3]}"
    file_path="$dist_dir/$file_name"
    if [[ ! -f "$file_path" ]]; then
        echo "error: SHA256SUMS.txt names a missing file: $file_name" >&2
        exit 1
    fi
    actual_hash="$(sha256_file "$file_path" | tr '[:upper:]' '[:lower:]')"
    actual_size="$(wc -c < "$file_path" | tr -d ' ')"
    if [[ "$actual_hash" != "$expected_hash" || "$actual_size" != "$expected_size" ]]; then
        echo "error: SHA256SUMS.txt mismatch for $file_name" >&2
        exit 1
    fi
done < "$sum_path"

if [[ $skip_archive -eq 0 ]]; then
    tar -czf "$archive_path" -C "$dist_root" "$dist_name"
fi

echo
echo "Distribution folder: $dist_dir"
while IFS= read -r path; do
    printf '  %-32s %12s bytes\n' "$(basename "$path")" "$(wc -c < "$path" | tr -d ' ')"
done < <(find "$dist_dir" -maxdepth 1 -type f | LC_ALL=C sort)
if [[ $skip_archive -eq 0 ]]; then
    printf 'Archive:             %s (%s bytes)\n' "$archive_path" "$(wc -c < "$archive_path" | tr -d ' ')"
fi
echo
echo 'SHA256SUMS.txt:'
while IFS= read -r line; do
    echo "  $line"
done < "$sum_path"
