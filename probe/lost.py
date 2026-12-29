"""What switching an account off does to the devices signed in to it, and which of them the server names."""
import secrets, time
from server import EMBY, JELLYFIN_10, JELLYFIN_12, Server, docker, seen, started

WORD, MEMBER = secrets.token_urlsafe(24), "a-password-of-ana"
DEVICES = ("used-now", "lying-idle")


def works(server, who, tokens):
    said = {}
    for device, token in tokens.items():
        said[device] = (
            server.call(f"/Users/{who}", token=token, device=device)[0],
            server.call(f"/Users/{who}/Items?Limit=1", token=token, device=device)[0],
        )
    return said


def named(server, who):
    sessions = server.call("/Sessions", token=server.key)[1]
    devices = server.call("/Devices", token=server.key)[1]
    devices = devices.get("Items", []) if isinstance(devices, dict) else devices
    return {
        "sessions": sorted(s.get("DeviceId") for s in sessions if s.get("UserId") == who),
        "devices": sorted(str(d.get("ReportedDeviceId") or d.get("Id")) for d in devices if d.get("LastUserId") == who),
    }


for name, image, kind in (("10.11.11", JELLYFIN_10, "jellyfin"), ("emby", EMBY, "emby"), ("12.4", JELLYFIN_12, "jellyfin")):
    server = Server(kind)
    started(image)
    seen(f"{name}: version", server.answers()["Version"])
    server.first_run("owner", WORD)
    who = server.made("ana", MEMBER)
    tokens = {device: server.signed("ana", MEMBER, device=device)[1] for device in DEVICES}
    seen(f"{name}: both signed in, each asking for its account and its items", works(server, who, tokens))
    seen(f"{name}: named by the server", named(server, who))
    docker("restart", "server")
    server.answers()
    used = {"used-now": tokens["used-now"]}
    seen(f"{name}: after a restart, one device used", works(server, who, used))
    seen(f"{name}: named by the server then", named(server, who))
    seen(f"{name}: switched off, the write answers", server.policy(who, IsDisabled=True))
    seen(f"{name}: right after it", works(server, who, tokens))
    time.sleep(5)
    seen(f"{name}: five seconds later", works(server, who, tokens))
    seen(f"{name}: a sign-in with the right password", server.signed("ana", MEMBER, device="new")[0])
    docker("restart", "server")
    server.answers()
    seen(f"{name}: after a restart, still off", works(server, who, tokens))
    seen(f"{name}: a new password, then on again", (server.word(who, "another-word-1"), server.policy(who, IsDisabled=False)))
    seen(f"{name}: the old sign-ins once it is on again", works(server, who, tokens))
    seen(f"{name}: the old password and the new", (server.signed("ana", MEMBER, device="n1")[0], server.signed("ana", "another-word-1", device="n2")[0]))
