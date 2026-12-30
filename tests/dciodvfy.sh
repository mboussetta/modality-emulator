#!/usr/bin/env bash
# Checks one usual exam of every modality with dciodvfy, the DICOM object validator of dicom3tools.
# Needs Docker. Warnings are shown; errors fail.
set -euo pipefail
cd "$(dirname "$0")/.."
docker build --quiet --tag modemu-dciodvfy - >/dev/null <<'DOCKERFILE'
FROM debian:trixie-slim
RUN apt-get update && apt-get install -y --no-install-recommends dicom3tools
DOCKERFILE
cargo test --target-dir target --test modalities a_usual_exam_of_every_kind_can_be_made | grep "1 passed"
docker run --rm --network none -v "$PWD/target/tmp:/t:ro" modemu-dciodvfy bash -c '
    failed=0
    for exam in /t/usual-*; do
        echo "== ${exam#/t/usual-}"
        files=0
        : >/tmp/report
        while read -r file; do
            files=$((files + 1))
            dciodvfy "$file" >/tmp/one 2>&1 || failed=1
            if grep -q "^Error" /tmp/one || ! [ -s /tmp/one ]; then failed=1; fi
            cat /tmp/one >>/tmp/report
        done < <(find "$exam" -name "*.dcm" ! -name worklist.dcm)
        [ $files -gt 0 ] || { echo "no files"; failed=1; }
        sort /tmp/report | uniq -c | sort -rn
    done
    [ $failed = 0 ] && echo PASSED || { echo FAILED; exit 1; }'
