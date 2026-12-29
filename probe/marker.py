"""What Emby and Plex make of a library folder that holds only a hidden file of lemonfiber's."""
import json, pathlib, re, subprocess, sys, time
from urllib.parse import quote
from server import EMBY, Server, docker, seen

KIND, PLEX = sys.argv[1], sys.argv[2]
ROOT = pathlib.Path("/srv/here")
WORDS = "lemonfiber keeps this file here so that the media server watches this folder while it is empty.\n"
T = "Nosferatu (1922)"
KINDS = ("movies", "tv", "music")
(ROOT / "downloads").mkdir(parents=True, exist_ok=True)
for kind in KINDS:
    at = ROOT / "media" / kind
    at.mkdir(parents=True, exist_ok=True)
    (at / ".lemonfiber").write_text(WORDS)
subprocess.run(["ffmpeg", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc=duration=8:size=320x180:rate=5", "-c:v", "libx264", "-preset", "ultrafast", str(ROOT / "downloads/film.mkv")], check=True)
subprocess.run(["chmod", "-R", "a+rwX", str(ROOT)], check=True)


def linked():
    docker("run", "--rm", "-v", f"{ROOT}:/data", "alpine:3.22", "sh", "-ec", f'cd /data; mkdir "media/movies/{T}"; ln downloads/film.mkv "media/movies/{T}/{T}.mkv"', check=True)


if KIND == "emby":
    server = Server("emby")
    docker("run", "-d", "--name", "server", "-p", "127.0.0.1:18096:8096", "-v", f"{ROOT}:/data", EMBY, check=True)
    seen("version", server.answers().get("Version"))
    server.first_run("owner", "a-word-of-the-owner-0")
    for name, kind, folder in (("Movies", "movies", "movies"), ("Shows", "tvshows", "tv"), ("Music", "music", "music")):
        seen(name, server.call(f"/Library/VirtualFolders?name={name}&collectionType={kind}&paths={quote('/data/media/' + folder, safe='')}&refreshLibrary=true", "POST", {"LibraryOptions": {}}, token=server.key)[0])

    def held():
        said = server.call("/Items?Recursive=true&Fields=Path", token=server.key)[1]
        return [(i.get("Type"), i.get("Name"), i.get("Path")) for i in said.get("Items", []) if "/data" in str(i.get("Path"))]

    def everything():
        return server.call("/Library/Refresh", "POST", token=server.key)[0]
else:
    docker("run", "-d", "--name", "server", "-e", "TZ=UTC", "-v", f"{ROOT}:/data", PLEX, check=True)

    def plex(path, method="GET"):
        return docker("exec", "server", "curl", "-s", "-X", method, "-H", "Accept: application/json", "-w", "\\n%{http_code}", f"http://localhost:32400{path}")

    for _ in range(120):
        if plex("/identity").endswith("200"):
            break
        time.sleep(2)
    for _ in range(90):
        if '"startState"' not in plex("/identity"):
            break
        time.sleep(2)
    seen("identity", plex("/identity")[:300])
    seen("settings", plex("/:/prefs?FSEventLibraryUpdatesEnabled=1&FSEventLibraryPartialScanEnabled=1&watchMusicSections=1", "PUT")[-3:])
    for name, kind, agent, scanner, folder in (("Movies", "movie", "tv.plex.agents.movie", "Plex Movie", "movies"), ("TV", "show", "tv.plex.agents.series", "Plex TV Series", "tv"), ("Music", "artist", "tv.plex.agents.music", "Plex Music", "music")):
        for nth in range(20):
            said = plex(f"/library/sections?name={name}&type={kind}&agent={agent}&scanner={quote(scanner)}&language=en-US&location={quote('/data/media/' + folder, safe='')}", "POST")
            if said.endswith("201"):
                break
            time.sleep(5)
        seen(name, (nth, said[-300:]))
    if not said.endswith("201"):
        print(docker("exec", "server", "sh", "-c", "tail -60 '/config/Library/Application Support/Plex Media Server/Logs/Plex Media Server.log'"), flush=True)
        raise SystemExit("no library was made")

    def held():
        found = []
        for key in re.findall(r'"key":\s*"(\d+)"', plex("/library/sections")):
            for part in ("all", "all?type=4", "all?type=10"):
                said = plex(f"/library/sections/{key}/{part}")
                found += re.findall(r'"file":\s*"([^"]+)"', said) + re.findall(r'"title":\s*"([^"]+)"', said)
        return found

    def everything():
        return plex("/library/sections/all/refresh")[-3:]

time.sleep(75)
seen("held with only the hidden file", held())
seen("asked to look at everything", everything())
time.sleep(45)
seen("held after looking at everything", held())
linked()
began = time.time()
while time.time() - began < 900 and T.split(" (")[0] not in json.dumps(held()):
    time.sleep(3)
seen("RESULT the first film", f"after {time.time() - began:.0f} s: {held()}")
everything()
time.sleep(45)
seen("held at the end", held())
seen("the file itself", {kind: (ROOT / "media" / kind / ".lemonfiber").read_text() == WORDS for kind in KINDS})
print(docker("logs", "--tail", "40", "server"), flush=True)
