S=/c/rh_sandbox
for t in ovl hd simple fc; do
  powershell -NoProfile -Command "Get-CimInstance Win32_Process -Filter \"Name='wfedit.exe'\" | Where-Object { \$_.CommandLine -like '*--control 27735*' } | ForEach-Object { Stop-Process -Id \$_.ProcessId -Force }"
  sleep 1
  rm -rf $S/sb7/owner_edits.json $S/sb7/owner_edits_history $S/sb7/edit $S/sb7/autosave
  sh $S/sb7run.sh open > /dev/null 2>&1
  (sh $S/sb7run.sh reg_$t &)
  echo "=== $t"
  PYTHONIOENCODING=utf-8 timeout 600 C:/Users/user/AppData/Local/Microsoft/WindowsApps/python.exe $S/$t.py 2>&1 | grep -E "FAIL|ALL OK|Traceback|Error" | head -8
done
powershell -NoProfile -Command "Get-CimInstance Win32_Process -Filter \"Name='wfedit.exe'\" | Where-Object { \$_.CommandLine -like '*--control 27735*' } | ForEach-Object { Stop-Process -Id \$_.ProcessId -Force }"
