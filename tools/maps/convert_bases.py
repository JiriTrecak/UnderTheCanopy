"""Converts maps to bases (D167) through the editor's MCP: each player start becomes a main
base whose fruit takes the place of the amber nearest it, every other amber site an
expansion with a hall spot worked out beside it (`map_convert_bases`), then saves.

    CANOPY_MCP_PORT=7433 just mcp            # in one shell (or the editor's MCP chip)
    python3 tools/maps/convert_bases.py maps/skirmish/frozen-dream.utcm …
    python3 tools/maps/convert_bases.py --all  # every map of the base package with starts or amber

Prints each map's bases and anything it could not convert. A map with problems after the
conversion is still saved (forced) so they can be fixed in the editor; the problems are
printed."""
import json, os, sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import mcp

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))


def all_maps():
    out = []
    for folder in ("base/maps", "base/campaigns"):
        for dirpath, dirs, files in os.walk(os.path.join(ROOT, folder)):
            if dirpath.endswith(".utcm") and "map.json" in files:
                doc = json.load(open(os.path.join(dirpath, "map.json")))
                amber = any(e["definition"].endswith("amber-mine") for e in doc.get("entities", []))
                if doc.get("playerStarts") or amber:
                    out.append(os.path.relpath(dirpath, os.path.join(ROOT, "base")))
    return sorted(out)


def main():
    args = sys.argv[1:]
    maps = all_maps() if args == ["--all"] else args
    c = mcp.Client()
    for m in maps:
        answer = c.call("map_convert_bases", map=m)
        report = answer.get("report", {})
        print(f"{m}: {len(report.get('bases', []))} bases, {report.get('removedAmber', 0)} amber nodes replaced")
        for b in report.get("bases", []):
            who = f"P{b['player']}" if b.get("player") else "expansion"
            print(f"  {b['id']} {who} at {b['x']}, {b['z']} fruit {b['turn']} nectar {b.get('nectar') or 'default'}")
        for note in report.get("notes", []):
            print(f"  ! {note}")
        problems = [p for p in c.call("map_info", map=m).get("problems", [])]
        for p in problems:
            print(f"  problem: {p['location']}: {p['message']}")
    print(c.call("save", force=True))


if __name__ == "__main__":
    main()
