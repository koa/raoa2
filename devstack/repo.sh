#!/bin/bash
# usage: repo.sh [source]   Makes a working copy of the sample albums that shares the objects (`git clone --bare --shared`: seconds, no space)
# so that nothing of the originals can change: $DEV_ROOT/repo. Use it with `RAOA_REPOSITORY=$DEV_ROOT/repo`.
. "$(dirname "$0")/env.sh"
SRC=${1:-/photos}; DST=$DEV_ROOT/repo
mkdir -p "$DST"
[ -d "$DST/.meta.git" ] || cp -r "$SRC/.meta.git" "$DST/.meta.git"
find "$SRC" -type d -name '*.git' -not -name '.meta.git' -prune | while read -r r; do
  rel=${r#"$SRC"/}; [ -d "$DST/$rel" ] && continue
  mkdir -p "$(dirname "$DST/$rel")"; git clone -q --bare --shared "$r" "$DST/$rel" && echo "linked $rel"
done
