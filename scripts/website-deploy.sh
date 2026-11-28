#!/usr/bin/env bash
set -euo pipefail

# Deploy the promo website (website/) to Kubernetes.
#
# Usage:
#   ./scripts/website-deploy.sh [--no-build] [--dry-run]
#
# Builds website/Dockerfile for linux/amd64 + linux/arm64 (mixed-arch cluster), pushes it, then installs the
# helm/mahcode-website chart (nginx + Traefik IngressRoute + cert-manager TLS).
#
# Configuration comes from the git-ignored `local.env` (see local.env.example):
#   Required: IMAGE_REPO KUBE_CONTEXT KUBE_NAMESPACE WEBSITE_HOST
#   Optional: WEBSITE_IMAGE_REPO (default $IMAGE_REPO/website),
#             IMAGE_TAG (default latest), IMAGE_PULL_SECRET (default none)
#
# This script never commits or pushes git changes.

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"
# shellcheck source=scripts/local-env.sh
. "$ROOT_DIR/scripts/local-env.sh"
load_local_env "$ROOT_DIR"

BUILD=1
DRY_RUN=0
for arg in "$@"; do
    case "$arg" in
        --no-build) BUILD=0 ;;
        --dry-run) DRY_RUN=1 ;;
        -h|--help|help) sed -n '4,17p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) echo "error: unknown argument '$arg'" >&2; exit 2 ;;
    esac
done

missing=()
for var in IMAGE_REPO KUBE_CONTEXT KUBE_NAMESPACE WEBSITE_HOST; do
    [[ -n "${!var:-}" ]] || missing+=("$var")
done
if (( ${#missing[@]} )); then
    echo "error: missing required deploy settings: ${missing[*]}" >&2
    exit 1
fi

REPO="${WEBSITE_IMAGE_REPO:-$IMAGE_REPO/website}"
TAG="${IMAGE_TAG:-latest}"
RELEASE=mahcode-website

run() {
    echo "+ $*"
    if (( ! DRY_RUN )); then "$@"; fi
}

if (( BUILD )); then
    echo "==> Building and pushing $REPO:$TAG (linux/amd64 + linux/arm64)"
    run docker buildx build --platform linux/amd64,linux/arm64 -t "$REPO:$TAG" --push \
        -f website/Dockerfile website
fi

values=(
    --set-string "namespace=$KUBE_NAMESPACE"
    --set-string "image.repository=$REPO"
    --set-string "image.tag=$TAG"
    --set-string "ingress.host=$WEBSITE_HOST"
)
if [[ -n "${IMAGE_PULL_SECRET:-}" ]]; then
    values+=(--set-string "imagePullSecrets[0].name=$IMAGE_PULL_SECRET")
fi

if (( DRY_RUN )); then
    helm template "$RELEASE" ./helm/mahcode-website --namespace "$KUBE_NAMESPACE" \
        --kube-context "$KUBE_CONTEXT" "${values[@]}"
    exit 0
fi

echo "==> Deploying $RELEASE (host $WEBSITE_HOST)"
run helm upgrade --install "$RELEASE" ./helm/mahcode-website \
    --namespace "$KUBE_NAMESPACE" --create-namespace \
    --kube-context "$KUBE_CONTEXT" "${values[@]}"
run kubectl rollout restart "deployment/$RELEASE" -n "$KUBE_NAMESPACE" --context "$KUBE_CONTEXT"
run kubectl rollout status "deployment/$RELEASE" -n "$KUBE_NAMESPACE" --context "$KUBE_CONTEXT" --timeout=180s
echo "==> Website live at https://$WEBSITE_HOST"
