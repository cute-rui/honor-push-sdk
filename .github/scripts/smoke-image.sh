#!/usr/bin/env bash
set -euo pipefail

: "${PUSH_IMAGE:?}" "${ARCH:?}"
export COMPOSE_PROJECT_NAME="push-ci-${GITHUB_RUN_ID:?}-$ARCH"
export HONOR_APP_ID=123 HONOR_CLIENT_ID=placeholder HONOR_CLIENT_SECRET=placeholder
export PUSH_API_KEY=disposable-ci-only-container-admin-credential
export PUSH_PORT=18080
origin="http://127.0.0.1:$PUSH_PORT"
cleanup() {
  if [[ $? != 0 ]]; then docker compose logs push; fi
  docker compose down --volumes
}
trap cleanup EXIT

start_server() {
  docker compose up -d --no-build --pull never
  curl --retry 6 --retry-connrefused --max-time 5 -fsS "$origin/healthz" -o /dev/null
  cid=$(docker compose ps -q push)
  [[ $(docker inspect -f '{{.Config.User}}' "$cid") == '65532:65532' ]]
  [[ $(docker inspect -f '{{.HostConfig.ReadonlyRootfs}}' "$cid") == true ]]
}

provision() {
  curl -fsS -H "Authorization: Bearer $PUSH_API_KEY" --json "{\"device_id\":\"$1\"}" \
    "$origin/v1/devices" | jq -er .credential
}

bind_device() {
  curl -sS -o /dev/null -w '%{http_code}' -X PUT -H "Authorization: Bearer $1" \
    --json '{"token":"ci-test-token"}' "$origin/v1/device"
}

[[ $(docker image inspect -f '{{.Architecture}}' "$PUSH_IMAGE") == "$ARCH" ]]
start_server
docker cp "$cid:/honor-push-server" "$RUNNER_TEMP/server"
readelf -lW "$RUNNER_TEMP/server" > "$RUNNER_TEMP/elf"
readelf -dW "$RUNNER_TEMP/server" >> "$RUNNER_TEMP/elf"
if grep -Eq 'INTERP|NEEDED' "$RUNNER_TEMP/elf"; then
  echo 'Server requires a dynamic loader or shared libraries' >&2
  exit 1
fi
docker export "$cid" | tar -tf - > "$RUNNER_TEMP/rootfs"
if grep -Eq '(^|/)(sh|bash|busybox|cargo|rustc|apk|apt-get)$' "$RUNNER_TEMP/rootfs"; then
  echo 'Unexpected shell, package manager or compiler in runtime image' >&2
  exit 1
fi

first=$(provision phone1)
[[ $(bind_device invalid) == 401 ]]
[[ $(bind_device "$first") == 204 ]]
docker compose stop -t 10 push
[[ $(docker inspect -f '{{.State.ExitCode}}' "$cid") == 0 ]]
docker compose rm -f push
start_server
# The original token must remain unique, and its original credential must still work.
second=$(provision phone2)
[[ $(bind_device "$second") == 409 ]]
[[ $(bind_device "$first") == 204 ]]
echo "Verified static executable, restricted runtime, graceful shutdown and SQLite persistence on $ARCH"
