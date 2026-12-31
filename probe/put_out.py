"""On Emby: does removing the devices of somebody whose password is reset put out others on the same device, does a stop between the two leave anything the next run does not finish, and does setting the password until no session is left do it without."""
import collections, secrets, sys, threading, time
from server import EMBY, Server, started

ROUNDS, server, count = int(sys.argv[1]), Server("emby"), collections.Counter()


def word():
    return secrets.token_urlsafe(24)


def alive(who, token, device):
    return server.call(f"/Users/{who}", token=token, device=device)[0] == 200


def theirs(who):
    return [one["DeviceId"] for one in server.call("/Sessions", token=server.key)[1] if one.get("UserId") == who]


def devices_removed(who, new, stop=False):
    assert server.word(who, new) in (200, 204)
    if stop:
        return 1
    for device in theirs(who):
        count[f"device removed: answered {server.call(f'/Devices?Id={device}', 'DELETE', token=server.key)[0]}"] += 1
    return 1


def until_none(who, new, stop=False):
    for writes in range(1, 11):
        assert server.word(who, new) in (200, 204)
        if stop or not theirs(who):
            break
    return writes


def until_none_twice(who, new, stop=False):
    """The password until no session is left at two looks half a second apart."""
    writes, clean = 0, 0
    while clean < 2 and writes < 10:
        if theirs(who) or not writes:
            assert server.word(who, new) in (200, 204)
            writes, clean = writes + 1, 0
            if stop:
                break
        else:
            clean += 1
            time.sleep(0.5)
    return writes


started(EMBY)
version, first = server.answers()["Version"], word()
server.first_run("owner", first)
for n in range(20):
    one_word, two_word, tv = word(), word(), f"livingroom-{n}"
    one, two = server.made(f"one{n}", one_word), server.made(f"two{n}", two_word)
    first_one, second_one = server.signed(f"one{n}", one_word, tv)[1], server.signed(f"two{n}", two_word, tv)[1]
    count["one device, two people: both signed in"] += alive(one, first_one, tv) and alive(two, second_one, tv)
    listed = [who.get("UserName") for who in server.call("/Sessions", token=server.key)[1] if who.get("DeviceId") == tv]
    if n == 0:
        print("SEEN sessions listed for that device:", listed, flush=True)
    count[f"one device, two people: removing the device answered {server.call(f'/Devices?Id={tv}', 'DELETE', token=server.key)[0]}"] += 1
    count["one device, two people: the first is still signed in after"] += alive(one, first_one, tv)
    count["one device, two people: THE SECOND is still signed in after"] += alive(two, second_one, tv)
for way, act in (("devices removed", devices_removed), ("password until none is left at two looks", until_none_twice)):
    for stopped in (False, True):
        what = f"{way}{', stopped after the first password and run again' if stopped else ''}"
        for n in range(ROUNDS):
            name, old, new, again = f"a{len(way)}{stopped}{n}", word(), word(), word()
            who, other, others_word = server.made(name, old), None, word()
            server.policy(who, IsAdministrator=True)
            other = server.made(f"{name}-other", others_word)
            shared = f"tv-{name}"
            mine = (server.signed(name, old, shared)[1], shared)
            neighbour = server.signed(f"{name}-other", others_word, shared)[1]
            count[f"{what}: accounts"] += 1
            count[f"{what}: both signed in on one device before"] += alive(who, *mine) and alive(other, neighbour, shared)
            stop, got = threading.Event(), []

            def tries(device):
                while not stop.is_set():
                    token = server.signed(name, old, device)[1]
                    token and got.append((token, device))

            trying = [threading.Thread(target=tries, args=(f"{name}-{one}",)) for one in range(6)] + [threading.Thread(target=tries, args=(shared,))]
            for one in trying:
                one.start()
            time.sleep(0.1)
            if stopped:
                act(who, new, stop=True)
                time.sleep(0.2)
            count[f"{what}: password writes"] += act(who, again if stopped else new)
            time.sleep(0.4)
            stop.set()
            for one in trying:
                one.join()
            time.sleep(1)
            held = server.user(who)["Policy"]
            count[f"{what}: administers and is on"] += held["IsAdministrator"] and not held["IsDisabled"]
            count[f"{what}: a session of the old password answers"] += any(alive(who, *one) for one in [mine, *got])
            count[f"{what}: THE OTHER PERSON on that device is still signed in"] += alive(other, neighbour, shared)
            server.policy(who, LockedOutDate=0, InvalidLoginAttemptCount=0)
            count[f"{what}: the last password opens"] += bool(server.signed(name, again if stopped else new, "judge")[1])
            count[f"{what}: an earlier one opens"] += bool(server.signed(name, old, "judge")[1]) or stopped and bool(server.signed(name, new, "judge")[1])
print(f"== emby ({version})")
for what, how_many in sorted(count.items()):
    print(f"COUNT {how_many:7} {what}")
