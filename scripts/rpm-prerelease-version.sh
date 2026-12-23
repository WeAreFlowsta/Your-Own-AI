#!/usr/bin/env bash
# A pre-release's rpm with its version written the way rpm expects.
#
# Tauri's bundler writes the app's version into the package as it stands,
# so a beta's rpm said Version "0.9.8-beta.1". A hyphen is not allowed in
# an rpm version: it is what separates name, version and release. Two
# things followed (found 2026-12-23):
#   - on image-based Fedora (Silverblue and the like) the package could
#     not be installed at all: rpm-ostree split the name at the wrong
#     hyphen ("Refspec 'rpmostree/pkg/your-own-ai-0.9.8/beta.1-1...' not
#     found");
#   - rpm ranked a beta ABOVE its own stable, so the stable was a downgrade.
# rpm's own form for a pre-release is a tilde, "0.9.8~beta.1", which sorts
# before "0.9.8". This rewrites that one header field, in a Fedora
# container (rpmrebuild); the files inside are not touched.
#
#   scripts/rpm-prerelease-version.sh <package.rpm> <app version>
# A version with no hyphen (a stable) is left alone.
set -euo pipefail
RPM="${1:?the package}"; VERSION="${2:?the app version}"
case "$VERSION" in *-*) ;; *) echo "rpm version: $VERSION is not a pre-release, left as it is"; exit 0;; esac
TILDE="${VERSION/-/\~}"
DIR="$(cd "$(dirname "$RPM")" && pwd)"; NAME="$(basename "$RPM")"
WORK="$(mktemp -d)"; trap 'sudo rm -rf "$WORK" 2>/dev/null || rm -rf "$WORK"' EXIT
cp "$DIR/$NAME" "$WORK/in.rpm"
cat > "$WORK/rewrite.sh" <<'SH'
set -euo pipefail
cd /w
dnf -y -q install rpmrebuild rpm-build cpio >/dev/null 2>&1
q() { rpm -qp --nosignature "$@"; }
[ "$(q --qf '%{VERSION}' in.rpm)" = "$VERSION" ] || { echo "the package says version $(q --qf '%{VERSION}' in.rpm), not $VERSION"; exit 1; }
rpmrebuild --batch --notest-install -p --change-spec-preamble="sed -e 's/^Version:.*/Version: $TILDE/'" -d out in.rpm >/dev/null 2>&1
OUT="$(find out -name '*.rpm')"; [ "$(echo "$OUT" | wc -l)" = 1 ] && [ -n "$OUT" ] || { echo "no single package was made"; exit 1; }
[ "$(q --qf '%{NAME} %{VERSION} %{RELEASE} %{ARCH}' "$OUT")" = "$(q --qf '%{NAME}' in.rpm) $TILDE $(q --qf '%{RELEASE} %{ARCH}' in.rpm)" ] || { echo "the new package's header is not as asked"; exit 1; }
# Nothing inside may differ: the same files, each with the same content.
q -l in.rpm | sort > files.a; q -l "$OUT" | sort > files.b; cmp files.a files.b
mkdir a b; (cd a && rpm2cpio ../in.rpm | cpio -idm --quiet); (cd b && rpm2cpio "../$OUT" | cpio -idm --quiet)
(cd a && find . -type f -exec sha256sum {} + | sort -k2) > sums.a; (cd b && find . -type f -exec sha256sum {} + | sort -k2) > sums.b
cmp sums.a sums.b
# What it asks of the system may gain only rpm's own capabilities.
q --requires in.rpm | grep -v '^rpmlib(' | sort > req.a; q --requires "$OUT" | grep -v '^rpmlib(' | sort > req.b; cmp req.a req.b
cp "$OUT" out.rpm
echo "rpm version: $VERSION -> $TILDE ($(wc -l < sums.a) files the same)"
SH
docker run --rm -e VERSION="$VERSION" -e TILDE="$TILDE" -v "$WORK:/w" fedora:45 bash /w/rewrite.sh
[ -s "$WORK/out.rpm" ] || { echo "no package came back"; exit 1; }
cat "$WORK/out.rpm" > "$DIR/$NAME"
