"""Another administrator's password reset on Emby: role away, off, password, on, role back, while others sign in with the old one."""
import collections, json, secrets, sys, threading, time
from server import EMBY, Server, started

ROUNDS, server, count, shown = int(sys.argv[1]), Server("emby"), collections.Counter(), []


def alive(who, token, device):
    return server.call(f"/Users/{who}", token=token, device=device)[0] == 200


def policy(who, **fields):
    return server.call(f"/Users/{who}/Policy", "POST", {**server.user(who)["Policy"], **fields}, token=server.key)


def stands(who):
    return {key: server.user(who)["Policy"].get(key) for key in ("IsAdministrator", "IsDisabled")}


def differing(one, other, at=""):
    if isinstance(one, dict) and isinstance(other, dict):
        return [found for key in sorted({*one, *other}) for found in differing(one.get(key), other.get(key), f"{at}/{key}")]
    return [] if one == other else [(at, one, other)]


def role_first(who, word):
    yield "role away", policy(who, IsAdministrator=False)
    yield "off", policy(who, IsDisabled=True)
    yield "password", server.call(f"/Users/{who}/Password", "POST", {"NewPw": word}, token=server.key)
    yield "on", policy(who, IsDisabled=False)
    yield "role back", policy(who, IsAdministrator=True)


def at_once(who, word):
    yield "password", server.call(f"/Users/{who}/Password", "POST", {"NewPw": word}, token=server.key)


def twice(who, word):
    yield from at_once(who, word)
    yield "password again", server.call(f"/Users/{who}/Password", "POST", {"NewPw": word}, token=server.key)


def then_put_out(who, word):
    yield from at_once(who, word)
    for one in server.call("/Sessions", token=server.key)[1]:
        if one.get("UserId") == who:
            yield "device removed", server.call(f"/Devices?Id={one['DeviceId']}", "DELETE", token=server.key)


def settled(who, **fields):
    """The policy written until it reads so three times in a row."""
    answer, held = (0, "never held"), 0
    for _ in range(40):
        now = server.user(who)["Policy"]
        if all(now.get(key) == value for key, value in fields.items()):
            held += 1
            if held == 3:
                return (204, "")
        else:
            held = 0
            count["read back: written again"] += 1
            answer = policy(who, **fields)
        time.sleep(0.02)
    return (0, f"never held: {answer}")


def read_back(who, word):
    yield "role away", settled(who, IsAdministrator=False)
    yield "off", settled(who, IsAdministrator=False, IsDisabled=True)
    yield "password", server.call(f"/Users/{who}/Password", "POST", {"NewPw": word}, token=server.key)
    yield "on", settled(who, IsDisabled=False)
    yield "role back", settled(who, IsAdministrator=True, IsDisabled=False)


def second(name, word):
    who = server.made(name, word)
    policy(who, IsAdministrator=True, EnableRemoteAccess=False, MaxParentalRating=12)
    return who


started(EMBY)
version, word = server.answers()["Version"], secrets.token_urlsafe(24)
server.first_run("owner", word)
owner = next(one["Id"] for one in server.call("/Users", token=server.key)[1] if one["Name"] == "owner")
if not server.signed("owner", word)[1]:
    server.word(owner, word)
server.key = server.signed("owner", word, "lemonfiber")[1]
print("SEEN lemonfiber's own administrator does it, by its session:", bool(server.key), flush=True)

who = second("switch", secrets.token_urlsafe(24))
status, said = policy(who, IsDisabled=True)
print("SEEN switching off one who administers:", status, str(said)[:120], stands(who), flush=True)
policy(who, IsAdministrator=False)
policy(who, IsDisabled=True)
status, said = policy(who, IsAdministrator=True)
print("SEEN the role given back to one who is off, still off:", status, str(said)[:120], stands(who), flush=True)

for stop_after in range(1, 5):
    old, new, again = (secrets.token_urlsafe(24) for _ in range(3))
    who, name = second(f"stopped{stop_after}", old), f"stopped{stop_after}"
    whole, last = server.user(who), ""
    for n, (step, answer) in enumerate(role_first(who, new), 1):
        last = step
        if n == stop_after:
            break
    left = stands(who)
    opens = {what: bool(server.signed(name, one, "judge")[1]) for what, one in (("old", old), ("new", new), ("none", ""))}
    answers = [status for _, (status, _) in role_first(who, again)]
    after = server.user(who)
    print(f"SEEN stopped after '{last}':", left, "opens with", opens, "| the same again from the start:", answers, stands(who), "opens with its password:", bool(server.signed(name, again, "judge")[1]), "differs:", [at for at, _, _ in differing(whole, after)], flush=True)

for order, steps in (("password twice", twice), ("password, then its devices removed", then_put_out), ("each step read back", read_back)):
    for n in range(ROUNDS):
        name, old, new = f"admin{len(order)}-{n}", secrets.token_urlsafe(24), secrets.token_urlsafe(24)
        who = second(name, old)
        before = [(server.signed(name, old, f"{name}-{one}")[1], f"{name}-{one}") for one in range(4)]
        whole, stop, got = server.user(who), threading.Event(), []

        def tries(device):
            while not stop.is_set():
                count[f"{order}: sign-ins tried with the old one"] += 1
                token = server.signed(name, old, device)[1]
                token and got.append((token, device))

        trying = [threading.Thread(target=tries, args=(f"t{name}-{one}",)) for one in range(6)]
        for one in trying:
            one.start()
        time.sleep(0.1)
        for step, (status, said) in steps(who, new):
            if status not in (200, 204):
                count[f"{order}: REFUSED at '{step}'"] += 1
                len(shown) < 5 and shown.append(f"{step}: {status} {str(said)[:160]}")
        time.sleep(0.4)
        stop.set()
        for one in trying:
            one.join()
        after = server.user(who)
        count[f"{order}: accounts"] += 1
        count[f"{order}: sessions of before still answering"] += sum(alive(who, token, device) for token, device in before if token)
        lived = sum(alive(who, token, device) for token, device in got)
        count[f"{order}: sessions got meanwhile still answering"] += lived
        count[f"{order}: accounts with such a session"] += bool(lived)
        count[f"{order}: locked by the tries"] += bool(after["Policy"].get("LockedOutDate"))
        count[f"{order}: administers afterwards"] += after["Policy"]["IsAdministrator"]
        for at, _, _ in differing(whole, after):
            count[f"{order}: differs afterwards: {at}"] += 1
        policy(who, LockedOutDate=0, InvalidLoginAttemptCount=0)
        count[f"{order}: the old password opens"] += bool(server.signed(name, old, "judge")[1])
        policy(who, LockedOutDate=0, InvalidLoginAttemptCount=0)
        count[f"{order}: the new password opens"] += bool(server.signed(name, new, "judge")[1])
        time.sleep(1)
        count[f"{order}: accounts where a session of theirs answers a second later"] += any(alive(who, token, device) for token, device in got + [one for one in before if one[0]])

for one in shown:
    print("SEEN refused:", one)
print(f"== emby ({version})")
for what, how_many in sorted(count.items()):
    print(f"COUNT {how_many:7} {what}")
