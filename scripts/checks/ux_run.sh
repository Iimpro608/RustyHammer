#!/bin/sh
# UI regression checks through real input, at Windows scale 1.0 and 1.5.
# usage: ux_run.sh <sandbox dir> <exe> [check.py[@arg] ...]   (UX_ARGS: more editor arguments, e.g. --start)
# The sandbox holds base/, edit.orig/, owner_edits.orig.json, set_full.json, prefs.json (or prefs.orig.json,
# copied over it before every check) and lad/wfedit
# (catalog.json, tags.json, thumbs); every run starts from a fresh copy of it.
SB=$1
EXE=$2
shift 2
PY=${PY:-python}
C=$(dirname "$0")
CHECKS=${*:-"ux_menus.py ux_handles.py ux_cosmetic.py ux_windows.py ux_scale.py ux_more.py ux_simple.py ux_hidden.py ux_lift.py ux_groups.py ux_slope.py ux_deck.py ux_hidecarry.py"}
PORT=${UX_PORT:-27760}
fails=0
for sc in ${UX_SCALES:-1.0 1.5}; do
  for t in $CHECKS; do
    # check.py@arg passes one argument to the check
    script=${t%%@*}
    arg=
    case $t in *@*) arg=${t#*@} ;; esac
    tag="${script%.py}${arg:+_$arg}_$sc"
    rm -rf "$SB/autosave" "$SB/edit" "$SB/owner_edits_history"
    # the project file keeps layers and grid per map: a check that switches a layer off must not leak into the next
    rm -f "$SB/widows_field.rhproj"
    mkdir -p "$SB/autosave" "$SB/out" "$SB/shots"
    cp -r "$SB/edit.orig" "$SB/edit"
    cp "$SB/owner_edits.orig.json" "$SB/owner_edits.json"
    # sets, recent models and favourites a check makes would show up as extra catalogue rows in the next one
    [ -f "$SB/prefs.orig.json" ] && cp "$SB/prefs.orig.json" "$SB/prefs.json"
    # UX_KEEP_SET=1: the settings the last check left stay, for a check that restarts the editor on them
    [ -n "$UX_KEEP_SET" ] && [ -f "$SB/settings_run.json" ] || cp "$SB/${UX_SET:-set_full.json}" "$SB/settings_run.json"
    WF_SCALE=$sc LOCALAPPDATA=$SB/lad WF_EDIT_BASE=$SB/base WF_AUTOSAVE_DIR=$SB/autosave WF_EDIT_DIR=$SB/edit \
      WF_OUT_DIR=$SB/out WF_OWNER_EDITS=$SB/owner_edits.json WF_SETTINGS=$SB/settings_run.json WF_PREFS=$SB/prefs.json WF_MAPS_DIR=$SB/maps \
      $PY "$C/ownport.py" start --err "$SB/$tag.log" --out "$SB/$tag.out" --tag "ux $tag" -- "$EXE" --control $PORT --hidden $UX_ARGS | tee "$SB/$tag.pid"
    # a GPU slot first (at most 3 editors on the machine), then the editor below normal priority; its Windows pid
    wpid=$(tail -n 1 "$SB/$tag.pid")
    sleep 3
    PYTHONIOENCODING=utf-8 WF_PORT=$PORT WF_EDITOR_ERR="$SB/$tag.log" WF_SHOTS=$SB/shots WF_TAG=$tag timeout ${UX_TIMEOUT:-900} $PY "$C/$script" $arg > "$SB/res_$tag.txt" 2>&1 || fails=$((fails + 1))
    echo "== $tag"; grep -E "^FAIL|FAILS|Traceback" "$SB/res_$tag.txt"
    # quit only the editor that held the port; whatever else is on it is not ours
    if grep -qE "порт управления 127\.0\.0\.1:$PORT$(printf '\r')?$" "$SB/$tag.log"; then
      PYTHONIOENCODING=utf-8 $PY -c "import socket;s=socket.create_connection(('127.0.0.1',$PORT));s.sendall(b'{\"cmd\":\"quit\",\"id\":1}\n');s.recv(99)" 2>/dev/null
    fi
    sleep 3
    taskkill //F //PID $wpid > /dev/null 2>&1
    # an editor still closing would answer the next check on the same port
    $PY -c "
import socket, time
t = time.time()
while time.time() - t < 60:
    try:
        socket.create_connection(('127.0.0.1', $PORT), timeout=1).close()
        time.sleep(1)
    except OSError:
        break
"
  done
done
exit $fails
