#!/usr/bin/env bash
# Read-only local feasibility gate for the pinned Clairic-flash runtime.
#
# This script performs no network access, writes no file, installs nothing,
# starts no model, and executes no GPU kernel. It prints the observed inventory
# and a gate verdict. Exit 0 means the declared local resources could host the
# pinned CUDA runtime; exit 3 means the no-run hardware gate applies.
#
# Pinned inputs, all recorded in manifest.json:
#   Cloudflare/clairic-flash@36ad68b999560f56b57ef16a22180f8cb83c6d77
#   snapshot bytes 19,591,570,263
#   model weight bytes 19,306,216,416 (index total_size)
#   typed head bytes 261,485,564
#   runtime reserve 8 GiB (planning reserve for Python, torch, and CUDA 13 wheels)
#   CUDA working reserve 2 GiB above the bf16 weights

set -uo pipefail

SNAPSHOT_BYTES=19591570263
WEIGHT_BYTES=19306216416
HEAD_BYTES=261485564
RUNTIME_RESERVE_BYTES=8589934592
CUDA_WORKING_RESERVE_BYTES=2147483648
MIN_PYTHON_MINOR=11

failures=()
notes=()

fail() {
  failures+=("$1")
}

note() {
  notes+=("$1")
}

section() {
  printf '\n[%s]\n' "$1"
}

printf 'clairic-hardware-preflight/v1\n'
printf 'generated_at=%s\n' "$(date -u +%Y-%m-%dT%H:%M:%SZ)"
printf 'host=%s\n' "$(hostname)"
printf 'kernel=%s\n' "$(uname -srm)"
printf 'snapshot_bytes=%s\n' "$SNAPSHOT_BYTES"
printf 'weight_bytes=%s\n' "$WEIGHT_BYTES"
printf 'head_bytes=%s\n' "$HEAD_BYTES"
printf 'runtime_reserve_bytes=%s\n' "$RUNTIME_RESERVE_BYTES"
printf 'cuda_working_reserve_bytes=%s\n' "$CUDA_WORKING_RESERVE_BYTES"

section cpu
cpu_model=$(awk -F': ' '/model name/ {print $2; exit}' /proc/cpuinfo)
cpu_threads=$(getconf _NPROCESSORS_ONLN 2>/dev/null || nproc)
printf 'model=%s\n' "${cpu_model:-unknown}"
printf 'threads=%s\n' "$cpu_threads"

section memory
mem_total_kib=$(awk '/^MemTotal:/ {print $2}' /proc/meminfo)
mem_available_kib=$(awk '/^MemAvailable:/ {print $2}' /proc/meminfo)
swap_total_kib=$(awk '/^SwapTotal:/ {print $2}' /proc/meminfo)
swap_free_kib=$(awk '/^SwapFree:/ {print $2}' /proc/meminfo)
mem_total_bytes=$((mem_total_kib * 1024))
mem_available_bytes=$((mem_available_kib * 1024))
printf 'mem_total_bytes=%s\n' "$mem_total_bytes"
printf 'mem_available_bytes=%s\n' "$mem_available_bytes"
printf 'swap_total_bytes=%s\n' "$((swap_total_kib * 1024))"
printf 'swap_free_bytes=%s\n' "$((swap_free_kib * 1024))"
printf 'float32_weight_resident_bytes_estimate=%s\n' "$((WEIGHT_BYTES * 2 + HEAD_BYTES * 2))"
if (( mem_available_bytes < WEIGHT_BYTES * 2 )); then
  note "available RAM is below the float32-weight resident estimate"
fi

