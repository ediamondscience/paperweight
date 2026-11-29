#!/bin/sh
# Installs a .deb in a throwaway Ubuntu container running real systemd and runs
# test-install.sh in it. Needs Docker and an amd64 host.
#
#   packaging/deb/test-in-docker.sh 24.04 target/deb/paperweight_0.1.1_amd64.deb
set -eu
ubuntu=${1:?usage: test-in-docker.sh <ubuntu-version> <deb>}
deb=$(realpath "${2:?usage: test-in-docker.sh <ubuntu-version> <deb>}")
here=$(cd "$(dirname "$0")" && pwd)
name=paperweight-test-$ubuntu-$$

docker build -q -t "paperweight-test:$ubuntu" --build-arg "UBUNTU=$ubuntu" - >/dev/null <<'DOCKERFILE'
ARG UBUNTU
FROM ubuntu:${UBUNTU}
RUN apt-get update \
 && DEBIAN_FRONTEND=noninteractive apt-get install -y systemd systemd-sysv curl ca-certificates \
 && rm -f /usr/sbin/policy-rc.d
CMD ["/sbin/init"]
DOCKERFILE

docker run -d --name "$name" --privileged --cgroupns=host \
    -v /sys/fs/cgroup:/sys/fs/cgroup:rw \
    -v "$here/test-install.sh:/test/test-install.sh:ro" \
    -v "$deb:/test/$(basename "$deb"):ro" \
    "paperweight-test:$ubuntu" >/dev/null
trap 'docker rm -f "$name" >/dev/null' EXIT

# Wait for systemd to finish booting.
docker exec "$name" sh -c 'for i in $(seq 30); do systemctl is-system-running 2>/dev/null | grep -qE "running|degraded" && exit 0; sleep 1; done; exit 1'
docker exec "$name" sh -c "apt-get update -qq >/dev/null && sh /test/test-install.sh /test/$(basename "$deb")"
