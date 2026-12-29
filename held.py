"""Members of a real media server locked by wrong passwords, held as the decline service holds them, and let in again by the adapter."""
import json, os, pathlib, subprocess, sys, time, urllib.error, urllib.request
PART, IMAGE = os.environ["PART"], os.environ["IMAGE"]
SERVER, ADAPTER = "http://127.0.0.1:18096", "http://127.0.0.1:18080"
OWN, OWNS = "lemonfiber", "the-held-test-password-1"
RIGHT, WRONG, ALLOWED = "a-right-test-password", "a-wrong-test-password", 3
LOCKS = os.environ["LOCKS"] == "true"
TRIES = 12 if PART == "emby" else ALLOWED + 2
NOBODY = "Jellyfin.Server.Implementations.Users.InvalidAuthProvider"
CONFIG = pathlib.Path("/tmp/adapter")
CONFIG.mkdir(exist_ok=True)
(CONFIG / "lemonfiber.key").write_text("a-key-of-this-probe-0123456789abcdef")
(CONFIG / "upstream.json").write_text(json.dumps({"username": OWN, "password": OWNS}))
wrong = []


def held(what, is_so, said=""):
    print(("OK   " if is_so else "RED  ") + what, said, flush=True)
    if not is_so:
        wrong.append(what)


def http(at, body=None, headers=None):
    data = json.dumps(body).encode() if body is not None else None
    asked = urllib.request.Request(at, data=data, headers={"Content-Type": "application/json", "Accept": "application/json", **(headers or {})})
    try:
        with urllib.request.urlopen(asked, timeout=60) as got:
            status, text = got.status, got.read()
    except urllib.error.HTTPError as why:
        status, text = why.code, why.read()
    except OSError as why:
        return 0, str(why)
    try:
        return status, json.loads(text)
    except ValueError:
        return status, text[:300].decode(errors="replace")


def server(path, body=None, token=None, device="probe"):
    said = f'Client="probe", Device="{device}", DeviceId="{device}", Version="1"'
    if PART == "jellyfin":
        headers = {"Authorization": f"MediaBrowser {said}" + (f', Token="{token}"' if token else "")}
    else:
        headers = {"X-Emby-Authorization": f"Emby {said}", **({"X-Emby-Token": token} if token else {})}
    return http(SERVER + path, body, headers)


def signs_in(name, password, device="probe"):
    return server("/Users/AuthenticateByName", {"Username": name, "Pw": password}, device=device)


def asked(operation, **arguments):
    return http(f"{ADAPTER}/lemonfiber/identity.source/v1/{operation}", arguments,
                {"Authorization": "Bearer " + (CONFIG / "lemonfiber.key").read_text()})


subprocess.run(["docker", "run", "-d", "--name", "media", "-p", "127.0.0.1:18096:8096", IMAGE], check=True)
running = subprocess.Popen(["/tmp/adapter-bin", "--listen", "127.0.0.1:18080", "--upstream", SERVER, "--configuration", str(CONFIG)])
for _ in range(240):
    if asked("startup_completed") == (200, False):
        break
    time.sleep(1)
print("first setup:", asked("create_admin", name=OWN, password=OWNS))
token = signs_in(OWN, OWNS)[1]["AccessToken"]
providers = server("/Auth/Providers", token=token)[1]
print("providers:", providers)


def policy(who):
    return server(f"/Users/{who}", token=token)[1]["Policy"]


def ruled(who, **fields):
    status, said = server(f"/Users/{who}/Policy", {**policy(who), **fields}, token)
    if status not in (200, 204):
        sys.exit(f"the policy was not written: {status} {said}")


def shown(who):
    now = policy(who)
    return {field: now.get(field) for field in ("IsDisabled", "AuthenticationProviderId", "LoginAttemptsBeforeLockout", "InvalidLoginAttemptCount", "LockedOutDate")}