section gpu
pci_display=$(lspci 2>/dev/null | grep -Ei 'vga|display|3d' || true)
printf 'pci_display=%s\n' "${pci_display:-none}"
nvidia_pci=$(printf '%s\n' "$pci_display" | grep -Ei nvidia || true)
printf 'nvidia_pci=%s\n' "${nvidia_pci:-none}"
nvidia_nodes=$(ls /dev/nvidia[0-9]* 2>/dev/null | wc -l)
nvidia_control=$(test -e /dev/nvidiactl && echo present || echo absent)
printf 'nvidia_device_nodes=%s\n' "$nvidia_nodes"
printf 'nvidia_control_node=%s\n' "$nvidia_control"
nvidia_smi_listing=absent
cuda_gpu_count=0
if command -v nvidia-smi >/dev/null 2>&1; then
  if nvidia_smi_listing=$(nvidia-smi -L 2>/dev/null); then
    cuda_gpu_count=$(printf '%s\n' "$nvidia_smi_listing" | grep -c '^GPU ')
  else
    nvidia_smi_listing="driver-unavailable"
  fi
else
  nvidia_smi_listing="nvidia-smi-absent"
fi
printf 'nvidia_smi=%s\n' "$nvidia_smi_listing"
printf 'cuda_gpu_count=%s\n' "$cuda_gpu_count"

dedicated_vram_bytes=0
for path in /sys/class/drm/card[0-9]*/device/mem_info_vram_total; do
  [ -r "$path" ] || continue
  dedicated_vram_bytes=$((dedicated_vram_bytes + $(cat "$path")))
done
gtt_bytes=0
for path in /sys/class/drm/card[0-9]*/device/mem_info_gtt_total; do
  [ -r "$path" ] || continue
  gtt_bytes=$((gtt_bytes + $(cat "$path")))
done
nvidia_vram_mib=0
if (( cuda_gpu_count > 0 )); then
  nvidia_vram_mib=$(nvidia-smi --query-gpu=memory.total --format=csv,noheader,nounits 2>/dev/null | awk '{s += $1} END {print s + 0}')
fi
printf 'amd_dedicated_vram_bytes=%s\n' "$dedicated_vram_bytes"
printf 'amd_gtt_bytes=%s\n' "$gtt_bytes"
printf 'nvidia_vram_mib=%s\n' "$nvidia_vram_mib"

section rocm
if command -v rocminfo >/dev/null 2>&1; then
  rocm_agents=$(rocminfo 2>/dev/null | tr -s ' ' | grep -E 'Name: +gfx|Marketing Name:' | sed 's/^ *//' || true)
  printf 'rocminfo_agents=%s\n' "${rocm_agents:-none}"
else
  printf 'rocminfo_agents=rocminfo-absent\n'
fi
if [ -e /dev/kfd ]; then
  printf 'kfd=%s\n' present
else
  printf 'kfd=%s\n' absent
fi

section cuda_libraries
cuda_library_paths=$( (ls /run/opengl-driver/lib/libcuda.so* 2>/dev/null || true; ldconfig -p 2>/dev/null | grep -E 'lib(cuda|cudart)\.so' || true) | head -5)
printf 'cuda_libraries=%s\n' "${cuda_library_paths:-none}"

section python
if command -v python3 >/dev/null 2>&1; then
  python_version=$(python3 -c 'import sys; print("%d.%d.%d" % sys.version_info[:3])')
  printf 'python3=%s\n' "$python_version"
  python_minor=$(python3 -c 'import sys; print(sys.version_info[1])')
  python_major=$(python3 -c 'import sys; print(sys.version_info[0])')
  if (( python_major < 3 || (python_major == 3 && python_minor < MIN_PYTHON_MINOR) )); then
    fail "python-version"
  fi
  package_state=$(python3 - <<'PY'
import importlib.util
names = ("torch", "transformers", "xgrammar", "flashinfer")
print(",".join(f"{name}={'present' if importlib.util.find_spec(name) else 'absent'}" for name in names))
PY
)
  printf 'python_packages=%s\n' "$package_state"
else
  printf 'python3=absent\n'
  fail "python-version"
fi

