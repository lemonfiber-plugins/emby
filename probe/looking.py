"""Which of the settings lemonfiber gives a Plex it keeps."""
import json, sys, time
from server import docker, seen
SET = {"FSEventLibraryUpdatesEnabled": "1", "FSEventLibraryPartialScanEnabled": "1", "watchMusicSections": "1", "ScheduledLibraryUpdatesEnabled": "1", "ScheduledLibraryUpdateInterval": "43200"}
docker("run", "-d", "--name", "server", sys.argv[1], check=True)


def plex(path, method="GET"):
    return docker("exec", "server", "curl", "-s", "-X", method, "-H", "Accept: application/json", f"http://localhost:32400{path}")


def held():
    try:
        return {s["id"]: (s.get("value"), s.get("default"), s.get("enumValues")) for s in json.loads(plex("/:/prefs"))["MediaContainer"]["Setting"] if s["id"] in SET}
    except (ValueError, KeyError):
        return {}


for _ in range(90):
    if held():
        break
    time.sleep(2)
seen("before", held())
plex("/:/prefs?" + "&".join(f"{k}={v}" for k, v in SET.items()), "PUT")
time.sleep(2)
seen("after", held())
