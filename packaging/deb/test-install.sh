#!/bin/sh
# Runs inside a fresh Ubuntu container booted with systemd (see test-in-docker.sh):
# installs the package, sets up a blog the way the README says, and checks that it's
# served, locked down, rebuilt on push, and survives upgrade and removal.
#
#   test-install.sh <path-to-deb>
set -eu
deb=$(realpath "${1:?usage: test-install.sh <deb>}")
step() { echo "== $*"; }
step install
DEBIAN_FRONTEND=noninteractive apt-get install -y "$deb" >/tmp/apt.log 2>&1 || { cat /tmp/apt.log; exit 1; }
grep "paperweight:" /tmp/apt.log || true
id paperweight; id paperweight-build
stat -c '%U:%G %a %n' /var/lib/paperweight /var/lib/paperweight-build
systemctl is-enabled paperweight.service paperweight-build.timer
systemctl is-active paperweight-build.timer
systemctl list-timers paperweight-build.timer --no-pager | head -2

step "server is skipped before setup"
systemctl status paperweight.service --no-pager 2>&1 | grep -E "Condition|Active" || true

step "author repo (stands in for GitHub)"
mkdir -p /srv/author && cd /srv/author && git init -q -b main
git config user.email a@example.com; git config user.name Author
mkdir -p posts/hello css
printf 'url = https://blog.example.com\ntitle = Container Blog\n' > paperweight.conf
printf '# Hello\n\nFirst post.\n\n<img src="pic.png">\n' > posts/hello/index.md
printf 'PNG' > posts/hello/pic.png
printf 'body{}' > css/style.css
git add -A && git commit -qm first
git clone -q --bare /srv/author /srv/blog.git && chmod -R a+rX /srv/blog.git && git config --system --add safe.directory /srv/blog.git

step "setup as documented"
runuser -u paperweight-build -- git clone -q /srv/blog.git /var/lib/paperweight/repo
systemctl start paperweight-build.service paperweight.service
journalctl -u paperweight-build -o cat --no-pager | tail -2
sleep 1
curl -fsS http://127.0.0.1:8080/posts/hello/ | grep -E "<h1>|img"
curl -fsS http://127.0.0.1:8080/feed.xml | grep -o 'https://blog.example.com/posts/hello/pic.png' | head -1
curl -s -o /dev/null -w 'traversal %{http_code}\n' --path-as-is 'http://127.0.0.1:8080/../repo/paperweight.conf'

step "permissions"
stat -c '%U:%G %a %n' /var/lib/paperweight/builds /var/lib/paperweight/site/index.html
if runuser -u paperweight -- touch /var/lib/paperweight/builds/x 2>/dev/null; then echo "FAIL server user can write"; exit 1; else echo "server user cannot write: ok"; fi
if runuser -u paperweight -- ls /var/lib/paperweight-build >/dev/null 2>&1; then echo "FAIL server user can read builder home"; exit 1; else echo "server user cannot read builder home: ok"; fi
pid=$(systemctl show -p MainPID --value paperweight.service)
# What the server sees as / is the empty root: nothing in /etc, nothing but itself in
# /usr/bin, and only the data directory under /var/lib.
seen=/proc/$pid/root
if [ -n "$(ls -A $seen/etc)" ] || [ "$(ls -A $seen/usr/bin)" != paperweight ] \
    || [ "$(ls -A $seen/var/lib)" != paperweight ] || [ -e $seen/var/lib/paperweight-build ]; then
    echo "FAIL server is not confined to its empty root"; ls -A $seen $seen/etc $seen/usr/bin; exit 1
fi
# systemd mounts onto the root's mount points; it must not have to create any.
for path in $(find /usr/lib/paperweight/root -mindepth 1 -not -path '*/proc/*' -not -path '*/sys/*'); do
    dpkg -S "$path" >/dev/null 2>&1 || { echo "FAIL $path isn't from the package"; exit 1; }
done
echo "server runs in an empty root: ok"
systemd-analyze security paperweight.service --no-pager 2>/dev/null | tail -1

step "a push is picked up by the builder"
cd /srv/author && printf '# Second\n\nMore.\n' > posts/hello/notes.md && mkdir -p posts/two && printf '# Two\n\nx\n' > posts/two/index.md && git add -A && git commit -qm two && git push -q /srv/blog.git main
systemctl start paperweight-build.service
curl -fsS http://127.0.0.1:8080/posts/ | grep -c 'href="two/"'

step "upgrade (reinstall) keeps things running"
apt-get install -y --reinstall "$deb" >/dev/null 2>&1
sleep 1
systemctl is-active paperweight.service
curl -fsS -o /dev/null -w 'after upgrade %{http_code}\n' http://127.0.0.1:8080/

step "remove and purge"
apt-get remove -y paperweight >/dev/null 2>&1
systemctl is-active paperweight.service paperweight-build.timer || true
apt-get purge -y paperweight >/dev/null 2>&1
ls -d /var/lib/paperweight/repo && id paperweight-build >/dev/null && echo "data and users kept: ok"
echo "== ALL OK"