section storage
candidate_roots=("$@")
if (( ${#candidate_roots[@]} == 0 )); then
  candidate_roots=(/home / /var/tmp /tmp)
fi
max_persistent_avail=0
max_persistent_mount=""
for mount in "${candidate_roots[@]}"; do
  [ -d "$mount" ] || continue
  fstype=$(stat -f -c %T "$mount" 2>/dev/null || echo unknown)
  avail=$(df -B1 -P "$mount" 2>/dev/null | awk 'NR == 2 {print $4}')
  [ -n "${avail:-}" ] || avail=0
  printf 'mount=%s fstype=%s avail_bytes=%s\n' "$mount" "$fstype" "$avail"
  if [ "$fstype" = "tmpfs" ]; then
    note "mount $mount is volatile tmpfs and is not a persistent snapshot location"
  elif (( avail > max_persistent_avail )); then
    max_persistent_avail=$avail
    max_persistent_mount=$mount
  fi
done
printf 'max_persistent_avail_bytes=%s\n' "$max_persistent_avail"
printf 'max_persistent_mount=%s\n' "${max_persistent_mount:-none}"
printf 'snapshot_plus_runtime_reserve_bytes=%s\n' "$((SNAPSHOT_BYTES + RUNTIME_RESERVE_BYTES))"

section storage_other_user_datasets
for mount in "$HOME/.config" "$HOME/.omp" "$HOME/.local/state" "$HOME/.cache"; do
  [ -d "$mount" ] || continue
  fstype=$(stat -f -c %T "$mount" 2>/dev/null || echo unknown)
  avail=$(df -B1 -P "$mount" 2>/dev/null | awk 'NR == 2 {print $4}')
  printf 'mount=%s fstype=%s avail_bytes=%s admitted_scratch=no\n' "$mount" "$fstype" "${avail:-0}"
done

section gate
if (( cuda_gpu_count < 1 )); then
  fail "cuda-device"
  printf 'cuda_device=absent\n'
else
  printf 'cuda_device=present\n'
fi

required_vram_bytes=$((WEIGHT_BYTES + HEAD_BYTES + CUDA_WORKING_RESERVE_BYTES))
printf 'required_vram_bytes=%s\n' "$required_vram_bytes"
if (( cuda_gpu_count >= 1 )); then
  nvidia_vram_bytes=$((nvidia_vram_mib * 1048576))
  if (( nvidia_vram_bytes < required_vram_bytes )); then
    fail "dedicated-vram"
  fi
  printf 'candidate_vram_bytes=%s\n' "$nvidia_vram_bytes"
else
  fail "dedicated-vram"
  printf 'candidate_vram_bytes=%s\n' "$dedicated_vram_bytes"
fi

if (( max_persistent_avail < SNAPSHOT_BYTES )); then
  printf 'storage_verdict=warning-standard-roots\n'
  printf 'snapshot_fits_standard_roots=%s\n' no
else
  printf 'storage_verdict=pass-standard-roots\n'
  printf 'snapshot_fits_standard_roots=%s\n' yes
fi
if (( max_persistent_avail < SNAPSHOT_BYTES + RUNTIME_RESERVE_BYTES )); then
  printf 'snapshot_plus_reserve_fits=%s\n' no
else
  printf 'snapshot_plus_reserve_fits=%s\n' yes
fi
printf 'storage_note=other user datasets listed above are config/agent/cache state, not an admitted experiment scratch\n'
if (( mem_available_bytes < WEIGHT_BYTES * 2 + RUNTIME_RESERVE_BYTES )); then
  note "float32 CPU fallback also lacks the declared runtime reserve in available RAM"
fi

if (( ${#notes[@]} > 0 )); then
  printf 'notes=%s\n' "$(IFS=';'; echo "${notes[*]}")"
fi

if (( ${#failures[@]} == 0 )); then
  printf 'GATE=pass\n'
  printf 'FAILURES=\n'
  exit 0
fi

printf 'GATE=hardware\n'
printf 'FAILURES=%s\n' "$(IFS=','; echo "${failures[*]}")"
exit 3
