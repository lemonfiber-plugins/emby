"""When Emby's own log holds a password change, and whether two in one second are both in it."""
import json, os, subprocess, sys, time, urllib.error, urllib.request
AT = "http://127.0.0.1:18096"


def ask(method, path, body=None, token=None):
    said = 'Emby Client="probe", Device="probe", DeviceId="probe", Version="1"'
    headers = {"Content-Type": "application/json", "Accept": "application/json", "X-Emby-Authorization": said, **({"X-Emby-Token": token} if token else {})}
    asked = urllib.request.Request(AT + path, data=json.dumps(body).encode() if body is not None else None, headers=headers, method=method)
    try:
        with urllib.request.urlopen(asked, timeout=30) as got:
            text = got.read()
            return got.status, json.loads(text) if text.strip()[:1] in (b"{", b"[") else text[:120]
    except urllib.error.HTTPError as why:
        return why.code, why.read()[:200]
    except OSError as why:
        return 0, str(why)


subprocess.run(["docker", "run", "-d", "--name", "media", "-p", "127.0.0.1:18096:8096", os.environ["IMAGE"]], check=True)
for _ in range(240):
    status, said = ask("GET", "/Startup/Configuration")
    if status == 200:
        break
    time.sleep(1)
print("wizard", status, said)
made = "a-made-up-word-for-this-probe"
print(ask("GET", "/Startup/User"), ask("POST", "/Startup/User", {"Name": "owner", "Password": made, "NewPw": made}), ask("POST", "/Startup/Complete"))
for pw in (made, ""):
    status, session = ask("POST", "/Users/AuthenticateByName", {"Username": "owner", "Pw": pw})
    if status == 200:
        break
print("signed in", status)
token = session["AccessToken"]


def log(who):
    status, got = ask("GET", "/System/ActivityLog/Entries?StartIndex=0&Limit=100", token=token)
    return [(e["Id"], e["Type"], e["Date"], e.get("UserId")) for e in got["Items"] if e["Type"] == "user.passwordchanged" and str(e.get("UserId")) == str(who)]


def internal(name):
    seen = ask("GET", "/System/ActivityLog/Entries?StartIndex=0&Limit=100", token=token)[1]["Items"]
    return [(e["Type"], e.get("UserId"), e["Name"]) for e in seen if name in e["Name"]]


for turn in range(8):
    name = f"member{turn}"
    who = ask("POST", "/Users/New", {"Name": name}, token)[1]["Id"]
    changes = 1 + turn % 2
    began = time.time()
    for change in range(changes):
        ask("POST", f"/Users/{who}/Password", {"NewPw": f"{made}-{change}"}, token)
    done = time.time()
    seen, last = [], None
    while time.time() < done + 8:
        status, got = ask("GET", "/System/ActivityLog/Entries?StartIndex=0&Limit=100", token=token)
        now = [(e["Id"], e["Date"]) for e in got["Items"] if e["Type"] == "user.passwordchanged" and name in e["Name"]]
        if now != last:
            seen.append((round(time.time() - done, 3), now)); last = now
        time.sleep(0.02)
    print(f"turn {turn}: {changes} change(s) in {done - began:.3f}s:", seen, flush=True)
print(internal("member0"))
