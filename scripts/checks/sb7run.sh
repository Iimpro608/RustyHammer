#!/bin/sh
SB=/c/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad
W=$SB/sb7
export WF_EDIT_BASE=$W/base WF_AUTOSAVE_DIR=$W/autosave WF_EDIT_DIR=$W/edit WF_OUT_DIR=$W/out WF_OWNER_EDITS=$W/owner_edits.json WF_SETTINGS=$W/settings.json WF_PREFS=$W/prefs.json
if [ "$1" = open ]; then
  PYTHONIOENCODING=utf-8 C:/Users/user/AppData/Local/Microsoft/WindowsApps/python.exe C:/Users/user/Desktop/gmod-server/maps_src/widows_field/build_hammer/tools/edits.py open --no-launch
  exit
fi
C:/Users/user/Desktop/gmod-server/tools/map-editor/wfedit/target/release/wfedit.exe --control 27735 --hidden > $SB/$1.log 2> $SB/$1.err
