#!/usr/bin/env bash
# Runs full exams against a throwaway dcm4chee archive: worklist, MPPS, storage and storage
# commitment, and gets one of them back; then exams with compressed images, over TLS. Needs Docker,
# curl and jq, and about 1.5 GB of free memory.
#
#   tests/dcm4chee/run.sh          start the archive if needed, run, leave it up for the next run
#   tests/dcm4chee/run.sh down     remove the archive and everything in it
set -euo pipefail
cd "$(dirname "$0")/../.."
compose=(docker compose -f tests/dcm4chee/compose.yml)
if [ "${1:-}" = down ]; then exec "${compose[@]}" down -v; fi

arc=http://127.0.0.1:21080/dcm4chee-arc
dicom=arc:11112
port=11113
run=$(date +%s)
work=target/dcm4chee/$run
# the station's container sees target/ as /target
cli() { "${compose[@]}" exec -T --user "$(id -u):$(id -g)" -e "XDG_DATA_HOME=/$work/share" station /target/debug/modality-emulator-cli "$@" </dev/null; }
fail() { echo "FAILED: $*" >&2; exit 1; }
same() { [ "$2" = "$3" ] || fail "$1: expected '$2', got '$3'"; echo "ok: $1"; }
post() { curl -sS --fail-with-body --max-time 30 -H "Content-Type: application/$1" "$arc/$2" --data-binary @-; }

cargo build --quiet --locked --target-dir target --bin modality-emulator-cli
mkdir -p "$work"

"${compose[@]}" up -d --quiet-pull
curl -sS -o /dev/null --retry 120 --retry-delay 3 --retry-all-errors --max-time 5 --fail "$arc/ctrl/status" 2>/dev/null ||
    fail "the archive did not start: ${compose[*]} logs arc"

# The archive opens a changed port again at once, which fails while the old one is still closing.
reload() { curl -sS --fail --retry 5 --retry-delay 2 -X POST "$arc/ctrl/reload"; }

