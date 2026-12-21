#!/usr/bin/env bash
# REM-017.4: measure cold starts of an installed Foundation Library build on
# a connected device, as `am start -W` reports them (TotalTime, ms).
#
#   android/scripts/measure-cold-start.sh <adb-serial> [package] [runs]
#
# Each run force-stops the app first, so every start is cold. It prints each
# run, then the median. It needs only adb and changes nothing but the app's
# running state.
set -euo pipefail

serial="${1:?usage: measure-cold-start.sh <adb-serial> [package] [runs]}"
package="${2:-org.foundationlibrary.reader}"
runs="${3:-5}"
adb="${ADB:-adb}"

case "$runs" in
  ''|*[!0-9]*) echo "runs must be a positive number" >&2; exit 2 ;;
esac
[ "$runs" -ge 1 ] || { echo "runs must be at least 1" >&2; exit 2; }

times=()
for run in $(seq 1 "$runs"); do
  timeout 30 "$adb" -s "$serial" shell am force-stop "$package"
  sleep 2
  out="$(timeout 60 "$adb" -s "$serial" shell am start -W -n "$package/org.foundationlibrary.reader.MainActivity")"
  total="$(printf '%s\n' "$out" | sed -n 's/^TotalTime: *\([0-9][0-9]*\).*/\1/p')"
  [ -n "$total" ] || { echo "run $run: no TotalTime in:" >&2; printf '%s\n' "$out" >&2; exit 1; }
  echo "run $run: ${total} ms"
  times+=("$total")
  sleep 3
done

median="$(printf '%s\n' "${times[@]}" | sort -n | awk '{a[NR]=$1} END {if (NR % 2) print a[(NR+1)/2]; else print int((a[NR/2]+a[NR/2+1])/2)}')"
echo "median of $runs: ${median} ms"