def member(name):
    """A member with a password, signed in on a device, then locked by wrong passwords."""
    status, said = server("/Users/New", {"Name": name, "Password": RIGHT}, token)
    who = said["Id"]
    server(f"/Users/{who}/Password", {"NewPw": RIGHT}, token)
    ruled(who, LoginAttemptsBeforeLockout=ALLOWED)
    status, session = signs_in(name, RIGHT, device=f"tv-{name}")
    held(f"{name}: the right password opens before", status == 200, status)
    for _ in range(TRIES):
        signs_in(name, WRONG)
    print(f"{name}: after the wrong passwords", shown(who))
    refused = signs_in(name, RIGHT)[0] != 200
    held(f"{name}: the server " + ("locked it" if LOCKS else "locks nobody"), refused == LOCKS)
    return who, session["AccessToken"]


def on_the_tv(who, session):
    return server(f"/Users/{who}", token=session, device="tv")[0]


def aside_of(who):
    named = policy(who).get("AuthenticationProviderId") or providers[0]["Id"]
    return {"provider": named, "allowed": ALLOWED}


def hold(who):
    """What lemonfiber-decline writes at a lock; Emby lets a lock lapse by itself and is left as it is."""
    aside = aside_of(who)
    if PART == "jellyfin":
        ruled(who, IsDisabled=False, AuthenticationProviderId=NOBODY, LoginAttemptsBeforeLockout=-1, InvalidLoginAttemptCount=0)
    print("held:", shown(who), "aside:", aside)
    return aside


first, session = member("first")
print("first: the device signed in before, while locked:", on_the_tv(first, session))
aside = hold(first)
held("while held the right password is refused", signs_in("first", RIGHT)[0] != 200)
print("first: the device signed in before, while held:", on_the_tv(first, session))
before = policy(first)
status, said = asked("unhold", id=first, aside={"provider": "own", "allowed": ALLOWED})
held("a provider the server does not name is refused", status != 200, (status, said))
held("and nothing of the account changed", policy(first) == before)
status, said = asked("unhold", id=first, aside=aside)
held("unhold answers", status == 200, (status, said))
now = shown(first)
held("no lock is left on it", not now["LockedOutDate"] and not now["IsDisabled"] and not now["InvalidLoginAttemptCount"], now)
held("the right password opens after it", signs_in("first", RIGHT)[0] == 200)
held("a wrong one does not", signs_in("first", WRONG)[0] != 200)
held("what signs it in and how many wrong ones it allows is back",
     (policy(first).get("AuthenticationProviderId") or aside["provider"]) == aside["provider"] and (PART == "emby" or now["LoginAttemptsBeforeLockout"] == ALLOWED), now)
print("first: the device signed in before, after the hold:", on_the_tv(first, session))
changed = {field: (before.get(field), value) for field, value in policy(first).items() if before.get(field) != value}
print("changed from the hold:", changed)
signs_in("first", RIGHT)
before = policy(first)
held("asked again it answers", asked("unhold", id=first, aside=aside)[0] == 200)
held("and changes nothing", policy(first) == before)
for _ in range(TRIES):
    signs_in("first", WRONG)
held("wrong passwords " + ("lock it again" if LOCKS else "lock nobody here"), (signs_in("first", RIGHT)[0] != 200) == LOCKS, shown(first))

second, _ = member("second")
aside = hold(second)
ruled(second, IsDisabled=True)
print("second: switched off by hand while held", shown(second))
held("unhold answers for one switched off meanwhile", asked("unhold", id=second, aside=aside)[0] == 200, shown(second))
held("and it is still off", policy(second)["IsDisabled"] is True and signs_in("second", RIGHT)[0] != 200)
ruled(second, IsDisabled=False)
held("switched on by hand, the right password opens", signs_in("second", RIGHT)[0] == 200, shown(second))
running.terminate()
print("WRONG:", wrong)
sys.exit(bool(wrong))