# station_accepts [CIPHER]: tells the archive how to call the station back with the commitment
# result, in the clear without a cipher
station_accepts() {
    local method=PUT
    curl -sf -o /dev/null "$arc/devices/modality-emulator" || method=POST
    curl -sS --fail-with-body -X $method -H "Content-Type: application/json" \
        "$arc/devices/modality-emulator" --data-binary @- <<JSON
{"dicomDeviceName": "modality-emulator", "dicomInstalled": true,
 "dicomNetworkConnection": [{"cn": "dicom", "dicomHostname": "station", "dicomPort": $port,
   "dicomTLSCipherSuite": [${1:+\"$1\"}]}],
 "dicomNetworkAE": [{"dicomAETitle": "CT1", "dicomAssociationInitiator": true, "dicomAssociationAcceptor": true,
   "dicomNetworkConnectionReference": ["/dicomNetworkConnection/0"]}]}
JSON
    reload
}
station_accepts

# schedule CASE CHARSET NAME [MODALITY]: a patient and an exam in the worklist
schedule() {
    jq -n --arg id "SIM-$run-$1" --arg cs "$2" --arg name "$3" '{
        "00080005": {vr: "CS", Value: [$cs]},
        "00100010": {vr: "PN", Value: [{Alphabetic: $name}]},
        "00100020": {vr: "LO", Value: [$id]},
        "00100030": {vr: "DA", Value: ["19800101"]},
        "00100040": {vr: "CS", Value: ["F"]}}' >"$work/patient.json"
    post dicom+json aets/DCM4CHEE/rs/patients <"$work/patient.json" >/dev/null
    jq --arg acc "A$run$1" --arg modality "${4:-CT}" '. + {
        "00080050": {vr: "SH", Value: [$acc]},
        "00321060": {vr: "LO", Value: ["\($modality) exam"]},
        "00401001": {vr: "SH", Value: ["RP\($acc[-8:])"]},
        "00400100": {vr: "SQ", Value: [{
            "00080060": {vr: "CS", Value: [$modality]},
            "00400001": {vr: "AE", Value: ["CT1"]},
            "00400002": {vr: "DA", Value: ["20270102"]},
            "00400003": {vr: "TM", Value: ["0830"]},
            "00400007": {vr: "LO", Value: [$modality]},
            "00400009": {vr: "SH", Value: ["SP\($acc[-8:])"]}}]}}' "$work/patient.json" |
        post dicom+json aets/WORKLIST/rs/mwlitems >/dev/null
}

# exam CASE [OPTIONS]: runs the scheduled exam; its study UID goes to $study
exam() {
    local case=$1; shift
    cli exam --station CT1 --accession "A$run$case" --worklist "WORKLIST@$dicom" \
        --mpps "DCM4CHEE@$dicom" --store "DCM4CHEE@${store:-$dicom}" --dir "/$work" "$@" | tee "$work/$case.log"
    study=$(sed -n 's/^study: //p' "$work/$case.log")
}

# found PATH: what the archive has for the study, as DICOM JSON
found() { curl -sS --fail "$arc/aets/$1&StudyInstanceUID=$study"; }

# ended STATE: the archive has the exam in this state
ended() {
    same "the performed step" "$1" "$(found 'DCM4CHEE/rs/mpps?includefield=all' | jq -r --arg study "$study" \
        '.[] | select(.["00400270"].Value[0]["0020000D"].Value[0] == $study)["00400252"].Value[0]')"
    # the archive lists ended worklist entries only when asked for their state
    same "$1 entries in the worklist" 1 \
        "$(found "WORKLIST/rs/mwlitems?ScheduledProcedureStepSequence.ScheduledProcedureStepStatus=$1" | jq length)"
}

cli echo "DCM4CHEE@$dicom" --station CT1

n=0
while IFS='|' read -r charset name; do
    n=$((n + 1))
    echo "--- completed exam, $charset"
    schedule $n "$charset" "$name"
    exam $n --images 3 --no-reports --commit "DCM4CHEE@$dicom" --listen $port
    same "every image is committed" "committed: 3 of 3" "$(tail -1 "$work/$n.log")"
    images=$(found 'DCM4CHEE/rs/instances?includefield=all')
    same "the archive has every image" 3 "$(jq length <<<"$images")"
    same "the name on the images" "$name" "$(jq -r '.[0]["00100010"].Value[0].Alphabetic' <<<"$images")"
    ended COMPLETED
done <<'NAMES'
ISO_IR 192|بوستة^منير
ISO_IR 100|BÉNARD^Zoé
ISO_IR 127|بوستة^منير
NAMES
same "the number of completed exams" 3 $n

# each kind, and how many objects its exam has, with the report or PDF
for usual in CT:21 MR:20 CR:1 DX:2 MG:5 IO:1 PX:1 RF:2 XA:2 US:3 IVUS:1 ECG:2 EPS:1 HD:1 NM:1 PT:20 \
    ES:1 XC:1 OP:2 OPT:3 OT:1 DOC:1; do
    modality=${usual%:*} made=${usual#*:}
    echo "--- usual exam, $modality"
    schedule $modality "ISO_IR 192" "SIMULATED^$modality" $modality
    exam $modality --commit "DCM4CHEE@$dicom" --listen $port
    same "every object is committed" "committed: $made of $made" "$(tail -1 "$work/$modality.log")"
    # the images, and next to them a report or a PDF
    same "the archive has every object, as $modality" "$made true" "$(found 'DCM4CHEE/rs/instances?includefield=all' |
        jq -r --arg modality $modality '"\(length) \(any(.["00080060"].Value[0] == $modality))"')"
    ended COMPLETED
done

echo "--- a study is found and copied back, with the report"
schedule q "ISO_IR 192" "SIMULATED^PRIOR"
exam q --images 3
cli query "DCM4CHEE@$dicom" --station CT1 --accession "A${run}q" | tee "$work/query.log"
same "the study is found, without a name" "CT\\SR A${run}q 4 $study" \
    "$(tail -n +2 "$work/query.log" | cut -f2- | tr '\t' ' ' | sed 's/^SR\\CT/CT\\SR/')"
same "its series" 2 "$(cli query "DCM4CHEE@$dicom" --station CT1 --study "$study" | tail -n +2 | wc -l)"
series=$(cli query "DCM4CHEE@$dicom" --station CT1 --study "$study" | awk -F'\t' '$2 == "CT" {print $4}')
same "the objects of one" 3 \
    "$(cli query "DCM4CHEE@$dicom" --station CT1 --study "$study" --series "$series" | tail -n +2 | wc -l)"
sent=$(cd "$(sed -n 's/^exam: \/\(.*\)/\1/p' "$work/q.log")" && ls 2.25.*.dcm)
cli get "DCM4CHEE@$dicom" --station CT1 --study "$study" --dir "/$work/got"
same "C-GET brings what was sent" "$sent" "$(ls "$work/got")"
cli move "DCM4CHEE@$dicom" --station CT1 --study "$study" --listen $port --dir "/$work/moved"
same "C-MOVE brings what was sent" "$sent" "$(ls "$work/moved")"
if cli get "DCM4CHEE@$dicom" --station CT1 --study 2.25.1 --dir "/$work/none"; then fail "there is no such study"; fi

echo "--- the images of the first exam, for another patient"
mkdir "$work/templates"
cp "$(sed -n 's/^exam: \/\(.*\)/\1/p' "$work/1.log")"/2.25.*.dcm "$work/templates"
schedule t "ISO_IR 192" "SIMULATED^TEMPLATE"
exam t --template "/$work/templates" --commit "DCM4CHEE@$dicom" --listen $port
same "every object is committed" "committed: 3 of 3" "$(tail -1 "$work/t.log")"
same "the archive has them under the new name" '3 ["SIMULATED^TEMPLATE"]' \
    "$(found 'DCM4CHEE/rs/instances?includefield=all' | jq -r '"\(length) \([.[]["00100010"].Value[0].Alphabetic] | unique)"')"
ended COMPLETED

echo "--- discontinued exam"
schedule d "ISO_IR 192" "SIMULATED^STOPPED"
exam d --images 1 --discontinue
ended DISCONTINUED

echo "--- encrypted, each with the certificate of the other"
store=arc:2762/tls
# by the keys: the certificate of the archive has an RSA one, and that of the station an ECDSA one
ciphers='["TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256", "TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256"]'
# archive_device FILTER: changes the settings of the archive with jq
archive_device() {
    curl -sS --fail "$arc/devices/dcm4chee-arc" |
        jq --arg store "file:///tmp/$run.jks" --argjson ciphers "$ciphers" "$1" >"$work/device.json"
    curl -sS --fail -X PUT -H "Content-Type: application/json" "$arc/devices/dcm4chee-arc" \
        --data-binary "@$work/device.json"
    reload
}
# refused WHY COMMAND: the command of the station fails for this reason
refused() {
    if cli "$2" "DCM4CHEE@$store" --station CT1 2>"$work/tls.log"; then fail "$2 worked"; fi
    grep -q "$1" "$work/tls.log" || fail "$(cat "$work/tls.log")"
    echo "ok: $1"
}
# a new archive accepts outdated ciphers only
archive_device '(.dicomNetworkConnection[] | select(.dicomPort == 2762)).dicomTLSCipherSuite = $ciphers'
refused "certificate is not trusted" echo
refused "does not trust the certificate of this computer" trust
# It reads the certificates that it trusts again when they are in another file.
"${compose[@]}" exec -T arc keytool -importcert -noprompt -alias station -storetype JKS -storepass changeit \
    -keystore "/tmp/$run.jks" <"$work/share/modality-emulator/tls/certificate.pem" 2>/dev/null
archive_device '.dcmDevice.dcmTrustStoreURL = $store'
cli echo "DCM4CHEE@$store" --station CT1
station_accepts TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256
while read -r how syntax; do
    echo "--- compressed exam, $how"
    schedule "$how" "ISO_IR 192" "SIMULATED^COMPRESSED" US
    exam "$how" --compress "$how" --commit "DCM4CHEE@$store" --listen $port/tls
    same "every object is committed" "committed: 3 of 3" "$(tail -1 "$work/$how.log")"
    images=$(found 'DCM4CHEE/rs/instances?includefield=all' | jq '[.[] | select(.["00280010"])]')
    same "the archive has the images as they were sent" "[\"$syntax\"]" \
        "$(jq -c '[.[]["00083002"].Value[]] | unique' <<<"$images")"
    jq -r '.[]["00081190"].Value[0]' <<<"$images" | while read -r url; do
        curl -sS --fail -o "$work/$how.jpg" "$arc/${url#*/dcm4chee-arc/}/rendered" ||
            fail "the archive cannot draw $url"
    done
    echo "ok: the archive can draw them"
done <<'WAYS'
rle 1.2.840.10008.1.2.5
jpeg-lossless 1.2.840.10008.1.2.4.70
jpeg-ls 1.2.840.10008.1.2.4.80
jpeg-2000 1.2.840.10008.1.2.4.90
WAYS
echo "PASSED"
