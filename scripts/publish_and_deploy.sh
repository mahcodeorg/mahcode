#!/usr/bin/env bash
set -euo pipefail

# mahcode publish & deploy script
#
# Builds minimal multi-arch or target-arch Docker image, pushes to Docker Hub,
# commits and pushes to GitHub, deploys Helm chart to the Oracle Kubernetes cluster,
# and restarts/reloads the container.

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

IMAGE_REPO="${IMAGE_REPO:-ghcr.io/example/mahcode}"
TAG="${TAG:-latest}"
CONTEXT="${KUBE_CONTEXT:-oracle}"
NAMESPACE="${NAMESPACE:-mahcode}"
RELEASE_NAME="${RELEASE_NAME:-mahcode}"

echo "=========================================================="
echo "1. Building minimal Linux binary & Docker container"
echo "=========================================================="

# Build multi-platform or native cluster arch (linux/amd64 + linux/arm64)
# When pushing directly with buildx:
echo "Building and pushing container image: ${IMAGE_REPO}:${TAG}..."
docker buildx build \
  --platform linux/amd64,linux/arm64 \
  -t "${IMAGE_REPO}:${TAG}" \
  --push \
  -f Dockerfile .

echo "=========================================================="
echo "2. Publishing changes to GitHub public repository"
echo "=========================================================="
if ! git diff --quiet || ! git diff --cached --quiet || [ -n "$(git status --porcelain)" ]; then
  echo "Staging changed files..."
  git add .
  COMMIT_MSG="${1:-feat(deploy): update docker image, helm chart and cluster deployment}"
  git commit -m "$COMMIT_MSG" || true
fi

echo "Pushing commits to GitHub origin/main..."
git push origin main

echo "=========================================================="
echo "3. Deploying Helm chart to Oracle cluster (context: $CONTEXT)"
echo "=========================================================="
echo "Ensuring namespace '$NAMESPACE' exists..."
kubectl create namespace "$NAMESPACE" --context "$CONTEXT" --dry-run=client -o yaml | kubectl apply --context "$CONTEXT" -f -

echo "Upgrading / installing Helm release '$RELEASE_NAME' in namespace '$NAMESPACE'..."
helm upgrade --install "$RELEASE_NAME" ./helm/mahcode \
  --namespace "$NAMESPACE" \
  --kube-context "$CONTEXT" \
  --set image.repository="${IMAGE_REPO}" \
  --set image.tag="${TAG}"

echo "=========================================================="
echo "4. Reloading container in cluster"
echo "=========================================================="
echo "Restarting deployment/$RELEASE_NAME..."
kubectl rollout restart deployment/"$RELEASE_NAME" -n "$NAMESPACE" --context "$CONTEXT"

echo "Waiting for rollout to finish..."
kubectl rollout status deployment/"$RELEASE_NAME" -n "$NAMESPACE" --context "$CONTEXT" --timeout=120s

echo "=========================================================="
echo "mahcode deployed successfully to Oracle cluster!"
echo "=========================================================="
