#!/usr/bin/env bash
# Checks one usual exam of every modality, and its export for a CD, with dciodvfy, the DICOM object validator of dicom3tools.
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
            dciodvfy "$file" >/tmp/one 2>&1 || true # it also fails for the errors that are excused
            if [ "$exam" = /t/usual-OPT ]; then
                # It asks for these three with the values 0, 1 and 1, as PS3.3 C.8.17.7 does, and
                # then refuses them in an image that is not split into several objects.
                # Only these messages: other values or none still fail.
                present="Error - Attribute present when condition unsatisfied (which may not be present otherwise) Type 1C Conditional Element"
                sed -i -e "s/^$present=<ConcatenationFrameOffsetNumber> Module=<MultiFrameFunctionalGroupsCommon>\$/Excused: &/" \
                    -e "s/^$present=<InConcatenationNumber> Module=<MultiFrameFunctionalGroupsCommon>\$/Excused: &/" \
                    -e "s/^Error - Cannot be less than or equal to one since then not a Concatenation - attribute <InConcatenationTotalNumber>\$/Excused: &/" /tmp/one
            fi
            if grep -q "^Error" /tmp/one || ! [ -s /tmp/one ]; then failed=1; fi
            cat /tmp/one >>/tmp/report
        done < <(find "$exam" -name "*.dcm" ! -name worklist.dcm -o -name DICOMDIR)
        # every object that the DICOMDIR lists is there
        disc=$(dirname "$(find "$exam" -name DICOMDIR)")
        listed=$(cd "$disc" && dcdirdmp DICOMDIR 2>&1 | sed -n "s/.*-> *//p" | tr "\\\\" / | sort)
        [ -n "$listed" ] && [ "$listed" = "$(cd "$disc" && ls DICOM/* | sort)" ] ||
            { echo "the DICOMDIR lists other files than there are"; failed=1; }
        [ $files -gt 0 ] || { echo "no files"; failed=1; }
        sort /tmp/report | uniq -c | sort -rn
    done
    [ $failed = 0 ] && echo PASSED || { echo FAILED; exit 1; }'
