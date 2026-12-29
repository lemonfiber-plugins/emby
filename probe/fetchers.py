"""Whether a film and an episode without an nfo get their ids and a poster in libraries made as the adapters make them."""
import pathlib, subprocess, sys, time
from urllib.parse import quote
from server import EMBY, JELLYFIN_12, Server, docker, seen

KIND = sys.argv[1]
ROOT = pathlib.Path("/srv/here/media")
for folder, file in (("movies/The Matrix Reloaded (2003)", "The Matrix Reloaded (2003).mkv"), ("tv/Chernobyl (2019)/Season 01", "Chernobyl S01E01.mkv")):
    (ROOT / folder).mkdir(parents=True)
    subprocess.run(["ffmpeg", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc=duration=150:size=640x360:rate=5", "-c:v", "libx264", "-preset", "ultrafast", str(ROOT / folder / file)], check=True)
subprocess.run(["chmod", "-R", "a+rwX", str(ROOT)], check=True)
server = Server("emby" if KIND == "emby" else "jellyfin")
docker("network", "create", "stack")
docker("run", "-d", "--name", "server", "--network", "stack", "-p", "127.0.0.1:18096:8096", "-v", f"{ROOT.parent}:/data", EMBY if KIND == "emby" else JELLYFIN_12, check=True)
seen("version", server.answers().get("Version"))
server.first_run("owner", "a-word-of-the-owner-0")


def on(fetchers):
    return [one["Name"] for one in fetchers if one.get("DefaultEnabled")]


def options(kind):
    if KIND != "emby":
        return {"EnableRealtimeMonitor": True}
    said = server.call(f"/Libraries/AvailableOptions?LibraryContentType={kind}", token=server.key)[1]
    seen(f"on by default for {kind}", [(t["Type"], on(t.get("MetadataFetchers", [])), on(t.get("ImageFetchers", []))) for t in said["TypeOptions"]])
    return {"TypeOptions": [{"Type": t["Type"], "MetadataFetchers": on(t.get("MetadataFetchers", [])), "MetadataFetcherOrder": on(t.get("MetadataFetchers", [])), "ImageFetchers": on(t.get("ImageFetchers", [])), "ImageFetcherOrder": on(t.get("ImageFetchers", [])), "ImageOptions": t.get("DefaultImageOptions", [])} for t in said["TypeOptions"]]}


for name, kind, folder in (("Movies", "movies", "movies"), ("TV Shows", "tvshows", "tv")):
    made = options(kind)
    if KIND == "emby":
        said = server.call("/Library/VirtualFolders", "POST", {"Name": name, "CollectionType": kind, "Paths": [f"/data/media/{folder}"], "RefreshLibrary": True, "LibraryOptions": made}, token=server.key)
    else:
        said = server.call(f"/Library/VirtualFolders?name={quote(name)}&collectionType={kind}&paths={quote('/data/media/' + folder, safe='')}&refreshLibrary=true", "POST", {"LibraryOptions": made}, token=server.key)
    seen(f"library {name}", said)
for nth in range(1, 9):
    time.sleep(20)
    said = server.call("/Items?Recursive=true&IncludeItemTypes=Movie,Series,Season,Episode&Fields=ProviderIds", token=server.key)[1]
    seen(f"after {nth * 20} s", [(i["Type"], i["Name"], i.get("ProviderIds"), "poster" if (i.get("ImageTags") or {}).get("Primary") else "NO POSTER") for i in said.get("Items", [])])
for one in server.call("/Library/VirtualFolders", token=server.key)[1]:
    held = one.get("LibraryOptions") or {}
    seen(f"holds {one['Name']}", {k: held.get(k) for k in ("EnableRealtimeMonitor", "EnableInternetProviders", "TypeOptions")})
