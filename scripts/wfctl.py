"""Send commands to a running wfedit over its control port.

    python wfctl.py <port> '{"cmd": "status"}' ['{"cmd": "shot", "path": "C:/x.png"}' ...]
    python wfctl.py <port> --shotlist shots.txt     lines: <out.png> x y z pitch yaw

Each reply is printed as one JSON line. Exit code 1 if any reply has "ok": false.
"""
import json
import socket
import sys


def main():
    if len(sys.argv) < 3:
        print(__doc__)
        sys.exit(2)
    port = int(sys.argv[1])
    cmds = []
    args = sys.argv[2:]
    if args[0] == "--shotlist":
        for line in open(args[1], encoding="utf-8"):
            t = line.split()
            if len(t) >= 6 and not t[0].startswith("#"):
                n = [float(x) for x in t[1:6]]
                cmds.append({"cmd": "shot", "path": t[0], "pos": n[:3], "ang": n[3:5]})
    else:
        cmds = [json.loads(a) for a in args]

    failed = False
    with socket.create_connection(("127.0.0.1", port), timeout=600) as s:
        f = s.makefile("rw", encoding="utf-8", newline="\n")
        for i, c in enumerate(cmds):
            c.setdefault("id", i + 1)
            f.write(json.dumps(c, ensure_ascii=False) + "\n")
            f.flush()
            line = f.readline()
            if not line:
                print("connection closed", file=sys.stderr)
                sys.exit(1)
            print(line.rstrip("\n"))
            failed |= not json.loads(line).get("ok", False)
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
