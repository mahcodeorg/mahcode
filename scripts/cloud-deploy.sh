#!/usr/bin/env bash
set -euo pipefail

# mahcode cloud deploy: build/push the image and roll out the Helm charts.
#
# Usage:
#   ./scripts/cloud-deploy.sh [daemon|relay|all] [--no-build] [--dry-run]
#
#   daemon      Deploy only the cloud daemon (helm/mahcode, release "mahcode")
#   relay       Deploy only the relay (helm/mahcode-relay, release "mahcode-relay")
#   all         Both (default)
#   --no-build  Skip the docker buildx build + push
#   --dry-run   Build nothing, change nothing: print the commands and render the
#               charts with `helm template` using the exact values a deploy would set
#
# Configuration comes from the git-ignored `local.env` in the repo root (see
# local.env.example); variables already set in the environment win over it.
#   Required: IMAGE_REPO KUBE_CONTEXT KUBE_NAMESPACE, plus MAHCODE_HOST (daemon)
#             and/or RELAY_HOST (relay)
#   Optional: IMAGE_TAG (default latest), IMAGE_PULL_SECRET (default none),
#             DAEMON_VALUES_FILE (extra Helm values for the cloud daemon, e.g.
#             wirellm.url / allowedOrigins; keep it next to local.env, git-ignored)
#
# This script never commits or pushes git changes.

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"
# shellcheck source=scripts/local-env.sh
. "$ROOT_DIR/scripts/local-env.sh"
load_local_env "$ROOT_DIR"

usage() {
    sed -n '4,22p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
}

TARGET="all"
BUILD=1
DRY_RUN=0
for arg in "$@"; do
    case "$arg" in
        daemon|relay|all) TARGET="$arg" ;;
        --no-build) BUILD=0 ;;
        --dry-run) DRY_RUN=1 ;;
        -h|--help|help) usage; exit 0 ;;
        *) echo "error: unknown argument '$arg'" >&2; usage >&2; exit 2 ;;
    esac
done

IMAGE_TAG="${IMAGE_TAG:-latest}"
IMAGE_PULL_SECRET="${IMAGE_PULL_SECRET:-}"

required=(IMAGE_REPO KUBE_CONTEXT KUBE_NAMESPACE)
[[ "$TARGET" == relay ]] || required+=(MAHCODE_HOST)
[[ "$TARGET" == daemon ]] || required+=(RELAY_HOST)
missing=()
for var in "${required[@]}"; do
    [[ -n "${!var:-}" ]] || missing+=("$var")
done
if (( ${#missing[@]} )); then
    echo "error: missing required deploy settings: ${missing[*]}" >&2
    echo "       Set them in $ROOT_DIR/local.env (template: local.env.example) or the environment." >&2
    exit 1
fi

if [[ -n "$LOCAL_ENV_LOADED" ]]; then
    echo "==> Loaded local config: $LOCAL_ENV_LOADED"
fi
echo "==> Target: $TARGET | image: $IMAGE_REPO:$IMAGE_TAG | context: $KUBE_CONTEXT | namespace: $KUBE_NAMESPACE"

# Print a command, then run it unless --dry-run.
run() {
    echo "+ $*"
    if (( ! DRY_RUN )); then "$@"; fi
}

build_image() {
    echo "==> Building and pushing $IMAGE_REPO:$IMAGE_TAG (linux/arm64)"
    run docker buildx build --platform linux/arm64 \
        -t "$IMAGE_REPO:$IMAGE_TAG" --push -f Dockerfile .
}

# deploy_chart <release> <chart dir> <public host>
deploy_chart() {
    local release="$1" chart="$2" host="$3"
    local values=(
        --set-string "namespace=$KUBE_NAMESPACE"
        --set-string "image.repository=$IMAGE_REPO"
        --set-string "image.tag=$IMAGE_TAG"
        --set-string "ingress.host=$host"
    )
    if [[ -n "$IMAGE_PULL_SECRET" ]]; then
        values+=(--set-string "imagePullSecrets[0].name=$IMAGE_PULL_SECRET")
    fi
    if [[ "$release" == mahcode && -n "${DAEMON_VALUES_FILE:-}" ]]; then
        values+=(-f "$DAEMON_VALUES_FILE")
    fi

    if (( DRY_RUN )); then
        echo "==> [dry-run] helm template $release ($chart, host $host)"
        echo "+ helm template $release $chart --namespace $KUBE_NAMESPACE --kube-context $KUBE_CONTEXT ${values[*]}"
        helm template "$release" "$chart" --namespace "$KUBE_NAMESPACE" \
            --kube-context "$KUBE_CONTEXT" "${values[@]}"
        return 0
    fi

    echo "==> Deploying release '$release' ($chart, host $host)"
    run helm upgrade --install "$release" "$chart" \
        --namespace "$KUBE_NAMESPACE" --create-namespace \
        --kube-context "$KUBE_CONTEXT" "${values[@]}"
    run kubectl rollout restart "deployment/$release" \
        -n "$KUBE_NAMESPACE" --context "$KUBE_CONTEXT"
    run kubectl rollout status "deployment/$release" \
        -n "$KUBE_NAMESPACE" --context "$KUBE_CONTEXT" --timeout=180s
}

if (( BUILD )); then
    if (( DRY_RUN )); then
        echo "+ docker buildx build --platform linux/arm64 -t $IMAGE_REPO:$IMAGE_TAG --push -f Dockerfile ."
    else
        build_image
    fi
fi
if [[ "$TARGET" != relay ]]; then
    deploy_chart mahcode ./helm/mahcode "$MAHCODE_HOST"
fi
if [[ "$TARGET" != daemon ]]; then
    deploy_chart mahcode-relay ./helm/mahcode-relay "$RELAY_HOST"
fi

if (( DRY_RUN )); then
    echo "==> Dry run complete; nothing was built or deployed."
else
    echo "==> Deploy complete ($TARGET)."
fi
