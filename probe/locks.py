"""What a number of wrong passwords does to an account Jellyfin never locked: on 12.4 with its count put at none and without, and whether each release before it keeps the lock at all."""
from server import JELLYFIN_12, Server, docker, seen

RIGHT = "the-right-one-1"


def stands(who):
    policy = server.user(who)["Policy"]
    return {k: policy.get(k) for k in ("IsDisabled", "InvalidLoginAttemptCount", "LoginAttemptsBeforeLockout")}


def begun(image):
    global server
    docker("rm", "-fv", "server")
    server = Server()
    docker("run", "-d", "--name", "server", "-p", "127.0.0.1:18096:8096", image, check=True)
    version = server.answers().get("Version")
    server.first_run("owner", "a-word-of-the-owner-0")
    return version


for tag in ("10.11.0", "10.11.8", "10.11.9", "10.11.10", "10.11.11", "12.4"):
    version = begun(JELLYFIN_12 if tag == "12.4" else f"docker.io/jellyfin/jellyfin:{tag}")
    who = server.made("numbered", RIGHT)
    server.policy(who, LoginAttemptsBeforeLockout=5)
    said = [server.signed("numbered", "wrong")[0] for _ in range(8)]
    seen(f"RELEASE {version}: a number of five, eight wrong ones", (said, "the right one", server.signed("numbered", RIGHT)[0], stands(who)))
for name, fields in (("counted-from-none", {"LoginAttemptsBeforeLockout": 5, "InvalidLoginAttemptCount": 0}), ("counted-on", {"LoginAttemptsBeforeLockout": 5})):
    who = server.made(name, RIGHT)
    seen(f"{name}: as made", stands(who))
    seen(f"{name}: seven wrong ones", [server.signed(name, "wrong")[0] for _ in range(7)])
    seen(f"{name}: after them", stands(who))
    seen(f"{name}: the number written", (server.policy(who, **fields), stands(who)))
    for nth in range(1, 7):
        seen(f"{name}: wrong one {nth} after it", (server.signed(name, "wrong")[0], stands(who)))
    seen(f"{name}: the right one", server.signed(name, RIGHT)[0])
who = server.made("one-then-right", RIGHT)
[server.signed("one-then-right", "wrong") for _ in range(7)]
server.policy(who, LoginAttemptsBeforeLockout=5, InvalidLoginAttemptCount=0)
seen("one wrong, then the right one", (server.signed("one-then-right", "wrong")[0], server.signed("one-then-right", RIGHT)[0], stands(who)))
